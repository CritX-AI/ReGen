// SPDX-License-Identifier: Apache-2.0
//! Host-private source catalogs. These bytes must never enter a served inventory.
use regen_build::host::HostRoot;
use regen_core::{
    Error, Result,
    capacity::{GenerationMode, product_bytes},
    contracts::Limits,
};
use regen_formats::json::Document;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct SourceLocator {
    pub root: String,
    pub path: String,
}

pub struct CatalogRequest<'a> {
    pub session_id: &'a str,
    pub generation: &'a str,
    pub live: bool,
    pub report_root: &'a Path,
    pub report_path: &'a str,
    pub source_roots: &'a BTreeMap<String, PathBuf>,
    pub sources: &'a BTreeMap<String, SourceLocator>,
}

/// Capture the exact installed native index and explicitly selected real originals.
/// Call only after generation acceptance; atomically publish outside HTTP custody.
/// Root declarations are proposals: an editor must independently authorize them.
/// `limits` are those of the capacity the build was selected under: the index,
/// one page report, the aggregate reports and the retained sources are bound by
/// its report ceiling and in-memory product share. Only a live development
/// catalog admits a `dev` build; a `quick` build has no page reports to bind.
pub fn create(request: &CatalogRequest<'_>, limits: &Limits) -> Result<Vec<u8>> {
    limits.validate()?;
    if !regen_core::valid_id(request.session_id) || !regen_core::valid_id(request.generation) {
        return Err(Error::invalid(
            "editor_session",
            "invalid session or generation identity",
        ));
    }
    safe(request.report_path)?;
    if request.source_roots.is_empty()
        || request.source_roots.len() > 32
        || request.sources.len() > 1024
        || request.sources.len() as u64 > limits.resources
    {
        return Err(Error::limit("editor catalog root or source population"));
    }
    let report_path = absolute_root(request.report_root)?;
    let report_host = HostRoot::authorize(&report_path)?;
    let bytes = report_host.capture(
        request.report_path,
        limits
            .report_bytes
            .min(limits.memory_bytes / 16)
            .min(product_bytes(limits)),
    )?;
    let document = Document::parse(&bytes, limits)?;
    document.root().closed(&[
        "format",
        "site_id",
        "configuration",
        "generation",
        "mode",
        "mount",
        "static_inventory",
        "languages",
        "resources",
        "copies",
        "routes",
        "page_reports",
        "payloads",
    ])?;
    if document.root().field("format")?.string()? != "regen.site-report/2"
        || !regen_core::valid_id(document.root().field("site_id")?.string()?)
    {
        return Err(Error::invalid(
            "editor_session",
            "requires an exact native site report",
        ));
    }
    if document.storage_bytes() > limits.memory_bytes / 8 {
        return Err(Error::limit("editor retained index metadata"));
    }
    let report: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| Error::invalid("editor_session", e.to_string()))?;
    let mode = generation_mode(&report["generation"])?;
    if mode == GenerationMode::Quick || (mode == GenerationMode::Dev && !request.live) {
        return Err(Error::invalid(
            "editor_tailored_build",
            format!(
                "site was generated with the tailored mode {}; regenerate with the default mode (full) for a source catalog",
                mode.name()
            ),
        ));
    }
    validate_index(&report, bytes.len() as u64, limits)?;
    let mount = report["mount"]
        .as_str()
        .ok_or_else(|| Error::invalid("editor_session", "missing mount"))?;
    let suffix = if mount.is_empty() {
        "regen-site.json".to_owned()
    } else {
        format!("{mount}/regen-site.json")
    };
    if request.report_path != suffix && !request.report_path.ends_with(&format!("/{suffix}")) {
        return Err(Error::invalid(
            "editor_session",
            "index path differs from native serving mount",
        ));
    }
    let resources = report["resources"]
        .as_array()
        .ok_or_else(|| Error::invalid("editor_session", "missing resources"))?;
    let artifacts: Vec<_> = std::iter::once(&report["configuration"])
        .chain(resources.iter().map(|r| &r["artifact"]))
        .collect();
    if resources.len() > 1024 || resources.len() as u64 > limits.resources {
        return Err(Error::limit("editor native source population"));
    }
    for value in &artifacts {
        let artifact: regen_core::ArtifactStorage = serde_json::from_value((*value).clone())
            .map_err(|e| Error::invalid("editor_session", e.to_string()))?;
        artifact.validate()?;
    }
    let mut hosts = BTreeMap::new();
    let mut roots = Vec::new();
    let mut distinct_roots = BTreeSet::new();
    for (id, root) in request.source_roots {
        if !regen_core::valid_id(id) {
            return Err(Error::invalid(
                "editor_session",
                "invalid source root identity",
            ));
        }
        let canonical = absolute_root(root)?;
        if !distinct_roots.insert(canonical.clone()) {
            return Err(Error::invalid("editor_session", "duplicate source root"));
        }
        let host = HostRoot::authorize(&canonical)?;
        roots.push(serde_json::json!({"id":id,"path":editor_path(&canonical)}));
        hosts.insert(id, (host, canonical));
    }
    let mut catalog = Vec::new();
    let mut paths = BTreeSet::new();
    let mut total = 0u64;
    for (id, locator) in request.sources {
        safe(&locator.path)?;
        let (host, root) = hosts
            .get(&locator.root)
            .ok_or_else(|| Error::invalid("editor_session", "source root was not authorized"))?;
        let physical = root.join(&locator.path);
        if !paths.insert(physical) {
            return Err(Error::invalid(
                "editor_session",
                "ambiguous source locators",
            ));
        }
        let mut matches = artifacts
            .iter()
            .copied()
            .filter(|a| a["id"].as_str() == Some(id));
        let artifact = matches.next().ok_or_else(|| {
            Error::invalid("editor_session", "source is not in exact native closure")
        })?;
        if matches.any(|a| a != artifact) {
            return Err(Error::invalid(
                "editor_session",
                "conflicting source identity",
            ));
        }
        let length = artifact["bytes"]
            .as_u64()
            .ok_or_else(|| Error::invalid("editor_session", "invalid source byte binding"))?;
        total = total
            .checked_add(length)
            .ok_or_else(|| Error::limit("editor source bytes"))?;
        if length > 8 * 1024 * 1024
            || total > product_bytes(limits)
            || total > limits.memory_bytes / 16
        {
            return Err(Error::limit("editor source retained bytes"));
        }
        let source = host.capture(
            &locator.path,
            limits
                .stream_bytes
                .min(limits.memory_bytes / 16)
                .min(8 * 1024 * 1024),
        )?;
        if artifact["sha256"].as_str() != Some(regen_core::sha256(&source).as_str())
            || length != source.len() as u64
        {
            return Err(Error::invalid(
                "editor_session",
                "original source bytes differ from generation",
            ));
        }
        let profile = artifact["profile"]["id"].as_str().unwrap_or("");
        let format = if artifact == &report["configuration"] {
            "json"
        } else {
            match profile {
                "json-rfc8259-unique-utf8" => "json",
                "yaml12-core-single-string-keys" => "yaml",
                "toml11" => "toml",
                "jsonl-utf8-any-value" => "jsonl",
                "commonmark0312" => "commonmark",
                _ => "unchanged-span",
            }
        };
        catalog.push(serde_json::json!({"id":id,"root":locator.root,"path":locator.path,"sha256":artifact["sha256"],"format":format}));
    }
    serde_json::to_vec(&serde_json::json!({"format":"regen.editor-session/2","session_id":request.session_id,"generation":request.generation,"live":request.live,"site_id":report["site_id"],"source_roots":roots,"report":{"root":editor_path(&report_path),"path":request.report_path,"sha256":regen_core::sha256(&bytes)},"sources":catalog})).map_err(|e| Error::invalid("editor_session", e.to_string()))
}

fn absolute_root(root: &Path) -> Result<PathBuf> {
    if !root.is_absolute() {
        return Err(Error::invalid(
            "editor_session",
            "roots must be explicitly absolute",
        ));
    }
    let canonical =
        std::fs::canonicalize(root).map_err(|e| Error::invalid("editor_session", e.to_string()))?;
    if !canonical.is_dir() || canonical.to_str().is_none() {
        return Err(Error::invalid(
            "editor_session",
            "root must be a UTF-8 directory",
        ));
    }
    Ok(canonical)
}

fn editor_path(canonical: &Path) -> Cow<'_, Path> {
    // Match the editor's native realpath spelling without changing the authorized root.
    #[cfg(windows)]
    if let Some(path) = canonical
        .to_str()
        .and_then(|path| path.strip_prefix(r"\\?\"))
    {
        let ordinary = if let Some(share) = path.strip_prefix(r"UNC\") {
            Cow::Owned(PathBuf::from(format!(r"\\{share}")))
        } else if Path::new(path).is_absolute() {
            Cow::Borrowed(Path::new(path))
        } else {
            return Cow::Borrowed(canonical);
        };
        // Stripping the prefix can change the meaning of namespace-only names.
        if std::fs::canonicalize(ordinary.as_ref())
            .is_ok_and(|target| target.as_path() == canonical)
        {
            return ordinary;
        }
    }
    Cow::Borrowed(canonical)
}

/// A report states its mode and exactly that mode's omissions, or is refused.
fn generation_mode(generation: &serde_json::Value) -> Result<GenerationMode> {
    let invalid = || Error::invalid("editor_session", "invalid native generation record");
    if generation
        .as_object()
        .is_none_or(|fields| fields.len() != 4)
        || !generation["limits"].is_object()
        || !(generation["capacity"].is_null() || generation["capacity"].is_string())
    {
        return Err(invalid());
    }
    let mode = generation["mode"]
        .as_str()
        .and_then(|name| GenerationMode::from_name(name).ok())
        .ok_or_else(invalid)?;
    if generation["omitted"] != serde_json::json!(mode.omitted()) {
        return Err(invalid());
    }
    Ok(mode)
}
// Shards remain lazy; validate the complete native inventory before publishing.
fn validate_index(report: &serde_json::Value, root_bytes: u64, limits: &Limits) -> Result<()> {
    let invalid = || Error::invalid("editor_session", "invalid native page report inventory");
    let array = |key: &str| report[key].as_array().ok_or_else(invalid);
    let pages = array("page_reports")?;
    let payloads = array("payloads")?;
    let routes = array("routes")?;
    if payloads.len() as u64 >= limits.outputs
        || pages.len() > payloads.len()
        || routes.len() != pages.len()
    {
        return Err(invalid());
    }
    let mount = report["mount"].as_str().ok_or_else(invalid)?;
    if !mount.is_empty() {
        safe(mount)?;
    }
    let prefix = if mount.is_empty() {
        String::new()
    } else {
        format!("{mount}/")
    };
    let mut paths = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut inventory = BTreeMap::new();
    let mut total = 0u64;
    output_path(&format!("{prefix}regen-site.json"), &prefix, &mut paths)?;
    for entry in payloads {
        if entry.as_object().is_none_or(|o| o.len() != 2) {
            return Err(invalid());
        }
        let path = entry["destination"].as_str().ok_or_else(invalid)?;
        output_path(path, &prefix, &mut paths)?;
        let artifact: regen_core::ArtifactStorage =
            serde_json::from_value(entry["artifact"].clone()).map_err(|_| invalid())?;
        artifact.validate()?;
        if !ids.insert(artifact.id().to_owned()) {
            return Err(invalid());
        }
        total = total.checked_add(artifact.len()).ok_or_else(invalid)?;
        inventory.insert(path, artifact);
    }
    if total
        .checked_add(root_bytes)
        .is_none_or(|n| n > limits.output_bytes)
    {
        return Err(Error::limit("editor inventory output bytes"));
    }
    let resources = array("resources")?;
    let sources: BTreeSet<_> = std::iter::once(&report["configuration"])
        .chain(resources.iter().map(|r| &r["artifact"]))
        .filter_map(|a| a["id"].as_str())
        .collect();
    let mut page_ids = BTreeSet::new();
    let mut html_paths = BTreeSet::new();
    let mut shard_paths = BTreeSet::new();
    let mut profile = None;
    let mut report_bytes = root_bytes;
    for entry in pages {
        if entry.as_object().is_none_or(|o| o.len() != 6) {
            return Err(invalid());
        }
        let id = entry["id"]
            .as_str()
            .filter(|id| regen_core::valid_id(id))
            .ok_or_else(invalid)?;
        let html = entry["destination"].as_str().ok_or_else(invalid)?;
        if !page_ids.insert(id)
            || !html_paths.insert(html)
            || inventory
                .get(html)
                .is_none_or(|a| a.media_type() != "text/html")
        {
            return Err(invalid());
        }
        if routes
            .iter()
            .filter(|route| {
                route["translation_id"] == entry["translation_id"]
                    && route["language"] == entry["language"]
                    && route["destination"] == entry["destination"]
            })
            .count()
            != 1
        {
            return Err(invalid());
        }
        let hints = entry["source_ids"].as_array().ok_or_else(invalid)?;
        let mut seen = BTreeSet::new();
        if hints.iter().any(|h| {
            h.as_str()
                .is_none_or(|id| !sources.contains(id) || !seen.insert(id))
        }) {
            return Err(invalid());
        }
        let destination = format!("{prefix}regen-site-pages/{id}.json");
        if entry["report"]["destination"].as_str() != Some(destination.as_str())
            || entry["report"].as_object().is_none_or(|r| r.len() != 2)
        {
            return Err(invalid());
        }
        let artifact = inventory.get(destination.as_str()).ok_or_else(invalid)?;
        if serde_json::to_value(artifact).map_err(|_| invalid())? != entry["report"]["artifact"]
            || artifact.id() != format!("site-{}", regen_core::sha256(destination.as_bytes()))
            || artifact.role() != artifact.id()
            || artifact.media_type() != "application/json"
            || artifact.profile().id() != "regen-site-r02"
            || artifact.profile().version() != "2.0.0"
            || artifact.len() > product_bytes(limits)
        {
            return Err(invalid());
        }
        if profile.as_ref().is_some_and(|p| p != artifact.profile()) {
            return Err(invalid());
        }
        profile = Some(artifact.profile().clone());
        shard_paths.insert(destination);
        report_bytes = report_bytes
            .checked_add(artifact.len())
            .ok_or_else(invalid)?;
    }
    if report_bytes > limits.report_bytes {
        return Err(Error::limit(format!(
            "editor aggregate report bytes: {report_bytes} exceed the selected {}; select a larger capacity (--capacity large) or a tailored mode",
            limits.report_bytes
        )));
    }
    if inventory
        .iter()
        .any(|(path, a)| a.profile().id() == "regen-site-r02" && !shard_paths.contains(*path))
    {
        return Err(invalid());
    }
    Ok(())
}
fn output_path(path: &str, prefix: &str, paths: &mut BTreeMap<String, String>) -> Result<()> {
    safe(path)?;
    if !path.starts_with(prefix) || !regen_core::portable_path(path) {
        return Err(Error::invalid("editor_session", "output escapes mount"));
    }
    let parts: Vec<_> = path.split('/').collect();
    let mut current = String::new();
    for (index, part) in parts.iter().enumerate() {
        let stem = part.split('.').next().unwrap_or("").to_ascii_lowercase();
        if part.ends_with('.')
            || !part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
            || (stem.len() == 4
                && (stem.starts_with("com") || stem.starts_with("lpt"))
                && stem.as_bytes()[3].is_ascii_digit())
        {
            return Err(Error::invalid("editor_session", "nonportable output path"));
        }
        if index != 0 {
            current.push('/');
        }
        current.push_str(part);
        let directory = index + 1 < parts.len();
        let spelling = if directory {
            format!("{current}/")
        } else {
            current.clone()
        };
        if let Some(previous) = paths.insert(current.to_ascii_lowercase(), spelling.clone())
            && (!directory || previous != spelling)
        {
            return Err(Error::invalid("editor_session", "colliding output paths"));
        }
    }
    Ok(())
}
fn safe(path: &str) -> Result<()> {
    if path.is_empty()
        || path.len() > 4096
        || path
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | '%' | ':' | '#' | '?'))
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err(Error::invalid(
            "editor_session",
            "unsafe private relative locator",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn catalog_binds_actual_sources_with_independent_output_custody() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = Directory(
            std::env::temp_dir().join(format!("regen-editor-{}-{nonce}", std::process::id())),
        );
        let source_root = directory.0.join("repository");
        let report_root = directory.0.join("private-output");
        std::fs::create_dir_all(&source_root).unwrap();
        std::fs::create_dir_all(report_root.join("generations/g1")).unwrap();
        let source = b"{\"title\":\"actual source\"}\r\n";
        std::fs::write(source_root.join("data.json"), source).unwrap();
        let artifact = regen_core::ArtifactStorage::capture(
            "data",
            "data",
            "application/json",
            regen_core::BindingStorage::new("json-rfc8259-unique-utf8", "1.0.0", "a".repeat(64))
                .unwrap(),
            source,
        )
        .unwrap();
        let report = serde_json::json!({"format":"regen.site-report/2","site_id":"sample","configuration":artifact,
            "generation":{"capacity":"regen.site-capacity.bounded/1","limits":Limits::bounded(),"mode":"full","omitted":[]},
            "mode":"deployed","mount":"","static_inventory":null,"languages":[],"resources":[],"copies":[],"routes":[],"page_reports":[],"payloads":[]});
        std::fs::write(
            report_root.join("generations/g1/regen-site.json"),
            serde_json::to_vec(&report).unwrap(),
        )
        .unwrap();
        let roots = BTreeMap::from([("repo".to_owned(), source_root.clone())]);
        let sources = BTreeMap::from([(
            "data".to_owned(),
            SourceLocator {
                root: "repo".into(),
                path: "data.json".into(),
            },
        )]);
        let request = CatalogRequest {
            session_id: "session",
            generation: "g1",
            live: true,
            report_root: &report_root,
            report_path: "generations/g1/regen-site.json",
            source_roots: &roots,
            sources: &sources,
        };
        let catalog: serde_json::Value =
            serde_json::from_slice(&create(&request, &Limits::bounded()).unwrap()).unwrap();
        assert_eq!(catalog["format"], "regen.editor-session/2");
        for (value, root) in [
            (&catalog["report"]["root"], &report_root),
            (&catalog["source_roots"][0]["path"], &source_root),
        ] {
            let presented = value.as_str().unwrap();
            assert_eq!(
                std::fs::canonicalize(presented).unwrap(),
                std::fs::canonicalize(root).unwrap()
            );
            #[cfg(windows)]
            if !root.to_str().unwrap().starts_with(r"\\?\") {
                assert!(!presented.starts_with(r"\\?\"));
            }
        }
        assert_eq!(catalog["sources"][0]["path"], "data.json");
        assert_eq!(catalog["sources"][0]["root"], "repo");
        assert_eq!(catalog["sources"][0]["sha256"], regen_core::sha256(source));
        std::fs::write(source_root.join("data.json"), b"changed since generation").unwrap();
        assert!(create(&request, &Limits::bounded()).is_err());
        std::fs::write(source_root.join("data.json"), source).unwrap();
        let mut changed = sources.clone();
        changed.get_mut("data").unwrap().root = "undeclared".into();
        let request = CatalogRequest {
            sources: &changed,
            ..request
        };
        assert!(create(&request, &Limits::bounded()).is_err());
    }
    fn index(shard: u64, limits: &Limits) -> serde_json::Value {
        let profile = |id: &str, version: &str| {
            regen_core::BindingStorage::new(id, version, "a".repeat(64)).unwrap()
        };
        let html = regen_core::ArtifactStorage::capture(
            "site-html",
            "site-html",
            "text/html",
            profile("html-pinned-tree-construction", "1.0.0"),
            b"<p>",
        )
        .unwrap();
        let destination = "regen-site-pages/page-1.json";
        let id = format!("site-{}", regen_core::sha256(destination.as_bytes()));
        let mut body = serde_json::to_value(
            regen_core::ArtifactStorage::capture(
                &id,
                &id,
                "application/json",
                profile("regen-site-r02", "2.0.0"),
                b"{}",
            )
            .unwrap(),
        )
        .unwrap();
        body["bytes"] = shard.into();
        serde_json::json!({"format":"regen.site-report/2","site_id":"sample","configuration":html,
            "generation":{"capacity":null,"limits":limits,"mode":"full","omitted":[]},
            "mode":"deployed","mount":"","static_inventory":null,"languages":[],"resources":[],"copies":[],
            "routes":[{"translation_id":"home","language":"en","destination":"index.html"}],
            "page_reports":[{"id":"page-1","translation_id":"home","language":"en","destination":"index.html","source_ids":[],
                "report":{"destination":destination,"artifact":body}}],
            "payloads":[{"destination":"index.html","artifact":html},{"destination":destination,"artifact":body}]})
    }
    #[test]
    fn aggregate_reports_and_one_report_follow_the_selected_capacity() {
        use regen_core::{capacity::SiteCapacity, contracts::Disposition};
        const ROOT: u64 = 4096;
        let bounded = SiteCapacity::BoundedV1.limits();
        let large = SiteCapacity::LargeV1.limits();
        let at = |limits: &Limits| limits.report_bytes - ROOT;
        // Exactly the bounded aggregate is admitted; one more byte is not.
        validate_index(&index(at(&bounded), &bounded), ROOT, &bounded).unwrap();
        let over = validate_index(&index(at(&bounded) + 1, &bounded), ROOT, &bounded).unwrap_err();
        assert_eq!(over.disposition, Disposition::LimitExceeded);
        assert!(
            over.message.contains("--capacity large"),
            "{}",
            over.message
        );
        // The larger named capacity admits it, up to its own hard ceiling.
        validate_index(&index(at(&bounded) + 1, &large), ROOT, &large).unwrap();
        validate_index(&index(at(&large), &large), ROOT, &large).unwrap();
        assert_eq!(
            validate_index(&index(at(&large) + 1, &large), ROOT, &large)
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
        // Nothing above the largest capacity is a valid selection at all.
        let mut beyond = large;
        beyond.report_bytes += 1;
        assert!(beyond.validate().is_err());
        // One report is bound by the in-memory product share of the selection.
        let mut narrow = large;
        narrow.memory_bytes = bounded.memory_bytes;
        let share = product_bytes(&narrow);
        assert_eq!(share, 32 * 1024 * 1024);
        validate_index(&index(share, &narrow), ROOT, &narrow).unwrap();
        assert!(validate_index(&index(share + 1, &narrow), ROOT, &narrow).is_err());
        validate_index(&index(share + 1, &large), ROOT, &large).unwrap();
    }
    #[test]
    fn only_live_catalogs_admit_dev_builds_and_none_admit_quick_or_unknown_modes() {
        let full = serde_json::json!({"capacity":"regen.site-capacity.bounded/1","limits":Limits::bounded(),"mode":"full","omitted":[]});
        assert_eq!(generation_mode(&full).unwrap(), GenerationMode::Full);
        let mut dev = full.clone();
        dev["mode"] = "dev".into();
        assert!(generation_mode(&dev).is_err(), "omissions must be declared");
        dev["omitted"] = serde_json::json!(GenerationMode::Dev.omitted());
        assert_eq!(generation_mode(&dev).unwrap(), GenerationMode::Dev);
        let mut quick = full.clone();
        quick["mode"] = "quick".into();
        quick["omitted"] = serde_json::json!(GenerationMode::Quick.omitted());
        assert_eq!(generation_mode(&quick).unwrap(), GenerationMode::Quick);
        for (key, value) in [
            ("mode", serde_json::json!("fast")),
            ("mode", serde_json::Value::Null),
            ("omitted", serde_json::json!(["page_reports"])),
            ("limits", serde_json::Value::Null),
            ("capacity", serde_json::json!(1)),
        ] {
            let mut changed = full.clone();
            changed[key] = value;
            assert!(generation_mode(&changed).is_err(), "{key}");
        }
        let mut extra = full.clone();
        extra["trusted"] = true.into();
        assert!(generation_mode(&extra).is_err());
        assert!(generation_mode(&serde_json::Value::Null).is_err());

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = Directory(
            std::env::temp_dir().join(format!("regen-editor-mode-{}-{nonce}", std::process::id())),
        );
        std::fs::create_dir_all(&directory.0).unwrap();
        let source = b"{}";
        std::fs::write(directory.0.join("data.json"), source).unwrap();
        let artifact = regen_core::ArtifactStorage::capture(
            "data",
            "data",
            "application/json",
            regen_core::BindingStorage::new("json-rfc8259-unique-utf8", "1.0.0", "a".repeat(64))
                .unwrap(),
            source,
        )
        .unwrap();
        let roots = BTreeMap::from([("repo".to_owned(), directory.0.clone())]);
        let sources = BTreeMap::new();
        for (generation, live, admitted) in [
            (&full, false, true),
            (&full, true, true),
            (&dev, true, true),
            (&dev, false, false),
            (&quick, true, false),
            (&quick, false, false),
        ] {
            let report = serde_json::json!({"format":"regen.site-report/2","site_id":"sample","configuration":artifact,
                "generation":generation,"mode":"deployed","mount":"","static_inventory":null,"languages":[],"resources":[],
                "copies":[],"routes":[],"page_reports":[],"payloads":[]});
            std::fs::write(
                directory.0.join("regen-site.json"),
                serde_json::to_vec(&report).unwrap(),
            )
            .unwrap();
            let request = CatalogRequest {
                session_id: "session",
                generation: "g1",
                live,
                report_root: &directory.0,
                report_path: "regen-site.json",
                source_roots: &roots,
                sources: &sources,
            };
            let result = create(&request, &Limits::bounded());
            assert_eq!(result.is_ok(), admitted, "{generation} live={live}");
            if !admitted {
                assert_eq!(result.unwrap_err().code, "editor_tailored_build");
            }
        }
    }
    #[test]
    fn catalog_locators_never_accept_absolute_or_encoded_paths() {
        for path in [
            "",
            "../source.json",
            "./source.json",
            "/source.json",
            "a//b",
            "%2e%2e/source.json",
            "C:/source.json",
            "a\\b",
            "a\0b",
        ] {
            assert!(safe(path).is_err(), "{path:?}");
        }
        assert!(safe("originals/guide.md").is_ok());
    }
}
