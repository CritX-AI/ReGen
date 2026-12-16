// SPDX-License-Identifier: Apache-2.0
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-cli-graph-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, path: &str, bytes: &[u8]) {
        fs::write(self.0.join(path), bytes).unwrap();
    }
    fn run(&self, extra: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .args([
                "graph",
                "--input",
                "input.json",
                "--output",
                "out",
                "--json",
            ])
            .args(extra)
            .output()
            .unwrap()
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn report(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{error}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[cfg(not(feature = "graph"))]
#[test]
fn absent_graph_feature_never_reads_inputs_or_replaces_output() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out")).unwrap();
    directory.write("out/last-good", b"previous generation");
    // Deliberately absent input: unsupported is determined before host capture.
    let output = directory.run(&[]);
    assert_eq!(output.status.code(), Some(3));
    let value = report(&output);
    assert_eq!(value["disposition"], "unsupported");
    assert_eq!(value["diagnostics"][0]["code"], "graph_unavailable");
    assert!(
        value
            .pointer("/diagnostics/0/message")
            .and_then(Value::as_str)
            .is_some_and(|s| s.ends_with("rebuild regen-cli with --features graph"))
    );
    assert_eq!(value["installation"], "not_attempted");
    assert_eq!(
        fs::read(directory.0.join("out/last-good")).unwrap(),
        b"previous generation"
    );
    assert!(!directory.0.join(".regen-recovery-out.json").exists());
}

#[test]
fn ambiguous_or_duplicate_controls_reject_before_host_effects() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out")).unwrap();
    directory.write("out/last-good", b"previous generation");
    let cases: &[&[&str]] = &[
        &["--input", "other.json"],
        &["--output", "other"],
        &["--from", "A", "--from", "B"],
        &["--request", "first", "--request", "second"],
        &["--config", "first.json", "--config", "second.json"],
        &["--json"],
        &["--config", "config.json", "--select", "A"],
        &["--config", "config.json", "--select", "A", "--select", "B"],
        &[
            "--config",
            "config.json",
            "--from",
            "A",
            "--to",
            "C",
            "--max-hops",
            "2",
        ],
        &["--from", "A"],
        &["--to", "C", "--max-hops", "2"],
        &["--from", "A", "--to", "C"],
        &["--from", "A", "--to", "C", "--max-hops", "+2"],
        &["--from", "A", "--to", "C", "--max-hops", "02"],
        &["--from", "A", "--to", "C", "--max-hops", "2.0"],
        &["--from", "A", "--to", "C", "--max-hops", "2e0"],
        &["--from", "A", "--to", "C", "--max-hops", " 2"],
        &["--unknown", "control"],
        &["--source", "x=input.json"],
    ];
    for extra in cases {
        let output = directory.run(extra);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{extra:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(report(&output)["installation"], "not_attempted");
        assert_eq!(
            fs::read(directory.0.join("out/last-good")).unwrap(),
            b"previous generation"
        );
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
    }
}

#[test]
fn select_option_rejects_unrelated_commands_before_host_effects() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out")).unwrap();
    directory.write("out/last-good", b"previous generation");
    for command in ["select", "extract-text", "identity", "render", "watch"] {
        for extra in [
            vec!["--select", "A"],
            vec!["--select", "A", "--select", "B"],
        ] {
            let output = Command::new(env!("CARGO_BIN_EXE_regen"))
                .current_dir(&directory.0)
                .args([command, "--output", "out", "--json"])
                .args(&extra)
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{command} {extra:?}");
            let refusal = report(&output);
            assert!(output.stderr.is_empty());
            assert_eq!(
                refusal
                    .pointer("/diagnostics/0/code")
                    .and_then(Value::as_str),
                Some("usage")
            );
            assert!(
                refusal
                    .pointer("/diagnostics/0/message")
                    .and_then(Value::as_str)
                    .is_some_and(|text| text.contains("--select") && text.contains("graph")),
                "{refusal}"
            );
            assert_eq!(refusal["installation"], "not_attempted");
            assert_eq!(
                fs::read(directory.0.join("out/last-good")).unwrap(),
                b"previous generation"
            );
            assert!(!directory.0.join(".regen-recovery-out.json").exists());
        }
    }
}

// Use the same public source producer as the graph_consumer example, never its
// rendered output as an oracle for the CLI.
#[cfg(all(feature = "graph", unix))]
#[path = "../../regen-render/tests/graph_support/mod.rs"]
mod fixture;

#[cfg(all(feature = "graph", unix))]
mod enabled {
    use super::*;
    use regen_core::{ArtifactStorage, contracts::Limits};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn success(output: &Output) -> Value {
        assert!(
            output.status.success(),
            "stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        report(output)
    }
    fn graph() -> Value {
        serde_json::to_value(fixture::sample().unwrap().graph).unwrap()
    }
    fn snapshot(directory: &Directory) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(directory.0.join("out"))
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (
                    entry.file_name().into_string().unwrap(),
                    fs::read(entry.path()).unwrap(),
                )
            })
            .collect()
    }
    fn verify_receipts(directory: &Directory, value: &Value) {
        let files = snapshot(directory);
        let mut names: Vec<_> = files.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "filtered.html",
                "graph-data.json",
                "graph.svg",
                "index.html",
                "regen-graph.json"
            ]
        );
        let inventory = value["inventory"]["entries"].as_array().unwrap();
        assert_eq!(inventory.len(), files.len());
        for entry in inventory {
            let metadata: ArtifactStorage =
                serde_json::from_value(entry["artifact"].clone()).unwrap();
            let destination = value["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["artifact_id"] == metadata.id())
                .unwrap();
            metadata
                .verify(&files[destination["relative_path"].as_str().unwrap()])
                .unwrap();
        }
        let projection: Value = serde_json::from_slice(&files["regen-graph.json"]).unwrap();
        assert_eq!(value["graph"], projection);
        for receipt in projection["payloads"].as_array().unwrap() {
            let metadata: ArtifactStorage =
                serde_json::from_value(receipt["artifact"].clone()).unwrap();
            metadata
                .verify(&files[receipt["destination"].as_str().unwrap()])
                .unwrap();
            let ordinary = inventory
                .iter()
                .find(|entry| entry["artifact"]["id"] == metadata.id())
                .unwrap();
            assert_eq!(receipt["artifact"], ordinary["artifact"]);
        }
    }
    const PATH_FLAGS: &[&str] = &[
        "--select",
        "C",
        "--from",
        "A",
        "--to",
        "C",
        "--max-hops",
        "2",
    ];

    #[test]
    fn raw_copy_receipts_occurrences_and_prerequisite_findings_survive_install() {
        let directory = Directory::new();
        let mut raw = b" \n".to_vec();
        raw.extend(serde_json::to_vec_pretty(&graph()).unwrap());
        raw.extend_from_slice(b"\r\n ");
        directory.write("input.json", &raw);
        let value = success(&directory.run(PATH_FLAGS));
        assert_eq!(
            value["convenience"]["configuration"]["selected"],
            json!(["C"])
        );
        verify_receipts(&directory, &value);
        assert_eq!(
            fs::read(directory.0.join("out/graph-data.json")).unwrap(),
            raw
        );
        let projection = &value["graph"];
        assert_eq!(projection["source"]["sha256"], regen_core::sha256(&raw));
        assert_eq!(
            projection["graph"]["nodes"][1]["subject"]["artifact"],
            projection["graph"]["nodes"][2]["subject"]["artifact"]
        );
        let ids: Vec<_> = projection["filtered"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["A", "B", "C"]);
        assert_eq!(projection["filtered"]["hidden_nodes"], 1);
        assert_eq!(
            projection["path"]["required_occurrences"],
            json!(["A", "B", "C", "seed"])
        );
        assert_eq!(
            projection["path"]["required_edges"],
            json!(["A-C", "B-C", "seed-A"])
        );
        assert_eq!(projection["path"]["unavailable"][0]["occurrence"], "seed");
        assert_eq!(
            projection["graph"]["edges"][1]["evidence"][0]["finding"],
            "unknown"
        );
        assert_eq!(
            projection["graph"]["edges"][2]["evidence"][0]["finding"],
            "failed"
        );
        assert_eq!(value["coverage"], "not_claimed");
        assert_eq!(value["round_trip"], "not_run");
        assert_eq!(value["installation_initial"]["outcome"], "new");
        assert_eq!(value["installation"]["outcome"], "new");
        assert_eq!(value["installation"]["recovery"], Value::Null);
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
    }

    #[test]
    fn repeated_installs_bind_actual_controls_and_leave_foreign_journals_untouched() {
        let directory = Directory::new();
        let raw = serde_json::to_vec(&graph()).unwrap();
        directory.write("input.json", &raw);
        let first = success(&directory.run(&[]));
        assert_eq!(first["convenience"]["configuration"]["selected"], json!([]));
        let repeated = success(&directory.run(&[]));
        assert_eq!(first["inventory"], repeated["inventory"]);
        assert_eq!(
            first["convenience"]["request_id"],
            repeated["convenience"]["request_id"]
        );
        let selected = success(&directory.run(PATH_FLAGS));
        assert_ne!(
            first["convenience"]["request_id"],
            selected["convenience"]["request_id"]
        );
        let mut changed = raw.clone();
        changed.push(b'\n');
        directory.write("input.json", &changed);
        let new = success(&directory.run(PATH_FLAGS));
        assert_ne!(
            selected["convenience"]["request_id"],
            new["convenience"]["request_id"]
        );
        verify_receipts(&directory, &new);
        let retained = snapshot(&directory);
        directory.write(".regen-recovery-out.json", b"foreign or uncertain receipt");
        let refused = directory.run(PATH_FLAGS);
        assert_eq!(refused.status.code(), Some(8));
        assert_eq!(report(&refused)["installation"]["outcome"], "old");
        assert_eq!(snapshot(&directory), retained);
        assert_eq!(
            fs::read(directory.0.join(".regen-recovery-out.json")).unwrap(),
            b"foreign or uncertain receipt"
        );
    }

    #[test]
    fn explicit_path_caps_preserve_hop_bound_and_unreachable_outcomes() {
        let directory = Directory::new();
        directory.write("input.json", &serde_json::to_vec(&graph()).unwrap());
        let bounded = success(&directory.run(&["--from", "A", "--to", "C", "--max-hops", "0"]));
        assert_eq!(bounded["graph"]["path"]["status"], "hop_bound");
        let unreachable = success(&directory.run(&["--from", "C", "--to", "A", "--max-hops", "2"]));
        assert_eq!(unreachable["graph"]["path"]["status"], "unreachable");
        let previous = snapshot(&directory);
        let over_limit = (Limits::bounded().dag_nodes + 1).to_string();
        let rejected = directory.run(&["--from", "A", "--to", "C", "--max-hops", &over_limit]);
        assert_eq!(rejected.status.code(), Some(5));
        assert_eq!(report(&rejected)["installation"], "not_attempted");
        assert_eq!(snapshot(&directory), previous);
    }

    #[test]
    fn full_exact_config_supports_multi_selection_and_explicit_bounds() {
        let directory = Directory::new();
        directory.write("input.json", &serde_json::to_vec(&graph()).unwrap());
        let mut config = json!({"format":"regen.graph-config/1","bounds":regen_core::graph::Bounds::selected(&Limits::bounded()),
            "selected":["A","B"],"path":null});
        config["bounds"]["nodes"] = json!(8);
        let bytes = serde_json::to_vec_pretty(&config).unwrap();
        directory.write("config.json", &bytes);
        let value =
            success(&directory.run(&["--config", "config.json", "--request", "consumer-config"]));
        assert_eq!(value["convenience"]["configuration"], config);
        assert_eq!(
            value["graph"]["configuration"]["sha256"],
            regen_core::sha256(&bytes)
        );
        assert_eq!(value["graph"]["path"], Value::Null);
        let ids: Vec<_> = value["graph"]["filtered"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["A", "B", "seed"]);
        verify_receipts(&directory, &value);
    }

    #[test]
    fn repeated_selects_preserve_exact_configuration_order_multiplicity_and_receipts() {
        let directory = Directory::new();
        directory.write("input.json", &serde_json::to_vec(&graph()).unwrap());
        let mut previous_identity = None;
        for selected in [vec!["A", "B"], vec!["B", "A"], vec!["A", "B", "A"]] {
            let flags: Vec<_> = selected.iter().flat_map(|id| ["--select", *id]).collect();
            let value = success(&directory.run(&flags));
            let configuration = json!({
                "format":"regen.graph-config/1",
                "bounds":regen_core::graph::Bounds::selected(&Limits::bounded()),
                "selected":selected,
                "path":null
            });
            assert_eq!(value["convenience"]["configuration"], configuration);
            let hash = regen_core::sha256(&serde_json::to_vec(&configuration).unwrap());
            assert_eq!(value["graph"]["configuration"]["sha256"], hash);
            assert_eq!(value["convenience"]["generated"]["configuration"], true);
            assert_eq!(value["graph"]["path"], Value::Null);
            let nodes = value["graph"]["filtered"]["nodes"].as_array().unwrap();
            let ids: Vec<_> = nodes
                .iter()
                .map(|node| node["id"].as_str().unwrap())
                .collect();
            assert_eq!(ids, ["A", "B", "seed"]);
            assert_eq!(nodes[0]["boundary"], false);
            assert_eq!(nodes[1]["boundary"], false);
            assert_eq!(nodes[2]["boundary"], true);
            assert_eq!(value["graph"]["filtered"]["hidden_nodes"], 1);
            verify_receipts(&directory, &value);
            let identity = (hash, value["convenience"]["request_id"].clone());
            if let Some((previous_hash, previous_request)) = previous_identity {
                assert_ne!(identity.0, previous_hash);
                assert_ne!(identity.1, previous_request);
            }
            previous_identity = Some(identity);
        }
    }

    #[test]
    fn selection_count_boundary_is_not_bypassed_by_repeated_occurrences() {
        let directory = Directory::new();
        directory.write("input.json", &serde_json::to_vec(&graph()).unwrap());
        let count = Limits::bounded().dag_nodes as usize;
        let mut flags: Vec<_> = (0..count).flat_map(|_| ["--select", "A"]).collect();
        let value = success(&directory.run(&flags));
        assert_eq!(
            value["convenience"]["configuration"]["selected"],
            json!(vec!["A"; count])
        );
        verify_receipts(&directory, &value);
        let previous = snapshot(&directory);
        flags.extend(["--select", "A"]);
        let rejected = directory.run(&flags);
        assert!(!rejected.status.success());
        assert_eq!(report(&rejected)["installation"], "not_attempted");
        assert_eq!(snapshot(&directory), previous);
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
    }

    #[test]
    fn invalid_graph_config_selection_and_input_preserve_the_complete_previous_generation() {
        let directory = Directory::new();
        let valid = graph();
        directory.write("input.json", &serde_json::to_vec(&valid).unwrap());
        success(&directory.run(&[]));
        let previous = snapshot(&directory);
        let mut cyclic = valid.clone();
        let mut back = cyclic["edges"][0].clone();
        back["id"] = json!("back");
        back["from"] = json!("C");
        back["to"] = json!("seed");
        back["transformation"]["id"] = json!("back-transform");
        cyclic["edges"].as_array_mut().unwrap().push(back);
        let mut wrong_occurrence = valid.clone();
        wrong_occurrence["edges"][1]["evidence"][0]["inputs"][1]["occurrence"] = json!("A");
        for input in [
            serde_json::to_vec(&cyclic).unwrap(),
            serde_json::to_vec(&wrong_occurrence).unwrap(),
            b"{\"format\":\"regen.graph/1\",\"format\":\"regen.graph/1\"}".to_vec(),
            b"not JSON".to_vec(),
        ] {
            directory.write("input.json", &input);
            let output = directory.run(&[]);
            assert!(!output.status.success());
            assert_eq!(report(&output)["installation"], "not_attempted");
            assert_eq!(snapshot(&directory), previous);
        }
        directory.write("input.json", &serde_json::to_vec(&valid).unwrap());
        for extra in [
            vec!["--select", "absent"],
            vec!["--select", "A", "--select", "absent"],
            vec!["--select", "absent", "--select", "B"],
            vec!["--select", "A", "--select", ""],
            vec!["--select", "bad id", "--select", "B"],
            vec!["--config", "config.json", "--select", "A", "--select", "B"],
            vec!["--config", "config.json"],
            vec!["--from", "absent", "--to", "C", "--max-hops", "1"],
        ] {
            directory.write(
                "config.json",
                br#"{"format":"regen.graph-config/1","bounds":{},"selected":[],"path":null}"#,
            );
            let output = directory.run(&extra);
            assert!(!output.status.success());
            assert_eq!(report(&output)["installation"], "not_attempted");
            assert_eq!(snapshot(&directory), previous);
        }
        // Duplicate configuration keys are rejected before serde can collapse them.
        directory.write(
            "config.json",
            br#"{"format":"regen.graph-config/1","format":"regen.graph-config/1"}"#,
        );
        assert_eq!(
            directory.run(&["--config", "config.json"]).status.code(),
            Some(2)
        );
        assert_eq!(snapshot(&directory), previous);
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
    }

    #[test]
    fn explicit_root_and_source_overlap_never_clobber_captured_controls() {
        let directory = Directory::new();
        let input = serde_json::to_vec(&graph()).unwrap();
        directory.write("input.json", &input);
        let output = Command::new(env!("CARGO_BIN_EXE_regen"))
            .args(["graph", "--root"])
            .arg(&directory.0)
            .args(["--input", "input.json", "--output", "out", "--json"])
            .output()
            .unwrap();
        verify_receipts(&directory, &success(&output));
        for (input_path, config_path) in [
            ("out/input.json", None),
            ("input.json", Some("out/config.json")),
        ] {
            directory.write(input_path, &input);
            let before = snapshot(&directory);
            let mut command = Command::new(env!("CARGO_BIN_EXE_regen"));
            command
                .current_dir(&directory.0)
                .args(["graph", "--input", input_path, "--output", "out", "--json"]);
            if let Some(path) = config_path {
                command.args(["--config", path]);
            }
            let refused = command.output().unwrap();
            assert_eq!(refused.status.code(), Some(2));
            assert_eq!(report(&refused)["installation"], "not_attempted");
            assert_eq!(snapshot(&directory), before);
        }
    }

    #[test]
    fn capacity_is_selected_and_stated_and_a_packet_sized_graph_draws_as_one_page() {
        // About the size of a 576-occurrence packet lineage: a page above 2 MB,
        // drawn under the default capacity.
        let directory = Directory::new();
        directory.write(
            "input.json",
            &serde_json::to_vec(&fixture::engine(576, 674, 200).unwrap()).unwrap(),
        );
        let bounded = success(&directory.run(&[]));
        assert_eq!(
            bounded["convenience"]["capacity"],
            "regen.site-capacity.bounded/2"
        );
        assert!(
            fs::metadata(directory.0.join("out/index.html"))
                .unwrap()
                .len()
                > 2_000_000
        );
        verify_receipts(&directory, &bounded);
        let large = success(&directory.run(&["--capacity", "large"]));
        assert_eq!(
            large["convenience"]["capacity"],
            "regen.site-capacity.large/2"
        );
        assert_ne!(
            large["convenience"]["request_id"],
            bounded["convenience"]["request_id"]
        );
        verify_receipts(&directory, &large);
        let before = snapshot(&directory);
        let refused = directory.run(&["--capacity", "huge"]);
        assert_eq!(refused.status.code(), Some(2));
        assert_eq!(snapshot(&directory), before);
    }

    #[test]
    fn an_input_above_the_bounded_product_bound_is_refused_naming_large() {
        // Two occurrences and 7,100 text-minimal edges: about 4.4 MB of JSON,
        // above the 4 MiB the bounded capacity holds a product.
        let binding = json!({"id":"o","version":"1.0.0","sha256":"0".repeat(64)});
        let constraint = json!({"availability":"unknown","binding":null,"detail":""});
        let transformation = json!({"id":"t","operation":binding,"profile":binding,"resources":[],"declared_losses":[],
            "inverse":constraint,"comparator":constraint,"qualification":constraint});
        let node = |id: &str| json!({"id":id,"label":"","availability":"available","subject":{"kind":"capability","profile":binding}});
        let edges: Vec<Value> = (0..7100)
            .map(|index| json!({"id":format!("e{index}"),"relation":"derivation","from":"a","from_port":"p","to":"b","to_port":"q",
                "prerequisites":[],"transformation":transformation,"evidence":[]}))
            .collect();
        let input = serde_json::to_vec(
            &json!({"format":"regen.graph/1","id":"g","title":"t","layer":"capability",
            "nodes":[node("a"), node("b")],"edges":edges}),
        )
        .unwrap();
        assert!(input.len() > 4 * 1024 * 1024);
        let directory = Directory::new();
        directory.write("input.json", &input);
        let refused = directory.run(&[]);
        assert_eq!(refused.status.code(), Some(5));
        let stdout = String::from_utf8_lossy(&refused.stdout);
        assert!(
            stdout.contains("graph input above 4194304 bytes")
                && stdout.contains("--capacity large"),
            "{stdout}"
        );
        assert!(!directory.0.join("out").exists());
    }

    #[test]
    fn a_drawing_beyond_the_default_capacity_is_refused_naming_large_which_draws_it()
    -> regen_core::Result<()> {
        let directory = Directory::new();
        directory.write(
            "input.json",
            &fixture::bytes(&fixture::engine(1350, 1550, 55)?)?,
        );
        let refused = directory.run(&[]);
        assert_eq!(refused.status.code(), Some(5));
        let stdout = String::from_utf8_lossy(&refused.stdout);
        assert!(
            stdout.contains("graph drawing admission") && stdout.contains("--capacity large"),
            "{stdout}"
        );
        assert!(!directory.0.join("out").exists());
        let large = success(&directory.run(&["--capacity", "large"]));
        assert!(
            fs::metadata(directory.0.join("out/index.html"))
                .unwrap()
                .len()
                > 4 * 1024 * 1024
        );
        verify_receipts(&directory, &large);
        Ok(())
    }
}
