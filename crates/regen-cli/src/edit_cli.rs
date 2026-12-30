// SPDX-License-Identifier: Apache-2.0
//! The command stages public output only after the external vault is durable.
//! The MCP entry point runs the same byte operations without filesystem writes.
#![expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: JSON reads yield null for absent keys and writes target constructed or shape-checked objects"
)]
use super::{
    Args, Error, HostRoot, Limits, Path, Result, format_cli, installation, project_cli,
    report_installation, simple,
};
use regen_formats::edit;
use serde_json::{Value, json};
use std::io::Write;

fn usage() -> Error {
    Error::invalid(
        "usage",
        "select edit apply, verify, reverse or redact-trace with the corresponding inputs",
    )
}
fn missing() -> Error {
    Error::invalid(
        "openings_path_required",
        "supply --openings with a private file outside the public directory",
    )
}
const FILES: &[&str] = &[
    "--input",
    "--patch",
    "--predecessor-trace",
    "--trace",
    "--original",
    "--edited",
    "--previous-openings",
];
pub(super) fn options(mut args: Args, values: &[String]) -> Result<Args> {
    let mut iter = values.iter().peekable();
    let mut mode = if iter.peek().is_some_and(|s| !s.starts_with("--")) {
        iter.next().map(String::as_str)
    } else {
        None
    };
    while let Some(k) = iter.next() {
        if k == "--json" && !args.json {
            args.json = true;
            continue;
        }
        if k == "--reverse" && mode.is_none() {
            mode = Some("reverse");
            continue;
        }
        let value = if matches!(
            k.as_str(),
            "--canonical" | "--allow-withheld" | "--hide-original-digest" | "--all-hunks"
        ) {
            "true".into()
        } else {
            iter.next()
                .filter(|x| !x.starts_with("--"))
                .ok_or_else(usage)?
                .clone()
        };
        if matches!(
            k.as_str(),
            "--set" | "--replace" | "--insert" | "--remove" | "--redact" | "--pii" | "--pointer"
        ) {
            args.selected.extend([k.clone(), value]);
        } else if !k.starts_with("--") || args.values.insert(k.clone(), value).is_some() {
            return Err(usage());
        }
    }
    let mode = mode.unwrap_or("apply");
    let allowed: &[&str] = match mode {
        "apply" => &[
            "--format",
            "--input",
            "--patch",
            "--canonical",
            "--allow-withheld",
            "--predecessor-trace",
            "--salt-seed",
            "--hide-original-digest",
            "--output",
            "--destination",
        ],
        "verify" => &["--trace", "--original", "--edited"],
        "reverse" => &["--trace", "--input", "--output", "--destination"],
        "redact-trace" => &[
            "--trace",
            "--all-hunks",
            "--hide-original-digest",
            "--salt-seed",
            "--output",
            "--previous-openings",
        ],
        _ => return Err(usage()),
    };
    if args
        .values
        .keys()
        .any(|k| !matches!(k.as_str(), "--root" | "--openings") && !allowed.contains(&k.as_str()))
        || args.selected.iter().step_by(2).any(|k| {
            if mode == "apply" {
                k == "--pointer"
            } else {
                mode != "redact-trace" || k != "--pointer"
            }
        })
    {
        return Err(usage());
    }
    args.values.insert("mode".into(), mode.into());
    // Resolve absolute paths once to the same root-relative names as other
    // commands. An explicit root always wins.
    let mut paths = Vec::new();
    if args
        .values
        .iter()
        .any(|(k, v)| path_option(k) && Path::new(v).is_absolute())
    {
        let cwd = std::env::current_dir().map_err(|_io| usage())?;
        let mut base = args.values.get("--root").map(|r| cwd.join(r));
        for (k, v) in args.values.iter().filter(|(k, _)| path_option(k)) {
            let p = base.as_ref().unwrap_or(&cwd).join(v);
            paths.push((k.clone(), p));
        }
        if base.is_none() {
            base = cwd
                .ancestors()
                .find(|p| paths.iter().all(|(_, x)| x.starts_with(p)))
                .map(Path::to_owned);
            if let Some((_, first)) = paths.first() {
                base = first
                    .ancestors()
                    .skip(1)
                    .find(|p| paths.iter().all(|(_, x)| x.starts_with(p)))
                    .map(Path::to_owned)
                    .or(base);
            }
        }
        let root = base.ok_or_else(usage)?;
        for (k, p) in paths {
            let rel = p
                .strip_prefix(&root)
                .map_err(|_path| usage())?
                .to_str()
                .ok_or_else(usage)?;
            args.values
                .insert(k, rel.replace(std::path::MAIN_SEPARATOR, "/"));
        }
        args.values
            .insert("--root".into(), root.to_str().ok_or_else(usage)?.into());
    }
    Ok(args)
}
fn path_option(k: &str) -> bool {
    FILES.contains(&k) || matches!(k, "--output" | "--openings")
}
fn patch(args: &Args, raw: Option<&str>) -> Result<Value> {
    let mut patch = raw
        .map(edit::parse)
        .transpose()?
        .unwrap_or_else(|| json!({"format":"regen.edit-patch/1","operations":[]}));
    if !patch.is_object() {
        return Err(usage());
    }
    for [flag, value] in args.selected.as_chunks::<2>().0 {
        let name = flag.trim_start_matches("--");
        let (key, item) = if name == "pii" {
            ("pii", json!(value))
        } else {
            let item = if matches!(name, "set" | "insert" | "replace") {
                let (pointer, v) = value.split_once('=').ok_or_else(usage)?;
                json!({"op":name,"pointer":pointer,"value":edit::parse(v)?})
            } else {
                json!({"op":name,"pointer":value})
            };
            (
                if patch.get("ops").is_some() {
                    "ops"
                } else {
                    "operations"
                },
                item,
            )
        };
        if patch.get(key).is_none() {
            patch[key] = json!([])
        }
        patch[key].as_array_mut().ok_or_else(usage)?.push(item);
    }
    Ok(patch)
}
fn apply(
    format: &str,
    input: &str,
    patch: &Value,
    flags: &Value,
    prev: Option<&str>,
) -> Result<edit::Product> {
    let format = format_cli::canonical_format_name(format);
    let profile = format_cli::profile(format)?;
    #[cfg(feature = "sql")]
    let codec = crate::sql::Codec::default();
    let context = regen_formats::Context {
        rst_markup: profile == regen_formats::Profile::Rst,
        #[cfg(feature = "html-convert")]
        html: Some(&regen_render::html::conversion::READER),
        #[cfg(feature = "sql")]
        sql: regen_formats::sql::Context {
            codec: Some(&codec),
            ..Default::default()
        },
        ..Default::default()
    };
    edit::apply(
        &edit::Request {
            profile,
            format,
            context,
            predecessor: prev,
            canonical: flags["canonical"] == true,
            allow_withheld: flags["allow_withheld"] == true,
            hide_original_digest: flags["hide_original_digest"] == true,
            seed: flags["salt_seed"].as_str(),
        },
        input,
        patch,
    )
}
fn report(a: &edit::Audit, original: bool, edited: bool) -> Value {
    json!({"format":"regen.edit-verification/1","verified":true,"withheld_hunks":a.withheld_hunks,"unchanged_segments":a.segments,"original_checked":original&&a.original_bound,"original_segments_checked":original,"edited_checked":edited,"reversal_checked":a.restored.is_some()})
}
fn store_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let failed = |_err| {
        Error::invalid(
            "openings_write",
            "choose a new private file under an existing directory",
        )
    };
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(failed)?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _cleanup = std::fs::remove_file(path);
        return Err(failed(e));
    }
    Ok(())
}
fn install(
    args: &Args,
    root: &HostRoot,
    limits: &Limits,
    files: Vec<(String, String)>,
    private: Option<Value>,
) -> Result<(Value, u8)> {
    let output = args.get("--output")?;
    let sources = || FILES.iter().filter_map(|k| args.values.get(*k));
    simple::protect_sources(Some(args.root_path()), output, sources())?;
    let vault = args.values.get("--openings");
    if let Some(path) = vault {
        if simple::protect_sources(Some(args.root_path()), output, std::iter::once(path)).is_err() {
            return Err(Error::invalid(
                "openings_inside_output",
                "keep private openings separate from --output",
            ));
        }
        simple::protect_sources(Some(args.root_path()), path, sources())?;
    }
    project_cli::output_path(args.root_path(), output, true)?;
    let names: Vec<_> = files.iter().map(|(name, _)| name.clone()).collect();
    let list: Vec<_> = files
        .iter()
        .map(|(name, s)| project_cli::File {
            path: name.clone(),
            media: "application/octet-stream",
            bytes: s.as_bytes(),
        })
        .collect();
    let (generation, destinations) = project_cli::stage(&list, "surgical-edit", limits)?;
    if let Some(private) = private {
        let path = project_cli::output_path(args.root_path(), vault.ok_or_else(missing)?, true)?;
        store_private(&path, edit::encoded(private)?.as_bytes())?;
    }
    let first = installation(root.install(&generation, &destinations, output, limits));
    let mut result = json!({"format":"regen.edit-result/1","files":names,"output":output});
    let code = report_installation(&mut result, root, output, first, limits, true);
    Ok((result, code))
}
fn capture(root: &HostRoot, path: &str) -> Result<String> {
    String::from_utf8(root.capture(path, 32 << 20)?).map_err(|_utf| usage())
}
fn disclosure_path(trace: &str) -> Result<String> {
    let path = Path::new(trace);
    if path.is_absolute() {
        return path
            .with_file_name("disclosure.json")
            .into_os_string()
            .into_string()
            .map_err(|_path| usage());
    }
    // HostRoot accepts '/' between relative components on every platform.
    Ok(match trace.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/disclosure.json"),
        None => "disclosure.json".to_owned(),
    })
}

#[test]
fn disclosure_siblings_preserve_portable_and_native_paths() -> Result<(), Box<dyn std::error::Error>>
{
    for (trace, sibling) in [
        ("masked/edit-trace.json", "masked/disclosure.json"),
        ("a/b/edit-trace.json", "a/b/disclosure.json"),
        ("edit-trace.json", "disclosure.json"),
    ] {
        assert_eq!(disclosure_path(trace)?, sibling);
    }
    let root = std::env::current_dir()?;
    let dir = root.join("masked");
    let trace = dir.join("edit-trace.json");
    let trace = trace.to_str().ok_or("trace path")?;
    assert_eq!(
        disclosure_path(trace)?,
        dir.join("disclosure.json").to_str().ok_or("sibling path")?
    );
    let args = Args::parse(vec![
        "edit".into(),
        "verify".into(),
        "--root".into(),
        root.to_str().ok_or("root path")?.into(),
        "--trace".into(),
        trace.into(),
    ])?;
    assert_eq!(args.get("--trace")?, "masked/edit-trace.json");
    Ok(())
}

fn target(args: &Args) -> String {
    args.values
        .get("--destination")
        .cloned()
        .unwrap_or_else(|| {
            Path::new(args.values.get("--input").map_or("result", String::as_str))
                .file_name()
                .and_then(|x| x.to_str())
                .unwrap_or("result")
                .into()
        })
}
fn product(args: &Args, root: &HostRoot, limits: &Limits, p: edit::Product) -> Result<(Value, u8)> {
    let mut files = vec![("edit-trace.json".into(), edit::encoded(p.trace)?)];
    if let Some(d) = p.disclosure {
        files.push(("disclosure.json".into(), edit::encoded(d)?))
    }
    if let Some(body) = p.edited {
        files.push((target(args), body));
        if let Some(d) = p.derivation {
            files.push(("derivation.json".into(), edit::encoded(d)?))
        }
    }
    install(args, root, limits, files, p.openings)
}
pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    let root = HostRoot::authorize(args.root_path())?;
    let read = |k: &str| args.values.get(k).map(|p| capture(&root, p)).transpose();
    let flag = |k: &str| args.values.contains_key(k);
    let seed = args.values.get("--salt-seed").map(String::as_str);
    let hide = flag("--hide-original-digest");
    let mode = args.get("mode")?;
    if mode == "apply" {
        let patch = patch(args, read("--patch")?.as_deref())?;
        let flags = json!({"canonical":flag("--canonical"),"allow_withheld":flag("--allow-withheld"),"hide_original_digest":hide,"salt_seed":seed});
        let p = apply(
            args.get("--format")?,
            &read("--input")?.ok_or_else(usage)?,
            &patch,
            &flags,
            read("--predecessor-trace")?.as_deref(),
        )?;
        return product(args, &root, limits, p);
    }
    let trace = edit::parse(&read("--trace")?.ok_or_else(usage)?)?;
    if mode == "redact-trace" {
        let pointers = args
            .selected
            .iter()
            .skip(1)
            .step_by(2)
            .cloned()
            .collect::<Vec<_>>();
        let prior = read("--previous-openings")?
            .as_deref()
            .map(edit::parse)
            .transpose()?;
        let p = edit::redact_trace(
            trace,
            &pointers,
            flag("--all-hunks"),
            hide,
            seed,
            prior.as_ref(),
        )?;
        return product(args, &root, limits, p);
    }
    let vault = read("--openings")?
        .as_deref()
        .map(edit::parse)
        .transpose()?;
    let disclosure = if vault.is_some() {
        let sibling = disclosure_path(args.get("--trace")?)?;
        // As in the inline operation, verify_bytes refuses a missing disclosure.
        capture(&root, &sibling).ok()
    } else {
        None
    };
    let original = read("--original")?;
    let edited = read(if mode == "reverse" {
        "--input"
    } else {
        "--edited"
    })?;
    let a = edit::verify_bytes(
        &trace,
        original.as_deref(),
        edited.as_deref(),
        vault.as_ref(),
        disclosure.as_deref(),
    )?;
    if mode == "verify" {
        return Ok((report(&a, original.is_some(), edited.is_some()), 0));
    }
    if edited.is_none() {
        return Err(usage());
    }
    install(
        args,
        &root,
        limits,
        vec![(target(args), a.restored.ok_or_else(missing)?)],
        None,
    )
}
#[cfg(feature = "mcp")]
pub(super) fn inline(v: &Value) -> Result<Value> {
    let text = |k: &str| v[k].as_str().ok_or_else(usage);
    let parsed = |k: &str| v[k].as_str().map(edit::parse).transpose();
    let mode = v["mode"].as_str().unwrap_or("apply");
    let product = match mode {
        "apply" => apply(
            text("format")?,
            text("input")?,
            &edit::parse(text("patch")?)?,
            v,
            v["predecessor_trace"].as_str(),
        )?,
        "redact-trace" => {
            let pointers = v["pointers"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|k| k.as_str().unwrap_or_default().into())
                .collect::<Vec<_>>();
            edit::redact_trace(
                edit::parse(text("trace")?)?,
                &pointers,
                v["all_hunks"] == true,
                v["hide_original_digest"] == true,
                v["salt_seed"].as_str(),
                parsed("openings")?.as_ref(),
            )?
        }
        "verify" | "reverse" => {
            let original = v["original"].as_str();
            let edited = if mode == "reverse" {
                Some(text("input")?)
            } else {
                v["edited"].as_str()
            };
            let a = edit::verify_bytes(
                &edit::parse(text("trace")?)?,
                original,
                edited,
                parsed("openings")?.as_ref(),
                v["disclosure"].as_str(),
            )?;
            if mode == "verify" {
                return Ok(report(&a, original.is_some(), edited.is_some()));
            }
            return Ok(
                json!({"format":"regen.edit-result/1","restored":a.restored.ok_or_else(missing)?}),
            );
        }
        _ => return Err(usage()),
    };
    if product.openings.is_some() && v["return_openings"] != true {
        return Err(Error::invalid(
            "openings_path_required",
            "set return_openings only on a private channel to retain the preimages",
        ));
    }
    Ok(
        json!({"format":"regen.edit-result/1","edited":product.edited,"trace":product.trace,"derivation":product.derivation,"disclosure":product.disclosure,"openings":product.openings}),
    )
}
