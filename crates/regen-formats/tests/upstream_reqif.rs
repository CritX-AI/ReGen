// SPDX-License-Identifier: Apache-2.0
//! The ReqIF profile on pinned upstream samples: files this package did not write. Nothing upstream
//! is carried; the tests read a materialization (`scripts/materialize_upstream.py`; `.regen-upstream/`
//! or `REGEN_UPSTREAM_DIR`) of the cases `tests/upstream-requirements/SUITE/cases.json` pins, and are
//! ignored without one: not run is not passed.
//!
//! Two suites share this file. `upstream_reqif` reads `reqif` (the per-element samples and command
//! fixtures of the `strictdoc-project/reqif` library); `tests/upstream_reqif_tools.rs` includes this
//! file as a module and reads `reqif-tools` (exports of requirements tools and Eclipse RMF builds),
//! so that suite is one pin and one file.
//!
//! What each test establishes, and what it does not.
//! - `pinned_samples_are_read_or_refused`: the reader's outcome on every pinned `.reqif` file, by
//!   code, held to the counts observed when this was written, and the profile's own laws on every
//!   file it accepts. The suites record no expectation, so the counts are a receipt of what this
//!   reader does on these files and no statement about what a reader should do.
//! - `the_schema_validator_agrees_on_the_pinned_samples`: `xmllint` with the normative schema as the
//!   oracle of schema validity. What the profile reads is valid, what it writes is valid, what the
//!   schema refuses is refused, and what the profile alone refuses is refused with a code of its
//!   stated boundary. Another parser and the schema itself; nothing about the view. The oracle is
//!   lenient in one respect that matters here: libxml2 does not check `xsd:IDREF`, so a file whose
//!   `LOCAL-REF` names no element of the document passes it although the schema refuses it. The
//!   profile reads such a file as a fragment and lists those references (`unresolved`).
//! - `the_reqif_parser_agrees_on_the_pinned_samples`: the strictdoc parser's items, links and
//!   outlines against the view. Its reshaping script is ReGen's and shares this package's reading
//!   of the view; the parser and its object model are independent.
//!
//! The suites pin `.reqif` files only. A `.reqifz` archive is outside this profile and would be counted, not read.
#![cfg(feature = "reqif")]
#[path = "common/engine.rs"]
mod engine;
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::reqif::{self, Reqif};
use regen_formats::requirements::view::Format;
use regen_formats::{Context, Profile};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// The suite of the test target that includes this file.
fn suite() -> &'static str {
    if env!("CARGO_CRATE_NAME") == "upstream_reqif_tools" {
        "reqif-tools"
    } else {
        "reqif"
    }
}
fn root() -> PathBuf {
    std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    )
}
/// A run that binds no resource.
fn none() -> Context<'static> {
    Context::default()
}
/// The outcomes observed on the pinned files, by code, and the archives not read.
fn observed() -> (&'static [(&'static str, usize)], usize) {
    match suite() {
        "reqif" => (
            &[
                ("accepted", 10),
                ("reqif_identifier", 1),
                ("reqif_schema", 51),
                ("xml_encoding", 1),
                ("xml_syntax", 1),
            ],
            0,
        ),
        _ => (
            &[("accepted", 15), ("reqif_schema", 3), ("reqif_value", 1)],
            0,
        ),
    }
}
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

/// The pinned `.reqif` files of the suite, each verified against its pin; and the number of `.reqifz` archives.
fn samples() -> (Vec<(String, Vec<u8>)>, usize) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/upstream-requirements")
        .join(suite())
        .join("cases.json");
    let manifest: Value = serde_json::from_slice(
        &std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
    )
    .unwrap();
    assert_eq!(manifest["format"], "regen.case-manifest/1");
    let (mut found, mut archives) = (Vec::new(), 0);
    for case in manifest["cases"].as_array().unwrap() {
        assert_eq!(case["profile"], Profile::Reqif.id());
        let (name, bytes, digest) = (
            case["input"]["path"].as_str().unwrap(),
            case["input"]["bytes"].as_u64().unwrap(),
            case["input"]["sha256"].as_str().unwrap(),
        );
        assert!(
            Path::new(name)
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
            "{name}"
        );
        if name.ends_with(".reqifz") {
            archives += 1;
            continue;
        }
        let read = std::fs::read(root().join(name)).unwrap_or_else(|error| panic!("{name}: the pinned file is not materialized under {}: {error}; run python3 scripts/materialize_upstream.py", root().display()));
        assert_eq!(
            (read.len() as u64, regen_core::sha256(&read).as_str()),
            (bytes, digest),
            "{name}: not the pinned bytes"
        );
        found.push((
            case["source"]["upstream_path"].as_str().unwrap().to_owned(),
            read,
        ));
    }
    (found, archives)
}
fn policy() -> regen_core::contracts::EquivalencePolicy<'static> {
    use regen_core::contracts::*;
    EquivalencePolicy {
        id: &Binding {
            id: &Id("reqif-upstream-values"),
            version: &Version("1.0.0"),
            sha256: &Digest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        },
        object_order: EquivalencePolicyObjectOrder::Significant,
        number: EquivalencePolicyNumber::ExactSpelling,
        negative_zero: EquivalencePolicyNegativeZero::Distinct,
        nan: EquivalencePolicyNan::KindEqual,
        unicode: EquivalencePolicyUnicode,
        absence: EquivalencePolicyAbsence,
        record_order: EquivalencePolicyRecordOrder,
        multiplicity: EquivalencePolicyMultiplicity,
        trivia: EquivalencePolicyTrivia::Ignored,
        datetime: EquivalencePolicyDatetime::TypedComponents,
        allowed_losses: &[],
    }
}
/// The reader's outcome on one file, and the laws of the profile where it accepts: the normal form with the JSON of the view.
fn outcome(bytes: &[u8], limits: &Limits) -> Result<(Vec<u8>, Option<Vec<u8>>), regen_core::Error> {
    let view = Reqif::to_view(bytes, &none(), limits, &NeverCancel)?;
    let normal =
        Reqif::serialize(bytes, &none(), limits, &NeverCancel).expect("what is read is written");
    assert!(
        Reqif::from_view(&view, &none(), limits, &NeverCancel).unwrap() == normal,
        "the writer from the view"
    );
    assert!(
        Reqif::serialize(&normal, &none(), limits, &NeverCancel).unwrap() == normal,
        "normalization is idempotent"
    );
    assert!(
        Reqif::compare(bytes, &normal, &none(), &policy(), limits, &NeverCancel).unwrap(),
        "the normal form holds the same values"
    );
    let json = match reqif::to_json_checked(bytes, &none(), limits, &NeverCancel) {
        Ok(json) => {
            assert!(
                reqif::from_json_checked(&json, &none(), limits, &NeverCancel).unwrap_or_else(
                    |error| panic!(
                        "the JSON does not return: {}: {}",
                        error.code, error.message
                    )
                ) == normal,
                "JSON and back is the normal form"
            );
            assert!(
                reqif::to_json_checked(&normal, &none(), limits, &NeverCancel).unwrap() == json,
                "the JSON of the normal form"
            );
            Some(json)
        }
        // The one refusal of the conversion: a real that JSON has no number for.
        Err(error) => {
            assert_eq!(
                (error.code, error.disposition),
                ("reqif_json_nonfinite", Disposition::Unsupported)
            );
            None
        }
    };
    Ok((normal, json))
}
fn code(result: &Result<(Vec<u8>, Option<Vec<u8>>), regen_core::Error>) -> &'static str {
    match result {
        Ok(_) => "accepted",
        Err(error) => {
            assert!(
                matches!(
                    error.disposition,
                    Disposition::InvalidInput | Disposition::LimitExceeded
                ),
                "{error:?}"
            );
            error.code
        }
    }
}

#[test]
#[ignore = "reads materialized upstream files: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn pinned_samples_are_read_or_refused() {
    let ((samples, archives), limits) = (samples(), Limits::bounded());
    let mut codes: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (name, bytes) in &samples {
        let result = outcome(bytes, &limits);
        match &result {
            Ok(_) => eprintln!("{name}: accepted"),
            Err(error) => eprintln!(
                "{name}: {} at {:?}: {}",
                error.code, error.offset, error.message
            ),
        }
        *codes.entry(code(&result)).or_insert(0) += 1;
    }
    eprintln!(
        "{}: {} .reqif files, {codes:?}; {archives} .reqifz archives not read",
        suite(),
        samples.len()
    );
    assert_eq!(
        (codes.into_iter().collect::<Vec<_>>(), archives),
        (observed().0.to_vec(), observed().1),
        "{}: the outcomes by code are no longer the ones observed",
        suite()
    );
}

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
fn the_reqif_parser_agrees_on_the_pinned_samples() {
    let ((samples, _), limits) = (samples(), Limits::bounded());
    let (mut compared, mut leaves, mut placed_titles, mut differences) =
        (0, 0usize, 0usize, Vec::new());
    let (mut trees, mut runs, mut unnamed) = (0usize, 0usize, 0usize);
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
    let plain = |value: &Value| {
        if value.is_string() {
            serde_json::json!([{"e": "div", "c": [value]}])
        } else {
            value.clone()
        }
    };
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
        let reference = std::panic::catch_unwind(|| engine::run("reqif", &path, &[]));
        let _ = std::fs::remove_file(&path);
        let Ok(reference) = reference else {
            unread.push(name.clone());
            continue;
        };
        let (found, mine): (Value, Value) =
            (reference.json(), serde_json::from_slice(&json).unwrap());
        let types = &mine["reqif"]["types"];
        // The same items by identifier, the same links, the same documents with the same placed items in order.
        let members = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_object)
                .map(|members| members.keys().cloned().collect::<BTreeSet<_>>())
                .unwrap_or_default()
        };
        assert_eq!(
            members(&found, "items"),
            members(&mine, "items"),
            "{name}: items"
        );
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
        fn placed(outline: &Value, depth: usize, out: &mut Vec<(usize, String)>) {
            for node in outline.as_array().into_iter().flatten() {
                out.push((depth, node["item"].as_str().unwrap_or_default().to_owned()));
                if let Some(inner) = node.get("outline") {
                    placed(inner, depth + 1, out);
                }
            }
        }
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
            let held = |attribute: &str| match renamed.get(attribute).map(Vec::as_slice) {
                Some([one]) => Some(one),
                _ => None,
            };
            let marked = |value: &Value| {
                value
                    .as_array()
                    .is_some_and(|nodes| nodes.iter().any(Value::is_object))
            };
            // The XHTML of the text and of every XHTML attribute, as trees: elements, their attributes and their runs.
            let texts = item
                .get("text")
                .map(|text| (text, other.get("text")))
                .into_iter()
                .chain(
                    item.get("attributes")
                        .and_then(Value::as_object)
                        .into_iter()
                        .flatten()
                        .filter(|(_, value)| marked(value))
                        .map(|(attribute, value)| (value, held(attribute.as_str()))),
                );
            for (theirs, ours) in texts {
                let Some(ours) = ours else {
                    unnamed += 1;
                    continue;
                };
                trees += 1;
                let (mut unused, ours) = (0, plain(ours));
                if tree(theirs, &mut runs) != tree(&ours, &mut unused) {
                    differences.push(format!(
                        "{name}: {id}: XHTML {} against {}",
                        tree(theirs, &mut unused),
                        tree(&ours, &mut unused)
                    ));
                }
            }
            for (attribute, value) in item
                .get("attributes")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                if marked(value) {
                    continue;
                }
                let Some(held) = held(attribute.as_str()) else {
                    // An XHTML value or an enumeration without content is absent here. The engine's script reads a ReqIF.Name as
                    // the title where it is XHTML; this package also where it is a string (design 4.1 names no kind).
                    if value.as_array().is_some_and(Vec::is_empty) {
                        continue;
                    }
                    if attribute == "ReqIF.Name" && other.get("title") == Some(value) {
                        placed_titles += 1;
                    } else {
                        unnamed += 1;
                    }
                    continue;
                };
                leaves += 1;
                if value != held && !(held.is_string() && value.is_array()) {
                    differences.push(format!("{name}: {id}/{attribute}: {value} against {held}"));
                }
            }
        }
        compared += 1;
    }
    for name in &unread {
        eprintln!(
            "{}: {name}: read by this package and not by the parser",
            suite()
        );
    }
    eprintln!(
        "{}: {compared} files read by both; {leaves} attribute values that are no XHTML compared, {placed_titles} of them a string ReqIF.Name this package reads as the title; {trees} XHTML values compared as trees with {runs} runs; {unnamed} values the script holds under a name two definitions share, or under none; {} files the parser did not read; {} differ",
        suite(),
        unread.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{differences:#?}");
}
