// SPDX-License-Identifier: Apache-2.0
//! The editor's file-based catalog reads only the selected ZIP's report members.
use super::*;
use crate::editor_session::{self, Selection};
use regen_core::evidence::read::Archive;
use regen_dev::editor::SourceLocator;

const REBUILD: &str = "run `regen run --root . --evidence complete` in the project root or repeat your `regen site` command with the same evidence option";

fn archive(dir: &Path) -> Result<Archive> {
    let path = dir.join("regen-evidence.zip");
    let m = fs::symlink_metadata(&path).map_err(|e| {
        Error::missing(format!(
            "cannot read private regen-evidence.zip: {e}; {REBUILD}"
        ))
    })?;
    if !m.is_file() || !plain(&m) {
        return Err(Error::invalid(
            "editor_session",
            "complete evidence must be a regular file",
        ));
    }
    Archive::open(io::BufReader::new(fs::File::open(path).map_err(failed)?))
}
fn index(a: &Archive) -> Result<&evidence::read::ListedMember> {
    a.members()
        .iter()
        .find(|row| row.role == "site-report")
        .ok_or_else(|| Error::invalid("editor_session", "record has no site index"))
}
fn derived_root(dir: &Path) -> Result<Option<PathBuf>> {
    let path = dir.join("inspection");
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_dir() && plain(&m) => Ok(Some(path)),
        Ok(_) => Err(Error::invalid(
            "editor_session",
            "inspection cache is not a real directory",
        )),
        Err(e) => Err(failed(e)),
    }
}
/// Only the user's config and logical overrides select files. Neither an archive
/// member nor a report's logical name is a path to open in the workspace.
fn originals(
    args: &Args,
    output: &str,
    manifest: &Value,
    native: &Value,
    limits: &Limits,
) -> Result<BTreeMap<String, SourceLocator>> {
    let config_path = args.get("--config")?;
    args.protect_inputs(output, Some(args.root_path()))?;
    if args.sources.values().any(|path| private_path(path)) {
        return Err(Error::invalid(
            "site_resource",
            "private .regen state is not a site resource",
        ));
    }
    let host = HostRoot::authorize(args.root_path())?;
    let mismatch = || {
        Error::invalid(
            "editor_generation",
            format!(
                "site inputs differ from the complete record; repeat the build's --config and --source NAME=FILE bindings (project resources for run). For changed sources, {REBUILD}"
            ),
        )
    };
    let bindings = manifest
        .get("inputs")
        .and_then(Value::as_array)
        .ok_or_else(mismatch)?
        .iter()
        .map(|row| {
            let role = row
                .get("role")
                .and_then(Value::as_str)
                .ok_or_else(mismatch)?;
            let key = row
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(mismatch)?;
            Ok(((role, key), row))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let libraries = || {
        Error::new(
            Disposition::Unsupported,
            "editor_session",
            "editor-session --config does not authorize component libraries; omit --config and bind individual originals with --source ARTIFACT_ID=FILE",
        )
    };
    // A project may select a library through a template alone. Its authored
    // configuration is recorded before the builder adds the library context.
    if bindings.iter().any(|(&(role, _), row)| {
        role == "configuration" && row.get("sha256") != native.pointer("/configuration/sha256")
    }) && bindings
        .keys()
        .any(|&(role, key)| role == "resource" && key.starts_with("library:"))
    {
        return Err(libraries());
    }
    let bound = |role: &str, name: &str, artifact: &ArtifactStorage| {
        bindings.get(&(role, name)).is_some_and(|row| {
            row.get("bytes").and_then(Value::as_u64) == Some(artifact.len())
                && row.get("sha256").and_then(Value::as_str) == Some(artifact.digest())
        })
    };
    // As in site, assets go through the copy host. Do not resolve libraries,
    // execute image providers or treat a processed asset as its original.
    let components = components::Plan::default();
    let inputs = capture_copied(
        args,
        output,
        limits,
        &NeverCancel,
        |path, maximum| {
            simple::protect_sources(Some(args.root_path()), output, std::iter::once(path))?;
            host.capture(path, maximum.min(8 * 1024 * 1024))
                .map(Cow::Owned)
        },
        true,
        &components,
    )?;
    if inputs.config.library_context.is_some() || !inputs.config.use_components.is_empty() {
        return Err(libraries());
    }
    let metadata = configuration(binding(site::CONFIG_ID, site::CONFIG_SCHEMA)?);
    let config = ArtifactStorage::capture(
        metadata.id,
        metadata.role,
        metadata.media,
        metadata.profile,
        &inputs.config_bytes,
    )?;
    if !bound("configuration", config_path, &config)
        || native.get("configuration") != Some(&json!(config))
        || native.get("site_id").and_then(Value::as_str) != Some(&inputs.config.site_id)
        || native.get("mount").and_then(Value::as_str) != Some(&inputs.config.mount)
    {
        return Err(mismatch());
    }
    let mut locators = BTreeMap::from([(
        config.id().to_owned(),
        editor_session::workspace(config_path.into()),
    )]);
    // Both tables are in logical-name order. Internal parser controls are not
    // authored inputs, and their reserved namespace cannot be selected.
    let mut reported = native
        .get("resources")
        .and_then(Value::as_array)
        .ok_or_else(mismatch)?
        .iter()
        .filter(|row| {
            !row.get("logical_name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.starts_with(INTERNAL))
        });
    for source in inputs.controls.blobs {
        let row = reported.next().ok_or_else(mismatch)?;
        if !bound("resource", &source.name, &source.artifact)
            || row
                != &json!({"logical_name":source.name,"kind":source.kind,"artifact":source.artifact})
        {
            return Err(mismatch());
        }
        if matches!(
            source.kind,
            ResourceKind::Template | ResourceKind::Data | ResourceKind::Original
        ) {
            let path = source_path(args, &source.name)?;
            locators.insert(
                source.artifact.id().to_owned(),
                editor_session::workspace(path),
            );
        }
    }
    if reported.next().is_some() {
        return Err(mismatch());
    }
    Ok(locators)
}

pub(crate) fn selected(
    root: &Path,
    installed: &Path,
    args: &Args,
    limits: &Limits,
) -> Result<Selection> {
    let requested = args.get("--report")?;
    let relative = installed.strip_prefix(root).map_err(|error| {
        Error::invalid(
            "editor_session",
            format!("choose the installed site under the project root: {error}"),
        )
    })?;
    let output = relative
        .components()
        .map(|p| {
            p.as_os_str()
                .to_str()
                .ok_or_else(|| Error::invalid("editor_session", "site path is not UTF-8"))
        })
        .collect::<Result<Vec<_>>>()?
        .join("/");
    build::host::validate_destinations(&[("site".into(), output.clone())])?;
    let dir = directory(root, &output, false)?
        .ok_or_else(|| Error::missing(format!("no private site record; {REBUILD}")))?;
    let mut a = archive(&dir)?;
    if index(&a)?.path != requested {
        return Err(Error::invalid(
            "editor_session",
            "requested report does not name this generation's mounted index",
        ));
    }
    let generation = a
        .members()
        .first()
        .ok_or_else(|| Error::missing("record manifest"))?
        .sha256
        .clone();
    let mut control = BoundedBytes::new(limits.control_bytes);
    a.read("manifest.json", &mut control)?;
    let manifest = parse_json(&control.into_bytes())?;
    if manifest.get("operation").and_then(Value::as_str) != Some(OP) {
        return Err(Error::invalid("editor_session", "not a site generation"));
    }
    let host = HostRoot::authorize(installed)?;
    let outputs = manifest
        .get("outputs")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::missing("record outputs"))?;
    let mut native = BoundedBytes::new(limits.report_bytes.min(limits.memory_bytes / 16));
    a.read(requested, &mut native)?;
    let native = parse_json(&native.into_bytes())?;
    let mut payloads = BTreeMap::new();
    for row in native
        .get("payloads")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::missing("native payload inventory"))?
    {
        let path = row["destination"]
            .as_str()
            .ok_or_else(|| Error::missing("native destination"))?;
        if payloads.insert(path, &row["artifact"]).is_some() {
            return Err(Error::invalid(
                "editor_generation",
                "duplicate native destination",
            ));
        }
    }
    for member in a
        .members()
        .iter()
        .filter(|r| matches!(r.role.as_str(), "page-report" | "offline-packet"))
    {
        let bound = payloads
            .remove(member.path.as_str())
            .ok_or_else(|| Error::missing("native report binding"))?;
        if bound["bytes"] != member.bytes || bound["sha256"] != member.sha256 {
            return Err(Error::invalid(
                "editor_generation",
                "native record member changed",
            ));
        }
    }
    for row in outputs {
        let path = row["key"]
            .as_str()
            .ok_or_else(|| Error::missing("record output path"))?;
        let len = row["bytes"]
            .as_u64()
            .ok_or_else(|| Error::missing("record output length"))?;
        // A copied file is no product of the site report: its run binding
        // alone names it, and the installed bytes are compared below.
        if row["role"] != "copy" {
            let bound = payloads
                .remove(path)
                .ok_or_else(|| Error::missing("native product binding"))?;
            if row["role"] != "product" || bound["bytes"] != len || bound["sha256"] != row["sha256"]
            {
                return Err(Error::invalid(
                    "editor_generation",
                    "run and native product binding differ",
                ));
            }
        }
        let observed = host.observe_package(path, len, &NeverCancel)?;
        if observed.len() != len || row["sha256"].as_str() != Some(observed.sha256()) {
            let mut message =
                format!("installed file differs from the selected generation; {REBUILD}");
            let label = ". File: ";
            if message.len() + label.len() + path.len() <= MESSAGE_CHARACTERS {
                message.push_str(label);
                message.push_str(path);
            }
            return Err(Error::invalid("editor_generation", message));
        }
    }
    if !payloads.is_empty() {
        return Err(Error::invalid(
            "editor_generation",
            "incomplete delivered inventory",
        ));
    }
    let sources = if args.values.contains_key("--config") {
        originals(args, &output, &manifest, &native, limits)?
    } else {
        editor_session::explicit(args)
    };
    let selected = |report_root, generation| Selection {
        report_root,
        generation,
        sources,
    };
    if let Some(cache) = derived_root(&dir)? {
        let view = HostRoot::authorize(&cache)?;
        for row in a
            .members()
            .iter()
            .filter(|r| matches!(r.role.as_str(), "site-report" | "page-report"))
        {
            if view
                .observe_package(&row.path, row.bytes, &NeverCancel)?
                .sha256()
                != row.sha256
            {
                return Err(Error::invalid(
                    "editor_session",
                    "private inspection does not match the selected record",
                ));
            }
        }
        return Ok(selected(cache, generation));
    }
    let rows: Vec<_> = a
        .members()
        .iter()
        .filter(|row| matches!(row.role.as_str(), "site-report" | "page-report"))
        .map(|r| (r.path.clone(), r.bytes))
        .collect();
    let mut files = Vec::new();
    let mut total = 0u64;
    for (name, len) in rows {
        total = total
            .checked_add(len)
            .filter(|n| *n <= limits.report_bytes)
            .ok_or_else(|| Error::limit("editor page report bytes"))?;
        let mut bytes = BoundedBytes::new(len);
        a.read(&name, &mut bytes)?;
        files.push((name, bytes.into_bytes()));
    }
    let views = files
        .iter()
        .map(|(path, bytes)| project_cli::File {
            path: path.clone(),
            media: "application/json",
            bytes,
        })
        .collect::<Vec<_>>();
    let (staged, destinations) = project_cli::stage(&views, &generation, limits)?;
    let private = HostRoot::authorize(&dir)?;
    let initial = installation(private.install(&staged, &destinations, "inspection", limits));
    let mut observed = json!({});
    if report_installation(&mut observed, &private, "inspection", initial, limits, true) != 0 {
        return Err(Error::invalid(
            "editor_session",
            format!("private report installation: {observed}"),
        ));
    }
    Ok(selected(dir.join("inspection"), generation))
}
