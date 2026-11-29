// SPDX-License-Identifier: Apache-2.0
//! The RST profiles and the needs exchange profile on pinned upstream material (`tests/upstream-requirements`:
//! Docutils 0.23, public domain; Sphinx-Needs 9.2.0, MIT): conformance receipts with fixed counts. The suites are
//! pinned, not carried; these tests are ignored by default and reported as not run:
//! `python3 scripts/materialize_upstream.py`, then run them with `--ignored`.
//!
//! What they establish on files ReGen did not write. For reStructuredText: that the reader is total over the
//! sources, which it reads and which it refuses with which code, and that what it reads it writes in a form that
//! reads back as the same view. They do not establish that a block or an inline node is read as Docutils reads it:
//! that is the agreement with the reference engine. For the exchange file: the reader against the 92 cases of the
//! upstream reading corpus, each with its upstream expectation; the profile's declared differences (design 4.3) are
//! counted as dispositions of the selected profile with their reason, and the denominator stays 92.
#![cfg(feature = "rst")]
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::{
    Context, Profile,
    needs_json::{self, NeedsJson},
    requirements::view::{Format, TextNode, Title, Value, View},
    rst::{self, RstNeeds},
};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

fn root() -> PathBuf {
    std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    )
}
fn manifest(suite: &str) -> serde_json::Value {
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("tests/upstream-requirements/{suite}/cases.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["format"], "regen.case-manifest/1");
    manifest
}
fn pinned(suite: &str, entry: &serde_json::Value) -> Vec<u8> {
    let path = entry["path"].as_str().unwrap();
    assert!(
        Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_))),
        "{path}"
    );
    let bytes = std::fs::read(root().join(path)).unwrap_or_else(|error| panic!("{path}: pinned upstream file is not materialized under {}: {error}; run python3 scripts/materialize_upstream.py --suite {suite}", root().display()));
    assert_eq!(
        (bytes.len() as u64, regen_core::sha256(&bytes).as_str()),
        (
            entry["bytes"].as_u64().unwrap(),
            entry["sha256"].as_str().unwrap()
        ),
        "{path}"
    );
    bytes
}
/// Read every RST case of a suite under no configuration: files, files read, of those written back unchanged in view, and the refusals by code.
fn receipt(suite: &str, profile: &str) -> ([usize; 4], BTreeMap<&'static str, usize>) {
    let (limits, cancel, context) = (Limits::bounded(), NeverCancel, Context::default());
    let (mut counts, mut refused) = ([0usize; 4], BTreeMap::new());
    for case in manifest(suite)["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| {
            case["profile"] == profile
                && case["input"]["path"]
                    .as_str()
                    .is_some_and(|path| path.ends_with(".rst"))
        })
    {
        let bytes = pinned(suite, &case["input"]);
        counts[0] += 1;
        match RstNeeds::to_view(&bytes, &context, &limits, &cancel) {
            Err(error) => {
                assert!(
                    error.disposition == Disposition::InvalidInput
                        && error
                            .offset
                            .is_some_and(|offset| offset <= bytes.len() as u64),
                    "{}: {} {}",
                    case["id"],
                    error.code,
                    error.message
                );
                if error.code != "rst_include" {
                    println!(
                        "  {} refused at {:?}: {}",
                        case["id"].as_str().unwrap(),
                        error.offset,
                        error.message
                    );
                }
                *refused.entry(error.code).or_default() += 1;
            }
            Ok(_) => {
                counts[1] += 1;
                // The canonical spelling reads back as the same view and is written unchanged, or the file is one the writer cannot spell.
                match RstNeeds::serialize(&bytes, &context, &limits, &cancel) {
                    Ok(canonical) => {
                        assert_eq!(
                            RstNeeds::serialize(&canonical, &context, &limits, &cancel).unwrap(),
                            canonical,
                            "{}",
                            case["id"]
                        );
                        counts[2] += 1;
                    }
                    Err(error) => {
                        assert_eq!(
                            error.code,
                            rst::CANONICAL_FORM,
                            "{}: {}",
                            case["id"],
                            error.message
                        );
                        println!(
                            "  {} has no canonical spelling: {}",
                            case["id"].as_str().unwrap(),
                            error.message
                        );
                        counts[3] += 1;
                    }
                }
            }
        }
    }
    (counts, refused)
}
/// Observed on 2026-11-11 over files whose digests are the pins': files, read, normalized, read and without a canonical spelling; then the refusals by code.
const DOCUTILS: ([usize; 4], &[(&str, usize)]) = ([73, 72, 71, 1], &[("rst_inline_ambiguous", 1)]);
const SPHINX_NEEDS: ([usize; 4], &[(&str, usize)]) =
    ([289, 287, 287, 0], &[("rst_syntax_unsupported", 2)]);

#[test]
#[ignore = "upstream suite docutils is pinned, not carried: run python3 scripts/materialize_upstream.py --suite docutils, then this test with --ignored"]
fn the_pinned_docutils_sources_are_read_or_refused_by_code() {
    let (counts, refused) = receipt("docutils", "rst-docutils023-blocks");
    println!("docutils: {counts:?} {refused:?}");
    assert_eq!(
        (counts, refused.into_iter().collect::<Vec<_>>()),
        (DOCUTILS.0, DOCUTILS.1.to_vec())
    );
}
#[test]
#[ignore = "upstream suite sphinx-needs is pinned, not carried: run python3 scripts/materialize_upstream.py --suite sphinx-needs, then this test with --ignored"]
fn the_pinned_sphinx_needs_sources_are_read_or_refused_by_code() {
    // Without a configuration: the projects configure in `conf.py`, which is data here and never run. Every need directive is therefore a carried directive.
    let (counts, refused) = receipt("sphinx-needs", "rst-sphinx-needs92");
    println!("sphinx-needs: {counts:?} {refused:?}");
    assert_eq!(
        (counts, refused.into_iter().collect::<Vec<_>>()),
        (SPHINX_NEEDS.0, SPHINX_NEEDS.1.to_vec())
    );
}
fn json_of(value: &toml::Value) -> serde_json::Value {
    match value {
        toml::Value::String(text) => serde_json::Value::String(text.clone()),
        toml::Value::Integer(number) => serde_json::Value::from(*number),
        toml::Value::Float(number) => serde_json::Value::from(*number),
        toml::Value::Boolean(flag) => serde_json::Value::Bool(*flag),
        toml::Value::Array(values) => {
            serde_json::Value::Array(values.iter().map(json_of).collect())
        }
        toml::Value::Table(table) => serde_json::Value::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), json_of(value)))
                .collect(),
        ),
        toml::Value::Datetime(when) => serde_json::Value::String(when.to_string()),
    }
}
/// The fields of one record as the reader hands them on (contract §6): what the view holds of it, wherever the profile puts each field.
fn fields(view: &View, key: &str) -> Option<serde_json::Map<String, serde_json::Value>> {
    let item = view.items.iter().find(|item| item.id.value == key)?;
    let whole: serde_json::Value = serde_json::from_slice(
        &regen_formats::requirements::json::write(view, "needs", &Limits::bounded(), &NeverCancel)
            .unwrap(),
    )
    .unwrap();
    let mut fields = serde_json::Map::new();
    fields.insert("id".to_owned(), key.into());
    if let Some(kind) = &item.kind {
        fields.insert("type".to_owned(), kind.value.clone().into());
    }
    if let Some(Title::Plain(title)) = &item.title {
        fields.insert("title".to_owned(), title.value.clone().into());
    }
    // The content of a record that is one plain paragraph is its run; any other content is not compared here.
    match item.text.as_deref() {
        None => {}
        Some([TextNode::Element { tag, children, .. }])
            if tag.value == "p" && matches!(children.as_slice(), [TextNode::Run(_)]) =>
        {
            if let [TextNode::Run(run)] = children.as_slice() {
                fields.insert("content".to_owned(), run.value.clone().into());
            }
        }
        Some(_) => {
            fields.insert("content".to_owned(), serde_json::Value::Null);
        }
    }
    for part in ["attributes", "needs"] {
        if let Some(members) = whole["items"][key][part].as_object() {
            fields.extend(members.clone());
        }
    }
    for attribute in &item.attributes {
        if let Value::Null(_) = attribute.value {
            fields.insert(attribute.name.value.clone(), serde_json::Value::Null);
        }
    }
    for link in view.links.iter().filter(|link| link.source.value == key) {
        let written = match &link.condition {
            Some(condition) => format!("{}[{}]", link.target.value, condition.value),
            None => link.target.value.clone(),
        };
        if let Some(list) = fields
            .entry(link.kind.value.clone())
            .or_insert_with(|| serde_json::Value::Array(Vec::new()))
            .as_array_mut()
        {
            list.push(written.into());
        }
    }
    Some(fields)
}
/// One case against its upstream expectation: `match`, or the reason the selected profile answers otherwise.
fn disposition(case: &toml::Table) -> String {
    let (source, expect) = (
        case["json"].as_str().unwrap(),
        case["expect"].as_table().unwrap(),
    );
    let asked = case
        .get("options")
        .and_then(|options| options.get("version"))
        .and_then(|version| version.as_str());
    let result = needs_json::read_version(
        source.as_bytes(),
        asked,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    );
    if let Some(expected) = expect.get("error").and_then(|code| code.as_str()) {
        return match result {
            Err(error)
                if expected == "invalid_json"
                    && ["json_syntax", "bom", "utf8"].contains(&error.code) =>
            {
                "match".to_owned()
            }
            Err(error) if error.code.strip_prefix("needs_json_") == Some(expected) => {
                "match".to_owned()
            }
            Err(error) => format!(
                "mismatch: refused with {} where the contract refuses with {expected}",
                error.code
            ),
            Ok(_) => format!("mismatch: read where the contract refuses with {expected}"),
        };
    }
    let findings: Vec<&str> = expect
        .get("diagnostics")
        .and_then(|list| list.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|finding| finding["code"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let view = match result {
        Ok(view) => view,
        // The three declared differences, each stricter than the contract, and the profile's own demands on a record.
        Err(error) if error.code == "duplicate_key" => {
            return "profile: a duplicated key is refused (contract §2.2 keeps the last)"
                .to_owned();
        }
        Err(error)
            if error
                .code
                .strip_prefix("needs_json_")
                .is_some_and(|code| findings.contains(&code)) =>
        {
            return "profile: a finding the contract reports and reads past is a refusal"
                .to_owned();
        }
        Err(error) if error.code == "needs_json_record" => {
            return "profile: a record is an item with a string type and title and a string content"
                .to_owned();
        }
        Err(error) => {
            return format!(
                "mismatch: refused with {} where the contract reads",
                error.code
            );
        }
    };
    if !findings.is_empty() {
        return "mismatch: read without the finding the contract reports".to_owned();
    }
    let keys: Vec<String> = view
        .items
        .iter()
        .map(|item| item.id.value.clone())
        .collect();
    if let Some(expected) = expect.get("keys").and_then(|keys| keys.as_array())
        && expected
            .iter()
            .map(|key| key.as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
            != keys
    {
        return format!("mismatch: keys {keys:?}");
    }
    if let Some(absent) = expect.get("absent").and_then(|keys| keys.as_array())
        && absent.iter().any(|key| {
            keys.iter()
                .any(|found| Some(found.as_str()) == key.as_str())
        })
    {
        return "mismatch: a key that must not be read".to_owned();
    }
    if let Some(records) = expect.get("records").and_then(|records| records.as_table()) {
        for (key, expected) in records {
            let Some(found) = fields(&view, key) else {
                return format!("mismatch: no record {key}");
            };
            for (field, value) in expected.as_table().unwrap() {
                // The profile reads an empty content as no text: the two are one value of the record.
                if field == "content"
                    && value.as_str() == Some("")
                    && !found.contains_key("content")
                {
                    continue;
                }
                if found.get(field) != Some(&json_of(value)) {
                    return format!("mismatch: {key}.{field} is {:?}", found.get(field));
                }
            }
        }
    }
    if let Some(unset) = expect.get("unset").and_then(|unset| unset.as_table()) {
        for (key, names) in unset {
            let Some(found) = fields(&view, key) else {
                return format!("mismatch: no record {key}");
            };
            if names
                .as_array()
                .unwrap()
                .iter()
                .any(|name| found.contains_key(name.as_str().unwrap()))
            {
                return format!("mismatch: {key} has a field it must not have");
            }
        }
    }
    "match".to_owned()
}
/// Observed on 2026-11-11 over the corpus whose digest is the pin's: the dispositions of the 92 cases.
const CORPUS: &[(&str, usize)] = &[
    ("match", 82),
    (
        "profile: a duplicated key is refused (contract §2.2 keeps the last)",
        2,
    ),
    (
        "profile: a finding the contract reports and reads past is a refusal",
        8,
    ),
];

#[test]
#[ignore = "upstream suite sphinx-needs is pinned, not carried: run python3 scripts/materialize_upstream.py --suite sphinx-needs, then this test with --ignored"]
fn the_needs_json_reading_corpus_is_answered_as_the_contract_or_the_profile_states() {
    let manifest = manifest("sphinx-needs");
    let cases: Vec<&serde_json::Value> = manifest["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["profile"] == "needs-json-format1")
        .collect();
    let corpus: toml::Table =
        toml::from_str(std::str::from_utf8(&pinned("sphinx-needs", &cases[0]["corpus"])).unwrap())
            .unwrap();
    let entries = corpus["case"].as_array().unwrap();
    assert_eq!(
        (cases.len(), entries.len()),
        (92, 92),
        "the denominator is the corpus"
    );
    let mut receipt: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (case, entry) in cases.iter().zip(entries) {
        let entry = entry.as_table().unwrap();
        assert_eq!(
            case["id"]
                .as_str()
                .and_then(|id| id.strip_prefix("needs-json-conformance/")),
            entry["name"].as_str()
        );
        receipt
            .entry(disposition(entry))
            .or_default()
            .push(entry["name"].as_str().unwrap().to_owned());
    }
    for (reason, names) in &receipt {
        println!(
            "{}: {reason}{}",
            names.len(),
            if reason == "match" {
                String::new()
            } else {
                format!(" {names:?}")
            }
        );
    }
    assert_eq!(
        receipt
            .iter()
            .map(|(reason, names)| (reason.as_str(), names.len()))
            .collect::<Vec<_>>(),
        CORPUS
    );
    let _ = (NeedsJson::NAME, Profile::NeedsJson);
}
