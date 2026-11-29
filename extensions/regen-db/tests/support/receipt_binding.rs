// SPDX-License-Identifier: Apache-2.0
//! Real native admission over existing explicitly synthetic finite package
//! fixtures. These tests do not assert a capture, comparison or native authority.
use super::{
    Fixture, bind, canonical, config, fixture, ordinal_fixture, row_ordinal_fixture, set_config,
};
use regen_core::{ArtifactStorage, BorrowedReader, NeverCancel};
use serde_json::{Value, json};

fn inspect(
    fixture: Fixture,
    supplied_policy_digest: Option<&str>,
    change_plan: impl FnOnce(&mut Value),
) -> regen_core::Result<String> {
    let host = regen_core::contracts::Limits::bounded();
    let configuration = config(&fixture);
    let action = configuration["action"].as_str().unwrap();
    let input_ids: Vec<_> = if configuration.get("input_layout").is_some() {
        fixture
            .0
            .iter()
            .filter(|a| a.id().starts_with("codec-"))
            .map(|a| a.id())
            .collect()
    } else {
        fixture.0[..4].iter().map(|a| a.id()).collect()
    };
    let sources: Vec<_> = fixture
        .0
        .iter()
        .filter(|a| input_ids.contains(&a.id()))
        .collect();
    let policy = fixture.0.iter().find(|a| a.id() == "policy").unwrap();
    let binding = regen_core::BindingStorage::new(
        "regen.db.codec-policy/1",
        "1.0.0",
        supplied_policy_digest.unwrap_or(policy.digest()),
    )?;
    let configuration_ref = fixture.0.iter().find(|a| a.id() == "config").unwrap();
    let profile = bind(regen_db::PG, regen_db::provider::PROFILES_BYTES);
    let resources: Vec<_> = fixture.0.iter().filter(|a| !input_ids.contains(&a.id())).map(|a|
        json!({"logical_id":a.id(),"artifact":a,"kind":if a.role()=="schema" {"schema"} else {"data"},"base":null})).collect();
    let mut outputs = Vec::<Value>::new();
    for declaration in configuration["outputs"].as_array().unwrap() {
        let role = declaration["role"].as_str().unwrap();
        if let Some(entry) = outputs.iter_mut().find(|entry| entry["role"] == role) {
            entry["minimum"] = json!(entry["minimum"].as_u64().unwrap() + 1);
            entry["maximum"] = entry["minimum"].clone();
        } else {
            outputs.push(json!({"role":role,"kind":declaration["kind"],"minimum":1,"maximum":1,
                "media_profiles":[{"media_type":declaration["media_type"],"profile":declaration["profile"]}]}));
        }
    }
    let mut plan = json!({"format":"regen.build-plan/1","inputs":sources,"nodes":[{
        "id":"forward","kind":"adapter","operation":{
            "implementation":{"adapter_id":"synthetic-db-test","version":"1.0.0",
                "package_sha256":regen_core::sha256(b"synthetic test identity, not execution"),
                "descriptor_sha256":regen_core::sha256(b"synthetic descriptor identity"),
                "runtime_closure":{"sha256":regen_core::sha256(b"synthetic runtime"),"bytes":17}},
            "operation":if action=="decode" {"parse"} else {"serialize"},"profile":profile,
            "config":{"artifact":configuration_ref,"schema":bind("regen.db.config/1",regen_db::provider::CONFIG_SCHEMA_BYTES)}},
        "inputs":sources.iter().map(|a|json!({"role":a.role(),"artifact_id":a.id()})).collect::<Vec<_>>(),
        "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},
        "outputs":outputs,"depends_on":[]}],"destinations":[],"limits":host});
    change_plan(&mut plan);
    let provisional = canonical(&plan);
    let document = regen_formats::json::Document::parse(&provisional, &host)?;
    let closure = regen_build::wire::with_plan(&document, |plan| {
        regen_build::resource_closure_sha256(plan.nodes[0].resources)
    })?;
    plan["nodes"][0]["resources"]["closure_sha256"] = json!(closure);
    let bytes = canonical(&plan);
    let document = regen_formats::json::Document::parse(&bytes, &host)?;
    let mut reader = BorrowedReader::default();
    for (artifact, bytes) in fixture.0.iter().zip(&fixture.1) {
        reader.insert(artifact, bytes)?;
    }
    let budget = regen_db::Budget::new(regen_db::Limits::default(), &NeverCancel)?;
    regen_build::wire::with_plan(&document, |plan| {
        binding.with_view(|policy| {
            regen_db::provider::validate_receipt_binding(plan, policy, &reader, &budget)
                .map(|actual| actual.id.0.to_owned())
        })
    })
}

#[test]
fn supplied_receipt_binds_real_native_sealed_and_ordinal_package_paths_without_execution() {
    for action in ["encode", "decode"] {
        assert_eq!(
            inspect(fixture(false, action), None, |_| {}).unwrap(),
            "policy"
        );
    }
    assert_eq!(inspect(ordinal_fixture(), None, |_| {}).unwrap(), "policy");
    assert_eq!(
        inspect(row_ordinal_fixture(), None, |_| {}).unwrap(),
        "policy"
    );
}
#[test]
fn unused_identical_policy_does_not_replace_exact_native_selected_occurrence() {
    let mut data = fixture(false, "encode");
    let index = data.0.iter().position(|a| a.id() == "policy").unwrap();
    let alias = data.0[index]
        .with_view(|a| {
            ArtifactStorage::from_view(&regen_core::contracts::ArtifactRef {
                id: &regen_core::contracts::Id("aaa-unused-policy"),
                ..*a
            })
        })
        .unwrap();
    data.0.push(alias);
    data.1.push(data.1[index].clone());
    assert_eq!(inspect(data, None, |_| {}).unwrap(), "policy");
}
#[test]
fn schema_valid_extra_policy_wrong_original_snapshot_and_native_closure_tampering_fail() {
    assert!(inspect(fixture(false, "encode"), Some(&"0".repeat(64)), |_| {}).is_err());
    assert!(inspect(fixture(true, "encode"), None, |_| {}).is_err());
    assert!(
        inspect(fixture(false, "encode"), None, |plan| {
            plan["nodes"][0]["operation"]["config"]["schema"]["sha256"] = json!("0".repeat(64));
        })
        .is_err()
    );
    assert!(
        inspect(fixture(false, "encode"), None, |plan| {
            plan["nodes"][0]["operation"]["operation"] = json!("transform");
        })
        .is_err()
    );
    let mut data = fixture(false, "encode");
    let mut cfg = config(&data);
    cfg["codec_policy"] = json!("unused-policy");
    set_config(&mut data, cfg);
    assert!(inspect(data, None, |_| {}).is_err());
}
#[test]
fn ordinal_receipt_rejects_reordered_original_aliases_without_reconstruction() {
    assert!(
        inspect(ordinal_fixture(), None, |plan| {
            plan["nodes"][0]["inputs"]
                .as_array_mut()
                .unwrap()
                .swap(0, 1);
        })
        .is_err()
    );
}
