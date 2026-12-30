// SPDX-License-Identifier: Apache-2.0
//! Generate a guide from declared source files and recorded proof results.
//! No input is executed. All three products share one staged installation.
mod lean;
mod model;
mod output;
mod records;
mod rust;
mod syntax;

use super::{
    Args, CliOutput, Disposition, Document, Error, HostRoot, Limits, Result, format_cli,
    installation, project_cli, report_installation, simple,
};
use model::{Counts, Record, Spec};
use output::{Data, Entry, encode};
use serde::de::DeserializeOwned;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
};

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("formalizations", message)
}

fn at_path(path: &str) -> impl FnOnce(Error) -> Error + '_ {
    move |mut error| {
        if !error
            .message
            .strip_prefix(path)
            .is_some_and(|s| s.starts_with(':'))
        {
            error.message = format!("{path}: {}", error.message);
        }
        error
    }
}

struct Inputs<'a> {
    root: &'a HostRoot,
    paths: BTreeSet<String>,
    manifests: BTreeMap<String, rust::Manifest>,
    remaining: u64,
    files: usize,
}

impl Inputs<'_> {
    fn read(&mut self, path: &str) -> Result<String> {
        if !regen_core::portable_path(path) {
            return Err(invalid(format!(
                "{path:?}: use a relative path below --root without parent steps"
            )));
        }
        self.files += 1;
        if self.files > 4096 {
            return Err(Error::limit(
                "more than 4096 file reads; split the specification",
            ));
        }
        let bytes = self
            .root
            .capture(path, self.remaining.min(8 << 20))
            .map_err(at_path(path))?;
        self.remaining -= bytes.len() as u64;
        self.paths.insert(path.into());
        let text =
            String::from_utf8(bytes).map_err(|e| invalid(format!("{path}: supply UTF-8: {e}")))?;
        if text.contains('\0') {
            return Err(invalid(format!("{path}: remove embedded NUL bytes")));
        }
        Ok(text)
    }

    fn json<T: DeserializeOwned>(&mut self, path: &str) -> Result<T> {
        let text = self.read(path)?;
        Document::parse(text.as_bytes(), &Limits::bounded()).map_err(at_path(path))?;
        serde_json::from_str(&text).map_err(|e| invalid(format!("{path}: {e}")))
    }
}

fn extract<'a>(inputs: &mut Inputs<'_>, spec: &'a Spec) -> Result<Data<'a>> {
    let mut evidence = records::Evidence::load(inputs, spec)?;
    let mut data = Data {
        format: "regen.formalizations/1",
        id: &spec.id,
        title: &spec.title,
        description: &spec.description,
        source_links: &spec.source_links,
        inputs: json!({"lean_tsv":spec.lean_tsv, "kani_tsv":spec.kani_tsv, "agreement_tsv":spec.agreement_tsv,
            "requirements_md":spec.requirements_md, "assurance_case_json":spec.assurance_case_json}),
        require_complete_coverage: spec.require_complete_coverage,
        summary: Counts::default(),
        layers: BTreeMap::new(),
        units: Vec::new(),
    };
    for unit in &spec.units {
        let mut record = Record::default();
        for path in &unit.lean_modules {
            record.lean.push(lean::extract(path, &inputs.read(path)?)?);
        }
        for source in &unit.rust_sources {
            record
                .rust
                .push(evidence.rust(source, &inputs.read(&source.path)?)?);
        }
        evidence.attach(inputs, unit, &mut record)?;
        let mut counts = Counts::default();
        counts.add(&record)?;
        data.summary.add(&record)?;
        data.layers
            .entry(unit.layer.clone())
            .or_default()
            .add(&record)?;
        data.units.push(Entry {
            unit,
            record,
            counts,
        });
    }
    if spec.require_complete_coverage {
        evidence.check()?;
    }
    Ok(data)
}

fn host_io(path: &Path, error: io::Error) -> Error {
    Error::new(
        Disposition::ProviderError,
        "host_io",
        format!("{}: {error}", path.display()),
    )
}

fn canonical(path: &str) -> Result<PathBuf> {
    fs::canonicalize(path).map_err(|e| host_io(Path::new(path), e))
}

// A host alias can name --root itself. Keep the original suffix below it so
// HostRoot still sees links in the source tree, even if they lead outside it.
fn resolve(root: &Path, path: &str) -> Result<PathBuf> {
    let value = Path::new(path);
    if value.components().any(|c| c == Component::ParentDir) {
        return Err(invalid(format!(
            "{path:?}: choose a path without parent steps"
        )));
    }
    if !value.is_absolute() {
        return Ok(value.to_owned());
    }
    match fs::symlink_metadata(value) {
        Ok(meta) if meta.is_symlink() => {
            return Err(Error::invalid(
                "symlink",
                format!("{path:?}: choose a path without a symlink"),
            ));
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(host_io(value, e)),
        _ => {}
    }
    // For an external destination retain the first (deepest) existing
    // ancestor's canonical spelling and append any not-yet-created names.
    let mut target = None;
    for ancestor in value.ancestors() {
        let mut base = match fs::canonicalize(ancestor) {
            Ok(base) => base,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(host_io(ancestor, e)),
        };
        let at_root = base == root;
        if !at_root && target.is_some() {
            continue;
        }
        let suffix = value
            .strip_prefix(ancestor)
            .map_err(|_prefix| invalid("invalid path ancestor"))?;
        base.extend(suffix);
        if at_root || base == value {
            return Ok(base);
        }
        target = Some(base);
    }
    target.ok_or_else(|| invalid(format!("{path:?}: choose an existing root")))
}

fn portable(root: &Path, value: &Path) -> Result<String> {
    let refused = || invalid(format!("{value:?}: choose a path beneath --root"));
    let mut rel = String::new();
    if value.is_absolute() {
        let suffix = value.strip_prefix(root).map_err(|_prefix| refused())?;
        for component in suffix.components() {
            let Component::Normal(name) = component else {
                return Err(refused());
            };
            if !rel.is_empty() {
                rel.push('/');
            }
            rel.push_str(name.to_str().ok_or_else(refused)?);
        }
    } else {
        let path = value.to_str().ok_or_else(refused)?;
        rel.push_str(path.strip_prefix("./").unwrap_or(path));
    }
    if !regen_core::portable_path(&rel) {
        return Err(refused());
    }
    Ok(rel)
}

fn relative(root: &Path, path: &str) -> Result<String> {
    portable(root, &resolve(root, path)?)
}

// Only an explicit absolute --output can select a second host root. Use its
// parent for both installation and recovery, keeping the input tree disjoint.
fn destination<'a>(
    folder: &'a str,
    dir: &Path,
    requested: &'a str,
    sources: impl Iterator<Item = impl AsRef<str>>,
) -> Result<(&'a str, String)> {
    let target = resolve(dir, requested)?;
    if !target.is_absolute() || target.starts_with(dir) {
        let output = portable(dir, &target)?;
        simple::protect_sources(Some(dir), &output, sources)?;
        return Ok((folder, output));
    }
    let path = Path::new(requested);
    let invalid_path = || invalid("choose an absolute output directory separate from --root");
    let parent = path
        .parent()
        .and_then(Path::to_str)
        .ok_or_else(invalid_path)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(invalid_path)?;
    project_cli::output_path(&canonical(parent)?, name, false)?;
    if simple::paths_overlap(dir, &target)? {
        return Err(invalid_path());
    }
    Ok((parent, name.to_owned()))
}

pub(super) fn run(args: &Args) -> Result<(CliOutput, u8)> {
    args.allowed(&["--root", "--spec", "--output", "--format"], false)?;
    let json = match args.values.get("--format").map(String::as_str) {
        Some("json") => true,
        None => args.json,
        _ => return Err(invalid("use --format json or omit --format for text")),
    };
    let folder = args.get("--root")?;
    let dir = canonical(folder)?;
    let input_root = HostRoot::authorize(&dir)?;
    let source = relative(&dir, args.get("--spec")?)?;
    let requested = args.get("--output")?;
    let mut inputs = Inputs {
        root: &input_root,
        paths: BTreeSet::new(),
        manifests: BTreeMap::new(),
        remaining: 64 << 20,
        files: 0,
    };
    let spec: Spec = inputs.json(&source)?;
    spec.validate()?;
    let data = extract(&mut inputs, &spec)?;
    let (install_dir, output) = destination(
        folder,
        &dir,
        requested,
        inputs.paths.iter().chain(spec.source_links.keys()),
    )?;
    let diagram = data.composition()?;
    let markdown = data.markdown(&diagram)?;
    let records = encode(&data, 64 << 20)?;
    let files = [
        project_cli::File {
            path: "formalizations-data.json".into(),
            media: "application/json",
            bytes: &records,
        },
        project_cli::File {
            path: "composition.diagram.json".into(),
            media: "application/json",
            bytes: diagram.as_bytes(),
        },
        project_cli::File {
            path: "formalizations.md".into(),
            media: "text/markdown",
            bytes: &markdown,
        },
    ];
    let limits = Limits::bounded();
    let (generation, destinations) = project_cli::stage(&files, "formalizations", &limits)?;
    let root = HostRoot::authorize(Path::new(install_dir))?;
    let mut report = json!({
        "format": data.format, "id": data.id, "summary": data.summary,
        "output": requested, "files": files.iter().map(|f| &f.path).collect::<Vec<_>>()
    });
    let initial = installation(root.install(&generation, &destinations, &output, &limits));
    let code = report_installation(&mut report, &root, &output, initial, &limits, true);
    let result = if code != 0 {
        let failure = format_cli::failed_installation(&report, install_dir, &output);
        if json {
            CliOutput::Json(failure)
        } else {
            let reason = failure
                .pointer("/installation/error")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("synchronization or cleanup is incomplete");
            let command = failure
                .pointer("/next/command")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("regen recover --help");
            CliOutput::Raw(format!(
                "Installation needs attention: {reason}. Inspect retained state before retrying.\n{command}\n"
            ).into_bytes())
        }
    } else if json {
        CliOutput::Json(report)
    } else {
        CliOutput::Raw(format!(
            "Wrote {requested}/formalizations.md and two JSON files for {} units, {} Lean theorems and {} Kani harnesses.\n",
            data.summary.units, data.summary.lean_theorems, data.summary.kani_harnesses
        ).into_bytes())
    };
    Ok((result, code))
}
