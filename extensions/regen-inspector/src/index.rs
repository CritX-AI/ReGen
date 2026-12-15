// SPDX-License-Identifier: Apache-2.0
//! Join the site's routes, artifacts and page report inventory before fetching a shard.
use crate::wire::{self, Wire, identity};
use crate::{Catalog, LIMIT, Page, Refusal, Result, hash, require};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

// SHA-256 of ReGen 2.1's site-results-v2.schema.json, not the package version.
const PROFILE: &str = "cf45f1b137b077fa84e4e50deb5edf5bb0c7b66936cd0cfdea78a53f53ec7359";

pub(crate) fn relative(path: &str) -> Result<()> {
    require(
        path.len() <= 4096
            && !wire::has_controls(path)
            && !path.contains(['\\', '%', ':', '#', '?'])
            && !path.split('/').any(|part| matches!(part, "" | "." | "..")),
        "Unsafe relative locator",
    )
}

fn portable(path: &str) -> Result<()> {
    relative(path)?;
    for part in path.split('/') {
        let stem = part
            .split_once('.')
            .map_or(part, |(stem, _)| stem)
            .to_ascii_lowercase();
        require(
            part.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && !part.ends_with('.')
                && !matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
                && !matches!(
                    stem.as_bytes(),
                    [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
                ),
            "Nonportable report output path",
        )?;
    }
    Ok(())
}

// Component order makes every colliding spelling or file/directory pair adjacent.
fn distinct(paths: &mut [&str]) -> Result<()> {
    paths.sort_by_cached_key(|s| s.to_ascii_lowercase().replace('/', "\0"));
    for (a, b) in paths.iter().zip(paths.iter().skip(1)) {
        let mut distinct = false;
        for (left, right) in a.split('/').zip(b.split('/')) {
            if left != right {
                distinct = !left.eq_ignore_ascii_case(right);
                break;
            }
        }
        require(distinct, "Colliding report output path")?;
    }
    Ok(())
}

type Inventory<'a> = BTreeMap<&'a str, &'a Value>;

fn inventory<'a>(root: &'a Value, prefix: &str, sources: &Inventory<'_>) -> Result<Inventory<'a>> {
    let mut payloads = BTreeMap::new();
    let index = format!("{prefix}regen-site.json");
    let mut paths = vec![index.as_str()];
    let mut ids = BTreeSet::new();
    let mut add = |row: &'a Value| -> Result<(&'a str, &'a Value)> {
        let path = row.string("destination")?;
        portable(path)?;
        require(
            path.starts_with(prefix),
            "Page escapes declared serving mount",
        )?;
        paths.push(path);
        let artifact = row.field("artifact")?;
        require(
            ids.insert(artifact.artifact()?),
            "Duplicate payload identity",
        )?;
        Ok((path, artifact))
    };
    for row in root.rows("payloads")? {
        row.closed("destination artifact")?;
        let (path, artifact) = add(row)?;
        let expected = format!("site-{}", hash(path.as_bytes()));
        require(
            artifact.string("id")? == expected
                && artifact.string("role")? == expected
                && !sources.contains_key(expected.as_str()),
            "Mixed report output artifact identity",
        )?;
        payloads.insert(path, artifact);
    }
    let declaration = root.field("static_inventory")?;
    if !declaration.is_null() {
        declaration.closed("source inventory fulfillment")?;
        let source = declaration.field("source")?;
        require(
            declaration.string("fulfillment")? == "declared_not_observed"
                && sources.get(source.artifact()?) == Some(&source)
                && root.rows("resources")?.iter().any(|r| {
                    r.get("artifact") == Some(source)
                        && r.get("kind").and_then(Value::as_str) == Some("static_inventory")
                }),
            "Unbound external static declaration",
        )?;
        let external = declaration.field("inventory")?;
        external.closed("format entries")?;
        require(
            external.string("format")? == "regen.site-static-inventory/1",
            "Invalid external static inventory",
        )?;
        for row in external.rows("entries")? {
            row.closed("destination artifact fragments")?;
            add(row)?;
            for fragment in row.field("fragments")?.list()? {
                require(
                    !fragment.text()?.is_empty(),
                    "Invalid external static entry",
                )?;
            }
        }
    }
    distinct(&mut paths)?;
    // A copy may not double as a route or report, even with identical bytes.
    for copy in root.rows("copies")? {
        copy.closed("resource source destination output")?;
        let source = copy.field("source")?;
        let destination = copy.string("destination")?;
        let output = copy.field("output")?;
        require(
            sources.get(source.artifact()?) == Some(&source)
                && payloads.remove(destination) == Some(output)
                && output.field("profile")?.string("id")? != "regen-site-r02"
                && source.field("sha256")? == output.field("sha256")?
                && source.field("bytes")? == output.field("bytes")?
                && root.rows("resources")?.iter().any(|r| {
                    r.get("logical_name") == copy.get("resource")
                        && r.get("artifact") == Some(source)
                }),
            "Unbound resource copy",
        )?;
    }
    Ok(payloads)
}

fn sources(root: &Value) -> Result<Inventory<'_>> {
    let config = root.field("configuration")?;
    let mut records = BTreeMap::from([(config.artifact()?, config)]);
    let mut names = BTreeSet::new();
    for resource in root.rows("resources")? {
        resource.closed("logical_name kind artifact")?;
        let name = resource.string("logical_name")?;
        relative(name)?;
        require(
            names.insert(name)
                && matches!(
                    resource.string("kind")?,
                    "template"
                        | "data"
                        | "generated_data"
                        | "static_inventory"
                        | "asset"
                        | "original"
                ),
            "Ambiguous or invalid source name",
        )?;
        let artifact = resource.field("artifact")?;
        require(
            records.insert(artifact.artifact()?, artifact).is_none(),
            "Mixed source identity",
        )?;
    }
    Ok(records)
}

fn languages(root: &Value) -> Result<BTreeSet<&str>> {
    let mut codes = BTreeSet::new();
    for lang in root.rows("languages")? {
        lang.closed("code name direction data")?;
        lang.string("name")?;
        relative(lang.string("data")?)?;
        require(
            codes.insert(identity(lang.string("code")?)?)
                && matches!(lang.string("direction")?, "ltr" | "rtl"),
            "Ambiguous report language",
        )?;
    }
    Ok(codes)
}

fn pages(
    root: &Value,
    prefix: &str,
    payloads: &Inventory<'_>,
    sources: &Inventory<'_>,
) -> Result<()> {
    let codes = languages(root)?;
    let mut routes = BTreeMap::new();
    for route in root.rows("routes")? {
        route.closed("translation_id language route destination canonical url media_type")?;
        for key in ["route", "canonical", "url"] {
            route.string(key)?;
        }
        let destination = route.string("destination")?;
        let payload = payloads
            .get(destination)
            .ok_or(Refusal("Unbound page route"))?;
        // The inventory has already checked the artifact's media type and length.
        require(
            route.string("media_type")? == payload.string("media_type")?,
            "Page route media type differs from payload",
        )?;
        let key = (route.string("translation_id")?, route.string("language")?);
        require(
            routes.insert(key, destination).is_none(),
            "Ambiguous page route",
        )?;
    }
    let mut paths = BTreeSet::new();
    let mut shards = BTreeSet::new();
    for entry in root.rows("page_reports")? {
        entry.closed("id translation_id language destination source_ids report")?;
        let id = identity(entry.string("id")?)?;
        let language = entry.string("language")?;
        let destination = entry.string("destination")?;
        let route = (identity(entry.string("translation_id")?)?, language);
        require(
            codes.contains(language)
                && routes.remove(&route) == Some(destination)
                && !shards.contains(destination)
                && paths.insert(destination),
            "Invalid or ambiguous page index",
        )?;
        let mut ids = BTreeSet::new();
        for value in entry.rows("source_ids")? {
            let key = value.text()?;
            require(
                sources.contains_key(key) && ids.insert(key),
                "Invalid source page locator",
            )?;
        }
        let report = entry.field("report")?;
        report.closed("destination artifact")?;
        let path = report.string("destination")?;
        let artifact = report.field("artifact")?;
        require(
            path == format!("{prefix}regen-site-pages/{id}.json")
                && !paths.contains(path)
                && shards.insert(path)
                && payloads.get(path) == Some(&artifact)
                && artifact.string("media_type")? == "application/json"
                && artifact.field("bytes")?.number()? <= LIMIT as u64,
            "Unbound page report inventory",
        )?;
        let profile = artifact.field("profile")?;
        require(
            profile.string("id")? == "regen-site-r02"
                && profile.string("version")? == "2.0.0"
                && profile.string("sha256")? == PROFILE,
            "Mixed page report profile",
        )?;
    }
    for (path, artifact) in payloads {
        require(
            artifact.field("profile")?.string("id")? != "regen-site-r02" || shards.contains(path),
            "Incomplete report inventory join",
        )?;
    }
    require(routes.is_empty(), "Unbound page route")
}

#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct Site {
    root: Value,
    id: String,
    page: usize,
    full: bool,
    output_len: u64,
    report: String,
    shard: String,
    size: usize,
    digest: String,
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Site {
    /// Check the entire inventory; return only the selected, mount-relative shard path.
    /// # Errors
    /// Refuses unbound HTML, inconsistent records and ambiguous or nonportable paths.
    pub fn read(bytes: &[u8], html: &[u8], pathname: &str, index_path: &str) -> Result<Site> {
        require(html.len() <= LIMIT, "Source bytes exceed limit")?;
        Self::from_observation(bytes, &hash(html), html.len(), pathname, index_path)
    }

    /// Bind an exact browser observation without transferring the HTML.
    /// # Errors
    /// Refuses invalid measurements, unsafe URL paths or an inconsistent index.
    pub fn observed(
        index_bytes: &[u8],
        sha256: &str,
        bytes: f64,
        pathname: &str,
        index_path: &str,
    ) -> Result<Site> {
        let length = crate::editor::byte_count(bytes)?;
        Self::from_observation(index_bytes, sha256, length, pathname, index_path)
    }

    fn from_observation(
        bytes: &[u8],
        sha256: &str,
        length: usize,
        pathname: &str,
        index_path: &str,
    ) -> Result<Site> {
        require(
            wire::digest(sha256) && pathname.starts_with('/') && pathname.len() <= 8192,
            "Invalid page observation",
        )?;
        relative(
            index_path
                .strip_prefix('/')
                .ok_or(Refusal("Invalid report locator"))?,
        )?;
        let root = wire::parse(bytes)?;
        root.closed("format site_id configuration generation mode mount static_inventory languages resources copies routes page_reports payloads")?;
        require(
            root.string("format")? == "regen.site-report/2"
                && matches!(root.string("mode")?, "offline" | "deployed"),
            "Unsupported site report",
        )?;
        let id = identity(root.string("site_id")?)?.to_owned();
        let full = root.field("generation")?.generation(true)?;
        let mount = root.string("mount")?;
        let prefix = if mount.is_empty() {
            String::new()
        } else {
            portable(mount)?;
            format!("{mount}/")
        };
        let base = index_path
            .strip_suffix(&format!("{prefix}regen-site.json"))
            .filter(|p| p.ends_with('/'))
            .ok_or(Refusal(
                "Report location differs from declared serving mount",
            ))?;
        let path = pathname
            .strip_prefix(base)
            .ok_or(Refusal("Page escapes declared serving mount"))?;
        let destination = if pathname.ends_with('/') {
            format!("{path}index.html")
        } else {
            path.to_owned()
        };
        let artifacts = sources(&root)?;
        let payloads = inventory(&root, &prefix, &artifacts)?;
        pages(&root, &prefix, &payloads, &artifacts)?;
        let (page, entry) = root
            .rows("page_reports")?
            .iter()
            .enumerate()
            .find(|(_, e)| e.get("destination").and_then(Value::as_str) == Some(&destination))
            .ok_or(Refusal("Page identity is ambiguous"))?;
        let payload = payloads
            .get(destination.as_str())
            .ok_or(Refusal("Unbound page"))?;
        require(
            payload.string("media_type")? == "text/html",
            "Selected page is not HTML",
        )?;
        let output_len = length as u64;
        require(
            payload.field("bytes")?.number()? == output_len && payload.string("sha256")? == sha256,
            "Page generation differs from report",
        )?;
        let report = entry.field("report")?;
        let shard = report
            .string("destination")?
            .strip_prefix(&prefix)
            .ok_or(Refusal("Invalid report mount"))?
            .to_owned();
        let artifact = report.field("artifact")?;
        let size = usize::try_from(artifact.field("bytes")?.number()?)
            .map_err(|_overflow| Refusal("Report exceeds limit"))?;
        let digest = artifact.string("sha256")?.to_owned();
        Ok(Self {
            root,
            id,
            page,
            full,
            output_len,
            report: hash(bytes),
            shard,
            size,
            digest,
        })
    }
    #[must_use]
    pub fn id(&self) -> String {
        self.id.clone()
    }
    #[must_use]
    pub fn shard(&self) -> String {
        self.shard.clone()
    }
    #[must_use]
    pub fn size(&self) -> usize {
        self.size
    }
    #[must_use]
    pub fn report(&self) -> String {
        self.report.clone()
    }
    #[must_use]
    pub fn digest(&self) -> String {
        self.digest.clone()
    }

    /// Verify the original wire bytes before interpreting any table references.
    /// # Errors
    /// Refuses swapped, truncated, malformed or inconsistent shards.
    pub fn bind(self, bytes: &[u8], dom_hash: &str, same_marker: bool) -> Result<Page> {
        self.bind_page(bytes, dom_hash, same_marker, None)
    }

    /// Join the private catalog to the observed site before selecting a page.
    /// # Errors
    /// Refuses a different index, source, route or invalid native target.
    pub fn bind_editor(self, bytes: &[u8], dom_hash: &str, catalog: &Catalog) -> Result<Page> {
        require(
            catalog.proposals.string("site_id")? == self.id
                && catalog.proposals.field("report")?.string("sha256")? == self.report,
            "The catalog belongs to another report. Reattach the current catalog.",
        )?;
        if !catalog.markdown.is_empty() {
            crate::markdown::check_index(
                &catalog.markdown,
                &self.root,
                catalog.proposals.rows("sources")?,
            )?;
        }
        self.bind_page(bytes, dom_hash, true, Some(catalog))
    }
}

impl Site {
    fn bind_page(
        self,
        bytes: &[u8],
        dom_hash: &str,
        same_marker: bool,
        catalog: Option<&Catalog>,
    ) -> Result<Page> {
        require(
            bytes.len() == self.size && hash(bytes) == self.digest,
            "Page report bytes differ from native index",
        )?;
        let entry = self
            .root
            .rows("page_reports")?
            .get(self.page)
            .ok_or(Refusal("Missing page entry"))?;
        let body = wire::parse(bytes)?;
        body.closed(
            "format site_id configuration generation sources profiles spans origins strings page",
        )?;
        require(
            body.string("format")? == "regen.site-page-report/3"
                && body.field("site_id")? == self.root.field("site_id")?
                && body.field("configuration")? == self.root.field("configuration")?
                && body.field("generation")?.generation(false)? == self.full,
            "Mixed site page report",
        )?;
        Page::decode(
            &self.root,
            entry,
            &body,
            self.output_len,
            (dom_hash, same_marker),
            bytes.len(),
            catalog,
        )
    }
}
