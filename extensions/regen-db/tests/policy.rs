// SPDX-License-Identifier: Apache-2.0
//! Pure policy-byte regressions; synthetic local data, no native observations.
use regen_core::{ArtifactStorage, BindingStorage, NeverCancel};
use regen_db::{
    Budget, Limits, PG,
    provider::{SPECIFICATION_BYTES, validate_codec_policy, validate_snapshot_policy},
};
use serde_json::{Value, json};
fn budget() -> Budget<'static> {
    Budget::new(Limits::default(), &NeverCancel).unwrap()
}
fn policy() -> Value {
    json!({"format":"regen.db.codec-policy/1","canonicalization":regen_db::CANONICAL,
        "specification":{"sha256":regen_core::sha256(SPECIFICATION_BYTES),"bytes":SPECIFICATION_BYTES.len()},
        "type_profile":PG,"schemas":[{"id":"urn:regen:contract:common:1","version":"1.0.0",
            "sha256":regen_core::sha256(regen_core::COMMON_SCHEMA_BYTES)}],
        "ordering":"utf8_keys_tables_tuple_complete_row_bytes_duplicates_retained",
        "escaping":"quote_backslash_controls_u00xx_other_scalars_literal",
        "numeric":"tagged_exact_decimal_ieee_bits_canonical_nan","unicode":"scalar_exact_no_normalization",
        "permitted_losses":["nan_payload"],"reconstruction_support":"primary_output_only","limits":Limits::default()})
}
#[test]
fn pure_admission_binds_actual_specification_schema_profile_and_native_limits() {
    let bytes = serde_json::to_vec(&policy()).unwrap();
    let (admitted, limits) = validate_codec_policy(&bytes, &budget()).unwrap();
    assert_eq!(admitted.get("type_profile").unwrap().as_str().unwrap(), PG);
    assert_eq!(limits.rss_bytes, Limits::default().rss_bytes);
    for (pointer, replacement) in [
        ("/format", json!("regen.db.codec-policy/2")),
        ("/specification/sha256", json!("0".repeat(64))),
        ("/specification/bytes", json!(0)),
        ("/schemas/0/version", json!("2.0.0")),
        ("/schemas/0/sha256", json!("0".repeat(64))),
        ("/type_profile", json!(regen_db::LAYOUT)),
        ("/permitted_losses/0", json!("decimal_rounding")),
        ("/limits/rss_bytes", json!(Limits::default().rss_bytes + 1)),
    ] {
        let mut value = policy();
        *value.pointer_mut(pointer).unwrap() = replacement;
        assert!(validate_codec_policy(&serde_json::to_vec(&value).unwrap(), &budget()).is_err());
    }
    let duplicate =
        b"{\"format\":\"regen.db.codec-policy/1\",\"format\":\"regen.db.codec-policy/1\"}";
    assert!(validate_codec_policy(duplicate, &budget()).is_err());
}
#[test]
fn snapshot_helper_uses_original_policy_artifact_not_unbound_valid_policy() {
    let bytes = serde_json::to_vec(&policy()).unwrap();
    let digest = regen_core::sha256(&bytes);
    let reference = ArtifactStorage::capture(
        "policy",
        "codec-policy",
        "application/json",
        BindingStorage::new("regen.db.codec-policy/1", "1.0.0", &digest).unwrap(),
        &bytes,
    )
    .unwrap();
    let snapshot = json!({"profile":PG,"codec_policy":{"id":"regen.db.codec-policy/1","version":"1.0.0","sha256":digest}});
    let native =
        regen_db::json::parse(&serde_json::to_vec(&snapshot).unwrap(), &budget(), false).unwrap();
    reference.with_view(|artifact| {
        validate_snapshot_policy(&native, artifact, &bytes, &budget()).unwrap();
        let mut altered = bytes.clone();
        altered.push(b' ');
        assert!(validate_snapshot_policy(&native, artifact, &altered, &budget()).is_err());
        let mut wrong = snapshot.clone();
        wrong["codec_policy"]["sha256"] = json!("0".repeat(64));
        let wrong =
            regen_db::json::parse(&serde_json::to_vec(&wrong).unwrap(), &budget(), false).unwrap();
        assert!(validate_snapshot_policy(&wrong, artifact, &bytes, &budget()).is_err());
    });
}
