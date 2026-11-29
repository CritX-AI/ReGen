// SPDX-License-Identifier: Apache-2.0
//! Always run, offline: the upstream material of the requirements formats is pinned and well formed, and
//! none of it is kept beside the pins. `scripts/materialize_upstream.py` reproduces it from these pins.
//! The test reads whatever suites `sources.json` holds, so a suite that awaits the owner's review can be
//! dropped by removing its pin, its directory and its own test target, with no edit here.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Suite, files in a materialization, selected cases; held for each suite that is pinned.
const COUNTS: [(&str, usize, usize); 6] = [
    ("reqif", 69, 64),
    ("reqif-tools", 21, 19),
    ("sphinx-needs", 505, 381),
    ("docutils", 74, 73),
    ("sysml", 407, 310),
    ("sysml-api", 33, 32),
];
/// The suites the first-party readers are held to whatever the review of the others concludes.
const REQUIRED: [&str; 3] = ["reqif", "sphinx-needs", "docutils"];

fn pins() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/upstream-requirements")
}
fn json(path: &Path) -> Value {
    serde_json::from_slice(
        &std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
    )
    .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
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
fn bindings(value: &Value, found: &mut Vec<(String, u64, String)>) {
    match value {
        Value::Object(map) => {
            if let (Some(path), Some(bytes), Some(sha256)) = (
                map.get("path").and_then(Value::as_str),
                map.get("bytes").and_then(Value::as_u64),
                map.get("sha256").and_then(Value::as_str),
            ) {
                found.push((path.to_owned(), bytes, sha256.to_owned()));
            }
            map.values().for_each(|item| bindings(item, found));
        }
        Value::Array(items) => items.iter().for_each(|item| bindings(item, found)),
        _ => (),
    }
}

#[test]
fn pins_digest_manifests_and_case_lists_are_well_formed() {
    let sources = json(&pins().join("sources.json"));
    assert_eq!(
        (&sources["format"], &sources["materializer"]),
        (
            &Value::from("regen.upstream-pins/1"),
            &Value::from("scripts/materialize_upstream.py")
        )
    );
    let suites = sources["suites"].as_array().unwrap();
    let names: Vec<&str> = suites.iter().map(|pin| text(&pin["suite"])).collect();
    assert!(
        REQUIRED.iter().all(|name| names.contains(name))
            && names.iter().collect::<BTreeSet<_>>().len() == names.len(),
        "{names:?}"
    );
    for pin in suites {
        let name = text(&pin["suite"]);
        for key in ["name", "license", "attribution", "selection"] {
            assert!(
                pin[key].as_str().is_some_and(|text| !text.is_empty()),
                "{name}: {key}"
            );
        }
        let archives = pin["archives"].as_array().unwrap();
        assert_eq!(archives.len(), 1, "{name}: one archive");
        let (archive, url) = (&archives[0], text(&archives[0]["url"]));
        assert!(
            archive["id"] == "source"
                && archive["kind"] == "tar.gz"
                && !url.contains(['@', '?', '#', ' '])
                && hex(&archive["sha256"], 64)
                && archive["bytes"].as_u64().is_some_and(|bytes| bytes > 0),
            "{name}: archive"
        );
        // A commit of a repository, or a release archive the registry serves under its digest path.
        if pin.get("revision").is_some() {
            assert!(
                hex(&pin["revision"], 40)
                    && text(&pin["repository"]).starts_with("https://github.com/")
                    && url.starts_with("https://codeload.github.com/")
                    && url.ends_with(text(&pin["revision"])),
                "{name}: archive of the pinned commit"
            );
        } else {
            assert!(
                pin["release"]
                    .as_str()
                    .is_some_and(|release| url.ends_with(&format!("-{release}.tar.gz")))
                    && url.starts_with("https://files.pythonhosted.org/packages/"),
                "{name}: release archive"
            );
        }
        if let Some(review) = pin.get("review") {
            assert!(
                review["state"] == "awaiting_owner_review"
                    && review["subject"]
                        .as_str()
                        .is_some_and(|subject| !subject.is_empty())
                    && !REQUIRED.contains(&name),
                "{name}: review"
            );
        }
        let manifest = json(&pins().join(text(&pin["files"])));
        assert_eq!(
            (&manifest["format"], &manifest["suite"]),
            (&Value::from("regen.upstream-files/1"), &Value::from(name))
        );
        let entries = manifest["files"].as_array().unwrap();
        assert_eq!(
            manifest["count"].as_u64(),
            Some(entries.len() as u64),
            "{name}: materialized files"
        );
        let (mut pinned, mut total, mut previous) = (BTreeMap::new(), 0, String::new());
        for entry in entries {
            let path = text(&entry["path"]);
            assert!(
                Path::new(path)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)))
                    && Path::new(path).starts_with(name)
                    && !path.contains('\\'),
                "{path}: path inside the suite"
            );
            assert!(previous.as_str() < path, "{path}: sorted and unique");
            previous = path.to_owned();
            assert!(
                hex(&entry["sha256"], 64)
                    && entry["archive"] == "source"
                    && entry["member"]
                        .as_str()
                        .is_some_and(|member| !member.is_empty()),
                "{path}: binding"
            );
            let bytes = entry["bytes"].as_u64().expect("recorded size");
            assert!(
                bytes <= 16 * 1024 * 1024,
                "{path}: within the materializer's file bound"
            );
            total += bytes;
            pinned.insert(path.to_owned(), (bytes, text(&entry["sha256"]).to_owned()));
        }
        assert_eq!(
            manifest["bytes"].as_u64(),
            Some(total),
            "{name}: materialized bytes"
        );
        let license = &pin["license_file"];
        assert_eq!(
            pinned.get(text(&license["path"])),
            Some(&(
                license["bytes"].as_u64().unwrap(),
                text(&license["sha256"]).to_owned()
            )),
            "{name}: licence file is pinned"
        );
        let manifest = json(&pins().join(text(&pin["cases"])));
        let cases = manifest["cases"].as_array().unwrap();
        assert_eq!(
            (
                &manifest["format"],
                manifest["case_matching"]["selected_cases"].as_u64()
            ),
            (
                &Value::from("regen.case-manifest/1"),
                Some(cases.len() as u64)
            ),
            "{name}"
        );
        assert_eq!(
            manifest["case_matching"]["groups"]
                .as_object()
                .unwrap()
                .values()
                .map(|count| count.as_u64().unwrap())
                .sum::<u64>(),
            cases.len() as u64,
            "{name}: groups"
        );
        assert_eq!(
            cases
                .iter()
                .map(|case| text(&case["id"]))
                .collect::<BTreeSet<_>>()
                .len(),
            cases.len(),
            "{name}: case identities"
        );
        assert!(
            cases.iter().all(|case| case["profile"]
                .as_str()
                .is_some_and(|profile| !profile.is_empty())),
            "{name}: every case names its profile"
        );
        let mut bound = Vec::new();
        bindings(&manifest["cases"], &mut bound);
        assert!(
            bound.len() >= cases.len(),
            "{name}: every case binds its input"
        );
        for (path, bytes, sha256) in bound {
            assert_eq!(
                pinned.get(&path),
                Some(&(bytes, sha256)),
                "{path}: bound by a case, not pinned"
            );
        }
        if let Some((_, files, selected)) = COUNTS.iter().find(|(known, ..)| *known == name) {
            assert_eq!(
                (entries.len(), cases.len()),
                (*files, *selected),
                "{name}: fixed counts"
            );
        }
    }
    // The needs.json reading corpus states what a reader must answer: 92 cases, each an upstream code or records.
    let corpus = json(&pins().join("sphinx-needs/cases.json"));
    let stated: Vec<&str> = corpus["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["profile"] == "needs-json-format1")
        .map(|case| text(&case["upstream_expectation"]))
        .collect();
    assert!(
        stated.len() == 92
            && stated
                .iter()
                .all(|expectation| *expectation == "records" || expectation.starts_with("error:"))
    );
}

#[test]
fn no_upstream_artifact_is_kept_beside_the_pins() {
    let sources = json(&pins().join("sources.json"));
    let mut expected: BTreeSet<String> = ["NOTICE", "sources.json"].map(String::from).into();
    for pin in sources["suites"].as_array().unwrap() {
        expected.extend(
            ["cases.json", "files.json"].map(|file| format!("{}/{file}", text(&pin["suite"]))),
        );
    }
    let (mut present, mut pending) = (BTreeSet::new(), vec![pins()]);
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
                present.insert(
                    entry
                        .path()
                        .strip_prefix(pins())
                        .unwrap()
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    assert_eq!(
        present, expected,
        "tests/upstream-requirements holds pins only; upstream files belong in .regen-upstream/ (scripts/materialize_upstream.py)"
    );
    let notice = std::fs::read_to_string(pins().join("NOTICE")).unwrap();
    for pin in sources["suites"].as_array().unwrap() {
        assert!(
            notice.contains(&format!("{}: ", text(&pin["suite"])))
                && notice.contains(
                    pin.get("revision")
                        .or(pin.get("release"))
                        .and_then(Value::as_str)
                        .unwrap()
                ),
            "{}: stated in NOTICE",
            pin["suite"]
        );
    }
}
