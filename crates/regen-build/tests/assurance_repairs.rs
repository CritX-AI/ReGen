// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "json")]
//! Consumer regressions against actual supplied providers and the ordinary host.
use regen_build::{self as build, assurance};
use regen_core::{contracts::*, *};
use serde_json::{Value, json};
#[path = "support/assurance.rs"]
pub mod fixture;
use fixture::*;

#[test]
fn assurance_retains_native_comparator_prefix_on_success_and_failure() {
    for (mode, expected, actual, prefix) in [
        (
            "comparator-diagnostics",
            Disposition::Completed,
            Disposition::Completed,
            1,
        ),
        (
            "comparator-diagnostic-failure",
            Disposition::InvalidInput,
            Disposition::InvalidInput,
            2,
        ),
        (
            "comparator-diagnostic-limit",
            Disposition::LimitExceeded,
            Disposition::InvalidInput,
            1,
        ),
        (
            "comparator-diagnostic-protocol",
            Disposition::ProtocolError,
            Disposition::InvalidInput,
            1,
        ),
    ] {
        with_fixture(mode, "identity", false, None, |plan| {
            if mode == "comparator-diagnostic-limit" { plan["limits"]["diagnostics"] = json!(1); }
        }, |plan, manifest, reader, registry, _| {
            let attempt = assurance::evaluate_bound_observed(
                plan, manifest, "native-assurance-diagnostics", reader, registry, &NeverCancel,
            );
            assert_eq!(attempt.result.as_ref().map_or_else(|error| error.disposition, |_| Disposition::Completed), expected, "{mode}: {:?}", attempt.result.as_ref().err());
            attempt.provider_diagnostics.with_records(|records| {
                assert_eq!(records.len(), 1, "silent stages must not consume diagnostic retention");
                let record = &records[0];
                assert_eq!(record.node_id, "comparator");
                assert_eq!(record.stage, "assurance_stage");
                assert_eq!(record.phase, DiagnosticPhase::Comparison);
                assert_eq!(record.disposition, actual);
                assert_eq!(record.effective_disposition, expected);
                assert_eq!(record.diagnostics.len(), prefix);
                let first: Value = serde_json::from_str(record.diagnostics[0].get()).unwrap();
                assert_eq!(first["message"], "native comparison warning");
                assert_eq!(first["phase"], "input");
                assert_eq!(record.sink_rejection, match expected {
                    Disposition::LimitExceeded => Some("limit_exceeded"),
                    Disposition::ProtocolError => Some("protocol_error"),
                    _ => None,
                });
            });
            if expected != Disposition::Completed {
                let recorded = attempt.provider_diagnostics.with_records(|records| records[0].invocation_sha256.clone()).unwrap();
                let invocation = attempt.rejection_evidence.iter().find(|artifact|
                    artifact.metadata.role() == "invocation" && artifact.metadata.digest() == recorded)
                    .expect("host rejection must retain the actual failed stage invocation");
                let body: Value = serde_json::from_slice(&invocation.read_bytes(plan.limits.report_bytes, &NeverCancel)?).unwrap();
                assert_eq!(body["operation"]["operation"], "compare");
                let body = attempt.rejection_evidence.iter()
                    .filter(|artifact| artifact.metadata.role() == "invocation-report-evidence")
                    .map(|artifact| serde_json::from_slice::<Value>(&artifact.read_bytes(plan.limits.report_bytes, &NeverCancel).unwrap()).unwrap())
                    .find(|body| body["invocation"]["sha256"] == recorded)
                    .expect("the retained receipt must bind this failed stage, not an earlier invocation");
                assert_eq!(body["disposition"], serde_json::to_value(expected).unwrap());
            }
            if expected == Disposition::Completed {
                let evaluation = attempt.result.as_ref().unwrap();
                let report: Value = serde_json::from_slice(evaluation.report_json()).unwrap();
                assert!(report.get("provider_diagnostics").is_none(), "frozen assurance report stays unchanged");
                let before = attempt.provider_diagnostics.report_json(plan.limits.report_bytes)?;
                let next = assurance::evaluate_bound_observed(
                    plan, manifest, "next-assurance", reader, registry, &NeverCancel,
                );
                assert!(next.result.is_ok());
                next.provider_diagnostics.with_records(|records| {
                    assert_eq!(records.len(), 1);
                    assert_eq!(records[0].request_id, "next-assurance");
                });
                assert_eq!(before, attempt.provider_diagnostics.report_json(plan.limits.report_bytes)?);
            }
            Ok(())
        }).unwrap();
    }
}

fn with_platform<T>(use_platform: impl FnOnce(&assurance::ExperimentPlatform<'_>) -> T) -> T {
    let toolchain =
        BindingStorage::new("rustc", "1.99.1", sha256(b"declared-test-toolchain")).unwrap();
    let runtime = b"{\"format\":\"example.boolean.runtime/1\",\"ambient\":false}";
    let digest = sha256(runtime);
    let digest = Digest(&digest);
    let runtime = ByteBinding {
        sha256: &digest,
        bytes: runtime.len() as u64,
    };
    let environment = sha256(b"explicit-test-environment");
    toolchain.with_view(|toolchain| {
        use_platform(&assurance::ExperimentPlatform {
            os: "linux",
            architecture: "x86_64",
            target: "test-only-local",
            toolchain,
            runtime_closure: &runtime,
            environment_sha256: &environment,
        })
    })
}
fn case(
    plan: &BuildPlan<'_>,
    id: &str,
    disposition: Option<&str>,
    dimensions: Value,
    oracle: Option<&[u8]>,
) -> Value {
    let source = plan.inputs[0];
    json!({"id":id,"profile":source.profile.id.0,"input":{"path":"input.fixture","sha256":source.sha256.0,"bytes":source.bytes},"oracle":oracle.map(|bytes|json!({"path":"oracle.fixture","sha256":sha256(bytes),"bytes":bytes.len()})),"stimulus":"independent test stimulus","expected_disposition":disposition,"expected_dimensions":dimensions,"expected":"independently prebound fixture expectations","purpose":"consumer regression, not grammar qualification","source":null,"result":"not_run"})
}
fn execute_case(
    plan: &BuildPlan<'_>,
    manifest: &[u8],
    reader: &dyn ArtifactReader,
    registry: &build::ProviderRegistry<'_>,
    case: Value,
) -> Result<(
    assurance::CaseExecution,
    Vec<assurance::CaseObservation>,
    Vec<build::AcceptedArtifact>,
)> {
    let bytes=serde_json::to_vec(&json!({"format":"regen.case-manifest/1","case_matching":"actual bounded test expectation matching","actual_results":[],"cases":[case]})).unwrap();
    let binding = ArtifactStorage::capture(
        "cases",
        "case-manifest",
        "application/json",
        BindingStorage::new(
            "urn:regen:contract:common:1",
            "1.0.0",
            build::COMMON_SCHEMA_SHA256,
        )?,
        &bytes,
    )?;
    let mut cases = BorrowedReader::default();
    cases.insert(&binding, &bytes)?;
    let mut observations = Vec::new();
    let mut evidence = Vec::new();
    let execution = with_platform(|platform| {
        binding.with_view(|binding| {
            assurance::execute_case_manifest(
                binding,
                &cases,
                &[assurance::CaseExperiment {
                    case_id: "fixture",
                    plan,
                    manifest_bytes: manifest,
                    request_id: "fixture-experiment",
                    reader,
                    registry,
                    platform,
                }],
                plan.limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store: &build::PayloadStore::memory(),
                    observe: &mut |row| {
                        observations.push(row);
                        Ok(())
                    },
                    evidence: &mut |id, artifact| {
                        assert_eq!(id, "fixture");
                        evidence.push(artifact);
                        Ok(())
                    },
                },
            )
        })
    })?;
    Ok((execution, observations, evidence))
}
#[test]
fn only_original_validation_can_match_a_negative_input_fixture() {
    for (forward, inverse, stage, expected_match) in [
        (
            "invalid-original",
            "identity",
            "original_format_validity",
            Verdict::Pass,
        ),
        (
            "malformed",
            "identity",
            "forward_output_format_validity",
            Verdict::Fail,
        ),
        (
            "identity",
            "malformed",
            "reconstruction_format_validity",
            Verdict::Fail,
        ),
    ] {
        with_fixture(
            forward,
            inverse,
            false,
            None,
            |_| {},
            |plan, bytes, reader, registry, _| {
                let case = case(
                    plan,
                    "fixture",
                    Some("invalid_input"),
                    json!([{"dimension":"format_validity","verdict":"fail"}]),
                    None,
                );
                let (_, observations, evidence) =
                    execute_case(plan, bytes, reader, registry, case)?;
                let row = &observations[0];
                assert_eq!(row.expectation_match, expected_match);
                let failure = row.validation_failure.as_ref().unwrap();
                assert_eq!(failure.stage, stage);
                assert_eq!(
                    failure.phase,
                    if stage == "original_format_validity" {
                        DiagnosticPhase::Input
                    } else {
                        DiagnosticPhase::Output
                    }
                );
                assert_eq!(
                    failure.artifact.id(),
                    if stage == "original_format_validity" {
                        "original"
                    } else if stage == "forward_output_format_validity" {
                        "primary"
                    } else {
                        "reconstructed"
                    }
                );
                assert!(evidence.iter().any(|a| a.metadata.role() == "invocation"
                    && a.metadata.digest() == failure.invocation_sha256));
                Ok(())
            },
        )
        .unwrap();
    }
}
#[test]
fn frozen_oracle_must_be_the_oracle_used_by_the_domain_result() {
    for (oracle, match_expected) in [(b"false".as_slice(), true), (b"true".as_slice(), false)] {
        with_fixture(
            "oracle-identity",
            "identity",
            false,
            None,
            |_| {},
            |plan, bytes, reader, registry, _| {
                let case = case(
                    plan,
                    "fixture",
                    Some("completed"),
                    json!([{"dimension":"forward_domain_validation","verdict":"pass"}]),
                    Some(oracle),
                );
                let result = execute_case(plan, bytes, reader, registry, case);
                if match_expected {
                    assert_eq!(result?.0.summary.expectation_match, Verdict::Pass);
                } else {
                    assert_eq!(
                        result.err().expect("unused oracle must reject").disposition,
                        Disposition::InvalidInput
                    );
                }
                Ok(())
            },
        )
        .unwrap();
    }
}
#[test]
fn null_named_disposition_never_wildcard_matches_one_generic_experiment() {
    with_fixture(
        "identity",
        "identity",
        false,
        None,
        |_| {},
        |plan, bytes, reader, registry, _| {
            let case = case(plan, "fixture", None, json!([]), None);
            let (result, _, _) = execute_case(plan, bytes, reader, registry, case)?;
            assert_eq!(result.summary.expectation_match, Verdict::Unknown);
            assert_eq!(result.summary.incomplete, 1);
            Ok(())
        },
    )
    .unwrap();
}
fn activity_specification(id: &str, bytes: &[u8]) -> ArtifactStorage {
    ArtifactStorage::capture(
        id,
        "case-activities",
        "application/json",
        assurance::case_activities_profile().unwrap(),
        bytes,
    )
    .unwrap()
}
struct ActivitySources<'a> {
    source: &'a dyn ArtifactReader,
    inputs: &'a dyn ArtifactReader,
}
impl ArtifactReader for ActivitySources<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        match self.source.read_at(artifact, offset, buffer) {
            Err(ReadError::UnknownHandle) => self.inputs.read_at(artifact, offset, buffer),
            result => result,
        }
    }
}
fn assurance_activity(
    id: &str,
    request_id: &str,
    experiment: &ArtifactStorage,
    plan: &BuildPlan<'_>,
    dimensions: Value,
) -> Value {
    json!({
        "id":id, "execution":{"kind":"assurance","experiment_manifest":experiment},
        "request_id":request_id, "observer":null, "subjects":plan.inputs, "inputs":plan.inputs,
        "oracles":[], "subject_applicability":"applicable", "expected_disposition":"completed",
        "expected_phase":null, "expected_validation_stage":null, "expected_dimensions":dimensions,
        "native_assertions":[],
    })
}
#[test]
fn activity_composition_requires_exact_admission_and_every_prebound_activity() {
    with_fixture("identity","identity",false,None,|_|{},|plan,bytes,reader,registry,_|{
        let case=case(plan,"fixture",None,json!([]),None);let case_sha=sha256(&serde_json::to_vec(&case).unwrap());
        let manifest=serde_json::to_vec(&json!({"format":"regen.case-manifest/1","case_matching":"explicit finite test activity population","actual_results":[],"cases":[case]})).unwrap();
        let binding=|id,role,bytes:&[u8]|ArtifactStorage::capture(id,role,"application/json",BindingStorage::new("urn:regen:contract:common:1","1.0.0",build::COMMON_SCHEMA_SHA256).unwrap(),bytes).unwrap();
        let cases=binding("cases","case-manifest",&manifest);let experiment=binding("experiment","experiment-manifest",bytes);
        let spec=serde_json::to_vec(&json!({"format":"regen.case-activities/2","case_manifest":cases,"case_sha256":case_sha,"activities":[
            assurance_activity("identity-root","activity-one",&experiment,plan,json!([{"dimension":"host_byte_round_trip","verdict":"pass"}])),
            assurance_activity("second-required-identity","activity-two",&experiment,plan,json!([{"dimension":"semantic_round_trip","verdict":"pass"}]))
        ]})).unwrap();
        let specification=activity_specification("activities",&spec);let review_bytes=b"test-only exact activity review; not review of frozen AD/TA populations";let review=binding("review","activity-review",review_bytes);
        let mut sources=BorrowedReader::default();sources.insert(&cases,&manifest)?;sources.insert(&specification,&spec)?;sources.insert(&review,review_bytes)?;
        sources.insert(&experiment,bytes)?;
        let sources = ActivitySources {source:&sources,inputs:reader};
        with_platform(|platform|cases.with_view(|cases|specification.with_view(|specification|review.with_view(|review|{
            let admission=assurance::ActivityAdmission{case_manifest:cases,case_sha256:&case_sha,specification,review};
            let experiments=[assurance::CaseExperiment{case_id:"identity-root",plan,manifest_bytes:bytes,request_id:"activity-one",reader,registry,platform},assurance::CaseExperiment{case_id:"second-required-identity",plan,manifest_bytes:bytes,request_id:"activity-two",reader,registry,platform}];
            for (admitted,population,expected) in [(false,2,Verdict::Unknown),(true,1,Verdict::Unknown),(true,2,Verdict::Pass)] {
                let selections=[assurance::CaseActivities{case_id:"fixture",specification,reader:&sources,admission:admitted.then_some(&admission),experiments:&experiments[..population],native:&[]}];
                let mut report = None;
                let result=assurance::execute_case_manifest_with_activities(cases,&sources,&[],&selections,plan.limits,&NeverCancel,assurance::CaseOutput{
                    store:&build::PayloadStore::memory(),observe:&mut |_|Ok(()),
                    evidence:&mut |id, artifact| {
                        assert_eq!(id, "fixture");
                        artifact.verify(&NeverCancel)?;
                        if artifact.metadata.role() == "case-activity-observations" {
                            report = Some(serde_json::from_slice::<Value>(&artifact.read_bytes(plan.limits.report_bytes, &NeverCancel)?).unwrap());
                        }
                        Ok(())
                    },
                })?;
                assert_eq!(result.summary.expectation_match,expected);
                let report = report.unwrap();
                assert_eq!(report.as_array().unwrap().len(), 2);
                assert_eq!(report[0]["expectation_match"], "pass");
                assert_eq!(report[1]["expectation_match"], if population == 2 { "pass" } else { "unknown" });
            }
            let wrong=assurance::ActivityAdmission{case_manifest:cases,case_sha256:&"0".repeat(64),specification,review};
            let selection=[assurance::CaseActivities{case_id:"fixture",specification,reader:&sources,admission:Some(&wrong),experiments:&experiments,native:&[]}];
            assert!(assurance::execute_case_manifest_with_activities(cases,&sources,&[],&selection,plan.limits,&NeverCancel,assurance::CaseOutput{store:&build::PayloadStore::memory(),observe:&mut |_|Ok(()),evidence:&mut |_, _|Ok(())}).is_err());Ok(())
        }))))
    }).unwrap();
}

fn with_activity_population<T>(
    count: usize,
    use_population: impl FnOnce(
        &ArtifactRef<'_>,
        &dyn ArtifactReader,
        &[assurance::CaseActivities<'_>],
        &Limits,
        &std::cell::Cell<usize>,
        &build::ProviderRegistry<'_>,
    ) -> Result<T>,
) -> Result<T> {
    with_fixture(
        "identity",
        "identity",
        false,
        None,
        |_| {},
        |plan, bytes, reader, registry, calls| {
            let case = case(plan, "fixture", None, json!([]), None);
            let case_sha = sha256(&serde_json::to_vec(&case).unwrap());
            let manifest = serde_json::to_vec(&json!({
            "format":"regen.case-manifest/1", "case_matching":"complete finite real activity population",
            "actual_results":[], "cases":[case],
        })).unwrap();
            let binding = |id, role, bytes: &[u8]| {
                ArtifactStorage::capture(
                    id,
                    role,
                    "application/json",
                    BindingStorage::new(
                        "urn:regen:contract:common:1",
                        "1.0.0",
                        build::COMMON_SCHEMA_SHA256,
                    )
                    .unwrap(),
                    bytes,
                )
                .unwrap()
            };
            let cases = binding("cases", "case-manifest", &manifest);
            let experiment = binding("experiment", "experiment-manifest", bytes);
            let ids: Vec<_> = (0..count).map(|i| format!("identity-{i}")).collect();
            let spec = serde_json::to_vec(&json!({
            "format":"regen.case-activities/2", "case_manifest":cases, "case_sha256":case_sha,
            "activities":ids.iter().map(|id| assurance_activity(id,id,&experiment,plan,
                json!([{"dimension":"host_byte_round_trip","verdict":"pass"}]))).collect::<Vec<_>>(),
        })).unwrap();
            let specification = activity_specification("activities", &spec);
            let review_bytes =
                b"test-only exact population review; no qualification or external authority";
            let review = binding("review", "activity-review", review_bytes);
            let mut sources = BorrowedReader::default();
            sources.insert(&cases, &manifest)?;
            sources.insert(&specification, &spec)?;
            sources.insert(&review, review_bytes)?;
            sources.insert(&experiment, bytes)?;
            let sources = ActivitySources {
                source: &sources,
                inputs: reader,
            };
            with_platform(|platform| {
                cases.with_view(|cases| {
                    specification.with_view(|specification| {
                        review.with_view(|review| {
                            let admission = assurance::ActivityAdmission {
                                case_manifest: cases,
                                case_sha256: &case_sha,
                                specification,
                                review,
                            };
                            let experiments: Vec<_> = ids
                                .iter()
                                .map(|id| assurance::CaseExperiment {
                                    case_id: id,
                                    plan,
                                    manifest_bytes: bytes,
                                    request_id: id,
                                    reader,
                                    registry,
                                    platform,
                                })
                                .collect();
                            let selections = [assurance::CaseActivities {
                                case_id: "fixture",
                                specification,
                                reader: &sources,
                                admission: Some(&admission),
                                experiments: &experiments,
                                native: &[],
                            }];
                            use_population(
                                cases,
                                &sources,
                                &selections,
                                plan.limits,
                                calls,
                                registry,
                            )
                        })
                    })
                })
            })
        },
    )
}

#[test]
fn many_real_activities_drain_evidence_and_deliver_one_complete_array() {
    const COUNT: usize = 256;
    with_activity_population(
        COUNT,
        |cases, reader, selections, limits, calls, registry| {
            let store =
                build::PayloadStore::memory_shared(limits, ByteLedger::new(limits.spool_bytes));
            registry.set_payload_store(store.clone());
            let mut delivered_bytes = 0u64;
            let mut peak = 0u64;
            let mut reports = 0usize;
            let complete = std::cell::RefCell::new(None);
            let mut observed = 0;
            let execution = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                selections,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store: &store,
                    evidence: &mut |id, artifact| {
                        assert_eq!(id, "fixture");
                        artifact.verify(&NeverCancel)?;
                        delivered_bytes += artifact.metadata.len();
                        peak = peak.max(store.retained_bytes()?);
                        if artifact.metadata.role() == "assurance-report" {
                            reports += 1;
                        }
                        if artifact.metadata.role() == "case-activity-observations" {
                            let bytes = artifact.read_bytes(limits.report_bytes, &NeverCancel)?;
                            let rows: Value = serde_json::from_slice(&bytes).unwrap();
                            let rows = rows.as_array().unwrap();
                            assert_eq!(rows.len(), COUNT);
                            for (i, row) in rows.iter().enumerate() {
                                assert_eq!(row["id"], format!("identity-{i}"));
                                assert_eq!(row["expectation_match"], "pass");
                                assert_eq!(row["actual_disposition"], "completed");
                                assert!(!row["evidence"].as_array().unwrap().is_empty());
                            }
                            *complete.borrow_mut() = Some(artifact.metadata.clone());
                        }
                        // Dropping each transferred owner drains its shared byte lease.
                        Ok(())
                    },
                    observe: &mut |row| {
                        assert_eq!(row.case_id, "fixture");
                        assert_eq!(row.expectation_match, Verdict::Pass);
                        let complete = complete.borrow();
                        assert!(complete.as_ref().unwrap().with_view(|binding| {
                            row.report.as_ref().unwrap().matches(binding)
                        }));
                        observed += 1;
                        Ok(())
                    },
                },
            )?;
            assert_eq!(calls.get(), COUNT);
            assert_eq!(reports, COUNT);
            assert_eq!(observed, 1);
            assert_eq!(execution.summary.required, 1);
            assert_eq!(execution.summary.matched, 1);
            assert_eq!(execution.summary.expectation_match, Verdict::Pass);
            assert!(complete.borrow().is_some());
            let former_ceiling = limits.report_bytes.min(limits.memory_bytes / 8);
            assert!(
                delivered_bytes > former_ceiling,
                "real cumulative artifacts must exceed former retention ceiling"
            );
            assert!(
                peak < former_ceiling,
                "draining destination must not retain cumulative payloads"
            );
            assert_eq!(store.retained_bytes()?, 0);
            assert_eq!(store.custody().retained_bytes()?, 0);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn evidence_destination_failure_keeps_prefix_and_prevents_later_activity_execution() {
    for (failed_role, expected_calls) in [
        ("assurance-report", 1),
        ("primary", 1),
        ("reconstructed", 1),
        ("case-activity-observations", 2),
    ] {
        with_activity_population(2, |cases, reader, selections, limits, calls, registry| {
            let store =
                build::PayloadStore::memory_shared(limits, ByteLedger::new(limits.spool_bytes));
            registry.set_payload_store(store.clone());
            let mut delivered = Vec::new();
            let mut observed = 0;
            let error = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                selections,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store: &store,
                    evidence: &mut |id, artifact| {
                        assert_eq!(id, "fixture");
                        if artifact.metadata.role() == failed_role
                            || artifact.metadata.id() == failed_role
                        {
                            return Err(Error::new(
                                Disposition::ProviderError,
                                "destination_write",
                                "owned evidence destination rejected append",
                            )
                            .at(37)
                            .in_phase(DiagnosticPhase::Output));
                        }
                        artifact.verify(&NeverCancel)?;
                        delivered.push(artifact.metadata.clone());
                        Ok(())
                    },
                    observe: &mut |_| {
                        observed += 1;
                        Ok(())
                    },
                },
            )
            .err()
            .expect("failed evidence delivery cannot return a successful summary");
            assert_eq!(error.disposition, Disposition::ProviderError);
            assert_eq!(error.code, "destination_write");
            assert_eq!(error.message, "owned evidence destination rejected append");
            assert_eq!(error.phase, DiagnosticPhase::Output);
            assert_eq!(error.offset, Some(37));
            assert_eq!(
                calls.get(),
                expected_calls,
                "no later real forward operation may execute"
            );
            assert_eq!(observed, 0);
            assert!(
                !delivered
                    .iter()
                    .any(|a| a.role() == failed_role || a.id() == failed_role)
            );
            assert!(
                !delivered
                    .iter()
                    .any(|a| a.role() == "case-activity-observations")
            );
            assert_eq!(store.retained_bytes()?, 0);
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn fixture_evidence_delivery_failure_cannot_match_an_expected_provider_error() {
    for (mode, failed_output) in [
        ("identity", "assurance-report"),
        ("identity", "primary"),
        ("identity", "reconstructed"),
        ("malformed", "assurance-report"),
    ] {
        with_fixture(mode, "identity", false, None, |_| {}, |plan, bytes, reader, registry, calls| {
            let manifest = serde_json::to_vec(&json!({
                "format":"regen.case-manifest/1", "case_matching":"destination errors are not fixture results",
                "actual_results":[], "cases":[
                    case(plan, "first", Some("provider_error"), json!([]), None),
                    case(plan, "later", Some("completed"), json!([]), None),
                ],
            })).unwrap();
            let binding = ArtifactStorage::capture(
                "cases", "case-manifest", "application/json",
                BindingStorage::new("urn:regen:contract:common:1", "1.0.0", build::COMMON_SCHEMA_SHA256)?,
                &manifest,
            )?;
            let mut sources = BorrowedReader::default();
            sources.insert(&binding, &manifest)?;
            let mut delivered = 0;
            let mut observed = 0;
            let error = with_platform(|platform| binding.with_view(|binding| {
                let experiments = ["first", "later"].map(|id| assurance::CaseExperiment {
                    case_id: id, plan, manifest_bytes: bytes, request_id: id, reader, registry, platform,
                });
                assurance::execute_case_manifest(
                    binding, &sources, &experiments, plan.limits, &NeverCancel,
                    assurance::CaseOutput {
                        store: &build::PayloadStore::memory(),
                        evidence: &mut |id, artifact| {
                            assert_eq!(id, "first", "no later case may run");
                            if mode == "malformed" || artifact.metadata.role() == failed_output || artifact.metadata.id() == failed_output {
                                return Err(Error::new(Disposition::ProviderError, "fixture_destination", "original destination error")
                                    .at(91).in_phase(DiagnosticPhase::Output));
                            }
                            artifact.verify(&NeverCancel)?;
                            delivered += 1;
                            Ok(())
                        },
                        observe: &mut |_| { observed += 1; Ok(()) },
                    },
                )
            })).err().expect("consumer failure is not a matched provider-error expectation");
            assert_eq!(error.disposition, Disposition::ProviderError);
            assert_eq!(error.code, "fixture_destination");
            assert_eq!(error.message, "original destination error");
            assert_eq!(error.phase, DiagnosticPhase::Output);
            assert_eq!(error.offset, Some(91));
            assert_eq!(calls.get(), 1);
            assert_eq!(observed, 0);
            assert_eq!(delivered > 0, mode == "identity");
            Ok(())
        }).unwrap();
    }
}

#[test]
fn complete_corpus_admission_precedes_every_provider_and_delivery() {
    for fault in [
        "late_duplicate",
        "late_input",
        "unknown_selection",
        "late_root_field",
        "wrong_format",
    ] {
        with_fixture("identity", "identity", false, None, |_| {}, |plan, bytes, reader, registry, calls| {
            let mut rows = vec![
                case(plan, "first", Some("completed"), json!([]), None),
                case(plan, "later", Some("completed"), json!([]), None),
            ];
            if fault == "late_duplicate" { rows[1]["id"] = json!("first"); }
            if fault == "late_input" { rows[1]["profile"] = json!("unselected-profile"); }
            let mut value = json!({"format":"regen.case-manifest/1", "case_matching":"whole population before effects",
                "actual_results":[], "cases":rows});
            if fault == "late_root_field" { value["zz-unknown"] = json!(true); }
            if fault == "wrong_format" { value["format"] = json!("regen.case-manifest/999"); }
            let manifest = serde_json::to_vec(&value).unwrap();
            let binding = ArtifactStorage::capture("cases", "case-manifest", "application/json",
                BindingStorage::new("urn:regen:contract:common:1", "1.0.0", build::COMMON_SCHEMA_SHA256)?, &manifest)?;
            let mut sources = BorrowedReader::default(); sources.insert(&binding, &manifest)?;
            let store = build::PayloadStore::memory();
            let (mut delivered, mut observed) = (0, 0);
            let result = with_platform(|platform| binding.with_view(|binding| {
                let ids = if fault == "unknown_selection" { &["first", "later", "absent"][..] } else { &["first", "later"][..] };
                let experiments: Vec<_> = ids.iter().map(|id| assurance::CaseExperiment {
                    case_id: id, plan, manifest_bytes: bytes, request_id: id, reader, registry, platform,
                }).collect();
                assurance::execute_case_manifest(binding, &sources, &experiments, plan.limits, &NeverCancel,
                    assurance::CaseOutput { store: &store,
                        evidence: &mut |_, _| { delivered += 1; Ok(()) },
                        observe: &mut |_| { observed += 1; Ok(()) } })
            }));
            assert_eq!(result.err().expect("invalid complete population").disposition, Disposition::InvalidInput, "{fault}");
            assert_eq!(calls.get(), 0, "{fault}: provider ran before complete admission");
            assert_eq!((delivered, observed), (0, 0), "{fault}: rejected population exposed a successful prefix");
            assert_eq!(store.retained_bytes()?, 0);
            Ok(())
        }).unwrap();
    }
}

#[test]
fn later_activity_specification_is_admitted_before_an_earlier_experiment_runs() {
    with_fixture("identity", "identity", false, None, |_| {}, |plan, bytes, reader, registry, calls| {
        let manifest = serde_json::to_vec(&json!({"format":"regen.case-manifest/1", "case_matching":"all selected activity specs before effects",
            "actual_results":[], "cases":[case(plan,"first",Some("completed"),json!([]),None),case(plan,"late",None,json!([]),None)]})).unwrap();
        let profile = BindingStorage::new("urn:regen:contract:common:1", "1.0.0", build::COMMON_SCHEMA_SHA256)?;
        let cases = ArtifactStorage::capture("cases", "case-manifest", "application/json", profile.clone(), &manifest)?;
        let spec = activity_specification("late-spec",b"{}");
        let mut sources = BorrowedReader::default(); sources.insert(&cases, &manifest)?; sources.insert(&spec, b"{}")?;
        let (mut delivered, mut observed) = (0, 0);
        let result = with_platform(|platform| cases.with_view(|cases| spec.with_view(|spec| {
            let experiments = [assurance::CaseExperiment { case_id:"first", plan, manifest_bytes:bytes,
                request_id:"first", reader, registry, platform }];
            let activities = [assurance::CaseActivities { case_id:"late", specification:spec,
                reader:&sources, admission:None, experiments:&[], native:&[] }];
            assurance::execute_case_manifest_with_activities(cases,&sources,&experiments,&activities,plan.limits,&NeverCancel,
                assurance::CaseOutput { store:&build::PayloadStore::memory(),
                    evidence:&mut |_,_| {delivered+=1;Ok(())}, observe:&mut |_| {observed+=1;Ok(())} })
        })));
        assert_eq!(result.err().expect("invalid late activity specification").disposition, Disposition::InvalidInput);
        assert_eq!(calls.get(),0,"late activity admission must precede all provider calls");
        assert_eq!((delivered,observed),(0,0));
        Ok(())
    }).unwrap();
}

#[test]
fn oversized_late_review_rejects_before_any_provider_or_delivery() {
    with_fixture("identity", "identity", false, None, |_| {}, |plan, bytes, reader, registry, calls| {
        let late = case(plan, "late", None, json!([]), None);
        let case_sha = sha256(&serde_json::to_vec(&late).unwrap());
        let manifest = serde_json::to_vec(&json!({"format":"regen.case-manifest/1","case_matching":"all review control bounds before effects",
            "actual_results":[],"cases":[case(plan,"first",Some("completed"),json!([]),None),late]})).unwrap();
        let binding = |id,role,body:&[u8]| ArtifactStorage::capture(id,role,"application/json",
            BindingStorage::new("urn:regen:contract:common:1","1.0.0",build::COMMON_SCHEMA_SHA256).unwrap(),body).unwrap();
        let cases = binding("cases","case-manifest",&manifest);
        let experiment = binding("experiment","experiment-manifest",bytes);
        let spec = serde_json::to_vec(&json!({"format":"regen.case-activities/2","case_manifest":cases,"case_sha256":case_sha,
            "activities":[assurance_activity("identity","late",&experiment,plan,json!([]))]})).unwrap();
        let specification = activity_specification("late-spec",&spec);
        let review_bytes = vec![b'x'; usize::try_from(plan.limits.control_bytes).unwrap()+1];
        let review = binding("review","activity-review",&review_bytes);
        let mut sources = BorrowedReader::default(); sources.insert(&cases,&manifest)?;
        sources.insert(&specification,&spec)?;sources.insert(&review,&review_bytes)?;
        let (mut delivered,mut observed)=(0,0);
        let result=with_platform(|platform|cases.with_view(|cases|specification.with_view(|specification|review.with_view(|review|{
            let admission=assurance::ActivityAdmission{case_manifest:cases,case_sha256:&case_sha,specification,review};
            let first=[assurance::CaseExperiment{case_id:"first",plan,manifest_bytes:bytes,request_id:"first",reader,registry,platform}];
            let experiments=[assurance::CaseExperiment{case_id:"identity",plan,manifest_bytes:bytes,request_id:"late",reader,registry,platform}];
            let activities=[assurance::CaseActivities{case_id:"late",specification,reader:&sources,admission:Some(&admission),experiments:&experiments,native:&[]}];
            assurance::execute_case_manifest_with_activities(cases,&sources,&first,&activities,plan.limits,&NeverCancel,
                assurance::CaseOutput{store:&build::PayloadStore::memory(),evidence:&mut |_,_|{delivered+=1;Ok(())},observe:&mut |_|{observed+=1;Ok(())}})
        }))));
        assert_eq!(result.err().expect("oversized reviewed control").disposition,Disposition::LimitExceeded);
        assert_eq!(calls.get(),0,"late review limit must be admitted before any provider");
        assert_eq!((delivered,observed),(0,0));
        Ok(())
    }).unwrap();
}

#[cfg(all(feature = "executable", target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires explicit parent fixture preparation; run serially"]
fn native_parser_wire_evidence_and_host_stage_override_and_empty_mapping_loss() {
    let root = std::path::PathBuf::from(
        std::env::var_os("REGEN_EXECUTABLE_CASES")
            .expect("parent must prepare explicit disposable native fixture root"),
    );
    for mode in ["parser-wire", "parser-forged-phase", "mapping-empty"] {
        let descriptor = std::fs::read(root.join(format!("{mode}.descriptor.json"))).unwrap();
        let registration = std::fs::read(root.join(format!("{mode}.registration.json"))).unwrap();
        let storage =
            build::executable::DescriptorStorage::from_json(&descriptor, &Limits::bounded())
                .unwrap();
        storage.with_view(|descriptor_view| {
            let native = build::executable::ExecutableProvider::new(
                descriptor_view,
                &registration,
                &descriptor,
                &Limits::bounded(),
            )
            .unwrap();
            let schema = std::fs::read(root.join("mapping-results.schema.json")).unwrap();
            let mapping = Mapping {
                stage: if mode == "mapping-empty" {
                    "mapping-comparator"
                } else {
                    "native-parser"
                },
                result_schema: (mode == "mapping-empty").then_some(schema.as_slice()),
                native: Some(&native),
            };
            if mode == "parser-forged-phase" {
                with_fixture(
                    "malformed",
                    "identity",
                    false,
                    Some(mapping),
                    |_| {},
                    |plan, bytes, reader, registry, _| {
                        let case = case(
                            plan,
                            "fixture",
                            Some("invalid_input"),
                            json!([{"dimension":"format_validity","verdict":"fail"}]),
                            None,
                        );
                        let (result, observations, evidence) =
                            execute_case(plan, bytes, reader, registry, case)?;
                        assert_eq!(result.summary.expectation_match, Verdict::Fail);
                        assert_eq!(
                            observations[0].validation_failure.as_ref().unwrap().stage,
                            "forward_output_format_validity"
                        );
                        assert!(
                            evidence
                                .iter()
                                .any(|a| a.metadata.role() == "process-observation")
                        );
                        let failure = observations[0].validation_failure.as_ref().unwrap();
                        registry.provider_diagnostics().with_records(|records| {
                            let record = records
                                .iter()
                                .find(|record| record.stage == "forward_output_format_validity")
                                .unwrap();
                            assert_eq!(
                                record.invocation_sha256.as_deref(),
                                Some(failure.invocation_sha256.as_str())
                            );
                            assert_eq!(record.invocation_identity, "executable_invoke_written");
                            assert_eq!(
                                record.invocation_sha256.as_deref(),
                                native
                                    .observation()
                                    .as_ref()
                                    .unwrap()
                                    .invocation_sha256
                                    .as_deref()
                            );
                        });
                        Ok(())
                    },
                )
                .unwrap();
            } else {
                run_configured(
                    if mode == "mapping-empty" {
                        "excluded-identity"
                    } else {
                        "identity"
                    },
                    "identity",
                    false,
                    Some(mapping),
                    |evaluation| {
                        if mode == "mapping-empty" {
                            assert!(
                                evaluation
                                    .coverage
                                    .iter()
                                    .all(|row| row.policy_authorization == Verdict::Unknown
                                        && !row.complete_for_policy)
                            );
                            return;
                        }
                        let mut captures = 0;
                        for process in evaluation
                            .evidence
                            .iter()
                            .filter(|a| a.metadata.role() == "process-observation")
                        {
                            let process: Value = serde_json::from_slice(
                                process
                                    .read_bytes(16_777_216, &regen_core::NeverCancel)
                                    .unwrap()
                                    .as_ref(),
                            )
                            .unwrap();
                            let stderr = process["stderr_utf8_lossy"].as_str().unwrap();
                            if let Some(hex) = stderr
                                .lines()
                                .find_map(|line| line.strip_prefix("fixture-invocation-hex:"))
                            {
                                let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
                                assert!(remainder.is_empty(), "partial native wire hex byte");
                                let wire: Vec<u8> = pairs
                                    .iter()
                                    .map(|pair| {
                                        u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16)
                                            .unwrap()
                                    })
                                    .collect();
                                let evidence = evaluation
                                    .evidence
                                    .iter()
                                    .find(|a| {
                                        a.metadata.role() == "invocation"
                                            && a.metadata.digest() == sha256(&wire)
                                    })
                                    .expect(
                                        "actual transmitted parser invocation must be retained",
                                    );
                                assert_eq!(
                                    evidence
                                        .read_bytes(16_777_216, &regen_core::NeverCancel)
                                        .unwrap()
                                        .as_ref(),
                                    wire
                                );
                                assert_eq!(
                                    process["invocation_sha256"],
                                    sha256(&wire),
                                    "actual digest is the literal completely written INVOKE object"
                                );
                                let invocation: Value = serde_json::from_slice(&wire).unwrap();
                                assert_eq!(invocation["limits"], process["effective_limits"]);
                                captures += 1;
                            }
                        }
                        assert_eq!(
                            captures, 3,
                            "original/F-output/reconstruction parser captures"
                        );
                    },
                )
                .unwrap();
            }
        });
    }
}

#[test]
fn implementation_oracle_fixture_consumption_is_held_without_actual_binding() {
    with_fixture(
        "implementation-oracle",
        "identity",
        false,
        None,
        |_| {},
        |plan, bytes, reader, registry, _| {
            let case = case(
                plan,
                "fixture",
                Some("completed"),
                json!([{"dimension":"forward_domain_validation","verdict":"pass"}]),
                Some(b"false"),
            );
            let (result, _, _) = execute_case(plan, bytes, reader, registry, case)?;
            assert_eq!(result.summary.expectation_match, Verdict::Unknown);
            assert_eq!(result.summary.incomplete, 1);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn rejected_transform_retains_only_complete_schema_admitted_reports() {
    for (mode, expected_roles, rejected) in [
        (
            "failure-report",
            vec!["dispositions", "output-inventory", "provenance"],
            false,
        ),
        (
            "failure-incomplete-report",
            vec!["dispositions", "output-inventory"],
            false,
        ),
        ("failure-invalid-report", vec![], true),
    ] {
        with_fixture(
            mode,
            "identity",
            false,
            None,
            |_| {},
            |plan, manifest, reader, registry, _| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    "failure-report-case",
                    reader,
                    registry,
                    &NeverCancel,
                );
                assert_eq!(
                    attempt.result.err().unwrap().disposition,
                    Disposition::DependencyIncomplete
                );
                let evidence = attempt.rejection_evidence;
                assert!(
                    !evidence
                        .iter()
                        .any(|artifact| artifact.metadata.id() == "primary")
                );
                let mut roles: Vec<_> = evidence
                    .iter()
                    .filter(|artifact| {
                        ["dispositions", "output-inventory", "provenance"]
                            .contains(&artifact.metadata.role())
                    })
                    .map(|artifact| artifact.metadata.role())
                    .collect();
                roles.sort_unstable();
                assert_eq!(roles, expected_roles, "{mode}");
                let receipt: Value = serde_json::from_slice(
                    evidence
                        .iter()
                        .find(|artifact| artifact.metadata.role() == "invocation-report-evidence")
                        .unwrap()
                        .read_bytes(16_777_216, &regen_core::NeverCancel)
                        .unwrap()
                        .as_ref(),
                )
                .unwrap();
                assert_eq!(receipt["disposition"], "dependency_incomplete");
                assert_eq!(!receipt["report_admission_failure"].is_null(), rejected);
                assert!(
                    evidence
                        .iter()
                        .any(|artifact| artifact.metadata.role() == "invocation"
                            && artifact.metadata.digest()
                                == receipt["invocation"]["sha256"].as_str().unwrap())
                );
                for report in receipt["reports"].as_array().unwrap() {
                    assert!(evidence.iter().any(|artifact| artifact.metadata.id()
                        == report["id"].as_str().unwrap()
                        && artifact.metadata.digest() == report["sha256"].as_str().unwrap()));
                }
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn failed_zero_output_parser_retains_bound_report_without_running_forward() {
    with_fixture(
        "parser-failure-report",
        "identity",
        false,
        None,
        |_| {},
        |plan, manifest, reader, registry, forward_calls| {
            let attempt = assurance::evaluate_bound_observed(
                plan,
                manifest,
                "parser-prefix-case",
                reader,
                registry,
                &NeverCancel,
            );
            let error = attempt.result.err().unwrap();
            assert_eq!(error.disposition, Disposition::InvalidInput);
            assert_eq!(error.code, "original_format_validity");
            assert_eq!(forward_calls.get(), 0);
            let reports: Vec<_> = attempt
                .rejection_evidence
                .iter()
                .filter(|artifact| artifact.metadata.role() == "dispositions")
                .collect();
            assert_eq!(reports.len(), 1);
            assert_eq!(
                reports[0]
                    .read_bytes(16_777_216, &regen_core::NeverCancel)
                    .unwrap()
                    .as_ref(),
                b"[]"
            );
            let receipt: Value = serde_json::from_slice(
                attempt
                    .rejection_evidence
                    .iter()
                    .find(|artifact| artifact.metadata.role() == "invocation-report-evidence")
                    .unwrap()
                    .read_bytes(16_777_216, &regen_core::NeverCancel)
                    .unwrap()
                    .as_ref(),
            )
            .unwrap();
            let invocation = attempt
                .rejection_evidence
                .iter()
                .find(|artifact| {
                    artifact.metadata.digest() == receipt["invocation"]["sha256"].as_str().unwrap()
                })
                .unwrap();
            let invocation: Value = serde_json::from_slice(
                invocation
                    .read_bytes(16_777_216, &regen_core::NeverCancel)
                    .unwrap()
                    .as_ref(),
            )
            .unwrap();
            assert_eq!(invocation["operation"]["operation"], "parse");
            assert_eq!(invocation["expected_outputs"][0]["maximum"], 0);
            assert_eq!(invocation["inputs"][0]["id"], "original");
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn whole_experiment_timeout_keeps_completed_schema_admitted_failure_evidence() {
    for (mode, expected_reports) in [("failure-timeout-report", 3), ("parser-timeout-report", 1)] {
        with_fixture(
            mode,
            "identity",
            false,
            None,
            |plan| {
                plan["limits"]["wall_ms"] = json!(10_000);
            },
            |plan, manifest, reader, registry, _| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    "expired-evidence",
                    reader,
                    registry,
                    &NeverCancel,
                );
                assert_eq!(
                    attempt.result.err().unwrap().disposition,
                    Disposition::Timeout
                );
                let reports: Vec<_> = attempt
                    .rejection_evidence
                    .iter()
                    .filter(|artifact| {
                        ["dispositions", "output-inventory", "provenance"]
                            .contains(&artifact.metadata.role())
                    })
                    .collect();
                assert_eq!(reports.len(), expected_reports, "{mode}");
                assert!(
                    !attempt
                        .rejection_evidence
                        .iter()
                        .any(|artifact| artifact.metadata.id() == "primary")
                );
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn empty_branch_inventory_retains_its_version_and_never_claims_preservation() {
    with_fixture(
        "empty-branches",
        "identity",
        false,
        None,
        |_| {},
        |plan, manifest, reader, registry, _| {
            let evaluation = assurance::evaluate_bound_observed(
                plan,
                manifest,
                "empty-branches",
                reader,
                registry,
                &NeverCancel,
            )
            .result?;
            let measurement = evaluation
                .measurements
                .iter()
                .find(|m| m.artifact.id() == "original" && m.universe == Universe::ProgramBranches)
                .expect("selected empty universe remains in the denominator");
            assert_eq!(measurement.universe_version, "2.1.0");
            assert_eq!(measurement.total, 0);
            assert_eq!(measurement.preserved, 0);
            assert_eq!(measurement.verdict, Verdict::NotApplicable);
            let proof = measurement.empty_inventory.as_ref().unwrap();
            let proof = evaluation
                .evidence
                .iter()
                .find(|a| proof.with_view(|p| a.metadata.matches(p)))
                .unwrap();
            let proof: Value = serde_json::from_slice(
                proof
                    .read_bytes(16_777_216, &regen_core::NeverCancel)
                    .unwrap()
                    .as_ref(),
            )
            .unwrap();
            assert_eq!(proof["comparison_artifacts"][0]["id"], "original");
            for role in [
                "source-units",
                "dispositions",
                "experiment-manifest",
                "empty-inventories",
                "invocation",
            ] {
                assert!(
                    proof["evidence"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|a| a["role"] == role),
                    "{role}"
                );
            }
            let coverage = evaluation
                .coverage
                .iter()
                .find(|c| c.artifact == "original" && c.universe == Universe::ProgramBranches)
                .unwrap();
            assert!(coverage.accounted && coverage.complete_for_policy);
            assert!(!coverage.full_preservation);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn empty_branch_inventory_does_not_mask_checked_nonempty_preservation() {
    for checked in [false, true] {
        run_configured(
            "empty-branches",
            "identity",
            false,
            checked.then_some(Mapping {
                stage: "mapping-comparator",
                result_schema: None,
                #[cfg(feature = "executable")]
                native: None,
            }),
            |evaluation| {
                let empty = evaluation
                    .measurements
                    .iter()
                    .find(|m| m.universe == Universe::ProgramBranches)
                    .unwrap();
                assert_eq!(
                    (empty.total, empty.preserved, empty.verdict),
                    (0, 0, Verdict::NotApplicable)
                );
                assert!(
                    !evaluation
                        .coverage
                        .iter()
                        .find(|c| c.universe == Universe::ProgramBranches)
                        .unwrap()
                        .full_preservation
                );
                let syntax = evaluation
                    .measurements
                    .iter()
                    .find(|m| m.universe == Universe::Syntax)
                    .unwrap();
                assert_eq!(
                    syntax.verdict,
                    if checked {
                        Verdict::Pass
                    } else {
                        Verdict::Unknown
                    }
                );
                let aggregate = evaluation
                    .dimensions
                    .iter()
                    .find(|d| d.dimension == Dimension::StructuralPreservation)
                    .unwrap();
                assert_eq!(
                    aggregate.verdict,
                    if checked {
                        Verdict::Pass
                    } else {
                        Verdict::Unknown
                    }
                );
            },
        )
        .unwrap();
    }
}

#[test]
fn omitted_replayed_or_duplicate_empty_inventories_reject_before_forward() {
    for (mode, code) in [
        ("empty-missing", "inventory_missing"),
        ("empty-replay", "empty_inventory_binding"),
        ("empty-config", "empty_inventory_binding"),
        ("empty-duplicate", "empty_inventory"),
    ] {
        with_fixture(
            mode,
            "identity",
            false,
            None,
            |_| {},
            |plan, manifest, reader, registry, forward_calls| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    mode,
                    reader,
                    registry,
                    &NeverCancel,
                );
                assert_eq!(
                    attempt
                        .result
                        .err()
                        .expect("invalid zero evidence must reject")
                        .code,
                    code,
                    "{mode}"
                );
                assert_eq!(forward_calls.get(), 0);
                Ok(())
            },
        )
        .unwrap();
    }
}

fn assert_completed_host_rejection(
    attempt: &assurance::AssuranceAttempt,
    code: &str,
    stage: &str,
    phase: DiagnosticPhase,
    operation: &str,
    input: &str,
    report_roles: &[&str],
) {
    let error = attempt
        .result
        .as_ref()
        .err()
        .expect("host must reject completed stage");
    assert_eq!(error.code, code);
    assert_eq!(error.phase, phase);
    let artifacts = &attempt.rejection_evidence;
    assert!(
        !artifacts
            .iter()
            .any(|a| ["primary", "reconstructed"].contains(&a.metadata.id()))
    );
    for artifact in artifacts {
        let bytes = artifact
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap();
        assert_eq!(artifact.metadata.digest(), sha256(&bytes));
        assert_eq!(artifact.metadata.len(), bytes.len() as u64);
    }
    let failure: assurance::metadata::ValidationFailure = serde_json::from_slice(
        artifacts
            .iter()
            .find(|a| a.metadata.role() == "host-validation-failure")
            .expect("host owns the rejection binding")
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
    )
    .unwrap();
    assert_eq!(failure.stage, stage);
    assert_eq!(failure.phase, phase);
    let invocation = artifacts
        .iter()
        .find(|a| {
            a.metadata.role() == "invocation" && a.metadata.digest() == failure.invocation_sha256
        })
        .expect("failure binds the actual rejected stage invocation");
    let invocation: Value = serde_json::from_slice(
        invocation
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
    )
    .unwrap();
    assert_eq!(invocation["operation"]["operation"], operation);
    assert_eq!(invocation["inputs"][0]["id"], input);
    let receipt: Value = artifacts
        .iter()
        .filter(|a| a.metadata.role() == "invocation-report-evidence")
        .map(|a| {
            serde_json::from_slice::<Value>(
                a.read_bytes(16_777_216, &regen_core::NeverCancel)
                    .unwrap()
                    .as_ref(),
            )
            .unwrap()
        })
        .find(|r| r["invocation"]["sha256"] == failure.invocation_sha256)
        .expect("host rejection binds all retained stage reports");
    assert_eq!(
        receipt["disposition"], "completed",
        "provider really completed; host did not accept"
    );
    assert_eq!(receipt["report_admission_failure"]["code"], code);
    let mut actual_roles = Vec::new();
    for report in receipt["reports"].as_array().unwrap() {
        let artifact = artifacts
            .iter()
            .find(|a| {
                a.metadata.id() == report["id"].as_str().unwrap()
                    && a.metadata.digest() == report["sha256"].as_str().unwrap()
            })
            .expect("receipt must bind actual retained report bytes, not fabricated identities");
        actual_roles.push(artifact.metadata.role());
    }
    actual_roles.sort_unstable();
    let mut expected = report_roles.to_vec();
    expected.sort_unstable();
    assert_eq!(actual_roles, expected);
}

#[test]
fn completed_extractor_ownership_rejections_retain_actual_reports_at_each_host_stage() {
    for (mode, stage, phase, input, forward_count) in [
        (
            "extractor-wrong-owner",
            "extractor",
            DiagnosticPhase::Input,
            "original",
            0,
        ),
        (
            "output-extractor-wrong-owner",
            "output-extractor",
            DiagnosticPhase::Output,
            "primary",
            1,
        ),
        (
            "reconstruction-extractor-wrong-owner",
            "reconstruction-extractor",
            DiagnosticPhase::Output,
            "reconstructed",
            1,
        ),
    ] {
        with_fixture(
            mode,
            "identity",
            false,
            None,
            |_| {},
            |plan, manifest, reader, registry, calls| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    mode,
                    reader,
                    registry,
                    &NeverCancel,
                );
                assert_completed_host_rejection(
                    &attempt,
                    "span_artifact",
                    stage,
                    phase,
                    "index",
                    input,
                    &["source-units"],
                );
                assert_eq!(calls.get(), forward_count);
                let units = attempt
                    .rejection_evidence
                    .iter()
                    .find(|a| a.metadata.id() == format!("{stage}-source-units"))
                    .unwrap();
                let units: Value = serde_json::from_slice(
                    units
                        .read_bytes(16_777_216, &regen_core::NeverCancel)
                        .unwrap()
                        .as_ref(),
                )
                .unwrap();
                assert_eq!(units[0]["span"]["artifact_id"], "foreign-owner");
                if forward_count == 1 {
                    for role in ["output-inventory", "dispositions", "provenance"] {
                        assert!(
                            attempt
                                .rejection_evidence
                                .iter()
                                .any(|a| a.metadata.role() == role)
                        );
                    }
                }
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn completed_empty_inventory_rejections_retain_exact_zero_evidence_and_input_phase() {
    for (mode, code) in [
        ("empty-missing", "inventory_missing"),
        ("empty-replay", "empty_inventory_binding"),
        ("empty-config", "empty_inventory_binding"),
        ("empty-duplicate", "empty_inventory"),
    ] {
        with_fixture(
            mode,
            "identity",
            false,
            None,
            |_| {},
            |plan, manifest, reader, registry, calls| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    mode,
                    reader,
                    registry,
                    &NeverCancel,
                );
                let roles = if mode == "empty-missing" {
                    vec!["source-units"]
                } else {
                    vec!["source-units", "empty-inventories"]
                };
                assert_completed_host_rejection(
                    &attempt,
                    code,
                    "extractor",
                    DiagnosticPhase::Input,
                    "index",
                    "original",
                    &roles,
                );
                assert_eq!(calls.get(), 0);
                if mode != "empty-missing" {
                    let zero: Value = serde_json::from_slice(
                        attempt
                            .rejection_evidence
                            .iter()
                            .find(|a| a.metadata.role() == "empty-inventories")
                            .unwrap()
                            .read_bytes(16_777_216, &regen_core::NeverCancel)
                            .unwrap()
                            .as_ref(),
                    )
                    .unwrap();
                    assert_eq!(zero["universes"][0]["universe_version"], "2.1.0");
                    if mode == "empty-replay" {
                        assert_eq!(zero["artifact"]["sha256"], sha256(b"true"));
                    }
                    if mode == "empty-config" {
                        assert_eq!(zero["configuration"]["sha256"], sha256(b"stale"));
                    }
                    if mode == "empty-duplicate" {
                        assert_eq!(zero["universes"].as_array().unwrap().len(), 2);
                    }
                }
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn completed_forward_inventory_resource_provenance_and_reconciliation_rejections_keep_reports() {
    for (mode, code, stage, phase) in [
        (
            "completed-inventory-request",
            "output_inventory_binding",
            "forward_inventory",
            DiagnosticPhase::Output,
        ),
        (
            "completed-inventory-output",
            "output_inventory_binding",
            "forward_inventory",
            DiagnosticPhase::Output,
        ),
        (
            "completed-disclosure-resource",
            "span_artifact",
            "forward_inventory",
            DiagnosticPhase::Output,
        ),
        // A real prebound structural resource must pass inventory/disclosure
        // admission, then fail the deliberately incomplete disposition ledger.
        // Passing only plan.inputs to disclosure validation fails this earlier.
        (
            "completed-bound-resource",
            "disposition_count",
            "structural_reconciliation",
            DiagnosticPhase::Comparison,
        ),
        (
            "completed-provenance-invocation",
            "provenance_invocation",
            "structural_reconciliation",
            DiagnosticPhase::Comparison,
        ),
        (
            "completed-provenance-owner",
            "span_artifact",
            "structural_reconciliation",
            DiagnosticPhase::Comparison,
        ),
        (
            "completed-disposition-count",
            "disposition_count",
            "structural_reconciliation",
            DiagnosticPhase::Comparison,
        ),
    ] {
        with_fixture(
            mode,
            "identity",
            false,
            None,
            |_| {},
            |plan, manifest, reader, registry, calls| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    mode,
                    reader,
                    registry,
                    &NeverCancel,
                );
                assert_completed_host_rejection(
                    &attempt,
                    code,
                    stage,
                    phase,
                    "transform",
                    "original",
                    &["output-inventory", "dispositions", "provenance"],
                );
                assert_eq!(calls.get(), 1);
                if mode == "completed-bound-resource" {
                    assert!(
                        attempt
                            .rejection_evidence
                            .iter()
                            .any(|a| a.metadata.id() == "extractor-1-source-units")
                    );
                    let inventory: Value = serde_json::from_slice(
                        attempt
                            .rejection_evidence
                            .iter()
                            .find(|a| a.metadata.role() == "output-inventory")
                            .unwrap()
                            .read_bytes(16_777_216, &regen_core::NeverCancel)
                            .unwrap()
                            .as_ref(),
                    )
                    .unwrap();
                    assert_eq!(
                        inventory["disclosures"][0]["source"]["artifact_id"],
                        "included-source"
                    );
                    assert_eq!(
                        inventory["disclosures"][0]["source"]["sha256"],
                        sha256(b"false")
                    );
                }
                if stage == "structural_reconciliation" {
                    for id in [
                        "extractor-source-units",
                        "output-extractor-source-units",
                        "reconstruction-extractor-source-units",
                        "comparator-comparison",
                    ] {
                        assert!(
                            attempt
                                .rejection_evidence
                                .iter()
                                .any(|a| a.metadata.id() == id),
                            "{id}"
                        );
                    }
                }
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn inverse_cannot_reopen_a_bound_structural_source_with_distinct_bytes() {
    with_fixture(
        "bound-resource-inverse",
        "identity",
        false,
        None,
        |plan| {
            let nodes = plan["nodes"].as_array_mut().unwrap();
            let source =
                nodes.iter().find(|n| n["id"] == "forward").unwrap()["resources"]["resources"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["artifact"]["role"] == "structural-source")
                    .unwrap()
                    .clone();
            assert_ne!(source["artifact"]["sha256"], json!(sha256(b"false")));
            nodes.iter_mut().find(|n| n["id"] == "inverse").unwrap()["resources"]["resources"]
                .as_array_mut()
                .unwrap()
                .push(source);
        },
        |plan, manifest, reader, registry, calls| {
            let attempt = assurance::evaluate_bound_observed(
                plan,
                manifest,
                "inverse-bound-source",
                reader,
                registry,
                &NeverCancel,
            );
            assert_eq!(
                attempt
                    .result
                    .err()
                    .expect("original structural resource must be excluded")
                    .code,
                "inverse_source_leak"
            );
            assert_eq!(
                calls.get(),
                0,
                "reject leaked source context before any forward execution"
            );
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn assurance_reports_obey_selected_provider_units_on_completion_and_failure() {
    for mode in ["effective-report-completed", "effective-report-failed"] {
        with_fixture(
            mode,
            "identity",
            false,
            None,
            |_| {},
            |plan, manifest, reader, registry, calls| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    mode,
                    reader,
                    registry,
                    &NeverCancel,
                );
                let error = attempt
                    .result
                    .as_ref()
                    .err()
                    .expect("oversized report cannot establish successful assurance");
                assert_eq!(calls.get(), 1);
                assert!(
                    !attempt
                        .rejection_evidence
                        .iter()
                        .any(|a| a.metadata.role() == "audit")
                );
                if mode == "effective-report-completed" {
                    assert_eq!(error.disposition, Disposition::ProtocolError);
                } else {
                    assert_eq!(error.disposition, Disposition::DependencyIncomplete);
                    let receipt: Value = serde_json::from_slice(
                        attempt
                            .rejection_evidence
                            .iter()
                            .find(|a| a.metadata.role() == "invocation-report-evidence")
                            .unwrap()
                            .read_bytes(16_777_216, &regen_core::NeverCancel)
                            .unwrap()
                            .as_ref(),
                    )
                    .unwrap();
                    assert_eq!(
                        receipt["report_admission_failure"]["disposition"],
                        "protocol_error"
                    );
                }
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn completed_host_rejection_is_not_an_original_negative_fixture_or_property_pass() {
    for mode in [
        "extractor-wrong-owner",
        "empty-replay",
        "completed-inventory-request",
        "completed-provenance-invocation",
    ] {
        with_fixture(
            mode,
            "identity",
            false,
            None,
            |_| {},
            |plan, manifest, reader, registry, _| {
                let case = case(plan, "fixture", Some("invalid_input"), json!([]), None);
                let (_, observations, evidence) =
                    execute_case(plan, manifest, reader, registry, case)?;
                let row = &observations[0];
                assert_eq!(row.actual_disposition, Some(Disposition::InvalidInput));
                assert_eq!(row.expectation_match, Verdict::Fail);
                assert!(row.report.is_none());
                assert!(
                    row.properties.is_empty(),
                    "host admission rejection establishes no assurance property"
                );
                let failure = row
                    .validation_failure
                    .as_ref()
                    .expect("case retains host-selected stage");
                assert_ne!(failure.stage, "original_format_validity");
                assert!(evidence.iter().any(|a| a.metadata.role() == "invocation"
                    && a.metadata.digest() == failure.invocation_sha256));
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn completed_schema_invalid_stage_reports_are_not_promoted_to_rejection_evidence() {
    with_fixture(
        "completed-invalid-report",
        "identity",
        false,
        None,
        |_| {},
        |plan, manifest, reader, registry, calls| {
            let attempt = assurance::evaluate_bound_observed(
                plan,
                manifest,
                "invalid-completed-report",
                reader,
                registry,
                &NeverCancel,
            );
            assert!(attempt.result.is_err());
            assert_eq!(calls.get(), 1);
            assert!(!attempt.rejection_evidence.iter().any(|a| {
                ["output-inventory", "dispositions", "provenance"].contains(&a.metadata.role())
                    || ["primary", "reconstructed"].contains(&a.metadata.id())
            }));
            Ok(())
        },
    )
    .unwrap();
}

#[cfg(all(feature = "executable", target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires explicit parent fixture preparation; run serially"]
fn completed_host_rejection_retains_actual_native_parser_process() {
    let root = std::path::PathBuf::from(
        std::env::var_os("REGEN_EXECUTABLE_CASES")
            .expect("parent must prepare explicit disposable native fixture root"),
    );
    let descriptor = std::fs::read(root.join("parser-wire.descriptor.json")).unwrap();
    let registration = std::fs::read(root.join("parser-wire.registration.json")).unwrap();
    let storage =
        build::executable::DescriptorStorage::from_json(&descriptor, &Limits::bounded()).unwrap();
    storage.with_view(|descriptor_view| {
        let native = build::executable::ExecutableProvider::new(
            descriptor_view,
            &registration,
            &descriptor,
            &Limits::bounded(),
        )
        .unwrap();
        with_fixture(
            "completed-inventory-request",
            "identity",
            false,
            Some(Mapping {
                stage: "native-parser",
                result_schema: None,
                native: Some(&native),
            }),
            |_| {},
            |plan, manifest, reader, registry, _| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    "native-process-rejection",
                    reader,
                    registry,
                    &NeverCancel,
                );
                assert_completed_host_rejection(
                    &attempt,
                    "output_inventory_binding",
                    "forward_inventory",
                    DiagnosticPhase::Output,
                    "transform",
                    "original",
                    &["output-inventory", "dispositions", "provenance"],
                );
                let process = attempt
                    .rejection_evidence
                    .iter()
                    .find(|a| a.metadata.role() == "process-observation")
                    .expect(
                        "actual completed original parser process survives later host rejection",
                    );
                let process: Value = serde_json::from_slice(
                    process
                        .read_bytes(16_777_216, &regen_core::NeverCancel)
                        .unwrap()
                        .as_ref(),
                )
                .unwrap();
                assert_eq!(process["exit_code"], 0);
                assert_eq!(process["stdout_eof"], true);
                let wire_hex = process["stderr_utf8_lossy"]
                    .as_str()
                    .unwrap()
                    .lines()
                    .find_map(|line| line.strip_prefix("fixture-invocation-hex:"))
                    .expect("native parser captured its actual invocation bytes");
                let (pairs, remainder) = wire_hex.as_bytes().as_chunks::<2>();
                assert!(remainder.is_empty());
                let wire: Vec<u8> = pairs
                    .iter()
                    .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                    .collect();
                assert!(attempt.rejection_evidence.iter().any(|a| {
                    a.metadata.role() == "invocation"
                        && a.read_bytes(16_777_216, &regen_core::NeverCancel)
                            .unwrap()
                            .as_ref()
                            == wire
                        && a.metadata.digest() == sha256(&wire)
                }));
                Ok(())
            },
        )
        .unwrap();
    });
}

#[cfg(all(feature = "executable", target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires explicit parent fixture preparation; run serially"]
fn completed_native_process_budget_rejection_keeps_charged_reports_and_invocation() {
    let root = std::path::PathBuf::from(
        std::env::var_os("REGEN_EXECUTABLE_CASES")
            .expect("parent must prepare explicit disposable native fixture root"),
    );
    let descriptor = std::fs::read(root.join("index-evidence-budget.descriptor.json")).unwrap();
    let registration = std::fs::read(root.join("index-evidence-budget.registration.json")).unwrap();
    let schema = std::fs::read(root.join("index-results.schema.json")).unwrap();
    let storage =
        build::executable::DescriptorStorage::from_json(&descriptor, &Limits::bounded()).unwrap();
    storage.with_view(|descriptor_view| {
        let native = build::executable::ExecutableProvider::new(
            descriptor_view,
            &registration,
            &descriptor,
            &Limits::bounded(),
        )
        .unwrap();
        with_fixture(
            "identity",
            "identity",
            false,
            Some(Mapping {
                stage: "native-extractor",
                result_schema: Some(&schema),
                native: Some(&native),
            }),
            |plan| {
                plan["limits"]["report_bytes"] = json!(120000);
            },
            |plan, manifest, reader, registry, forward_calls| {
                let attempt = assurance::evaluate_bound_observed(
                    plan,
                    manifest,
                    "native-process-budget-custody",
                    reader,
                    registry,
                    &NeverCancel,
                );
                let error = attempt
                    .result
                    .as_ref()
                    .err()
                    .expect("aggregate process admission must reject");
                let observed = native.observation();
                assert_eq!(
                    error.disposition,
                    Disposition::LimitExceeded,
                    "host error={error:?}; native summary={:?}",
                    observed.as_ref().map(|o| (
                        o.exit_code,
                        o.stdout_eof,
                        o.root_reaped,
                        o.failure_code,
                        o.failure_message.as_deref()
                    ))
                );
                assert_eq!(error.code, "limit_exceeded");
                assert_eq!(error.message, "whole experiment report/evidence bytes");
                assert_eq!(
                    forward_calls.get(),
                    0,
                    "the native extractor fails before forward"
                );
                let observed = observed.as_ref().expect("actual native extractor must run");
                assert_eq!(observed.exit_code, Some(0));
                assert!(observed.stdout_eof && observed.root_reaped);
                assert_eq!(
                    observed.failure_code, None,
                    "provider itself really completed"
                );
                let wire_hex = observed
                    .stderr_utf8_lossy
                    .lines()
                    .find_map(|line| line.strip_prefix("fixture-invocation-hex:"))
                    .expect("native fixture captured actual transmitted invocation bytes");
                let (pairs, remainder) = wire_hex.as_bytes().as_chunks::<2>();
                assert!(remainder.is_empty());
                let wire: Vec<u8> = pairs
                    .iter()
                    .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                    .collect();
                let invocation: Value = serde_json::from_slice(&wire).unwrap();
                assert_eq!(invocation["operation"]["operation"], "index");
                assert_eq!(
                    invocation["operation"]["implementation"]["adapter_id"],
                    "fixture-identity"
                );
                let process = serde_json::to_vec(observed).unwrap();
                assert!(
                    process.len() as u64 <= plan.limits.report_bytes,
                    "individual process encoding fits; rejection must be its aggregate charge"
                );
                let mut report = b"[]".to_vec();
                report.resize(65536, b' ');
                assert!(wire.len() as u64 + report.len() as u64 <= plan.limits.report_bytes);
                assert!(
                    wire.len() as u64 + report.len() as u64 + process.len() as u64
                        > plan.limits.report_bytes
                );
                let artifacts = &attempt.rejection_evidence;
                assert!(
                    !artifacts
                        .iter()
                        .any(|a| a.metadata.role() == "process-observation"),
                    "uncharged native process bytes must not bypass the report ceiling"
                );
                assert!(
                    !artifacts
                        .iter()
                        .any(|a| ["primary", "reconstructed"].contains(&a.metadata.id())),
                    "rejection never leaks primary/support outputs"
                );
                let retained_invocation = artifacts
                    .iter()
                    .find(|a| {
                        a.metadata.role() == "invocation"
                            && a.read_bytes(16_777_216, &regen_core::NeverCancel)
                                .unwrap()
                                .as_ref()
                                == wire
                    })
                    .expect(
                        "already charged native invocation must survive process-evidence rejection",
                    );
                assert_eq!(retained_invocation.metadata.digest(), sha256(&wire));
                let retained_report = artifacts
                    .iter()
                    .find(|a| a.metadata.id() == "extractor-source-units")
                    .expect("already schema-admitted and charged native Report must survive");
                assert_eq!(
                    retained_report
                        .read_bytes(16_777_216, &regen_core::NeverCancel)
                        .unwrap()
                        .as_ref(),
                    report
                );
                assert_eq!(retained_report.metadata.digest(), sha256(&report));
                assert_eq!(retained_report.metadata.len(), report.len() as u64);
                assert!(
                    artifacts.iter().map(|a| a.metadata.len()).sum::<u64>()
                        <= plan.limits.report_bytes
                );
                Ok(())
            },
        )
        .unwrap();
    });
}

/// Reads and retains the actual selected input. It never receives the oracle or
/// precomputed answers; these are local host-observation regressions only.
struct InputCapture<'a> {
    implementation: &'a ArtifactStorage,
    runtime: &'a ArtifactStorage,
    runtime_bytes: &'a [u8],
    limits: &'a Limits,
    store: &'a build::PayloadStore,
    calls: &'a std::cell::Cell<usize>,
    fault: &'a str,
}
impl assurance::NativeObserver for InputCapture<'_> {
    fn observe(
        &self,
        request: assurance::NativeRequest<'_>,
        assurance: Option<&assurance::AssuranceAttempt>,
        cancel: &dyn Cancellation,
    ) -> Result<assurance::NativeAttempt> {
        self.calls.set(self.calls.get() + 1);
        assert_eq!(assurance.is_some(), self.fault.starts_with("assurance-"));
        if matches!(self.fault, "infrastructure" | "assurance-infrastructure") {
            return Err(Error::new(
                Disposition::ProviderError,
                "native_capture_io",
                "actual observer infrastructure failure",
            ));
        }
        let actual = if let Some(attempt) = assurance {
            let evaluated = attempt.result.as_ref().expect("real flip evaluation");
            let primary = evaluated
                .forward
                .outputs()
                .iter()
                .find(|a| a.metadata.role() == "source")
                .expect("actual forward primary");
            let bytes = primary.read_bytes(self.limits.control_bytes, cancel)?;
            let mut reader = BorrowedReader::default();
            reader.insert(&primary.metadata, &bytes)?;
            assurance::NativeEvidence::capture(
                "forward",
                "primary",
                primary.metadata.clone(),
                &reader,
                self.store,
                self.limits,
                cancel,
            )?
        } else {
            let input = request
                .inputs
                .first()
                .expect("declared capture input")
                .clone();
            assurance::NativeEvidence::capture(
                "capture",
                "input",
                input,
                request.reader,
                self.store,
                self.limits,
                cancel,
            )?
        };
        let input = actual.artifact.metadata.clone();
        let measured = actual
            .artifact
            .read_bytes(self.limits.control_bytes, cancel)?
            .len() as i64;
        let mut runtime_reader = BorrowedReader::default();
        runtime_reader.insert(self.runtime, self.runtime_bytes)?;
        let runtime = assurance::NativeEvidence::capture(
            "host",
            "runtime",
            self.runtime.clone(),
            &runtime_reader,
            self.store,
            self.limits,
            cancel,
        )?;
        let source = assurance::NativeEvidenceRef {
            stage: actual.stage.clone(),
            occurrence: actual.occurrence.clone(),
            artifact: input.clone(),
        };
        let mut attempt = assurance::NativeAttempt {
            request: request.request.clone(),
            request_id: request.request_id.into(),
            observer: self.implementation.clone(),
            subjects: request.subjects.to_vec(),
            runtime: self.runtime.clone(),
            disposition: Some(Disposition::Completed),
            phase: None,
            facts: vec![
                assurance::NativeFact {
                    id: "byte-count".into(),
                    source: source.clone(),
                    value: assurance::NativeValue::Integer {
                        value: measured.into(),
                    },
                },
                assurance::NativeFact {
                    id: "actual-bytes".into(),
                    source,
                    value: assurance::NativeValue::Bytes { artifact: input },
                },
            ],
            evidence: vec![actual, runtime],
        };
        match self.fault {
            "request" | "assurance-request" => attempt.request_id = "foreign-request".into(),
            "observer" => attempt.observer = self.runtime.clone(),
            "subject" => attempt.subjects.clear(),
            "missing-fact" => attempt.facts.clear(),
            "occurrence" | "assurance-fact" => {
                attempt.facts[0].source.occurrence = "foreign-occurrence".into()
            }
            "payload-role" => attempt.evidence[0].artifact.metadata = self.runtime.clone(),
            "null-outcome" => attempt.disposition = None,
            "nonapplicable" => attempt.disposition = None,
            "nonapplicable-missing-facts" => {
                attempt.disposition = None;
                attempt.facts.clear();
            }
            "assurance-disposition" => {
                attempt.disposition = Some(Disposition::InvalidInput);
                attempt.phase = Some(DiagnosticPhase::Input);
            }
            "assurance-record" => {
                // Keep facts/evidence admitted, but make the enclosing joined
                // record exceed its own selected bound by its required headers.
                attempt.facts.push(assurance::NativeFact {
                    id: "diagnostic-padding".into(),
                    source: attempt.facts[0].source.clone(),
                    value: assurance::NativeValue::Scalar {
                        value: assurance::NativeScalar::Text(String::new()),
                    },
                });
                let size = serde_json::to_vec(&(&attempt.facts, &attempt.evidence))
                    .unwrap()
                    .len() as u64;
                let padding = self
                    .limits
                    .control_bytes
                    .min(self.limits.memory_bytes / 64)
                    .checked_sub(size + 64)
                    .expect("finite record boundary");
                attempt.facts.last_mut().unwrap().value = assurance::NativeValue::Scalar {
                    value: assurance::NativeScalar::Text(
                        "x".repeat(usize::try_from(padding).unwrap()),
                    ),
                };
            }
            _ => (),
        }
        Ok(attempt)
    }
}

fn with_native_capture<T>(
    fault: &str,
    mutate: impl FnOnce(&mut Value),
    run: impl FnOnce(
        &ArtifactRef<'_>,
        &dyn ArtifactReader,
        &[assurance::CaseActivities<'_>],
        &Limits,
        &std::cell::Cell<usize>,
        &build::PayloadStore,
    ) -> Result<T>,
) -> Result<T> {
    let assurance_output = fault.starts_with("assurance-");
    with_fixture(
        if assurance_output { "flip" } else { "identity" },
        "identity",
        false,
        None,
        |_| {},
        |plan, plan_bytes, reader, registry, provider_calls| {
            let case = case(plan, "native-fixture", None, json!([]), None);
            let case_sha = sha256(&serde_json::to_vec(&case).unwrap());
            let manifest = serde_json::to_vec(&json!({"format":"regen.case-manifest/1","case_matching":"actual byte capture only; no native qualification","actual_results":[],"cases":[case]})).unwrap();
            let binding = |id, role, bytes: &[u8]| {
                ArtifactStorage::capture(
                    id,
                    role,
                    "application/json",
                    BindingStorage::new(
                        "urn:regen:contract:common:1",
                        "1.0.0",
                        build::COMMON_SCHEMA_SHA256,
                    )
                    .unwrap(),
                    bytes,
                )
                .unwrap()
            };
            let cases = binding("cases", "case-manifest", &manifest);
            let request_bytes: &[u8] = if assurance_output {
                plan_bytes
            } else {
                b"{\"operation\":\"capture_selected_input\"}"
            };
            let request = binding(
                "request",
                if assurance_output {
                    "experiment-manifest"
                } else {
                    "native-request"
                },
                request_bytes,
            );
            let implementation_bytes = include_bytes!("assurance_repairs.rs");
            let implementation = binding(
                "capture-implementation",
                "native-observer-source",
                implementation_bytes,
            );
            // Explicit test runtime fixture, never a qualification/runtime-closure receipt.
            let runtime_bytes = b"{\"scope\":\"local typed observation regression runtime\"}";
            let runtime = binding("capture-runtime", "native-runtime", runtime_bytes);
            let oracle_bytes: &[u8] = if assurance_output {
                b"true"
            } else if fault == "oracle-mismatch" {
                b"true!"
            } else {
                b"false"
            };
            let oracle = binding("capture-oracle", "expected-bytes", oracle_bytes);
            let mut activity = json!({
                "id":"capture", "execution":{"kind":"native","request":request}, "request_id":"capture-request",
                "observer":implementation, "subjects":plan.inputs, "inputs":plan.inputs, "oracles":[oracle],
                "subject_applicability":"applicable", "expected_disposition":"completed", "expected_phase":null,
                "expected_validation_stage":null, "expected_dimensions":[],
                "native_assertions":[
                    {"kind":"integer_range","fact":"byte-count","minimum":{"type":"unsigned","value":5},"maximum":{"type":"unsigned","value":5}},
                    {"kind":"bytes_equal","fact":"actual-bytes","oracle":oracle}
                ]
            });
            if assurance_output {
                activity["execution"] = json!({"kind":"assurance","experiment_manifest":request});
                activity["native_assertions"][0]["minimum"] = json!({"type":"unsigned","value":4});
                activity["native_assertions"][0]["maximum"] = json!({"type":"unsigned","value":4});
            }
            mutate(&mut activity);
            let activities_json = if fault == "late-invalid" {
                let mut late = activity.clone();
                late["id"] = json!("late-capture");
                late["native_assertions"] = json!([]);
                vec![activity, late]
            } else {
                vec![activity]
            };
            let spec = serde_json::to_vec(&json!({"format":"regen.case-activities/2","case_manifest":cases,"case_sha256":case_sha,"activities":activities_json})).unwrap();
            let specification = if fault == "schema-source" {
                binding("specification", "case-activities", &spec)
            } else {
                activity_specification("specification", &spec)
            };
            let review_bytes = b"local exact test binding review only";
            let review = binding("review", "activity-review", review_bytes);
            let mut sources = BorrowedReader::default();
            for (a, b) in [
                (&cases, manifest.as_slice()),
                (&request, request_bytes),
                (&implementation, implementation_bytes.as_slice()),
                (&oracle, oracle_bytes),
                (&specification, spec.as_slice()),
                (&review, review_bytes.as_slice()),
            ] {
                sources.insert(a, b)?;
            }
            let sources = ActivitySources {
                source: &sources,
                inputs: reader,
            };
            let store = build::PayloadStore::memory();
            let calls = std::cell::Cell::new(0);
            let observer = InputCapture {
                implementation: &implementation,
                runtime: &runtime,
                runtime_bytes,
                limits: plan.limits,
                store: &store,
                calls: &calls,
                fault,
            };
            with_platform(|platform| {
                cases.with_view(|cases| {
                    specification.with_view(|specification| {
                        review.with_view(|review| {
                            implementation.with_view(|implementation| {
                                let admission = assurance::ActivityAdmission {
                                    case_manifest: cases,
                                    case_sha256: &case_sha,
                                    specification,
                                    review,
                                };
                                let native = [assurance::NativeActivitySelection {
                                    activity_id: "capture",
                                    observer: implementation,
                                    observe: &observer,
                                }];
                                let experiments = [assurance::CaseExperiment {
                                    case_id: "capture",
                                    plan,
                                    manifest_bytes: plan_bytes,
                                    request_id: "capture-request",
                                    reader,
                                    registry,
                                    platform,
                                }];
                                let activities = [assurance::CaseActivities {
                                    case_id: "native-fixture",
                                    specification,
                                    reader: &sources,
                                    admission: Some(&admission),
                                    experiments: if assurance_output { &experiments } else { &[] },
                                    native: if fault == "missing-observer" {
                                        &[]
                                    } else {
                                        &native
                                    },
                                }];
                                let result =
                                    run(cases, &sources, &activities, plan.limits, &calls, &store);
                                assert_eq!(
                                    provider_calls.get(),
                                    usize::from(assurance_output),
                                    "native callback must not invent or repeat assurance execution"
                                );
                                result
                            })
                        })
                    })
                })
            })
        },
    )
}

#[test]
fn native_capture_checks_independent_bytes_bounds_and_missing_observation() {
    for (fault, expected) in [
        ("", Verdict::Pass),
        ("assurance-output", Verdict::Pass),
        ("oracle-mismatch", Verdict::Fail),
        ("missing-fact", Verdict::Unknown),
        ("missing-observer", Verdict::Unknown),
    ] {
        with_native_capture(
            fault,
            |_| {},
            |cases, reader, activities, limits, calls, store| {
                let mut native_payloads = 0;
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    activities,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store,
                        observe: &mut |_| Ok(()),
                        evidence: &mut |_, artifact| {
                            artifact.verify(&NeverCancel)?;
                            if artifact.metadata.role() == "native-activity-facts" {
                                native_payloads += 1;
                            }
                            Ok(())
                        },
                    },
                )?;
                assert_eq!(result.summary.expectation_match, expected, "{fault}");
                assert_eq!(calls.get(), usize::from(fault != "missing-observer"));
                assert_eq!(native_payloads, usize::from(fault != "missing-observer"));
                assert_eq!(store.retained_bytes()?, 0);
                Ok(())
            },
        )
        .unwrap();
    }
    for mutate in [
        |a: &mut Value| a["native_assertions"][0]["maximum"]["value"] = json!(4),
        |a: &mut Value| a["native_assertions"][0]["minimum"]["value"] = json!(6),
        |a: &mut Value| a["native_assertions"][1]["oracle"]["role"] = json!("rebound-oracle-role"),
    ] {
        with_native_capture(
            "",
            mutate,
            |cases, reader, activities, limits, calls, store| {
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    activities,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store,
                        observe: &mut |_| Ok(()),
                        evidence: &mut |_, _| Ok(()),
                    },
                );
                assert!(
                    result.is_err(),
                    "inverted bound or foreign oracle must fail full admission"
                );
                assert_eq!(calls.get(), 0);
                Ok(())
            },
        )
        .unwrap();
    }
    with_native_capture(
        "",
        |a| a["native_assertions"][0]["minimum"]["value"] = json!(4),
        |cases, reader, activities, limits, _, store| {
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| Ok(()),
                    evidence: &mut |_, _| Ok(()),
                },
            )?;
            assert_eq!(result.summary.expectation_match, Verdict::Pass);
            Ok(())
        },
    )
    .unwrap();
    with_native_capture(
        "",
        |a| {
            a["native_assertions"][0]["minimum"]["value"] = json!(0);
            a["native_assertions"][0]["maximum"]["value"] = json!(4);
        },
        |cases, reader, activities, limits, _, store| {
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| Ok(()),
                    evidence: &mut |_, _| Ok(()),
                },
            )?;
            assert_eq!(result.summary.expectation_match, Verdict::Fail);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn native_capture_rejects_foreign_identity_payload_occurrence_and_null_wildcard() {
    for fault in [
        "request",
        "observer",
        "subject",
        "occurrence",
        "payload-role",
        "null-outcome",
    ] {
        with_native_capture(
            fault,
            |_| {},
            |cases, reader, activities, limits, calls, store| {
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    activities,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store,
                        observe: &mut |_| Ok(()),
                        evidence: &mut |_, _| Ok(()),
                    },
                );
                assert!(result.is_err(), "{fault}");
                assert_eq!(calls.get(), 1);
                assert_eq!(store.retained_bytes()?, 0);
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn native_infrastructure_and_destination_errors_never_match_subject_expectations() {
    with_native_capture(
        "infrastructure",
        |a| {
            a["expected_disposition"] = json!("provider_error");
            a["expected_phase"] = json!("operation");
        },
        |cases, reader, activities, limits, calls, store| {
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| panic!("infrastructure error cannot produce a case row"),
                    evidence: &mut |_, _| Ok(()),
                },
            );
            let error = result.err().expect("observer infrastructure error escapes");
            assert_eq!(
                (error.code, error.message.as_str()),
                (
                    "native_capture_io",
                    "actual observer infrastructure failure"
                )
            );
            assert_eq!(calls.get(), 1);
            Ok(())
        },
    )
    .unwrap();
    with_native_capture(
        "",
        |_| {},
        |cases, reader, activities, limits, calls, store| {
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| panic!("destination error cannot produce a row"),
                    evidence: &mut |_, artifact| {
                        if artifact.metadata.role() == "native-activity-facts" {
                            Err(Error::new(
                                Disposition::Cancelled,
                                "native_destination",
                                "exact caller destination error",
                            ))
                        } else {
                            Ok(())
                        }
                    },
                },
            );
            let error = result.err().expect("destination error escapes");
            assert_eq!(
                (error.disposition, error.code, error.message.as_str()),
                (
                    Disposition::Cancelled,
                    "native_destination",
                    "exact caller destination error"
                )
            );
            assert_eq!(calls.get(), 1);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn native_empty_assertions_and_unbound_observer_reject_before_any_destination() {
    for mutate in [
        |a: &mut Value| a["native_assertions"] = json!([]),
        |a: &mut Value| a["observer"]["role"] = json!("foreign-observer-role"),
        |a: &mut Value| {
            a["expected_disposition"] = Value::Null;
            a["subject_applicability"] = json!("applicable");
        },
    ] {
        with_native_capture(
            "",
            mutate,
            |cases, reader, activities, limits, calls, store| {
                let mut deliveries = 0;
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    activities,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store,
                        observe: &mut |_| Ok(()),
                        evidence: &mut |_, _| {
                            deliveries += 1;
                            Ok(())
                        },
                    },
                );
                assert!(result.is_err());
                assert_eq!(calls.get(), 0);
                assert_eq!(deliveries, 0);
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn late_native_assertion_rejection_precedes_earlier_observer_and_delivery() {
    with_native_capture(
        "late-invalid",
        |_| {},
        |cases, reader, activities, limits, calls, store| {
            let mut deliveries = 0;
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| panic!("late invalid native activity cannot expose prefix"),
                    evidence: &mut |_, _| {
                        deliveries += 1;
                        Ok(())
                    },
                },
            );
            assert!(result.is_err());
            assert_eq!(calls.get(), 0);
            assert_eq!(deliveries, 0);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn native_nonapplicability_requires_explicit_policy_and_actual_facts_for_a_match() {
    for (fault, expected) in [
        ("nonapplicable", Verdict::Pass),
        ("nonapplicable-missing-facts", Verdict::Unknown),
    ] {
        with_native_capture(
            fault,
            |a| {
                a["subject_applicability"] = json!("not_applicable");
                a["expected_disposition"] = Value::Null;
            },
            |cases, reader, activities, limits, calls, store| {
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    activities,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store,
                        observe: &mut |_| Ok(()),
                        evidence: &mut |_, _| Ok(()),
                    },
                )?;
                assert_eq!(result.summary.expectation_match, expected);
                assert_eq!(calls.get(), 1);
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn activity_schema_source_binding_rejects_before_native_or_destination_effects() {
    with_native_capture(
        "schema-source",
        |_| {},
        |cases, reader, activities, limits, calls, store| {
            let mut deliveries = 0;
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| Ok(()),
                    evidence: &mut |_, _| {
                        deliveries += 1;
                        Ok(())
                    },
                },
            );
            let error = result
                .err()
                .expect("common wire profile is not the selected host activity schema");
            assert_eq!(error.disposition, Disposition::InvalidInput);
            assert_eq!(calls.get(), 0);
            assert_eq!(deliveries, 0);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn same_attempt_assurance_payloads_survive_observer_infrastructure_failure() {
    with_native_capture(
        "assurance-infrastructure",
        |_| {},
        |cases, reader, activities, limits, calls, store| {
            let (mut primary, mut original, mut report) = (false, false, false);
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| panic!("observer failure cannot expose successful row"),
                    evidence: &mut |_, artifact| {
                        artifact.verify(&NeverCancel)?;
                        if artifact.metadata.role() == "source" {
                            let bytes = artifact.read_bytes(limits.control_bytes, &NeverCancel)?;
                            primary |= bytes.as_ref() == b"true";
                            original |= bytes.as_ref() == b"false";
                        }
                        report |= artifact.metadata.role() == "assurance-report";
                        Ok(())
                    },
                },
            );
            let error = result
                .err()
                .expect("observer error must escape after actual custody transfer");
            assert_eq!(error.code, "native_capture_io");
            assert!(
                primary && original && report,
                "real P/original/report payloads cannot disappear after a completed attempt"
            );
            assert_eq!(calls.get(), 1);
            assert_eq!(store.retained_bytes()?, 0);
            Ok(())
        },
    )
    .unwrap();
    with_native_capture(
        "assurance-infrastructure",
        |_| {},
        |cases, reader, activities, limits, calls, store| {
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| panic!("destination rejection cannot expose a row"),
                    evidence: &mut |_, artifact| {
                        if artifact.metadata.role() == "source" {
                            Err(Error::new(
                                Disposition::Cancelled,
                                "custody_destination",
                                "stop actual custody transfer",
                            ))
                        } else {
                            Ok(())
                        }
                    },
                },
            );
            let error = result
                .err()
                .expect("destination rejection keeps immediate precedence");
            assert_eq!(
                (error.disposition, error.code, error.message.as_str()),
                (
                    Disposition::Cancelled,
                    "custody_destination",
                    "stop actual custody transfer"
                )
            );
            assert_eq!(calls.get(), 1);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn native_specification_consumer_admits_full_width_signed_unsigned_bounds() {
    for (minimum, maximum, expected) in [
        (
            assurance::NativeInteger::Signed(i64::MIN),
            assurance::NativeInteger::Unsigned(u64::MAX),
            Verdict::Pass,
        ),
        (
            assurance::NativeInteger::Signed(i64::MIN),
            assurance::NativeInteger::Signed(i64::MIN + 1),
            Verdict::Fail,
        ),
        (
            assurance::NativeInteger::Unsigned(9_007_199_254_740_993),
            assurance::NativeInteger::Unsigned(u64::MAX),
            Verdict::Fail,
        ),
    ] {
        with_native_capture(
            "",
            |activity| {
                activity["native_assertions"][0]["minimum"] =
                    serde_json::to_value(minimum).unwrap();
                activity["native_assertions"][0]["maximum"] =
                    serde_json::to_value(maximum).unwrap();
            },
            |cases, reader, activities, limits, calls, store| {
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    activities,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store,
                        observe: &mut |_| Ok(()),
                        evidence: &mut |_, _| Ok(()),
                    },
                )?;
                assert_eq!(result.summary.expectation_match, expected);
                assert_eq!(calls.get(), 1);
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn native_binding_fact_and_record_failures_drain_actual_same_attempt_custody() {
    for fault in [
        "assurance-request",
        "assurance-fact",
        "assurance-disposition",
        "assurance-record",
    ] {
        with_native_capture(
            fault,
            |_| {},
            |cases, reader, activities, limits, calls, store| {
                let (mut primary, mut reconstructed, mut original, mut report) =
                    (false, false, false, false);
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    activities,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store,
                        observe: &mut |_| panic!("native failure cannot expose a final row"),
                        evidence: &mut |_, artifact| {
                            artifact.verify(&NeverCancel)?;
                            if artifact.metadata.role() == "source" {
                                let bytes =
                                    artifact.read_bytes(limits.control_bytes, &NeverCancel)?;
                                primary |= artifact.metadata.id() == "primary"
                                    && bytes.as_ref() == b"true";
                                reconstructed |= artifact.metadata.id() == "reconstructed"
                                    && bytes.as_ref() == b"true";
                                original |= artifact.metadata.id() == "original"
                                    && bytes.as_ref() == b"false";
                            }
                            report |= artifact.metadata.role() == "assurance-report";
                            Ok(())
                        },
                    },
                );
                let error = result
                    .err()
                    .expect("invalid native result must escape after custody drain");
                assert_eq!(
                    error.disposition,
                    if fault == "assurance-record" {
                        Disposition::LimitExceeded
                    } else {
                        Disposition::InvalidInput
                    }
                );
                assert!(
                    primary && reconstructed && original && report,
                    "{fault}: actual P/reconstruction/input/report bytes must survive"
                );
                assert_eq!(calls.get(), 1);
                assert_eq!(store.retained_bytes()?, 0);
                Ok(())
            },
        )
        .unwrap();
    }
    with_native_capture(
        "assurance-request",
        |_| {},
        |cases, reader, activities, limits, _, store| {
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| panic!("destination rejection cannot expose a row"),
                    evidence: &mut |_, artifact| {
                        if artifact.metadata.role() == "source" {
                            Err(Error::new(
                                Disposition::Cancelled,
                                "native_invalid_destination",
                                "caller rejects custody",
                            ))
                        } else {
                            Ok(())
                        }
                    },
                },
            );
            let error = result.err().expect("destination remains immediate");
            assert_eq!(
                (error.disposition, error.code, error.message.as_str()),
                (
                    Disposition::Cancelled,
                    "native_invalid_destination",
                    "caller rejects custody"
                )
            );
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn later_equal_plan_platform_rebinding_rejects_before_any_provider_or_destination() {
    for fault in ["target", "runtime", "environment", "toolchain"] {
        with_activity_population(2, |cases, reader, selected, limits, calls, _| {
            let selection = &selected[0];
            let original = selection.experiments[1].platform;
            let foreign = sha256(b"foreign selected platform");
            let digest = Digest(&foreign);
            let runtime = ByteBinding {
                sha256: &digest,
                bytes: original.runtime_closure.bytes,
            };
            let toolchain = BindingStorage::new("foreign-toolchain", "1.0.0", &foreign)?;
            toolchain.with_view(|toolchain| {
                let platform = assurance::ExperimentPlatform {
                    os: original.os,
                    architecture: original.architecture,
                    target: if fault == "target" {
                        "foreign-target"
                    } else {
                        original.target
                    },
                    toolchain: if fault == "toolchain" {
                        toolchain
                    } else {
                        original.toolchain
                    },
                    runtime_closure: if fault == "runtime" {
                        &runtime
                    } else {
                        original.runtime_closure
                    },
                    environment_sha256: if fault == "environment" {
                        &foreign
                    } else {
                        original.environment_sha256
                    },
                };
                let experiments: Vec<_> = selection
                    .experiments
                    .iter()
                    .enumerate()
                    .map(|(i, e)| assurance::CaseExperiment {
                        case_id: e.case_id,
                        plan: e.plan,
                        manifest_bytes: e.manifest_bytes,
                        request_id: e.request_id,
                        reader: e.reader,
                        registry: e.registry,
                        platform: if i == 1 { &platform } else { e.platform },
                    })
                    .collect();
                let selections = [assurance::CaseActivities {
                    case_id: selection.case_id,
                    specification: selection.specification,
                    reader: selection.reader,
                    admission: selection.admission,
                    experiments: &experiments,
                    native: selection.native,
                }];
                let mut deliveries = 0;
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    &selections,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store: &build::PayloadStore::memory(),
                        observe: &mut |_| panic!("late platform rebind cannot expose a row"),
                        evidence: &mut |_, _| {
                            deliveries += 1;
                            Ok(())
                        },
                    },
                );
                let error = result
                    .err()
                    .expect("every selected platform needs its own exact join");
                assert_eq!(error.code, "platform_binding", "{fault}");
                assert_eq!(calls.get(), 0);
                assert_eq!(deliveries, 0);
                Ok(())
            })
        })
        .unwrap();
    }
}

#[test]
fn four_equal_plans_share_one_large_captured_source_and_retain_each_occurrence() {
    let bytes = vec![b'x'; 16 * 1024 * 1024];
    let digest = sha256(&bytes);
    with_fixture("identity","identity",false,None,|plan|{
        plan["inputs"][0]["bytes"]=json!(bytes.len());
        plan["inputs"][0]["sha256"]=json!(digest);
    },|plan,plan_bytes,reader,registry,calls|{
        let input=ArtifactStorage::from_view(plan.inputs[0])?;
        let mut large=BorrowedReader::default();large.insert(&input,&bytes)?;
        let input_reader=ActivitySources {source:&large,inputs:reader};
        let row=case(plan,"large-shared-input",None,json!([]),None);
        let case_sha=sha256(&serde_json::to_vec(&row).unwrap());
        let manifest=serde_json::to_vec(&json!({"format":"regen.case-manifest/1","case_matching":"large immutable input custody regression only","actual_results":[],"cases":[row]})).unwrap();
        let binding=|id,role,bytes:&[u8]|ArtifactStorage::capture(id,role,"application/json",
            BindingStorage::new("urn:regen:contract:common:1","1.0.0",build::COMMON_SCHEMA_SHA256).unwrap(),bytes).unwrap();
        let cases=binding("large-cases","case-manifest",&manifest);
        let request=binding("large-plan","experiment-manifest",plan_bytes);
        let ids=["large-0","large-1","large-2","large-3"];
        let activities:Vec<_>=ids.iter().map(|id|{
            let mut activity=assurance_activity(id,id,&request,plan,json!([]));
            activity["expected_disposition"]=json!("invalid_input");
            activity["expected_phase"]=json!("input");
            activity["expected_validation_stage"]=json!("original_format_validity");
            activity
        }).collect();
        let spec=serde_json::to_vec(&json!({"format":"regen.case-activities/2","case_manifest":cases,"case_sha256":case_sha,"activities":activities})).unwrap();
        let specification=activity_specification("large-spec",&spec);
        let review_bytes=b"exact large input fixture review, not qualification";
        let review=binding("large-review","activity-review",review_bytes);
        let mut metadata=BorrowedReader::default();
        for (a,b) in [(&cases,manifest.as_slice()),(&request,plan_bytes),(&specification,spec.as_slice()),(&review,review_bytes.as_slice())] {metadata.insert(a,b)?;}
        let sources=ActivitySources {source:&metadata,inputs:&input_reader};
        let store=build::PayloadStore::memory();registry.set_payload_store(store.clone());
        with_platform(|platform|cases.with_view(|cases|specification.with_view(|specification|review.with_view(|review|{
            let admission=assurance::ActivityAdmission {case_manifest:cases,case_sha256:&case_sha,specification,review};
            let experiments:Vec<_>=ids.iter().map(|id|assurance::CaseExperiment {case_id:id,plan,manifest_bytes:plan_bytes,request_id:id,
                reader:&input_reader,registry,platform}).collect();
            let selections=[assurance::CaseActivities {case_id:"large-shared-input",specification,reader:&sources,admission:Some(&admission),
                experiments:&experiments,native:&[]}];
            let (mut occurrences,mut rows,mut activity_rows)=(0,0,0);
            let result=assurance::execute_case_manifest_with_activities(cases,&sources,&[],&selections,plan.limits,&NeverCancel,
                assurance::CaseOutput {store:&store,observe:&mut |_|{rows+=1;Ok(())},evidence:&mut |_,artifact|{
                    artifact.verify(&NeverCancel)?;
                    if artifact.metadata.id()==input.id() && artifact.metadata.digest()==input.digest() {occurrences+=1;}
                    if artifact.metadata.role()=="case-activity-observations" {
                        let payload=artifact.read_bytes(plan.limits.report_bytes,&NeverCancel)?;
                        let values:Vec<Value>=serde_json::from_slice(&payload).unwrap();
                        activity_rows=values.len();
                        assert!(values.iter().all(|row|row["actual_disposition"]!="completed"),"large invalid input must not be accepted");
                    }
                    Ok(())
                }})?;
            assert_eq!(result.summary.required,1);assert_eq!(rows,1);assert_eq!(activity_rows,4);
            assert!(occurrences>=4,"each large input occurrence must transfer despite shared ownership");
            assert_eq!(calls.get(),0,"strict original rejection must precede forward transformation");
            assert_eq!(store.retained_bytes()?,0);Ok(())
        }))))
    }).unwrap();
}

#[test]
fn native_specification_full_width_path_keeps_type_and_common_bounds_closed() {
    for bound in [
        serde_json::from_str::<Value>(r#"{"type":"unsigned","value":18446744073709551616}"#)
            .unwrap(),
        serde_json::from_str::<Value>(r#"{"type":"signed","value":-9223372036854775809}"#).unwrap(),
        json!({"type":"unsigned","value":1.0}),
        serde_json::from_str::<Value>(r#"{"type":"unsigned","value":1e0}"#).unwrap(),
    ] {
        with_native_capture(
            "",
            |activity| activity["native_assertions"][0]["minimum"] = bound,
            |cases, reader, activities, limits, calls, store| {
                let mut deliveries = 0;
                let result = assurance::execute_case_manifest_with_activities(
                    cases,
                    reader,
                    &[],
                    activities,
                    limits,
                    &NeverCancel,
                    assurance::CaseOutput {
                        store,
                        observe: &mut |_| Ok(()),
                        evidence: &mut |_, _| {
                            deliveries += 1;
                            Ok(())
                        },
                    },
                );
                assert!(result.is_err());
                assert_eq!(calls.get(), 0);
                assert_eq!(deliveries, 0);
                Ok(())
            },
        )
        .unwrap();
    }
    with_native_capture(
        "",
        |activity| activity["inputs"][0]["bytes"] = json!(u64::MAX),
        |cases, reader, activities, limits, calls, store| {
            let mut deliveries = 0;
            let result = assurance::execute_case_manifest_with_activities(
                cases,
                reader,
                &[],
                activities,
                limits,
                &NeverCancel,
                assurance::CaseOutput {
                    store,
                    observe: &mut |_| Ok(()),
                    evidence: &mut |_, _| {
                        deliveries += 1;
                        Ok(())
                    },
                },
            );
            assert!(
                result.is_err(),
                "host-native width cannot loosen frozen ArtifactRef bounds"
            );
            assert_eq!(calls.get(), 0);
            assert_eq!(deliveries, 0);
            Ok(())
        },
    )
    .unwrap();
}

#[cfg(all(feature = "executable", target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires explicit parent fixture preparation; run serially"]
fn native_transport_survives_stream_accounting_and_parser_diagnostic_rejection() {
    let root = std::path::PathBuf::from(
        std::env::var_os("REGEN_EXECUTABLE_CASES").expect("explicit prepared native fixtures"),
    );
    for mode in ["index-evidence-budget", "parser-diagnostic"] {
        let descriptor = std::fs::read(root.join(format!("{mode}.descriptor.json"))).unwrap();
        let registration = std::fs::read(root.join(format!("{mode}.registration.json"))).unwrap();
        let schema = std::fs::read(root.join("index-results.schema.json")).unwrap();
        let storage =
            build::executable::DescriptorStorage::from_json(&descriptor, &Limits::bounded())
                .unwrap();
        storage.with_view(|descriptor_view| {
            let native = build::executable::ExecutableProvider::new(
                descriptor_view,
                &registration,
                &descriptor,
                &Limits::bounded(),
            )
            .unwrap();
            let extractor = mode == "index-evidence-budget";
            with_fixture(
                "identity",
                "identity",
                false,
                Some(Mapping {
                    stage: if extractor {
                        "native-extractor"
                    } else {
                        "native-parser"
                    },
                    result_schema: extractor.then_some(schema.as_slice()),
                    native: Some(&native),
                }),
                |plan| {
                    if extractor {
                        let resources = |id| {
                            plan["nodes"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .find(|node| node["id"] == id)
                                .unwrap()["resources"]["resources"]
                                .as_array()
                                .unwrap()
                                .len()
                        };
                        // Original validation and extractor input handles fit exactly;
                        // the actually completed extractor's output handle does not.
                        let streams = resources("forward") + resources("extractor") + 4;
                        plan["limits"]["streams"] = json!(streams);
                    } else {
                        // The first native parser warning consumes the allowance;
                        // the subsequent valid warning is a host diagnostic failure.
                        plan["limits"]["diagnostics"] = json!(1);
                    }
                },
                |plan, manifest, reader, registry, forward_calls| {
                    let attempt = assurance::evaluate_bound_observed(
                        plan,
                        manifest,
                        "native-transport-error-custody",
                        reader,
                        registry,
                        &NeverCancel,
                    );
                    let error = attempt
                        .result
                        .as_ref()
                        .err()
                        .expect("selected whole-experiment bound rejects");
                    assert_eq!(
                        error.disposition,
                        Disposition::LimitExceeded,
                        "{mode}: {error:?}"
                    );
                    assert_eq!(forward_calls.get(), if extractor { 0 } else { 1 });
                    let process = native.observation();
                    let process = process.as_ref().expect("actual native attempt");
                    if extractor {
                        assert_eq!(process.exit_code, Some(0));
                        assert!(process.root_reaped && process.stdout_eof);
                        assert!(
                            process.failure_code.is_none(),
                            "the provider itself completed before host stream accounting"
                        );
                    } else {
                        assert_eq!(
                            error.phase,
                            DiagnosticPhase::Output,
                            "diagnostic infrastructure retains the host-selected output phase"
                        );
                    }
                    let hex = process
                        .stderr_utf8_lossy
                        .lines()
                        .find_map(|line| line.strip_prefix("fixture-invocation-hex:"))
                        .expect("actual received wire bytes");
                    let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
                    assert!(remainder.is_empty());
                    let wire: Vec<_> = pairs
                        .iter()
                        .map(|pair| {
                            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
                        })
                        .collect();
                    let digest = sha256(&wire);
                    let artifacts = &attempt.rejection_evidence;
                    assert!(artifacts.iter().any(
                        |a| a.metadata.role() == "invocation" && a.metadata.digest() == digest
                    ));
                    let transport = artifacts
                        .iter()
                        .filter(|a| a.metadata.role() == "transport-observation")
                        .map(|a| {
                            serde_json::from_slice::<Value>(
                                &a.read_bytes(plan.limits.report_bytes, &NeverCancel)
                                    .unwrap(),
                            )
                            .unwrap()
                        })
                        .find(|record| record["invocation_sha256"] == digest)
                        .expect("failed host admission retains the actual invocation's transport");
                    assert_eq!(
                        transport["registered_manifest_sha256"],
                        sha256(&registration)
                    );
                    if extractor {
                        assert!(
                            transport["rejection"].is_null(),
                            "whole-experiment accounting does not invent a decoder rejection"
                        );
                    } else {
                        assert_eq!(transport["rejection"]["stage"], "control_metadata_dispatch");
                        assert_eq!(transport["rejection"]["check"], "control_metadata");
                    }
                    assert!(
                        !artifacts
                            .iter()
                            .any(|a| ["primary", "reconstructed"].contains(&a.metadata.id())),
                        "rejected outputs are not promoted"
                    );
                    Ok(())
                },
            )
            .unwrap();
        });
    }
}
