// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "json")]
//! Source regressions on actual native finite Boolean experiment receipts. These
//! qualify neither a grammar corpus, producer independence nor Domain Acceptance.
use regen_build::{self as build, verification::*};
use regen_core::{contracts::*, *};
use serde_json::{Value, json};
#[path = "../examples/support/receipt.rs"]
mod capture;
use capture::with_receipt;

#[test]
fn original_report_and_unestablished_dimensions_are_preserved_without_execution() {
    with_receipt("identity", |receipt| {
        let count = receipt.calls.get();
        let verified = receipt.verify().unwrap();
        assert_eq!(verified.report, receipt.report);
        assert_eq!(verified.manifest, receipt.manifest);
        assert_eq!(verified.invocation, receipt.invocation);
        assert!(verified.missing_dimensions.is_empty());
        assert_eq!(
            verified
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::InputIsolation)
                .unwrap()
                .verdict,
            Verdict::Unsupported
        );
        assert_eq!(
            verified
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::DeterminismObservation)
                .unwrap()
                .verdict,
            Verdict::NotRun
        );
        assert_eq!(receipt.calls.get(), count);
    });
}

#[test]
fn invocation_profile_cannot_claim_a_different_common_contract() -> Result<()> {
    capture::capture("identity", |receipt| {
        let decode_error = |error: serde_json::Error| Error::invalid("fixture", error.to_string());
        let mut report: Value = serde_json::from_slice(receipt.report).map_err(decode_error)?;
        let profile = report
            .pointer_mut("/invocation/profile")
            .ok_or_else(|| Error::missing("original invocation profile"))?;
        let other = if profile.get("id").and_then(Value::as_str) == Some(CommonContract::V1.id()) {
            CommonContract::V2
        } else {
            CommonContract::V1
        };
        *profile = serde_json::to_value(other.binding()?).map_err(decode_error)?;
        let Err(error) = receipt.changed_report(&report) else {
            return Err(Error::invalid("fixture", "rebound invocation was admitted"));
        };
        assert_eq!(error.code, "assurance_receipt_binding");
        assert_eq!(
            error.message,
            "invocation profile differs from its declared common contract"
        );
        Ok(())
    })
}
#[test]
fn failed_native_byte_and_semantic_dispositions_do_not_become_pass() {
    with_receipt("flip", |receipt| {
        let verified = receipt.verify().unwrap();
        assert_eq!(verified.byte_comparisons[0].verdict, Verdict::Fail);
        assert_eq!(
            verified
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::SemanticRoundTrip)
                .unwrap()
                .verdict,
            Verdict::Fail
        );
    });
}
#[test]
fn ta18_other_originals_reordered_roles_and_resource_closure_tampering_fail() {
    with_receipt("identity", |receipt| {
        let original: Value = serde_json::from_slice(receipt.report).unwrap();
        let mutations: &[fn(&mut Value)] = &[
            |v| v["invocation"]["sha256"] = json!("0".repeat(64)),
            |v| v["scope"]["manifest"]["sha256"] = json!("0".repeat(64)),
            |v| v["source_inventory"][0]["role"] = json!("other-original"),
            |v| v["source_inventory"][0]["sha256"] = json!("0".repeat(64)),
            |v| v["host"]["inputs"][0]["profile"]["version"] = json!("2.0.0"),
            |v| {
                v["resources"]["resources"]
                    .as_array_mut()
                    .unwrap()
                    .reverse()
            },
            |v| v["resources"]["closure_sha256"] = json!("0".repeat(64)),
            |v| v["forward"]["implementation"]["package_sha256"] = json!("0".repeat(64)),
            |v| v["provider"]["provenance"]["sha256"] = json!("0".repeat(64)),
            |v| v["config_schemas"][0]["sha256"] = json!("0".repeat(64)),
            |v| v["config_schemas"].as_array_mut().unwrap().clear(),
            |v| {
                v["output_inventory"]["entries"]
                    .as_array_mut()
                    .unwrap()
                    .clear()
            },
            |v| v["provider"]["measurements"][0]["dispositions"]["sha256"] = json!("0".repeat(64)),
        ];
        for mutate in mutations {
            let mut value = original.clone();
            mutate(&mut value);
            assert!(receipt.changed_report(&value).is_err());
        }
        let mut altered_manifest = receipt.manifest.to_vec();
        altered_manifest.push(b' ');
        assert!(
            verify_assurance_json(
                receipt.report,
                &altered_manifest,
                receipt.invocation,
                &receipt.bindings,
                receipt.reader,
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
        );
    });
}
#[test]
fn missing_original_implementation_or_evidence_bytes_fail_closed() {
    with_receipt("identity", |receipt| {
        for id in [
            "original",
            "verification-package",
            "verification-descriptor",
            "verification-runtime",
            "common-schema",
            "decl-forward-source",
        ] {
            let bindings: Vec<_> = receipt
                .bindings
                .iter()
                .copied()
                .filter(|a| a.id() != id)
                .collect();
            assert!(
                verify_assurance_json(
                    receipt.report,
                    receipt.manifest,
                    receipt.invocation,
                    &bindings,
                    receipt.reader,
                    &Limits::bounded(),
                    &NeverCancel
                )
                .is_err(),
                "missing {id}"
            );
        }
    });
}
#[test]
fn duplicate_keys_unknown_fields_and_duplicate_dimension_fail_native_schema_or_binding() {
    with_receipt("identity", |receipt| {
        let mut duplicate = receipt.report.to_vec();
        duplicate.pop();
        duplicate.extend_from_slice(b",\"format\":\"regen.assurance/1\"}");
        assert!(
            verify_assurance_json(
                &duplicate,
                receipt.manifest,
                receipt.invocation,
                &receipt.bindings,
                receipt.reader,
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
        );
        let mut report: Value = serde_json::from_slice(receipt.report).unwrap();
        report["passed"] = json!(true);
        assert!(receipt.changed_report(&report).is_err());
        report.as_object_mut().unwrap().remove("passed");
        let duplicate = report["provider"]["dimensions"][0].clone();
        report["provider"]["dimensions"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert!(receipt.changed_report(&report).is_err());
    });
}
#[test]
fn omitted_requested_dimension_remains_missing_not_synthetic_success() {
    with_receipt("identity", |receipt| {
        let mut report: Value = serde_json::from_slice(receipt.report).unwrap();
        report["provider"]["dimensions"]
            .as_array_mut()
            .unwrap()
            .retain(|dimension| dimension["dimension"] != "input_isolation");
        let bytes = serde_json::to_vec(&report).unwrap();
        let verified = verify_assurance_json(
            &bytes,
            receipt.manifest,
            receipt.invocation,
            &receipt.bindings,
            receipt.reader,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(verified.missing_dimensions, [Dimension::InputIsolation]);
    });
}
#[test]
fn bounded_receipt_and_cancellation_return_no_validated_receipt() {
    with_receipt("identity", |receipt| {
        let mut limits = Limits::bounded();
        limits.report_bytes = 1;
        assert!(
            verify_assurance_json(
                receipt.report,
                receipt.manifest,
                receipt.invocation,
                &receipt.bindings,
                receipt.reader,
                &limits,
                &NeverCancel
            )
            .is_err()
        );
        struct Cancelled;
        impl Cancellation for Cancelled {
            fn is_cancelled(&self) -> bool {
                true
            }
        }
        assert!(
            verify_assurance_json(
                receipt.report,
                receipt.manifest,
                receipt.invocation,
                &receipt.bindings,
                receipt.reader,
                &Limits::bounded(),
                &Cancelled
            )
            .is_err()
        );
    });
}

#[test]
fn db_wrapper_preserves_exact_embedded_report_cases_policy_and_unestablished_dimensions() {
    with_receipt("identity", |receipt| {
        let limits = Limits::bounded();
        let core_profile = BindingStorage::new(
            "urn:regen:contract:common:1",
            "1.0.0",
            build::COMMON_SCHEMA_SHA256,
        )
        .unwrap();
        let specification =
            b"finite synthetic DB receipt policy; no database capture or codec qualification";
        let spec = ArtifactStorage::capture(
            "db-test-spec",
            "specification",
            "text/plain",
            core_profile.clone(),
            specification,
        )
        .unwrap();
        // Populate the actual frozen DbLimits denominator from its owning schema;
        // these are inert synthetic receipt policy bytes, not an engine profile.
        let schema: Value = serde_json::from_slice(COMMON_SCHEMA_BYTES).unwrap();
        let mut actual_limits = serde_json::Map::new();
        for (name, field) in schema["$defs"]["DbLimits"]["properties"]
            .as_object()
            .unwrap()
        {
            actual_limits.insert(name.clone(), field["minimum"].clone());
        }
        let policy = json!({
            "format":"regen.db.codec-policy/1","canonicalization":"regen.db.canonical-json/1",
            "specification":{"sha256":spec.digest(),"bytes":spec.len()},
            "type_profile":"regen.db.sqlite-relational/1",
            "schemas":[core_profile],
            "ordering":"utf8_keys_tables_tuple_complete_row_bytes_duplicates_retained",
            "escaping":"quote_backslash_controls_u00xx_other_scalars_literal",
            "numeric":"tagged_exact_decimal_ieee_bits_canonical_nan",
            "unicode":"scalar_exact_no_normalization","permitted_losses":[],
            "reconstruction_support":"primary_output_only","limits":actual_limits,
        });
        let policy_bytes = serde_json::to_vec(&policy).unwrap();
        let policy_artifact = ArtifactStorage::capture(
            "db-test-policy",
            "codec-policy",
            "application/json",
            core_profile.clone(),
            &policy_bytes,
        )
        .unwrap();
        let policy_binding =
            BindingStorage::new("regen.db.codec-policy/1", "1.0.0", policy_artifact.digest())
                .unwrap();
        let case_bytes = b"finite-case; not a new observation";
        let case = ArtifactStorage::capture(
            "db-test-case",
            "case",
            "text/plain",
            core_profile,
            case_bytes,
        )
        .unwrap();
        let wrapper = format!(
            "{{\"format\":\"regen.db.verification/1\",\"profile\":\"regen.db.sqlite-relational/1\",\"codec_policy\":{},\"assurance\": {}, \"cases\":[{}],\"losses\":[]}}",
            serde_json::to_string(&policy_binding).unwrap(),
            std::str::from_utf8(receipt.report).unwrap(),
            serde_json::to_string(&case).unwrap(),
        );
        let mut extra = BorrowedReader::default();
        extra.insert(&spec, specification).unwrap();
        extra.insert(&policy_artifact, &policy_bytes).unwrap();
        extra.insert(&case, case_bytes).unwrap();
        struct Combined<'a> {
            extra: &'a dyn ArtifactReader,
            inner: &'a dyn ArtifactReader,
        }
        impl ArtifactReader for Combined<'_> {
            fn read_at(
                &self,
                a: &ArtifactRef<'_>,
                offset: u64,
                buffer: &mut [u8],
            ) -> std::result::Result<usize, ReadError> {
                match self.extra.read_at(a, offset, buffer) {
                    Err(ReadError::UnknownHandle) => self.inner.read_at(a, offset, buffer),
                    other => other,
                }
            }
        }
        let reader = Combined {
            extra: &extra,
            inner: receipt.reader,
        };
        let mut bindings = receipt.bindings.clone();
        bindings.extend([&spec, &policy_artifact, &case]);
        let verified = verify_transformation_json(
            wrapper.as_bytes(),
            receipt.manifest,
            receipt.invocation,
            &bindings,
            &reader,
            &limits,
            &NeverCancel,
        )
        .unwrap();
        let VerifiedTransformation::Database(verified) = verified else {
            panic!("wrong native family");
        };
        assert_eq!(verified.receipt, wrapper.as_bytes());
        assert_eq!(verified.assurance.report, receipt.report);
        assert_eq!(verified.codec_policy.digest(), policy_artifact.digest());
        assert_eq!(verified.cases[0].digest(), case.digest());
        assert_eq!(
            verified
                .assurance
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::InputIsolation)
                .unwrap()
                .verdict,
            Verdict::Unsupported
        );
        let mut changed: Value = serde_json::from_str(&wrapper).unwrap();
        changed["profile"] = json!("regen.db.pg-relational/1");
        assert!(
            verify_transformation_json(
                &serde_json::to_vec(&changed).unwrap(),
                receipt.manifest,
                receipt.invocation,
                &bindings,
                &reader,
                &limits,
                &NeverCancel
            )
            .is_err()
        );
        let missing_case: Vec<_> = bindings
            .iter()
            .copied()
            .filter(|a| a.id() != case.id())
            .collect();
        assert!(
            verify_transformation_json(
                wrapper.as_bytes(),
                receipt.manifest,
                receipt.invocation,
                &missing_case,
                &reader,
                &limits,
                &NeverCancel
            )
            .is_err()
        );
        let mut changed: Value = serde_json::from_str(&wrapper).unwrap();
        changed["codec_policy"]["sha256"] = json!("0".repeat(64));
        assert!(
            verify_transformation_json(
                &serde_json::to_vec(&changed).unwrap(),
                receipt.manifest,
                receipt.invocation,
                &bindings,
                &reader,
                &limits,
                &NeverCancel
            )
            .is_err()
        );
    });
}
