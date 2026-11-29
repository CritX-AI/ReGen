// SPDX-License-Identifier: Apache-2.0
//! Metadata/continuity regressions, not native provider qualification.
use regen_core::{ArtifactStorage, BindingStorage, NeverCancel};
use regen_host::engine::{
    Binding, Bounds, Intent, Observation, Projection, Receipt, Subscription, SubscriptionRequest,
};
use serde_json::{Value, json};
fn binding(id: &str) -> BindingStorage {
    BindingStorage::new(
        id,
        "1.0.0",
        regen_core::sha256(regen_core::COMMON_SCHEMA_BYTES),
    )
    .unwrap()
}
fn engine() -> Binding {
    Binding {
        descriptor: binding("fixture-engine-descriptor"),
        projection_schema: binding("engine-projection"),
        intent_schema: binding("engine-intent"),
        receipt_schema: binding("engine-receipt"),
        subscription_schema: binding("engine-subscription"),
        implementation: binding("fixture-engine"),
    }
}
fn artifact(id: &str, bytes: &[u8]) -> ArtifactStorage {
    ArtifactStorage::capture(
        id,
        "fixture",
        "application/json",
        binding("fixture-payload"),
        bytes,
    )
    .unwrap()
}
fn document(id: &str) -> Value {
    json!({"artifact":artifact(id,b"{}"),"schema":binding("fixture-document")})
}
fn projection(revision: u64) -> Value {
    json!({"format":"regen.engine-projection/1","engine":engine(),"stream_id":"fixture-stream",
        "epoch":"fixture-epoch","lineage":"fixture-lineage","revision":revision,"run_id":"fixture-run",
        "operation_id":"original-operation","provider_history":"original-provider-history",
        "plan":{"native_plan":artifact("plan",b"{}"),"compiled_mapping":artifact("mapping",b"{}"),
            "registry":artifact("registry",b"{}"),"inputs":[artifact("input",b"{}") ]},
        "payload":document("payload"),"observed_at":"1970-01-01T00:01:40Z",
        "lease":{"boot_id":"fixture-boot","process_generation":"fixture-process","issued_boottime_ns":"100000",
            "duration_ms":10000,"expires_at":"1970-01-01T00:01:50Z",
            "permission_binding":{"sha256":regen_core::sha256(b"fixture-read-binding"),"bytes":20}},
        "queued":0,"running":1,"settling":0,"blocked":0,"terminal":0,
        "runtime_lane":document("runtime"),"assessment_lane":document("assessment"),
        "acceptance_lane":document("acceptance"),"authority_lane":document("authority")})
}
fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}
#[test]
fn subscription_requires_full_initial_and_gap_resynchronization() {
    let mut subscription = Subscription::default();
    let bounds = Bounds::default();
    let first = bytes(&projection(7));
    assert_eq!(
        subscription
            .observe(&first, &bounds, 100, false, &NeverCancel)
            .unwrap(),
        Observation::ResyncRequired
    );
    assert!(subscription.cursor().is_none());
    assert_eq!(
        subscription
            .observe(&first, &bounds, 100, true, &NeverCancel)
            .unwrap(),
        Observation::Initial
    );
    assert_eq!(
        subscription
            .observe(&first, &bounds, 100, false, &NeverCancel)
            .unwrap(),
        Observation::Unchanged
    );
    let later = bytes(&projection(9));
    assert_eq!(
        subscription
            .observe(&later, &bounds, 100, false, &NeverCancel)
            .unwrap(),
        Observation::ResyncRequired
    );
    assert_eq!(subscription.cursor().unwrap().revision, 7);
    assert_eq!(
        subscription
            .observe(&later, &bounds, 100, true, &NeverCancel)
            .unwrap(),
        Observation::Advanced
    );
    assert!(
        subscription
            .observe(&bytes(&projection(8)), &bounds, 100, true, &NeverCancel)
            .is_err()
    );
    let mut divergent = projection(9);
    divergent["running"] = json!(0);
    divergent["terminal"] = json!(1);
    assert!(
        subscription
            .observe(&bytes(&divergent), &bounds, 100, true, &NeverCancel)
            .is_err()
    );
    assert_eq!(
        subscription.cursor().unwrap().projection_sha256,
        regen_core::sha256(&later)
    );
}
#[test]
fn epoch_reset_is_explicit_but_cannot_retarget_an_existing_subscription() {
    let bounds = Bounds::default();
    let mut subscription = Subscription::default();
    subscription
        .observe(&bytes(&projection(7)), &bounds, 100, true, &NeverCancel)
        .unwrap();
    let mut reset = projection(0);
    reset["epoch"] = json!("new-epoch");
    reset["lineage"] = json!("new-lineage");
    assert_eq!(
        subscription
            .observe(&bytes(&reset), &bounds, 100, false, &NeverCancel)
            .unwrap(),
        Observation::ResyncRequired
    );
    assert_eq!(subscription.cursor().unwrap().epoch, "fixture-epoch");
    assert_eq!(
        subscription
            .observe(&bytes(&reset), &bounds, 100, true, &NeverCancel)
            .unwrap(),
        Observation::Advanced
    );
    for field in ["run_id", "stream_id", "operation_id", "provider_history"] {
        let mut changed = reset.clone();
        changed[field] = json!("replacement");
        changed["revision"] = json!(1);
        assert!(
            subscription
                .observe(&bytes(&changed), &bounds, 100, true, &NeverCancel)
                .is_err(),
            "{field}"
        );
    }
    let mut changed = reset;
    changed["engine"]["implementation"] = json!(binding("replacement-engine"));
    changed["revision"] = json!(1);
    assert!(
        subscription
            .observe(&bytes(&changed), &bounds, 100, true, &NeverCancel)
            .is_err()
    );
}
#[test]
fn projection_freshness_and_selected_closure_are_not_optional() {
    let bounds = Bounds::default();
    let original = projection(1);
    Projection::decode(&bytes(&original), &bounds, 109, &NeverCancel).unwrap();
    assert!(Projection::decode(&bytes(&original), &bounds, 110, &NeverCancel).is_err());
    for field in ["assessment_lane", "acceptance_lane", "authority_lane"] {
        let mut changed = original.clone();
        changed.as_object_mut().unwrap().remove(field);
        assert!(Projection::decode(&bytes(&changed), &bounds, 100, &NeverCancel).is_err());
    }
    let mut changed = original.clone();
    changed["lease"]["issued_boottime_ns"] = json!("01");
    assert!(Projection::decode(&bytes(&changed), &bounds, 100, &NeverCancel).is_err());
    let mut changed = original.clone();
    changed["lease"]["permission_binding"]["bytes"] = json!(2_147_483_648u64);
    Projection::decode(&bytes(&changed), &bounds, 100, &NeverCancel).unwrap();
    changed["lease"]["permission_binding"]["bytes"] = json!(2_147_483_649u64);
    assert!(Projection::decode(&bytes(&changed), &bounds, 100, &NeverCancel).is_err());
    let mut changed = original.clone();
    changed["plan"]["inputs"][0] = changed["plan"]["registry"].clone();
    assert!(Projection::decode(&bytes(&changed), &bounds, 100, &NeverCancel).is_err());
    let mut changed = original;
    changed["endpoint"] = json!("https://example.invalid/implicit-registration");
    assert!(Projection::decode(&bytes(&changed), &bounds, 100, &NeverCancel).is_err());
}
#[test]
fn intent_requires_exact_payload_and_closed_frozen_wire() {
    let bounds = Bounds::default();
    let value = json!({"format":"regen.engine-intent/1","engine":engine(),"request_id":"request",
        "actor_correlation":"actor-label","session_correlation":"session-label","target_id":"attempt",
        "action_id":"cancel","payload":document("payload"),"expected_epoch":"epoch","expected_revision":1,
        "expected_projection_sha256":regen_core::sha256(b"projection")});
    Intent::decode(&bytes(&value), b"{}", &bounds, &NeverCancel).unwrap();
    assert!(Intent::decode(&bytes(&value), b"{ }", &bounds, &NeverCancel).is_err());
    let mut forged = value.clone();
    forged["authorized"] = json!(true);
    assert!(Intent::decode(&bytes(&forged), b"{}", &bounds, &NeverCancel).is_err());
    let mut overflow = value.clone();
    overflow["expected_revision"] = json!(9_007_199_254_740_992u64);
    assert!(Intent::decode(&bytes(&overflow), b"{}", &bounds, &NeverCancel).is_err());
    let original = serde_json::to_string(&value).unwrap();
    let duplicate = format!("{{\"request_id\":\"changed\",{}", &original[1..]);
    assert!(Intent::decode(duplicate.as_bytes(), b"{}", &bounds, &NeverCancel).is_err());
}
#[test]
fn unobserved_native_receipt_lanes_are_explicit_null_not_implicit_success() {
    let bounds = Bounds::default();
    let mut receipt = json!({"format":"regen.engine-receipt/1","engine":engine(),"request_id":"request",
        "request_sha256":regen_core::sha256(b"intent"),"receipt_id":"original-receipt",
        "requested":document("intent"),"applied":null,"reconciled":null});
    let decoded = Receipt::decode(&bytes(&receipt), &bounds, &NeverCancel).unwrap();
    assert!(decoded.applied.is_none() && decoded.reconciled.is_none());
    receipt.as_object_mut().unwrap().remove("applied");
    assert!(Receipt::decode(&bytes(&receipt), &bounds, &NeverCancel).is_err());
}
#[test]
fn subscription_population_respects_the_selected_native_bounds() {
    let bounds = Bounds {
        maximum_events: 2,
        metadata_bytes: 8192,
        ..Bounds::default()
    };
    let mut request = json!({"format":"regen.engine-subscription/1","engine":engine(),"run_id":"run",
        "stream_id":"stream","epoch":"epoch","after_revision":null,"maximum_events":2,"maximum_bytes":8192});
    SubscriptionRequest::decode(&bytes(&request), &bounds, &NeverCancel).unwrap();
    request["maximum_events"] = json!(3);
    assert!(SubscriptionRequest::decode(&bytes(&request), &bounds, &NeverCancel).is_err());
    request["maximum_events"] = json!(1);
    request["maximum_bytes"] = json!(8193);
    assert!(SubscriptionRequest::decode(&bytes(&request), &bounds, &NeverCancel).is_err());
}
