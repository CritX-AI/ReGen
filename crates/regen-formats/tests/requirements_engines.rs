// SPDX-License-Identifier: Apache-2.0
//! Agreement of the reference engines with what the conversions between the requirements formats
//! write (design 7.5, item 6). Each case converts a synthetic fixture with ReGen and hands the written
//! file to an engine that is no part of ReGen: the normative ReqIF schema under xmllint, the strictdoc
//! `reqif` parser, Sphinx with Sphinx-Needs, the SysML v2 Pilot Implementation.
//!
//! What a case shows: that the engine accepts the written file and reads from it the identifiers, types,
//! values and links of the view the conversion was given. What it does not show: anything about a file
//! ReGen did not write. Every test is ignored until the engines are prepared.
#![cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
#[path = "common/engine.rs"]
mod engine;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{Context, Profile, requirements};
use serde_json::Value;
use std::path::PathBuf;

const EXCLUDE: &[u8] = br#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"reduce","computed":"refuse"}"#;
fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(engine::fixture(name)).unwrap()
}
fn convert(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    configuration: &[u8],
) -> Vec<u8> {
    let mapping = fixture("mapping.json");
    let context = Context {
        needs_configuration: Some(configuration),
        mapping: Some(&mapping),
        loss: Some(EXCLUDE),
        ..Default::default()
    };
    requirements::conversion(
        mode,
        source,
        target,
        bytes,
        &context,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap_or_else(|error| panic!("{mode}: {}: {}", error.code, error.message))
}
/// A written artifact as a file an engine reads.
fn written(name: &str, bytes: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "regen-conversion-test-{}-{name}",
        std::process::id()
    ));
    std::fs::write(&path, bytes).unwrap();
    path
}
fn view(name: &str) -> Value {
    serde_json::from_slice(&fixture(name)).unwrap()
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn the_reqif_written_from_rst_is_valid_against_the_schema_and_parses_as_its_view() {
    let reqif = convert(
        "rst-needs-to-reqif",
        Profile::RstNeeds,
        Profile::Reqif,
        &fixture("lock.rst"),
        &fixture("ubproject.toml"),
    );
    let path = written("lock.reqif", &reqif);
    // The normative schema with the XHTML modules: every derived element, identifier and timestamp is where the schema wants it.
    let verdict = engine::run("xmllint-reqif", &path, &[]).json();
    assert_eq!(verdict["valid"], true, "{verdict}");
    // Another parser reads the derived document: items, attribute values and relations at the addresses of the design's view.
    let parsed = engine::run("reqif", &path, &[]);
    assert_eq!(parsed.origin(), "engine:reqif 0.1.0");
    let (found, frozen) = (parsed.json(), view("lock.reqif.json"));
    assert_eq!(
        found["items"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        frozen["items"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>()
    );
    for (id, item) in found["items"].as_object().unwrap() {
        assert_eq!(
            (&item["type"], &item["attributes"]["ReqIF.ForeignID"]),
            (&frozen["items"][id]["type"], &Value::from(id.as_str())),
            "{id}"
        );
        for (name, value) in item["attributes"].as_object().unwrap() {
            assert_eq!(
                value, &frozen["items"][id]["attributes"][name],
                "{id}: {name}"
            );
        }
    }
    assert_eq!(
        found["links"],
        serde_json::json!({"verifies": {"test_lock_engages_within_200_ms": {"LOCK-R01": {}, "LOCK-R02": {}}}})
    );
    let _ = std::fs::remove_file(path);
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn sphinx_needs_builds_the_rst_written_from_reqif_under_the_written_configuration() {
    // Both files are ReGen's: the RST from the ReqIF document, and the configuration from its definitions.
    let reqif = fixture("lock.reqif");
    let configuration = convert(
        "reqif-to-needs-config",
        Profile::Reqif,
        Profile::Toml,
        &reqif,
        &fixture("ubproject.toml"),
    );
    let rst = convert(
        "reqif-to-rst-needs",
        Profile::Reqif,
        Profile::RstNeeds,
        &reqif,
        &configuration,
    );
    let (source, toml) = (
        written("lock.rst", &rst),
        written("ubproject.toml", &configuration),
    );
    let reference = engine::run(
        "sphinx-needs",
        &source,
        &["--needs-config", toml.to_str().unwrap()],
    );
    assert_eq!(reference.origin(), "engine:sphinx-needs 9.2.0");
    let built = reference.json();
    let needs = built["versions"][built["current_version"].as_str().unwrap()]["needs"]
        .as_object()
        .unwrap();
    // The view the conversion was given, with the names of the RST profile: the design's own.
    let frozen = view("lock.rst.json");
    let items = frozen["items"].as_object().unwrap();
    assert_eq!(needs.len(), items.len(), "the same number of needs");
    for (id, item) in items {
        let need = needs
            .get(id)
            .unwrap_or_else(|| panic!("{id}: the build knows no such need"));
        assert_eq!(
            (&need["id"], &need["type"]),
            (&Value::from(id.as_str()), &item["type"]),
            "{id}"
        );
        assert_eq!(
            need["title"].as_str(),
            Some(item.get("title").and_then(Value::as_str).unwrap_or("")),
            "{id}: no title is invented"
        );
        for (name, value) in item
            .get("attributes")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            assert_eq!(&need[name], value, "{id}: {name}");
        }
        let verified: Vec<&str> = frozen["links"]["verifies"]
            .get(id)
            .and_then(Value::as_object)
            .map(|targets| targets.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(
            need["verifies"]
                .as_array()
                .unwrap()
                .iter()
                .map(|target| target.as_str().unwrap())
                .collect::<Vec<_>>(),
            verified,
            "{id}: every link, in order"
        );
    }
    // The body of the need whose text carried markup: the engine's content is the written RST.
    assert!(
        needs["LOCK-R02"]["content"]
            .as_str()
            .is_some_and(|content| content.contains("**once**"))
    );
    for path in [source, toml] {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn the_pilot_implementation_parses_the_model_written_from_reqif() {
    let model = convert(
        "reqif-to-sysml",
        Profile::Reqif,
        Profile::Sysml,
        &fixture("lock.reqif"),
        &fixture("ubproject.toml"),
    );
    let path = written("lock.sysml", &model);
    let parsed = engine::run("sysml-v2-pilot", &path, &["--show", "'Lock verification'"]).json();
    assert_eq!(parsed["accepted"], true, "{parsed}");
    let frozen = view("lock.sysml.json");
    let documents: Vec<String> = frozen["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|document| {
            format!(
                "Package <{}> {}",
                document["id"].as_str().unwrap(),
                document["title"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(
        parsed["elements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|element| element.as_str().unwrap().to_owned())
            .collect::<Vec<_>>(),
        documents
    );
    assert!(
        parsed["shown"]["'Lock verification'"]
            .as_str()
            .unwrap()
            .contains("VerificationCaseUsage <test_lock_engages_within_200_ms>")
    );
    let _ = std::fs::remove_file(path);
}
