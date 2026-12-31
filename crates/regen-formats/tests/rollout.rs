// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "workload")]

use regen_core::sha256;
use regen_formats::rollout::{MAX_INPUT_BYTES, Observations, Proposal, Status};
use serde_json::{Value, json};

const PLAN: &[u8] = include_bytes!("../../../examples/deployment/plan.json");
const OBSERVATIONS: &[u8] = include_bytes!("../../../examples/deployment/observations.json");
type Test = Result<(), Box<dyn std::error::Error>>;

fn propose(input: &Value) -> Result<Proposal, Box<dyn std::error::Error>> {
    Ok(Proposal::parse(&serde_json::to_vec(input)?)?)
}

fn refused(bytes: &[u8], code: &str) -> Test {
    let error = Proposal::parse(bytes)
        .err()
        .ok_or("expected plan refusal")?;
    assert_eq!(error.code, code, "{error}");
    Ok(())
}

fn edge(serial: u64, provider: &Value, consumer: &Value, mode: &str) -> Value {
    json!({"serial":serial,"provider":provider,"consumer":consumer,"mode":mode,"condition":0})
}

#[test]
fn worked_plan_yields_lean_slots_and_separates_checklists_from_evidence() -> Test {
    let proposal = Proposal::parse(PLAN)?;
    let work: Value = serde_json::from_slice(PLAN)?;
    let supplied: Value = serde_json::from_slice(OBSERVATIONS)?;
    let store = json!(["quadlet", 8, 1, 1]);
    let web = json!(["quadlet", 8, 1, 2]);
    let mount = json!(["quadlet", 8, 2, 1]);
    let proposed = proposal.review(Observations::NotSupplied);
    let report = proposed.report;
    assert_eq!(proposed.status, Status::Proposal);
    assert_eq!(report["evidence"], Value::Null);
    assert_eq!(
        report["input"],
        json!({"bytes":PLAN.len(),"sha256":sha256(PLAN)})
    );
    assert_eq!(
        report["slots"],
        json!([{"key":store,"wave":0},{"key":web,"wave":1}])
    );
    assert_eq!(report["strict_dependencies"], json!([work["edges"][0]]));
    assert_eq!(report["membership"], json!([work["edges"][2]]));
    assert_eq!(report["external_providers"], json!([mount]));
    assert_eq!(report["outstanding"], json!([2, 1]));
    assert_eq!(
        report["obligations"],
        json!([
            {"generation":9,"boundary":0,"edge":work["edges"][1]},
            {"generation":9,"boundary":1,"edge":work["edges"][0]},
        ])
    );

    let reversed = serde_json::to_vec(&json!([supplied[1], supplied[0]]))?;
    for bytes in [OBSERVATIONS, &reversed] {
        let checked = proposal.review(Observations::Bytes(bytes));
        assert_eq!(checked.status, Status::Supported);
        assert_eq!(
            checked.report["evidence"],
            json!({"bytes":bytes.len(),"sha256":sha256(bytes)})
        );
        assert_eq!(checked.report["outstanding"], json!([]));
        assert_eq!(checked.report["applied"], false);
    }
    Ok(())
}

#[test]
fn wave_depth_is_a_longest_strict_path_not_input_order_or_membership_depth() -> Test {
    let a = json!(["kubernetes", 1, 1, 1]);
    let b = json!(["kubernetes", 2, 1, 1]);
    let c = json!(["quadlet", 1, 1, 1]);
    let d = json!(["nixos", 1, 1, 1]);
    let unknown = json!(["nixos", 2, 1, 1]);
    let external = json!(["quadlet", 1, 2, 1]);
    let input = json!({"generation":1,"catalog":[a,b,c,d,external],"selected":[d,c,b,a],"edges":[
        edge(0,&a,&d,"order"), edge(1,&b,&c,"ready"), edge(2,&a,&b,"order"),
        edge(3,&c,&d,"resource"), edge(4,&a,&b,"order"), edge(5,&d,&a,"required"),
        edge(6,&a,&d,"required"), edge(7,&unknown,&b,"soft"), edge(8,&external,&a,"order"),
        edge(9,&external,&d,"soft"), edge(10,&b,&a,"soft"),
    ]});
    let report = propose(&input)?.review(Observations::NotSupplied).report;
    assert_eq!(
        report["slots"],
        json!([
            {"key":d,"wave":3}, {"key":c,"wave":2}, {"key":b,"wave":1}, {"key":a,"wave":0}
        ])
    );
    assert_eq!(report["outstanding"], json!([1, 3]));
    assert_eq!(
        report["advisories"],
        json!([
            {"edge":input["edges"][7],"provider":"unresolved"},
            {"edge":input["edges"][9],"provider":"external"},
            {"edge":input["edges"][10],"provider":"selected"},
        ])
    );
    assert_eq!(report["external_providers"], json!([external]));
    assert_eq!(
        report["strict_dependencies"],
        json!([
            input["edges"][0],
            input["edges"][1],
            input["edges"][2],
            input["edges"][3],
            input["edges"][4]
        ])
    );
    Ok(())
}

#[test]
fn closure_checks_distinguish_catalog_membership_and_advisories() -> Test {
    let a = json!(["quadlet", 8, 1, 1]);
    let b = json!(["quadlet", 8, 1, 2]);
    let mut input =
        json!({"generation":1,"catalog":[a,b],"selected":[b],"edges":[edge(0,&a,&b,"order")]});
    let report = propose(&input)?.review(Observations::Bytes(b"[]"));
    assert_eq!(report.status, Status::Supported);
    assert_eq!(report.report["slots"], json!([{"key":b,"wave":0}]));
    input["edges"][0]["mode"] = json!("required");
    refused(&serde_json::to_vec(&input)?, "rollout_required_unselected")?;
    input["edges"][0]["mode"] = json!("resource");
    input["catalog"] = json!([b]);
    refused(&serde_json::to_vec(&input)?, "rollout_provider_unknown")?;
    input["edges"][0]["mode"] = json!("soft");
    input["edges"][0]["consumer"] = a;
    refused(&serde_json::to_vec(&input)?, "rollout_consumer_unselected")?;
    input["selected"] = json!([]);
    refused(&serde_json::to_vec(&input)?, "rollout_selection_empty")?;
    input["catalog"] = json!([b, b]);
    refused(&serde_json::to_vec(&input)?, "rollout_catalog_duplicate")?;
    input["catalog"] = json!([b]);
    input["selected"] = json!([b, b]);
    refused(&serde_json::to_vec(&input)?, "rollout_selection_duplicate")?;
    input["selected"] = json!([b, input["edges"][0]["consumer"]]);
    refused(&serde_json::to_vec(&input)?, "rollout_selection_unknown")?;
    input["catalog"] = input["selected"].clone();
    input["edges"] = json!([input["edges"][0], input["edges"][0]]);
    refused(&serde_json::to_vec(&input)?, "rollout_serial_duplicate")?;
    Ok(())
}

#[test]
fn reports_an_actual_strict_cycle_not_downstream_jobs() -> Test {
    let a = json!(["quadlet", 8, 1, 1]);
    let b = json!(["quadlet", 8, 1, 2]);
    let c = json!(["quadlet", 8, 1, 3]);
    let mut input = json!({"generation":1,"catalog":[a,b,c],"selected":[c,b,a],"edges":[
        edge(0,&a,&b,"order"),edge(1,&b,&a,"ready"),edge(2,&b,&c,"order")
    ]});
    let error = Proposal::parse(&serde_json::to_vec(&input)?)
        .err()
        .ok_or("expected strict cycle")?;
    assert_eq!(error.code, "rollout_strict_cycle");
    assert!(
        error
            .message
            .contains("quadlet/8/1/2 -> quadlet/8/1/1 -> quadlet/8/1/2")
    );
    assert!(!error.message.contains("quadlet/8/1/3"));
    input["edges"] = json!([edge(0, &a, &a, "resource")]);
    refused(&serde_json::to_vec(&input)?, "rollout_strict_cycle")?;
    for mode in ["required", "soft"] {
        input["edges"] = json!([edge(0, &a, &b, mode), edge(1, &b, &a, mode)]);
        assert_eq!(
            propose(&input)?.review(Observations::Bytes(b"[]")).report["slots"],
            json!([
                {"key":c,"wave":0},{"key":b,"wave":0},{"key":a,"wave":0}
            ])
        );
    }
    Ok(())
}

#[test]
fn exact_observation_bag_requires_every_guard_and_rejects_wrong_bindings() -> Test {
    let proposal = Proposal::parse(PLAN)?;
    let rows: Value = serde_json::from_slice(OBSERVATIONS)?;
    let work: Value = serde_json::from_slice(PLAN)?;
    let check = |bag: Value, code: &str, outstanding: Value| -> Test {
        let bytes = serde_json::to_vec(&bag)?;
        let review = proposal.review(Observations::Bytes(&bytes));
        assert_eq!(review.status, Status::Unsupported, "{}", review.report);
        assert_eq!(review.report["diagnostics"][0]["code"], code);
        assert_eq!(review.report["outstanding"], outstanding);
        Ok(())
    };
    check(json!([rows[1]]), "observation_missing", json!([2]))?;
    check(
        json!([rows[0], rows[1], rows[0]]),
        "observation_duplicate",
        json!([2]),
    )?;
    check(
        json!([rows[0],rows[1],{"generation":9,"edge":work["edges"][2],"boundary":1,"passed":true}]),
        "observation_extra",
        json!([]),
    )?;
    for (field, wrong, code) in [
        ("generation", json!(8), "observation_generation"),
        ("boundary", json!(0), "observation_boundary"),
        ("passed", json!(false), "observation_negative"),
    ] {
        let mut wrong_bag = rows.clone();
        wrong_bag[1][field] = wrong;
        check(wrong_bag, code, json!([1]))?;
    }
    for (field, wrong) in [
        ("mode", json!("resource")),
        ("condition", json!(3)),
        ("consumer", work["selected"][0].clone()),
        ("provider", work["selected"][1].clone()),
    ] {
        let mut wrong_bag = rows.clone();
        wrong_bag[1]["edge"][field] = wrong;
        check(wrong_bag, "observation_edge", json!([1]))?;
    }
    let duplicate_fields = str::from_utf8(OBSERVATIONS)?.replacen(
        "\"generation\":9",
        "\"generation\":9,\"generation\":9",
        1,
    );
    let report = proposal.review(Observations::Bytes(duplicate_fields.as_bytes()));
    assert_eq!(report.report["diagnostics"][0]["code"], "observation_json");
    assert_eq!(report.report["outstanding"], json!([2, 1]));
    Ok(())
}

#[test]
fn typed_admission_refuses_duplicate_members_and_alternate_wire_shapes() -> Test {
    let original = str::from_utf8(PLAN)?;
    for malformed in [
        original.replace("\"generation\":9", "\"generation\":9,\"generation\":9"),
        original.replace("\"condition\":41", "\"condition\":41,\"condition\":41"),
        original.replace("\"condition\":41,", ""),
        original.replace("\"condition\":41", "\"condition\":41,\"DO_NOT_ECHO\":\"secret\""),
        original.replace("\"ready\"", "{\"ready\":null}"),
        original.replace("\"ready\"", "\"DO_NOT_ECHO\""),
        original.replace("\"quadlet\"", "{\"quadlet\":null}"),
        original.replace("\"quadlet\"", "\"DO_NOT_ECHO\""),
        original.replace("\"quadlet\",8,1,1", "\"quadlet\",8,1,1,0"),
        original.replace("\"generation\":9", "\"generation\":18446744073709551616"),
        original.replace("\"generation\":9", "\"generation\":-1"),
        original.replace("\"generation\":9", "\"generation\":9.0"),
        "[9,[],[],[]]".to_owned(),
        "{\"catalog\":[],\"selected\":[],\"generation\":9,\"edges\":[[0,[\"quadlet\",8,1,1],[\"quadlet\",8,1,2],\"ready\",0]]}".to_owned(),
        format!("{original}{{}}"),
    ] {
        let error = Proposal::parse(malformed.as_bytes()).err().ok_or("accepted malformed JSON")?;
        assert_eq!(error.code, "rollout_plan_json", "{malformed}");
        assert!(!error.message.contains("DO_NOT_ECHO"));
        assert!(!error.message.contains("secret"));
    }
    let proposal = Proposal::parse(PLAN)?;
    let row: Value = serde_json::from_slice(OBSERVATIONS)?;
    let edge = &row[0]["edge"];
    let positional = serde_json::to_vec(&json!([[9, edge, 0, true], row[1]]))?;
    let input = proposal.review(Observations::Bytes(&positional));
    assert_eq!(input.report["diagnostics"][0]["code"], "observation_json");
    Ok(())
}

#[test]
fn exact_bounds_refuse_before_unbounded_allocation_without_narrowing_graph_analysis() -> Test {
    let mut bytes = PLAN.to_vec();
    bytes.resize(MAX_INPUT_BYTES, b' ');
    let proposal = Proposal::parse(&bytes)?;
    bytes.push(b' ');
    refused(&bytes, "rollout_plan_bytes")?;
    assert_eq!(
        proposal.review(Observations::Bytes(&bytes)).report["diagnostics"][0]["code"],
        "observation_bytes"
    );

    let catalog: Vec<_> = (0..1024)
        .map(|name| json!(["quadlet", 0, 0, name]))
        .collect();
    let selected: Vec<_> = catalog.iter().take(256).cloned().collect();
    let a = json!(["quadlet", 0, 0, 0]);
    let edges: Vec<_> = (0..1024)
        .map(|serial| edge(serial, &a, &a, "soft"))
        .collect();
    let input = json!({"generation":0,"catalog":catalog,"selected":selected,"edges":edges});
    let report = propose(&input)?.review(Observations::NotSupplied).report;
    assert_eq!(
        report["slots"][255],
        json!({"key":["quadlet",0,0,255],"wave":0})
    );
    assert_eq!(report["diagram"], Value::Null);
    assert_eq!(report["diagram_omitted"], "graph_limits");
    for (field, item) in [
        ("catalog", json!(["quadlet", 0, 0, 1024])),
        ("selected", json!(["quadlet", 0, 0, 256])),
        ("edges", edge(1024, &a, &a, "soft")),
    ] {
        let mut oversized = input.clone();
        oversized[field]
            .as_array_mut()
            .ok_or("expected array fixture")?
            .push(item);
        refused(&serde_json::to_vec(&oversized)?, "rollout_plan_json")?;
    }
    let rows: Value = serde_json::from_slice(OBSERVATIONS)?;
    let excessive = serde_json::to_vec(&vec![rows[0].clone(); 1025])?;
    assert_eq!(
        proposal.review(Observations::Bytes(&excessive)).report["diagnostics"][0]["code"],
        "observation_json"
    );
    Ok(())
}

fn first_diagnostic(report: &Value) -> Option<&str> {
    report
        .pointer("/diagnostics/0/code")
        .and_then(Value::as_str)
}

#[test]
fn manifest_observations_pin_bytes_generation_and_service_names() -> Test {
    use regen_formats::rollout::review_manifest;
    let image = format!("example.org/app@sha256:{}", "a".repeat(64));
    let manifest = format!(
        "services:\n  api:\n    image: \"{image}\"\n    depends_on:\n      db:\n        condition: service_healthy\n  db:\n    image: \"{image}\"\n"
    );
    let proposal =
        review_manifest("compose", manifest.as_bytes(), Observations::NotSupplied)?.report;
    let mut rows = proposal.get("obligations").ok_or("obligations")?.clone();
    assert_eq!(rows.as_array().ok_or("obligations")?.len(), 1);
    rows.get_mut(0)
        .and_then(Value::as_object_mut)
        .ok_or("obligation")?
        .insert("passed".to_owned(), json!(true));
    let check = |source: &str, value: &Value| {
        review_manifest(
            "compose",
            source.as_bytes(),
            Observations::Bytes(value.to_string().as_bytes()),
        )
    };
    let legacy = check(&manifest, &rows)?;
    assert_eq!(legacy.status, Status::Supported);
    let verified = |report: &Value| {
        report
            .get("observation_binding_verified")
            .and_then(Value::as_bool)
    };
    assert_eq!(verified(&legacy.report), Some(false));
    assert_eq!(
        legacy
            .report
            .get("observation_binding_scope")
            .ok_or("binding scope")?,
        "edge_rows_only_unpinned"
    );
    let dictionary = proposal.get("key_dictionary").ok_or("key dictionary")?;
    let envelope = json!({"manifest_sha256":sha256(manifest.as_bytes()),"generation":1,
        "key_dictionary":dictionary,"observations":rows});
    let bound = check(&manifest, &envelope)?;
    assert_eq!(bound.status, Status::Supported);
    assert_eq!(verified(&bound.report), Some(true));
    assert_eq!(
        bound
            .report
            .pointer("/evidence/sha256")
            .and_then(Value::as_str)
            .ok_or("evidence digest")?,
        sha256(envelope.to_string().as_bytes())
    );
    for changed in [
        manifest.replace("api:", "app:"),
        manifest.replace(&"a".repeat(64), &"b".repeat(64)),
    ] {
        let stale = check(&changed, &envelope)?;
        assert_eq!(stale.status, Status::Unsupported);
        assert_eq!(verified(&stale.report), Some(false));
        assert_eq!(
            first_diagnostic(&stale.report),
            Some("observation_manifest_sha256_mismatch")
        );
        assert_eq!(stale.report.get("outstanding"), Some(&json!([1])));
    }
    for (key, value, code) in [
        ("generation", json!(2), "observation_generation_mismatch"),
        (
            "key_dictionary",
            json!({}),
            "observation_key_dictionary_mismatch",
        ),
        ("extra", json!(true), "observation_json"),
    ] {
        let mut changed = envelope.clone();
        changed
            .as_object_mut()
            .ok_or("envelope")?
            .insert(key.to_owned(), value);
        let result = check(&manifest, &changed)?;
        assert_eq!(result.status, Status::Unsupported);
        assert_eq!(first_diagnostic(&result.report), Some(code));
    }
    let mut failure = envelope;
    *failure
        .pointer_mut("/observations/0/passed")
        .ok_or("passed")? = json!(false);
    let result = check(&manifest, &failure)?;
    assert_eq!(verified(&result.report), Some(true));
    assert_eq!(result.status, Status::Unsupported);
    assert_eq!(
        first_diagnostic(&result.report),
        Some("observation_negative")
    );
    Ok(())
}
