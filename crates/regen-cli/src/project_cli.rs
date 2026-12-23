// SPDX-License-Identifier: Apache-2.0
//! Closed launch controls; all work stays in the native render/build/install APIs.
use super::*;
mod rendering;
#[cfg(all(feature = "site", feature = "diagram"))]
mod steps;
use regen_core::{BindingStorage, OutputSink, SinkError};
pub(crate) use rendering::*;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

pub(crate) struct File<'a> {
    pub path: String,
    pub media: &'a str,
    pub bytes: &'a [u8],
}

pub(crate) fn stage(
    files: &[File<'_>],
    request: &str,
    limits: &Limits,
) -> Result<(build::AcceptedGeneration, Vec<(String, String)>)> {
    let profile = BindingStorage::new(
        "asset-inventory-and-opaque-copy",
        "1.0.0",
        sha256(regen_core::PROFILES_BYTES),
    )?;
    let declarations = files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            build::DeclarationStorage::new(
                &format!("file-{i}"),
                "primary",
                file.media,
                profile.clone(),
                limits.output_bytes,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let destinations = declarations
        .iter()
        .zip(files)
        .map(|(d, f)| (d.id().to_owned(), f.path.clone()))
        .collect::<Vec<_>>();
    build::host::validate_destinations(&destinations)?;
    let mut sink = build::StagingSink::new(&declarations, limits)?;
    for (declaration, file) in declarations.iter().zip(files) {
        if let Err(rejection) = stage_output(&mut sink, declaration, [file.bytes]) {
            return Err(stage_error(
                &file.path,
                rejection,
                sink.finish(request).err(),
            ));
        }
    }
    Ok((sink.finish(request)?, destinations))
}

pub(super) fn stage_output<'a>(
    sink: &mut build::StagingSink<'_>,
    declaration: &build::DeclarationStorage,
    chunks: impl IntoIterator<Item = &'a [u8]>,
) -> Result<(), SinkError> {
    let handle = declaration.with_view(|d| sink.begin(d))?;
    for chunk in chunks {
        sink.write(handle, chunk)?;
    }
    sink.end(handle)
}

pub(super) fn stage_error(path: &str, rejection: SinkError, detail: Option<Error>) -> Error {
    // Without a recorded cause, finish reports only that the generation is incomplete.
    let mut error = detail
        .filter(|e| e.code != "incomplete_outputs")
        .unwrap_or_else(|| match rejection {
            SinkError::LimitExceeded => {
                Error::limit("output limit exceeded; reduce the generated output")
            }
            SinkError::Cancelled => Error::new(
                Disposition::Cancelled,
                "cancelled",
                "staging cancelled; no output installed",
            ),
            SinkError::IoUncertain => Error::new(
                Disposition::ProviderError,
                "project_stage",
                "staging write uncertain; inspect the destination before retrying",
            ),
            SinkError::UndeclaredOutput => Error::invalid(
                "project_stage",
                "output not declared; check the output plan",
            ),
            SinkError::DuplicateId => Error::invalid(
                "project_stage",
                "duplicate output; use distinct output names",
            ),
            SinkError::InvalidState => Error::invalid(
                "project_stage",
                "output stream not writable; check the output plan",
            ),
        });
    let omitted = if path.chars().nth(96).is_some() {
        "…"
    } else {
        ""
    };
    error.message = format!("cannot stage {path:.96}{omitted}: {}", error.message);
    error
}

#[test]
fn staging_retains_the_failing_file_and_sink_budget() -> Result<()> {
    let files = ["page.html", "notes.html"].map(|path| File {
        path: path.into(),
        media: "text/html",
        bytes: b"four",
    });
    let mut limits = Limits {
        streams: 2,
        output_bytes: 8,
        ..Limits::bounded()
    };
    stage(&files, "site", &limits)?;
    for (streams, bytes, cause) in [
        (1, 8, "streams: observed 2, allowed 1"),
        (2, 7, "output_bytes: observed 8, allowed 7"),
    ] {
        limits.streams = streams;
        limits.output_bytes = bytes;
        let error = stage(&files, "site", &limits)
            .err()
            .ok_or_else(|| Error::missing("staging refusal"))?;
        assert_eq!(error_code(&error), 5);
        let document = error_value(&error);
        let message = document
            .pointer("/diagnostics/0/message")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::missing("staging message"))?;
        assert!(
            message.contains("notes.html") && message.contains(cause),
            "{message}"
        );
        assert!(
            message.contains("reduce the")
                && message.ends_with(regen_core::diagnostic::SIZE_ADVICE)
        );
        assert!(error.diagnostic().to_string().contains(message));
        assert_eq!(
            served::Refused::from(error)
                .document
                .pointer("/diagnostics/0/message"),
            Some(&json!(message))
        );
    }
    Ok(())
}

#[test]
fn staging_without_detail_keeps_the_rejection_status() {
    for (rejection, code, cause) in [
        (SinkError::Cancelled, 6, "cancelled"),
        (SinkError::IoUncertain, 7, "uncertain"),
        (SinkError::LimitExceeded, 5, "reduce"),
        (SinkError::UndeclaredOutput, 2, "not declared"),
        (SinkError::DuplicateId, 2, "duplicate"),
        (SinkError::InvalidState, 2, "not writable"),
    ] {
        let error = stage_error(
            "page.html",
            rejection,
            Some(Error::invalid("incomplete_outputs", "failed sink")),
        );
        assert_eq!(error_code(&error), code);
        assert!(error.message.contains("page.html") && error.message.contains(cause));
    }
}

pub(super) fn output_path(root: &Path, relative: &str, fresh: bool) -> Result<PathBuf> {
    build::host::validate_destinations(&[("output".into(), relative.into())])?;
    let mut path = root.to_owned();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(_) if fresh && parts.peek().is_none() => {
                return Err(Error::invalid(
                    "project_exists",
                    "choose a new output directory; existing content is never replaced",
                ));
            }
            Ok(metadata) if metadata.file_type().is_dir() => {}
            Ok(_) => {
                return Err(Error::invalid(
                    "project_path",
                    "output must use real directories, not files or links",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && parts.peek().is_none() => {}
            Err(error) => {
                return Err(Error::invalid(
                    "project_path",
                    format!("output parent must already exist: {error}"),
                ));
            }
        }
    }
    Ok(path)
}

fn init(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    args.allowed(&["--kind", "--root", "--output"], false)?;
    let assets: &[(&str, &str, &[u8])] = match args.get("--kind")? {
        "site" => &[
            (
                "regen.project.json",
                "application/json",
                include_bytes!("../starters/site/regen.project.json"),
            ),
            (
                "site.json",
                "application/json",
                include_bytes!("../starters/site/site.json"),
            ),
            (
                "shared.json",
                "application/json",
                include_bytes!("../starters/site/shared.json"),
            ),
            (
                "language.json",
                "application/json",
                include_bytes!("../starters/site/language.json"),
            ),
            (
                "home.json",
                "application/json",
                include_bytes!("../starters/site/home.json"),
            ),
            (
                "guide.json",
                "application/json",
                include_bytes!("../starters/site/guide.json"),
            ),
            (
                "page.html",
                "text/html",
                include_bytes!("../starters/site/page.html"),
            ),
            (
                "site.css",
                "text/css",
                include_bytes!("../starters/shared/theme.css"),
            ),
            (
                "fonts.css",
                "text/css",
                include_bytes!("../starters/shared/fonts.css"),
            ),
            (
                "font-notices.txt",
                "text/plain",
                include_bytes!("../starters/shared/font-notices.txt"),
            ),
            (
                "artwork-notice.txt",
                "text/plain",
                include_bytes!("../starters/shared/artwork-notice.txt"),
            ),
            (
                "LICENSE",
                "text/plain",
                include_bytes!("../starters/shared/LICENSE"),
            ),
            (
                "presentation.js",
                "application/javascript",
                include_bytes!("../starters/shared/presentation.js"),
            ),
            (
                "brand/logo.svg",
                "image/svg+xml",
                include_bytes!("../starters/shared/brand/regen-v3-logo.svg"),
            ),
            (
                "brand/motion.svg",
                "image/svg+xml",
                include_bytes!("../starters/shared/brand/regen-v3-rendezvous.svg"),
            ),
            (
                "brand/mono.svg",
                "image/svg+xml",
                include_bytes!("../starters/shared/brand/regen-v3-mono.svg"),
            ),
        ],
        "report" => &[
            (
                "regen.project.json",
                "application/json",
                include_bytes!("../starters/report/regen.project.json"),
            ),
            (
                "report.json",
                "application/json",
                include_bytes!("../starters/report/report.json"),
            ),
            (
                "report.html",
                "text/html",
                include_bytes!("../starters/report/report.html"),
            ),
            (
                "report.css.html",
                "text/x-tera",
                include_bytes!("../starters/shared/theme.css"),
            ),
            (
                "fonts.css.html",
                "text/x-tera",
                include_bytes!("../starters/shared/fonts.css"),
            ),
            (
                "presentation.js.html",
                "text/x-tera",
                include_bytes!("../starters/shared/presentation.js"),
            ),
            (
                "brand.html",
                "text/x-tera",
                include_bytes!("../starters/shared/brand.html"),
            ),
            (
                "licenses.html",
                "text/x-tera",
                include_bytes!("../starters/shared/licenses.html"),
            ),
        ],
        _ => return Err(Error::invalid("usage", "--kind requires site or report")),
    };
    let root_path = fs::canonicalize(args.values.get("--root").map_or(".", String::as_str))
        .map_err(|e| Error::invalid("project_root", e.to_string()))?;
    output_path(&root_path, args.get("--output")?, true)?;
    let root = HostRoot::authorize(&root_path)?;
    let shared: &[(&str, &str, &[u8])] = &[
        (
            "components.html",
            "text/x-tera",
            include_bytes!("../starters/shared/components.html"),
        ),
        (
            "reader.js",
            "application/javascript",
            include_bytes!("../starters/shared/reader.js"),
        ),
    ];
    let files = assets
        .iter()
        .chain(shared)
        .map(|(path, media, bytes)| File {
            path: (*path).into(),
            media,
            bytes,
        })
        .collect::<Vec<_>>();
    let (generation, destinations) = stage(&files, "regen-project-init", limits)?;
    let mut report = json!({"format":"regen.project-init/1","kind":args.get("--kind")?,"output":args.get("--output")?,"inventory":parse_json(&generation.inventory_json()?)?,"capture_limitations":build::host::CAPTURE_LIMITATION});
    let initial =
        installation(root.install(&generation, &destinations, args.get("--output")?, limits));
    let code = report_installation(
        &mut report,
        &root,
        args.get("--output")?,
        initial,
        limits,
        true,
    );
    if code == 0 {
        report["message"] = json!(format!(
            "Created {} project in {}. Next: regen run --root {:?}",
            args.get("--kind")?,
            args.get("--output")?,
            root_path.join(args.get("--output")?)
        ));
    }
    Ok((report, code))
}

pub(crate) struct ProjectBinding {
    pub path: String,
    pub sha256: String,
    pub bytes: usize,
}

struct Launch {
    limits: Limits,
    args: Args,
    binding: ProjectBinding,
    level: Option<regen_core::evidence::Level>,
}

fn launch(args: &Args, limits: &Limits) -> Result<Launch> {
    let root_path = args.values.get("--root").map_or(".", String::as_str);
    let root = HostRoot::authorize(Path::new(root_path))?;
    let project = args
        .values
        .get("--project")
        .map_or("regen.project.json", String::as_str);
    let maximum = args.rendering.limit("control_bytes", 1_048_576);
    let bytes = root
        .capture(project, maximum.min(limits.memory_bytes / 8))
        .map_err(|e| hint(e, "control_bytes"))?;
    let document = Document::parse(&bytes, limits)?;
    let node = document.root();
    let v2 = match node.field("format")?.string()? {
        "regen.project/1" => false,
        "regen.project/2" => true,
        _ => {
            return Err(Error::invalid(
                "project_format",
                "use regen.project/1 or regen.project/2",
            ));
        }
    };
    if v2 {
        let allowed = [
            "format",
            "kind",
            "config",
            "input",
            "template",
            "resources",
            "output",
            "evidence",
            "libraries",
            "shell",
            "limits",
            "steps",
        ];
        for field in node.object()? {
            if !allowed.contains(&field.key.as_ref()) {
                return Err(Error::invalid(
                    "closed_object",
                    format!("unknown project field {}", field.key),
                ));
            }
        }
    } else {
        node.closed(&[
            "format",
            "kind",
            "config",
            "input",
            "template",
            "resources",
            "output",
        ])?;
    }
    let kind = node.field("kind")?.string()?;
    let mut rendering = args.rendering.clone();
    if let Some(overrides) = node.get("limits") {
        for field in overrides.object()? {
            let n = field.value.integer(u64::MAX)?;
            rendering.limits.entry(field.key.to_string()).or_insert(n);
        }
    }
    let base = if kind == "guide" {
        regen_core::capacity::SiteCapacity::DOCUMENTATION
    } else {
        regen_core::capacity::SiteCapacity::SITE
    };
    let resolved = rendering.resolve(site_cli::capacity_limits(args, base)?)?;
    let limits = &resolved;
    if let Some(libraries) = node.get("libraries") {
        for field in libraries.object()? {
            let alias = field.key.to_string();
            if !identifier(&alias) {
                return Err(Error::invalid(
                    "project_library",
                    "use a letter followed by letters, digits, underscores or hyphens",
                ));
            }
            let tracked = if matches!(field.value.kind, regen_formats::json::Kind::Null) {
                None
            } else {
                let path = field.value.string()?;
                if !regen_core::portable_path(path) {
                    return Err(Error::invalid(
                        "project_library_path",
                        format!(
                            "use a portable directory under --root or null and --library {alias}=PATH"
                        ),
                    ));
                }
                Some(path.to_owned())
            };
            if let std::collections::btree_map::Entry::Vacant(slot) =
                rendering.libraries.entry(alias)
            {
                let alias = slot.key();
                let location = if let Some(path) = tracked {
                    LibraryRoot::Tracked(path)
                } else if let Some(dir) = args.values.get("--libraries-root") {
                    LibraryRoot::External(Path::new(dir).join(alias))
                } else {
                    return Err(Error::missing(format!(
                        "supply --library {alias}=PATH or --libraries-root DIR"
                    )));
                };
                slot.insert(location);
            }
        }
    }
    if let Some(shell) = node.get("shell") {
        if kind != "guide" {
            return Err(Error::invalid(
                "project_shell",
                "shell requires a guide project",
            ));
        }
        rendering.shell = Some(shell.string()?.to_owned());
    }
    let level = if args.command == "run" && matches!(kind, "site" | "guide") {
        Some(site_cli::resolve(
            args,
            node.get("evidence").map(|v| v.string().unwrap_or("")),
        )?)
    } else {
        if args.values.contains_key("--evidence")
            || (kind == "document" && node.get("evidence").is_some())
        {
            return Err(Error::invalid(
                "usage",
                "--evidence applies to a site or guide build",
            ));
        }
        None
    };
    let mut values = BTreeMap::from([
        ("--root".into(), root_path.into()),
        ("--output".into(), node.field("output")?.string()?.into()),
    ]);
    let mut sources = BTreeMap::new();
    for member in node.field("resources")?.object()? {
        if sources.len() as u64 >= rendering.limit("max_resources", 4096) {
            return Err(hint(
                Error::limit("too many project resources"),
                "max_resources",
            ));
        }
        if !regen_core::portable_path(&member.key) {
            return Err(Error::invalid(
                "project_resources",
                "resources require portable logical names",
            ));
        }
        sources.insert(member.key.to_string(), member.value.string()?.to_owned());
    }
    build::host::validate_destinations(
        &sources
            .keys()
            .enumerate()
            .map(|(i, name)| (format!("resource-{i}"), name.clone()))
            .collect::<Vec<_>>(),
    )?;
    let null = |name| -> Result<()> {
        if !matches!(node.field(name)?.kind, regen_formats::json::Kind::Null) {
            return Err(Error::invalid(
                "project_kind",
                format!("{name} must be null for this project kind"),
            ));
        }
        Ok(())
    };
    match kind {
        "guide" => {
            null("input")?;
            if args.command != "run" {
                return Err(Error::invalid(
                    "project_kind",
                    "build a guide with regen run",
                ));
            }
            #[cfg(not(feature = "documentation"))]
            return Err(Error::missing(
                "guide projects require the documentation feature",
            ));
            #[cfg(feature = "documentation")]
            {
                values.insert("--config".into(), node.field("config")?.string()?.into());
                values.insert(
                    "--template".into(),
                    node.field("template")?.string()?.into(),
                );
            }
        }
        "site" => {
            null("input")?;
            null("template")?;
            values.insert("--config".into(), node.field("config")?.string()?.into());
        }
        "document" => {
            null("config")?;
            values.insert("--input".into(), node.field("input")?.string()?.into());
            values.insert(
                "--template".into(),
                node.field("template")?.string()?.into(),
            );
        }
        _ => {
            return Err(Error::invalid(
                "project_kind",
                "project kind requires site, document or guide",
            ));
        }
    }
    for name in ["--capacity", "--mode"] {
        if let Some(value) = args.values.get(name) {
            values.insert(name.into(), value.clone());
        }
    }
    // Verifying reads every input and installed file of a site build.
    if args.values.contains_key("--verify") {
        if kind != "site" {
            return Err(Error::invalid("usage", "--verify applies to a site build"));
        }
        values.insert("--verify".into(), "true".into());
    }
    if let Some(plan) = node.get("steps")
        && !plan.array()?.is_empty()
    {
        if args.command != "run" || kind == "document" {
            return Err(Error::invalid(
                "project_steps",
                "use steps with regen run for a site or guide",
            ));
        }
        #[cfg(not(all(feature = "site", feature = "diagram")))]
        return Err(Error::missing("project steps require site and diagram"));
        #[cfg(all(feature = "site", feature = "diagram"))]
        {
            rendering.staged = steps::stage(
                &root,
                Path::new(root_path),
                node.field("output")?.string()?,
                plan.array()?,
                limits,
            )?;
        }
    }
    let native = Args {
        rendering,
        command: if kind == "document" { "render" } else { kind }.into(),
        values,
        sources,
        selected: Vec::new(),
        registrations: BTreeMap::new(),
        adapter_descriptors: BTreeMap::new(),
        json: args.json,
    };
    #[cfg(feature = "site")]
    if kind == "document" {
        render_cli::enabled::validate_sources(&native)?;
    }
    let mut paths: Vec<String> = if kind == "site" {
        #[cfg(feature = "site")]
        {
            if args.command == "preview" {
                site_cli::enabled::preview_paths(&native, &root, limits)?
            } else {
                Vec::new() // The build protects each source as it captures it.
            }
        }
        #[cfg(not(feature = "site"))]
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "site_unavailable",
                "project rendering requires --features site",
            ));
        }
    } else if kind == "guide" {
        [native.get("--config")?, native.get("--template")?]
            .into_iter()
            .chain(native.sources.values().map(String::as_str))
            .map(str::to_owned)
            .collect()
    } else {
        [native.get("--input")?, native.get("--template")?]
            .into_iter()
            .chain(native.sources.values().map(String::as_str))
            .map(str::to_owned)
            .collect()
    };
    paths.push(project.into());
    simple::protect_sources(
        Some(native.root_path()),
        native.get("--output")?,
        paths.iter().map(String::as_str),
    )?;
    if kind == "document" {
        let mut remaining = limits.input_resource_bytes.min(limits.memory_bytes / 8);
        for path in paths {
            let bytes = root.capture(&path, remaining)?;
            remaining = remaining.saturating_sub(bytes.len() as u64);
        }
    }
    let physical =
        fs::canonicalize(root_path).map_err(|e| Error::invalid("project_root", e.to_string()))?;
    output_path(&physical, native.get("--output")?, false)?;
    Ok(Launch {
        limits: resolved,
        args: native,
        level,
        binding: ProjectBinding {
            path: project.into(),
            sha256: sha256(&bytes),
            bytes: bytes.len(),
        },
    })
}

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    if args.command == "init" {
        return init(args, limits);
    }
    args.allowed(
        if args.command == "preview" {
            &[
                "--root",
                "--project",
                "--http",
                "--ticks",
                "--libraries-root",
                "--capacity",
                "--mode",
            ]
        } else {
            &[
                "--root",
                "--project",
                "--capacity",
                "--mode",
                "--evidence",
                "--verify",
                "--libraries-root",
            ]
        },
        false,
    )?;
    site_cli::refuse_mode(args)?;
    let Launch {
        args: native,
        binding,
        level,
        limits: resolved,
    } = launch(args, limits)?;
    let limits = &resolved;
    if args.command == "preview" {
        #[cfg(not(feature = "watch-http"))]
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "preview_unavailable",
                "preview requires --features watch-http",
            ));
        }
        #[cfg(feature = "watch-http")]
        {
            let mut native = native;
            native.values.insert(
                "--http".into(),
                args.values
                    .get("--http")
                    .cloned()
                    .unwrap_or_else(|| "127.0.0.1:0".into()),
            );
            if let Some(ticks) = args.values.get("--ticks") {
                native.values.insert("--ticks".into(), ticks.clone());
            }
            let (mut report, code) = watch_cli::enabled::run(&native, limits, Some(&binding))?;
            report["project"] =
                json!({"path":binding.path,"sha256":binding.sha256,"bytes":binding.bytes});
            report["message"] = json!(if code == 0 {
                "Preview stopped; last installed output retained."
            } else {
                "Preview stopped with a failed or uncertain attempt. Inspect --json observations and retained recovery state before retrying."
            });
            return Ok((report, code));
        }
    }
    #[cfg(feature = "documentation")]
    if native.command == "guide" {
        let (guide, mut result, code) = documentation::build_project(
            &native,
            limits,
            level.ok_or_else(|| Error::missing("guide evidence selection"))?,
            &binding,
        )?;
        kept_cli::put(
            &mut result,
            "project",
            json!({"path":binding.path,"sha256":binding.sha256,"bytes":binding.bytes}),
        );
        if let Some(guide) = guide
            && let Some(fields) = result.as_object_mut()
        {
            if code == 0
                && let Some(mut message) = guide.incomplete_message()
            {
                if let Some(path) = fields.get("evidence").and_then(|e| e["companion"].as_str()) {
                    message.push_str(&format!(" Evidence: {path}"));
                }
                fields.insert("message".into(), Value::String(message));
            }
            fields.insert("guide".into(), json!(guide));
        }
        return Ok((result, code));
    }
    let (mut report, code) = if native.command == "site" {
        site_cli::run_resolved(
            &native,
            limits,
            level.ok_or_else(|| Error::missing("site evidence selection"))?,
            Some(&binding),
        )?
    } else {
        render_cli::run(&native, limits)?
    };
    report["project"] = json!({"path":binding.path,"sha256":binding.sha256,"bytes":binding.bytes});
    if code == 0 {
        let project = args
            .values
            .get("--project")
            .map(|path| format!(" --project {path:?}"))
            .unwrap_or_default();
        let mut message = format!(
            "Installed {}/{}. Preview: regen preview --root {:?}{project}",
            native.get("--output")?,
            report
                .pointer("/convenience/entry")
                .and_then(Value::as_str)
                .unwrap_or("index.html"),
            native.get("--root")?
        );
        if let Some(path) = report
            .pointer("/evidence/companion")
            .and_then(Value::as_str)
        {
            message.push_str(&format!(". Evidence: {path}"));
        }
        #[cfg(feature = "site")]
        if let Some(line) = report
            .get("trust")
            .and_then(site_cli::enabled::copying::Trust::line_of)
        {
            message.push_str(&format!(". {line}"));
        }
        #[cfg(feature = "site")]
        message.push_str(&site_cli::enabled::delivery::processing_line(&report));
        kept_cli::put(&mut report, "message", json!(message));
    }
    Ok((report, code))
}
