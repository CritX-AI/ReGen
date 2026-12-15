// SPDX-License-Identifier: Apache-2.0
use regen_build::{
    COMMON_SCHEMA_SHA256, ExecutionIdentity, PROFILES_SHA256, evaluate, wire::with_plan,
};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, NeverCancel, contracts::Limits, sha256,
    with_artifact_views,
};
use regen_formats::json::Document;
use serde_json::{Value, json};

fn binding(id: &str, digest: &str) -> BindingStorage {
    BindingStorage::new(id, "1.0.0", digest).unwrap()
}
struct Fixture {
    plan: Value,
    artifacts: Vec<(ArtifactStorage, Vec<u8>)>,
    package: regen_build::PackageIdentity,
    descriptor: Vec<u8>,
    runtime: Vec<u8>,
}
impl Fixture {
    fn new() -> Self {
        // The package binding is the actual running native test executable,
        // not an invented digest standing in for an unobserved provider.
        let executable = std::env::current_exe().unwrap();
        let package = regen_build::host::HostRoot::authorize(executable.parent().unwrap())
            .unwrap()
            .observe_package(
                executable.file_name().unwrap().to_str().unwrap(),
                Limits::bounded().stream_bytes,
                &NeverCancel,
            )
            .unwrap();
        let descriptor = regen_build::json::with_descriptor(&package, |descriptor| {
            regen_build::descriptor_json(descriptor, Limits::bounded().control_bytes)
        })
        .unwrap();
        let runtime = serde_json::to_vec(&json!({"compiled_test_executable_sha256":package.sha256(),"runtime_custody":"not_independently_qualified"})).unwrap();
        let mut artifacts = Vec::new();
        let profile = binding("json-rfc8259-unique-utf8", PROFILES_SHA256);
        let schema_binding = binding("urn:regen:contract:common:1", COMMON_SCHEMA_SHA256);
        for (id,role,profile,bytes) in [
            ("input","input",profile.clone(),br#"{"keep":false,"null":null,"n":9007199254740993,"drop":7}"#.to_vec()),
            ("config","config",schema_binding.clone(),br#"{"format":"regen.select-config/1","paths":[[{"kind":"key","key":"keep"}],[{"kind":"key","key":"null"}],[{"kind":"key","key":"n"}]],"missing":"reject"}"#.to_vec()),
            ("common","schema",schema_binding.clone(),regen_core::COMMON_SCHEMA_BYTES.to_vec()),
            ("profiles","schema",profile.clone(),regen_core::PROFILES_BYTES.to_vec()),
            ("declaration","output-declaration",schema_binding.clone(),serde_json::to_vec(&json!({"id":"output","role":"primary","media_type":"application/json","profile":profile,"kind":"primary_required","maximum_bytes":4096})).unwrap()),
            ("parser-config","parser-configuration",schema_binding.clone(),serde_json::to_vec(&json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"})).unwrap()),
        ] { artifacts.push((ArtifactStorage::capture(id,role,"application/json",profile,&bytes).unwrap(),bytes)); }
        let metadata = |id: &str| {
            serde_json::to_value(&artifacts.iter().find(|(m, _)| m.id() == id).unwrap().0).unwrap()
        };
        let resources = json!([
            {"logical_id":"schema/common.json","artifact":metadata("common"),"kind":"schema","base":null},
            {"logical_id":"schema/profiles.json","artifact":metadata("profiles"),"kind":"schema","base":null},
            {"logical_id":"outputs/output.json","artifact":metadata("declaration"),"kind":"data","base":null},
            {"logical_id":"config/parser.json","artifact":metadata("parser-config"),"kind":"data","base":null}
        ]);
        let implementation = json!({"adapter_id":"regen-build","version":env!("CARGO_PKG_VERSION"),"package_sha256":package.sha256(),"descriptor_sha256":sha256(&descriptor),"runtime_closure":{"sha256":sha256(&runtime),"bytes":runtime.len()}});
        let plan = json!({"format":"regen.build-plan/1","inputs":[metadata("input")],"nodes":[{"id":"select","kind":"select","operation":{"implementation":implementation,"operation":"transform","profile":profile,"config":{"artifact":metadata("config"),"schema":schema_binding}},"inputs":[{"artifact_id":"input","role":"input"}],"resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},"outputs":[{"role":"primary","kind":"primary_required","minimum":1,"maximum":1,"media_profiles":[{"media_type":"application/json","profile":profile}]}],"depends_on":[]}],"destinations":[{"artifact_id":"output","relative_path":"result.json"}],"limits":Limits::bounded()});
        let mut fixture = Self {
            plan,
            artifacts,
            package,
            descriptor,
            runtime,
        };
        let plan_bytes = serde_json::to_vec(&fixture.plan).unwrap();
        let document = Document::parse(&plan_bytes, &Limits::bounded()).unwrap();
        let (policy_bytes, validator_bytes) = with_plan(&document, |plan| {
            regen_build::json::with_policy(plan.nodes[0], |policy| {
                Ok((
                    regen_build::policy_json(policy, plan.limits.control_bytes)?,
                    regen_build::operation_json(policy.extractor, plan.limits.control_bytes)?,
                ))
            })
        })
        .unwrap();
        for (id, role, path, bytes) in [
            (
                "policy",
                "evaluation-policy",
                "evaluation/policy.json",
                policy_bytes,
            ),
            (
                "validator",
                "format-validator",
                "evaluation/validator.json",
                validator_bytes,
            ),
        ] {
            let metadata = ArtifactStorage::capture(
                id,
                role,
                "application/json",
                schema_binding.clone(),
                &bytes,
            )
            .unwrap();
            fixture.plan["nodes"][0]["resources"]["resources"]
                .as_array_mut()
                .unwrap()
                .push(json!({"logical_id":path,"artifact":metadata,"kind":"data","base":null}));
            fixture.artifacts.push((metadata, bytes));
        }
        fixture.resource_closure();
        fixture
    }
    fn replace_artifact(&mut self, id: &str, bytes: Vec<u8>) {
        let stored = self
            .artifacts
            .iter_mut()
            .find(|(m, _)| m.id() == id)
            .unwrap();
        stored.0 = ArtifactStorage::capture(
            id,
            stored.0.role(),
            stored.0.media_type(),
            stored.0.profile().clone(),
            &bytes,
        )
        .unwrap();
        stored.1 = bytes;
        let metadata = serde_json::to_value(&stored.0).unwrap();
        fn replace(value: &mut Value, id: &str, metadata: &Value) {
            if value.get("id").and_then(Value::as_str) == Some(id)
                && value.get("sha256").is_some()
                && value.get("media_type").is_some()
            {
                *value = metadata.clone();
                return;
            }
            match value {
                Value::Array(values) => {
                    for value in values {
                        replace(value, id, metadata);
                    }
                }
                Value::Object(values) => {
                    for value in values.values_mut() {
                        replace(value, id, metadata);
                    }
                }
                _ => (),
            }
        }
        replace(&mut self.plan, id, &metadata);
    }
    fn resource_closure(&mut self) {
        let bytes = serde_json::to_vec(&self.plan).unwrap();
        let document = Document::parse(&bytes, &Limits::bounded()).unwrap();
        let hashes = with_plan(&document, |plan| {
            plan.nodes
                .iter()
                .map(|n| regen_build::resource_closure_sha256(n.resources))
                .collect::<regen_core::Result<Vec<_>>>()
        })
        .unwrap();
        for (node, hash) in self.plan["nodes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(hashes)
        {
            node["resources"]["closure_sha256"] = hash.into();
        }
    }
    fn run(&self) -> regen_core::Result<regen_build::Evaluation> {
        let bytes = serde_json::to_vec(&self.plan).unwrap();
        let limits = Limits::bounded();
        let document = Document::parse(&bytes, &limits)?;
        let mut reader = BorrowedReader::default();
        for (m, b) in &self.artifacts {
            reader.insert(m, b)?;
        }
        let identity = ExecutionIdentity {
            adapter_id: "regen-build",
            version: env!("CARGO_PKG_VERSION"),
            package: &self.package,
            descriptor: &self.descriptor,
            runtime_closure: &self.runtime,
        };
        with_plan(&document, |plan| {
            let ledger = regen_core::ByteLedger::new(limits.spool_bytes);
            let store = regen_build::PayloadStore::memory_shared(&limits, ledger.clone());
            regen_build::json::with_registry_store(
                plan,
                &identity,
                &reader,
                &[],
                Some(store),
                |registry, providers, _text| {
                    let mut evaluation =
                        evaluate(plan, "dag-regression", &reader, registry, &NeverCancel)?;
                    assert!(evaluation.generation.custody().same_scope(&ledger));
                    for provider in providers {
                        for observation in &mut evaluation.nodes {
                            if observation.node_id == provider.node_id() {
                                provider.record_selection(observation)?;
                            }
                        }
                    }
                    Ok(evaluation)
                },
            )
        })
    }
}
#[test]
fn exact_frozen_resources_close_real_json_dag() {
    assert_eq!(
        sha256(regen_core::COMMON_SCHEMA_BYTES),
        COMMON_SCHEMA_SHA256
    );
    assert_eq!(sha256(regen_core::PROFILES_BYTES), PROFILES_SHA256);
    let evaluation = Fixture::new().run().unwrap();
    assert_eq!(
        evaluation
            .generation
            .get("output")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"[false,null,9007199254740993]"
    );
    assert_eq!(evaluation.nodes[0].evaluation_policy.id(), "policy");
    assert_eq!(evaluation.nodes[0].output_declarations, vec!["declaration"]);
    let inventory: Value =
        serde_json::from_slice(&evaluation.generation.inventory_json().unwrap()).unwrap();
    assert_eq!(
        inventory["entries"][0]["artifact"]["sha256"],
        sha256(b"[false,null,9007199254740993]")
    );
}
#[test]
fn cycle_missing_input_and_missing_dependency_reject_before_acceptance() {
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["depends_on"] = json!(["select"]);
    assert_eq!(fixture.run().err().unwrap().code, "cycle");
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["depends_on"] = json!(["missing"]);
    assert!(fixture.run().is_err());
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["inputs"][0]["artifact_id"] = "absent".into();
    assert!(fixture.run().is_err());
}
#[test]
fn missing_duplicate_wrong_role_or_changed_declarations_reject() {
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["resources"]["resources"]
        .as_array_mut()
        .unwrap()
        .retain(|resource| resource["artifact"]["role"] != "output-declaration");
    fixture.resource_closure();
    assert_eq!(fixture.run().err().unwrap().code, "output_cardinality");
    let mut fixture = Fixture::new();
    let mut duplicate = fixture.plan["nodes"][0]["resources"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|resource| resource["artifact"]["role"] == "output-declaration")
        .unwrap()
        .clone();
    duplicate["logical_id"] = "outputs/duplicate.json".into();
    fixture.plan["nodes"][0]["resources"]["resources"]
        .as_array_mut()
        .unwrap()
        .push(duplicate);
    fixture.resource_closure();
    assert!(fixture.run().is_err());
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["outputs"][0]["role"] = "other-role".into();
    assert_eq!(fixture.run().err().unwrap().code, "output_role");
    let mut fixture = Fixture::new();
    fixture
        .artifacts
        .iter_mut()
        .find(|(m, _)| m.id() == "declaration")
        .unwrap()
        .1
        .push(b' ');
    assert!(fixture.run().is_err());
}
#[test]
fn wrong_node_and_duplicate_producers_and_target_collisions_reject() {
    let mut fixture = Fixture::new();
    let mut second = fixture.plan["nodes"][0].clone();
    second["id"] = "second".into();
    second["depends_on"] = json!(["select"]);
    fixture.plan["nodes"].as_array_mut().unwrap().push(second);
    assert_eq!(fixture.run().err().unwrap().code, "duplicate_output");
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["id"] = "second".into();
    fixture.plan["nodes"][0]["resources"]["resources"]
        .as_array_mut()
        .unwrap()
        .retain(|resource| resource["artifact"]["role"] != "output-declaration");
    fixture.resource_closure();
    assert_eq!(fixture.run().err().unwrap().code, "output_cardinality");
    let mut fixture = Fixture::new();
    fixture.plan["destinations"] = json!([{"artifact_id":"output","relative_path":"A.json"},{"artifact_id":"output","relative_path":"a.json"}]);
    assert!(fixture.run().is_err());
}
#[test]
fn unknown_schema_profile_operation_and_extra_fields_reject() {
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["operation"]["config"]["schema"]["id"] = "unknown-schema".into();
    assert_eq!(fixture.run().err().unwrap().code, "config_schema");
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["operation"]["profile"]["id"] = "unknown-profile".into();
    assert!(fixture.run().is_err());
    let mut fixture = Fixture::new();
    fixture.plan["extra"] = true.into();
    assert!(fixture.run().is_err());
}
#[test]
fn borrowed_artifact_reader_checks_exact_bytes_and_bounds() {
    let bytes = b"false";
    let metadata = ArtifactStorage::capture(
        "source",
        "input",
        "application/json",
        binding("json-rfc8259-unique-utf8", PROFILES_SHA256),
        bytes,
    )
    .unwrap();
    let mut reader = BorrowedReader::default();
    reader.insert(&metadata, bytes).unwrap();
    use regen_core::ArtifactReader;
    with_artifact_views(&[&metadata], |views| {
        let mut buffer = [0u8; 3];
        assert_eq!(reader.read_at(&views[0], 2, &mut buffer).unwrap(), 3);
        assert_eq!(&buffer, b"lse");
        assert!(reader.read_at(&views[0], 6, &mut buffer).is_err());
    });
}

#[test]
fn resource_identity_has_fixed_domain_and_complete_set_body() {
    use regen_core::contracts::*;
    let digest = Digest("0000000000000000000000000000000000000000000000000000000000000000");
    let set = ResourceSet {
        format: ResourceSetFormat,
        resolution: ResourceSetResolution,
        resources: &[],
        closure_sha256: &digest,
    };
    assert_eq!(regen_build::resource_closure_sha256(&set).unwrap(),sha256(b"regen.resources/1\n{\"format\":\"regen.resources/1\",\"resolution\":\"portable-relative-exact/1\",\"resources\":[]}\n"));
    let mut fixture = Fixture::new();
    let before = fixture.plan["nodes"][0]["resources"]["closure_sha256"].clone();
    fixture.plan["nodes"][0]["resources"]["resources"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    assert_eq!(fixture.run().err().unwrap().code, "resource_closure");
    fixture.resource_closure();
    assert_ne!(
        before,
        fixture.plan["nodes"][0]["resources"]["closure_sha256"]
    );
    assert!(fixture.run().is_ok());
    for field in ["base", "logical_id", "kind"] {
        let mut fixture = Fixture::new();
        fixture.plan["nodes"][0]["resources"]["resources"][0][field] = match field {
            "base" => "changed/base".into(),
            "logical_id" => "changed/id".into(),
            _ => "data".into(),
        };
        assert_eq!(fixture.run().err().unwrap().code, "resource_closure");
    }
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["resources"]["resources"][0]["artifact"]["display_name"] =
        "changed".into();
    assert!(fixture.run().is_err());
    let mut fixture = Fixture::new();
    fixture
        .artifacts
        .iter_mut()
        .find(|(m, _)| m.id() == "common")
        .unwrap()
        .1[0] = b' ';
    assert!(fixture.run().is_err());
}

#[test]
fn downstream_value_uses_exact_declared_output_id_and_dependency() {
    let mut fixture = Fixture::new();
    let schema = binding("urn:regen:contract:common:1", COMMON_SCHEMA_SHA256);
    let profile = binding("json-rfc8259-unique-utf8", PROFILES_SHA256);
    let config = br#"{"format":"regen.select-config/1","paths":[[{"kind":"index","index":2}]],"missing":"reject"}"#.to_vec();
    let declaration = serde_json::to_vec(&json!({"id":"downstream","role":"primary","media_type":"application/json","profile":profile,"kind":"primary_required","maximum_bytes":4096})).unwrap();
    let config_metadata = ArtifactStorage::capture(
        "second-config",
        "config",
        "application/json",
        schema.clone(),
        &config,
    )
    .unwrap();
    let declaration_metadata = ArtifactStorage::capture(
        "second-declaration",
        "output-declaration",
        "application/json",
        schema,
        &declaration,
    )
    .unwrap();
    let mut second = fixture.plan["nodes"][0].clone();
    second["id"] = "second".into();
    second["depends_on"] = json!(["select"]);
    second["inputs"] = json!([{"artifact_id":"output","role":"input"}]);
    second["operation"]["config"]["artifact"] = serde_json::to_value(&config_metadata).unwrap();
    second["resources"]["resources"][2]["artifact"] =
        serde_json::to_value(&declaration_metadata).unwrap();
    second["resources"]["resources"][2]["logical_id"] = "outputs/downstream.json".into();
    fixture.artifacts.push((config_metadata, config));
    fixture.artifacts.push((declaration_metadata, declaration));
    fixture.plan["nodes"].as_array_mut().unwrap().push(second);
    fixture.plan["destinations"]
        .as_array_mut()
        .unwrap()
        .push(json!({"artifact_id":"downstream","relative_path":"downstream.json"}));
    fixture.resource_closure();
    let evaluation = fixture.run().unwrap();
    assert_eq!(
        evaluation
            .generation
            .get("downstream")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"[9007199254740993]"
    );
    assert_eq!(evaluation.generation.outputs().len(), 2);
    assert_eq!(evaluation.nodes[1].sources, vec!["output"]);
    fixture.plan["nodes"][1]["depends_on"] = json!([]);
    assert_eq!(
        fixture.run().err().unwrap().disposition,
        regen_core::contracts::Disposition::DependencyIncomplete
    );
}

#[test]
fn baseline_inventory_verification_reads_all_actual_output_bytes() {
    let evaluation = Fixture::new().run().unwrap();
    let inventory = evaluation.generation.inventory_json().unwrap();
    let reader = &evaluation.generation;
    let verified =
        regen_build::verify_inventory_json(&inventory, reader, &Limits::bounded()).unwrap();
    assert_eq!(verified.artifacts.len(), 1);
    assert_eq!(
        verified.total_bytes,
        b"[false,null,9007199254740993]".len() as u64
    );
    let mut changed: Value = serde_json::from_slice(&inventory).unwrap();
    changed["entries"][0]["artifact"]["sha256"] = "0".repeat(64).into();
    assert!(
        regen_build::verify_inventory_json(
            &serde_json::to_vec(&changed).unwrap(),
            reader,
            &Limits::bounded()
        )
        .is_err()
    );
    let mut duplicate: Value = serde_json::from_slice(&inventory).unwrap();
    let entry = duplicate["entries"][0].clone();
    duplicate["entries"].as_array_mut().unwrap().push(entry);
    assert!(
        regen_build::verify_inventory_json(
            &serde_json::to_vec(&duplicate).unwrap(),
            reader,
            &Limits::bounded()
        )
        .is_err()
    );
    evaluation.generation.with_inventory(|view| {
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].artifact.id.0, "output");
    });
}

#[test]
fn independently_derived_resource_identity_vectors_are_map_feature_independent() {
    // Independently fixed metadata-json protocol vectors, not the mutable
    // selected first-party profile catalog. These identities attest no bytes.
    let profile = json!({"id":"json-rfc8259-unique-utf8","version":"1.0.0",
        "sha256":"01d5244344023e029ff3a6c98482caecb55db88d4e9a9c1389de19c49c66595a"});
    let one = json!({"logical_id":"data/one.json","artifact":{"id":"one","role":"data","media_type":"application/json","profile":profile,"bytes":23,"sha256":"963e331b7350a8310fc30dc955c4909cd79346668d694e96ab43f640cd119897","display_name":"one.json"},"kind":"data","base":null});
    let two = json!({"logical_id":"data/two.json","artifact":{"id":"two","role":"data","media_type":"application/json","profile":profile,"bytes":18,"sha256":"d008a438039a273bf3dfca36384cc9c120900269e7572182782fbda50a07d46d","display_name":"é𝄞.json"},"kind":"data","base":null});
    let vectors = [
        (
            json!([]),
            "d0dce5c95a1fc2af54d5a77b48c13e8723f9ab34a9ddb6e3bf97d61ea9673277",
        ),
        (
            json!([two.clone()]),
            "449edd9708692a16feaa937c25788f8f74be9cc19241d647b62d309b555dc9de",
        ),
        (
            json!([one.clone(), two.clone()]),
            "7198c291be9b77a9298086172467499cf5b8794bce1b92be80c6a004f8513d67",
        ),
        (
            json!([two, one]),
            "dc9b637f028da2137a49d1a2be2b83fa3d8d9a764fd1ccaa22ee9e350a161c54",
        ),
    ];
    let mut fixture = Fixture::new();
    for (resources, expected) in vectors {
        fixture.plan["nodes"][0]["resources"] = json!({"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":expected});
        let bytes = serde_json::to_vec(&fixture.plan).unwrap();
        let document = Document::parse(&bytes, &Limits::bounded()).unwrap();
        let actual = with_plan(&document, |plan| {
            regen_build::resource_closure_sha256(plan.nodes[0].resources)
        })
        .unwrap();
        assert_eq!(actual, expected);
    }
}

#[test]
fn graph_report_retains_complete_frozen_node_resource_and_destination_configuration() {
    let mut fixture = Fixture::new();
    let control = fixture.plan["limits"]["control_bytes"].as_u64().unwrap();
    fixture.plan["limits"]["control_bytes"] =
        serde_json::from_str(&format!("{control}.0")).unwrap();
    let length = fixture.plan["inputs"][0]["bytes"].as_u64().unwrap();
    fixture.plan["inputs"][0]["bytes"] = serde_json::from_str(&format!("{length}e0")).unwrap();
    let evaluation = fixture.run().unwrap();
    let report: Value = serde_json::from_slice(&evaluation.report_json().unwrap()).unwrap();
    assert_eq!(report["plan"]["format"], "regen.build-plan/1");
    assert_eq!(report["plan"]["nodes"][0]["kind"], "select");
    assert_eq!(
        report["plan"]["nodes"][0]["resources"]["format"],
        "regen.resources/1"
    );
    assert_eq!(
        report["plan"]["nodes"][0]["resources"]["resources"],
        fixture.plan["nodes"][0]["resources"]["resources"]
    );
    assert_eq!(
        report["plan"]["nodes"][0]["outputs"],
        fixture.plan["nodes"][0]["outputs"]
    );
    assert_eq!(report["plan"]["destinations"], fixture.plan["destinations"]);
}

#[test]
fn wire_decoder_rejects_insufficient_memory_before_exposing_a_plan() {
    let mut limits = Limits::bounded();
    limits.memory_bytes = 1;
    let bytes = serde_json::to_vec(&json!({"format":"regen.build-plan/1","inputs":[],"nodes":[],"destinations":[],"limits":limits})).unwrap();
    let document = Document::parse(&bytes, &Limits::bounded()).unwrap();
    let mut entered = false;
    let result = with_plan(&document, |_| {
        entered = true;
        Ok(())
    });
    assert!(
        !entered,
        "decoder exposed a view after exceeding its selected memory budget"
    );
    assert_eq!(
        result.err().unwrap().disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
}

#[test]
fn malformed_implementation_version_never_reaches_the_plan_callback() {
    let mut fixture = Fixture::new();
    fixture.plan["nodes"][0]["operation"]["implementation"]["version"] = "not-a-version".into();
    let bytes = serde_json::to_vec(&fixture.plan).unwrap();
    let document = Document::parse(&bytes, &Limits::bounded()).unwrap();
    let mut entered = false;
    let result = with_plan(&document, |_| {
        entered = true;
        Ok(())
    });
    assert!(
        !entered,
        "schema-invalid implementation reached the callback"
    );
    assert_eq!(
        result.err().unwrap().disposition,
        regen_core::contracts::Disposition::InvalidInput
    );
}

#[test]
fn invalid_unused_media_alternatives_are_not_admitted() {
    for duplicate in [false, true] {
        let mut fixture = Fixture::new();
        let alternatives = fixture.plan["nodes"][0]["outputs"][0]["media_profiles"]
            .as_array_mut()
            .unwrap();
        let mut additional = alternatives[0].clone();
        if !duplicate {
            additional["media_type"] = "".into();
        }
        alternatives.push(additional);
        let bytes = serde_json::to_vec(&fixture.plan).unwrap();
        let document = Document::parse(&bytes, &Limits::bounded()).unwrap();
        let mut entered = false;
        let result = with_plan(&document, |_| {
            entered = true;
            Ok(())
        });
        assert!(!entered, "invalid media alternative reached the callback");
        assert_eq!(
            result.err().unwrap().disposition,
            regen_core::contracts::Disposition::InvalidInput
        );
    }
}

fn mixed_profile_fixture(reuse_source_configuration: bool) -> Fixture {
    let mut fixture = Fixture::new();
    let opaque = binding("asset-inventory-and-opaque-copy", PROFILES_SHA256);
    let common = binding("urn:regen:contract:common:1", COMMON_SCHEMA_SHA256);
    fixture.replace_artifact(
        "input",
        br#"{"text":"exact\r\n\ud83d\ude00","other":false}"#.to_vec(),
    );
    fixture.replace_artifact("config", br#"[{"kind":"key","key":"text"}]"#.to_vec());
    fixture.replace_artifact("declaration",serde_json::to_vec(&json!({"id":"output","role":"primary","media_type":"text/plain","profile":opaque,"kind":"primary_required","maximum_bytes":4096})).unwrap());
    let text_descriptor = regen_build::text::with_descriptor(&fixture.package, |descriptor| {
        regen_build::descriptor_json(descriptor, Limits::bounded().control_bytes)
    })
    .unwrap();
    let implementation = json!({"adapter_id":"regen-text","version":env!("CARGO_PKG_VERSION"),"package_sha256":fixture.package.sha256(),"descriptor_sha256":sha256(&text_descriptor),"runtime_closure":{"sha256":sha256(&fixture.runtime),"bytes":fixture.runtime.len()}});
    fixture.plan["nodes"][0]["kind"] = "adapter".into();
    fixture.plan["nodes"][0]["operation"]["implementation"] = implementation.clone();
    fixture.plan["nodes"][0]["outputs"][0]["media_profiles"] =
        json!([{"media_type":"text/plain","profile":opaque}]);
    let config_bytes=serde_json::to_vec(&json!({"format":"regen.parse-config/1","profile":if reuse_source_configuration {binding("json-rfc8259-unique-utf8",PROFILES_SHA256)} else {opaque.clone()},"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"})).unwrap();
    let config = ArtifactStorage::capture(
        "text-parser-config",
        "output-parser-configuration",
        "application/json",
        common.clone(),
        &config_bytes,
    )
    .unwrap();
    fixture.plan["nodes"][0]["resources"]["resources"].as_array_mut().unwrap().push(json!({"logical_id":"config/text-parser.json","artifact":config,"kind":"data","base":null}));
    fixture.replace_artifact("validator",serde_json::to_vec(&json!({"implementation":implementation,"operation":"parse","profile":opaque,"config":{"artifact":config,"schema":common}})).unwrap());
    fixture.artifacts.push((config, config_bytes));
    fixture.resource_closure();
    fixture
}

#[test]
fn separately_registered_source_parser_and_mixed_profile_output_execute_one_generic_path() {
    let evaluation = mixed_profile_fixture(false).run().unwrap();
    assert_eq!(
        evaluation
            .generation
            .get("output")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        "exact\r\n😀".as_bytes()
    );
    assert_eq!(
        evaluation
            .generation
            .get("output")
            .unwrap()
            .metadata
            .profile()
            .id(),
        "asset-inventory-and-opaque-copy"
    );
    assert_eq!(
        evaluation.nodes[0].policy.get().parse::<Value>().unwrap()["extractor"]["implementation"]["adapter_id"],
        "regen-build"
    );
    assert_eq!(evaluation.nodes[0].implementation.adapter_id, "regen-text");
    let report: Value = serde_json::from_slice(&evaluation.report_json().unwrap()).unwrap();
    assert_eq!(report["source_unit_extraction"], "not_run");
    assert_eq!(report["independent_semantics"], "not_run");
    assert_eq!(report["round_trip"], "not_run");
    assert_eq!(report["coverage"], "not_claimed");
}

#[test]
fn mixed_profile_output_rejects_a_silently_reused_source_parse_configuration() {
    assert!(mixed_profile_fixture(true).run().is_err());
}

#[test]
fn registered_json_parse_is_a_real_forward_operation_and_keeps_its_observation() {
    let mut fixture = Fixture::new();
    let parser = &fixture
        .artifacts
        .iter()
        .find(|(m, _)| m.id() == "parser-config")
        .unwrap()
        .0;
    fixture.plan["nodes"][0]["kind"] = "adapter".into();
    fixture.plan["nodes"][0]["operation"]["operation"] = "parse".into();
    fixture.plan["nodes"][0]["operation"]["config"]["artifact"] =
        serde_json::to_value(parser).unwrap();
    let evaluation = fixture.run().unwrap();
    let input = &fixture
        .artifacts
        .iter()
        .find(|(m, _)| m.id() == "input")
        .unwrap()
        .1;
    assert_eq!(
        evaluation
            .generation
            .get("output")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        input.as_slice()
    );
    assert_eq!(evaluation.nodes[0].sources, vec!["input"]);
    assert_eq!(
        evaluation.nodes[0].selected_occurrences,
        vec![regen_build::Occurrence {
            source: 0,
            occurrence: 0,
            start: 0,
            end: input.len() as u64,
        }]
    );
}
