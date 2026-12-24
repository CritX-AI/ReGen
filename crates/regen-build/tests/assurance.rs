// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "json")]
//! Actual supplied providers use the normal registry, schemas, resource closure,
//! staging sink and evaluator. This finite Boolean profile deliberately does
//! not stand in for any first-party grammar qualification.
#[cfg(all(feature = "executable", target_os = "linux", target_arch = "x86_64"))]
use regen_build as build;
use regen_core::contracts::*;
use serde_json::Value;

#[path = "support/assurance.rs"]
pub mod fixture;
use fixture::*;
#[test]
fn exact_bytes_semantics_and_coverage_are_independent() {
    run_configured(
        "identity",
        "identity",
        false,
        Some(Mapping {
            stage: "mapping-comparator",
            result_schema: None,
            #[cfg(feature = "executable")]
            native: None,
        }),
        |evaluation| {
            for dimension in [
                Dimension::StructuralReconciliation,
                Dimension::StructuralPreservation,
                Dimension::SemanticRoundTrip,
                Dimension::HostByteRoundTrip,
            ] {
                assert_eq!(
                    evaluation
                        .dimensions
                        .iter()
                        .find(|d| d.dimension == dimension)
                        .unwrap()
                        .verdict,
                    Verdict::Pass
                );
            }
            assert_eq!(
                evaluation
                    .dimensions
                    .iter()
                    .find(|d| d.dimension == Dimension::InputIsolation)
                    .unwrap()
                    .verdict,
                Verdict::Unsupported
            );
            assert!(
                evaluation
                    .coverage
                    .iter()
                    .all(|r| r.accounted && r.complete_for_policy && r.full_preservation)
            );
            let report: Value = serde_json::from_slice(evaluation.report_json()).unwrap();
            assert_eq!(report["scope"]["kind"], "per_input");
            assert!(report.get("qualification").is_none());
        },
    )
    .unwrap();
}
#[test]
fn malicious_comparator_does_not_control_host_byte_verdict() {
    run("identity", "flip", true, |evaluation| {
        assert_eq!(
            evaluation
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::SemanticRoundTrip)
                .unwrap()
                .verdict,
            Verdict::Pass
        );
        assert_eq!(
            evaluation
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::HostByteRoundTrip)
                .unwrap()
                .verdict,
            Verdict::Fail
        );
        assert_eq!(evaluation.byte_observations[0].first_difference, Some(0));
    })
    .unwrap();
}
#[test]
fn inverse_cannot_resolve_original_reader_handle() {
    run("identity", "probe-original", false, |_| ()).unwrap();
}
#[test]
fn changed_reconstruction_fails_the_real_comparator() {
    run("identity", "flip", false, |evaluation| {
        assert_eq!(
            evaluation
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::SemanticRoundTrip)
                .unwrap()
                .verdict,
            Verdict::Fail
        )
    })
    .unwrap();
}
#[test]
fn inverse_and_semantic_roundtrip_do_not_certify_unchecked_forward_mappings() {
    run("mapped-flip", "flip", false, |evaluation| {
        for dimension in [Dimension::SemanticRoundTrip, Dimension::HostByteRoundTrip] {
            assert_eq!(
                evaluation
                    .dimensions
                    .iter()
                    .find(|d| d.dimension == dimension)
                    .unwrap()
                    .verdict,
                Verdict::Pass
            );
        }
        assert_eq!(
            evaluation
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::StructuralPreservation)
                .unwrap()
                .verdict,
            Verdict::Unknown
        );
        assert!(
            evaluation
                .coverage
                .iter()
                .all(|c| c.accounted && !c.complete_for_policy && !c.full_preservation)
        );
    })
    .unwrap();
}
#[test]
fn listed_byte_bound_custom_loss_is_not_independent_per_unit_authorization() {
    run("excluded-identity", "identity", false, |evaluation| {
        assert!(evaluation.coverage.iter().all(|c| c.accounted
            && !c.complete_for_policy
            && !c.full_preservation
            && c.policy_authorization == Verdict::Unknown));
        assert!(
            evaluation.measurements.iter().all(|m| m.excluded == m.total
                && m.preserved == 0
                && m.verdict == Verdict::Unknown)
        );
        assert_eq!(
            evaluation
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::HostByteRoundTrip)
                .unwrap()
                .verdict,
            Verdict::Pass
        );
    })
    .unwrap();
}
#[test]
fn contextual_mapping_is_independent_of_a_successful_inverse() {
    let selected = || Mapping {
        stage: "mapping-comparator",
        result_schema: None,
        #[cfg(feature = "executable")]
        native: None,
    };
    run_configured(
        "mapped-identity",
        "identity",
        false,
        Some(selected()),
        |evaluation| {
            assert!(evaluation.coverage.iter().all(|c| c.full_preservation));
            assert_eq!(
                evaluation
                    .dimensions
                    .iter()
                    .find(|d| d.dimension == Dimension::StructuralPreservation)
                    .unwrap()
                    .verdict,
                Verdict::Pass
            );
        },
    )
    .unwrap();
    run_configured(
        "mapped-flip",
        "flip",
        false,
        Some(selected()),
        |evaluation| {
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
                Verdict::Fail
            );
        },
    )
    .unwrap();
}
#[cfg(all(feature = "executable", target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation; run serially"]
fn native_contextual_mapping_parity_and_rebound_endpoint_negatives() {
    let root = std::path::PathBuf::from(
        std::env::var_os("REGEN_EXECUTABLE_CASES")
            .expect("parent must prepare the explicit disposable native fixture root"),
    );
    let result_schema = std::fs::read(root.join("mapping-results.schema.json")).unwrap();
    let expected = run_configured(
        "mapped-identity",
        "identity",
        false,
        Some(Mapping {
            stage: "mapping-comparator",
            result_schema: None,
            native: None,
        }),
        |evaluation| serde_json::to_value(&evaluation.measurements).unwrap(),
    )
    .unwrap();
    for mode in [
        "mapping-valid",
        "mapping-cross-source",
        "mapping-cross-output",
        "mapping-unknown-unit",
        "mapping-replayed",
        "mapping-unit-version",
        "mapping-unit-owner",
        "mapping-dimension-shape",
    ] {
        let descriptor = std::fs::read(root.join(format!("{mode}.descriptor.json"))).unwrap();
        let registration = std::fs::read(root.join(format!("{mode}.registration.json"))).unwrap();
        let storage =
            build::executable::DescriptorStorage::from_json(&descriptor, &Limits::bounded())
                .unwrap();
        storage.with_view(|descriptor_view|{
            let native=build::executable::ExecutableProvider::new(descriptor_view,&registration,&descriptor,&Limits::bounded()).unwrap();
            let result=run_configured("mapped-identity","identity",false,Some(Mapping{stage:"mapping-comparator",result_schema:Some(&result_schema),native:Some(&native)}),|evaluation|{
                assert!(evaluation.coverage.iter().all(|c|c.full_preservation));
                assert_eq!(serde_json::to_value(&evaluation.measurements).unwrap(),expected,"compiled/executable comparison must reconcile identical original denominators and dispositions");
                assert_eq!(evaluation.dimensions.iter().find(|d|d.dimension==Dimension::StructuralPreservation).unwrap().verdict,Verdict::Pass);
                let mappings=evaluation.evidence.iter().find(|a|a.metadata.role()=="checked-mappings").expect("actual native mapping proof");
                let mapping:Value=serde_json::from_slice(&mappings.read_bytes(16_777_216,&regen_core::NeverCancel).unwrap()).unwrap();
                let transport=evaluation.evidence.iter().filter(|a|a.metadata.role()=="transport-observation")
                    .map(|a|serde_json::from_slice::<Value>(&a.read_bytes(16_777_216,&regen_core::NeverCancel).unwrap()).unwrap())
                    .find(|record|record["invocation_sha256"]==mapping["invocation_sha256"])
                    .expect("native mapping proof needs its same actual host transport record");
                assert_eq!(transport["rejection"],Value::Null);
                assert_eq!(transport["registered_manifest_sha256"],regen_core::sha256(&registration));
            });
            if mode=="mapping-valid"{result.unwrap();}else{assert_eq!(result.expect_err("malformed native pair must not retain a completed assurance").disposition,Disposition::ProtocolError,"{mode}");}
            if mode=="mapping-valid"{
                run_configured("mapped-flip","flip",false,Some(Mapping{stage:"mapping-comparator",result_schema:Some(&result_schema),native:Some(&native)}),|evaluation|{
                    assert_eq!(evaluation.dimensions.iter().find(|d|d.dimension==Dimension::HostByteRoundTrip).unwrap().verdict,Verdict::Pass);
                    assert_eq!(evaluation.dimensions.iter().find(|d|d.dimension==Dimension::StructuralPreservation).unwrap().verdict,Verdict::Fail,"the native checker must inspect both actual Boolean inputs");
                }).unwrap();
            }
        });
    }
}
