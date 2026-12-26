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
#[test]
fn verification_recipe_is_ordered_and_declarative() -> Test {
    let recipe = json!({
        "format":"critx.verification-recipe/1", "id":"native", "revision":1,
        "authority":{"executed":false,"authorized":false},
        "steps":[
            {"id":"a","pillar":"test","language":"c","strength":"V1","tool":"ctest"},
            {"id":"b","pillar":"static_analysis","language":"cpp","strength":"V2"},
            {"id":"c","pillar":"model_check","language":"rust","strength":"V3","bounds":{"unwind":6}},
            {"id":"d","pillar":"prover","language":"polyglot","strength":"V5"}
        ]
    });
    let raw = serde_json::to_vec(&recipe)?;
    let checked = convert(P::Json, P::CritxRecord, &raw)?;
    let back = convert(P::CritxRecord, P::Json, &checked)?;
    assert_eq!(serde_json::from_slice::<Value>(&back)?, recipe);
    let plan = convert(P::Json, P::CritxPlan, &raw)?;
    assert_eq!(plan, checked);
    let policy = convert(P::CritxPlan, P::CertPolicy, &plan)?;
    let policy: Value = serde_json::from_slice(&policy)?;
    assert_eq!(policy["criteria"][1]["path"], "b");
    for (pointer, value) in [
        ("/id", json!("  ")),
        ("/revision", json!(0)),
        ("/revision", json!(1.5)),
        ("/steps", json!([])),
        ("/steps/0/id", json!("")),
        ("/steps/1/id", json!("a")),
        ("/steps/1/id", json!("z")),
        ("/steps/0/pillar", json!("execute")),
        ("/steps/0/language", json!("python")),
        ("/steps/0/strength", json!("V6")),
        ("/authority", json!({})),
        ("/authority/executed", json!(true)),
        ("/authority/authorized", json!("false")),
    ] {
        let mut bad = recipe.clone();
        *bad.pointer_mut(pointer).ok_or("recipe field")? = value;
        refuses(&bad);
    }
    let mut bounded = recipe;
    bounded
        .as_object_mut()
        .ok_or("recipe")?
        .shift_remove("authority");
    refuses(&bounded);
    bounded["authority_boundary"] = json!({"domain_acceptance":false,"release_authorized":false});
    convert(
        P::CritxRecord,
        P::CritxRecord,
        &serde_json::to_vec(&bounded)?,
    )?;
    bounded["steps"][0]["authorized"] = json!(true);
    refuses(&bounded);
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
            "critx.plan/1" => P::CritxPlan,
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
    assert_eq!(formats.len(), 21);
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
    let binding = |key| json!({"key":key,"byte_len":3,"sha256":regen_core::sha256(b"abc")});
    for mut item in [
        json!({"format":"critx.target-measurement/1","required":{"cpu":"arm64"},"measured":{"cpu":"arm64"}}),
        json!({"format":"critx.instrumentation-equivalence/1","baseline":binding("baseline"),"instrumented":binding("probe")}),
    ] {
        item["authority_boundary"] = json!({"domain_acceptance":false,"external_authority":false});
        item["id"] = json!("bench");
        item["revision"] = json!(1);
        item["artifacts"] = json!([binding("observations")]);
        let record = convert(P::Json, P::CritxRecord, &serde_json::to_vec(&item)?)?;
        let manifest = convert(P::CritxRecord, P::CritxInventory, &record)?;
        assert!(std::str::from_utf8(&manifest)?.contains("observations"));
        assert_eq!(
            manifest,
            convert(
                P::CritxPacket,
                P::CritxInventory,
                &convert(P::CritxRecord, P::CritxPacket, &record)?
            )?
        );
        item["artifacts"][0]["sha256"] = json!("bad");
        refuses(&item);
        item["artifacts"] = json!([binding("test"), binding("test")]);
        refuses(&item);
        item["artifacts"] = json!([binding("test")]);
        item["authority_boundary"]["external_authority"] = json!(true);
        refuses(&item);
    }
    Ok(())
}
