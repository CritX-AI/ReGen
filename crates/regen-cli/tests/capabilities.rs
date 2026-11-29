// SPDX-License-Identifier: Apache-2.0
//! `regen capabilities` through the built binary: the record names the build
//! that printed it, and what it says of formats, conversions, operations and
//! features is what the commands do.
use serde_json::Value;
use std::process::{Command, Output};

fn regen(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_regen"))
        .args(arguments)
        .output()
        .unwrap()
}
fn record() -> Value {
    let output = regen(&["capabilities"]);
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}
fn code(arguments: &[&str]) -> (Option<i32>, Value) {
    let output = regen(arguments);
    (
        output.status.code(),
        serde_json::from_slice(&output.stdout).unwrap_or(Value::Null),
    )
}
fn items<'a>(record: &'a Value, member: &str) -> &'a Vec<Value> {
    record[member].as_array().unwrap()
}

#[test]
fn the_record_is_what_the_build_does() {
    let capabilities = record();
    assert_eq!(
        (
            &capabilities["format"],
            &capabilities["product"],
            capabilities["version"].as_str(),
            &capabilities["digest_spelling"]
        ),
        (
            &serde_json::json!("regen.capabilities/1"),
            &serde_json::json!("regen"),
            Some(env!("CARGO_PKG_VERSION")),
            &serde_json::json!("hex")
        )
    );
    // The package digest is the digest of the executable that printed the record, and the record is the same bytes each time.
    assert_eq!(
        capabilities["package_sha256"],
        regen_core::sha256(&std::fs::read(env!("CARGO_BIN_EXE_regen")).unwrap())
    );
    assert_eq!(
        regen(&["capabilities"]).stdout,
        regen(&["capabilities"]).stdout
    );
    // A format is read exactly where the commands read it; one that is not names the feature that compiles it in.
    let help = String::from_utf8(regen(&["--help-expert"]).stdout).unwrap();
    let line = help
        .lines()
        .find(|line| line.starts_with("FORMAT: "))
        .unwrap()
        .trim_start_matches("FORMAT: ")
        .trim_end_matches(';');
    let listed: Vec<&str> = line.split(", ").collect();
    let formats = items(&capabilities, "formats");
    assert!(
        formats.len() >= 12
            && listed
                .iter()
                .all(|name| formats.iter().any(|format| format["name"] == *name)),
        "the help names only formats of the record"
    );
    for format in formats {
        let name = format["name"].as_str().unwrap();
        let (exit, failure) = code(&["rules", "--from", name, "--to", name, "--json"]);
        let refused = exit == Some(3) && failure["diagnostics"][0]["code"] == "format_feature";
        assert_eq!(format["read"], !refused, "{name}");
        if refused {
            assert!(
                format["requires"].as_str().unwrap().starts_with("feature ")
                    && failure["next"]["feature"]
                        == format["requires"]
                            .as_str()
                            .unwrap()
                            .trim_start_matches("feature ")
            );
        } else {
            assert!(
                listed.contains(&name) && format["profile"].is_string(),
                "{name}: a format this build reads is in the help"
            );
        }
    }
    // Every conversion converts between two formats this build reads; one with a rule table prints it, and an inverse is a conversion back.
    let conversions = items(&capabilities, "conversions");
    assert!(
        conversions
            .iter()
            .any(|conversion| conversion["mode"] == "same-profile" && conversion["from"] == "json")
    );
    for conversion in conversions {
        let (from, to, mode) = (
            conversion["from"].as_str().unwrap(),
            conversion["to"].as_str().unwrap(),
            conversion["mode"].as_str().unwrap(),
        );
        assert!(
            [from, to].iter().all(|name| formats
                .iter()
                .any(|format| format["name"] == *name && format["read"] == true)),
            "{mode}"
        );
        if from != to || mode == "same-profile" {
            let (exit, tables) = code(&["rules", "--from", from, "--to", to]);
            assert_eq!(
                (
                    exit == Some(0)
                        && tables["tables"].as_array().is_some_and(|tables| tables
                            .iter()
                            .any(|table| table["table"]["id"] == mode)),
                    exit
                ),
                (
                    conversion["rule_table"] == true,
                    if conversion["rule_table"] == true {
                        Some(0)
                    } else {
                        exit
                    }
                ),
                "{mode} {from} {to}"
            );
        }
        if let Some(inverse) = conversion["inverse"].as_str() {
            assert!(
                conversions.iter().any(|back| back["mode"] == inverse
                    && back["from"] == to
                    && back["to"] == from),
                "{mode}"
            );
        }
    }
    // Operations: each has a command the help names; the tools are those of the server, none of them a human operation; a missing feature is said.
    let operations = items(&capabilities, "operations");
    for operation in operations {
        let command = operation["cli"]
            .as_str()
            .unwrap()
            .split(['|', ' '])
            .nth(1)
            .unwrap();
        assert!(
            help.contains(&format!("regen {command}"))
                || help.contains(&format!("{command},"))
                || help.contains(&format!("{command} ")),
            "{command} is not in the help"
        );
        assert!(
            ["examine", "produce", "write", "human"]
                .contains(&operation["class"].as_str().unwrap())
        );
        assert!(
            operation["mcp"].is_null()
                || matches!(operation["class"].as_str(), Some("examine" | "produce")),
            "{}",
            operation["id"]
        );
        assert_eq!(
            operation.get("available").is_some(),
            operation.get("requires").is_some()
        );
    }
    let tools: std::collections::BTreeSet<&str> = operations
        .iter()
        .filter_map(|operation| operation["mcp"].as_str())
        .collect();
    let features: Vec<&str> = items(&capabilities, "features")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        (
            tools.len(),
            features.contains(&"mcp"),
            items(&capabilities["protocol"], "mcp").len()
        ),
        if cfg!(feature = "mcp") {
            (10, true, 3)
        } else {
            (0, false, 0)
        }
    );
    assert_eq!(
        (
            capabilities["limits"]["artifact_bytes"].as_u64(),
            capabilities["limits"]["default_result_bytes"].as_u64(),
            capabilities["limits"]["inline_bytes"].as_u64()
        ),
        (Some(4 << 20), Some(32 << 10), Some(64 << 10))
    );
    // The modes of a conversion are those the command accepts, the default first; the server runs the first.
    let directory = std::env::temp_dir().join(format!("regen-capabilities-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("input.json"), b"{\"a\":1}").unwrap();
    let normalize = |mode: &str, output: &str| {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&directory)
            .args([
                "normalize",
                "--format",
                "json",
                "--input",
                "input.json",
                "--output",
                output,
                "--mode",
                mode,
            ])
            .output()
            .unwrap()
    };
    let modes: Vec<&str> = items(&capabilities["modes"], "cli")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        (modes.as_slice(), items(&capabilities["modes"], "mcp").len()),
        (&["full", "quick"][..], usize::from(cfg!(feature = "mcp")))
    );
    for (at, mode) in modes.iter().enumerate() {
        assert!(
            normalize(mode, &format!("out-{at}")).status.success(),
            "{mode}"
        );
        assert_eq!(
            directory
                .join(format!("out-{at}/format-provenance.json"))
                .exists(),
            at == 0,
            "{mode}: only the default mode writes the per-unit records"
        );
    }
    assert_eq!(normalize("brief", "out-brief").status.code(), Some(2));
    std::fs::remove_dir_all(&directory).unwrap();
    // The schemas of the records are named by their own identifier and digest.
    assert!(
        items(&capabilities, "schemas")
            .iter()
            .any(
                |schema| schema["format"] == "regen.transformation-metrics/1"
                    && schema["sha256"]
                        == regen_core::sha256(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES)
            )
    );
}

#[test]
fn the_summary_cites_the_record_and_the_command_takes_nothing_else() {
    let full = regen(&["capabilities"]).stdout;
    assert_eq!(regen(&["capabilities", "--detail", "full"]).stdout, full);
    let summary: Value =
        serde_json::from_slice(&regen(&["capabilities", "--detail", "summary"]).stdout).unwrap();
    assert_eq!(
        (
            &summary["format"],
            &summary["view"],
            &summary["cite"]["operation"],
            summary["cite"]["record"]["sha256"].as_str()
        ),
        (
            &serde_json::json!("regen.view/1"),
            &serde_json::json!("summary"),
            &serde_json::json!("regen.capabilities"),
            Some(regen_core::sha256(&full[..full.len() - 1]).as_str())
        )
    );
    // The summary lists the operations a server reaches and counts the rest; it stays small.
    let record: Value = serde_json::from_slice(&full).unwrap();
    let counted: u64 = summary["record"]["other_operations"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(Value::as_u64)
        .sum();
    assert_eq!(
        summary["record"]["operations"].as_array().unwrap().len() as u64 + counted,
        items(&record, "operations").len() as u64
    );
    assert!(serde_json::to_vec(&summary).unwrap().len() < 3 << 10);
    let selected: Value = serde_json::from_slice(
        &regen(&["capabilities", "--select", "formats", "--select", "limits"]).stdout,
    )
    .unwrap();
    assert_eq!(
        (
            &selected["selected"]["formats"],
            &selected["selected"]["limits"]
        ),
        (&record["formats"], &record["limits"])
    );
    for refused in [
        &["capabilities", "--root", "."][..],
        &["capabilities", "--detail", "brief"],
        &["capabilities", "--select", "nothing"],
    ] {
        let (exit, failure) = code(&[refused, &["--json"]].concat());
        assert_eq!(
            (exit, &failure["next"]),
            (Some(2), &serde_json::json!({"action":"fix_input"})),
            "{refused:?}"
        );
    }
}
