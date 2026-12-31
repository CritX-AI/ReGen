// SPDX-License-Identifier: Apache-2.0
//! Assets and exact files: where each is installed, and the bytes a fragment
//! check may need. A caller that copies them itself (`Copies`) hands over
//! their final destinations, lengths and digests; their bytes never reach the
//! renderer, except one file parsed for a fragment a page links to.
use super::{
    AssetAddresses, BTreeMap, Config, CopiedImage, Error, Limits, Resource, ResourceKind, Result,
    composition, images, invalid, routes,
};

/// One file the caller stages and installs through its own byte path.
#[derive(Clone, Debug)]
pub struct CopiedFile {
    /// The logical resource name the configuration declares.
    pub resource: String,
    /// Final destination in the output, with the mount and any content address.
    pub destination: String,
    pub media_type: String,
    pub length: u64,
    /// SHA-256 of the staged bytes, lowercase hexadecimal.
    pub sha256: String,
}

/// Reads the bytes of one copied file for a fragment check, at most `maximum`.
pub type MarkupReader<'a> = dyn Fn(&CopiedFile, u64) -> Result<Vec<u8>> + 'a;

/// Assets, exact files and image variants staged by the caller.
pub struct Copies<'a> {
    /// In the order of the configuration's `assets`.
    pub assets: Vec<CopiedFile>,
    /// In the order of the configuration's `files`.
    pub files: Vec<CopiedFile>,
    /// By recipe name, with rows in the recipe's declared original order.
    pub images: BTreeMap<String, Vec<CopiedImage>>,
    /// Mounted directory of the asset group, ending in `/`: `assets/` or
    /// `assets/<digest>/`.
    pub asset_root: String,
    pub markup: &'a MarkupReader<'a>,
    /// First source CSS declaration that keeps page text whitespace.
    pub whitespace_guard: Option<(String, usize)>,
}
impl std::fmt::Debug for Copies<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Copies")
            .field("assets", &self.assets.len())
            .field("files", &self.files.len())
            .field("images", &self.images.len())
            .field("asset_root", &self.asset_root)
            .finish_non_exhaustive()
    }
}

/// The versioned domain of an asset group digest.
pub const ASSET_GROUP_DOMAIN: &[u8] = b"regen.asset-group/1\n";

#[cfg(test)]
thread_local! {
    pub(crate) static GROUP_HASHES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The digest that names an asset group: SHA-256 over the versioned domain and
/// the bytewise-sorted tuples of logical destination, length and SHA-256 of
/// each asset, each field framed by its length as eight big-endian bytes.
#[must_use]
pub fn asset_group_digest(entries: &[(&str, u64, &str)]) -> String {
    #[cfg(test)]
    GROUP_HASHES.with(|n| n.set(n.get() + 1));
    let mut sorted: Vec<_> = entries.to_vec();
    sorted.sort_unstable_by(|a, b| {
        (a.0.as_bytes(), a.1, a.2.as_bytes()).cmp(&(b.0.as_bytes(), b.1, b.2.as_bytes()))
    });
    let mut hash = regen_core::StreamHasher::default();
    hash.update(ASSET_GROUP_DOMAIN);
    hash.update(&(sorted.len() as u64).to_be_bytes());
    for (destination, length, sha256) in sorted {
        hash.update(&(destination.len() as u64).to_be_bytes());
        hash.update(destination.as_bytes());
        hash.update(&8u64.to_be_bytes());
        hash.update(&length.to_be_bytes());
        hash.update(&(sha256.len() as u64).to_be_bytes());
        hash.update(sha256.as_bytes());
    }
    hash.finish()
}

/// The mount-relative destination of an asset declared at `destination`
/// (`assets/…`) when the group is published under `digest`.
#[must_use]
pub fn addressed(destination: &str, digest: Option<&str>) -> String {
    match (digest, destination.strip_prefix("assets/")) {
        (Some(digest), Some(rest)) => format!("assets/{digest}/{rest}"),
        _ => destination.to_owned(),
    }
}

/// Refuse an exact file destination that is not a plain portable file path
/// relative to the mount, or that overlaps the asset namespace or private state.
///
/// # Errors
/// Names the entry and the rule it breaks.
pub fn check_files(config: &Config) -> Result<()> {
    for file in &config.files {
        let destination = &file.destination;
        let first = destination.split('/').next().unwrap_or("");
        let reason = if destination.starts_with('/') || destination.contains('\\') {
            Some("must be relative to the mount")
        } else if destination.contains('%') {
            Some("must not contain encoded characters")
        } else if destination
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        {
            Some("must be a portable relative file path without empty, '.' or '..' segments")
        } else if !regen_core::portable_path(destination) {
            Some(
                "must be a portable relative file path: letters, digits, '.', '-', '_' and '/' between segments",
            )
        } else if first.eq_ignore_ascii_case("assets") {
            Some("must stay outside the assets/ namespace; declare the file as an asset there")
        } else if first.eq_ignore_ascii_case(".regen") {
            Some("must stay outside the private .regen directory")
        } else if ["regen-site-pages", "regen-site.json", "offline-packet.json"]
            .iter()
            .any(|name| first.eq_ignore_ascii_case(name))
        {
            Some("has a collision with a reserved record path")
        } else {
            None
        };
        if let Some(reason) = reason {
            return Err(invalid(format!(
                "files entry {:?} destination {destination:?} {reason}",
                file.resource
            )));
        }
    }
    Ok(())
}

/// Check the logical collision domain before a processor reads any staged input.
/// Content addressing inserts the same directory in every asset path.
///
/// # Errors
/// Refuses a destination collision or an asset outside the reserved namespace.
pub fn check_processing_destinations(config: &Config, limits: &Limits) -> Result<()> {
    let (_, _, routes) = routes::routes(config, limits)?;
    let mut paths = routes::Paths::default();
    for route in routes {
        paths.insert(&route.destination)?;
    }
    for asset in &config.assets {
        if !asset.destination.starts_with("assets/") {
            return Err(invalid("assets must use the reserved assets/ namespace"));
        }
        paths.insert(&composition::mounted(config, &asset.destination))?;
    }
    for file in &config.files {
        paths.insert(&composition::mounted(config, &file.destination))?;
    }
    for reserved in [
        "sitemap.xml",
        "regen-site.json",
        "regen-site-pages",
        "offline-packet.json",
    ] {
        paths.insert(&composition::mounted(config, reserved))?;
    }
    images::plan(config, &composition::mounted(config, "assets/"), &mut paths)
}

/// Where one asset or exact file is installed, and where its bytes are.
pub(super) struct Placed<'a> {
    pub(super) resource: &'a str,
    pub(super) destination: String,
    pub(super) media_type: String,
    /// In-memory resource (artifact identity and bytes), when the renderer
    /// delivers this file as a product.
    pub(super) source: Option<&'a Resource<'a>>,
    /// The caller's staged file, when the caller copies it.
    pub(super) copied: Option<&'a CopiedFile>,
}

pub(super) struct Placement<'a> {
    pub(super) assets: Vec<Placed<'a>>,
    pub(super) files: Vec<Placed<'a>>,
    pub(super) images: BTreeMap<&'a str, images::PlacedRecipe<'a>>,
    /// Mounted directory of the asset group, ending in `/`.
    pub(super) asset_root: String,
}
impl Placement<'_> {
    pub(super) fn all(&self) -> impl Iterator<Item = &Placed<'_>> {
        self.assets.iter().chain(&self.files)
    }
    pub(super) fn image_destinations(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.images.values().flat_map(|recipe| {
            recipe.originals.iter().flat_map(move |row| {
                row.variants
                    .iter()
                    .map(move |(destination, _)| (destination.as_str(), recipe.media_type))
            })
        })
    }
    /// Final destinations of every asset, exact file and emitted image variant.
    pub(super) fn destinations(&self) -> Vec<String> {
        self.all()
            .map(|p| p.destination.clone())
            .chain(
                self.image_destinations()
                    .map(|(destination, _)| destination.to_owned()),
            )
            .collect()
    }
}

/// Place every asset and exact file: from the caller's copies when given,
/// otherwise from in-memory resources of kind asset.
pub(super) fn place<'a>(
    config: &'a Config,
    resources: &'a [Resource<'a>],
    copies: Option<&'a Copies<'a>>,
) -> Result<Placement<'a>> {
    check_files(config)?;
    for asset in &config.assets {
        if !asset.destination.starts_with("assets/") {
            return Err(invalid("assets must use the reserved assets/ namespace"));
        }
    }
    if let Some(copies) = copies {
        return place_copied(config, copies);
    }
    let by_name: BTreeMap<&str, &Resource<'_>> = resources
        .iter()
        .filter(|r| r.kind == ResourceKind::Asset)
        .map(|r| (r.name, r))
        .collect();
    let find = |name: &str| {
        by_name
            .get(name)
            .copied()
            .ok_or_else(|| Error::missing(format!("undeclared site resource {name}")))
    };
    let digest = if config.asset_addresses == AssetAddresses::Content {
        let mut entries = Vec::with_capacity(config.assets.len());
        for asset in &config.assets {
            let source = find(&asset.resource)?;
            entries.push((
                asset.destination.as_str(),
                source.artifact.len(),
                source.artifact.digest(),
            ));
        }
        Some(asset_group_digest(&entries))
    } else {
        None
    };
    let mut assets = Vec::with_capacity(config.assets.len());
    for asset in &config.assets {
        let source = find(&asset.resource)?;
        assets.push(Placed {
            resource: &asset.resource,
            destination: composition::mounted(
                config,
                &addressed(&asset.destination, digest.as_deref()),
            ),
            media_type: source.artifact.media_type().to_owned(),
            source: Some(source),
            copied: None,
        });
    }
    let mut files = Vec::with_capacity(config.files.len());
    for file in &config.files {
        let source = find(&file.resource)?;
        files.push(Placed {
            resource: &file.resource,
            destination: composition::mounted(config, &file.destination),
            media_type: source.artifact.media_type().to_owned(),
            source: Some(source),
            copied: None,
        });
    }
    Ok(Placement {
        assets,
        files,
        images: BTreeMap::new(),
        asset_root: composition::mounted(config, &addressed("assets/", digest.as_deref())),
    })
}

fn place_copied<'a>(config: &'a Config, copies: &'a Copies<'a>) -> Result<Placement<'a>> {
    let digest = (config.asset_addresses == AssetAddresses::Content).then(|| {
        let entries: Vec<_> = config
            .assets
            .iter()
            .zip(&copies.assets)
            .map(|(a, c)| (a.destination.as_str(), c.length, c.sha256.as_str()))
            .chain(copies.images.values().flatten().flat_map(|row| {
                row.variants.iter().map(|variant| {
                    (
                        variant.destination.as_str(),
                        variant.length,
                        variant.sha256.as_str(),
                    )
                })
            }))
            .collect();
        asset_group_digest(&entries)
    });
    if copies.assets.len() != config.assets.len()
        || copies.files.len() != config.files.len()
        || copies.asset_root
            != composition::mounted(config, &addressed("assets/", digest.as_deref()))
        || config.assets.iter().zip(&copies.assets).any(|(a, c)| {
            a.resource != c.resource
                || c.destination
                    != composition::mounted(config, &addressed(&a.destination, digest.as_deref()))
        })
        || config.files.iter().zip(&copies.files).any(|(f, c)| {
            f.resource != c.resource
                || c.destination != composition::mounted(config, &f.destination)
        })
    {
        return Err(invalid(
            "copied files differ from the configuration's assets and files",
        ));
    }
    let placed = |copied: &'a CopiedFile| Placed {
        resource: &copied.resource,
        destination: copied.destination.clone(),
        media_type: copied.media_type.clone(),
        source: None,
        copied: Some(copied),
    };
    Ok(Placement {
        assets: copies.assets.iter().map(placed).collect(),
        files: copies.files.iter().map(placed).collect(),
        images: images::place(config, &copies.images, &copies.asset_root)?,
        asset_root: copies.asset_root.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::GROUP_HASHES;
    use crate::site::*;

    const SVG: &[u8] =
        br#"<svg xmlns="http://www.w3.org/2000/svg"><symbol id="star"></symbol></svg>"#;
    const CSS: &[u8] = b"body{color:#000}";
    const HEADERS: &[u8] = b"/*\n  X-Frame-Options: DENY\n";

    fn site(assets: &str, files: &str, addresses: &str) -> Vec<u8> {
        format!(r#"{{"format":"regen.site-config/1","site_id":"copies","site":{{"title":"Copies","base_url":"https://example.org","default_language":"en"}},"languages":[{{"code":"en","name":"English","direction":"ltr","data":"values.json"}}],"pages":[{{"language":"en","translation_id":"home","slug":"","template":"page.html","data":"values.json"}}],"shared":"values.json","assets":[{assets}],"files":[{files}],{addresses}"mode":"deployed","adapted_origins":[]}}"#).into_bytes()
    }
    const ASSETS: &str = r#"{"resource":"style.css","destination":"assets/style.css"},{"resource":"icons.svg","destination":"assets/icons.svg"}"#;
    const FILES: &str = r#"{"resource":"headers","destination":"_headers"}"#;
    const TEMPLATE: &[u8] = br#"<!doctype html><html><head><title>{{ page.title }}</title><link rel="stylesheet" href="{{ assets['style.css'] }}"></head><body><a href="{{ asset_base }}/icons.svg#star">star</a></body></html>"#;
    const VALUES: &[u8] = br#"{"title":"Copies","description":"Copied files"}"#;
    const IMAGES: &str = r#""images":[{"name":"gallery","originals":["media/photo.jpg"],"destination":"assets/assets/gallery/","widths":[480,240],"output":{"media_type":"image/png"}}],"asset_addresses":"content","mount":"docs","#;

    #[test]
    fn derive_plan_refuses_case_aliases_before_reading_sources() -> Result<()> {
        let assets = r#"{"resource":"one","destination":"assets/main.css"},{"resource":"two","destination":"assets/Main.css"}"#;
        let limits = Limits::bounded();
        let config = Config::decode(&site(assets, "", ""), &limits, &regen_core::NeverCancel)?;
        assert!(check_processing_destinations(&config, &limits).is_err());
        Ok(())
    }

    #[test]
    fn image_plan_reserves_even_a_slot_the_helper_may_not_fill() -> Result<()> {
        let assets = r#"{"resource":"one","destination":"assets/assets/gallery/Photo-480w.png"}"#;
        let limits = Limits::bounded();
        let config = Config::decode(&site(assets, "", IMAGES), &limits, &regen_core::NeverCancel)?;
        let error = check_processing_destinations(&config, &limits)
            .err()
            .ok_or_else(|| invalid("accepted a collision with a potentially unused slot"))?;
        assert!(
            error.message.contains("photo-480w.png") && error.message.contains("collision"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn capped_image_uses_declared_path_and_effective_size_in_both_context_paths() -> Result<()> {
        let limits = Limits::bounded();
        let mut config = Config::decode(&site("", "", IMAGES), &limits, &regen_core::NeverCancel)?;
        let sha256 = regen_core::sha256(b"variant");
        let destination = "assets/assets/gallery/photo-240w.png";
        let digest = asset_group_digest(&[(destination, 7, &sha256)]);
        let copies = Copies {
            assets: Vec::new(),
            files: Vec::new(),
            images: BTreeMap::from([(
                "gallery".into(),
                vec![CopiedImage {
                    original: "media/photo.jpg".into(),
                    width: 128,
                    height: 64,
                    variants: vec![CopiedImageVariant {
                        destination: destination.into(),
                        width: 128,
                        height: 64,
                        length: 7,
                        sha256,
                    }],
                }],
            )]),
            asset_root: format!("docs/assets/{digest}/"),
            markup: &|_, _| Err(invalid("image bytes must stay on the copy path")),
            whitespace_guard: None,
        };
        let template = br#"<!doctype html><title>x</title>{% for photo in images.gallery %}{% for variant in photo.variants %}<img alt="{{ photo.original }}" src="{{ variant.url }}" srcset="{{ variant.url }} {{ variant.width }}w" width="{{ photo.width }}" height="{{ variant.height }}" data-type="{{ variant.type }}">{% endfor %}{% endfor %}"#;
        for (mode, prefix) in [(Mode::Deployed, "&#x2F;docs&#x2F;"), (Mode::Offline, "")] {
            config.mode = mode;
            let fixture =
                fixture_template(crate::json(&config, limits.control_bytes)?, false, template)?;
            collection_tests::COUNTS.take();
            let plain = render_with(&fixture, Some(&copies), &Generation::site(&limits, false))?;
            let contexts = collection_tests::COUNTS.take().contexts;
            let recorded = render_with(&fixture, Some(&copies), &Generation::site(&limits, true))?;
            assert_eq!(contexts, collection_tests::COUNTS.take().contexts);
            assert!(
                plain
                    .iter()
                    .map(|p| (&p.destination, &p.bytes))
                    .eq(recorded.iter().map(|p| (&p.destination, &p.bytes)))
            );
            let page = plain
                .iter()
                .find(|p| p.destination == "docs/index.html")
                .ok_or_else(|| Error::missing("image fixture page"))?;
            let page = String::from_utf8_lossy(&page.bytes);
            assert!(page.contains(&format!(
                r#"srcset="{prefix}assets&#x2F;{digest}&#x2F;assets&#x2F;gallery&#x2F;photo-240w.png 128w""#
            )), "{page}");
            assert_eq!(page.matches("<img ").count(), 1);
        }
        Ok(())
    }

    struct Fixture {
        config: Vec<u8>,
        artifacts: Vec<(&'static str, ResourceKind, ArtifactStorage, &'static [u8])>,
        config_artifact: ArtifactStorage,
    }
    fn fixture(config: Vec<u8>, in_memory: bool) -> Result<Fixture> {
        fixture_template(config, in_memory, TEMPLATE)
    }
    fn fixture_template(
        config: Vec<u8>,
        in_memory: bool,
        template: &'static [u8],
    ) -> Result<Fixture> {
        let profiles = regen_core::sha256(regen_core::PROFILES_BYTES);
        let capture = |id: &str, media: &str, profile: BindingStorage, bytes: &[u8]| {
            ArtifactStorage::capture(id, "source", media, profile, bytes)
        };
        let opaque = BindingStorage::new("asset-inventory-and-opaque-copy", "1.0.0", &profiles)?;
        let mut artifacts = vec![
            (
                "values.json",
                ResourceKind::Data,
                capture("values", "application/json", json_profile()?, VALUES)?,
                VALUES,
            ),
            (
                "page.html",
                ResourceKind::Template,
                capture(
                    "page",
                    "text/x-tera",
                    BindingStorage::new("tera-pinned-renderer", "1.0.0", &profiles)?,
                    template,
                )?,
                template,
            ),
        ];
        if in_memory {
            for (name, media, bytes) in [
                ("style.css", "text/css", CSS),
                ("icons.svg", "image/svg+xml", SVG),
                ("headers", "application/octet-stream", HEADERS),
            ] {
                artifacts.push((
                    name,
                    ResourceKind::Asset,
                    capture(
                        &format!("a-{}", name.replace('.', "-")),
                        media,
                        opaque.clone(),
                        bytes,
                    )?,
                    bytes,
                ));
            }
        }
        let config_artifact = capture(
            "config",
            "application/json",
            BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?,
            &config,
        )?;
        Ok(Fixture {
            config,
            artifacts,
            config_artifact,
        })
    }
    fn render(fixture: &Fixture, copies: Option<&Copies<'_>>) -> Result<Vec<Product>> {
        render_with(
            fixture,
            copies,
            &Generation::site(&Limits::bounded(), false),
        )
    }
    fn render_with(
        fixture: &Fixture,
        copies: Option<&Copies<'_>>,
        generation: &Generation,
    ) -> Result<Vec<Product>> {
        let resources: Vec<_> = fixture
            .artifacts
            .iter()
            .map(|(name, kind, artifact, bytes)| Resource {
                name,
                kind: *kind,
                artifact,
                bytes,
            })
            .collect();
        let mut products = Vec::new();
        render_copied(
            Resource {
                name: "site.json",
                kind: ResourceKind::Data,
                artifact: &fixture.config_artifact,
                bytes: &fixture.config,
            },
            &resources,
            generation,
            copies,
            &regen_core::NeverCancel,
            &mut |product| {
                products.push(product);
                Ok(())
            },
            None,
        )?;
        Ok(products)
    }
    fn copied(resource: &str, destination: &str, media: &str, bytes: &[u8]) -> CopiedFile {
        CopiedFile {
            resource: resource.into(),
            destination: destination.into(),
            media_type: media.into(),
            length: bytes.len() as u64,
            sha256: regen_core::sha256(bytes),
        }
    }

    #[test]
    fn copied_files_are_no_product_and_only_linked_markup_is_read() -> Result<()> {
        let fixture = fixture(site(ASSETS, FILES, ""), false)?;
        let reads = std::cell::Cell::new(0);
        let markup = |file: &CopiedFile, _: u64| {
            reads.set(reads.get() + 1);
            assert_eq!(file.resource, "icons.svg");
            Ok(SVG.to_vec())
        };
        let copies = Copies {
            assets: vec![
                copied("style.css", "assets/style.css", "text/css", CSS),
                copied("icons.svg", "assets/icons.svg", "image/svg+xml", SVG),
            ],
            files: vec![copied(
                "headers",
                "_headers",
                "application/octet-stream",
                HEADERS,
            )],
            images: BTreeMap::new(),
            asset_root: "assets/".into(),
            whitespace_guard: None,
            markup: &markup,
        };
        GROUP_HASHES.with(|n| n.set(0));
        let products = render(&fixture, Some(&copies))?;
        let destinations: Vec<_> = products.iter().map(|p| p.destination.as_str()).collect();
        assert_eq!(destinations, ["index.html", "sitemap.xml"]);
        let page = String::from_utf8_lossy(&products[0].bytes).into_owned();
        // Template values are escaped for HTML: `/` is written `&#x2F;`.
        assert!(
            page.contains(r#"href="&#x2F;assets&#x2F;style.css""#),
            "{page}"
        );
        assert_eq!(reads.get(), 1);
        // Stable addresses compute no group hash.
        assert_eq!(GROUP_HASHES.with(std::cell::Cell::get), 0);
        let mut misplaced = copies.files.clone();
        "old-headers".clone_into(
            &mut misplaced
                .first_mut()
                .ok_or_else(|| Error::missing("copy fixture"))?
                .destination,
        );
        let stale = Copies {
            assets: copies.assets.clone(),
            files: misplaced,
            images: BTreeMap::new(),
            asset_root: copies.asset_root.clone(),
            whitespace_guard: None,
            markup: &markup,
        };
        assert!(render(&fixture, Some(&stale)).is_err());
        // The fragment must exist in the copied bytes the renderer was given.
        let missing = |_: &CopiedFile, _: u64| {
            Ok(b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_vec())
        };
        let changed = Copies {
            assets: vec![
                copied("style.css", "assets/style.css", "text/css", CSS),
                copied(
                    "icons.svg",
                    "assets/icons.svg",
                    "image/svg+xml",
                    b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
                ),
            ],
            files: copies.files.clone(),
            images: BTreeMap::new(),
            asset_root: "assets/".into(),
            whitespace_guard: None,
            markup: &missing,
        };
        let error = render(&fixture, Some(&changed))
            .err()
            .ok_or_else(|| Error::missing("accepted"))?;
        assert!(
            error.message.contains("assets/icons.svg#star"),
            "{}",
            error.message
        );
        // Bytes that differ from the staged digest are never parsed as the copy.
        let other = |_: &CopiedFile, _: u64| Ok(SVG.iter().rev().copied().collect());
        let wrong = Copies {
            markup: &other,
            assets: copies.assets.clone(),
            files: copies.files.clone(),
            images: BTreeMap::new(),
            asset_root: "assets/".into(),
            whitespace_guard: None,
        };
        let error = render(&fixture, Some(&wrong))
            .err()
            .ok_or_else(|| Error::missing("accepted"))?;
        assert_eq!(error.code, "changed_source");
        Ok(())
    }

    #[test]
    fn two_copy_kinds_share_the_copy_ceiling_not_the_generated_ceiling() -> Result<()> {
        let mut limits = Limits {
            resources: regen_core::capacity::RESERVE + 4,
            artifacts: regen_core::capacity::RESERVE + 4,
            outputs: 1,
            ..Limits::bounded()
        };
        let assets = r#"{"resource":"icons.svg","destination":"assets/icons.svg"}"#;
        let config = Config::decode(&site(assets, FILES, ""), &limits, &regen_core::NeverCancel)?;
        let copies = Copies {
            assets: vec![copied(
                "icons.svg",
                "assets/icons.svg",
                "image/svg+xml",
                SVG,
            )],
            files: vec![copied(
                "headers",
                "_headers",
                "application/octet-stream",
                HEADERS,
            )],
            images: BTreeMap::new(),
            asset_root: "assets/".into(),
            markup: &|_, _| Err(invalid("a plan must not read copied bytes")),
            whitespace_guard: None,
        };
        let plan = plan_outputs_copied(
            &config,
            &[],
            &Generation::site(&limits, false).with_hosted_sitemap(),
            Some(&copies),
        )?;
        assert_eq!(
            plan.iter()
                .map(|p| p.destination.as_str())
                .collect::<Vec<_>>(),
            ["index.html"]
        );
        limits.resources -= 2;
        limits.artifacts -= 2;
        let Err(error) = plan_outputs_copied(
            &config,
            &[],
            &Generation::site(&limits, false).with_hosted_sitemap(),
            Some(&copies),
        ) else {
            return Err(invalid(
                "a second copied path exceeded the lower copy ceiling but was admitted",
            ));
        };
        for part in [
            "copied site files",
            "observed 2",
            "allowed 1",
            "--capacity bounded",
        ] {
            assert!(error.message.contains(part), "{error}");
        }
        Ok(())
    }

    #[test]
    fn copied_fragment_targets_share_no_aggregate_parse_buffer() -> Result<()> {
        let limits = Limits {
            memory_bytes: 16 << 20,
            ..Limits::bounded()
        };
        let mut bytes = SVG.to_vec();
        bytes.resize(56 << 10, b' ');
        let assets: Vec<_> = (0..40)
            .map(|i| {
                let name = format!("{i}.svg");
                copied(&name, &format!("assets/{name}"), "image/svg+xml", &bytes)
            })
            .collect();
        let entries = assets
            .iter()
            .map(|a| {
                format!(
                    r#"{{"resource":"{}","destination":"{}"}}"#,
                    a.resource, a.destination
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let fixture = fixture_template(site(&entries, "", ""), false,
            br#"<!doctype html><title>x</title>{% for name, url in assets %}<a href="{{ url }}#star">x</a><a href="{{ url }}#star">again</a>{% endfor %}"#)?;
        assert!(
            assets.iter().map(|a| a.length).sum::<u64>()
                > site_accounting::fragment_parse_bytes(&limits)
        );
        let reads = std::cell::Cell::new(0);
        let copies = Copies {
            assets,
            files: Vec::new(),
            images: BTreeMap::new(),
            asset_root: "assets/".into(),
            whitespace_guard: None,
            markup: &|file, bound| {
                assert!(file.length <= bound);
                reads.set(reads.get() + 1);
                Ok(bytes.clone())
            },
        };
        render_with(&fixture, Some(&copies), &Generation::site(&limits, false))?;
        assert_eq!(reads.get(), copies.assets.len());
        Ok(())
    }

    #[test]
    fn disk_products_can_deliver_more_than_the_memory_sink() -> Result<()> {
        let limits = Limits {
            memory_bytes: 4 << 20,
            ..Limits::bounded()
        };
        let mut config: serde_json::Value =
            serde_json::from_slice(&site("", "", "")).map_err(|e| invalid(e.to_string()))?;
        let pages = config
            .get_mut("pages")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| invalid("fixture pages"))?;
        for i in 1..16 {
            let slug = format!("page-{i}");
            pages.push(
                serde_json::json!({"language":"en","translation_id":slug,"slug":slug,
                "template":"page.html","data":"values.json"}),
            );
        }
        let fixture = fixture_template(serde_json::to_vec(&config).map_err(|e| invalid(e.to_string()))?, false,
            b"<!doctype html><title>x</title>{% for i in range(end=32) %}{% for j in range(end=32) %}0123456789012345678901234567890123456789{% endfor %}{% endfor %}")?;
        let mut generation = Generation::site(&limits, false);
        generation.disk_products = true;
        let products = render_with(&fixture, None, &generation)?;
        let delivered: u64 = products.iter().map(|p| p.bytes.len() as u64).sum();
        assert!(limits.memory_bytes / 8 < delivered && delivered <= limits.output_bytes);
        generation.disk_products = false;
        assert!(render_with(&fixture, None, &generation).is_err());
        Ok(())
    }

    #[test]
    fn copied_links_require_connected_ids_and_html_anchors() -> Result<()> {
        let fixture = fixture(site(ASSETS, "", ""), false)?;
        for (markup, present) in [
            ("<svg><a name='star'></a></svg>", false),
            ("<template><p id='star'></p></template>", false),
            ("<svg><g id='st&#97;r'></g></svg>", true),
            ("<a name='star'></a>", true),
        ] {
            let bytes = markup.as_bytes();
            let copies = Copies {
                assets: vec![
                    copied("style.css", "assets/style.css", "text/css", CSS),
                    copied("icons.svg", "assets/icons.svg", "image/svg+xml", bytes),
                ],
                files: Vec::new(),
                images: BTreeMap::new(),
                asset_root: "assets/".into(),
                whitespace_guard: None,
                markup: &|_, _| Ok(bytes.to_vec()),
            };
            let outcome = render(&fixture, Some(&copies));
            if present {
                outcome?;
            } else {
                let err = outcome
                    .err()
                    .ok_or_else(|| Error::missing("accepted inert anchor"))?;
                assert!(err.message.contains("assets/icons.svg#star"), "{err:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn copied_markup_refusal_uses_the_site_share_not_the_whole_heap() -> Result<()> {
        let bytes = vec![b' '; 5 << 20];
        let site = SiteCapacity::SITE.limits();
        let err = crate::html::match_fragments(
            &bytes,
            "book",
            &site,
            &regen_core::NeverCancel,
            &mut BTreeSet::from(["goal".into()]),
        )
        .err()
        .ok_or_else(|| Error::missing("admitted above the fragment budget"))?;
        assert!(err.message.contains("--capacity large"), "{}", err.message);
        assert!(!err.message.contains("--capacity bounded"));
        Ok(())
    }

    #[test]
    fn copied_markup_above_the_parse_bound_fails_its_link_with_a_remedy() -> Result<()> {
        let fixture = fixture(site(ASSETS, "", ""), false)?;
        let read = std::cell::Cell::new(false);
        let markup = |_: &CopiedFile, _: u64| {
            read.set(true);
            Err(invalid("read an oversized copy"))
        };
        let mut svg = copied("icons.svg", "assets/icons.svg", "image/svg+xml", SVG);
        svg.length = Limits::bounded().stream_bytes + 1;
        let copies = Copies {
            assets: vec![
                copied("style.css", "assets/style.css", "text/css", CSS),
                svg,
            ],
            files: Vec::new(),
            images: BTreeMap::new(),
            asset_root: "assets/".into(),
            whitespace_guard: None,
            markup: &markup,
        };
        let error = render(&fixture, Some(&copies))
            .err()
            .ok_or_else(|| Error::missing("accepted"))?;
        assert!(
            !read.get(),
            "reject oversized markup before reading its bytes"
        );
        assert!(
            error
                .message
                .contains("rendered link assets/icons.svg#star"),
            "{}",
            error.message
        );
        assert!(
            error
                .message
                .contains("link to the file without a fragment"),
            "{}",
            error.message
        );
        Ok(())
    }

    #[test]
    fn content_addresses_name_the_group_and_exact_files_keep_their_place() -> Result<()> {
        let fixture = fixture(site(ASSETS, FILES, r#""asset_addresses":"content","#), true)?;
        GROUP_HASHES.with(|n| n.set(0));
        let products = render(&fixture, None)?;
        assert_eq!(GROUP_HASHES.with(std::cell::Cell::get), 1);
        let digest = asset_group_digest(&[
            (
                "assets/style.css",
                CSS.len() as u64,
                &regen_core::sha256(CSS),
            ),
            (
                "assets/icons.svg",
                SVG.len() as u64,
                &regen_core::sha256(SVG),
            ),
        ]);
        let destinations: BTreeSet<_> = products.iter().map(|p| p.destination.clone()).collect();
        for expected in [
            format!("assets/{digest}/style.css"),
            format!("assets/{digest}/icons.svg"),
            "_headers".into(),
            "index.html".into(),
        ] {
            assert!(
                destinations.contains(&expected),
                "{expected} in {destinations:?}"
            );
        }
        let headers = products
            .iter()
            .find(|p| p.destination == "_headers")
            .ok_or_else(|| Error::missing("headers"))?;
        assert_eq!(headers.bytes, HEADERS);
        let page = products
            .iter()
            .find(|p| p.destination == "index.html")
            .ok_or_else(|| Error::missing("page"))?;
        assert!(
            String::from_utf8_lossy(&page.bytes)
                .contains(&format!("&#x2F;assets&#x2F;{digest}&#x2F;style.css"))
        );
        // Declaration order does not change the group's name.
        let reordered = fixture_reordered()?;
        let products = render(&reordered, None)?;
        assert!(
            products
                .iter()
                .any(|p| p.destination == format!("assets/{digest}/style.css"))
        );
        Ok(())
    }
    fn fixture_reordered() -> Result<Fixture> {
        fixture(
            site(
                r#"{"resource":"icons.svg","destination":"assets/icons.svg"},{"resource":"style.css","destination":"assets/style.css"}"#,
                FILES,
                r#""asset_addresses":"content","#,
            ),
            true,
        )
    }

    #[test]
    fn exact_file_destinations_are_refused_by_rule() -> Result<()> {
        for (destination, expected) in [
            ("index.html", "collision"),
            ("Sitemap.xml", "collision"),
            ("assets/x.txt", "outside the assets/ namespace"),
            ("ASSETS/x.txt", "outside the assets/ namespace"),
            ("../x.txt", "portable relative file path"),
            ("a//b.txt", "portable relative file path"),
            ("/x.txt", "relative to the mount"),
            (".regen/x.txt", "private .regen directory"),
            ("regen-site-pages/custom.txt", "reserved record path"),
            ("regen-site.json", "reserved record path"),
            ("offline-packet.json", "reserved record path"),
            ("a%2Fb.txt", "encoded"),
            ("con.txt", "reserved"),
            ("a b.txt", "portable relative file path"),
        ] {
            let files = format!(r#"{{"resource":"headers","destination":"{destination}"}}"#);
            let fixture = fixture(site(ASSETS, &files, ""), true)?;
            let error = render(&fixture, None)
                .err()
                .ok_or_else(|| Error::missing(destination.to_owned()))?;
            assert!(
                error.message.contains(expected),
                "{destination}: {}",
                error.message
            );
        }
        Ok(())
    }

    #[test]
    fn the_group_digest_ignores_declaration_order_and_frames_every_field() {
        let a = ("assets/a.css", 3, "aa");
        let b = ("assets/b.css", 4, "bb");
        assert_eq!(asset_group_digest(&[a, b]), asset_group_digest(&[b, a]));
        assert_ne!(
            asset_group_digest(&[a, b]),
            asset_group_digest(&[a, ("assets/b.css", 4, "bc")])
        );
        assert_ne!(
            asset_group_digest(&[a, b]),
            asset_group_digest(&[a, ("assets/c.css", 4, "bb")])
        );
        // Moving a byte between adjacent fields changes the framing, not only the text.
        assert_ne!(
            asset_group_digest(&[("assets/ab", 1, "c")]),
            asset_group_digest(&[("assets/a", 1, "bc")])
        );
        assert_eq!(
            addressed("assets/css/a.css", Some("d")),
            "assets/d/css/a.css"
        );
        assert_eq!(addressed("assets/css/a.css", None), "assets/css/a.css");
    }
}
