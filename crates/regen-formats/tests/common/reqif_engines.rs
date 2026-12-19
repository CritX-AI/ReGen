// SPDX-License-Identifier: Apache-2.0
//! Independent reference comparisons on the two pinned `ReqIF` suites.
//! - `the_schema_validator_agrees_on_the_pinned_samples`: `xmllint` with the normative schema as the
//!   oracle of schema validity. What the profile reads is valid, what it writes is valid, what the
//!   schema refuses is refused, and what the profile alone refuses is refused with a code of its
//!   stated boundary. Another parser and the schema itself; nothing about the view. The oracle is
//!   lenient in one respect that matters here: libxml2 does not check `xsd:IDREF`, so a file whose
//!   `LOCAL-REF` names no element of the document passes it although the schema refuses it. The
//!   profile reads such a file as a fragment and lists those references (`unresolved`).
//! - `the_reqif_parser_agrees_on_the_pinned_samples`: the strictdoc parser's items, links and
//!   outlines against the view. Its reshaping script is `ReGen`'s and shares this package's reading
//!   of the view; the parser and its object model are independent.
//!
#[path = "reqif.rs"]
mod upstream;
use super::engine;
use regen_core::contracts::Limits;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use upstream::{outcome, samples, suite};

/// The refusals that are the profile's own boundary: the schema validator passes the document and the profile does
/// not. `reqif_reference` is a reference without its element, which the schema refuses and the validator does not
/// check, or one to an element of another kind, which the schema cannot state.
const BOUNDARY: [&str; 8] = [
    "reqif_value",
    "reqif_reference",
    "reqif_xhtml",
    "reqif_relation_duplicate",
    "xml_doctype",
    "xml_encoding",
    "xml_version",
    "xml_namespace",
];

#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "J-TEST: the sample must be staged and the validator must return a Boolean verdict"
)]
fn schema_valid(name: &str, bytes: &[u8]) -> bool {
    let path = std::env::temp_dir().join(format!(
        "regen-reqif-upstream-{}-{name}.reqif",
        std::process::id()
    ));
    std::fs::write(&path, bytes).unwrap();
    let reference = engine::run("xmllint-reqif", &path, &[]);
    let _ = std::fs::remove_file(&path);
    reference.json()["valid"].as_bool().expect("a verdict")
}
#[test]
#[ignore = "reads materialized upstream files and runs a pinned reference engine: prepare both, then run with --ignored"]
#[expect(
    clippy::panic,
    reason = "J-TEST: accepting a schema-invalid document violates the profile"
)]
fn the_schema_validator_agrees_on_the_pinned_samples() {
    let ((samples, _), limits) = (samples(), Limits::bounded());
    let (mut valid_read, mut invalid_refused, mut boundary) = (0, 0, BTreeMap::new());
    for (name, bytes) in &samples {
        let (valid, result) = (schema_valid("input", bytes), outcome(bytes, &limits));
        match (valid, &result) {
            (true, Ok((normal, _))) => {
                assert!(
                    schema_valid("written", normal),
                    "{name}: written by the profile and invalid against the schema"
                );
                valid_read += 1;
            }
            (false, Ok(_)) => panic!("{name}: the schema refuses what the profile reads"),
            (false, Err(_)) => invalid_refused += 1,
            (true, Err(error)) => {
                assert!(
                    BOUNDARY.contains(&error.code),
                    "{name}: valid against the schema and refused with {}, which is no stated boundary: {}",
                    error.code,
                    error.message
                );
                eprintln!(
                    "{name}: valid against the schema, refused by the profile with {}: {}",
                    error.code, error.message
                );
                *boundary.entry(error.code).or_insert(0usize) += 1;
            }
        }
    }
    eprintln!(
        "{}: {} files; {valid_read} valid and read (each written valid), {invalid_refused} invalid and refused, valid and refused by the profile alone: {boundary:?}",
        suite(),
        samples.len()
    );
}

#[test]
#[ignore = "reads materialized upstream files and runs a pinned reference engine: prepare both, then run with --ignored"]
#[expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "J-TEST: compare both JSON views of each accepted sample and report all differences together"
)]
fn the_reqif_parser_agrees_on_the_pinned_samples() {
    /// An XHTML value as both readings state it, with what is spelling removed: runs of white space alone (the script keeps
    /// them between the elements of a list or a table, where they are no content) and the prefix of xml:lang.
    fn tree(nodes: &Value, runs: &mut usize) -> Value {
        Value::Array(
            nodes
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|node| match node {
                    Value::String(run) if run.chars().all(char::is_whitespace) => None,
                    Value::String(run) => {
                        *runs += 1;
                        Some(Value::String(run.clone()))
                    }
                    Value::Object(members) => Some(Value::Object(
                        members
                            .iter()
                            .map(|(name, value)| {
                                (
                                    name.strip_prefix("xml:").unwrap_or(name).to_owned(),
                                    if name == "c" {
                                        tree(value, runs)
                                    } else {
                                        value.clone()
                                    },
                                )
                            })
                            .filter(|(name, value)| {
                                name != "c"
                                    || value
                                        .as_array()
                                        .is_some_and(|children| !children.is_empty())
                            })
                            .collect(),
                    )),
                    other => Some(other.clone()),
                })
                .collect(),
        )
    }
    /// What the document states as the name of an entry this package keys: the key, or for an entry keyed by its
    /// identifier the LONG-NAME it states and null where it states none. The script names by LONG-NAME alone.
    fn stated(entries: &Value, key: &str) -> Value {
        let entry = &entries[key];
        // A type the document does not hold has no entry, and the script no name for it.
        if entry.is_null() {
            return Value::Null;
        }
        if entry.get("keyed-by").is_some() {
            entry.get("long-name").cloned().unwrap_or(Value::Null)
        } else {
            Value::from(key)
        }
    }
    /// A name as the script spells it where it is the key of a JSON object.
    fn label(name: &Value) -> String {
        name.as_str()
            .map_or_else(|| "null".to_owned(), str::to_owned)
    }
    fn placed(outline: &Value, depth: usize, out: &mut Vec<(usize, String)>) {
        for node in outline.as_array().into_iter().flatten() {
            out.push((depth, node["item"].as_str().unwrap_or_default().to_owned()));
            if let Some(inner) = node.get("outline") {
                placed(inner, depth + 1, out);
            }
        }
    }
    let ((samples, _), limits) = (samples(), Limits::bounded());
    let (mut compared, mut leaves, mut placed_titles, mut differences) =
        (0, 0usize, 0usize, Vec::new());
    let (mut trees, mut runs, mut unnamed) = (0usize, 0usize, 0usize);
    let plain = |value: &Value| {
        if value.is_string() {
            serde_json::json!([{"e": "div", "c": [value]}])
        } else {
            value.clone()
        }
    };
    let mut unread = Vec::new();
    for (name, bytes) in &samples {
        let Ok((_, Some(json))) = outcome(bytes, &limits) else {
            continue;
        };
        let path = std::env::temp_dir().join(format!(
            "regen-reqif-upstream-{}-parser.reqif",
            std::process::id()
        ));
        std::fs::write(&path, bytes).unwrap();
        // The parser does not read every file this package reads: such a file is named and not compared.
        let reference = engine::try_run("reqif", &path, &[]);
        let _ = std::fs::remove_file(&path);
        let Ok(reference) = reference else {
            unread.push(name.clone());
            continue;
        };
        let (found, mine): (Value, Value) =
            (reference.json(), serde_json::from_slice(&json).unwrap());
        let types = &mine["reqif"]["types"];
        // The same items by identifier, the same links, the same documents with the same placed items in order.
        check_items(name, &found, &mine);
        let triples = |value: &Value, named: &dyn Fn(&str) -> String| {
            value
                .get("links")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .flat_map(|(kind, sources)| {
                    sources
                        .as_object()
                        .unwrap()
                        .iter()
                        .flat_map(move |(source, targets)| {
                            targets.as_object().unwrap().keys().map(move |target| {
                                (named(kind.as_str()), source.clone(), target.clone())
                            })
                        })
                })
                .collect::<BTreeSet<_>>()
        };
        assert_eq!(
            triples(&found, &|kind| kind.to_owned()),
            triples(&mine, &|kind| label(&stated(&types["spec-relation"], kind))),
            "{name}: links"
        );
        let documents = |value: &Value, named: &dyn Fn(&Value) -> Value| {
            value
                .get("documents")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|document| {
                    let mut out = Vec::new();
                    placed(&document["outline"], 0, &mut out);
                    (
                        document["id"].clone(),
                        document.get("title").cloned(),
                        document
                            .get("type")
                            .map(named)
                            .filter(|kind| !kind.is_null()),
                        out,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            documents(&found, &Value::clone),
            documents(&mine, &|kind| stated(
                &types["specification"],
                kind.as_str().unwrap_or_default()
            )),
            "{name}: documents and outlines"
        );
        // Types, and attribute values leaf by leaf and tree by tree.
        for (id, item) in found
            .get("items")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let other = &mine["items"][id];
            let kind = other["type"].as_str().unwrap_or_default();
            assert_eq!(
                item["type"],
                stated(&types["spec-object"], kind),
                "{name}: {id}: type"
            );
            // This package's values under the names the script reads: an attribute under the LONG-NAME of its definition,
            // an enumeration value under the one its datatype states. Two definitions of one name leave the script one value.
            let definitions = &types["spec-object"][kind]["attributes"];
            let mut renamed: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for (key, value) in other
                .get("attributes")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                let definition = &definitions[key];
                let values = &mine["reqif"]["datatypes"]
                    [definition["datatype"].as_str().unwrap_or_default()]["values"];
                let value = match value {
                    Value::Array(chosen) if definition["kind"] == "enumeration" => Value::Array(
                        chosen
                            .iter()
                            .map(|one| stated(values, one.as_str().unwrap_or_default()))
                            .collect(),
                    ),
                    Value::String(one) if definition["kind"] == "enumeration" => {
                        stated(values, one.as_str())
                    }
                    other => other.clone(),
                };
                renamed
                    .entry(label(&stated(definitions, key)))
                    .or_default()
                    .push(value);
            }
            let mut compare_text = |field: &str, theirs: &Value, ours: &Value| {
                trees += 1;
                let mut unused = 0;
                let left = tree(theirs, &mut runs);
                let right = tree(&plain(ours), &mut unused);
                assert_eq!(left, right, "{name}: {id}/{field}: XHTML");
            };
            match (item.get("text"), other.get("text")) {
                (Some(left), Some(right)) => compare_text("text", left, right),
                (None, None) => (),
                _ => differences.push(format!("{name}: {id}: missing text")),
            }
            let counts = compare_attributes(item, other, renamed, compare_text);
            leaves += counts.leaves;
            placed_titles += counts.placed_titles;
            unnamed += counts.collisions;
            differences.extend(
                counts
                    .differences
                    .into_iter()
                    .map(|reason| format!("{name}: {id}: {reason}")),
            );
        }
        compared += 1;
    }
    let (expected, fragments): (usize, &[&str]) = match suite() {
        "reqif" => (10, &[]),
        "reqif-tools" => (
            11,
            &[
                "tests/integration/reqif_software/Doors/04_example_from_a_user/sample.reqif",
                "tests/integration/reqif_software/Doors/05_example_from_a_user/sample.reqif",
                "tests/integration/reqif_software/Doors/06_example_from_a_user/sample.reqif",
                "tests/integration/reqif_software/ReqIF_Studio/01_anonimized_example/sample.reqif",
            ],
        ),
        _ => unreachable!(),
    };
    assert_eq!(unread, fragments, "unexpected parser refusals");
    assert_eq!(compared, expected, "files read by both");
    for name in &unread {
        eprintln!(
            "{}: {name}: read by this package and not by the parser",
            suite()
        );
    }
    eprintln!(
        "{}: {compared} files read by both; {leaves} attribute values that are no XHTML compared, {placed_titles} of them a string ReqIF.Name this package reads as the title; {trees} XHTML values compared as trees with {runs} runs; {unnamed} shared LONG-NAME collisions; {} files the parser did not read; {} differ",
        suite(),
        unread.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{differences:#?}");
}

#[derive(Default)]
pub(super) struct Comparison {
    leaves: usize,
    placed_titles: usize,
    collisions: usize,
    pub(super) differences: Vec<String>,
}

#[expect(
    clippy::unwrap_used,
    reason = "J-TEST: the parser must return attributes as an object when present"
)]
pub(super) fn compare_attributes(
    item: &Value,
    other: &Value,
    mut renamed: BTreeMap<String, Vec<Value>>,
    mut compare_text: impl FnMut(&str, &Value, &Value),
) -> Comparison {
    let mut counts = Comparison::default();
    let attributes = item.get("attributes").map(|v| v.as_object().unwrap());
    let mut title = item.get("title");
    for (attribute, value) in attributes.into_iter().flatten() {
        let Some(many) = renamed.remove(attribute) else {
            if attribute == "ReqIF.Name"
                && value.is_string()
                && title.is_none()
                && other.get("title") == Some(value)
            {
                counts.placed_titles += 1;
                title = Some(value);
            } else {
                counts
                    .differences
                    .push(format!("missing ReGen attribute {attribute}"));
            }
            continue;
        };
        let [held] = many.as_slice() else {
            counts.collisions += 1;
            continue;
        };
        if value
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(Value::is_object))
        {
            compare_text(attribute, value, held);
        } else {
            counts.leaves += 1;
            if !same_value(held, value) {
                counts
                    .differences
                    .push(format!("{attribute}: {value} against {held}"));
            }
        }
    }
    for attribute in renamed.keys() {
        counts
            .differences
            .push(format!("missing parser attribute {attribute}"));
    }
    if !same_title(title, other.get("title")) {
        counts
            .differences
            .push(format!("title {title:?} against {:?}", other.get("title")));
    }
    counts
}

// reqif_view.py flattens an XHTML title, including indentation outside its
// paragraphs. Plain string titles and ReqIF.Name attributes remain exact.
fn same_title(theirs: Option<&Value>, ours: Option<&Value>) -> bool {
    #[expect(
        clippy::unwrap_used,
        clippy::panic,
        reason = "J-TEST: malformed XHTML title trees must fail the comparison"
    )]
    fn text(nodes: &[Value]) -> String {
        nodes
            .iter()
            .map(|node| match node {
                Value::String(run) => run.clone(),
                Value::Object(element) => element
                    .get("c")
                    .map_or_else(String::new, |c| text(c.as_array().unwrap())),
                _ => panic!("invalid XHTML title node"),
            })
            .collect()
    }
    match (theirs, ours) {
        (Some(Value::String(title)), Some(Value::Array(nodes))) => title.trim() == text(nodes),
        _ => theirs == ours,
    }
}

fn same_value(held: &Value, value: &Value) -> bool {
    held == value
        || (held.is_string()
            && value
                .as_array()
                .is_some_and(|arr| matches!(arr.as_slice(), [single] if single == held)))
}

pub(super) fn check_items(name: &str, found: &Value, mine: &Value) {
    let members = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_object)
            .map_or_else(BTreeSet::new, |members| members.keys().cloned().collect())
    };
    assert_eq!(
        members(found, "items"),
        members(mine, "items"),
        "{name}: items"
    );
}
