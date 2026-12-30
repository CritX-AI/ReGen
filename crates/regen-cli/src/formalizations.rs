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
    Args, CliOutput, Document, Error, HostRoot, Limits, Result, project_cli, report_installation,
    simple,
};
use model::{Counts, Record, Spec};
use output::{Data, Entry, encode};
use serde::de::DeserializeOwned;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("formalizations", message)
}

struct Inputs<'a> {
    root: &'a HostRoot,
    paths: BTreeSet<String>,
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
            return Err(invalid(
                "more than 4096 file reads; split the specification",
            ));
        }
        let bytes = self
            .root
            .capture(path, self.remaining.min(8 << 20))
            .map_err(|e| {
                invalid(format!(
                    "{path}: {e}; supply a regular file within 8 MiB per file and 64 MiB total"
                ))
            })?;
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
        Document::parse(text.as_bytes(), &Limits::bounded())
            .map_err(|e| invalid(format!("{path}: {e}")))?;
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
                .push(rust::extract(source, &inputs.read(&source.path)?)?);
        }
        evidence.attach(unit, &mut record)?;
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

fn relative<'a>(root: &Path, path: &'a str) -> Result<&'a str> {
    let value = Path::new(path);
    let rel = if value.is_absolute() {
        value.strip_prefix(root).ok().and_then(Path::to_str)
    } else {
        Some(path.strip_prefix("./").unwrap_or(path))
    };
    rel.filter(|s| regen_core::portable_path(s))
        .ok_or_else(|| invalid(format!("{path:?}: choose a path beneath --root")))
}

pub(super) fn run(args: &Args) -> Result<(CliOutput, u8)> {
    args.allowed(&["--root", "--spec", "--output", "--format"], false)?;
    let json = match args.values.get("--format").map(String::as_str) {
        Some("json") => true,
        None => args.json,
        _ => return Err(invalid("use --format json or omit --format for text")),
    };
    let folder = Path::new(args.get("--root")?);
    let dir = fs::canonicalize(folder)
        .map_err(|e| invalid(format!("--root {}: {e}", folder.display())))?;
    let root = HostRoot::authorize(&dir)?;
    let source = relative(&dir, args.get("--spec")?)?;
    let output = relative(&dir, args.get("--output")?)?;
    let mut inputs = Inputs {
        root: &root,
        paths: BTreeSet::new(),
        remaining: 64 << 20,
        files: 0,
    };
    let spec: Spec = inputs.json(source)?;
    spec.validate()?;
    let data = extract(&mut inputs, &spec)?;
    simple::protect_sources(
        Some(&dir),
        output,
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
    let initial = root.install(&generation, &destinations, output, &limits)?;
    let mut installation = json!({});
    if report_installation(&mut installation, &root, output, initial, &limits, true) != 0 {
        return Err(invalid(format!(
            "inspect {output} before retrying: {installation}"
        )));
    }
    let report = if json {
        CliOutput::Json(
            json!({"format":data.format,"id":data.id,"summary":data.summary,
            "output":output, "files":files.iter().map(|f| &f.path).collect::<Vec<_>>()}),
        )
    } else {
        CliOutput::Raw(format!("Wrote {output}/formalizations.md and two JSON files for {} units, {} Lean theorems and {} Kani harnesses.\n",data.summary.units,data.summary.lean_theorems,data.summary.kani_harnesses).into_bytes())
    };
    Ok((report, 0))
}
