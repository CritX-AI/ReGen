// SPDX-License-Identifier: Apache-2.0
//! The reference engines of the requirements formats. Always run, offline: their pins are well formed and no
//! engine artifact is kept beside them. Ignored until the engines are prepared: one working example per
//! engine on the synthetic fixtures, held to the frozen views those fixtures were written with. The format
//! packages add the agreement cases of their conversions with the same harness (`common/engine.rs`).
#[path = "common/engine.rs"]
mod engine;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

fn pins() -> Value {
    serde_json::from_slice(
        &std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/engines/engines.json"))
            .unwrap(),
    )
    .unwrap()
}
fn hex(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == 64
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}
fn view(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(engine::fixture(name)).unwrap()).unwrap()
}
/// Every leaf of `found` is at the same address of `wanted` with the same value; `wanted` may hold more.
fn within(found: &Value, wanted: &Value, at: &str) {
    match found {
        Value::Object(members) => {
            for (key, value) in members {
                within(
                    value,
                    wanted
                        .get(key)
                        .unwrap_or_else(|| panic!("{at}/{key}: not in the frozen view")),
                    &format!("{at}/{key}"),
                );
            }
        }
        Value::Array(items) => {
            assert_eq!(
                wanted.as_array().map(Vec::len),
                Some(items.len()),
                "{at}: length"
            );
            for (ordinal, value) in items.iter().enumerate() {
                within(value, &wanted[ordinal], &format!("{at}/{ordinal}"));
            }
        }
        leaf => assert_eq!(leaf, wanted, "{at}"),
    }
}

#[test]
fn engine_pins_are_well_formed_and_nothing_else_is_kept() {
    let pins = pins();
    assert_eq!(
        (&pins["format"], &pins["preparer"]),
        (
            &Value::from("regen.reference-engines/1"),
            &Value::from("scripts/reference_engines.py")
        )
    );
    let pythons: Vec<&str> = pins["pythons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|minor| minor.as_str().unwrap())
        .collect();
    assert!(!pythons.is_empty());
    let engines = pins["engines"].as_array().unwrap();
    let names: Vec<&str> = engines
        .iter()
        .map(|engine| engine["engine"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "docutils",
            "sphinx-needs",
            "reqif",
            "xmllint-reqif",
            "sysml-v2-pilot"
        ]
    );
    for engine in engines {
        let name = engine["engine"].as_str().unwrap();
        assert!(
            engine["origin"]
                .as_str()
                .is_some_and(|origin| origin.starts_with(&format!("engine:{name} ")))
                && engine["gives"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
            "{name}: origin and what it gives"
        );
        let kind = engine["kind"].as_str().unwrap();
        let (mut files, mut packages) = (BTreeSet::new(), BTreeSet::new());
        for artifact in engine["artifacts"].as_array().unwrap() {
            let (file, url) = (
                artifact["file"].as_str().unwrap(),
                artifact["url"].as_str().unwrap(),
            );
            assert!(
                files.insert(file) && !file.contains("..") && !file.starts_with('/'),
                "{name}: {file}"
            );
            assert!(
                hex(&artifact["sha256"])
                    && artifact["bytes"].as_u64().is_some_and(|bytes| bytes > 0),
                "{name}: {file}: size and SHA-256"
            );
            let host = url
                .strip_prefix("https://")
                .and_then(|rest| rest.split('/').next())
                .unwrap_or_default();
            assert!(
                !url.contains(['@', '?', '#', ' '])
                    && match kind {
                        "python" => host == "files.pythonhosted.org",
                        "host-tool" => matches!(host, "www.omg.org" | "www.w3.org"),
                        _ => host == "github.com",
                    },
                "{name}: {url}"
            );
            if kind == "python" {
                assert!(
                    file.ends_with(".whl")
                        && url.ends_with(file)
                        && ["package", "version", "license"]
                            .iter()
                            .all(|key| artifact[*key]
                                .as_str()
                                .is_some_and(|text| !text.is_empty())),
                    "{name}: {file}"
                );
                assert!(
                    artifact["python"] == "any"
                        || pythons.contains(&artifact["python"].as_str().unwrap()),
                    "{name}: {file}: interpreter"
                );
                packages.insert((
                    artifact["package"].as_str().unwrap(),
                    artifact["python"].as_str().unwrap(),
                ));
            }
        }
        if kind == "python" {
            // Each requirement of the engine is pinned at its exact version for every interpreter.
            for requirement in engine["requires"].as_array().unwrap() {
                let (package, version) = requirement
                    .as_str()
                    .unwrap()
                    .split_once("==")
                    .expect("an exact requirement");
                assert!(
                    engine["artifacts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|artifact| artifact["package"] == package
                            && artifact["version"] == version),
                    "{name}: {package}=={version}"
                );
            }
            for (package, _) in &packages {
                assert!(
                    packages.contains(&(*package, "any"))
                        || pythons
                            .iter()
                            .all(|minor| packages.contains(&(*package, *minor))),
                    "{name}: {package} for every interpreter"
                );
            }
        } else {
            assert!(
                engine["license"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
                "{name}: licence"
            );
        }
    }
    // The schema the ReqIF profile is named after, at the digest the design recorded.
    let schema = engines[3]["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|artifact| {
            artifact["system_id"] == "http://www.omg.org/spec/ReqIF/20110401/reqif.xsd"
        })
        .unwrap();
    assert_eq!(
        schema["sha256"],
        "9243f345540f25db3b53403da9ad9cd4744277ef01492ac3589937f533ba94c0"
    );
    let kept: BTreeSet<String> =
        std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/engines"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
    assert_eq!(
        kept,
        ["engines.json", "reqif_view.py", "PilotElements.java"]
            .map(String::from)
            .into(),
        "tests/engines holds pins and first-party capture programs; engine artifacts belong in .regen-engines/"
    );
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn docutils_delimits_the_sections_and_directives_of_the_fixture() {
    let reference = engine::run("docutils", &engine::fixture("lock.rst"), &[]);
    assert_eq!(
        (reference.origin(), engine::PREPARED.is_empty()),
        ("engine:docutils 0.23", false)
    );
    let (doctree, frozen) = (reference.text(), view("lock.rst.json"));
    // The top-level sections are the view's documents: title and label, in order.
    let mut rest = doctree;
    for document in frozen["documents"].as_array().unwrap() {
        let (title, label) = (
            document["title"].as_str().unwrap(),
            document["id"].as_str().unwrap().to_lowercase(),
        );
        let at = rest
            .find(&format!("<title>{title}</title>"))
            .unwrap_or_else(|| panic!("{title}: not a section title of the doctree"));
        assert!(
            rest[..at]
                .rsplit("<section ")
                .next()
                .unwrap()
                .contains(&label),
            "{title}: carries the label {label}"
        );
        rest = &rest[at..];
    }
    assert_eq!(
        doctree.matches("<section ").count(),
        frozen["documents"].as_array().unwrap().len()
    );
    // Docutils knows no need directive: it delimits each as one block, as the `rst` profile carries it uninterpreted.
    let blocks: Vec<&str> = doctree
        .split("<literal_block xml:space=\"preserve\">")
        .skip(1)
        .map(|block| block.split("</literal_block>").next().unwrap())
        .collect();
    assert_eq!(blocks.len(), frozen["items"].as_object().unwrap().len());
    for (block, (id, item)) in blocks.iter().zip(frozen["items"].as_object().unwrap()) {
        assert!(
            block.starts_with(&format!(".. {}::", item["type"].as_str().unwrap()))
                && block.contains(&format!(":id: {id}")),
            "{id}: one directive block"
        );
    }
    assert_eq!(
        doctree.matches("Unknown directive type").count(),
        blocks.len()
    );
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn sphinx_needs_builds_the_needs_of_the_fixture_under_the_same_configuration() {
    let configuration = engine::fixture("ubproject.toml");
    let reference = engine::run(
        "sphinx-needs",
        &engine::fixture("lock.rst"),
        &["--needs-config", configuration.to_str().unwrap()],
    );
    assert_eq!(reference.origin(), "engine:sphinx-needs 9.2.0");
    assert!(hex(
        &reference.record["resources"]["needs-configuration"]["sha256"]
    ));
    let (built, frozen) = (reference.json(), view("lock.rst.json"));
    let needs = built["versions"][built["current_version"].as_str().unwrap()]["needs"]
        .as_object()
        .unwrap();
    let items = frozen["items"].as_object().unwrap();
    assert_eq!(
        needs.keys().collect::<Vec<_>>(),
        items
            .keys()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>(),
        "the same identifiers"
    );
    for (id, item) in items {
        let need = &needs[id];
        assert_eq!(
            (&need["id"], &need["type"]),
            (&Value::from(id.as_str()), &item["type"]),
            "{id}"
        );
        // The exchange format demands a title: the builder writes the empty string where the source has none.
        assert_eq!(
            need["title"].as_str(),
            Some(item.get("title").and_then(Value::as_str).unwrap_or("")),
            "{id}: title"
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
            "{id}: verifies"
        );
    }
    // What the build computes and the file does not state: a back link the view never holds.
    assert_eq!(
        needs["LOCK-R01"]["verifies_back"],
        serde_json::json!(["test_lock_engages_within_200_ms"])
    );
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn the_reqif_parser_reads_the_fixture_as_the_frozen_view() {
    let reference = engine::run("reqif", &engine::fixture("lock.reqif"), &[]);
    assert_eq!(reference.origin(), "engine:reqif 0.1.0");
    let (found, frozen) = (reference.json(), view("lock.reqif.json"));
    // Items, links and outline as the engine parsed them, each at its address of the frozen view; the view also holds the residue.
    within(&found, &frozen, "");
    assert_eq!(
        found["items"].as_object().unwrap().len(),
        frozen["items"].as_object().unwrap().len()
    );
    assert_eq!(
        found["links"],
        serde_json::json!({"verifies": {"test_lock_engages_within_200_ms": {"LOCK-R01": {}, "LOCK-R02": {}}}})
    );
    assert!(
        reference.text().contains(r#""priority":2,"#)
            || reference.text().contains(r#""priority":2}"#),
        "a number keeps its lexeme"
    );
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn xmllint_holds_the_fixture_to_the_reqif_schema() {
    let valid = engine::run("xmllint-reqif", &engine::fixture("lock.reqif"), &[]);
    assert_eq!(
        (valid.origin(), &valid.json()["valid"]),
        ("engine:xmllint-reqif 20110401", &Value::Bool(true))
    );
    // An element the schema does not allow there, and XHTML the driver's modules do not hold.
    for (case, from, to) in [
        ("element", "<SPEC-OBJECTS>", "<SPEC-OBJECTS><UNKNOWN/>"),
        (
            "xhtml",
            "<xhtml:b>once</xhtml:b>",
            "<xhtml:font>once</xhtml:font>",
        ),
    ] {
        let broken = engine::changed("lock.reqif", |text| {
            assert!(text.contains(from), "{case}");
            text.replacen(from, to, 1)
        });
        let verdict = engine::run("xmllint-reqif", &broken, &[]).json();
        assert!(
            verdict["valid"] == false && !verdict["messages"].as_array().unwrap().is_empty(),
            "{case}"
        );
        let _ = std::fs::remove_file(broken);
    }
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn the_pilot_implementation_parses_the_fixture_and_refuses_a_broken_model() {
    let reference = engine::run(
        "sysml-v2-pilot",
        &engine::fixture("lock.sysml"),
        &["--show", "'Lock verification'"],
    );
    assert_eq!(reference.origin(), "engine:sysml-v2-pilot 2026-09.1");
    let (parsed, frozen) = (reference.json(), view("lock.sysml.json"));
    assert_eq!(parsed["accepted"], true, "{parsed}");
    // The root packages are the view's documents: short name and name.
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
    // With the model libraries the engine types the member the profile reads as a verification case.
    assert!(
        parsed["shown"]["'Lock verification'"]
            .as_str()
            .unwrap()
            .contains("VerificationCaseUsage <test_lock_engages_within_200_ms>")
    );
    let broken = engine::changed("lock.sysml", |text| {
        text.replacen("requirement <'LOCK-R01'> {", "requirement <'LOCK-R01'> ", 1)
    });
    let refused = engine::run("sysml-v2-pilot", &broken, &[]).json();
    assert!(
        refused["accepted"] == false && !refused["errors"].as_array().unwrap().is_empty(),
        "{refused}"
    );
    let _ = std::fs::remove_file(broken);
}
