// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "json")]
//! Uses existing evaluator APIs so the parent can replay this unchanged file
//! and its supplied-provider fixture against the retained before-source.
use regen_build::assurance;
use regen_core::{NeverCancel, contracts::*};
use serde_json::json;
#[path = "support/assurance.rs"]
pub mod fixture;
use fixture::*;
#[test]
fn equal_token_bytes_do_not_prove_typed_or_syntactic_context() {
    run("identity", "identity", false, |evaluation| {
        for measurement in &evaluation.measurements {
            if matches!(
                measurement.universe,
                Universe::SourceBytes | Universe::LexicalTrivia
            ) {
                assert_eq!(measurement.preserved, measurement.total);
            } else {
                assert_eq!(measurement.preserved, 0);
                assert_eq!(measurement.verdict, Verdict::Unknown);
            }
        }
        assert_eq!(
            evaluation
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::HostByteRoundTrip)
                .unwrap()
                .verdict,
            Verdict::Pass
        );
        assert_eq!(
            evaluation
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::StructuralPreservation)
                .unwrap()
                .verdict,
            Verdict::Unknown
        );
    })
    .unwrap();
}
#[test]
fn unrelated_false_field_does_not_preserve_enabled_domain_obligation() {
    run("domain-shift", "identity", false, |evaluation| {
        let domain = evaluation
            .measurements
            .iter()
            .find(|m| m.universe == Universe::DomainObligations)
            .unwrap();
        assert_eq!(domain.mapped, 1);
        assert_eq!(domain.preserved, 0);
        assert_eq!(domain.verdict, Verdict::Unknown);
        assert!(
            !evaluation
                .coverage
                .iter()
                .find(|c| c.universe == Universe::DomainObligations)
                .unwrap()
                .complete_for_policy
        );
    })
    .unwrap();
}
#[test]
fn generic_pass_and_empty_checked_mapping_map_do_not_authorize_losses() {
    run_configured(
        "excluded-identity",
        "identity",
        false,
        Some(Mapping {
            stage: "mapping-comparator",
            result_schema: None,
            #[cfg(feature = "executable")]
            native: None,
        }),
        |evaluation| {
            assert!(evaluation.coverage.iter().all(|row| row.accounted
                && !row.complete_for_policy
                && row.policy_authorization == Verdict::Unknown));
            assert!(
                evaluation
                    .measurements
                    .iter()
                    .all(|row| row.excluded == row.total && row.preserved == 0)
            );
        },
    )
    .unwrap();
}
#[test]
fn static_inverse_port_role_and_cardinality_defects_never_invoke_forward() {
    for defect in ["port", "role", "cardinality"] {
        with_fixture(
            "identity",
            "identity",
            false,
            None,
            |plan| {
                let inverse = plan["nodes"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|node| node["id"] == "inverse")
                    .unwrap();
                match defect {
                    "port" => inverse["inputs"][0]["artifact_id"] = json!("codec-invalid"),
                    "role" => inverse["inputs"][0]["role"] = json!("wrong-role"),
                    _ => inverse["inputs"] = json!([]),
                }
            },
            |plan, bytes, reader, registry, calls| {
                let error = assurance::evaluate_bound(
                    plan,
                    bytes,
                    "fixture-experiment",
                    reader,
                    registry,
                    &NeverCancel,
                )
                .err()
                .expect("static defect must reject");
                assert_eq!(error.disposition, Disposition::InvalidInput);
                assert!(matches!(
                    error.code,
                    "inverse_codec_policy" | "inverse_codec_inventory"
                ));
                assert_eq!(calls.get(), 0, "{defect}");
                Ok(())
            },
        )
        .unwrap();
    }
}
