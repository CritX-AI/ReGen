// SPDX-License-Identifier: Apache-2.0
//! Parent-selected real native consumer boundary; no worker/expected generation.
#![cfg(feature = "native")]
use std::path::PathBuf;

fn argument(name: &str) -> std::ffi::OsString {
    std::env::var_os(name)
        .unwrap_or_else(|| panic!("explicit {name} is required; no discovery or fallback"))
}

#[test]
#[ignore = "Main supplies the compiled first-party consumer, toolchain, genuine registrations, independently frozen expected artifacts and a new external evidence directory"]
fn ordinary_registry_assurance_consumer_retains_all_positive_and_negative_boundaries() {
    let executable = argument("REGEN_ASSETS_ORDINARY_HOST");
    let evidence = PathBuf::from(argument("REGEN_ASSETS_ORDINARY_EVIDENCE"));
    assert!(
        !evidence.exists(),
        "never overwrite previous private evidence"
    );
    let status = std::process::Command::new(&executable)
        .arg(&evidence)
        .arg(&executable)
        .arg(argument("REGEN_ASSETS_RUSTC"))
        .arg(argument("REGEN_ASSETS_RUSTC_VERSION"))
        .arg(argument("REGEN_ASSETS_ESBUILD_REGISTRATION"))
        .arg(argument("REGEN_ASSETS_SASS_REGISTRATION"))
        .arg(argument("REGEN_ASSETS_EXPECTED_DIRECTORY"))
        .arg("all")
        .status()
        .expect("explicit first-party native consumer launch");
    assert!(
        status.success(),
        "actual rejection bodies and partial evidence stay in the caller's external directory"
    );
    let results: serde_json::Value =
        serde_json::from_slice(&std::fs::read(evidence.join("consumer-results.json")).unwrap())
            .unwrap();
    let cases = results["cases"].as_array().unwrap();
    for family in ["opaque", "css", "script", "module", "scss", "sass"] {
        for suffix in ["", "-empty", "-wrong-value", "-replayed-policy"] {
            let name = format!("{family}{suffix}");
            assert_eq!(
                cases.iter().filter(|row| row["case"] == name).count(),
                1,
                "each named boundary executes exactly once"
            );
        }
    }
    for name in [
        "script-wrong-branch",
        "scss-wrong-branch",
        "sass-wrong-branch",
        "scss-changed-resource",
        "sass-changed-resource",
    ] {
        let row = cases.iter().find(|row| row["case"] == name).unwrap();
        assert_eq!(row["forward_domain_validation"], "fail");
        assert_eq!(row["native_source_comparison"], "fail");
    }
    for name in [
        "css-malformed",
        "script-malformed",
        "module-malformed",
        "scss-malformed",
        "sass-malformed",
        "module-missing-resource",
        "scss-missing-resource",
        "sass-missing-resource",
    ] {
        let row = cases.iter().find(|row| row["case"] == name).unwrap();
        assert_eq!(row["expected_rejection"], "original_format_validity");
        assert!(evidence.join(name).join("rejection.json").is_file());
    }
    for family in ["module", "scss", "sass"] {
        let name = format!("{family}-corrupt-resource");
        let row = cases.iter().find(|row| row["case"] == name).unwrap();
        assert_eq!(row["expected_rejection"], "source_digest");
    }
    assert_eq!(results["qualification"], "not_claimed");
    assert_eq!(results["domain_acceptance"], "not_recorded");
    assert_eq!(results["external_action"], "not_authorized");
}
