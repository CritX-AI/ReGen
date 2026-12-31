// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "foundation")]
#![expect(
    clippy::indexing_slicing,
    reason = "J-TEST: direct field assertions on the fixed JSON witnesses"
)]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{Context, Profile as P, conversion_mode, provider::convert_plain, serialize};
use serde_json::{Value, json};
type Test = Result<(), Box<dyn std::error::Error>>;
const PANEL: &str = include_str!("fixtures/foundation.jsonl");

fn convert(a: P, b: P, raw: &[u8]) -> regen_core::Result<Vec<u8>> {
    convert_plain(
        conversion_mode(a, b).unwrap_or("same-profile"),
        a,
        b,
        raw,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
        false,
    )
}
fn read(format: &str) -> Result<Value, Box<dyn std::error::Error>> {
    for line in PANEL.lines() {
        let v: Value = serde_json::from_str(line)?;
        if v["format"] == format {
            return Ok(v);
        }
    }
    Err(format!("missing {format}").into())
}
fn refuses(v: &Value) {
    assert!(
        convert(P::CritxRecord, P::CritxRecord, v.to_string().as_bytes()).is_err(),
        "{v}"
    );
}
fn rejects_changes(original: &Value, changes: &[(&str, Value)]) -> Test {
    for (pointer, value) in changes {
        let mut candidate = original.clone();
        *candidate.pointer_mut(pointer).ok_or("missing field")? = value.clone();
        refuses(&candidate);
    }
    Ok(())
}

#[test]
fn verification_recipe_preserves_declared_order_and_optional_recordings() -> Test {
    let recipe = read("critx.verification-recipe/1")?;
    let raw = serde_json::to_vec(&recipe)?;
    let plan = convert(P::Json, P::CritxPlan, &raw)?;
    assert_eq!(plan, raw);
    let policy: Value = serde_json::from_slice(&convert(P::CritxPlan, P::CertPolicy, &plan)?)?;
    assert_eq!(policy["criteria"][0]["id"], "cppcheck");
    assert_eq!(policy["criteria"][1]["id"], "cbmc");
    assert_eq!(policy["criteria"][1]["path"], "out/cbmc.json");
    assert_eq!(policy["criteria"][6]["path"], "out/proof.json");
    let inv: Value = serde_json::from_slice(&convert(P::CritxRecord, P::CritxInventory, &plan)?)?;
    let steps = &recipe["steps"];
    assert_eq!(
        inv["entries"],
        json!([
            steps[6]["inputs"][0],
            steps[4]["inputs"][0],
            steps[0]["inputs"][0],
            steps[2]["outputs"][0]["recorded"],
            steps[2]["inputs"][0]
        ])
    );
    let mut bad = recipe.clone();
    bad["steps"][0]["tool"]["unknown"] = json!(false);
    refuses(&bad);
    rejects_changes(
        &recipe,
        &[
            ("/revision", json!(0)),
            ("/steps", json!([])),
            ("/steps/0/id", json!("")),
            ("/steps/1/id", json!("cppcheck")),
            ("/steps/0/pillar", json!("execute")),
            ("/steps/0/language", json!("python")),
            ("/steps/1/strength", json!("V3")),
            ("/steps/0/tool/env_allowlist", json!(["TZ", "LANG"])),
            ("/steps/0/tool/env_allowlist", json!(["lower"])),
            ("/steps/0/tool/executable", json!("../x")),
            ("/steps/0/tool/timeout_seconds", json!(0)),
            ("/steps/0/tool/driver", json!("custom-pinned")),
            ("/steps/1/inputs/0/byte_len", json!(0)),
            (
                "/steps/1/inputs/0/sha256",
                recipe["inventory"]["sha256"].clone(),
            ),
            (
                "/steps/6/inputs",
                json!([steps[6]["inputs"][1], steps[6]["inputs"][0]]),
            ),
            ("/steps/6/outputs/1/role", json!("proof_receipt")),
            ("/steps/6/outputs/1/output_relpath", json!("out/proof.json")),
            ("/steps/6/outputs/1/output_relpath", json!("out/NUL.txt")),
            ("/steps/2/outputs/0/recorded/key", json!("inventory.json")),
            ("/steps/0/inputs/0/key", json!("inventory.json")),
            ("/authority/executed", json!(true)),
            ("/authority/certified", json!(true)),
        ],
    )
}

#[cfg(feature = "csv")]
#[test]
fn table_recipe_binds_original_without_reordering() -> Test {
    let csv = b"id,pillar,language,strength\nz,test,c,V1\na,model_check,rust,V4\n";
    let plan = convert(P::Csv, P::CritxPlan, csv)?;
    let recipe: Value = serde_json::from_slice(&plan)?;
    assert_eq!(recipe["steps"][0]["id"], "z");
    assert_eq!(
        recipe["steps"][0]["inputs"][0]["sha256"],
        regen_core::sha256(csv)
    );
    let inv = convert(P::CritxRecord, P::CritxInventory, &plan)?;
    assert_eq!(recipe["inventory"]["sha256"], regen_core::sha256(&inv));
    Ok(())
}

#[test]
fn foundation_records() -> Test {
    let mut formats = std::collections::BTreeSet::new();
    for line in PANEL.lines() {
        let b = line.as_bytes();
        let v: Value = serde_json::from_str(line)?;
        let name = v["format"].as_str().ok_or("format")?;
        assert!(formats.insert(name.to_owned()));
        let specific = match name {
            "critx.inventory/1" => P::CritxInventory,
            "critx-wire.packet/1" => P::CritxPacket,
            "critx.plan/1" | "critx.verification-recipe/1" => P::CritxPlan,
            "critx.add-bundle/1" => P::CritxAddBundle,
            "critx-wire.attestation/1"
            | "critx-wire.derivation/1"
            | "critx-wire.disclosure/1"
            | "critx-wire.openings/1" => P::CritxBinder,
            _ => P::CritxRecord,
        };
        if specific == P::CritxBinder {
            assert_eq!(convert(P::Json, P::CritxPacket, b)?, b);
            assert_eq!(convert(P::CritxPacket, P::CritxRecord, b)?, b);
            assert_eq!(convert(P::CritxRecord, P::CritxPacket, b)?, b);
            assert!(convert(P::CritxPacket, P::CritxInventory, b).is_err());
        }
        for profile in [specific, P::CritxRecord] {
            assert_eq!(
                serialize(profile, b, &Limits::bounded(), &NeverCancel, true)?,
                b,
                "{name}"
            );
            assert_eq!(convert(profile, P::CritxRecord, b)?, b);
            assert_eq!(convert(P::CritxRecord, profile, b)?, b);
            for via in [P::Json, P::Yaml, P::Toml]
                .into_iter()
                .filter(|p| p.available())
            {
                let forward = convert(profile, via, b);
                if via == P::Toml && name == "critx-proof-receipt/1" {
                    assert_eq!(forward.err().map(|e| e.code), Some("json_toml_null"));
                } else {
                    assert_eq!(convert(via, profile, &forward?)?, b, "{name} {via:?}");
                }
            }
        }
        let mut bad = v;
        bad["undeclared"] = json!(true);
        refuses(&bad);
    }
    assert_eq!(formats.len(), 24);
    Ok(())
}
#[test]
fn binding_projections_and_withheld_refusal() -> Test {
    for (name, key) in [
        ("critx.run/1", "inputs"),
        ("critx.review/1", "profile.json"),
        ("critx.decision/1", "snapshot"),
    ] {
        let doc = read(name)?.to_string();
        let exported = convert(P::CritxRecord, P::CritxInventory, doc.as_bytes())?;
        assert!(std::str::from_utf8(&exported)?.contains(key));
    }
    let original = read("critx.inventory/1")?.to_string();
    for via in [P::Csv, P::Jsonl, P::CritxPacket]
        .into_iter()
        .filter(|p| p.available())
    {
        let forward = convert(P::CritxInventory, via, original.as_bytes())?;
        assert_eq!(
            convert(via, P::CritxInventory, &forward)?,
            original.as_bytes()
        );
    }
    let add = read("critx.add-bundle/1")?.to_string();
    let inv: Value = serde_json::from_slice(&convert(
        P::CritxAddBundle,
        P::CritxInventory,
        add.as_bytes(),
    )?)?;
    assert_eq!(inv["entries"].as_array().ok_or("entries")?.len(), 3);
    assert_eq!(inv["entries"][0]["key"], "case");
    let packet = convert(P::CritxAddBundle, P::CritxPacket, add.as_bytes())?;
    assert_eq!(
        packet,
        convert(P::CritxRecord, P::CritxPacket, add.as_bytes())?
    );
    assert_eq!(
        convert(P::CritxPacket, P::CritxInventory, &packet)?,
        inv.to_string().as_bytes()
    );
    assert!(convert(P::CritxRecord, P::CritxInventory, &packet).is_err());
    let mut p = read("critx-wire.packet/1")?;
    let mut second = p["occurrences"][0].clone();
    second["id"] = json!("second");
    p["occurrences"]
        .as_array_mut()
        .ok_or("occurrences")?
        .push(second);
    refuses(&p);
    p["occurrences"].as_array_mut().ok_or("occurrences")?.pop();
    let row = p["occurrences"][0].as_object_mut().ok_or("occurrence")?;
    row.shift_remove("bytes");
    let hash = row.shift_remove("sha256").ok_or("sha256")?;
    row.insert("disclosure".into(), json!("internal"));
    row.insert("withheld".into(), json!({"class":"internal"}));
    refuses(&p);
    p["occurrences"][0]["withheld"]["commitment"] = hash;
    let private = convert(P::CritxPacket, P::CritxPacket, p.to_string().as_bytes())?;
    assert!(convert(P::CritxPacket, P::CritxInventory, &private).is_err());
    Ok(())
}
#[test]
fn invalid_local_contracts() -> Test {
    let mut inv = read("critx.inventory/1")?;
    inv["entries"].as_array_mut().ok_or("entries")?.reverse();
    refuses(&inv);
    for key in [
        "../x",
        "a//b",
        "C:/file",
        "DOC/README",
        "doc/readme/sub",
        "Doc/x",
    ] {
        let mut v = read("critx.inventory/1")?;
        v["entries"][1]["key"] = json!(key);
        refuses(&v);
    }
    for source in [
        r#"{"format":"critx.inventory/1","entries":[],"\u0065ntries":[]}"#,
        r#"{"format":"critx.plan/0"}"#,
    ] {
        assert!(convert(P::Json, P::CritxRecord, source.as_bytes()).is_err());
    }
    for (name, pointer, value) in [
        (
            "critx.add-bundle/1",
            "/authority_boundary/release_authorized",
            json!(true),
        ),
        ("critx.add-bundle/1", "/revision", json!(1.0)),
        ("critx.add-bundle/1", "/policy_version", json!("1.3.0-rc.1")),
        (
            "critx.add-bundle/1",
            "/trace_summary/unresolved_challenges",
            json!(1),
        ),
        ("critx.add-bundle/1", "/gates/0/status", json!("deferred")),
        (
            "critx.add-bundle/1",
            "/gates/0/evidence/0/byte_len",
            json!(3),
        ),
        ("critx.plan/1", "/revision", json!(0)),
        ("critx.plan/1", "/revision", json!(1.0)),
        ("critx-wire.attestation/1", "/result", json!("approve")),
        (
            "critx-wire.attestation/1",
            "/not_before",
            json!("2023-02-29T00:00:00Z"),
        ),
        ("critx.review/1", "/profile/format", json!("critx.plan/1")),
    ] {
        let mut v = read(name)?;
        *v.pointer_mut(pointer).ok_or("path")? = value;
        refuses(&v);
    }
    Ok(())
}

#[test]
fn target_and_instrumentation_records_bind_artifacts() -> Test {
    let measurement = read("critx.target-measurement/1")?;
    let paired = read("critx.instrumentation-equivalence/1")?;
    for (item, expected) in [
        (
            &measurement,
            json!([
                measurement["provenance"]["artifact"],
                measurement["samples"]["source"],
                measurement["provenance"]["stimulus"]
            ]),
        ),
        (
            &paired,
            json!([
                paired["instrumented_artifact"],
                paired["uninstrumented_artifact"],
                paired["uninstrumented_trace"],
                paired["instrumented_trace"],
                paired["stimulus_corpus"]
            ]),
        ),
    ] {
        let record = serde_json::to_vec(item)?;
        let manifest = convert(P::CritxRecord, P::CritxInventory, &record)?;
        assert_eq!(
            serde_json::from_slice::<Value>(&manifest)?["entries"],
            expected
        );
        assert_eq!(
            manifest,
            convert(
                P::CritxPacket,
                P::CritxInventory,
                &convert(P::CritxRecord, P::CritxPacket, &record)?
            )?
        );
    }
    let mut no_bound = measurement.clone();
    let channel = no_bound["channels"][0].as_object_mut().ok_or("channel")?;
    channel.shift_remove("min_value");
    channel.shift_remove("max_value");
    refuses(&no_bound);
    rejects_changes(
        &measurement,
        &[
            ("/samples/sequence_column", json!("timestamp_us")),
            ("/samples/stream_format", json!("xml")),
            ("/channels/0/column", json!("seq")),
            ("/channels/0/min_value", json!(1251)),
            ("/channels/0/unit", json!(" ")),
            ("/channels/0/min_samples", json!(0)),
            (
                "/channels",
                json!([measurement["channels"][0], measurement["channels"][0]]),
            ),
            ("/provenance/stimulus/key", json!("images/regulator.bin")),
            ("/authority/target_qualified", json!(true)),
        ],
    )?;
    rejects_changes(
        &paired,
        &[
            (
                "/instrumented_artifact/sha256",
                paired["uninstrumented_artifact"]["sha256"].clone(),
            ),
            (
                "/instrumented_artifact",
                paired["uninstrumented_artifact"].clone(),
            ),
            (
                "/instrumented_trace",
                paired["uninstrumented_trace"].clone(),
            ),
            ("/isolation/shared_mutable_control_state", json!(true)),
            ("/timing_budget/deadline_us", json!(0)),
            ("/stimulus_corpus/key", json!("inventory.json")),
            ("/authority/target_wcet_established", json!(true)),
        ],
    )
}

// Canonical Foundation 0.4.0 Protocol handoff records.
const BUNDLE: &[u8] = include_bytes!("fixtures/add-bundle.json");
const GRAPH: &[u8] = include_bytes!("fixtures/repo-graph.json");
const OVERLAY: &[u8] = include_bytes!("fixtures/repo-graph-overlay.json");
const BRIEF: &[u8] = include_bytes!("fixtures/repo-brief.json");

#[test]
fn repository_handoff_is_closed_bounded_and_non_authorizing() -> Test {
    for raw in [BUNDLE, GRAPH, OVERLAY, BRIEF] {
        assert_eq!(convert(P::Json, P::CritxRecord, raw)?, raw);
        let mut v: Value = serde_json::from_slice(raw)?;
        rejects_changes(
            &v,
            &[
                ("/authority_boundary/release_authorized", json!(true)),
                ("/authority_boundary/domain_acceptance", json!(true)),
            ],
        )?;
        v["unknown"] = json!(false);
        refuses(&v);
    }
    let mut padded = BRIEF.to_vec();
    padded.resize(8192, b' ');
    assert_eq!(convert(P::CritxRecord, P::Json, &padded)?, BRIEF);
    padded.push(b' ');
    assert!(convert(P::CritxRecord, P::Json, &padded).is_err());
    let brief = serde_json::from_slice(BRIEF)?;
    rejects_changes(
        &brief,
        &[
            ("/build/offline", json!(false)),
            ("/build/locked", json!(false)),
            ("/missing", json!(["gaps"])),
            ("/assurance/resolved", json!(["issue"])),
            ("/assurance/notes/0/status", json!("stale")),
            ("/git_tree", json!("f".repeat(48))),
            ("/checks/0/command", json!("é".repeat(81))),
            ("/omitted", json!([{"section":"packages","count":0}])),
        ],
    )?;
    let mut bad = brief;
    bad["build"]
        .as_object_mut()
        .ok_or("build")?
        .shift_remove("seconds");
    refuses(&bad);
    let negative = std::str::from_utf8(BRIEF)?.replace("\"imports\":0", "\"imports\":-0");
    assert!(convert(P::CritxRecord, P::Json, negative.as_bytes()).is_err());
    Ok(())
}

#[test]
fn graph_endpoints_order_and_byte_identity() -> Test {
    let graph: Value = serde_json::from_slice(GRAPH)?;
    rejects_changes(
        &graph,
        &[
            ("/nodes/0/id", json!("zzz")),
            ("/nodes/1/id", json!("module")),
            ("/nodes/0/line", json!(0)),
            ("/nodes/0/source", Value::Null),
            ("/nodes/1/source/key", json!("src/lib.rs")),
            ("/nodes/0/source/key", json!("a".repeat(129))),
            (
                "/nodes/0/symbols",
                json!([{"name":"b","kind":"fn","line":2},{"name":"a","kind":"fn","line":1}]),
            ),
            ("/nodes/0/package", json!("req")),
            ("/edges/0/to", json!("pkg")),
            ("/edges/1/from", json!("test")),
            ("/edges/2/to", json!("unknown")),
            ("/edges/0/kind", json!("reads_input")),
            ("/edges/0/kind", json!("declared_link")),
            ("/inputs/0/site_id", json!("req")),
            ("/inputs/0/target_id", json!("pkg")),
            ("/targets", json!([])),
            ("/targets/0/entry", json!("test")),
            ("/targets/0/features", json!(["review", "review"])),
            (
                "/unresolved",
                json!([{"reason":"missing","source_id":"req"}]),
            ),
        ],
    )?;
    let mut overlay: Value = serde_json::from_slice(OVERLAY)?;
    rejects_changes(
        &overlay,
        &[
            ("/annotations/0/id", json!("group")),
            ("/annotations/0/citations/0/byte_len", json!(16385)),
            ("/annotations/0/citations/0/byte_offset", json!(u64::MAX)),
            ("/subsystems/0/members", json!(["group"])),
            ("/subsystems/0/members", json!(["test", "module"])),
            ("/links/0/relation", json!("verifies_requirement")),
        ],
    )?;
    let mut repeated = overlay["annotations"][0].clone();
    repeated["id"] = json!("note2");
    overlay["annotations"]
        .as_array_mut()
        .ok_or("annotations")?
        .push(repeated);
    refuses(&overlay);
    Ok(())
}

#[test]
fn bundle_versions_do_not_mix() -> Test {
    let mut legacy = read("critx.add-bundle/1")?;
    let mut current: Value = serde_json::from_slice(BUNDLE)?;
    assert_eq!(convert(P::CritxAddBundle, P::CritxRecord, BUNDLE)?, BUNDLE);
    rejects_changes(
        &current,
        &[
            ("/repo_graph/format", json!("critx.repo-graph/1")),
            ("/trace_summary/stale_overlay_notes", json!(1)),
            ("/trace_summary/implemented_count", json!(0)),
            ("/gates/0/evidence/0/byte_len", json!(9)),
        ],
    )?;
    let binding = |format: &str| json!({"key":"overlay","format":format,"sha256":regen_core::sha256(OVERLAY),"byte_len":OVERLAY.len()});
    current["repo_graph_overlay"] = binding("critx.repo-graph-overlay/1");
    legacy["repo_graph_forge"] = binding("critx.repo-graph-forge/1");
    for (v, field, other) in [
        (&current, "repo_graph_forge", "stale_forged_notes"),
        (&legacy, "repo_graph_overlay", "stale_overlay_notes"),
    ] {
        convert(P::CritxAddBundle, P::Json, &serde_json::to_vec(v)?)?;
        let mut mixed = v.clone();
        mixed[field] = binding("critx.repo-graph-overlay/1");
        refuses(&mixed);
        let mut mixed = v.clone();
        mixed["trace_summary"][other] = json!(0);
        refuses(&mixed);
    }
    current["repo_graph_overlay"] = binding("critx.repo-graph-forge/1");
    refuses(&current);
    legacy["repo_graph"]["format"] = json!("critx.repo-graph/2");
    refuses(&legacy);
    Ok(())
}

#[test]
fn original_bindings_are_unique_sorted_and_complete() -> Test {
    let graph: Value = serde_json::from_slice(GRAPH)?;
    let mut repeated = graph.clone();
    repeated["nodes"][4]["source"] = graph["nodes"][0]["source"].clone();
    let raw = serde_json::to_vec(&repeated)?;
    let inventory: Value =
        serde_json::from_slice(&convert(P::CritxRecord, P::CritxInventory, &raw)?)?;
    assert_eq!(
        inventory["entries"],
        json!([graph["nodes"][1]["source"], graph["nodes"][0]["source"]])
    );
    let mut bundle: Value = serde_json::from_slice(BUNDLE)?;
    let binding = |key: &str, format: &str| json!({"key":key,"format":format,"sha256":regen_core::sha256(OVERLAY),"byte_len":OVERLAY.len()});
    bundle["repo_graph_overlay"] = binding("overlay", "critx.repo-graph-overlay/1");
    bundle["infra_inventory"] = binding("infra", "critx.inventory/1");
    bundle["reviews"] = json!([binding("review", "critx.review/1")]);
    bundle["transformations"] = json!([binding("transform", "regen.trace/1")]);
    let raw = serde_json::to_vec(&bundle)?;
    let inv = convert(P::CritxAddBundle, P::CritxInventory, &raw)?;
    assert_eq!(inv, convert(P::CritxRecord, P::CritxInventory, &raw)?);
    let entries: Value = serde_json::from_slice(&inv)?;
    let keys: Vec<_> = entries["entries"]
        .as_array()
        .ok_or("entries")?
        .iter()
        .map(|b| &b["key"])
        .collect();
    assert_eq!(
        keys,
        [
            "Cargo.toml",
            "assurance-case.json",
            "critx-guidelines.lock",
            "infra",
            "overlay",
            "repo-graph.json",
            "review",
            "src/lib.rs",
            "transform"
        ]
    );
    for format in [P::Csv, P::Jsonl].into_iter().filter(|p| p.available()) {
        assert_eq!(
            convert(P::CritxRecord, format, &raw)?,
            convert(P::CritxInventory, format, &inv)?
        );
        let rows = String::from_utf8(convert(P::CritxRecord, format, BRIEF)?)?;
        for term in [
            "checks.command",
            "cargo test --locked",
            "assurance.notes.status",
            "fresh",
            "authority_boundary.release_authorized",
            "false",
        ] {
            assert!(rows.contains(term), "{term}");
        }
    }
    assert!(convert(P::CritxRecord, P::CritxInventory, BRIEF).is_err());
    Ok(())
}
