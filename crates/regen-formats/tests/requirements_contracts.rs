// SPDX-License-Identifier: Apache-2.0
//! The frozen contracts of the requirements formats, held to each other: format models against the
//! compiled kinds, rule tables against the models, conversion modes against tables and schema, and the
//! synthetic example instances against the models. Nothing here runs a reader: none exists yet.
#![cfg(feature = "requirements")]
use regen_formats::{
    Profile,
    model::Model,
    requirements::kinds,
    rules::{Table, TableEffect},
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn contracts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("contracts/requirements")
}
fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/transformations/inputs/requirements")
}
fn json(path: &Path) -> Value {
    serde_json::from_slice(
        &std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
    )
    .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
/// A format: its name, the kinds its model declares and its profile.
type FormatRow = (
    &'static str,
    &'static [(&'static str, &'static str)],
    Profile,
);
const FORMATS: [FormatRow; 5] = [
    ("reqif", kinds::REQIF, Profile::Reqif),
    ("rst-needs", kinds::RST_NEEDS, Profile::RstNeeds),
    ("needs-json", kinds::NEEDS_JSON, Profile::NeedsJson),
    ("sysml", kinds::SYSML, Profile::Sysml),
    ("sysml-json", kinds::SYSML_JSON, Profile::SysmlJson),
];
/// The kinds a table may name on a side: a frozen model, or the model this build declares for JSON and TOML.
fn model_of(name: &str) -> BTreeMap<String, String> {
    let declared = |profile: Profile| {
        regen_formats::model::declared(profile).map(|model| {
            model
                .kinds
                .into_iter()
                .map(|kind| (kind.kind, kind.class))
                .collect()
        })
    };
    match name {
        "json-rfc8259-unique-utf8" => declared(Profile::Json).unwrap(),
        "csv-rfc4180-header-utf8" => declared(Profile::Csv).unwrap_or_default(),
        "tsv-header-utf8" => declared(Profile::Tsv).unwrap_or_default(),
        "jsonl-utf8-any-value" => declared(Profile::Jsonl).unwrap_or_default(),
        // Without the feature the TOML side is not held; the table is still parsed and checked for conflicts.
        "toml11" => declared(Profile::Toml).unwrap_or_default(),
        // A table and a model name a format by its profile id; the model files keep the command names.
        other => {
            let (file, ..) = FORMATS
                .iter()
                .find(|(_, _, profile)| profile.id() == other)
                .unwrap_or_else(|| panic!("{other}: no frozen model"));
            Model::parse(
                &std::fs::read(contracts().join(format!("models/{file}.model.json"))).unwrap(),
            )
            .unwrap()
            .kinds
            .into_iter()
            .map(|kind| (kind.kind, kind.class))
            .collect()
        }
    }
}

#[test]
fn models_are_closed_data_and_equal_the_compiled_kinds() {
    for (name, compiled, profile) in FORMATS {
        let model = Model::parse(
            &std::fs::read(contracts().join(format!("models/{name}.model.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(
            model.profile,
            profile.id(),
            "{name}: a model names its profile by its id"
        );
        assert_eq!(
            model
                .kinds
                .iter()
                .map(|kind| (kind.kind.as_str(), kind.class.as_str()))
                .collect::<Vec<_>>(),
            compiled,
            "{name}"
        );
        // A profile is declared here and stays unavailable until its package implements it; its model is declared with it.
        assert_eq!(
            profile.available(),
            regen_formats::requirements::implemented(profile),
            "{name}"
        );
        assert_eq!(
            regen_formats::model::declared(profile).is_some(),
            profile.available(),
            "{name}"
        );
    }
    let profiles = json(&contracts().join("profiles.json"));
    assert_eq!(profiles["profiles"].as_array().map(Vec::len), Some(5));
    let markup: Value = serde_json::from_slice(Profile::Rst.contract()).unwrap();
    let plain = &markup["profiles"][0];
    assert_eq!(plain["cli"], "rst");
    assert_eq!(plain["id"], Profile::Rst.id());
    assert_eq!(
        plain["value_relation"],
        regen_formats::measure::laws::value_relation(Profile::Rst)
    );
    assert!(!regen_formats::is_requirements(Profile::Rst));
    for (cli, profile) in [
        ("reqif", Profile::Reqif),
        ("rst-needs", Profile::RstNeeds),
        ("needs-json", Profile::NeedsJson),
        ("sysml", Profile::Sysml),
        ("sysml-json", Profile::SysmlJson),
    ] {
        assert!(regen_formats::is_requirements(profile));
        let entry = profiles["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["cli"] == cli)
            .unwrap_or_else(|| panic!("{cli}"));
        assert_eq!(entry["id"], profile.id(), "{cli}");
        assert_eq!(
            entry["value_relation"],
            regen_formats::measure::laws::value_relation(profile),
            "{cli}"
        );
    }
    // The existing tables are untouched: a requirements table is listed only beside its conversion, after them.
    let (existing, registered) = (
        regen_formats::DATA_CONVERSIONS
            .iter()
            .filter(|(_, a, b)| a.available() && b.available())
            .count()
            + [Profile::Json, Profile::Toml, Profile::Yaml, Profile::Jsonl]
                .into_iter()
                .filter(|p| p.available())
                .count(),
        regen_formats::requirements::tables(),
    );
    #[cfg(feature = "markdown")]
    let extra_markdown = 1 + regen_formats::frontmatter::tables().len();
    #[cfg(not(feature = "markdown"))]
    let extra_markdown = 0;
    #[cfg(feature = "workload")]
    let extra_workload = regen_formats::workload_spec::profile::tables().len();
    #[cfg(not(feature = "workload"))]
    let extra_workload = 0;
    assert_eq!(
        regen_formats::rules::all().len(),
        existing
            + registered.len()
            + (regen_formats::CSV_CONVERSIONS.len() + 2) * usize::from(cfg!(feature = "csv"))
            + 23 * usize::from(cfg!(feature = "sql"))
            + usize::from(cfg!(feature = "html-convert"))
            + regen_formats::TOML_RECORD_CONVERSIONS
                .iter()
                .filter(|(_, a, b)| a.available() && b.available())
                .count()
            + regen_formats::MARKUP_CONVERSIONS
                .iter()
                .filter(|(mode, from, to)| {
                    from.available()
                        && to.available()
                        && (!matches!(
                            *mode,
                            "asciidoc-to-html-checked" | "html-to-asciidoc-checked"
                        ) || cfg!(feature = "html-convert"))
                })
                .count()
            + extra_markdown
            + extra_workload
            + 2 * usize::from(cfg!(all(feature = "rst", feature = "csv")))
            + regen_formats::FOUNDATION_CONVERSIONS
                .iter()
                .filter(|(_, a, b)| a.available() && b.available())
                .count()
            + regen_formats::FOUNDATION_PROFILES
                .iter()
                .filter(|p| p.available())
                .count()
            + regen_formats::CERT_CONVERSIONS
                .iter()
                .filter(|(_, a, b)| a.available() && b.available())
                .count()
            + regen_formats::CERT_PROFILES
                .iter()
                .filter(|p| p.available())
                .count()
            + 3 * (usize::from(cfg!(feature = "xml")) + usize::from(cfg!(feature = "xhtml")))
    );
    for table in &registered {
        assert!(
            (table.source == Profile::Rst && table.target == Profile::Rst)
                || regen_formats::requirements::is(table.source)
                || regen_formats::requirements::is(table.target)
                || regen_formats::REQUIREMENTS_MODES.contains(&table.id),
            "{}",
            table.id
        );
        assert!(
            table.id == "same-profile"
                || regen_formats::REQUIREMENTS_CONVERSIONS.contains(&(
                    table.id,
                    table.source,
                    table.target
                )),
            "{} is declared between its two profiles",
            table.id
        );
    }
}

fn mapping_excludes_cell_kind(table: &Table, kind: &str) -> bool {
    // Number and Boolean cells in JSON tables are handled by column role, not by kind.
    matches!(kind, "json/boolean" | "json/number")
        && matches!(
            table.id.as_str(),
            "json-table-to-requirements" | "jsonl-table-to-requirements"
        )
        && table.rules.iter().any(|rule| {
            rule.universe == "typed_values"
                && rule.source.is_none()
                && rule.when == "member the mapping excludes"
                && matches!(rule.effect, TableEffect::Excluded)
        })
}

#[test]
fn rule_tables_are_accepted_and_name_only_kinds_of_their_models() {
    let conversions = json(&contracts().join("conversions.json"));
    let modes: BTreeSet<&str> = conversions["conversions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    let schema =
        json(&Path::new(env!("CARGO_MANIFEST_DIR")).join("contracts/conversion.schema.json"));
    let enumerated: BTreeSet<&str> = schema["properties"]["mode"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mode| mode.as_str().unwrap())
        .collect();
    assert!(
        modes.is_subset(&enumerated),
        "every mode is a value of the conversion contract"
    );
    let mut tables = 0;
    for entry in std::fs::read_dir(contracts().join("rules")).unwrap() {
        let path = entry.unwrap().path();
        let table = Table::parse(&std::fs::read(&path).unwrap())
            .unwrap_or_else(|error| panic!("{}: {}", path.display(), error.message));
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            format!("{}.rules.json", table.id)
        );
        assert!(
            modes.contains(table.id.as_str())
                && table.conflicts().is_empty()
                && table.rules.len() <= 64,
            "{}",
            table.id
        );
        let (source, target) = (model_of(&table.source), model_of(&table.target));
        let kind = |path: &[String]| {
            if path.is_empty() {
                "document".to_owned()
            } else {
                path.join("/")
            }
        };
        let mut named = BTreeSet::new();
        for rule in table
            .rules
            .iter()
            .filter(|rule| rule.universe == "typed_values")
        {
            if let Some(path) = &rule.source {
                assert!(
                    source.is_empty() || source.contains_key(&kind(path)),
                    "{}: source kind {}",
                    table.id,
                    kind(path)
                );
                named.insert(kind(path));
            }
            if let TableEffect::Mapped { target: path } = &rule.effect {
                assert!(
                    target.is_empty() || target.contains_key(&kind(path)),
                    "{}: target kind {}",
                    table.id,
                    kind(path)
                );
            }
        }
        // No kind of the source model is left without a rule.
        assert_eq!(
            source
                .keys()
                .filter(|kind| !named.contains(*kind) && !mapping_excludes_cell_kind(&table, kind))
                .collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "{}: unaddressed kinds",
            table.id
        );
        let declared = conversions["conversions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == table.id.as_str())
            .unwrap();
        assert_eq!(
            table.round_trip.as_ref().map(|trip| (
                trip.inverse.as_str(),
                trip.preformatted.as_str(),
                trip.otherwise.as_str()
            )),
            declared["inverse"].as_str().map(|inverse| (
                inverse,
                declared["preformatted"].as_str().unwrap(),
                declared["otherwise"].as_str().unwrap()
            )),
            "{}: declared inverse",
            table.id
        );
        tables += 1;
    }
    assert_eq!(tables, modes.len() - 1); // same-profile uses each format's own table.
}

#[test]
fn the_synthetic_examples_are_within_the_models() {
    for name in [
        "lock.reqif.json",
        "lock.rst.json",
        "lock.sysml.json",
        "lock.needs.json",
        "records.json",
        "records.view.json",
        "mapping.json",
        "records-mapping.json",
        "loss.json",
        "cases.reqif-to-json.json",
        "cases.rst-needs-to-json.json",
        "cases.sysml-to-json.json",
        "cases.reqif-to-rst-needs.json",
        "cases.rst-needs-to-sysml.json",
    ] {
        json(&examples().join(name));
    }
    for name in [
        "requirements-view.schema.json",
        "requirements-mapping.schema.json",
        "requirements-loss.schema.json",
        "records-mapping.schema.json",
        "table-mapping.schema.json",
        "sphinx-needs-config-keys.json",
    ] {
        json(&contracts().join(name));
    }
    for (format, artifact) in [
        ("reqif", "lock.reqif"),
        ("rst-needs", "lock.rst"),
        ("sysml", "lock.sysml"),
    ] {
        let profile = FORMATS.iter().find(|(name, ..)| *name == format).unwrap().2;
        let (model, list) = (
            model_of(profile.id()),
            json(&examples().join(format!("lock.{format}.elements.json"))),
        );
        assert_eq!(
            (list["profile"].as_str(), list["artifact_sha256"].as_str()),
            (
                Some(format),
                Some(
                    regen_core::sha256(&std::fs::read(examples().join(artifact)).unwrap()).as_str()
                )
            ),
            "{format}"
        );
        let mut seen = BTreeSet::new();
        for element in list["elements"].as_array().unwrap() {
            assert_eq!(
                model
                    .get(element["kind"].as_str().unwrap())
                    .map(String::as_str),
                element["class"].as_str(),
                "{format}: {}",
                element["address"]
            );
            assert!(
                seen.insert((
                    element["address"].as_str().unwrap(),
                    element["role"].as_str().unwrap()
                )),
                "{format}: {} twice",
                element["address"]
            );
        }
        // One identifier-keyed address a requirement, in every format.
        assert!(
            seen.contains(&("/items/LOCK-R01/text", "value"))
                && seen.contains(&(
                    "/links/verifies/test_lock_engages_within_200_ms/LOCK-R01",
                    "value"
                )),
            "{format}"
        );
    }
}
