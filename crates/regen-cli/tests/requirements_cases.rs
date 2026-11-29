// SPDX-License-Identifier: Apache-2.0
//! The release gate of the requirements conversions: every frozen case set of every conversion table,
//! measured by this build's `regen measure --cases` and held to what the gate demands.
//!
//! A case set is `examples/transformations/inputs/requirements/cases.<conversion>.<set>.json`: each case names its
//! input and the outcome expected of it, written before it ran; the witnesses are the files under `witness/`.
//! Measured here, every set holds:
//!
//! - every case meets its expectation, and no case is invalid or failed;
//! - every refusal is declared by the table, located in the input and leaves no output;
//! - no case pairs a kind of the source with one of the target that no rule declares (`exercise.undeclared` 0);
//! - every typed value of a completed case is accounted for: mapped, or excluded by a named policy (no `failed`, no
//!   `unknown`), but where `SHAPE` states why not;
//! - over all sets of a conversion, every rule of its table fired, but those `UNREACHABLE` names with the reason, and
//!   each of those indeed did not.
//!
//! The numbers say what the conversions did to these inputs; they are no claim about any other file.
#![cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const LIBRARY: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/transformations"
);
const W: &str = "inputs/requirements/witness/";
/// Each frozen set: its name, the two formats, and the resources it binds (relative to the library).
const SETS: &[(&str, &str, &str, &[&str])] = &[
    (
        "reqif-to-rst-needs.exercise",
        "reqif",
        "rst-needs",
        &[
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "reduce.loss.json",
        ],
    ),
    (
        "rst-needs-to-reqif.exercise",
        "rst-needs",
        "reqif",
        &[
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "reduce.loss.json",
        ],
    ),
    (
        "rst-needs-to-reqif.refuse",
        "rst-needs",
        "reqif",
        &[
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "refuse.loss.json",
        ],
    ),
    (
        "rst-needs-to-reqif.computing",
        "rst-needs",
        "reqif",
        &[
            "--needs-config",
            "computing.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "exclude.loss.json",
        ],
    ),
    (
        "reqif-to-sysml.exercise",
        "reqif",
        "sysml",
        &["--mapping", "mapping.json", "--loss", "reduce.loss.json"],
    ),
    (
        "sysml-to-reqif.exercise",
        "sysml",
        "reqif",
        &["--mapping", "mapping.json", "--loss", "reduce.loss.json"],
    ),
    (
        "sysml-to-reqif.refuse",
        "sysml",
        "reqif",
        &["--mapping", "mapping.json", "--loss", "refuse.loss.json"],
    ),
    (
        "rst-needs-to-sysml.exercise",
        "rst-needs",
        "sysml",
        &[
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "reduce.loss.json",
        ],
    ),
    (
        "rst-needs-to-sysml.refuse",
        "rst-needs",
        "sysml",
        &[
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "refuse.loss.json",
        ],
    ),
    (
        "rst-needs-to-sysml.computing",
        "rst-needs",
        "sysml",
        &[
            "--needs-config",
            "computing.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "exclude.loss.json",
        ],
    ),
    (
        "sysml-to-rst-needs.exercise",
        "sysml",
        "rst-needs",
        &[
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "reduce.loss.json",
        ],
    ),
    (
        "sysml-to-rst-needs.refuse",
        "sysml",
        "rst-needs",
        &[
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "refuse.loss.json",
        ],
    ),
    (
        "reqif-to-needs-config.exercise",
        "reqif",
        "toml",
        &[
            "--conversion",
            "reqif-to-needs-config",
            "--mapping",
            "mapping.json",
            "--loss",
            "exclude.loss.json",
        ],
    ),
    (
        "json-records-to-requirements.exercise",
        "json",
        "json",
        &[
            "--conversion",
            "json-records-to-requirements",
            "--mapping",
            "records-mapping.json",
        ],
    ),
    (
        "requirements-to-json-records.exercise",
        "json",
        "json",
        &[
            "--conversion",
            "requirements-to-json-records",
            "--mapping",
            "records-mapping.json",
        ],
    ),
];
/// Why a rule of a table can fire for no measured case.
const DERIVED: &str =
    "a second, derived output of one source value; dispositions link one output per value";
const SHAPE: &str = "container identity is not measured across an array-to-object reshape; no equality or container mapping is claimed";
const UNWRITTEN: &str =
    "the writer spells multi-valued as the schema's array type, never as a boolean";
/// The rules no case exercises: conversion, the rule's source kind (`document`, or `*` for any) and condition, and the reason.
const UNREACHABLE: &[(&str, &str, &str, &str)] = &[
    (
        "rst-needs-to-reqif",
        "rst/item-id",
        "also as ReqIF.ForeignID",
        DERIVED,
    ),
    (
        "rst-needs-to-reqif",
        "rst/link-target",
        "relation identifier derived",
        DERIVED,
    ),
    (
        "rst-needs-to-reqif",
        "rst/node-item",
        "node identifier derived",
        DERIVED,
    ),
    (
        "reqif-to-needs-config",
        "reqif/meta-boolean",
        "multi-valued",
        UNWRITTEN,
    ),
    (
        "json-records-to-requirements",
        "json/array",
        "array of records, as items",
        SHAPE,
    ),
    (
        "json-records-to-requirements",
        "json/object",
        "container above the records",
        SHAPE,
    ),
    (
        "requirements-to-json-records",
        "json/object",
        "items, as the array of records",
        SHAPE,
    ),
];

static NEXT: AtomicU64 = AtomicU64::new(0);
/// A scratch copy of the requirements inputs (without the example projects): the root the measurements read and write under.
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-requirements-cases-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fn copy(from: &Path, to: &Path) {
            fs::create_dir_all(to).unwrap();
            for entry in fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                let name = entry.file_name();
                if name == "projects" || name == "__pycache__" {
                    continue;
                }
                if entry.file_type().unwrap().is_dir() {
                    copy(&entry.path(), &to.join(&name));
                } else {
                    fs::copy(entry.path(), to.join(&name)).unwrap();
                }
            }
        }
        copy(
            &Path::new(LIBRARY).join("inputs/requirements"),
            &path.join("inputs/requirements"),
        );
        fs::create_dir(path.join("out")).unwrap();
        Self(path)
    }
    fn json(&self, name: &str) -> Value {
        serde_json::from_slice(
            &fs::read(self.0.join(name)).unwrap_or_else(|error| panic!("{name}: {error}")),
        )
        .unwrap()
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn metric<'v>(record: &'v Value, id: &str) -> Option<&'v Value> {
    record["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|metric| metric["id"] == id)
}
fn share(record: &Value, id: &str) -> (u64, u64) {
    metric(record, id).map_or((0, 0), |metric| {
        (
            metric["value"].as_u64().unwrap_or(0),
            metric["of"].as_u64().unwrap_or(0),
        )
    })
}

#[test]
fn list_default_preserves_both_values_in_order() {
    let root = Root::new();
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&root.0)
        .args([
            "convert",
            "--from",
            "reqif",
            "--to",
            "toml",
            "--conversion",
            "reqif-to-needs-config",
            "--input",
            "inputs/requirements/witness/list-default.reqif",
            "--mapping",
            "inputs/requirements/witness/mapping.json",
            "--loss",
            "inputs/requirements/witness/exclude.loss.json",
            "--output",
            "out/config",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = fs::read_to_string(root.0.join("out/config/result.toml")).unwrap();
    let fields = text.split_once("[needs.fields.platforms]").unwrap().1;
    assert!(
        fields
            .lines()
            .any(|line| line == "default = [\"bench\", \"vehicle\"]"),
        "{text}"
    );
}

#[test]
fn every_rule_of_every_requirements_table_is_exercised_by_a_frozen_case() {
    let root = Root::new();
    // Per conversion: its rules (source kind, condition) and how often each fired over all its sets.
    type Fired = (Vec<(String, String)>, Vec<u64>);
    let mut tables: BTreeMap<String, Fired> = BTreeMap::new();
    let mut problems: Vec<String> = Vec::new();
    for (set, from, to, resources) in SETS {
        let conversion = set.split('.').next().unwrap();
        let mut args: Vec<String> = vec![
            "measure".into(),
            "--from".into(),
            (*from).into(),
            "--to".into(),
            (*to).into(),
            "--cases".into(),
            format!("inputs/requirements/cases.{set}.json"),
            "--output".into(),
            format!("out/{set}"),
            "--json".into(),
        ];
        for pair in resources.chunks(2) {
            args.push(pair[0].into());
            args.push(if pair[0] == "--conversion" {
                pair[1].into()
            } else {
                format!("{W}{}", pair[1])
            });
        }
        let output = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&root.0)
            .args(&args)
            .output()
            .unwrap();
        assert!(
            root.0
                .join(format!("out/{set}/regen-metrics-set.json"))
                .exists(),
            "{set}: no set record\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let record = root.json(&format!("out/{set}/regen-metrics-set.json"));
        let population = &record["population"];
        if population["invalid"] != 0
            || population["failed"] != 0
            || population["held"] != 0
            || population["missing"] != 0
        {
            problems.push(format!("{set}: population {population}"));
        }
        for id in [
            "refusal.expected",
            "refusal.declared",
            "refusal.located",
            "refusal.no_output",
        ] {
            let (value, of) = share(&record, id);
            if value != of {
                problems.push(format!("{set}: {id} {value} of {of}"));
            }
        }
        for adapter in record["adapters"].as_array().unwrap() {
            let rules = adapter["rules"].as_array().unwrap();
            let entry = tables
                .entry(adapter["id"].as_str().unwrap().to_owned())
                .or_insert_with(|| {
                    (
                        rules
                            .iter()
                            .map(|rule| {
                                (
                                    rule["source"].as_str().unwrap_or("*").to_owned(),
                                    rule["when"].as_str().unwrap_or("").to_owned(),
                                )
                            })
                            .collect(),
                        vec![0; rules.len()],
                    )
                });
            for rule in rules {
                entry.1[rule["index"].as_u64().unwrap() as usize] +=
                    rule["fired"].as_u64().unwrap();
            }
        }
        let mut members: Vec<PathBuf> = fs::read_dir(root.0.join(format!("out/{set}/members")))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.to_string_lossy().ends_with(".metrics.json"))
            .collect();
        members.sort();
        for path in members {
            let member: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let case = path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .trim_end_matches(".metrics.json")
                .to_owned();
            if let Some(undeclared) = metric(&member, "exercise.undeclared")
                && undeclared["value"].as_u64().unwrap_or(0) != 0
            {
                problems.push(format!("{set} {case}: undeclared {}", undeclared["parts"]));
            }
            if member["disposition"] != "completed" {
                continue;
            }
            for kind in member["kinds"].as_array().unwrap() {
                // Two arrays and their two keys change shape on this records witness (SHAPE).
                let unknown = if conversion == "json-records-to-requirements"
                    && case == "records"
                    && matches!(
                        kind["kind"].as_str(),
                        Some("json/array" | "json/string-key")
                    ) {
                    2
                } else {
                    0
                };
                if kind["failed"] != 0 || kind["unknown"] != unknown {
                    problems.push(format!(
                        "{set} {case}: {} failed {} unknown {}",
                        kind["kind"], kind["failed"], kind["unknown"]
                    ));
                }
            }
        }
    }
    // The nine tables of the reqif, rst and sysml conversions have their sets.
    let built: BTreeSet<String> = [
        "reqif-to-rst-needs",
        "rst-needs-to-reqif",
        "reqif-to-sysml",
        "sysml-to-reqif",
        "rst-needs-to-sysml",
        "sysml-to-rst-needs",
        "reqif-to-needs-config",
        "json-records-to-requirements",
        "requirements-to-json-records",
    ]
    .map(str::to_owned)
    .into();
    assert_eq!(tables.keys().cloned().collect::<BTreeSet<_>>(), built);
    for (conversion, (rules, fired)) in &tables {
        for (index, ((source, when), count)) in rules.iter().zip(fired).enumerate() {
            let exempt = UNREACHABLE.iter().find(|(id, kind, condition, _)| {
                id == conversion && kind == source && condition == when
            });
            match (count, exempt) {
                (0, None) => problems.push(format!("{conversion} rule {index} ({source} | {when}): exercised by no case")),
                (1.., Some((.., reason))) => problems.push(format!("{conversion} rule {index} ({source} | {when}): listed as unreachable ({reason}) and fired {count} times")),
                _ => {}
            }
        }
    }
    for (conversion, kind, when, _) in UNREACHABLE {
        assert!(
            tables[*conversion]
                .0
                .iter()
                .any(|(source, condition)| source == kind && condition == when),
            "{conversion}: no rule {kind} | {when}"
        );
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
