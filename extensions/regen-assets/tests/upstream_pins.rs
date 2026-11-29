// SPDX-License-Identifier: Apache-2.0
//! Always run, offline: the esbuild and sass-spec material is pinned and well
//! formed, and no upstream file, statement, input or expected output is kept
//! beside the pins. `scripts/materialize_upstream.py` reproduces the material.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

fn pins() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("conformance/tests/upstream")
}
fn json(path: &Path) -> Value {
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
fn text(value: &Value) -> &str {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .expect("recorded nonempty text")
}
fn hex(value: &Value, length: usize) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == length
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}
fn pinned(value: &Value) -> bool {
    hex(&value["sha256"], 64) && value["bytes"].as_u64().is_some_and(|bytes| bytes > 0)
}
/// Pinned files of every suite: materialized path to SHA-256.
fn pinned_files() -> BTreeMap<String, String> {
    let sources = json(&pins().join("sources.json"));
    assert_eq!(sources["format"], "regen.upstream-pins/1");
    assert_eq!(sources["materializer"], "scripts/materialize_upstream.py");
    let suites = sources["suites"].as_array().unwrap();
    assert_eq!(
        suites
            .iter()
            .map(|pin| text(&pin["suite"]))
            .collect::<Vec<_>>(),
        ["esbuild", "sass-spec"]
    );
    let mut files = BTreeMap::new();
    for pin in suites {
        let name = text(&pin["suite"]);
        assert!(
            text(&pin["repository"]).starts_with("https://github.com/"),
            "{name}: source repository"
        );
        assert!(hex(&pin["revision"], 40), "{name}: exact commit");
        for key in ["license", "attribution", "selection"] {
            assert!(
                pin[key].as_str().is_some_and(|text| !text.is_empty()),
                "{name}: {key}"
            );
        }
        let archives = pin["archives"].as_array().unwrap();
        assert_eq!(archives.len(), 1);
        assert_eq!(
            (&archives[0]["id"], &archives[0]["kind"]),
            (&Value::from("source"), &Value::from("tar.gz"))
        );
        assert!(
            text(&archives[0]["url"]).starts_with("https://codeload.github.com/")
                && text(&archives[0]["url"]).ends_with(text(&pin["revision"])),
            "{name}: archive of the pinned commit"
        );
        assert!(pinned(&archives[0]), "{name}: archive size and SHA-256");
        let manifest = json(&pins().join(text(&pin["files"])));
        assert_eq!(manifest["format"], "regen.upstream-files/1");
        assert_eq!(manifest["suite"], name);
        let entries = manifest["files"].as_array().unwrap();
        assert_eq!(manifest["count"].as_u64(), Some(entries.len() as u64));
        assert_eq!(
            manifest["bytes"].as_u64(),
            Some(
                entries
                    .iter()
                    .map(|entry| entry["bytes"].as_u64().unwrap())
                    .sum()
            )
        );
        for entry in entries {
            let path = text(&entry["path"]);
            assert!(
                Path::new(path)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)))
                    && Path::new(path).starts_with(name),
                "{path}: path inside the suite"
            );
            assert!(
                pinned(entry) && entry["archive"] == "source",
                "{path}: size, SHA-256 and archive"
            );
            assert!(
                files
                    .insert(path.to_owned(), text(&entry["sha256"]).to_owned())
                    .is_none(),
                "{path}: pinned twice"
            );
        }
        let license = &pin["license_file"];
        assert_eq!(
            files.get(text(&license["path"])).map(String::as_str),
            license["sha256"].as_str(),
            "{name}: license file is pinned"
        );
    }
    files
}

#[test]
fn pins_and_case_selections_are_well_formed_and_hold_no_upstream_content() {
    let files = pinned_files();
    assert_eq!(files.len(), 7);
    let cases = json(&pins().join("esbuild-cases.json"));
    let cases = cases.as_array().unwrap();
    assert_eq!(cases.len(), 24);
    let allowed: BTreeSet<&str> = [
        "id",
        "suite",
        "source",
        "line",
        "statement_sha256",
        "source_sha256",
        "language",
        "mode",
        "input_sha256",
        "expected_output_sha256",
        "expected_disposition",
        "minify",
        "reason",
    ]
    .into();
    for case in cases {
        // Identifiers, references and digests only: no statement, input or expected output.
        assert_eq!(
            case.as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            allowed,
            "{}",
            case["id"]
        );
        assert!(case["line"].as_u64().is_some_and(|line| line > 0));
        for key in ["statement_sha256", "input_sha256", "expected_output_sha256"] {
            assert!(hex(&case[key], 64), "{}: {key}", case["id"]);
        }
        assert_eq!(
            files
                .get(&format!("esbuild/{}", text(&case["source"])))
                .map(String::as_str),
            case["source_sha256"].as_str(),
            "{}: source file is pinned",
            case["id"]
        );
    }
    let manifest = json(&pins().join("manifest.json"));
    assert_eq!(manifest["pins"], "sources.json");
    let archives = manifest["sass_archives"].as_array().unwrap();
    assert_eq!(archives.len(), 3);
    for archive in archives {
        assert_eq!(
            archive["materialized"],
            format!("sass-spec/{}", text(&archive["upstream_path"]))
        );
        assert_eq!(
            files
                .get(text(&archive["materialized"]))
                .map(String::as_str),
            archive["sha256"].as_str(),
            "{}",
            archive["file"]
        );
    }
    assert_eq!(manifest["sass_cases"].as_array().unwrap().len(), 11);
    for source in manifest["sources"].as_array().unwrap() {
        assert!(
            files.contains_key(text(&source["notice"])),
            "{}: notice is a pinned file",
            source["suite"]
        );
    }
}

#[test]
fn no_upstream_artifact_is_kept_beside_the_pins() {
    let mut present = BTreeSet::new();
    let mut pending = vec![pins()];
    while let Some(current) = pending.pop() {
        for entry in std::fs::read_dir(&current).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            assert!(
                !kind.is_symlink(),
                "{}: link beside the pins",
                entry.path().display()
            );
            if kind.is_dir() {
                pending.push(entry.path());
            } else {
                let relative = entry.path().strip_prefix(pins()).unwrap().to_owned();
                present.insert(
                    relative
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    assert_eq!(
        present,
        [
            "NOTICE",
            "esbuild-cases.json",
            "esbuild/files.json",
            "manifest.json",
            "sass-spec/files.json",
            "sources.json"
        ]
        .map(String::from)
        .into(),
        "conformance/tests/upstream holds pins only; upstream files belong in .regen-upstream/ (scripts/materialize_upstream.py)"
    );
}
