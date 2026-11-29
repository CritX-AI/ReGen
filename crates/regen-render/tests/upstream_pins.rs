// SPDX-License-Identifier: Apache-2.0
//! Always run, offline: the html5lib selection and the registry archives behind
//! the vendored forks are pinned and well formed, and no upstream file is kept
//! beside the pins. `scripts/materialize_upstream.py` reproduces the material.
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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
fn pinned(value: &Value) -> bool {
    hex(&value["sha256"], 64) && value["bytes"].as_u64().is_some_and(|bytes| bytes > 0)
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
#[expect(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "the pinned manifest shape is the test assertion"
)]
fn html5lib_pin_and_digest_manifest_are_well_formed() {
    let sources = json(&pins().join("sources.json"));
    assert_eq!(sources["format"], "regen.upstream-pins/1");
    assert_eq!(sources["materializer"], "scripts/materialize_upstream.py");
    let suites = sources["suites"].as_array().unwrap();
    assert_eq!(suites.len(), 1);
    let pin = &suites[0];
    let selection = json(&pins().join(text(&pin["cases"])));
    assert_eq!(pin["suite"], "html5lib");
    assert_eq!(pin["repository"], selection["upstream"]);
    assert_eq!(pin["revision"], selection["revision"]);
    assert!(hex(&pin["revision"], 40), "exact commit");
    assert_eq!(pin["license"], selection["license"]);
    for key in ["attribution", "selection"] {
        assert!(
            pin[key].as_str().is_some_and(|text| !text.is_empty()),
            "{key}"
        );
    }
    let archives = pin["archives"].as_array().unwrap();
    assert_eq!(archives.len(), 1);
    assert_eq!(
        (&archives[0]["id"], &archives[0]["kind"]),
        (&Value::from("source"), &Value::from("tar.gz"))
    );
    assert_eq!(
        archives[0]["url"],
        format!(
            "https://codeload.github.com/html5lib/html5lib-tests/tar.gz/{}",
            text(&pin["revision"])
        )
    );
    assert!(pinned(&archives[0]), "archive size and SHA-256");

    let manifest = json(&pins().join(text(&pin["files"])));
    assert_eq!(manifest["format"], "regen.upstream-files/1");
    assert_eq!(manifest["suite"], "html5lib");
    let entries = manifest["files"].as_array().unwrap();
    assert_eq!(entries.len(), 61);
    assert_eq!(text(&entries[0]["path"]), "html5lib/LICENSE");
    assert!(
        entries
            .iter()
            .all(|entry| pinned(entry) && entry["archive"] == "source")
    );
    assert_eq!(manifest["count"], entries.len());
    assert_eq!(
        manifest["bytes"].as_u64(),
        Some(
            entries
                .iter()
                .map(|entry| entry["bytes"].as_u64().unwrap())
                .sum()
        )
    );
    assert_eq!(
        (&entries[0]["bytes"], &entries[0]["sha256"]),
        (
            &pin["license_file"]["bytes"],
            &pin["license_file"]["sha256"]
        )
    );
    let files = selection["files"].as_array().unwrap();
    assert_eq!(files.len(), 60);
    assert_eq!(
        selection["case_count"].as_u64(),
        Some(
            files
                .iter()
                .map(|file| file["cases"].as_u64().unwrap())
                .sum()
        )
    );
    for (entry, file) in entries[1..].iter().zip(files) {
        assert_eq!(
            text(&entry["path"]),
            format!("html5lib/{}", text(&file["path"]))
        );
        assert_eq!(entry["member"], file["path"]);
        assert_eq!(entry["bytes"], file["bytes"]);
        assert_eq!(entry["sha256"], file["sha256"]);
        assert!(entry.get("derive").is_none());
    }
}

#[test]
fn no_upstream_artifact_is_kept_beside_the_pins() {
    assert_eq!(
        files_below(&pins()),
        [
            "NOTICE",
            "html5lib/files.json",
            "html5lib/manifest.json",
            "html5lib/divergences.json",
            "sources.json",
            "tera-selection.json"
        ]
        .map(String::from)
        .into(),
        "tests/upstream holds pins only; upstream files belong in .regen-upstream/ (scripts/materialize_upstream.py)"
    );
    let provenance = crate_root().join("source-provenance");
    assert_eq!(
        files_below(&provenance),
        ["instrumentation.patch", "manifest.json", "regenerate.py"]
            .map(String::from)
            .into(),
        "source-provenance holds the patch, its manifest and its generator; registry archives are pinned, not carried"
    );
    let manifest = json(&provenance.join("manifest.json"));
    let packages = manifest["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 7);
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
        assert!(pinned(package), "{archive}: size and SHA-256");
    }
    let tera = json(&pins().join("tera-selection.json"));
    let package = packages
        .iter()
        .find(|package| package["name"] == "tera")
        .unwrap();
    assert_eq!(
        (&tera["pristine_archive"], &tera["pristine_archive_sha256"]),
        (&package["url"], &package["sha256"])
    );
}
