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
            &serde_json::json!("regen.capabilities/2"),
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
        // A table mapping must not inherit the direct writer of its endpoint pair.
        let is_workload = |f: &str| {
            matches!(
                f,
                "compose"
                    | "quadlet"
                    | "k8s"
                    | "pod"
                    | "nixos"
                    | "ansible"
                    | "terraform"
                    | "puppet"
                    | "chef"
                    | "salt"
            )
        };
        let is_foundation = |f: &str| {
            matches!(
                f,
                "inventory"
                    | "packet"
                    | "binder"
                    | "plan"
                    | "add-bundle"
                    | "record"
                    | "policy"
                    | "test-discovery"
                    | "assurance-case"
                    | "examination"
            )
        };
        let (model, plain) = match (from, to, mode) {
            ("json", "json", "same-profile") => ("json-events", "buffered"),
            ("sysml-json", "sysml-json", "same-profile") => ("sysml-graph", "buffered"),
            (_, _, name) if regen_formats::REQUIREMENTS_MODES.contains(&name) => {
                ("requirements-view", "buffered")
            }
            (_, _, "csv-to-sql" | "sql-to-csv") => ("sql-tables", "buffered"),
            ("jsonl" | "csv" | "tsv", "toml", _) => ("source-tree", "buffered"),
            ("sql-pg" | "sql-sqlite", _, _) | (_, "sql-pg" | "sql-sqlite", _) => {
                ("sql-tables", "sql-sort")
            }
            (f, t, _) if is_foundation(f) || is_foundation(t) => ("source-tree", "buffered"),
            (f, t, _) if is_workload(f) || is_workload(t) => ("workload-spec", "buffered"),
            ("csv", "html", _) | ("html", "csv", _) => ("html-fragment", "buffered"),
            ("rst-needs", "csv", _) | ("csv", "rst-needs", _) => ("requirements-view", "buffered"),
            ("jsonl" | "csv" | "tsv", _, _) => ("records", "record-stream"),
            ("json", "xml", _) => ("xml-tree", "buffered"),
            ("json", "yaml-frontmatter" | "toml-frontmatter", _) => {
                ("commonmark-events", "buffered")
            }
            ("json" | "yaml" | "toml", _, _) => ("source-tree", "buffered"),
            ("xml", _, _) => ("xml-events", "buffered"),
            ("xhtml", _, _) => ("xhtml-document", "buffered"),
            ("rst", "commonmark" | "asciidoc" | "html", _) => ("rst-blocks", "buffered"),
            ("asciidoc", _, _) => ("asciidoc-events", "buffered"),
            ("commonmark" | "yaml-frontmatter" | "toml-frontmatter", _, _) => {
                ("commonmark-events", "buffered")
            }
            ("html", "html" | "rst" | "asciidoc" | "commonmark" | "xhtml", _) => {
                ("html-fragment", "buffered")
            }
            _ => ("requirements-view", "buffered"),
        };
        assert_eq!(
            conversion.get("representation"),
            Some(&serde_json::json!({"model":model,"plain":plain})),
            "{mode} {from} {to}"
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
    let requirements = cfg!(any(feature = "reqif", feature = "rst", feature = "sysml"));
    let reads = |name: &str| {
        formats.iter().any(|entry| {
            entry.get("name").and_then(Value::as_str) == Some(name)
                && entry.get("read") == Some(&Value::Bool(true))
        })
    };
    for (mode, expected) in [
        ("json-table-to-requirements", requirements),
        ("json-records-to-requirements", requirements),
        ("requirements-to-json-records", requirements),
        (
            "jsonl-table-to-requirements",
            requirements && reads("jsonl"),
        ),
        ("csv-table-to-requirements", requirements && reads("csv")),
        ("tsv-table-to-requirements", requirements && reads("tsv")),
        ("tsv-to-csv-checked", reads("tsv")),
        ("csv-to-tsv-checked", reads("tsv")),
        ("tsv-to-jsonl-checked", reads("tsv")),
        ("jsonl-to-tsv-checked", reads("tsv")),
        ("tsv-to-json-checked", reads("tsv")),
        ("json-to-tsv-checked", reads("tsv")),
        ("tsv-to-toml-checked", reads("tsv") && reads("toml")),
        ("toml-to-tsv-checked", reads("tsv") && reads("toml")),
        ("reqif-to-needs-config", reads("reqif") && reads("rst")),
        ("jsonl-to-json-checked", reads("jsonl")),
        ("csv-to-json-checked", reads("csv")),
        ("json-to-csv-checked", reads("csv")),
        (
            "rst-to-commonmark-checked",
            reads("rst") && reads("commonmark"),
        ),
        (
            "commonmark-to-rst-checked",
            reads("commonmark") && reads("rst"),
        ),
        ("rst-to-asciidoc-checked", reads("rst") && reads("asciidoc")),
        ("asciidoc-to-rst-checked", reads("asciidoc") && reads("rst")),
        ("rst-to-html-checked", reads("rst") && reads("html")),
        ("html-to-rst-checked", reads("html") && reads("rst")),
        ("asciidoc-to-commonmark-checked", reads("asciidoc")),
        ("commonmark-to-asciidoc-checked", reads("asciidoc")),
        (
            "asciidoc-to-html-checked",
            reads("asciidoc") && reads("html"),
        ),
        (
            "html-to-asciidoc-checked",
            reads("asciidoc") && reads("html"),
        ),
        ("html-to-xhtml-checked", reads("html") && reads("xhtml")),
        ("xhtml-to-html-checked", reads("html") && reads("xhtml")),
        ("csv-to-html-checked", reads("csv") && reads("html")),
        ("html-to-csv-checked", reads("html") && reads("csv")),
        (
            "rst-needs-to-csv-checked",
            reads("rst-needs") && reads("csv"),
        ),
        (
            "csv-to-rst-needs-checked",
            reads("csv") && reads("rst-needs"),
        ),
        ("compose-to-csv-checked", reads("compose") && reads("csv")),
        ("csv-to-compose-checked", reads("csv") && reads("compose")),
        (
            "compose-to-jsonl-checked",
            reads("compose") && reads("jsonl"),
        ),
        (
            "jsonl-to-compose-checked",
            reads("jsonl") && reads("compose"),
        ),
        (
            "compose-to-critx-inventory-checked",
            reads("compose") && reads("inventory"),
        ),
        (
            "critx-plan-to-rst-needs-checked",
            reads("plan") && reads("rst-needs"),
        ),
        ("sql-to-json-typed", reads("sql-pg")),
        ("sql-to-json-rows", reads("sql-pg")),
        ("sql-to-toml-typed", reads("sql-pg")),
        ("toml-to-sql-typed", reads("sql-pg")),
    ] {
        assert_eq!(
            conversions
                .iter()
                .any(|entry| entry.get("mode").and_then(Value::as_str) == Some(mode)),
            expected,
            "{mode}"
        );
    }
    // Operations: each has a command the help names; the tools are those of the server, none of them a human operation; a missing feature is said.
    let operations = items(&capabilities, "operations");
    let diagram = operations
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some("regen.diagram"));
    assert!(diagram.is_some());
    if let Some(operation) = diagram {
        if cfg!(feature = "diagram") {
            assert_eq!(
                operation.get("sources"),
                Some(&serde_json::json!([
                    "regen",
                    "mermaid",
                    "plantuml",
                    "trace",
                    "workload",
                    "rollout",
                    "repo-graph",
                    "requirements",
                    "metrics",
                    "measurement"
                ]))
            );
            assert_eq!(
                operation.get("depths"),
                Some(&serde_json::json!([
                    "summary",
                    "steps",
                    "structure",
                    "full"
                ]))
            );
            let expected = [
                "html",
                "tikz",
                "cetz",
                "svg",
                #[cfg(feature = "diagram-png")]
                "png",
                "regen",
                "mermaid",
                "plantuml",
            ];
            assert_eq!(operation.get("targets"), Some(&serde_json::json!(expected)));
            assert_eq!(
                operation.get("projections"),
                Some(&serde_json::json!(["topology"]))
            );
        } else {
            assert_eq!(operation.get("available"), Some(&Value::Bool(false)));
            assert!(operation.get("sources").is_none() && operation.get("targets").is_none());
        }
    }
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
    assert_eq!(features.contains(&"scss"), cfg!(feature = "scss"));
    assert_eq!(features.contains(&"tsv"), cfg!(feature = "csv"));
    assert_eq!(reads("tsv"), cfg!(feature = "csv"));
    assert_eq!(
        (
            tools.len(),
            features.contains(&"mcp"),
            items(&capabilities["protocol"], "mcp").len()
        ),
        if cfg!(feature = "mcp") {
            (12, true, 3)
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
    // A conversion lists the evidence levels it keeps, on each transport, and no mode. The command line refuses
    // each 2.0 mode, naming its replacement, takes each listed level, and keeps the per-unit records only
    // inside the complete record.
    let directory = std::env::temp_dir().join(format!("regen-capabilities-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("input.json"), b"{\"a\":1}").unwrap();
    let normalize = |option: &str, value: &str, output: &str| {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&directory)
            .env_remove("REGEN_EVIDENCE")
            .args([
                "normalize",
                "--format",
                "json",
                "--input",
                "input.json",
                "--output",
                output,
                option,
                value,
            ])
            .output()
            .ok()
    };
    let code = |output: &Option<Output>| output.as_ref().and_then(|o| o.status.code());
    let evidence = capabilities.get("evidence").cloned().unwrap_or_default();
    let levels: Vec<&str> = items(&evidence, "levels")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let complete = usize::from(cfg!(feature = "evidence-zip"));
    assert_eq!(
        Some(levels.as_slice()),
        ["none", "summary", "complete"].get(..2 + complete)
    );
    assert!(capabilities.get("modes").is_none());
    for operation in items(&capabilities, "operations")
        .iter()
        .filter(|operation| {
            matches!(
                operation.get("id").and_then(Value::as_str),
                Some("regen.convert" | "regen.normalize")
            )
        })
    {
        assert_eq!(
            operation.get("records"),
            Some(&serde_json::json!([
                "regen.conversion-receipt/2",
                "regen.conversion/2"
            ]))
        );
        assert_eq!(
            (
                items(
                    &operation.get("evidence").cloned().unwrap_or_default(),
                    "cli"
                )
                .len(),
                items(
                    &operation.get("evidence").cloned().unwrap_or_default(),
                    "mcp"
                )
                .len()
            ),
            (
                levels.len(),
                levels.len() * usize::from(cfg!(feature = "mcp"))
            ),
            "{operation}"
        );
    }
    for (at, mode) in ["full", "quick"].iter().enumerate() {
        let refused = normalize("--mode", mode, &format!("out-{at}"));
        assert_eq!(code(&refused), Some(2), "{mode}");
        assert!(
            refused.is_some_and(|o| String::from_utf8_lossy(&o.stderr).contains("--evidence")),
            "{mode}"
        );
        assert!(!directory.join(format!("out-{at}")).exists(), "{mode}");
    }
    for level in levels {
        assert!(
            code(&normalize("--evidence", level, level)) == Some(0),
            "{level}"
        );
        assert!(
            !directory
                .join(format!("{level}/format-provenance.json"))
                .exists(),
            "{level}"
        );
    }
    assert_eq!(
        code(&normalize("--evidence", "brief", "out-brief")),
        Some(2)
    );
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
    assert!(serde_json::to_vec(&summary).unwrap().len() < 3328);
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
