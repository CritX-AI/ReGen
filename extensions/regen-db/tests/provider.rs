// SPDX-License-Identifier: Apache-2.0
//! Actual ordinary OperationProvider + host StagingSink, with synthetic record
//! bytes for pure unit admission only. No native capture assertion is made.
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, NeverCancel, OperationProvider, contracts::*,
};
use regen_db::{Budget, Limits, PG, json::Json, provider::*};
use serde_json::{Value, json};
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn bind(id: &str, bytes: &[u8]) -> BindingStorage {
    BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes)).unwrap()
}
fn canonical(v: &Value) -> Vec<u8> {
    let b = serde_json::to_vec(v).unwrap();
    regen_db::json::parse(
        &b,
        &Budget::new(Limits::default(), &NeverCancel).unwrap(),
        false,
    )
    .unwrap()
    .canonical(8 << 20)
    .unwrap()
}
fn capture(id: &str, role: &str, profile: BindingStorage, bytes: &[u8]) -> ArtifactStorage {
    ArtifactStorage::capture(id, role, "application/json", profile, bytes)
        .unwrap()
        .with_display_name(Some(format!("{role} source")))
        .unwrap()
}
fn fixture(
    tamper: bool,
    action: &str,
) -> (
    Vec<ArtifactStorage>,
    Vec<Vec<u8>>,
    Vec<regen_build::DeclarationStorage>,
) {
    let profile = bind(PG, PROFILES_BYTES);
    let generic = bind("regen.db.capture-receipt/1", PROFILES_BYTES);
    let result = bind("regen.db.result/1", RESULT_SCHEMA_BYTES);
    let schema = canonical(&json!({"format":"regen.db.schema/1","profile":PG,"tables":[]}));
    let schema_ref = capture("schema", "schema", profile.clone(), &schema);
    let scope = b"{\"fixture\":\"synthetic pure test; not native observation\"}\n".to_vec();
    let scope_ref = capture(
        "scope",
        "capture-evidence",
        bind("fixture.scope/1", &scope),
        &scope,
    );
    let native_binding = bind("fixture-native", "synthetic unit data".as_bytes());
    let inventory = json!({"format":"regen.db.logical-inventory/1","profile":PG,"schema":{"bytes":schema.len(),"sha256":regen_core::sha256(&schema)},"tables":[]});
    let receipt = canonical(
        &json!({"format":"regen.db.capture-receipt/1","request_id":"unit-request","request_sha256":regen_core::sha256(b"synthetic-request"),"profile":PG,"selection_sha256":regen_core::sha256(b"empty selection"),"schema_sha256":regen_core::sha256(&schema),"source_binding_id":"synthetic-unit-only","native":{"engine":"postgresql","version":"17.0.0","library":native_binding,"driver":native_binding,"locale":native_binding},"consistency_method":"pg_readonly_repeatable_read","consistency_scope":scope_ref,"started_at":"2026-01-01T00:00:00Z","completed_at":"2026-01-01T00:00:00Z","native_evidence":[scope_ref],"captured_inventory":{"schema":schema_ref,"tables":[]},"relation_counts":[],"omissions":[],"losses":[],"diagnostics":[]}),
    );
    let receipt_ref = capture("receipt", "capture-receipt", generic, &receipt);
    let policy = canonical(
        &json!({"format":"regen.db.codec-policy/1","canonicalization":regen_db::CANONICAL,"specification":{"sha256":regen_core::sha256(SPECIFICATION_BYTES),"bytes":SPECIFICATION_BYTES.len()},"type_profile":PG,"schemas":[bind("urn:regen:contract:common:1",regen_core::COMMON_SCHEMA_BYTES)],"ordering":"utf8_keys_tables_tuple_complete_row_bytes_duplicates_retained","escaping":"quote_backslash_controls_u00xx_other_scalars_literal","numeric":"tagged_exact_decimal_ieee_bits_canonical_nan","unicode":"scalar_exact_no_normalization","permitted_losses":[],"reconstruction_support":"primary_output_only","limits":Limits::default()}),
    );
    let policy_ref = capture(
        "policy",
        "codec-policy",
        bind("regen.db.codec-policy/1", &policy),
        &policy,
    );
    let inventory: Json = regen_db::json::parse(
        &canonical(&inventory),
        &Budget::new(Limits::default(), &NeverCancel).unwrap(),
        true,
    )
    .unwrap();
    let logical = regen_db::logical_digest(&inventory, 1 << 20).unwrap();
    let snapshot = canonical(
        &json!({"format":"regen.db.snapshot/1","profile":PG,"layout":regen_db::LAYOUT,"codec_policy":bind("regen.db.codec-policy/1",&policy),"schema":schema_ref,"tables":[],"logical_digest":if tamper {regen_core::sha256(b"wrong digest")}else{logical},"omissions":[],"capture_receipt":receipt_ref}),
    );
    let snapshot_ref = capture("source-snapshot", "snapshot", profile.clone(), &snapshot);
    let prefix = if action == "encode" {
        "codec"
    } else {
        "reconstructed"
    };
    let declarations = if action == "compare" {
        vec![
            json!({"id":"compared","role":"comparison","media_type":"application/json","profile":result,"kind":"report","maximum_bytes":1<<20}),
        ]
    } else {
        vec![
            json!({"id":format!("{prefix}-0"),"role":"schema","media_type":"application/json","profile":profile,"kind":"primary_required","maximum_bytes":8<<20}),
            json!({"id":format!("{prefix}-1"),"role":"capture-evidence","media_type":"application/json","profile":scope_ref.profile(),"kind":"primary_required","maximum_bytes":1<<20}),
            json!({"id":format!("{prefix}-2"),"role":"capture-receipt","media_type":"application/json","profile":receipt_ref.profile(),"kind":"primary_required","maximum_bytes":1<<20}),
            json!({"id":format!("{prefix}-3"),"role":"snapshot","media_type":"application/json","profile":profile,"kind":"primary_required","maximum_bytes":1<<20}),
            json!({"id":"logical","role":"logical-inventory","media_type":"application/json","profile":result,"kind":"report","maximum_bytes":1<<20}),
            json!({"id":"names","role":"output-metadata","media_type":"application/json","profile":result,"kind":"report","maximum_bytes":1<<20}),
        ]
    };
    let mut config = json!({"format":"regen.db.config/1","action":action,"snapshots":if action=="compare"{vec!["source-snapshot","right-snapshot"]}else{vec!["source-snapshot"]},"codec_policy":"policy","common_projection":false,"limits":Limits::default(),"outputs":declarations});
    if action == "encode" {
        config["output_layout"] = json!("codec-ordinals/1");
    }
    if action == "compare" {
        config["comparison_dimension"] = json!("semantic_round_trip");
        config["comparison_inputs"] = json!([
            {"layout":"sealed-package/1","artifacts":["schema","scope","receipt","source-snapshot"]},
            {"layout":"codec-ordinals/1","artifacts":["right-schema","right-scope","right-receipt","right-snapshot"]}
        ]);
    }
    let config = canonical(&config);
    let mut refs = vec![schema_ref, scope_ref, receipt_ref, snapshot_ref, policy_ref];
    let mut bytes = vec![schema, scope, receipt, snapshot, policy];
    if action == "compare" {
        for (index, id) in [
            "right-schema",
            "right-scope",
            "right-receipt",
            "right-snapshot",
        ]
        .iter()
        .enumerate()
        {
            let alias = refs[index]
                .with_view(|a| {
                    ArtifactStorage::from_view(&ArtifactRef {
                        id: &Id(id),
                        display_name: None,
                        ..*a
                    })
                })
                .unwrap();
            refs.push(alias);
            bytes.push(bytes[index].clone());
        }
    }
    for (id, data) in [
        ("regen.db.config/1", CONFIG_SCHEMA_BYTES),
        ("regen.db.result/1", RESULT_SCHEMA_BYTES),
        ("regen.db.profiles/1", PROFILES_BYTES),
    ] {
        refs.push(capture(id, "schema", bind(id, data), data));
        bytes.push(data.to_vec());
    }
    refs.push(capture(
        "compact-dispositions",
        "schema",
        bind(
            "urn:regen:compact-dispositions:2",
            regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES,
        ),
        regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES,
    ));
    bytes.push(regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES.to_vec());
    refs.push(capture(
        "config",
        "config",
        bind("regen.db.config/1", CONFIG_SCHEMA_BYTES),
        &config,
    ));
    bytes.push(config);
    (
        refs,
        bytes,
        declarations
            .iter()
            .map(|d| {
                regen_build::DeclarationStorage::from_json(&serde_json::to_vec(d).unwrap()).unwrap()
            })
            .collect(),
    )
}
fn run(tamper: bool, action: &str) -> (Disposition, usize) {
    let (disposition, count, _) = invoke_fixture(fixture(tamper, action), action, "pass");
    (disposition, count)
}
type Fixture = (
    Vec<ArtifactStorage>,
    Vec<Vec<u8>>,
    Vec<regen_build::DeclarationStorage>,
);
fn invoke_fixture(
    (refs, bytes, declarations): Fixture,
    action: &str,
    verdict: &str,
) -> (Disposition, usize, Option<Value>) {
    let mut reader = BorrowedReader::default();
    for (a, b) in refs.iter().zip(&bytes) {
        reader.insert(a, b).unwrap();
    }
    let configuration: Value =
        serde_json::from_slice(&bytes[refs.iter().position(|a| a.id() == "config").unwrap()])
            .unwrap();
    let input_ids: Vec<_> = if action == "compare" {
        refs.iter()
            .filter(|a| {
                !matches!(
                    a.id(),
                    "policy"
                        | "config"
                        | "regen.db.config/1"
                        | "regen.db.result/1"
                        | "regen.db.profiles/1"
                        | "compact-dispositions"
                )
            })
            .map(|a| a.id().to_owned())
            .collect()
    } else if configuration.get("input_layout").is_some() {
        refs.iter()
            .filter(|a| a.id().starts_with("codec-"))
            .map(|a| a.id().to_owned())
            .collect()
    } else {
        ["schema", "scope", "receipt", "source-snapshot"]
            .iter()
            .map(|id| (*id).to_owned())
            .collect()
    };
    let limits = regen_core::contracts::Limits::bounded();
    let parent = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    let borrowed_refs = refs.iter().collect::<Vec<_>>();
    regen_core::with_artifact_views(&borrowed_refs, |artifacts| {
        let get = |id: &str| artifacts.iter().find(|a| a.id.0 == id).unwrap();
        let inputs = input_ids.iter().map(|id| get(id)).collect::<Vec<_>>();
        let input_role = |role: &str| artifacts.iter().find(|a| a.role.0 == role).unwrap();
        let resource_entries = artifacts
            .iter()
            .filter(|a| {
                matches!(
                    a.id.0,
                    "policy"
                        | "regen.db.config/1"
                        | "regen.db.result/1"
                        | "regen.db.profiles/1"
                        | "compact-dispositions"
                )
            })
            .map(|a| Resource {
                logical_id: &regen_core::contracts::Path("offline"),
                artifact: a,
                kind: if a.id.0 == "policy" {
                    ResourceKind::Data
                } else {
                    ResourceKind::Schema
                },
                base: None,
            })
            .collect::<Vec<_>>();
        let resources = resource_entries.iter().collect::<Vec<_>>();
        let resources = ResourceSet {
            format: ResourceSetFormat,
            resolution: ResourceSetResolution,
            resources: &resources,
            closure_sha256: &Digest(
                "0000000000000000000000000000000000000000000000000000000000000000",
            ),
        };
        let roles = if action == "compare" {
            vec!["comparison"]
        } else {
            vec![
                "schema",
                "capture-evidence",
                "capture-receipt",
                "snapshot",
                "logical-inventory",
                "output-metadata",
            ]
        };
        let output_profiles = roles
            .iter()
            .map(|role| match *role {
                "schema" | "snapshot" => input_role("schema").profile,
                "capture-evidence" => input_role("capture-evidence").profile,
                "capture-receipt" => input_role("capture-receipt").profile,
                _ => get("regen.db.result/1").profile,
            })
            .collect::<Vec<_>>();
        let media = output_profiles
            .iter()
            .map(|p| MediaProfile {
                media_type: "application/json",
                profile: p,
            })
            .collect::<Vec<_>>();
        let media_refs = media.iter().map(|m| vec![m]).collect::<Vec<_>>();
        let role_ids = roles.iter().map(|r| Id(r)).collect::<Vec<_>>();
        let expected = role_ids
            .iter()
            .enumerate()
            .map(|(i, r)| ExpectedOutput {
                role: r,
                kind: if matches!(r.0, "logical-inventory" | "comparison" | "output-metadata") {
                    ExpectedOutputKind::Report
                } else {
                    ExpectedOutputKind::PrimaryRequired
                },
                minimum: 1,
                maximum: 1,
                media_profiles: &media_refs[i],
            })
            .collect::<Vec<_>>();
        let expected_refs = expected.iter().collect::<Vec<_>>();
        let adapter = Id(if action == "compare" {
            "db-comparator"
        } else {
            "db-codec"
        });
        let implementation = Implementation {
            adapter_id: &adapter,
            version: &Version("2.0.0"),
            package_sha256: &Digest(
                "0000000000000000000000000000000000000000000000000000000000000000",
            ),
            descriptor_sha256: &Digest(
                "0000000000000000000000000000000000000000000000000000000000000000",
            ),
            runtime_closure: &ByteBinding {
                sha256: &Digest("0000000000000000000000000000000000000000000000000000000000000000"),
                bytes: 0,
            },
        };
        let operation = match action {
            "compare" => Operation::Compare,
            "encode" => Operation::Serialize,
            _ => Operation::Parse,
        };
        let op = OperationBinding {
            implementation: &implementation,
            operation: &operation,
            profile: input_role("schema").profile,
            config: &BoundDocument {
                artifact: get("config"),
                schema: get("regen.db.config/1").profile,
            },
        };
        let equivalence = EquivalencePolicy {
            id: get("policy").profile,
            object_order: EquivalencePolicyObjectOrder::Insignificant,
            number: EquivalencePolicyNumber::ExactSpelling,
            negative_zero: EquivalencePolicyNegativeZero::Distinct,
            nan: EquivalencePolicyNan::KindEqual,
            unicode: EquivalencePolicyUnicode,
            absence: EquivalencePolicyAbsence,
            record_order: EquivalencePolicyRecordOrder,
            multiplicity: EquivalencePolicyMultiplicity,
            trivia: EquivalencePolicyTrivia::Significant,
            datetime: EquivalencePolicyDatetime::TypedComponents,
            allowed_losses: &[],
        };
        let evaluation = EvaluationPolicy {
            dimensions: &[&Dimension::FormatValidity],
            equivalence: &equivalence,
            inverse_mode: &InverseMode::PrimaryOutputOnly,
            inverse: None,
            comparator: None,
            extractor: &op,
            expected_relation: None,
            isolation: EvaluationPolicyIsolation::TrustedInProcess,
            payload_disclosure_required: &Bool(true),
        };
        let descriptor_op = OperationDescriptor {
            operation: &operation,
            inputs: &[],
            outputs: &[],
            config_schema: get("regen.db.config/1").profile,
            result_schema: get("regen.db.result/1").profile,
            determinism: OperationDescriptorDeterminism::PureDeterministic,
            inverse_relations: &[],
            limits: &limits,
            required_capabilities: &[],
            streaming: &Bool(true),
        };
        let descriptor = AdapterDescriptor {
            format: AdapterDescriptorFormat,
            id: &adapter,
            version: &Version("2.0.0"),
            package_sha256: implementation.package_sha256,
            contract_major: AdapterDescriptorContractMajor,
            minor_min: AdapterDescriptorMinorMin,
            minor_max: AdapterDescriptorMinorMax,
            operations: &[&descriptor_op],
            license_expression: "Apache-2.0",
            notices: &[],
            dependencies: &[],
            targets: &[&Id("compiled-pure")],
        };
        let invocation = Invocation {
            format: InvocationFormat,
            request_id: &Id("pure-provider-test"),
            contract_major: InvocationContractMajor,
            contract_minor: InvocationContractMinor,
            operation: &op,
            inputs: &inputs,
            resources: &resources,
            expected_outputs: &expected_refs,
            evaluation: &evaluation,
            limits: &limits,
        };
        let mut sink = regen_build::StagingSink::new(&declarations, &limits).unwrap();
        let context = regen_core::InvocationContext {
            invocation: &invocation,
            reader: &reader,
            cancellation: &NeverCancel,
        };
        let disposition = if action == "compare" {
            ComparatorProvider::new(&descriptor, Limits::default())
                .unwrap()
                .invoke(&context, &mut sink)
        } else {
            std::fs::create_dir_all(&parent).unwrap();
            let scratch = regen_db::sort::Scratch::create(parent.join(format!(
                "provider-{}-{}-{action}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            )))
            .unwrap();
            CodecProvider::new(&descriptor, scratch, Limits::default())
                .unwrap()
                .invoke(&context, &mut sink)
        };
        let mut observation = None;
        let count = if disposition == Disposition::Completed {
            let generation = sink.finish("pure-provider-test").unwrap();
            if action == "compare" {
                let result: Value = serde_json::from_slice(
                    generation
                        .get("compared")
                        .unwrap()
                        .read_bytes(16_777_216, &regen_core::NeverCancel)
                        .unwrap()
                        .as_ref(),
                )
                .unwrap();
                assert_eq!(result["dimension"], "semantic_round_trip");
                assert_eq!(result["verdict"], verdict);
                assert!(result["expected_relation"].is_null());
                observation = Some(result);
            } else {
                let metadata: Value = serde_json::from_slice(
                    generation
                        .get("names")
                        .unwrap()
                        .read_bytes(16_777_216, &NeverCancel)
                        .unwrap()
                        .as_ref(),
                )
                .unwrap();
                assert_eq!(metadata["format"], "regen.outputs/1");
                assert_eq!(metadata["request_id"], "pure-provider-test");
                let entries = metadata["entries"].as_array().unwrap();
                assert_eq!(entries.len(), 4);
                for entry in entries {
                    let desired: &Value = &entry["artifact"];
                    let id = desired["id"].as_str().unwrap();
                    let observed = generation.get(id).unwrap();
                    assert_eq!(desired["bytes"], observed.metadata.len());
                    assert_eq!(desired["sha256"], observed.metadata.digest());
                    if action == "decode" {
                        assert!(id.starts_with("reconstructed-"));
                        if id == "reconstructed-3" {
                            assert!(desired["display_name"].is_null());
                        } else {
                            assert!(
                                desired["display_name"]
                                    .as_str()
                                    .unwrap()
                                    .ends_with(" source")
                            );
                        }
                    } else {
                        assert!(
                            desired["display_name"]
                                .as_str()
                                .unwrap()
                                .ends_with(" source")
                        );
                        let index: usize = id.strip_prefix("codec-").unwrap().parse().unwrap();
                        let mut source = serde_json::to_value(&refs[index]).unwrap();
                        source["id"] = desired["id"].clone();
                        assert_eq!(desired, &source);
                    }
                }
                observation = Some(metadata);
            }
            generation.outputs().len()
        } else {
            0
        };
        (disposition, count, observation)
    })
}
#[test]
fn ordinary_decode_reconstructs_complete_sealed_package() {
    let (disposition, count) = run(false, "decode");
    assert_eq!(disposition, Disposition::Completed);
    assert_eq!(count, 6);
}
#[test]
fn ordinary_decode_quarantines_logical_digest_tampering() {
    assert_eq!(run(true, "decode").0, Disposition::InvalidInput);
}
#[test]
fn ordinary_encode_emits_complete_sealed_package() {
    let (disposition, count) = run(false, "encode");
    assert_eq!(disposition, Disposition::Completed);
    assert_eq!(count, 6);
}
#[test]
fn independently_selected_ordinary_comparator_uses_semantic_dimension() {
    let (disposition, count) = run(false, "compare");
    assert_eq!(disposition, Disposition::Completed);
    assert_eq!(count, 1);
}

fn replace(fixture: &mut Fixture, id: &str, bytes: Vec<u8>) {
    let index = fixture.0.iter().position(|a| a.id() == id).unwrap();
    let hash = regen_core::sha256(&bytes);
    fixture.0[index] = fixture.0[index]
        .with_view(|a| {
            ArtifactStorage::from_view(&ArtifactRef {
                bytes: bytes.len() as u64,
                sha256: &Digest(&hash),
                ..*a
            })
        })
        .unwrap();
    fixture.1[index] = bytes;
}
fn config(fixture: &Fixture) -> Value {
    serde_json::from_slice(&fixture.1[fixture.0.iter().position(|a| a.id() == "config").unwrap()])
        .unwrap()
}
fn set_config(fixture: &mut Fixture, value: Value) {
    fixture.2 = value["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            regen_build::DeclarationStorage::from_json(&serde_json::to_vec(d).unwrap()).unwrap()
        })
        .collect();
    replace(fixture, "config", canonical(&value));
}
fn ordinal_fixture() -> Fixture {
    let mut fixture = fixture(false, "decode");
    let mut value = config(&fixture);
    for (index, artifact) in fixture.0.iter_mut().enumerate().take(4) {
        *artifact = artifact
            .with_view(|a| {
                ArtifactStorage::from_view(&ArtifactRef {
                    id: &Id(&format!("codec-{index}")),
                    display_name: None,
                    ..*a
                })
            })
            .unwrap();
    }
    value["snapshots"] = json!(["codec-3"]);
    value["input_layout"] = json!("codec-ordinals/1");
    set_config(&mut fixture, value);
    fixture
}
#[test]
fn explicit_ordinal_decode_preserves_payload_labels_without_original_handles() {
    let (disposition, count, metadata) = invoke_fixture(ordinal_fixture(), "decode", "pass");
    assert_eq!(disposition, Disposition::Completed);
    assert_eq!(count, 6);
    let metadata = metadata.unwrap();
    assert_eq!(
        metadata["entries"][0]["artifact"]["display_name"],
        "schema source"
    );
    assert!(metadata["entries"][3]["artifact"]["display_name"].is_null());
}
#[test]
fn ordinal_decode_rejects_reordered_missing_wrong_role_changed_and_unknown_layout() {
    let mut cases = Vec::new();
    let mut reordered = ordinal_fixture();
    reordered.0.swap(0, 1);
    reordered.1.swap(0, 1);
    cases.push(reordered);
    let mut missing = ordinal_fixture();
    missing.0[1] = missing.0[1]
        .with_view(|a| {
            ArtifactStorage::from_view(&ArtifactRef {
                id: &Id("unlisted-scope"),
                ..*a
            })
        })
        .unwrap();
    cases.push(missing);
    let mut wrong = ordinal_fixture();
    wrong.0[3] = wrong.0[3]
        .with_view(|a| {
            ArtifactStorage::from_view(&ArtifactRef {
                role: &Id("other"),
                ..*a
            })
        })
        .unwrap();
    cases.push(wrong);
    let mut changed = ordinal_fixture();
    replace(&mut changed, "codec-0", b"{}\n".to_vec());
    cases.push(changed);
    let mut unknown = ordinal_fixture();
    let mut value = config(&unknown);
    value["input_layout"] = json!("unknown/1");
    set_config(&mut unknown, value);
    cases.push(unknown);
    for case in cases {
        assert_eq!(
            invoke_fixture(case, "decode", "pass").0,
            Disposition::InvalidInput
        );
    }
}

/// Construct two independently sealed *synthetic* packages with the same
/// embedded IDs. This changes receipt/snapshot bindings too, not merely a stale
/// row hash; no actual native receipt is rewritten and no native claim is made.
fn row_comparison(left: i64, right: i64) -> Fixture {
    let mut fixture = fixture(false, "compare");
    let budget = Budget::new(Limits::default(), &NeverCancel).unwrap();
    let table_id = regen_db::table_id("public", "items").unwrap();
    let table = json!({"id":table_id,"schema_name":"public","table_name":"items","columns":[{"name":"value","ordinal":0,"nullable":true,"native_type":{"engine":"postgresql","namespace":"pg_catalog","name":"int8"}}],"constraints":[],"flags":{"engine":"postgresql","relation_kind":"ordinary","persistence":"permanent"}});
    let schema_bytes =
        canonical(&json!({"format":"regen.db.schema/1","profile":PG,"tables":[table]}));
    let schema = regen_db::schema::Schema::decode(&schema_bytes, &budget, true).unwrap();
    let schema_ref = capture("schema", "schema", bind(PG, PROFILES_BYTES), &schema_bytes);
    let base_receipt: Value = serde_json::from_slice(&fixture.1[2]).unwrap();
    let base_snapshot: Value = serde_json::from_slice(&fixture.1[3]).unwrap();
    for (number, value) in [left, right].iter().enumerate() {
        let rows = format!("[{{\"t\":\"int\",\"v\":\"{value}\"}}]\n").into_bytes();
        let digest = regen_db::codec::decode_table(
            &mut std::io::Cursor::new(&rows),
            &schema.tables().unwrap()[0],
            PG,
            &budget,
            |_| Ok(()),
        )
        .unwrap();
        let inventory =
            regen_db::codec::logical_inventory(&schema, &schema_bytes, &[digest]).unwrap();
        let inventory_value: Value =
            serde_json::from_slice(&inventory.canonical(1 << 20).unwrap()).unwrap();
        let row_ref = ArtifactStorage::capture(
            "rows",
            &table_id,
            "application/x-ndjson",
            bind(regen_db::LAYOUT, PROFILES_BYTES),
            &rows,
        )
        .unwrap()
        .with_display_name(Some("Rows 😀".into()))
        .unwrap();
        let entries = json!([{"id":table_id,"schema_name":"public","table_name":"items","rows":1,"artifact":row_ref}]);
        let mut receipt = base_receipt.clone();
        receipt["schema_sha256"] = json!(schema_ref.digest());
        receipt["captured_inventory"] = json!({"schema":schema_ref,"tables":entries});
        receipt["relation_counts"] = inventory_value["tables"].clone();
        let receipt_bytes = canonical(&receipt);
        let receipt_ref = capture(
            "receipt",
            "capture-receipt",
            bind("regen.db.capture-receipt/1", PROFILES_BYTES),
            &receipt_bytes,
        );
        let mut snapshot = base_snapshot.clone();
        snapshot["schema"] = serde_json::to_value(&schema_ref).unwrap();
        snapshot["tables"] = entries;
        snapshot["capture_receipt"] = serde_json::to_value(&receipt_ref).unwrap();
        snapshot["logical_digest"] = json!(regen_db::logical_digest(&inventory, 1 << 20).unwrap());
        let snapshot_bytes = canonical(&snapshot);
        let (schema_id, receipt_id, snapshot_id, row_id) = if number == 0 {
            ("schema", "receipt", "source-snapshot", "rows")
        } else {
            (
                "right-schema",
                "right-receipt",
                "right-snapshot",
                "right-rows",
            )
        };
        replace(&mut fixture, schema_id, schema_bytes.clone());
        replace(&mut fixture, receipt_id, receipt_bytes);
        replace(&mut fixture, snapshot_id, snapshot_bytes);
        let alias = row_ref
            .with_view(|a| {
                ArtifactStorage::from_view(&ArtifactRef {
                    id: &Id(row_id),
                    display_name: if number == 0 { a.display_name } else { None },
                    ..*a
                })
            })
            .unwrap();
        fixture.0.push(alias);
        fixture.1.push(rows);
    }
    let mut value = config(&fixture);
    value["comparison_inputs"][0]["artifacts"] =
        json!(["schema", "rows", "scope", "receipt", "source-snapshot"]);
    value["comparison_inputs"][1]["artifacts"] = json!([
        "right-schema",
        "right-rows",
        "right-scope",
        "right-receipt",
        "right-snapshot"
    ]);
    set_config(&mut fixture, value);
    fixture
}
#[test]
fn closed_comparator_does_not_reread_originals_for_self_consistent_changed_reconstruction() {
    let fixture = row_comparison(1, 2);
    let original: Value = serde_json::from_slice(
        &fixture.1[fixture
            .0
            .iter()
            .position(|a| a.id() == "source-snapshot")
            .unwrap()],
    )
    .unwrap();
    let changed: Value = serde_json::from_slice(
        &fixture.1[fixture
            .0
            .iter()
            .position(|a| a.id() == "right-snapshot")
            .unwrap()],
    )
    .unwrap();
    assert_eq!(
        original["tables"][0]["artifact"]["id"],
        changed["tables"][0]["artifact"]["id"]
    );
    assert_ne!(
        original["tables"][0]["artifact"]["sha256"],
        changed["tables"][0]["artifact"]["sha256"]
    );
    let (disposition, count, result) = invoke_fixture(fixture, "compare", "fail");
    assert_eq!(disposition, Disposition::Completed);
    assert_eq!(count, 1);
    assert_eq!(result.unwrap()["verdict"], "fail");
    assert_eq!(
        invoke_fixture(row_comparison(1, 1), "compare", "pass").0,
        Disposition::Completed
    );
}
#[test]
fn closed_comparator_separately_rejects_stale_hash_and_bad_side_inventories() {
    let mut stale = row_comparison(1, 2);
    replace(
        &mut stale,
        "right-rows",
        b"[{\"t\":\"int\",\"v\":\"3\"}]\n".to_vec(),
    );
    assert_eq!(
        invoke_fixture(stale, "compare", "fail").0,
        Disposition::InvalidInput
    );
    for mutation in 0..4 {
        let mut fixture = row_comparison(1, 2);
        let mut value = config(&fixture);
        match mutation {
            0 => value["comparison_inputs"][1]["artifacts"][0] = json!("schema"),
            1 => {
                value["comparison_inputs"][1]["artifacts"]
                    .as_array_mut()
                    .unwrap()
                    .remove(1);
            }
            2 => value["comparison_inputs"][1]["layout"] = json!("unknown/1"),
            _ => value["comparison_inputs"][1]["artifacts"]
                .as_array_mut()
                .unwrap()
                .swap(0, 1),
        }
        set_config(&mut fixture, value);
        assert_eq!(
            invoke_fixture(fixture, "compare", "fail").0,
            Disposition::InvalidInput
        );
    }
}

/// Exercise the ordinary registry, schema/config admission, isolated source and
/// output parsers, output occurrence custody and Report validation. All records
/// here are explicitly synthetic pure-test records, not native qualifications.
fn host_fixture(
    mut fixture: Fixture,
    action: &str,
    bad_parser: Option<&str>,
) -> regen_core::Result<Value> {
    use regen_build::{ExecutionIdentity, PackageIdentity, ProviderRegistry};
    let limits = regen_core::contracts::Limits::bounded();
    let configuration = config(&fixture);
    let input_ids: Vec<String> = if action == "compare" {
        configuration["comparison_inputs"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|side| {
                side["artifacts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| id.as_str().unwrap().to_owned())
            })
            .collect()
    } else if configuration.get("input_layout").is_some() {
        fixture
            .0
            .iter()
            .filter(|a| a.id().starts_with("codec-"))
            .map(|a| a.id().to_owned())
            .collect()
    } else {
        fixture
            .0
            .iter()
            .take_while(|a| a.role() != "codec-policy")
            .map(|a| a.id().to_owned())
            .collect()
    };
    let source = fixture
        .0
        .iter()
        .filter(|a| input_ids.iter().any(|id| id == a.id()))
        .cloned()
        .collect::<Vec<_>>();
    let source_refs = source.iter().collect::<Vec<_>>();
    let source_payloads = fixture
        .0
        .iter()
        .zip(&fixture.1)
        .filter(|(a, _)| input_ids.iter().any(|id| id == a.id()))
        .map(|(a, bytes)| (a.id().to_owned(), bytes.clone()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let common = bind(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    );
    let validator_config = bind("regen.db.validator-config/1", VALIDATOR_CONFIG_SCHEMA_BYTES);
    let codec_config = bind("regen.db.config/1", CONFIG_SCHEMA_BYTES);
    let result = bind("regen.db.result/1", RESULT_SCHEMA_BYTES);
    let runtime = include_bytes!("provider.rs");
    let mut executable = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
    let size = executable.metadata().unwrap().len();
    let package =
        PackageIdentity::from_reader(&mut executable, size, limits.stream_bytes, &NeverCancel)?;
    regen_core::with_artifact_views(&source_refs, |views| {
        codec_config.with_view(|cc| validator_config.with_view(|vc| result.with_view(|rs| {
        let mut keys = std::collections::BTreeSet::new();
        let media = views.iter().filter(|a| keys.insert((a.media_type, a.profile.id.0, a.profile.sha256.0)))
            .map(|a| MediaProfile { media_type: a.media_type, profile: a.profile }).collect::<Vec<_>>();
        let media_refs = media.iter().collect::<Vec<_>>();
        let report_media = MediaProfile { media_type: "application/json", profile: rs };
        let mut output_media = media_refs.clone();
        output_media.push(&report_media);
        let operation = match action { "compare" => Operation::Compare, "decode" => Operation::Parse, _ => Operation::Serialize };
        let descriptor_op = OperationDescriptor { operation: &operation, inputs: &media_refs, outputs: &output_media,
            config_schema: cc, result_schema: rs, determinism: OperationDescriptorDeterminism::PureDeterministic,
            inverse_relations: &[], limits: &limits, required_capabilities: &[], streaming: &Bool(true) };
        let parser_op = OperationDescriptor { operation: &Operation::Parse, inputs: &media_refs, outputs: &media_refs,
            config_schema: vc, result_schema: rs, determinism: OperationDescriptorDeterminism::PureDeterministic,
            inverse_relations: &[], limits: &limits, required_capabilities: &[], streaming: &Bool(true) };
        let codec_descriptor = AdapterDescriptor { format: AdapterDescriptorFormat, id: &Id("db-subject"), version: &Version("2.0.0"),
            package_sha256: &Digest(package.sha256()), contract_major: AdapterDescriptorContractMajor, minor_min: AdapterDescriptorMinorMin,
            minor_max: AdapterDescriptorMinorMax, operations: &[&descriptor_op], license_expression: "Apache-2.0", notices: &[],
            dependencies: &[], targets: &[&Id("compiled-pure")] };
        let parser_descriptor = AdapterDescriptor { id: &Id("db-validator"), operations: &[&parser_op], ..codec_descriptor };
        let codec_bytes = regen_build::descriptor_json(&codec_descriptor, limits.control_bytes)?;
        let parser_bytes = regen_build::descriptor_json(&parser_descriptor, limits.control_bytes)?;
        let identities = [
            ExecutionIdentity { adapter_id: "db-subject", version: "2.0.0", package: &package, descriptor: &codec_bytes, runtime_closure: runtime },
            ExecutionIdentity { adapter_id: "db-validator", version: "2.0.0", package: &package, descriptor: &parser_bytes, runtime_closure: runtime },
        ];
        let implementations = identities.iter().map(|i| json!({"adapter_id":i.adapter_id,"version":i.version,
            "package_sha256":i.package.sha256(),"descriptor_sha256":regen_core::sha256(i.descriptor),
            "runtime_closure":{"sha256":regen_core::sha256(i.runtime_closure),"bytes":i.runtime_closure.len()}})).collect::<Vec<_>>();
        let get = |id: &str| fixture.0.iter().find(|a| a.id() == id).unwrap().clone();
        let config_artifact = get("config");
        let profile = bind(PG, PROFILES_BYTES);
        let node_operation = json!({"implementation":implementations[0],"operation":operation,"profile":profile,
            "config":{"artifact":config_artifact,"schema":codec_config}});
        let mut resources = fixture.0.iter().filter(|a| !input_ids.iter().any(|id| id == a.id())).map(|a|
            json!({"logical_id":a.id(),"artifact":a,"kind":if a.role()=="schema" {"schema"} else {"data"},"base":null})).collect::<Vec<_>>();
        let policy_bytes = {
        let mut add = |id: &str, role: &str, binding: &BindingStorage, bytes: Vec<u8>, kind: &str| {
            let artifact = ArtifactStorage::capture(id, role, "application/json", binding.clone(), &bytes).unwrap();
            resources.push(json!({"logical_id":id,"artifact":artifact,"kind":kind,"base":null}));
            fixture.0.push(artifact.clone()); fixture.1.push(bytes);
            artifact
        };
        add("common", "schema", &common, regen_core::COMMON_SCHEMA_BYTES.to_vec(), "schema");
        add("validator-schema", "schema", &validator_config, VALIDATOR_CONFIG_SCHEMA_BYTES.to_vec(), "schema");
        // Supply profile bytes for caller-owned evidence, not a native proof.
        for (index, a) in source.iter().enumerate().filter(|(_, a)| a.role()=="capture-evidence") {
            let bytes = source_payloads[a.id()].clone();
            add(&format!("evidence-profile-{index}"), "schema", a.profile(), bytes, "schema");
        }
        let mut table_groups = Vec::new();
        let sides = if action == "compare" { configuration["comparison_inputs"].as_array().unwrap().clone() }
            else { vec![json!({"artifacts":input_ids})] };
        for (number, side) in sides.iter().enumerate() {
            let ids = side["artifacts"].as_array().unwrap();
            let schema = source.iter().find(|a| a.id() == ids[0].as_str().unwrap()).unwrap();
            let mut tables = ids.iter().filter(|id| source.iter().any(|a|
                a.id() == id.as_str().unwrap() && a.media_type()=="application/x-ndjson")).cloned().collect::<Vec<_>>();
            for output in configuration["outputs"].as_array().unwrap().iter().filter(|o| o["media_type"]=="application/x-ndjson") {
                tables.push(output["id"].clone());
            }
            if !tables.is_empty() {
                let raw = source_payloads[schema.id()].clone();
                let schema_id = format!("table-schema-{number}");
                add(&schema_id, "schema", schema.profile(), raw, "data");
                table_groups.push(json!({"schema":schema_id,"artifacts":tables}));
            }
        }
        let mut parsers = Vec::new();
        for (index, pair) in media.iter().enumerate() {
            let binding = BindingStorage::new(pair.profile.id.0, pair.profile.version.0, pair.profile.sha256.0)?;
            let grammar = if pair.media_type == "application/x-ndjson" { "table" }
                else if pair.profile.id.0 == "regen.db.capture-receipt/1" { "capture-receipt" }
                else if pair.profile.id.0 == PG { "relational-metadata" } else { "metadata-json" };
            let mut body = json!({"format":"regen.db.validator-config/1","grammar":grammar,"media_type":pair.media_type,
                "profile":binding,"canonical":false,"limits":Limits::default()});
            if grammar == "table" { body["table_schemas"] = json!(table_groups); body["canonical"] = json!(action != "encode"); }
            if bad_parser == Some("wrong-profile") && index == 0 { body["profile"] = json!(bind("wrong-profile", b"wrong")); }
            if bad_parser == Some("opaque-db") && index == 0 { body["grammar"] = json!("metadata-json"); }
            let parser_config = add(&format!("parser-config-{index}"), "configuration", &validator_config, canonical(&body), "data");
            let parser = json!({"implementation":implementations[1],"operation":"parse","profile":binding,
                "config":{"artifact":parser_config,"schema":validator_config}});
            add(&format!("parser-{index}"), "format-validator", &common, canonical(&parser), "data");
            parsers.push(parser);
        }
        for (index, declaration) in configuration["outputs"].as_array().unwrap().iter().enumerate() {
            add(&format!("declaration-{index}"), "output-declaration", &common, canonical(declaration), "data");
        }
        let policy = json!({"dimensions":["format_validity"],"equivalence":{"id":profile,"object_order":"insignificant",
            "number":"exact_spelling","negative_zero":"distinct","nan":"kind_equal","unicode":"scalar_exact","absence":"distinct_from_null",
            "record_order":"significant","multiplicity":"preserved","trivia":"significant","datetime":"typed_components","allowed_losses":[]},
            "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[0],"expected_relation":null,
            "isolation":"trusted_in_process","payload_disclosure_required":false});
        let policy_bytes = canonical(&policy);
        add("host-policy", "evaluation-policy", &common, policy_bytes.clone(), "data");
        policy_bytes
        };
        let mut expected = Vec::<Value>::new();
        for declaration in configuration["outputs"].as_array().unwrap() {
            let role = declaration["role"].as_str().unwrap();
            if let Some(entry) = expected.iter_mut().find(|e| e["role"] == role) {
                entry["minimum"] = json!(entry["minimum"].as_u64().unwrap()+1);
                entry["maximum"] = entry["minimum"].clone();
                if !entry["media_profiles"].as_array().unwrap().iter().any(|p| p["profile"] == declaration["profile"]) {
                    entry["media_profiles"].as_array_mut().unwrap().push(json!({"media_type":declaration["media_type"],"profile":declaration["profile"]}));
                }
            } else {
                expected.push(json!({"role":role,"kind":declaration["kind"],"minimum":1,"maximum":1,
                    "media_profiles":[{"media_type":declaration["media_type"],"profile":declaration["profile"]}]}));
            }
        }
        let inputs = source.iter().map(|a| json!({"role":a.role(),"artifact_id":a.id()})).collect::<Vec<_>>();
        let mut plan = json!({"format":"regen.build-plan/1","inputs":source,"nodes":[{"id":"subject","kind":"adapter",
            "operation":node_operation,"inputs":inputs,"resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1",
            "resources":resources,"closure_sha256":"0".repeat(64)},"outputs":expected,"depends_on":[]}],"destinations":[],"limits":limits});
        let provisional = canonical(&plan);
        let document = regen_formats::json::Document::parse(&provisional, &limits)?;
        let closure = regen_build::wire::with_plan(&document, |p| regen_build::resource_closure_sha256(p.nodes[0].resources))?;
        plan["nodes"][0]["resources"]["closure_sha256"] = json!(closure);
        let bytes = canonical(&plan);
        let document = regen_formats::json::Document::parse(&bytes, &limits)?;
        let mut reader = BorrowedReader::default();
        for (artifact, bytes) in fixture.0.iter().zip(&fixture.1) { reader.insert(artifact, bytes)?; }
        let validator = FormatValidator::new(&parser_descriptor, Limits::default())?;
        let comparator = ComparatorProvider::new(&codec_descriptor, Limits::default())?;
        let parent = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&parent).unwrap();
        let custody = regen_core::ByteLedger::new(limits.spool_bytes.min(Limits::default().spool_bytes));
        let codec = CodecProvider::new(&codec_descriptor, regen_db::sort::Scratch::create_shared(parent.join(format!(
            "ordinary-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))), custody.clone())?, Limits::default())?;
        let mut registry = ProviderRegistry::default();
        registry.set_payload_store(regen_build::PayloadStore::memory_shared(&limits, custody));
        registry.register(None, &validator, &identities[1], &limits)?;
        registry.register(None, if action=="compare" { &comparator as &dyn OperationProvider } else { &codec }, &identities[0], &limits)?;
        registry.bind_policy_bytes("subject", &policy_bytes, &limits)?;
        let evaluation = regen_build::wire::with_plan(&document, |p|
            regen_build::evaluate(p, "db-ordinary-test", &reader, &registry, &NeverCancel))
            .inspect_err(|_| eprintln!("ordinary provider observations: {:?}", registry.provider_diagnostics()))?;
        let mut outputs = serde_json::Map::new();
        for artifact in evaluation.generation.outputs() {
            let report = configuration["outputs"].as_array().unwrap().iter().any(|declaration|
                declaration["id"] == artifact.metadata.id() && declaration["kind"] == "report");
            outputs.insert(artifact.metadata.id().to_owned(), json!({"artifact":artifact.metadata,
                "bytes":artifact.read_bytes(if report { limits.report_bytes } else { limits.control_bytes }, &NeverCancel)?.as_ref()}));
        }
        Ok(Value::Object(outputs))
    })))
    })
}

#[test]
fn registry_encode_uses_distinct_occurrences_and_preserves_native_package_bytes() {
    let fixture = fixture(false, "encode");
    let expected = fixture.1[..4].to_vec();
    let outputs = host_fixture(fixture, "encode", None).unwrap();
    for (index, bytes) in expected.iter().enumerate() {
        assert_eq!(outputs[format!("codec-{index}")]["bytes"], json!(bytes));
    }
}
#[test]
fn registry_decode_never_needs_original_handles() {
    let fixture = ordinal_fixture();
    let expected = fixture.1[..4].to_vec();
    let outputs = host_fixture(fixture, "decode", None).unwrap();
    for (index, bytes) in expected.iter().enumerate() {
        assert_eq!(
            outputs[format!("reconstructed-{index}")]["bytes"],
            json!(bytes)
        );
    }
}
#[test]
fn registry_parser_rejects_wrong_binding_and_fake_opaque_db_grammar() {
    for mutation in ["wrong-profile", "opaque-db"] {
        let error = host_fixture(fixture(false, "encode"), "encode", Some(mutation)).unwrap_err();
        assert_eq!(error.code, "original_format_validity");
    }
}
#[test]
fn registry_comparator_detects_selfconsistent_wrong_reconstruction() {
    let outputs = host_fixture(row_comparison(1, 2), "compare", None).unwrap();
    let bytes: Vec<u8> = serde_json::from_value(outputs["compared"]["bytes"].clone()).unwrap();
    let report: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(report["verdict"], "fail");
}
#[test]
fn registry_typed_parser_rejects_wrong_native_cell_type() {
    let mut fixture = row_comparison(1, 1);
    replace(
        &mut fixture,
        "right-rows",
        b"[{\"t\":\"text\",\"v\":\"1\"}]\n".to_vec(),
    );
    let error = host_fixture(fixture, "compare", None).unwrap_err();
    assert_eq!(error.disposition, Disposition::InvalidInput);
    assert_eq!(error.code, "original_format_validity");
}

#[test]
fn registry_encode_keeps_supported_noncanonical_source_schema() {
    let mut fixture = fixture(false, "encode");
    let canonical_schema = fixture.1[0].clone();
    let original_receipt = fixture.1[2].clone();
    replace(
        &mut fixture,
        "schema",
        format!(
            "  {} ",
            String::from_utf8(canonical_schema.clone()).unwrap()
        )
        .into_bytes(),
    );
    let mut snapshot: Value = serde_json::from_slice(&fixture.1[3]).unwrap();
    snapshot["schema"] = serde_json::to_value(&fixture.0[0]).unwrap();
    replace(&mut fixture, "source-snapshot", canonical(&snapshot));
    let outputs = host_fixture(fixture, "encode", None).unwrap();
    assert_eq!(outputs["codec-0"]["bytes"], json!(canonical_schema));
    assert_eq!(outputs["codec-2"]["bytes"], json!(original_receipt));
}

#[cfg(feature = "source-extraction")]
#[test]
fn normalized_metadata_and_rows_keep_complete_actual_output_origins_without_preservation_claims() {
    for with_table in [false, true] {
        let mut fixture = if with_table {
            let original = row_comparison(1, 1);
            let mut ordered = (Vec::new(), Vec::new(), Vec::new());
            for id in [
                "schema",
                "rows",
                "scope",
                "receipt",
                "source-snapshot",
                "policy",
                "regen.db.config/1",
                "regen.db.result/1",
                "regen.db.profiles/1",
                "compact-dispositions",
                "config",
            ] {
                let index = original.0.iter().position(|a| a.id() == id).unwrap();
                ordered.0.push(original.0[index].clone());
                ordered.1.push(original.1[index].clone());
            }
            ordered
        } else {
            fixture(false, "encode")
        };
        let count = if with_table { 5 } else { 4 };
        let canonical_package = fixture.1[..count].to_vec();
        let result = bind("regen.db.result/1", RESULT_SCHEMA_BYTES);
        let mut outputs = fixture.0[..count].iter().enumerate().map(|(index, artifact)|
            json!({"id":format!("codec-{index}"),"role":artifact.role(),"media_type":artifact.media_type(),
                "profile":artifact.profile(),"kind":"primary_required","maximum_bytes":16<<20})).collect::<Vec<_>>();
        for role in [
            "logical-inventory",
            "output-metadata",
            "output-inventory",
            "dispositions",
            "provenance",
        ] {
            outputs.push(
                json!({"id":role,"role":role,"media_type":"application/json","profile":result,
                "kind":"report","maximum_bytes":16<<20}),
            );
        }
        set_config(
            &mut fixture,
            json!({"format":"regen.db.config/1","action":"encode","snapshots":["source-snapshot"],
            "codec_policy":"policy","common_projection":false,"output_layout":"codec-ordinals/1",
            "limits":Limits::default(),"outputs":outputs}),
        );
        replace(
            &mut fixture,
            "schema",
            format!(
                "  {} ",
                String::from_utf8(canonical_package[0].clone()).unwrap()
            )
            .into_bytes(),
        );
        if with_table {
            replace(
                &mut fixture,
                "rows",
                b"[{ \"v\":\"1\", \"t\":\"int\" }]\n".to_vec(),
            );
        }
        let snapshot_index = count - 1;
        let mut snapshot: Value = serde_json::from_slice(&fixture.1[snapshot_index]).unwrap();
        snapshot["schema"] = json!(fixture.0[0]);
        if with_table {
            snapshot["tables"][0]["artifact"] = json!(fixture.0[1]);
        }
        replace(&mut fixture, "source-snapshot", canonical(&snapshot));
        let original = fixture.0[..count].to_vec();
        let observed = host_fixture(fixture, "encode", None).unwrap();
        for (index, expected) in canonical_package.iter().enumerate() {
            assert_eq!(observed[format!("codec-{index}")]["bytes"], json!(expected));
        }
        let bytes: Vec<u8> =
            serde_json::from_value(observed["provenance"]["bytes"].clone()).unwrap();
        let provenance: Value = serde_json::from_slice(&bytes).unwrap();
        let edges = provenance["edges"].as_array().unwrap();
        for index in (0..count)
            .filter(|index| *index == 0 || *index == snapshot_index || with_table && *index == 1)
        {
            let target = &observed[format!("codec-{index}")]["artifact"];
            let mut lexical = Vec::new();
            let mut identities = std::collections::BTreeSet::new();
            for edge in edges
                .iter()
                .filter(|edge| edge["output"]["selector"]["span"]["artifact_id"] == target["id"])
            {
                assert_eq!(edge["relation"], "normalization");
                assert_eq!(
                    edge["sources"],
                    json!([{"kind":"known","selector":{"span":{
                    "artifact_id":original[index].id(),"sha256":original[index].digest(),
                    "start":0,"end":original[index].len()},"json_pointer":null},"unit":null}])
                );
                let unit = &edge["output"]["unit"];
                assert!(identities.insert(unit["id"].as_str().unwrap()));
                assert_eq!(unit["span"], edge["output"]["selector"]["span"]);
                assert_eq!(unit["span"]["sha256"], target["sha256"]);
                if unit["universe"] == "lexical_trivia" {
                    lexical.push((
                        unit["span"]["start"].as_u64().unwrap(),
                        unit["span"]["end"].as_u64().unwrap(),
                    ));
                }
            }
            lexical.sort_unstable();
            let mut end = 0;
            for (start, next) in lexical {
                assert_eq!(start, end);
                assert!(next > start);
                end = next;
            }
            assert_eq!(end, target["bytes"].as_u64().unwrap());
        }
        let bytes: Vec<u8> =
            serde_json::from_value(observed["dispositions"]["bytes"].clone()).unwrap();
        let dispositions: Value = serde_json::from_slice(&bytes).unwrap();
        for row in &dispositions.as_array().unwrap()[5..] {
            let owner = row[0]
                .as_str()
                .unwrap()
                .split('/')
                .next()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            if owner == 0 || owner == snapshot_index || with_table && owner == 1 {
                assert_eq!(row[1], "unknown");
                assert_eq!(row[2], json!([]));
            }
        }
    }
}

#[cfg(feature = "source-extraction")]
#[test]
fn canonical_ordinals_and_inverse_survive_reordered_two_table_sources() {
    let original = row_comparison(1, 1);
    let position = |id: &str| original.0.iter().position(|a| a.id() == id).unwrap();
    let budget = Budget::new(Limits::default(), &NeverCancel).unwrap();
    let mut schema_value: Value = serde_json::from_slice(&original.1[position("schema")]).unwrap();
    let mut second = schema_value["tables"][0].clone();
    second["id"] = json!(regen_db::table_id("public", "more").unwrap());
    second["table_name"] = json!("more");
    schema_value["tables"]
        .as_array_mut()
        .unwrap()
        .push(second.clone());
    let schema_bytes = canonical(&schema_value);
    let schema = regen_db::schema::Schema::decode(&schema_bytes, &budget, true).unwrap();
    let schema_ref = capture("schema", "schema", bind(PG, PROFILES_BYTES), &schema_bytes);
    let rows = [
        original.1[position("rows")].clone(),
        b"[{\"t\":\"int\",\"v\":\"2\"}]\n".to_vec(),
    ];
    let row_refs = [
        original.0[position("rows")].clone(),
        ArtifactStorage::capture(
            "rows-more",
            second["id"].as_str().unwrap(),
            "application/x-ndjson",
            bind(regen_db::LAYOUT, PROFILES_BYTES),
            &rows[1],
        )
        .unwrap(),
    ];
    let digests = schema
        .tables()
        .unwrap()
        .iter()
        .zip(&rows)
        .map(|(table, bytes)| {
            regen_db::codec::decode_table(
                &mut std::io::Cursor::new(bytes),
                table,
                PG,
                &budget,
                |_| Ok(()),
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let inventory = regen_db::codec::logical_inventory(&schema, &schema_bytes, &digests).unwrap();
    let inventory_value: Value =
        serde_json::from_slice(&inventory.canonical(1 << 20).unwrap()).unwrap();
    let entries = schema_value["tables"].as_array().unwrap().iter().zip(&row_refs).map(|(table, artifact)|
        json!({"id":table["id"],"schema_name":"public","table_name":table["table_name"],"rows":1,"artifact":artifact})).collect::<Vec<_>>();
    let mut receipt: Value = serde_json::from_slice(&original.1[position("receipt")]).unwrap();
    receipt["schema_sha256"] = json!(schema_ref.digest());
    receipt["captured_inventory"] = json!({"schema":schema_ref,"tables":entries});
    receipt["relation_counts"] = inventory_value["tables"].clone();
    let receipt_bytes = canonical(&receipt);
    let receipt_ref = capture(
        "receipt",
        "capture-receipt",
        bind("regen.db.capture-receipt/1", PROFILES_BYTES),
        &receipt_bytes,
    );
    let mut snapshot: Value =
        serde_json::from_slice(&original.1[position("source-snapshot")]).unwrap();
    snapshot["schema"] = json!(schema_ref);
    snapshot["tables"] = json!(entries);
    snapshot["capture_receipt"] = json!(receipt_ref);
    snapshot["logical_digest"] = json!(regen_db::logical_digest(&inventory, 1 << 20).unwrap());
    let snapshot_bytes = canonical(&snapshot);
    let snapshot_ref = capture(
        "source-snapshot",
        "snapshot",
        bind(PG, PROFILES_BYTES),
        &snapshot_bytes,
    );
    let mut fixture: Fixture = (
        vec![
            schema_ref,
            row_refs[0].clone(),
            row_refs[1].clone(),
            original.0[position("scope")].clone(),
            receipt_ref,
            snapshot_ref,
        ],
        vec![
            schema_bytes,
            rows[0].clone(),
            rows[1].clone(),
            original.1[position("scope")].clone(),
            receipt_bytes,
            snapshot_bytes,
        ],
        Vec::new(),
    );
    let expected = fixture.1.clone();
    for id in [
        "policy",
        "regen.db.config/1",
        "regen.db.result/1",
        "regen.db.profiles/1",
        "compact-dispositions",
        "config",
    ] {
        fixture.0.push(original.0[position(id)].clone());
        fixture.1.push(original.1[position(id)].clone());
    }
    let configure = |artifacts: &[ArtifactStorage], action: &str| {
        let prefix = if action == "encode" {
            "codec"
        } else {
            "reconstructed"
        };
        let mut outputs = artifacts.iter().enumerate().map(|(index, artifact)|
            json!({"id":format!("{prefix}-{index}"),"role":artifact.role(),"media_type":artifact.media_type(),
                "profile":artifact.profile(),"kind":"primary_required","maximum_bytes":16<<20})).collect::<Vec<_>>();
        let reports = if action == "encode" {
            &[
                "logical-inventory",
                "output-metadata",
                "output-inventory",
                "dispositions",
                "provenance",
            ][..]
        } else {
            &["logical-inventory", "output-metadata"][..]
        };
        for role in reports {
            outputs.push(json!({"id":role,"role":role,"media_type":"application/json",
                "profile":bind("regen.db.result/1",RESULT_SCHEMA_BYTES),"kind":"report","maximum_bytes":16<<20}));
        }
        let mut value = json!({"format":"regen.db.config/1","action":action,"snapshots":[if action=="encode" {"source-snapshot"} else {"codec-5"}],
            "codec_policy":"policy","common_projection":false,"limits":Limits::default(),"outputs":outputs});
        value[if action == "encode" {
            "output_layout"
        } else {
            "input_layout"
        }] = json!("codec-ordinals/1");
        value
    };
    let config = configure(&fixture.0[..6], "encode");
    set_config(&mut fixture, config);
    schema_value["tables"].as_array_mut().unwrap().reverse();
    replace(&mut fixture, "schema", canonical(&schema_value));
    replace(
        &mut fixture,
        "rows",
        b"[{ \"v\":\"1\", \"t\":\"int\" }]\n".to_vec(),
    );
    replace(
        &mut fixture,
        "rows-more",
        b"[ { \"t\":\"int\", \"v\":\"2\" } ]\n".to_vec(),
    );
    snapshot["schema"] = json!(fixture.0[0]);
    snapshot["tables"][0]["artifact"] = json!(fixture.0[1]);
    snapshot["tables"][1]["artifact"] = json!(fixture.0[2]);
    snapshot["tables"].as_array_mut().unwrap().reverse();
    replace(&mut fixture, "source-snapshot", canonical(&snapshot));
    let source_rows = [fixture.0[1].clone(), fixture.0[2].clone()];
    fixture.0.swap(1, 2);
    fixture.1.swap(1, 2);
    let resource_refs = fixture.0[6..].to_vec();
    let resource_bytes = fixture.1[6..].to_vec();
    let mut encoded = host_fixture(fixture, "encode", None).unwrap();
    for (index, bytes) in expected.iter().enumerate() {
        assert_eq!(encoded[format!("codec-{index}")]["bytes"], json!(bytes));
    }
    let provenance_bytes: Vec<u8> =
        serde_json::from_value(encoded["provenance"]["bytes"].take()).unwrap();
    let provenance: Value = serde_json::from_slice(&provenance_bytes).unwrap();
    for (index, source) in source_rows.iter().enumerate() {
        let id = format!("codec-{}", index + 1);
        let mut lexical = Vec::new();
        for edge in provenance["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|edge| edge["output"]["selector"]["span"]["artifact_id"] == id)
        {
            assert_eq!(edge["relation"], "normalization");
            assert_eq!(
                edge["sources"][0]["selector"]["span"]["artifact_id"],
                source.id()
            );
            assert_eq!(
                edge["sources"][0]["selector"]["span"]["sha256"],
                source.digest()
            );
            if edge["output"]["unit"]["universe"] == "lexical_trivia" {
                let span = &edge["output"]["unit"]["span"];
                lexical.push((
                    span["start"].as_u64().unwrap(),
                    span["end"].as_u64().unwrap(),
                ));
            }
        }
        lexical.sort_unstable();
        let mut end = 0;
        for (start, next) in lexical {
            assert_eq!(start, end);
            assert!(next > start);
            end = next;
        }
        assert_eq!(end, expected[index + 1].len() as u64);
    }
    drop(provenance);
    drop(provenance_bytes);
    let mut inverse: Fixture = (Vec::new(), Vec::new(), Vec::new());
    for index in 0..6 {
        let output = &mut encoded[format!("codec-{index}")];
        let artifact: ArtifactStorage = serde_json::from_value(output["artifact"].take()).unwrap();
        // Match the host's explicit anonymous inverse transport, not the
        // descriptive names attached to accepted forward output metadata.
        // The actual package bytes and embedded names remain unchanged.
        inverse.0.push(artifact.with_display_name(None).unwrap());
        inverse
            .1
            .push(serde_json::from_value(output["bytes"].take()).unwrap());
    }
    let config = configure(&inverse.0, "decode");
    inverse.0.extend(resource_refs);
    inverse.1.extend(resource_bytes);
    set_config(&mut inverse, config);
    drop(encoded);
    let decoded = host_fixture(inverse, "decode", None).unwrap();
    for (index, bytes) in expected.iter().enumerate() {
        assert_eq!(
            decoded[format!("reconstructed-{index}")]["bytes"],
            json!(bytes)
        );
    }
}

#[test]
fn codec_occurrence_contract_rejects_legacy_collisions_and_nonclosed_order() {
    for mutation in 0..5 {
        let mut fixture = fixture(false, "encode");
        let mut value = config(&fixture);
        match mutation {
            0 => {
                value.as_object_mut().unwrap().remove("output_layout");
            }
            1 => value["output_layout"] = json!("unknown/1"),
            2 => value["outputs"].as_array_mut().unwrap().swap(0, 1),
            3 => value["outputs"][4]["id"] = json!("schema"),
            _ => {
                value["outputs"].as_array_mut().unwrap().pop();
            }
        }
        set_config(&mut fixture, value);
        assert_eq!(
            invoke_fixture(fixture, "encode", "pass").0,
            Disposition::InvalidInput
        );
    }
}

#[test]
fn registry_row_format_failure_is_not_deferred_to_package_closure() {
    for rows in [
        b"[{\"t\":\"int\",\"v\":\"9223372036854775808\"}]\n".as_slice(),
        b"[{\"t\":\"int\",\"v\":\"1\"}]".as_slice(),
        b"[{\"t\":\"int\",\"v\":\"2\"}]\n[{\"t\":\"int\",\"v\":\"1\"}]\n".as_slice(),
    ] {
        let mut fixture = row_comparison(1, 1);
        replace(&mut fixture, "right-rows", rows.to_vec());
        let error = host_fixture(fixture, "compare", None).unwrap_err();
        assert_eq!(error.disposition, Disposition::InvalidInput);
        assert_eq!(error.code, "original_format_validity");
    }
}

fn row_ordinal_fixture() -> Fixture {
    let original = row_comparison(1, 1);
    let value = config(&original);
    let ids = value["comparison_inputs"][0]["artifacts"]
        .as_array()
        .unwrap();
    let mut refs = Vec::new();
    let mut bytes = Vec::new();
    let mut declarations = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        let position = original
            .0
            .iter()
            .position(|a| a.id() == id.as_str().unwrap())
            .unwrap();
        let artifact = original.0[position]
            .with_view(|a| {
                ArtifactStorage::from_view(&ArtifactRef {
                    id: &Id(&format!("codec-{index}")),
                    display_name: None,
                    ..*a
                })
            })
            .unwrap();
        declarations.push(json!({"id":format!("reconstructed-{index}"),"role":artifact.role(),"media_type":artifact.media_type(),
            "profile":artifact.profile(),"kind":"primary_required","maximum_bytes":16<<20}));
        refs.push(artifact);
        bytes.push(original.1[position].clone());
    }
    for (artifact, payload) in original.0.iter().zip(&original.1).filter(|(a, _)| {
        matches!(
            a.id(),
            "policy"
                | "regen.db.config/1"
                | "regen.db.result/1"
                | "regen.db.profiles/1"
                | "compact-dispositions"
                | "config"
        )
    }) {
        refs.push(artifact.clone());
        bytes.push(payload.clone());
    }
    let report_profile = bind("regen.db.result/1", RESULT_SCHEMA_BYTES);
    for (id, role) in [
        ("logical", "logical-inventory"),
        ("names", "output-metadata"),
    ] {
        declarations.push(
            json!({"id":id,"role":role,"media_type":"application/json","profile":report_profile,
            "kind":"report","maximum_bytes":1<<20}),
        );
    }
    let config = json!({"format":"regen.db.config/1","action":"decode","snapshots":["codec-4"],"codec_policy":"policy",
        "input_layout":"codec-ordinals/1","common_projection":false,"limits":Limits::default(),"outputs":declarations});
    let mut fixture = (refs, bytes, Vec::new());
    set_config(&mut fixture, config);
    fixture
}

#[test]
fn registry_typed_inverse_reads_only_ordinal_package_and_declared_schema_resources() {
    let fixture = row_ordinal_fixture();
    let expected = fixture.1[..5].to_vec();
    assert!(!fixture.0.iter().any(|a| matches!(
        a.id(),
        "schema" | "rows" | "scope" | "receipt" | "source-snapshot"
    )));
    let outputs = host_fixture(fixture, "decode", None).unwrap();
    for (index, bytes) in expected.iter().enumerate() {
        assert_eq!(
            outputs[format!("reconstructed-{index}")]["bytes"],
            json!(bytes)
        );
    }
}

#[test]
fn registry_local_metadata_validity_does_not_establish_relational_closure() {
    let mut fixture = fixture(false, "encode");
    let mut snapshot: Value = serde_json::from_slice(&fixture.1[3]).unwrap();
    snapshot["schema"]["id"] = json!("absent-schema-member");
    replace(&mut fixture, "source-snapshot", canonical(&snapshot));
    let error = host_fixture(fixture, "encode", None).unwrap_err();
    assert_eq!(error.disposition, Disposition::InvalidInput);
    // Every isolated parser can admit the local grammar; only whole-package
    // execution discovers that the exact reference is outside its sealed inputs.
    assert_eq!(error.code, "provider_operation");
    assert_eq!(error.phase, DiagnosticPhase::Operation);
}

#[path = "support/receipt_binding.rs"]
mod receipt_binding_cases;

#[test]
fn capture_request_local_grammar_is_closed_and_never_authority() {
    let request = json!({"format":"regen.db.capture-request/1","request_id":"supplied-request",
        "source_binding_id":"supplied-source","selection_policy_sha256":regen_core::sha256(b"explicit finite test selection"),
        "consistency":"sqlite_read_transaction","profile":regen_db::SQLITE,"limits":Limits::default()});
    let budget = Budget::new(Limits::default(), &NeverCancel).unwrap();
    let parsed = regen_db::json::parse(&canonical(&request), &budget, false).unwrap();
    regen_db::records::capture_request(&parsed, &budget).unwrap();
    for mutation in 0..4 {
        let mut invalid = request.clone();
        match mutation {
            0 => invalid["consistency"] = json!("read_committed"),
            1 => invalid["ambient_connection"] = json!("not-a-capability"),
            2 => invalid["limits"]["rows"] = json!(0),
            _ => invalid["profile"] = json!("unknown-native-profile"),
        }
        let parsed = regen_db::json::parse(&canonical(&invalid), &budget, false).unwrap();
        assert!(regen_db::records::capture_request(&parsed, &budget).is_err());
    }
}
