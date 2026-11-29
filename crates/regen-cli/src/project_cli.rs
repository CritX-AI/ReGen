// SPDX-License-Identifier: Apache-2.0
//! Closed launch controls; all work stays in the native render/build/install APIs.
use super::*;
use regen_core::{BindingStorage, OutputSink};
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
        let handle = declaration
            .with_view(|d| sink.begin(d))
            .map_err(|e| Error::invalid("project_stage", format!("{e:?}")))?;
        sink.write(handle, file.bytes)
            .map_err(|e| Error::invalid("project_stage", format!("{e:?}")))?;
        sink.end(handle)
            .map_err(|e| Error::invalid("project_stage", format!("{e:?}")))?;
    }
    Ok((sink.finish(request)?, destinations))
}

fn output_path(root: &Path, relative: &str, fresh: bool) -> Result<PathBuf> {
    build::host::validate_destinations(&[("output".into(), relative.into())])?;
    let mut path = root.to_owned();
    let parts = relative.split('/').collect::<Vec<_>>();
    for (i, part) in parts.iter().enumerate() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(_) if fresh && i + 1 == parts.len() => {
                return Err(Error::invalid(
                    "project_exists",
                    "init requires a new directory; existing content is never replaced",
                ));
            }
            Ok(metadata) if metadata.file_type().is_dir() => {}
            Ok(_) => {
                return Err(Error::invalid(
                    "project_path",
                    "output must use real directories, not files or links",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && i + 1 == parts.len() => {}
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
    let files = assets
        .iter()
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
    args: Args,
    binding: ProjectBinding,
}

fn launch(args: &Args, limits: &Limits) -> Result<Launch> {
    let root_path = args.values.get("--root").map_or(".", String::as_str);
    let root = HostRoot::authorize(Path::new(root_path))?;
    let project = args
        .values
        .get("--project")
        .map_or("regen.project.json", String::as_str);
    let bytes = root.capture(project, limits.control_bytes.min(64 * 1024))?;
    let document = Document::parse(&bytes, limits)?;
    let node = document.root();
    node.closed(&[
        "format",
        "kind",
        "config",
        "input",
        "template",
        "resources",
        "output",
    ])?;
    node.field("format")?.constant("regen.project/1")?;
    let kind = node.field("kind")?.string()?;
    let mut values = BTreeMap::from([
        ("--root".into(), root_path.into()),
        ("--output".into(), node.field("output")?.string()?.into()),
    ]);
    let mut sources = BTreeMap::new();
    for member in node.field("resources")?.object()? {
        if !regen_core::portable_path(&member.key) || sources.len() >= 128 {
            return Err(Error::invalid(
                "project_resources",
                "resources require at most 128 portable logical names",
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
    // Capacity and mode are site generation selections of this invocation,
    // never project data. A document project refuses them as unknown arguments.
    for name in ["--capacity", "--mode"] {
        if let Some(value) = args.values.get(name) {
            if kind == "document" {
                return Err(Error::invalid(
                    "usage",
                    "--capacity and --mode apply to site and guide projects",
                ));
            }
            values.insert(name.into(), value.clone());
        }
    }
    let native = Args {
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
            site_cli::enabled::admit_project(&native, &root, limits)?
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
    // Site admission already captured its full closure and planned destinations.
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
        args: native,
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
                "--capacity",
                "--mode",
            ]
        } else {
            &["--root", "--project", "--capacity", "--mode"]
        },
        false,
    )?;
    site_cli::generation_mode(args)?;
    let Launch {
        args: native,
        binding,
    } = launch(args, limits)?;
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
        documentation::build_project(&native)?;
        let output = native.get("--output")?;
        return Ok((
            json!({"output":output, "project":{"path":binding.path,"sha256":binding.sha256,"bytes":binding.bytes},"message":format!("Installed {output}/index.html and {output}/agents/all.txt")}),
            0,
        ));
    }
    let (mut report, code) = if native.command == "site" {
        site_cli::run(&native, limits)?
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
        report["message"] = json!(format!(
            "Installed {}/{}. Preview: regen preview --root {:?}{project}",
            native.get("--output")?,
            report["convenience"]["entry"]
                .as_str()
                .unwrap_or("index.html"),
            native.get("--root")?
        ));
        if let Some(mode) = report["tailored_build"]["mode"].as_str() {
            report["message"] = json!(format!(
                "{}\nTailored build (--mode {mode}): {}.",
                report["message"].as_str().unwrap_or(""),
                site_cli::TAILORED_NOTICE
            ));
        }
    }
    Ok((report, code))
}
