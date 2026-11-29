// SPDX-License-Identifier: Apache-2.0
//! Always run, offline: the upstream suites are pinned and well formed, and no
//! upstream file is kept beside the pins. `scripts/materialize_upstream.py`
//! reproduces the material from these pins and refuses any difference.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Suite, selected cases, files in a materialization.
const SUITES: [(&str, usize, usize); 6] = [
    ("json", 318, 320),
    ("yaml", 402, 1888),
    ("toml", 680, 897),
    ("commonmark", 652, 1306),
    ("csv-spectrum", 12, 25),
    ("xml", 1137, 1196),
];

fn crate_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}
fn pins() -> PathBuf {
    crate_root().join("tests/upstream")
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
fn plain_https(value: &Value) -> bool {
    let url = text(value);
    url.starts_with("https://") && !url.contains(['@', '?', '#', ' '])
}
/// Every `{path, bytes, sha256}` binding nested in a case manifest.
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
fn files_below(directory: &Path) -> BTreeSet<String> {
    let mut present = BTreeSet::new();
    let mut pending = vec![directory.to_path_buf()];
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
                let relative = entry.path().strip_prefix(directory).unwrap().to_owned();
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
    present
}

#[test]
fn pins_and_digest_manifests_are_well_formed() {
    let sources = json(&pins().join("sources.json"));
    assert_eq!(sources["format"], "regen.upstream-pins/1");
    assert_eq!(sources["materializer"], "scripts/materialize_upstream.py");
    let suites = sources["suites"].as_array().unwrap();
    assert_eq!(suites.len(), SUITES.len());
    for (pin, (name, cases, files)) in suites.iter().zip(SUITES) {
        assert_eq!(pin["suite"], name);
        if name == "xml" {
            assert_eq!(text(&pin["repository"]), "https://www.w3.org/XML/Test/");
            assert_eq!(text(&pin["release"]), "20130923");
        } else {
            assert!(
                text(&pin["repository"]).starts_with("https://github.com/"),
                "{name}: source repository"
            );
            assert!(hex(&pin["revision"], 40), "{name}: exact commit");
        }
        for key in ["license", "attribution", "selection"] {
            assert!(
                pin[key].as_str().is_some_and(|text| !text.is_empty()),
                "{name}: {key}"
            );
        }
        let archives = pin["archives"].as_array().unwrap();
        let mut identities = BTreeSet::new();
        for archive in archives {
            assert!(
                identities.insert(text(&archive["id"])),
                "{name}: archive identity"
            );
            assert!(
                matches!(archive["kind"].as_str(), Some("tar.gz" | "file")),
                "{name}: archive kind"
            );
            assert!(plain_https(&archive["url"]), "{name}: archive URL");
            assert!(
                hex(&archive["sha256"], 64)
                    && archive["bytes"].as_u64().is_some_and(|bytes| bytes > 0),
                "{name}: archive size and SHA-256"
            );
        }
        let suffix = if name == "xml" {
            "xmlts20130923.tar.gz"
        } else {
            text(&pin["revision"])
        };
        assert!(
            archives
                .first()
                .and_then(|a| a.get("url"))
                .and_then(Value::as_str)
                .is_some_and(|url| url.ends_with(suffix)),
            "{name}: archive of the pinned source"
        );

        let manifest = json(&pins().join(text(&pin["files"])));
        assert_eq!(manifest["format"], "regen.upstream-files/1");
        assert_eq!(manifest["suite"], name);
        let entries = manifest["files"].as_array().unwrap();
        assert_eq!(
            (entries.len(), manifest["count"].as_u64()),
            (files, Some(files as u64)),
            "{name}: materialized files"
        );
        let mut pinned = BTreeMap::new();
        let (mut total, mut previous) = (0, String::new());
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
            assert!(hex(&entry["sha256"], 64), "{path}: SHA-256");
            assert!(
                identities.contains(text(&entry["archive"])),
                "{path}: pinned archive"
            );
            let bytes = entry["bytes"].as_u64().expect("recorded size");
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
            "{name}: license file is pinned"
        );

        let manifest = json(&pins().join(text(&pin["cases"])));
        assert_eq!(manifest["format"], "regen.case-manifest/1");
        assert_eq!(
            manifest["cases"].as_array().unwrap().len(),
            cases,
            "{name}: selected cases"
        );
        let mut bound = Vec::new();
        bindings(&manifest["cases"], &mut bound);
        assert!(bound.len() >= cases);
        // A case may bind only a file that a materialization contains, at its pinned digest.
        for (path, bytes, sha256) in bound {
            assert_eq!(
                pinned.get(&path),
                Some(&(bytes, sha256)),
                "{path}: bound by a case, not pinned"
            );
        }
    }
}

#[test]
fn no_upstream_artifact_is_kept_beside_the_pins() {
    let mut expected: BTreeSet<String> = ["NOTICE", "sources.json"].map(String::from).into();
    for (name, _, _) in SUITES {
        expected.extend([format!("{name}/cases.json"), format!("{name}/files.json")]);
    }
    assert_eq!(
        files_below(&pins()),
        expected,
        "tests/upstream holds pins only; upstream files belong in .regen-upstream/ (scripts/materialize_upstream.py)"
    );
    let provenance = crate_root().join("source-provenance");
    assert_eq!(
        files_below(&provenance),
        ["eof-block-scalar.patch", "manifest.json", "regenerate.py"]
            .map(String::from)
            .into(),
        "source-provenance holds the patch, its manifest and its generator; registry archives are pinned, not carried"
    );
    let manifest = json(&provenance.join("manifest.json"));
    let packages = manifest["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 2);
    for package in packages {
        let archive = format!(
            "{}-{}.crate",
            text(&package["name"]),
            text(&package["upstream"])
        );
        assert_eq!(package["archive"], format!("crates/{archive}"));
        assert_eq!(
            package["url"],
            format!(
                "https://static.crates.io/crates/{}/{archive}",
                text(&package["name"])
            )
        );
        assert!(
            hex(&package["sha256"], 64) && package["bytes"].as_u64().is_some_and(|bytes| bytes > 0),
            "{archive}: size and SHA-256"
        );
    }
}
