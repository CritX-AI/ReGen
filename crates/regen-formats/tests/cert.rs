// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "foundation")]
#![expect(
    clippy::indexing_slicing,
    reason = "J-TEST: direct field assertions on fixed CritX CERT JSON witnesses"
)]

use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Context, Profile as P, conversion_mode,
    edit::{self, Request as EditRequest},
    measure::{Bound, Observation, Subject, observed},
    provider::{convert_plain, media_type},
    route::chain::Chain,
    serialize,
};
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn convert_in(a: P, b: P, raw: &[u8], ctx: &Context<'_>) -> regen_core::Result<Vec<u8>> {
    convert_plain(
        conversion_mode(a, b).unwrap_or("same-profile"),
        a,
        b,
        raw,
        ctx,
        &Limits::bounded(),
        &NeverCancel,
        false,
    )
}

fn convert(a: P, b: P, raw: &[u8]) -> regen_core::Result<Vec<u8>> {
    convert_in(a, b, raw, &Context::default())
}

fn measure_step(a: P, b: P, raw: &[u8], ctx: &Context<'_>) -> regen_core::Result<(Vec<u8>, usize)> {
    let mode = conversion_mode(a, b).unwrap_or("same-profile");
    let obs = Observation::convert(
        mode,
        Some(true),
        a,
        b,
        raw,
        ctx,
        &Limits::bounded(),
        &NeverCancel,
    )?;
    let out = obs.output.clone();
    let subject = Subject {
        id: "step",
        label: "derive",
        conversion: mode,
        operation: "serialize",
        source: Bound {
            layer: "src",
            artifact: "src",
            label: "source",
            role: "source",
            rank: 0,
            lane: 0,
            profile: a,
            media_type: media_type(a),
            bytes: raw,
        },
        target: Some(Bound {
            layer: "dst",
            artifact: "dst",
            label: "target",
            role: "target",
            rank: 1,
            lane: 0,
            profile: b,
            media_type: media_type(b),
            bytes: &out,
        }),
        target_profile: None,
    };
    let m = observed(&subject, &obs, ctx, &Limits::bounded(), &NeverCancel)?;
    Ok((out, m.step.links.len()))
}

fn flat_policy_witness() -> Value {
    json!({
        "criteria": [
            {
                "artifact_id": "assurance-case.json",
                "check": "artifact_valid",
                "id": "case.valid"
            },
            {
                "artifact_id": "assurance-case.json",
                "check": "assurance_case_structure",
                "id": "case.structure"
            },
            {
                "artifact_id": "assurance-case.json",
                "check": "assurance_case_evidence_binding",
                "id": "case.evidence_binding"
            },
            {
                "artifact_id": "assurance-case.json",
                "check": "assurance_case_completeness",
                "id": "case.completeness"
            },
            {
                "check": "binding_matches",
                "id": "workload.bound",
                "path": "workload.json"
            },
            {
                "check": "binding_field_equals",
                "expected": true,
                "id": "svc.gate.read_only_rootfs",
                "path": "workload.json",
                "pointer": "/services/gate/read_only_rootfs"
            },
            {
                "artifact_id": "junit",
                "check": "declared_field_equals",
                "expected": 0,
                "id": "tests.zero_failures",
                "pointer": "/summary/failed"
            }
        ],
        "format": "critx-cert-policy/1",
        "release": "Hephaestus"
    })
}

fn metric_policy_witness() -> Value {
    json!({
        "criteria": [
            {
                "check": "metric",
                "expression": {
                    "all": [
                        {
                            "metric": "team.failed",
                            "op": "lte",
                            "value": { "parameter": "max_failures" }
                        },
                        {
                            "metric": "cert.tests.failed",
                            "op": "eq",
                            "value": { "literal": 0 }
                        }
                    ]
                },
                "id": "quality.gate"
            }
        ],
        "format": "critx-cert-policy/1",
        "metrics": {
            "team.failed": {
                "artifact_id": "junit",
                "pointer": "/summary/failed",
                "source": "artifact"
            }
        },
        "parameters": {
            "max_failures": 0
        },
        "release": "Hephaestus"
    })
}

fn discovery_witness() -> Value {
    json!({
        "format": "critx.test-discovery/1",
        "producer": "cargo-test-libtest",
        "suites": [
            {
                "cases": [
                    {
                        "classname": "cert::policy",
                        "ignored": false,
                        "name": "accepts_hephaestus_policy"
                    },
                    {
                        "classname": "cert::policy",
                        "ignored": true,
                        "name": "nightly_large_population"
                    }
                ],
                "status": "listed",
                "suite": "regen-formats"
            },
            {
                "cases": [],
                "status": "skipped",
                "suite": "optional-gpu"
            }
        ]
    })
}

fn assurance_case_witness() -> Value {
    json!({
        "authority_boundary": {
            "domain_acceptance": false,
            "external_authority": false
        },
        "case": {
            "id": "regen-cert-bridge",
            "modules": [],
            "revision": {
                "number": 1,
                "predecessor_sha256": null
            },
            "root_goal": "G1",
            "subject": "regen",
            "title": "ReGen CritX CERT profile exchange"
        },
        "format": "critx.assurance-case/2",
        "links": [
            {
                "from": "G1",
                "id": "L1",
                "kind": "in_context_of",
                "to": "C1"
            },
            {
                "from": "G1",
                "id": "L2",
                "kind": "supported_by",
                "to": "Sn1"
            }
        ],
        "nodes": [
            {
                "claim_kind": "observed",
                "id": "G1",
                "kind": "goal",
                "statement": "ReGen validates CritX CERT records against closed schemas before exchange.",
                "status": "supported",
                "undeveloped": false,
                "uninstantiated": false
            },
            {
                "id": "C1",
                "kind": "context",
                "statement": "Only deterministic byte-checked artifacts enter release policy generation.",
                "status": "supported",
                "undeveloped": false,
                "uninstantiated": false
            },
            {
                "evidence": {
                    "class": "technical_check",
                    "dimension": "observed_execution",
                    "kind": "observed",
                    "path": "evidence/workload.json",
                    "property": "Pinned workload specification bytes.",
                    "sha256": format!("sha256:{SHA_A}")
                },
                "id": "Sn1",
                "kind": "solution",
                "statement": "Pinned workload specification bytes.",
                "status": "supported",
                "undeveloped": false,
                "uninstantiated": false
            }
        ]
    })
}

fn examination_witness() -> Value {
    json!({
        "basis": "standalone",
        "checker": "critx-cert/0.3.0",
        "checks": [],
        "expected": [],
        "format": "critx.examination/1",
        "inventory": {
            "byte_len": 128,
            "format": "critx.inventory/1",
            "key": "inventory.json",
            "sha256": SHA_A
        },
        "obligations": [
            {
                "check": 1,
                "criterion": "svc.gate.read_only_rootfs",
                "evidence": [
                    {
                        "byte_len": 512,
                        "key": "workload.json",
                        "sha256": SHA_B
                    }
                ],
                "outcome": "pass",
                "reason": "binding field /services/gate/read_only_rootfs matched expected value",
                "required": true,
                "target": "workload.json#/services/gate/read_only_rootfs"
            }
        ],
        "options": {},
        "policy": {
            "byte_len": 256,
            "format": "critx-cert-policy/1",
            "key": "policy.json",
            "sha256": SHA_A
        },
        "profile": null,
        "purpose": "assess",
        "readers": [
            {
                "build": "pure-rust",
                "id": "critx-cert-workload-reader",
                "version": "1.0.0"
            }
        ],
        "subjects": [
            {
                "byte_len": 512,
                "key": "workload.json",
                "sha256": SHA_B
            }
        ]
    })
}

#[test]
fn cert_records() -> Test {
    let cases = [
        (P::CertPolicy, flat_policy_witness()),
        (P::CertPolicy, metric_policy_witness()),
        (P::CertTestDiscovery, discovery_witness()),
        (P::CertAssuranceCase, assurance_case_witness()),
        (P::CertExamination, examination_witness()),
    ];
    for (idx, (profile, witness)) in cases.iter().enumerate() {
        let canonical = witness.to_string();
        let b = canonical.as_bytes();
        assert_eq!(
            serialize(*profile, b, &Limits::bounded(), &NeverCancel, false)?,
            b,
            "case {idx}"
        );
        assert_eq!(convert(*profile, P::CritxRecord, b)?, b, "record {idx}");
        assert_eq!(convert(P::CritxRecord, *profile, b)?, b, "unrecord {idx}");
        for via in [P::Json, P::Yaml, P::Toml]
            .into_iter()
            .filter(|p| p.available())
        {
            let forward = convert(*profile, via, b);
            if via == P::Toml && matches!(*profile, P::CertAssuranceCase | P::CertExamination) {
                assert_eq!(forward.err().map(|e| e.code), Some("json_toml_null"));
            } else {
                let encoded = forward?;
                assert_eq!(
                    convert(via, *profile, &encoded)?,
                    b,
                    "structured round-trip {profile:?} via {via:?}"
                );
            }
        }
        let mut bad = witness.clone();
        bad["undeclared_field"] = json!(true);
        assert!(convert(*profile, *profile, bad.to_string().as_bytes()).is_err());
        assert!(convert(P::CritxRecord, P::CritxRecord, bad.to_string().as_bytes()).is_err());
    }

    // Schema boundary rejections across all 4 CERT profiles.
    let mut reserved_metric = metric_policy_witness();
    reserved_metric["metrics"] = json!({
        "cert.custom": {
            "artifact_id": "junit",
            "pointer": "/summary/failed",
            "source": "artifact"
        }
    });
    assert!(
        convert(
            P::CertPolicy,
            P::CertPolicy,
            reserved_metric.to_string().as_bytes()
        )
        .is_err()
    );

    let mut dup_case = discovery_witness();
    let c0 = dup_case["suites"][0]["cases"][0].clone();
    dup_case["suites"][0]["cases"]
        .as_array_mut()
        .ok_or("cases")?
        .push(c0);
    assert!(
        convert(
            P::CertTestDiscovery,
            P::CertTestDiscovery,
            dup_case.to_string().as_bytes()
        )
        .is_err()
    );

    let mut authorized_case = assurance_case_witness();
    authorized_case["authority_boundary"]["domain_acceptance"] = json!(true);
    assert!(
        convert(
            P::CertAssuranceCase,
            P::CertAssuranceCase,
            authorized_case.to_string().as_bytes()
        )
        .is_err()
    );

    let mut bad_purpose = examination_witness();
    bad_purpose["purpose"] = json!("ship");
    assert!(
        convert(
            P::CertExamination,
            P::CertExamination,
            bad_purpose.to_string().as_bytes()
        )
        .is_err()
    );

    Ok(())
}

#[cfg(feature = "csv")]
#[test]
fn tabular_bridges_and_examination_projections() -> Test {
    // 1. cert-policy <-> csv round trip + metric refusal
    let policy_bytes = flat_policy_witness().to_string();
    let csv = convert(P::CertPolicy, P::Csv, policy_bytes.as_bytes())?;
    let csv_text = std::str::from_utf8(&csv)?;
    assert!(csv_text.starts_with("id,check,target_kind,target,pointer,expected\n"));
    let restored = convert(P::Csv, P::CertPolicy, &csv)?;
    assert_eq!(restored, policy_bytes.as_bytes());

    let metric_bytes = metric_policy_witness().to_string();
    let err = convert(P::CertPolicy, P::Csv, metric_bytes.as_bytes())
        .err()
        .ok_or("expected metric CSV refusal")?;
    assert_eq!(err.code, "cert_policy_csv_metric");

    // 2. test-discovery <-> csv round trip (including empty skipped suite)
    let disc_bytes = discovery_witness().to_string();
    let disc_csv = convert(P::CertTestDiscovery, P::Csv, disc_bytes.as_bytes())?;
    let disc_text = std::str::from_utf8(&disc_csv)?;
    assert!(disc_text.starts_with("producer,suite,status,classname,name,ignored\n"));
    assert_eq!(
        convert(P::Csv, P::CertTestDiscovery, &disc_csv)?,
        disc_bytes.as_bytes()
    );

    // Chain via csv -> jsonl and back
    if P::Jsonl.available() {
        let chain = Chain::select(P::CertTestDiscovery, P::Jsonl).ok_or("discovery->jsonl")?;
        let out = chain
            .convert(
                disc_bytes.as_bytes().to_vec(),
                &Context::default(),
                &Limits::bounded(),
                &NeverCancel,
            )
            .map_err(|s| s.error)?;
        let back_chain = Chain::select(P::Jsonl, P::CertTestDiscovery).ok_or("jsonl->discovery")?;
        let back = back_chain
            .convert(
                out.bytes,
                &Context::default(),
                &Limits::bounded(),
                &NeverCancel,
            )
            .map_err(|s| s.error)?;
        assert_eq!(
            std::str::from_utf8(&back.bytes)?.trim_end(),
            disc_bytes.as_str()
        );
    }

    // 3. examination -> csv, rst-needs, inventory
    let exam_bytes = examination_witness().to_string();
    let exam_csv = convert(P::CertExamination, P::Csv, exam_bytes.as_bytes())?;
    let exam_csv_text = std::str::from_utf8(&exam_csv)?;
    assert!(exam_csv_text.starts_with("purpose,criterion,target,required,outcome,reason\n"));
    assert!(exam_csv_text.contains(
        "assess,svc.gate.read_only_rootfs,workload.json#/services/gate/read_only_rootfs,true,pass,"
    ));

    let inv_bytes = convert(P::CertExamination, P::CritxInventory, exam_bytes.as_bytes())?;
    let inv: Value = serde_json::from_slice(&inv_bytes)?;
    assert_eq!(inv["format"], "critx.inventory/1");
    assert_eq!(inv["entries"].as_array().ok_or("entries")?.len(), 1);
    assert_eq!(inv["entries"][0]["key"], "workload.json");

    let mut empty_exam = examination_witness();
    empty_exam["subjects"] = json!([]);
    empty_exam["obligations"][0]["evidence"] = json!([]);
    let empty_err = convert(
        P::CertExamination,
        P::CritxInventory,
        empty_exam.to_string().as_bytes(),
    )
    .err()
    .ok_or("expected empty bindings refusal")?;
    assert_eq!(empty_err.code, "cert_examination_empty_bindings");

    #[cfg(feature = "rst")]
    {
        let rst_bytes = convert(P::CertExamination, P::RstNeeds, exam_bytes.as_bytes())?;
        let rst_text = std::str::from_utf8(&rst_bytes)?;
        assert!(rst_text.contains(".. req:: svc.gate.read_only_rootfs (pass)"));
        assert!(rst_text.contains(":id: OBL-1"));
    }

    Ok(())
}

#[test]
fn deterministic_policy_generation_and_fail_closed_refusals() -> Test {
    // 1. From assurance-case -> cert-policy
    let case_bytes = assurance_case_witness().to_string();
    let (case_pol_bytes, case_links) = measure_step(
        P::CertAssuranceCase,
        P::CertPolicy,
        case_bytes.as_bytes(),
        &Context::default(),
    )?;
    let case_pol: Value = serde_json::from_slice(&case_pol_bytes)?;
    assert_eq!(case_pol["format"], "critx-cert-policy/1");
    assert_eq!(case_pol["release"], "Hephaestus");
    assert_eq!(case_pol["criteria"].as_array().ok_or("criteria")?.len(), 5);
    assert_eq!(case_pol["criteria"][0]["id"], "case.valid");
    assert_eq!(case_pol["criteria"][4]["id"], "evidence.Sn1");
    assert_eq!(case_pol["criteria"][4]["path"], "evidence/workload.json");
    assert!(case_links >= 2);

    // 2. From plan -> cert-policy (and cert_policy_empty refusal)
    let plan = json!({
        "context": {
            "catalog": [],
            "guidelines": { "byte_len": 0, "key": "lock", "sha256": SHA_A },
            "profile": {
                "byte_len": 0,
                "format": "critx.profile/1",
                "key": "profile.json",
                "sha256": SHA_A
            },
            "release_type": "development",
            "rigor": "exploratory",
            "risk_class": "routine",
            "rules": [],
            "triggers": []
        },
        "criteria": [
            {
                "basis": "evidence",
                "checks": [
                    {
                        "definition": { "byte_len": 0, "key": "policy/cell.json", "sha256": SHA_A },
                        "id": "chk1",
                        "policy": {
                            "byte_len": 0,
                            "format": "critx-cert-policy/1",
                            "key": "policy/gate.json",
                            "sha256": SHA_A
                        },
                        "predicate": "cert-policy"
                    }
                ],
                "claim": "Cell policy bytes match inventory.",
                "condition": "release gate",
                "id": "AC-1",
                "subject": "workload.json"
            }
        ],
        "domain_owner": "reviewer",
        "format": "critx.plan/1",
        "id": "plan-1",
        "objective": "Verify release cell",
        "revision": 1,
        "scope": {
            "constraints": [],
            "effects": [],
            "in": [],
            "out": [],
            "outputs": ["workload.json"],
            "reversibility": "restore",
            "subjects": []
        },
        "work_id": "release-gate"
    });
    let plan_pol: Value = serde_json::from_slice(&convert(
        P::CritxPlan,
        P::CertPolicy,
        plan.to_string().as_bytes(),
    )?)?;
    assert_eq!(plan_pol["criteria"].as_array().ok_or("criteria")?.len(), 3);
    assert_eq!(plan_pol["criteria"][0]["id"], "AC-1");
    assert_eq!(plan_pol["criteria"][1]["id"], "AC-1.chk1.definition");
    assert_eq!(plan_pol["criteria"][2]["id"], "AC-1.chk1.policy");

    let mut prose_plan = plan;
    prose_plan["criteria"][0]["basis"] = json!("owner");
    prose_plan["criteria"][0]["checks"] = json!([]);
    let plan_err = convert(
        P::CritxPlan,
        P::CertPolicy,
        prose_plan.to_string().as_bytes(),
    )
    .err()
    .ok_or("expected empty plan policy refusal")?;
    assert_eq!(plan_err.code, "cert_policy_empty");

    // 3. From deployments -> cert-policy (pinned succeeds, :latest fails closed)
    #[cfg(feature = "workload")]
    {
        let compose = format!(
            "services:\n  gate:\n    image: ghcr.io/critx-ai/cert-gate@sha256:{SHA_A}\n    read_only: true\n    ports:\n      - \"8443:8443/tcp\"\n"
        );
        let (wl_pol_bytes, wl_links) = measure_step(
            P::Compose,
            P::CertPolicy,
            compose.as_bytes(),
            &Context::default(),
        )?;
        let wl_pol: Value = serde_json::from_slice(&wl_pol_bytes)?;
        let crits = wl_pol["criteria"].as_array().ok_or("criteria")?;
        let workload: Value =
            serde_json::from_slice(&convert(P::Compose, P::Json, compose.as_bytes())?)?;
        assert_eq!(crits.len(), 3);
        for (criterion, field) in crits.iter().zip(["image", "read_only_rootfs", "ports"]) {
            let pointer = format!("/services/gate/{field}");
            assert_eq!(criterion["pointer"], pointer);
            assert_eq!(workload.pointer(&pointer), Some(&criterion["expected"]));
        }
        assert!(wl_links >= 4);

        // Project Compose -> K8s -> CertPolicy and verify identical criteria!
        let k8s = convert(P::Compose, P::K8s, compose.as_bytes())?;
        let k8s_pol: Value = serde_json::from_slice(&convert(P::K8s, P::CertPolicy, &k8s)?)?;
        assert_eq!(k8s_pol, wl_pol);

        let unpinned = "services:\n  gate:\n    image: ghcr.io/critx-ai/cert-gate:latest\n";
        let unpinned_err = convert(P::Compose, P::CertPolicy, unpinned.as_bytes())
            .err()
            .ok_or("expected unpinned image refusal")?;
        assert_eq!(unpinned_err.code, "cert_policy_unpinned_image");
    }

    // 4. From requirements -> cert-policy (explicit attributes, prose exclusion, --loss refusal, empty refusal)
    #[cfg(feature = "rst")]
    {
        let rst = "\
Release Requirements
====================

.. req:: Immutable root filesystem
   :id: REQ-RO-1
   :cert_check: binding_field_equals
   :cert_path: workload.json
   :cert_pointer: /services/gate/read_only_rootfs
   :cert_expected: true

   Every container shall mount its root filesystem read-only.

.. req:: Operator training manual
   :id: REQ-PROSE-2

   Operators shall review the release runbook prior to cutover.
";
        let req_ctx = Context {
            needs_configuration: Some(regen_formats::DEFAULT_CERT_NEEDS_CONFIG),
            ..Context::default()
        };
        let (req_pol_bytes, req_links) =
            measure_step(P::RstNeeds, P::CertPolicy, rst.as_bytes(), &req_ctx)?;
        let req_pol: Value = serde_json::from_slice(&req_pol_bytes)?;
        let crits = req_pol["criteria"].as_array().ok_or("criteria")?;
        assert_eq!(crits.len(), 1);
        assert_eq!(crits[0]["id"], "REQ-RO-1");
        assert_eq!(crits[0]["expected"], json!(true));
        assert!(req_links >= 4);

        // Refuses prose-only item when --loss sets residue="refuse"
        let strict_loss = br#"{
            "format": "regen.requirements-loss/2",
            "residue": "refuse",
            "text": "reduce",
            "computed": "authored-only"
        }"#;
        let strict_ctx = Context {
            loss: Some(strict_loss),
            ..Context::default()
        };
        let prose_err = convert_in(P::RstNeeds, P::CertPolicy, rst.as_bytes(), &strict_ctx)
            .err()
            .ok_or("expected prose refusal under strict loss")?;
        assert_eq!(prose_err.code, "cert_policy_prose_refused");

        // Refuses prose-only document with cert_policy_empty
        let prose_only = "\
Manual Only
===========

.. req:: Operator training manual
   :id: REQ-PROSE-2

   Operators shall review the release runbook prior to cutover.
";
        let empty_err = convert(P::RstNeeds, P::CertPolicy, prose_only.as_bytes())
            .err()
            .ok_or("expected cert_policy_empty")?;
        assert_eq!(empty_err.code, "cert_policy_empty");
    }

    // 5. Surgical edit on cert-policy preserves schema validity and byte reversibility
    let original = flat_policy_witness().to_string();
    let patch: Value = json!({
        "format": "regen.edit-patch/1",
        "operations": [
            {
                "op": "replace",
                "pointer": "/criteria/6/expected",
                "value": 1
            }
        ]
    });
    let req = EditRequest {
        format: "cert-policy",
        profile: P::CertPolicy,
        canonical: true,
        allow_withheld: false,
        hide_original_digest: false,
        predecessor: None,
        seed: Some(SHA_A),
        context: Context::default(),
    };
    let edited = edit::apply(&req, &original, &patch)?;
    let edited_text = edited.edited.as_deref().ok_or("edited text")?;
    let edited_val: Value = serde_json::from_str(edited_text)?;
    assert_eq!(edited_val["criteria"][6]["expected"], json!(1));
    let checked = edit::verify(&edited.trace, None, Some(edited_text), None, None)?;
    assert_eq!(checked.restored.as_deref(), Some(original.as_str()));

    Ok(())
}

#[cfg(feature = "csv")]
#[test]
fn flat_nodes_keep_citations_without_inventing_support() -> Test {
    let source = serde_json::to_vec(&assurance_case_witness())?;
    let table = convert(P::CertAssuranceCase, P::Csv, &source)?;
    assert!(table.starts_with(b"id,kind,status,statement,evidence,sha256\n"));
    assert!(std::str::from_utf8(&table)?.contains("evidence/workload.json,sha256:"));
    let projected = convert(P::Csv, P::CertAssuranceCase, &table)?;
    let case: Value = serde_json::from_slice(&projected)?;
    assert_eq!(case["links"], json!([]));
    assert_eq!(case["authority_boundary"]["external_authority"], false);
    assert_eq!(convert(P::CertAssuranceCase, P::Csv, &projected)?, table);
    let resolve = |digest: &str| {
        let map = json!({"format":"critx.inventory/1","entries":[{"key":"evidence/workload.json","byte_len":91,"sha256":digest}]}).to_string();
        convert_plain(
            "critx-assurance-case-to-critx-inventory-checked",
            P::CertAssuranceCase,
            P::CritxInventory,
            &source,
            &Context {
                mapping: Some(map.as_bytes()),
                ..Context::default()
            },
            &Limits::bounded(),
            &NeverCancel,
            false,
        )
    };
    let inv: Value = serde_json::from_slice(&resolve(SHA_A)?)?;
    assert_eq!(inv["entries"][0]["byte_len"], 91);
    assert!(resolve(SHA_B).is_err());
    assert!(convert(P::CertAssuranceCase, P::CritxInventory, &source).is_err());
    assert!(
        convert(
            P::Csv,
            P::CertAssuranceCase,
            b"id,kind,status,statement,evidence,sha256\nG1,goal,supported,Claim,bad,"
        )
        .is_err()
    );
    Ok(())
}
