// SPDX-License-Identifier: Apache-2.0
//! Real AssetProvider + ordinary bounded StagingSink. No parser stand-in.
use regen_assets::{AssetProvider, Engine, Language};
use regen_build::{DeclarationStorage, StagingSink};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, InvocationContext, NeverCancel,
    OperationProvider, OutputSink, SinkError, StreamHandle, contracts::*, sha256,
    with_artifact_views,
};
use serde_json::{Value, json};

struct Observation {
    disposition: Disposition,
    outputs: Vec<(String, Value)>,
    bytes: Vec<(String, Vec<u8>)>,
    staged_entries: Vec<Value>,
    diagnostic: Option<Value>,
    staging_failure: Option<String>,
}
// Retain only the last host-admitted diagnostic, not an unbounded native dump.
// All stream and diagnostic acceptance still belongs to the real StagingSink.
struct DiagnosticSink<'a> {
    staging: StagingSink<'a>,
    last: Option<Value>,
}
impl OutputSink for DiagnosticSink<'_> {
    fn begin(&mut self, declaration: &OutputDeclaration<'_>) -> Result<StreamHandle, SinkError> {
        self.staging.begin(declaration)
    }
    fn write(&mut self, stream: StreamHandle, bytes: &[u8]) -> Result<(), SinkError> {
        self.staging.write(stream, bytes)
    }
    fn end(&mut self, stream: StreamHandle) -> Result<(), SinkError> {
        self.staging.end(stream)
    }
    fn diagnostic(&mut self, diagnostic: &Diagnostic<'_>) -> Result<(), SinkError> {
        self.staging.diagnostic(diagnostic)?;
        self.last = Some(json!({
            "code": diagnostic.code,
            "phase": diagnostic.phase,
            "message": diagnostic.message,
        }));
        Ok(())
    }
}
fn equivalence<'a>(profile: &'a Binding<'a>) -> EquivalencePolicy<'a> {
    EquivalencePolicy {
        id: profile,
        object_order: EquivalencePolicyObjectOrder::Significant,
        number: EquivalencePolicyNumber::ExactSpelling,
        negative_zero: EquivalencePolicyNegativeZero::Distinct,
        nan: EquivalencePolicyNan::Unsupported,
        unicode: EquivalencePolicyUnicode,
        absence: EquivalencePolicyAbsence,
        record_order: EquivalencePolicyRecordOrder,
        multiplicity: EquivalencePolicyMultiplicity,
        trivia: EquivalencePolicyTrivia::Significant,
        datetime: EquivalencePolicyDatetime::TypedComponents,
        allowed_losses: &[],
    }
}
fn run(
    language: Language,
    operation: Operation,
    sources: &[(&str, &str, &[u8])],
    source_resources: &[(&str, &str, &str, &[u8])],
    engine: Option<(&dyn Engine, &[u8])>,
    validation_only: bool,
) -> Observation {
    run_with_policy(
        language,
        operation,
        sources,
        source_resources,
        engine,
        validation_only,
        |_| {},
    )
}
fn run_with_policy(
    language: Language,
    operation: Operation,
    sources: &[(&str, &str, &[u8])],
    source_resources: &[(&str, &str, &str, &[u8])],
    engine: Option<(&dyn Engine, &[u8])>,
    validation_only: bool,
    configure: impl FnOnce(&mut Value),
) -> Observation {
    let limits = Limits::bounded();
    static PACKAGE: std::sync::LazyLock<(u64, String)> = std::sync::LazyLock::new(|| {
        use std::io::Read;
        let mut file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let mut bytes = 0u64;
        let mut hash = regen_core::StreamHasher::new();
        let mut buffer = [0u8; 65536];
        loop {
            let n = file.read(&mut buffer).unwrap();
            if n == 0 {
                break;
            }
            bytes += n as u64;
            hash.update(&buffer[..n]);
        }
        (bytes, hash.finish())
    });
    let (package_bytes, package_hash) = &*PACKAGE;
    let profile_id = match language {
        Language::Copy => "asset-inventory-and-opaque-copy",
        Language::Javascript => "javascript-pinned-asset-transform",
        _ => "css-pinned-asset-transform",
    };
    let profile = BindingStorage::new(profile_id, "1.0.0", regen_build::PROFILES_SHA256).unwrap();
    let common = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        regen_build::COMMON_SCHEMA_SHA256,
    )
    .unwrap();
    let config_bytes = include_bytes!("../contracts/config.schema.json");
    let config_profile =
        BindingStorage::new("regen.assets-config/1", "1.0.0", sha256(config_bytes)).unwrap();
    let result_bytes = include_bytes!("../contracts/result.schema.json");
    let result_profile =
        BindingStorage::new("regen.assets-result/1", "1.0.0", sha256(result_bytes)).unwrap();
    let mode = match language {
        Language::Copy => "opaque",
        Language::Javascript => "module",
        _ => "stylesheet",
    };
    let transform = operation == Operation::Transform;
    let mut policy = json!({"format":"regen.assets-config/1","files":sources.iter().enumerate().map(|(n,(id,path,_))|json!({"artifact":id,"path":path,"output_id":if transform{Some(format!("out-{n}"))}else{None},"output_path":if transform{Some(format!("output-{n}.bin"))}else{None},"source_support_id":if transform{Some(format!("support-{n}"))}else{None},"mode":mode,"minify":false,"stage_owner":"asset-consumer","notices":[],"dependencies":[]})).collect::<Vec<_>>(),"resources":source_resources.iter().map(|(path,syntax,mode,_)|json!({"logical_id":path,"syntax":syntax,"mode":mode,"aliases":[],"dependencies":[]})).collect::<Vec<_>>(),"loss_policy":if transform&&language!=Language::Copy{Some("source-loss")}else{None},"comparison":if operation==Operation::Compare{"source_exact"}else{"not_requested"}});
    configure(&mut policy);
    let operation_config = match operation {
        Operation::Transform => policy.clone(),
        Operation::Parse => {
            json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"})
        }
        Operation::Index => {
            json!({"format":"regen.extract-config/1","profile":profile,"universes":if language==Language::Copy{vec!["source_bytes","domain_obligations"]}else{vec!["source_bytes","lexical_trivia","syntax","typed_values","program_branches","domain_obligations"]},"include_unexecuted_branches":true,"malformed_intervals":"retain_unknown"})
        }
        Operation::Compare => {
            json!({"format":"regen.compare-config/1","policy":profile.with_view(|p|serde_json::to_value(equivalence(p)).unwrap()),"expected_relation":null})
        }
        _ => panic!("unsupported test operation"),
    };
    let mut blobs: Vec<(ArtifactStorage, Vec<u8>, Option<ResourceKind>)> = Vec::new();
    let mut add =
        |id: &str, role: &str, p: BindingStorage, bytes: Vec<u8>, kind: Option<ResourceKind>| {
            let a = ArtifactStorage::capture(id, role, "application/json", p, &bytes).unwrap();
            blobs.push((a, bytes, kind));
        };
    for (id, _, bytes) in sources {
        add(id, "source", profile.clone(), bytes.to_vec(), None);
    }
    for (n, (_, syntax, _, bytes)) in source_resources.iter().enumerate() {
        let profile_id = match *syntax {
            "opaque" => "asset-inventory-and-opaque-copy",
            "javascript" => "javascript-pinned-asset-transform",
            _ => "css-pinned-asset-transform",
        };
        add(
            &format!("source-resource-{n}"),
            "source-resource",
            BindingStorage::new(profile_id, "1.0.0", regen_build::PROFILES_SHA256).unwrap(),
            bytes.to_vec(),
            Some(ResourceKind::Import),
        );
    }
    let config_index = sources.len() + source_resources.len();
    add(
        "configuration",
        "configuration",
        if transform {
            config_profile.clone()
        } else {
            common.clone()
        },
        serde_json::to_vec(&operation_config).unwrap(),
        None,
    );
    add(
        "common-schema",
        "schema",
        common.clone(),
        regen_core::COMMON_SCHEMA_BYTES.to_vec(),
        Some(ResourceKind::Schema),
    );
    add(
        "asset-schema",
        "schema",
        common.clone(),
        config_bytes.to_vec(),
        Some(ResourceKind::Schema),
    );
    add(
        "result-schema",
        "schema",
        common.clone(),
        result_bytes.to_vec(),
        Some(ResourceKind::Schema),
    );
    add(
        "empty-inventories-schema",
        "schema",
        common.clone(),
        regen_core::EMPTY_INVENTORIES_SCHEMA_BYTES.to_vec(),
        Some(ResourceKind::Schema),
    );
    if !transform {
        add(
            "asset-policy",
            "asset-policy",
            config_profile.clone(),
            serde_json::to_vec(&policy).unwrap(),
            Some(ResourceKind::Data),
        );
    }
    if transform && language != Language::Copy {
        add(
            "source-loss",
            "loss-policy",
            common.clone(),
            include_bytes!("../contracts/source-loss.json").to_vec(),
            Some(ResourceKind::Data),
        );
    }
    let mut declarations = Vec::new();
    let mut roles = vec!["asset-inventory", "source-units", "output-inventory"];
    if transform {
        roles.extend(["dispositions", "output-units", "disclosures", "provenance"]);
    }
    if operation == Operation::Compare {
        roles.push("comparison");
    }
    if operation == Operation::Index && sources.len() == 1 {
        roles.push("empty-inventories");
    }
    if language != Language::Copy {
        roles.push("parser-observations");
        if !roles.contains(&"disclosures") {
            roles.push("disclosures");
        }
    }
    if validation_only {
        roles = if language == Language::Copy {
            vec![]
        } else {
            vec!["source-units", "parser-observations", "disclosures"]
        };
    }
    let report_roles = roles.clone();
    for role in roles {
        let declaration=DeclarationStorage::from_json(&serde_json::to_vec(&json!({"id":format!("report-{role}"),"role":role,"media_type":"application/json","profile":{"id":"regen.assets-result/1","version":"1.0.0","sha256":sha256(result_bytes)},"kind":"report","maximum_bytes":limits.report_bytes})).unwrap()).unwrap();
        add(
            &format!("declare-{role}"),
            "output-declaration",
            common.clone(),
            serde_json::to_vec(&declaration).unwrap(),
            Some(ResourceKind::Data),
        );
        declarations.push(declaration);
    }
    if transform {
        for n in 0..sources.len() {
            for (suffix, kind) in [("out", "primary_required"), ("support", "inverse_support")] {
                let p = if suffix == "support" {
                    BindingStorage::new(
                        "regen.raw-source/1",
                        "1.0.0",
                        sha256(include_bytes!("../contracts/source-loss.json")),
                    )
                    .unwrap()
                } else {
                    profile.clone()
                };
                let declaration=DeclarationStorage::from_json(&serde_json::to_vec(&json!({"id":format!("{suffix}-{n}"),"role":if suffix=="support"{"inverse-source"}else{"primary"},"media_type":"application/json","profile":{"id":p.id(),"version":p.version(),"sha256":p.digest()},"kind":kind,"maximum_bytes":limits.output_bytes})).unwrap()).unwrap();
                add(
                    &format!("declare-{suffix}-{n}"),
                    "output-declaration",
                    common.clone(),
                    serde_json::to_vec(&declaration).unwrap(),
                    Some(ResourceKind::Data),
                );
                declarations.push(declaration);
            }
        }
    }
    drop(add);
    let mut reader = BorrowedReader::default();
    for (a, bytes, _) in &blobs {
        reader.insert(a, bytes).unwrap();
    }
    let metadata: Vec<_> = blobs.iter().map(|(a, _, _)| a).collect();
    with_artifact_views(&metadata, |artifacts| {
        profile.with_view(|profile| {
            common.with_view(|common| {
                config_profile.with_view(|config_profile| {
                    result_profile.with_view(|result_profile| {
                        let selected_schema = if transform { config_profile } else { common };
                        let media = MediaProfile {
                            media_type: "application/json",
                            profile,
                        };
                        let report_media = MediaProfile {
                            media_type: "application/json",
                            profile: result_profile,
                        };
                        let support_hash = sha256(include_bytes!("../contracts/source-loss.json"));
                        let support_profile = Binding {
                            id: &Id("regen.raw-source/1"),
                            version: &Version("1.0.0"),
                            sha256: &Digest(&support_hash),
                        };
                        let support_media = MediaProfile {
                            media_type: "application/json",
                            profile: &support_profile,
                        };
                        let media_refs = [&media];
                        let report_media_refs = [&report_media];
                        let support_media_refs = [&support_media];
                        let output_media_refs = [&media, &report_media, &support_media];
                        let descriptor_operation = OperationDescriptor {
                            operation: &operation,
                            inputs: &media_refs,
                            outputs: &output_media_refs,
                            config_schema: selected_schema,
                            result_schema: result_profile,
                            determinism: OperationDescriptorDeterminism::PureDeterministic,
                            inverse_relations: &[],
                            limits: &limits,
                            required_capabilities: &[],
                            streaming: &Bool(true),
                        };
                        let descriptor = AdapterDescriptor {
                            format: AdapterDescriptorFormat,
                            id: &Id("asset-consumer"),
                            version: &Version("1.0.0"),
                            package_sha256: &Digest(package_hash),
                            contract_major: AdapterDescriptorContractMajor,
                            minor_min: AdapterDescriptorMinorMin,
                            minor_max: AdapterDescriptorMinorMax,
                            operations: &[&descriptor_operation],
                            license_expression: "Apache-2.0",
                            notices: &[],
                            dependencies: &[],
                            targets: &[&Id("compiled-pure")],
                        };
                        let descriptor_bytes =
                            regen_build::descriptor_json(&descriptor, limits.control_bytes)
                                .unwrap();
                        let descriptor_hash = sha256(&descriptor_bytes);
                        let runtime_hash = engine.map(|(_, bytes)| sha256(bytes));
                        let runtime_digest =
                            Digest(runtime_hash.as_deref().unwrap_or(package_hash));
                        let runtime = ByteBinding {
                            sha256: &runtime_digest,
                            bytes: engine.map_or(*package_bytes, |(_, bytes)| bytes.len() as u64),
                        };
                        let implementation = Implementation {
                            adapter_id: descriptor.id,
                            version: descriptor.version,
                            package_sha256: descriptor.package_sha256,
                            descriptor_sha256: &Digest(&descriptor_hash),
                            runtime_closure: &runtime,
                        };
                        let document = BoundDocument {
                            artifact: &artifacts[config_index],
                            schema: selected_schema,
                        };
                        let binding = OperationBinding {
                            implementation: &implementation,
                            operation: &operation,
                            profile,
                            config: &document,
                        };
                        let equivalence = equivalence(profile);
                        let evaluation = EvaluationPolicy {
                            dimensions: &[],
                            equivalence: &equivalence,
                            inverse_mode: &InverseMode::PrimaryOutputOnly,
                            inverse: None,
                            comparator: None,
                            extractor: &binding,
                            expected_relation: None,
                            isolation: EvaluationPolicyIsolation::TrustedInProcess,
                            payload_disclosure_required: &Bool(false),
                        };
                        let policy_logical_id =
                            regen_assets::provider::policy_logical_id("asset-consumer").unwrap();
                        let paths: Vec<_> = blobs
                            .iter()
                            .enumerate()
                            .map(|(n, (a, _, _))| {
                                Path(if n >= sources.len() && n < config_index {
                                    source_resources[n - sources.len()].0
                                } else if a.role() == "asset-policy" {
                                    &policy_logical_id
                                } else {
                                    a.id()
                                })
                            })
                            .collect();
                        let resources: Vec<_> = blobs
                            .iter()
                            .zip(artifacts)
                            .zip(&paths)
                            .filter_map(|(((.., kind), artifact), path)| {
                                kind.map(|kind| Resource {
                                    logical_id: path,
                                    artifact,
                                    kind,
                                    base: None,
                                })
                            })
                            .collect();
                        let resource_refs: Vec<_> = resources.iter().collect();
                        let zero = Digest(
                            "0000000000000000000000000000000000000000000000000000000000000000",
                        );
                        let closure = regen_build::resource_closure_sha256(&ResourceSet {
                            format: ResourceSetFormat,
                            resolution: ResourceSetResolution,
                            resources: &resource_refs,
                            closure_sha256: &zero,
                        })
                        .unwrap();
                        let resources = ResourceSet {
                            format: ResourceSetFormat,
                            resolution: ResourceSetResolution,
                            resources: &resource_refs,
                            closure_sha256: &Digest(&closure),
                        };
                        let report_ids: Vec<_> = report_roles.iter().map(|role| Id(role)).collect();
                        let mut expected: Vec<_> = if validation_only {
                            vec![]
                        } else {
                            report_ids
                                .iter()
                                .map(|role| ExpectedOutput {
                                    role,
                                    kind: ExpectedOutputKind::Report,
                                    minimum: 1,
                                    maximum: 1,
                                    media_profiles: &report_media_refs,
                                })
                                .collect()
                        };
                        let primary_role = Id("primary");
                        let support_role = Id("inverse-source");
                        if transform {
                            for (role, kind, media_profiles) in [
                                (
                                    &primary_role,
                                    ExpectedOutputKind::PrimaryRequired,
                                    media_refs.as_slice(),
                                ),
                                (
                                    &support_role,
                                    ExpectedOutputKind::InverseSupport,
                                    support_media_refs.as_slice(),
                                ),
                            ] {
                                expected.push(ExpectedOutput {
                                    role,
                                    kind,
                                    minimum: sources.len() as u64,
                                    maximum: sources.len() as u64,
                                    media_profiles,
                                });
                            }
                        }
                        let expected_refs: Vec<_> = expected.iter().collect();
                        let inputs: Vec<_> = artifacts[..sources.len()].iter().collect();
                        let invocation = Invocation {
                            format: InvocationFormat,
                            request_id: &Id("asset-consumer"),
                            contract_major: InvocationContractMajor,
                            contract_minor: InvocationContractMinor,
                            operation: &binding,
                            inputs: &inputs,
                            resources: &resources,
                            expected_outputs: &expected_refs,
                            evaluation: &evaluation,
                            limits: &limits,
                        };
                        let context = InvocationContext {
                            invocation: &invocation,
                            reader: &reader,
                            cancellation: &NeverCancel,
                        };
                        let provider =
                            AssetProvider::new(&descriptor, language, engine.map(|(e, _)| e))
                                .unwrap();
                        let mut sink = DiagnosticSink {
                            staging: StagingSink::new(&declarations, &limits).unwrap(),
                            last: None,
                        };
                        let disposition = provider.invoke(&context, &mut sink);
                        let diagnostic = sink.last;
                        let (generation, staging_failure) =
                            match sink.staging.finish("asset-consumer") {
                                Ok(generation) => (Some(generation), None),
                                Err(error) => (None, Some(format!("{error:?}"))),
                            };
                        let mut result = Observation {
                            disposition,
                            outputs: vec![],
                            bytes: vec![],
                            staged_entries: vec![],
                            diagnostic,
                            staging_failure,
                        };
                        if let Some(generation) = generation {
                            let inventory: Value =
                                serde_json::from_slice(&generation.inventory_json().unwrap())
                                    .unwrap();
                            result.staged_entries = inventory["entries"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .filter(|entry| entry["kind"] != "report")
                                .cloned()
                                .collect();
                            for output in generation.outputs() {
                                result.bytes.push((
                                    output.metadata.id().into(),
                                    output
                                        .read_bytes(16_777_216, &regen_core::NeverCancel)
                                        .unwrap()
                                        .into_owned(),
                                ));
                                if let Ok(value) = serde_json::from_slice(
                                    output
                                        .read_bytes(16_777_216, &regen_core::NeverCancel)
                                        .unwrap()
                                        .as_ref(),
                                ) {
                                    result.outputs.push((output.metadata.role().into(), value));
                                }
                            }
                        }
                        if disposition == Disposition::Completed {
                            assert!(
                                result.staging_failure.is_none(),
                                "completed provider failed staging: {:?}; diagnostic={:?}",
                                result.staging_failure,
                                result.diagnostic,
                            );
                            for role in &report_roles {
                                report(&result, role);
                            }
                        }
                        result
                    })
                })
            })
        })
    })
}
fn expect_disposition(result: &Observation, expected: Disposition) {
    assert_eq!(
        result.disposition, expected,
        "diagnostic={:?}; staging={:?}",
        result.diagnostic, result.staging_failure,
    );
}
fn report<'a>(result: &'a Observation, role: &str) -> &'a Value {
    &result
        .outputs
        .iter()
        .find(|(r, _)| r == role)
        .unwrap_or_else(|| {
            panic!(
                "missing {role}: {:?}; diagnostic={:?}; staging={:?}",
                result.disposition, result.diagnostic, result.staging_failure,
            )
        })
        .1
}
#[test]
fn ordinary_opaque_transform_has_ordered_primary_support_inventory_and_dispositions() {
    let source = b"\0\xffopaque\r\n";
    let result = run(
        Language::Copy,
        Operation::Transform,
        &[("original", "asset.bin", source)],
        &[],
        None,
        false,
    );
    expect_disposition(&result, Disposition::Completed);
    let inventory = report(&result, "output-inventory");
    assert_eq!(inventory["format"], "regen.outputs/1");
    assert_eq!(
        inventory["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["artifact"]["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["out-0", "support-0"]
    );
    assert!(inventory["source_carrying_codec"].as_bool().unwrap());
    let output_units = report(&result, "output-units").as_array().unwrap();
    for edge in report(&result, "provenance")["edges"].as_array().unwrap() {
        assert!(output_units.contains(&edge["output"]["unit"]));
        assert_eq!(
            edge["output"]["selector"]["span"],
            edge["output"]["unit"]["span"]
        );
    }
    assert!(
        result
            .bytes
            .iter()
            .any(|(id, b)| id == "out-0" && b == source)
    );
    assert!(
        result
            .bytes
            .iter()
            .any(|(id, b)| id == "support-0" && b == source)
    );
    assert_eq!(inventory["entries"], json!(result.staged_entries));
    let units = report(&result, "source-units").as_array().unwrap();
    let dispositions = report(&result, "dispositions").as_array().unwrap();
    assert_eq!(units.len(), dispositions.len());
    for unit in units {
        let records: Vec<_> = dispositions.iter().filter(|d| d["unit"] == *unit).collect();
        assert_eq!(
            records.len(),
            1,
            "each original occurrence needs one disposition"
        );
        let record = records[0];
        if unit["universe"] == "source_bytes" {
            assert_eq!(record["disposition"], "passthrough");
            assert!(record["policy"].is_null());
            let destinations = record["outputs"].as_array().unwrap();
            assert_eq!(destinations.len(), 1);
            assert_eq!(destinations[0]["span"]["artifact_id"], "out-0");
            assert_eq!(destinations[0]["span"]["sha256"], sha256(source));
            assert_eq!(destinations[0]["span"]["end"], source.len());
            assert!(
                report(&result, "output-units")
                    .as_array()
                    .unwrap()
                    .contains(&destinations[0])
            );
        } else {
            assert_eq!(unit["universe"], "domain_obligations");
            assert_eq!(record["disposition"], "consumed");
            assert!(record["outputs"].as_array().unwrap().is_empty());
            assert_eq!(record["policy"]["id"], "configuration");
            assert_eq!(record["policy"]["version"], "1.0.0");
        }
    }
    assert_eq!(
        report(&result, "provenance")["edges"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn frozen_opaque_index_has_only_owned_requested_universe_roots() {
    let result = run(
        Language::Copy,
        Operation::Index,
        &[("empty", "empty.bin", b"")],
        &[],
        None,
        false,
    );
    expect_disposition(&result, Disposition::Completed);
    let empty = report(&result, "empty-inventories");
    assert_eq!(empty["format"], "regen.empty-source-inventories/1");
    assert_eq!(empty["artifact"]["id"], "empty");
    assert_eq!(empty["artifact"]["sha256"], sha256(b""));
    assert_eq!(empty["configuration"]["id"], "configuration");
    assert_eq!(empty["universes"], json!([]));
    assert_eq!(report(&result, "output-inventory")["entries"], json!([]));
    assert!(result.staged_entries.is_empty());
    let units = report(&result, "source-units").as_array().unwrap();
    assert_eq!(
        units
            .iter()
            .filter(|u| u["universe"] == "source_bytes")
            .count(),
        1
    );
    assert!(
        units
            .iter()
            .all(|u| u["universe"] == "source_bytes" || u["universe"] == "domain_obligations")
    );
}
#[test]
fn ordinary_zero_output_parser_checks_real_opaque_bytes_without_report_streams() {
    let result = run(
        Language::Copy,
        Operation::Parse,
        &[("original", "asset.bin", b"\0\xff")],
        &[],
        None,
        true,
    );
    expect_disposition(&result, Disposition::Completed);
    assert!(result.bytes.is_empty());
}
#[test]
fn frozen_opaque_comparator_reports_actual_same_path_artifact_byte_relation() {
    let same = run(
        Language::Copy,
        Operation::Compare,
        &[
            ("left", "asset.bin", b"\0\xff"),
            ("right", "asset.bin", b"\0\xff"),
        ],
        &[],
        None,
        false,
    );
    expect_disposition(&same, Disposition::Completed);
    assert_eq!(report(&same, "output-inventory")["entries"], json!([]));
    assert_eq!(report(&same, "comparison")["verdict"], "pass");
    let changed = run(
        Language::Copy,
        Operation::Compare,
        &[
            ("left", "asset.bin", b"\0\xff"),
            ("right", "asset.bin", b"\0\xfe"),
        ],
        &[],
        None,
        false,
    );
    expect_disposition(&changed, Disposition::Completed);
    assert_eq!(report(&changed, "comparison")["verdict"], "fail");
}
#[test]
fn identical_opaque_bytes_keep_distinct_occurrences_and_emission_order() {
    let source = b"same bytes";
    let result = run(
        Language::Copy,
        Operation::Transform,
        &[
            ("first", "first.bin", source),
            ("second", "second.bin", source),
        ],
        &[],
        None,
        false,
    );
    expect_disposition(&result, Disposition::Completed);
    let inventory = report(&result, "output-inventory");
    assert_eq!(inventory["entries"], json!(result.staged_entries));
    assert_eq!(
        inventory["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["artifact"]["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["out-0", "support-0", "out-1", "support-1"],
    );
    let units = report(&result, "source-units").as_array().unwrap();
    let roots: Vec<_> = units
        .iter()
        .filter(|u| u["universe"] == "source_bytes")
        .collect();
    assert_eq!(roots.len(), 2);
    assert_ne!(roots[0]["id"], roots[1]["id"]);
    for (root, (owner, destination)) in roots.iter().zip([("first", "out-0"), ("second", "out-1")])
    {
        assert_eq!(root["span"]["artifact_id"], owner);
        assert_eq!(root["span"]["sha256"], sha256(source));
        let rows: Vec<_> = report(&result, "dispositions")
            .as_array()
            .unwrap()
            .iter()
            .filter(|record| record["unit"] == **root)
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["outputs"][0]["span"]["artifact_id"], destination);
    }
}
#[test]
fn ordinary_report_bearing_opaque_parse_finishes_its_declared_inventory() {
    let result = run(
        Language::Copy,
        Operation::Parse,
        &[("entry", "asset.bin", b"\0\xff")],
        &[],
        None,
        false,
    );
    expect_disposition(&result, Disposition::Completed);
    assert_eq!(
        result
            .outputs
            .iter()
            .map(|(role, _)| role.as_str())
            .collect::<Vec<_>>(),
        ["source-units", "asset-inventory", "output-inventory"],
    );
    assert_eq!(report(&result, "output-inventory")["entries"], json!([]));
    assert!(result.staged_entries.is_empty());
    assert!(result.staging_failure.is_none());
}
#[test]
fn logical_resource_paths_are_not_artifact_ids_or_unit_owners() {
    let bytes = b"\0\xffresource";
    let result = run(
        Language::Copy,
        Operation::Transform,
        &[("entry", "asset.bin", b"entry")],
        &[("theme/_unused.bin", "opaque", "opaque", bytes)],
        None,
        false,
    );
    expect_disposition(&result, Disposition::Completed);
    let inventory = report(&result, "asset-inventory");
    let resource = inventory["resources"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["logical_id"] == "theme/_unused.bin")
        .unwrap();
    assert_eq!(resource["artifact"]["id"], "source-resource-0");
    assert_eq!(resource["artifact"]["sha256"], sha256(bytes));
    let units = report(&result, "source-units").as_array().unwrap();
    let root = units
        .iter()
        .find(|u| {
            u["universe"] == "source_bytes" && u["span"]["artifact_id"] == "source-resource-0"
        })
        .unwrap();
    assert_eq!(root["span"]["sha256"], sha256(bytes));
    assert_eq!(root["span"]["end"], bytes.len());
    assert!(units.iter().any(|u| {
        u["universe"] == "domain_obligations"
            && u["path"] == json!(["asset", "source-path", "theme/_unused.bin"])
    }));
    let records = report(&result, "dispositions").as_array().unwrap();
    assert_eq!(records.iter().filter(|r| r["unit"] == *root).count(), 1);
    assert_eq!(
        report(&result, "output-inventory")["entries"],
        json!(result.staged_entries)
    );
}
#[test]
fn missing_source_resource_is_a_dependency_failure_not_a_portable_path_failure() {
    let result = run_with_policy(
        Language::Copy,
        Operation::Index,
        &[("entry", "asset.bin", b"entry")],
        &[],
        None,
        false,
        |policy| {
            policy["resources"] = json!([{
                "logical_id": "missing.bin",
                "syntax": "opaque",
                "mode": "opaque",
                "aliases": [],
                "dependencies": [],
            }]);
        },
    );
    expect_disposition(&result, Disposition::DependencyIncomplete);
    assert_eq!(
        result.diagnostic.as_ref().unwrap()["message"],
        "missing source resource declaration",
    );
    assert!(result.bytes.is_empty());
}
#[test]
fn portable_source_resource_and_case_collisions_reject_before_any_output() {
    let collision = run(
        Language::Copy,
        Operation::Transform,
        &[("entry", "Entry.bin", b"source")],
        &[("entry.bin", "opaque", "opaque", b"resource")],
        None,
        false,
    );
    expect_disposition(&collision, Disposition::InvalidInput);
    assert_eq!(
        collision.diagnostic.as_ref().unwrap()["code"],
        "asset_resources"
    );
    assert!(collision.bytes.is_empty());
    let resources = run(
        Language::Copy,
        Operation::Transform,
        &[("entry", "main.bin", b"source")],
        &[
            ("Tokens.bin", "opaque", "opaque", b"one"),
            ("tokens.bin", "opaque", "opaque", b"two"),
        ],
        None,
        false,
    );
    expect_disposition(&resources, Disposition::InvalidInput);
    assert_eq!(
        resources.diagnostic.as_ref().unwrap()["code"],
        "asset_resources"
    );
    assert!(resources.bytes.is_empty());
}
#[cfg(feature = "native")]
#[test]
#[ignore = "Main supplies real instrumented native registrations and immutable custody"]
fn ordinary_native_later_failure_retains_both_completed_and_prefix_observations() {
    let (engine, closure) = native_engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let result = run(
        Language::Javascript,
        Operation::Index,
        &[
            ("first", "first.js", b"const first=1;"),
            ("second", "second.js", b"const second="),
        ],
        &[],
        Some((&engine, &closure)),
        false,
    );
    expect_disposition(&result, Disposition::InvalidInput);
    let observed = report(&result, "parser-observations");
    let rows = observed["results"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows[0]["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["artifact"] == "first.js")
    );
    assert!(
        rows[1]["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "js/token-transition")
    );
}

#[cfg(feature = "native")]
fn native_engine(variable: &str) -> (regen_assets::native::NativeEngine, Vec<u8>) {
    let read = |variable: &str| {
        regen_build::executable::Registration::from_json(
            &std::fs::read(std::env::var(variable).expect("explicit ordinary native registration"))
                .unwrap(),
            &Limits::bounded(),
        )
        .unwrap()
    };
    let family = match variable {
        "REGEN_ASSETS_ESBUILD_REGISTRATION" => Language::Css,
        "REGEN_ASSETS_SASS_REGISTRATION" => Language::Scss,
        _ => panic!("unbound native test worker"),
    };
    let mut registrations = vec![read(variable)];
    if matches!(family, Language::Scss | Language::Sass) {
        registrations.push(read("REGEN_ASSETS_ESBUILD_REGISTRATION"));
    }
    let closure = serde_json::to_vec(&registrations).unwrap();
    let digest = sha256(&closure);
    (
        regen_assets::native::NativeEngine::new(family, registrations, &digest).unwrap(),
        closure,
    )
}
#[cfg(feature = "native")]
#[test]
#[ignore = "Main supplies real instrumented native registration and immutable custody"]
fn ordinary_postparse_missing_dependency_retains_the_successful_native_entry() {
    let (engine, closure) = native_engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let result = run(
        Language::Javascript,
        Operation::Index,
        &[("entry", "entry.js", b"import 'missing';")],
        &[],
        Some((&engine, &closure)),
        false,
    );
    expect_disposition(&result, Disposition::DependencyIncomplete);
    let observed = report(&result, "parser-observations");
    assert_eq!(observed["results"][0]["disposition"], "completed");
    assert!(
        observed["results"][0]["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["artifact"] == "entry.js")
    );
}
#[cfg(feature = "native")]
#[test]
#[ignore = "Main supplies real instrumented native registration and immutable custody"]
fn ordinary_separate_bad_resource_retains_entry_and_resource_prefixes() {
    let (engine, closure) = native_engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let result = run(
        Language::Css,
        Operation::Index,
        &[("entry", "entry.css", b"a{color:red}")],
        &[(
            "resource.css",
            "css",
            "stylesheet",
            b"a{content:'unterminated}",
        )],
        Some((&engine, &closure)),
        false,
    );
    expect_disposition(&result, Disposition::InvalidInput);
    let observed = report(&result, "parser-observations");
    assert_eq!(observed["results"].as_array().unwrap().len(), 2);
    assert_eq!(observed["results"][0]["disposition"], "completed");
    assert!(
        observed["results"][1]["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["artifact"] == "resource.css")
    );
}
#[cfg(feature = "native")]
#[test]
#[ignore = "Main supplies real instrumented full Dart VM registration and immutable custody"]
fn ordinary_empty_entry_inventory_preserves_bad_sass_resource_prefix() {
    let (engine, closure) = native_engine("REGEN_ASSETS_SASS_REGISTRATION");
    let result = run(
        Language::Scss,
        Operation::Index,
        &[],
        &[("resource.scss", "scss", "stylesheet", b"a{color:red;width:")],
        Some((&engine, &closure)),
        false,
    );
    expect_disposition(&result, Disposition::InvalidInput);
    let observed = report(&result, "parser-observations");
    assert!(
        observed["results"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r["events"].as_array().unwrap())
            .any(|e| e["artifact"] == "resource.scss"
                && e["kind"].as_str().unwrap().starts_with("sass/scanner."))
    );
}

#[cfg(feature = "native")]
#[test]
#[ignore = "Main supplies the real registered native worker; host separately proves parser report-only routing"]
fn frozen_zero_output_parse_retains_real_failure_reports_without_primary_or_support() {
    let (engine, closure) = native_engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let result = run(
        Language::Javascript,
        Operation::Parse,
        &[("entry", "entry.js", b"const value=")],
        &[],
        Some((&engine, &closure)),
        true,
    );
    expect_disposition(&result, Disposition::InvalidInput);
    assert!(result.outputs.iter().all(|(role, _)| matches!(
        role.as_str(),
        "source-units" | "parser-observations" | "disclosures"
    )));
    let observed = report(&result, "parser-observations");
    assert!(
        observed["results"][0]["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "js/token-transition")
    );
    assert_eq!(
        observed["execution"]["custody"]["registration_sha256"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        !observed["execution"]["processes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for process in observed["execution"]["processes"].as_array().unwrap() {
        assert_eq!(
            process["native_memory_control"],
            regen_build::executable::NATIVE_MEMORY_CONTROL
        );
        if cfg!(target_os = "windows") {
            assert!(process.get("address_space_bytes").unwrap().is_null());
        } else {
            let address_space = process["address_space_bytes"].as_u64().unwrap();
            assert!(address_space >= Limits::bounded().memory_bytes);
            let ceiling = if cfg!(target_os = "macos") {
                84 << 30
            } else {
                8 << 30
            };
            assert!(address_space <= ceiling);
        }
    }
}

#[cfg(feature = "native")]
#[test]
#[ignore = "Main supplies real Sass/esbuild Registration2 and immutable custody"]
fn borrowed_population_retains_unused_sass_resource_observations_in_dispositions() {
    let (engine, closure) = native_engine("REGEN_ASSETS_SASS_REGISTRATION");
    let result = run(
        Language::Scss,
        Operation::Transform,
        &[("entry", "entry.scss", b"a{color:red}")],
        &[("_unused.scss", "scss", "stylesheet", b"$unused:17;")],
        Some((&engine, &closure)),
        false,
    );
    expect_disposition(&result, Disposition::Completed);
    let units = report(&result, "source-units").as_array().unwrap();
    let resource_units: Vec<_> = units
        .iter()
        .filter(|unit| {
            unit["span"]["artifact_id"] == "source-resource-0"
                && unit["path"][0] == "pinned-parser-observation"
        })
        .collect();
    assert!(
        !resource_units.is_empty(),
        "unused resource must retain genuine source-grammar observations"
    );
    let dispositions = report(&result, "dispositions").as_array().unwrap();
    for unit in resource_units {
        assert!(
            dispositions
                .iter()
                .any(|record| { record["unit"] == *unit && record["disposition"] == "consumed" })
        );
    }
}
