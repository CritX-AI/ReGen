// SPDX-License-Identifier: Apache-2.0
//! Original finite metadata fixtures; not first-party grammar qualification.
use regen_build::assurance::{self, witness_population};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, Error, NeverCancel, Result,
    contracts::{DiagnosticPhase, Disposition, Limits, Verdict},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const CLASSES: [&str; 9] = [
    "admitted_positive",
    "negative_or_recovery",
    "equivalent_lexical",
    "changed_value",
    "empty",
    "limit_boundary",
    "chunk_boundary",
    "resource_boundary",
    "inverse_isolation",
];
const OPERATIONS: [&str; 6] = [
    "parse",
    "serialize",
    "index",
    "render",
    "transform",
    "compare",
];
const UNIVERSES: [&str; 6] = [
    "source_bytes",
    "lexical_trivia",
    "syntax",
    "typed_values",
    "domain_obligations",
    "program_branches",
];

fn specification() -> Value {
    let profiles: Vec<_> = (0..11).map(|ordinal| json!({
        "id": format!("fixture-{ordinal}"),
        "operations": ["parse"],
        "universes": UNIVERSES.iter().map(|id| json!({"id":id,"applicability":if *id=="program_branches" {"not_applicable"}else{"required"},"reason":"independently predeclared finite fixture universe"})).collect::<Vec<_>>(),
        "families": [{"family_id":format!("fixture-{ordinal}/value"),"selector":"independent_family_classifier/1","ordering":"byte_length_then_bytes_then_source_occurrence","selection":"all_minimal_witnesses_per_alternative_and_lexical_state_transition","absence":"qualification_blocked_no_fallback","expected":"complete independently classified fixture population"}],
        "case_classes": CLASSES,
        "oracle_requirement": "independent literal fixture expectations",
        "implementation_status": "contract_only_not_implemented_or_qualified",
        "candidate_sources": [],
        "candidate_case_ids": []
    })).collect();
    json!({
        "format":"regen.witness-specification/1", "profiles":profiles,
        "class_rules":CLASSES.iter().map(|id|json!({"id":id,"operator":"fixture-operation","deterministic_rule":"independently predeclared fixture construction"})).collect::<Vec<_>>(),
        "operation_rules":OPERATIONS.iter().map(|id|json!({"id":id,"expected":"predeclared literal fixture output"})).collect::<Vec<_>>(),
        "product_rule":"profile by family by operation by universe by class",
        "generation_bounds":"finite selected fixture population",
        "independence":"expectations are not derived from a forward transformation",
        "execution_results":[]
    })
}

#[derive(Default)]
struct Observed {
    ids: BTreeSet<String>,
    emitted: usize,
    duplicates: usize,
    not_applicable: usize,
}
fn enumerate(specification: &Value) -> (Result<u64>, Observed) {
    let bytes = serde_json::to_vec(specification).unwrap();
    let artifact = ArtifactStorage::capture(
        "witnesses",
        "witness-specification",
        "application/json",
        BindingStorage::new(
            "urn:regen:contract:common:1",
            "1.0.0",
            regen_build::COMMON_SCHEMA_SHA256,
        )
        .unwrap(),
        &bytes,
    )
    .unwrap();
    let mut observed = Observed::default();
    let result = artifact.with_view(|binding| {
        witness_population(&bytes, binding, &Limits::bounded(), |cell| {
            observed.emitted += 1;
            observed.not_applicable += usize::from(cell.applicability == "not_applicable");
            if !observed.ids.insert(cell.id.clone()) {
                observed.duplicates += 1;
            }
            Ok(())
        })
    });
    (result, observed)
}

#[test]
fn required_product_retains_unique_and_nonapplicable_cells() {
    let (result, observed) = enumerate(&specification());
    assert_eq!(result.unwrap(), 11 * 6 * 9);
    assert_eq!(observed.emitted, 11 * 6 * 9);
    assert_eq!(observed.ids.len(), observed.emitted);
    assert_eq!(observed.duplicates, 0);
    assert_eq!(observed.not_applicable, 11 * 9);
}

#[test]
fn universe_identity_cannot_be_duplicated_by_changing_its_description() {
    let mut source = specification();
    let mut duplicate = source["profiles"][0]["universes"][0].clone();
    duplicate["reason"] = json!("different prose does not create a different universe identity");
    source["profiles"][0]["universes"][5] = duplicate;
    let (result, _) = enumerate(&source);
    assert_eq!(
        result
            .expect_err("ambiguous universe denominator must reject")
            .disposition,
        Disposition::InvalidInput
    );
}

#[test]
fn class_recipe_identity_cannot_be_duplicated_by_changing_its_rule() {
    let mut source = specification();
    let mut duplicate = source["class_rules"][0].clone();
    duplicate["deterministic_rule"] =
        json!("conflicting construction with the same class identity");
    source["class_rules"][8] = duplicate;
    let (result, _) = enumerate(&source);
    assert_eq!(
        result
            .expect_err("ambiguous class recipe must reject")
            .disposition,
        Disposition::InvalidInput
    );
}

#[test]
fn operation_recipe_identity_cannot_be_duplicated_by_changing_its_expectation() {
    let mut source = specification();
    let mut duplicate = source["operation_rules"][0].clone();
    duplicate["expected"] = json!("conflicting expectation with the same operation identity");
    source["operation_rules"][5] = duplicate;
    let (result, _) = enumerate(&source);
    assert_eq!(
        result
            .expect_err("ambiguous operation recipe must reject")
            .disposition,
        Disposition::InvalidInput
    );
}

fn case_manifest(ids: impl IntoIterator<Item = String>) -> (Vec<u8>, ArtifactStorage) {
    let mut bytes = br#"{"format":"regen.case-manifest/1","case_matching":"complete finite metadata population","actual_results":[],"cases":["#.to_vec();
    let mut first = true;
    for id in ids {
        if !first {
            bytes.push(b',');
        }
        first = false;
        serde_json::to_writer(
            &mut bytes,
            &json!({
                "id":id,"profile":"fixture-0","input":null,"oracle":null,
                "stimulus":"independently authored missing-case boundary",
                "expected_disposition":"completed","expected_dimensions":[],
                "expected":"missing experiments remain in the original denominator",
                "purpose":"retention regression, not grammar qualification",
                "source":null,"result":"not_run"
            }),
        )
        .unwrap();
    }
    bytes.extend_from_slice(b"]}");
    let artifact = ArtifactStorage::capture(
        "cases",
        "case-manifest",
        "application/json",
        BindingStorage::new(
            "urn:regen:contract:common:1",
            "1.0.0",
            regen_build::COMMON_SCHEMA_SHA256,
        )
        .unwrap(),
        &bytes,
    )
    .unwrap();
    (bytes, artifact)
}

#[test]
fn fixed_manifest_passes_do_not_consume_provider_dag_rereads() {
    let (bytes, artifact) = case_manifest(["held".to_owned()]);
    let mut reader = BorrowedReader::default();
    reader.insert(&artifact, &bytes).unwrap();
    let mut limits = Limits::bounded();
    limits.input_resource_bytes = bytes.len() as u64;
    limits.dag_nodes = 2;
    limits.validate().unwrap();
    let mut rows = Vec::new();
    let execution = artifact
        .with_view(|binding| {
            assurance::execute_case_manifest(
                binding,
                &reader,
                &[],
                &limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store: &regen_build::PayloadStore::memory(),
                    evidence: &mut |_, _| panic!("missing case cannot emit evidence"),
                    observe: &mut |row| {
                        rows.push(row);
                        Ok(())
                    },
                },
            )
        })
        .expect("fixed metadata passes must not require a larger provider DAG");
    assert_eq!(execution.summary.missing, 1);
    assert_eq!(rows[0].case_id, "held");
    assert_eq!(rows[0].expectation_match, Verdict::Unknown);
}

#[test]
fn complete_large_population_streams_without_retaining_missing_observations() {
    const COUNT: u64 = 20_000;
    let (bytes, artifact) = case_manifest((0..COUNT).map(|ordinal| format!("{ordinal:064x}")));
    let mut reader = BorrowedReader::default();
    reader.insert(&artifact, &bytes).unwrap();
    let mut next = 0;
    let execution = artifact
        .with_view(|binding| {
            assurance::execute_case_manifest(
                binding,
                &reader,
                &[],
                &Limits::bounded(),
                &NeverCancel,
                assurance::CaseOutput {
                    store: &regen_build::PayloadStore::memory(),
                    evidence: &mut |_, _| panic!("missing cases cannot emit evidence"),
                    observe: &mut |row| {
                        assert_eq!(row.case_id, format!("{next:064x}"));
                        assert_eq!(row.expectation_match, Verdict::Unknown);
                        assert!(row.actual_disposition.is_none() && row.report.is_none());
                        next += 1;
                        Ok(())
                    },
                },
            )
        })
        .unwrap();
    assert_eq!(next, COUNT);
    assert_eq!(execution.summary.required, COUNT);
    assert_eq!(execution.summary.missing, COUNT);
    assert_eq!(execution.summary.observed, 0);
    assert_eq!(execution.summary.matched, 0);
    assert_eq!(execution.summary.expectation_match, Verdict::Unknown);
}

#[test]
fn observation_consumer_failure_keeps_its_typed_error_and_stops_delivery() {
    let (bytes, artifact) =
        case_manifest(["first", "rejected", "never-delivered"].map(str::to_owned));
    let mut reader = BorrowedReader::default();
    reader.insert(&artifact, &bytes).unwrap();
    let mut delivered = Vec::new();
    let error = artifact
        .with_view(|binding| {
            assurance::execute_case_manifest(
                binding,
                &reader,
                &[],
                &Limits::bounded(),
                &NeverCancel,
                assurance::CaseOutput {
                    store: &regen_build::PayloadStore::memory(),
                    evidence: &mut |_, _| panic!("missing cases cannot emit evidence"),
                    observe: &mut |row| {
                        if row.case_id == "rejected" {
                            return Err(Error::new(
                                Disposition::LimitExceeded,
                                "consumer_quota",
                                "bounded observation destination",
                            )
                            .at(13)
                            .in_phase(DiagnosticPhase::Output));
                        }
                        delivered.push(row.case_id);
                        Ok(())
                    },
                },
            )
        })
        .err()
        .expect("a rejected observation cannot return a successful corpus");
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(error.code, "consumer_quota");
    assert_eq!(error.phase, DiagnosticPhase::Output);
    assert_eq!(error.offset, Some(13));
    assert_eq!(delivered, ["first"]);
}

#[test]
fn witness_join_requires_the_complete_ordered_executor_observations() {
    let specification = serde_json::to_vec(&specification()).unwrap();
    let witness = ArtifactStorage::capture(
        "witnesses",
        "witness-specification",
        "application/json",
        BindingStorage::new(
            "urn:regen:contract:common:1",
            "1.0.0",
            regen_build::COMMON_SCHEMA_SHA256,
        )
        .unwrap(),
        &specification,
    )
    .unwrap();
    let mut first = None;
    let cells = witness
        .with_view(|binding| {
            witness_population(&specification, binding, &Limits::bounded(), |cell| {
                if first.is_none() {
                    first = Some(cell.id.clone());
                }
                Ok(())
            })
        })
        .unwrap();
    let cell = first.unwrap();
    let (bytes, artifact) = case_manifest([format!("{cell}-first"), format!("{cell}-second")]);
    let mut reader = BorrowedReader::default();
    reader.insert(&artifact, &bytes).unwrap();
    let mut rows = Vec::new();
    let execution = artifact
        .with_view(|binding| {
            assurance::execute_case_manifest(
                binding,
                &reader,
                &[],
                &Limits::bounded(),
                &NeverCancel,
                assurance::CaseOutput {
                    store: &regen_build::PayloadStore::memory(),
                    evidence: &mut |_, _| panic!("missing cases cannot emit evidence"),
                    observe: &mut |row| {
                        rows.push(serde_json::to_vec(&row).unwrap());
                        Ok(())
                    },
                },
            )
        })
        .unwrap();
    let decode = |bytes: &[u8]| -> Result<assurance::CaseObservation> {
        serde_json::from_slice(bytes)
            .map_err(|error| Error::invalid("observation_decode", error.to_string()))
    };
    let coverage = witness
        .with_view(|binding| {
            assurance::reconcile_witness_population(
                &specification,
                binding,
                &execution,
                &Limits::bounded(),
                rows.iter().map(|bytes| decode(bytes)),
            )
        })
        .unwrap();
    assert_eq!(coverage.required_cells, cells);
    assert_eq!(coverage.observed_cells, 1);
    assert_eq!(coverage.missing_cells, cells - 1);
    assert_eq!(coverage.incomplete_cells, 1);
    assert_eq!(coverage.expectation_match, Verdict::Unknown);
    for selected in [&[0usize][..], &[1usize, 0][..]] {
        let error = witness
            .with_view(|binding| {
                assurance::reconcile_witness_population(
                    &specification,
                    binding,
                    &execution,
                    &Limits::bounded(),
                    selected.iter().map(|&index| decode(&rows[index])),
                )
            })
            .err()
            .expect("a filtered/reordered stream cannot represent the execution");
        assert_eq!(error.code, "witness_observation_binding");
    }
}
