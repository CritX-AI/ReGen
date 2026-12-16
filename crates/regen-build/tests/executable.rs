// SPDX-License-Identifier: Apache-2.0
//! Parent-executed native scenarios. Preparation is explicit and never performed
//! by the registry. No test silently passes when its runtime fixture is missing.
#![cfg(feature = "executable")]
use regen_build::{
    DeclarationStorage, ExecutionIdentity, ProviderRegistry, descriptor_json, evaluate,
    executable::{DescriptorStorage, ExecutableProvider, Registration},
    resource_closure_sha256,
};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, Cancellation, InvocationContext, NeverCancel,
    OperationProvider, OutputSink, Result, contracts::*, sha256, with_artifact_views,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
const CONFIG_SCHEMA: &[u8] =
    b"{\"type\":\"object\",\"properties\":{},\"required\":[],\"additionalProperties\":false}";
const PROFILE: &[u8] = b"all finite octet sequences; opaque transport conformance, edition 1\n";
fn config_schema_bytes(mode: &str) -> &'static [u8] {
    match mode {
        "config-invalid" => br#"{"type":"object","properties":{"x":{"type":"boolean"}},"required":["x"],"additionalProperties":false}"#,
        "config-unsupported" => br#"{"type":"object","unevaluatedProperties":false}"#,
        _ => CONFIG_SCHEMA,
    }
}
// Restores every shared fixture mutation during both ordinary return and panic.
struct Restore(Vec<(PathBuf, Vec<u8>)>);
impl Restore {
    fn capture(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self(
            paths
                .into_iter()
                .map(|path| {
                    let bytes = std::fs::read(&path).unwrap();
                    (path, bytes)
                })
                .collect(),
        )
    }
}
impl Drop for Restore {
    fn drop(&mut self) {
        for (path, bytes) in &self.0 {
            if let Err(error) = std::fs::write(path, bytes) {
                eprintln!("fixture restoration failed for {}: {error}", path.display());
            }
        }
    }
}
fn root() -> PathBuf {
    std::env::var_os("REGEN_EXECUTABLE_CASES")
        .map(PathBuf::from)
        .expect("parent must prepare an explicit disposable fixture root")
}
struct Parser<'a>(&'a AdapterDescriptor<'a>);
impl OperationProvider for Parser<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.0
    }
    fn invoke(&self, c: &InvocationContext<'_>, _: &mut dyn OutputSink) -> Disposition {
        if c.cancellation.is_cancelled() {
            Disposition::Cancelled
        } else {
            Disposition::Completed
        }
    }
}
// Deliberately finite backpressure, not an accepting/distribution sink. This
// direct facade cancellation case discards all bytes and can never commit.
struct SlowSink<'a>(&'a std::cell::Cell<Option<Instant>>);
struct BackpressureCancellation<'a>(&'a std::cell::Cell<Option<Instant>>);
impl Cancellation for BackpressureCancellation<'_> {
    fn is_cancelled(&self) -> bool {
        self.0
            .get()
            .is_some_and(|start| start.elapsed() >= Duration::from_millis(500))
    }
}
impl OutputSink for SlowSink<'_> {
    fn begin(
        &mut self,
        _: &OutputDeclaration<'_>,
    ) -> std::result::Result<regen_core::StreamHandle, regen_core::SinkError> {
        Ok(regen_core::StreamHandle(0))
    }
    fn write(
        &mut self,
        _: regen_core::StreamHandle,
        _: &[u8],
    ) -> std::result::Result<(), regen_core::SinkError> {
        if self.0.get().is_none() {
            self.0.set(Some(Instant::now()));
        }
        std::thread::sleep(Duration::from_millis(50));
        Ok(())
    }
    fn end(
        &mut self,
        _: regen_core::StreamHandle,
    ) -> std::result::Result<(), regen_core::SinkError> {
        Ok(())
    }
    fn diagnostic(&mut self, _: &Diagnostic<'_>) -> std::result::Result<(), regen_core::SinkError> {
        Ok(())
    }
}

struct CancelNow;
impl Cancellation for CancelNow {
    fn is_cancelled(&self) -> bool {
        true
    }
}

fn fixture_error(error: impl std::fmt::Display) -> regen_core::Error {
    regen_core::Error::invalid("executable_fixture", error.to_string())
}

fn fixture_artifacts(
    mode: &str,
    input: &[u8],
    two: bool,
    media_type: &str,
    [profile, config, common]: [&BindingStorage; 3],
    [policy, validator]: [Vec<u8>; 2],
    resource_count: usize,
) -> Result<Vec<(ArtifactStorage, Vec<u8>)>> {
    let mut artifacts = Vec::new();
    let mut add = |id: &str,
                   role: &str,
                   media: &str,
                   binding: &BindingStorage,
                   bytes: Vec<u8>|
     -> Result<()> {
        let artifact = ArtifactStorage::capture(id, role, media, binding.clone(), &bytes)?;
        artifacts.push((artifact, bytes));
        Ok(())
    };
    add("input", "input", media_type, profile, input.to_vec())?;
    let config_bytes = if mode == "config-malformed" {
        b"{".as_slice()
    } else {
        b"{}".as_slice()
    };
    add(
        "config",
        "configuration",
        "application/json",
        config,
        config_bytes.to_vec(),
    )?;
    add(
        "parser-config",
        "parser-configuration",
        "application/json",
        config,
        b"{}".to_vec(),
    )?;
    add(
        "config-schema",
        "schema",
        "application/json",
        config,
        config_schema_bytes(mode).to_vec(),
    )?;
    add(
        "opaque-schema",
        "schema",
        "text/plain",
        profile,
        PROFILE.to_vec(),
    )?;
    add(
        "common",
        "schema",
        "application/json",
        common,
        regen_core::COMMON_SCHEMA_BYTES.to_vec(),
    )?;
    let maximum = match mode {
        "overlength" => input.len() as u64,
        "zero-credit" => 0,
        "blocked-output" => 64 * 1024 * 1024,
        _ => 1024,
    };
    let declaration =
        DeclarationStorage::new("result", "primary", media_type, profile.clone(), maximum)?;
    add(
        "resource-6",
        "output-declaration",
        "application/json",
        common,
        serde_json::to_vec(&declaration).map_err(fixture_error)?,
    )?;
    let mut index = 7;
    if two {
        let second =
            DeclarationStorage::new("second", "primary", media_type, profile.clone(), 1024)?;
        add(
            &format!("resource-{index}"),
            "output-declaration",
            "application/json",
            common,
            serde_json::to_vec(&second).map_err(fixture_error)?,
        )?;
        index += 1;
    }
    if mode.starts_with("provenance-") {
        let report = serde_json::json!({"id":"provenance","role":"provenance","media_type":"application/octet-stream","profile":profile,"kind":"report","maximum_bytes":65536});
        add(
            &format!("resource-{index}"),
            "output-declaration",
            "application/json",
            common,
            serde_json::to_vec(&report).map_err(fixture_error)?,
        )?;
        index += 1;
    }
    add(
        &format!("resource-{index}"),
        "evaluation-policy",
        "application/json",
        common,
        policy,
    )?;
    add(
        &format!("resource-{}", index + 1),
        "format-validator",
        "application/json",
        common,
        validator,
    )?;
    for index in (index + 2)..=resource_count {
        add(
            &format!("resource-{index}"),
            "fixture-control",
            "application/octet-stream",
            profile,
            Vec::new(),
        )?;
    }
    Ok(artifacts)
}

fn check_backpressure(
    executable: &ExecutableProvider<'_>,
    invocation: &Invocation<'_>,
    reader: &dyn regen_core::ArtifactReader,
) -> Result<regen_build::Evaluation> {
    let started = std::cell::Cell::new(None);
    let backpressure_cancel = BackpressureCancellation(&started);
    let context = InvocationContext {
        invocation,
        reader,
        cancellation: &backpressure_cancel,
    };
    let disposition = executable.invoke(&context, &mut SlowSink(&started));
    let active_started = started.get().ok_or_else(|| {
        fixture_error("cancellation requires actual provider output after readiness")
    })?;
    let limits = invocation.limits;
    assert!(
        active_started.elapsed()
            < Duration::from_millis(500 + limits.cancel_grace_ms + limits.kill_grace_ms + 1000),
        "cancellation exceeded its active-phase grace"
    );
    Err(regen_core::Error::new(
        disposition,
        "cancel_backpressure",
        "direct bounded slow-sink conformance; no generation can commit",
    ))
}

fn invoke_fixture(
    mode: &str,
    executable: &ExecutableProvider<'_>,
    plan: &BuildPlan<'_>,
    registry: &ProviderRegistry<'_>,
    context: &InvocationContext<'_>,
    observations: &mut (serde_json::Value, serde_json::Value),
) -> Result<regen_build::Evaluation> {
    let result = if matches!(mode, "blocked-output" | "noncooperating-child") {
        check_backpressure(executable, context.invocation, context.reader)
    } else {
        evaluate(
            plan,
            "executable-regression",
            context.reader,
            registry,
            context.cancellation,
        )
    };
    let (process, transport) = observations;
    *process = serde_json::to_value(&*executable.observation()).map_err(fixture_error)?;
    *transport =
        serde_json::to_value(&*executable.transport_observation()).map_err(fixture_error)?;
    if mode == "observation-reuse" {
        assert!(result.is_ok(), "first actual process attempt must complete");
        assert!(!process.is_null() && !transport.is_null());
        let request = Id("cancel-before-relaunch");
        let invocation = Invocation {
            request_id: &request,
            ..*context.invocation
        };
        let cancelled = InvocationContext {
            invocation: &invocation,
            reader: context.reader,
            cancellation: &CancelNow,
        };
        let started = std::cell::Cell::new(None);
        assert_eq!(
            executable.invoke(&cancelled, &mut SlowSink(&started)),
            Disposition::Cancelled
        );
        assert!(
            executable.observation().is_none(),
            "prelaunch cancellation must clear prior process"
        );
        assert!(
            executable.transport_observation().is_none(),
            "prelaunch cancellation must clear prior frame evidence"
        );
    }
    let wire_digest = process
        .get("invocation_sha256")
        .and_then(serde_json::Value::as_str);
    registry.provider_diagnostics().with_records(|records| {
        for record in records.iter().filter(|record| record.stage == "provider_operation") {
            assert_eq!(record.invocation_sha256.as_deref(), wire_digest,
                "native diagnostic identity must join actual wire custody, including unavailable identity");
            assert_eq!(record.invocation_identity, if record.invocation_sha256.is_some() {
                "executable_invoke_written"
            } else {
                "actual_invocation_unavailable"
            });
        }
    });
    eprintln!(
        "{}",
        serde_json::json!({"case":mode,"native_process":process,"native_transport":transport})
    );
    result
}
fn with_implementation<T>(
    identity: &ExecutionIdentity<'_>,
    f: impl FnOnce(&Implementation<'_>) -> T,
) -> T {
    let id = Id(identity.adapter_id);
    let version = Version(identity.version);
    let package = identity.package.sha256();
    let descriptor = sha256(identity.descriptor);
    let runtime = sha256(identity.runtime_closure);
    let package = Digest(package);
    let descriptor = Digest(&descriptor);
    let runtime = Digest(&runtime);
    let closure = ByteBinding {
        sha256: &runtime,
        bytes: identity.runtime_closure.len() as u64,
    };
    f(&Implementation {
        adapter_id: &id,
        version: &version,
        package_sha256: &package,
        descriptor_sha256: &descriptor,
        runtime_closure: &closure,
    })
}
fn run(
    mode: &str,
    input: &[u8],
    two: bool,
    limits: Limits,
    cancel: &dyn Cancellation,
) -> (Result<regen_build::Evaluation>, serde_json::Value) {
    let (result, process, _) = run_measured(mode, input, two, limits, cancel);
    (result, process)
}
fn run_measured(
    mode: &str,
    input: &[u8],
    two: bool,
    limits: Limits,
    cancel: &dyn Cancellation,
) -> (
    Result<regen_build::Evaluation>,
    serde_json::Value,
    serde_json::Value,
) {
    run_measured_with_resources(mode, input, two, limits, cancel, 0)
}

fn run_measured_with_resources(
    mode: &str,
    input: &[u8],
    two: bool,
    mut limits: Limits,
    cancel: &dyn Cancellation,
    resource_count: usize,
) -> (
    Result<regen_build::Evaluation>,
    serde_json::Value,
    serde_json::Value,
) {
    // The direct provider emits split2 DATA; credit covers multiple raw frames.
    limits.frame_bytes = limits.frame_bytes.min(65_536);
    limits.credit_bytes = limits.credit_bytes.min(131_072);
    limits.cancel_grace_ms = if mode == "blocked-output" { 1000 } else { 100 };
    limits.kill_grace_ms = 100;
    limits.wall_ms = 5000;
    let mut observations = (serde_json::Value::Null, serde_json::Value::Null);
    let media_type = if mode.starts_with("unicode-") {
        "text/plain"
    } else {
        "application/octet-stream"
    };
    let result = (|| {
        let registration = std::fs::read(root().join(format!("{mode}.registration.json")))
            .map_err(fixture_error)?;
        let descriptor_bytes =
            std::fs::read(root().join(format!("{mode}.descriptor.json"))).map_err(fixture_error)?;
        let storage = DescriptorStorage::from_json(&descriptor_bytes, &limits)?;
        storage.with_view(|descriptor| -> Result<_> {
        let executable=ExecutableProvider::new(descriptor,&registration,&descriptor_bytes,&limits)?;
        let identity=executable.identity();
        let profile=BindingStorage::new("opaque-conformance","1.0.0",sha256(PROFILE))?;
        let config_schema=BindingStorage::new("urn:regen:fixture:config:1","1.0.0",sha256(config_schema_bytes(mode)))?;
        let common=regen_core::CommonContract::V1.binding()?;
        profile.with_view(|profile_view| {
            config_schema.with_view(|config_view| {
            let media=MediaProfile {media_type,profile:profile_view}; let media_refs=[&media];
            let parser_limits=regen_core::CommonContract::V1.clamp_limits(&limits);
            let streaming=Bool(false); let parser_operation=OperationDescriptor {operation:&Operation::Parse,inputs:&media_refs,outputs:&media_refs,config_schema:config_view,result_schema:config_view,determinism:OperationDescriptorDeterminism::PureDeterministic,inverse_relations:&[],limits:&parser_limits,required_capabilities:&[],streaming:&streaming};
            let parser_id=Id("fixture-byte-parser"); let version=Version("1.0.0"); let package=sha256(b"compiled-fixture-parser"); let package=Digest(&package); let target=Id("compiled-pure");
            let parser_operations=[&parser_operation]; let targets=[&target];
            let parser_descriptor=AdapterDescriptor {format:AdapterDescriptorFormat,id:&parser_id,version:&version,package_sha256:&package,contract_major:AdapterDescriptorContractMajor,minor_min:AdapterDescriptorMinorMin,minor_max:AdapterDescriptorMinorMax,operations:&parser_operations,license_expression:"Apache-2.0",notices:&[],dependencies:&[],targets:&targets};
            let parser_bytes=descriptor_json(&parser_descriptor,limits.control_bytes)?;
            let parser_package=regen_build::PackageIdentity::from_bytes(b"compiled-fixture-parser",limits.stream_bytes,&NeverCancel)?;
            let parser_identity=ExecutionIdentity {adapter_id:"fixture-byte-parser",version:"1.0.0",package:&parser_package,descriptor:&parser_bytes,runtime_closure:b"trusted test parser; no independent custody claim"};
            with_implementation(&identity, |implementation| {
                with_implementation(&parser_identity, |parser_implementation| {
                let parser_config=ArtifactStorage::capture("parser-config","parser-configuration","application/json",config_schema.clone(),b"{}")?;
                parser_config.with_view(|parser_config_view| {
                    let parser_document=BoundDocument {artifact:parser_config_view,schema:config_view};
                    let extractor=OperationBinding {implementation:parser_implementation,operation:&Operation::Parse,profile:profile_view,config:&parser_document};
                    let equivalence=EquivalencePolicy {id:profile_view,object_order:EquivalencePolicyObjectOrder::Significant,number:EquivalencePolicyNumber::ExactSpelling,negative_zero:EquivalencePolicyNegativeZero::Distinct,nan:EquivalencePolicyNan::Unsupported,unicode:EquivalencePolicyUnicode,absence:EquivalencePolicyAbsence,record_order:EquivalencePolicyRecordOrder,multiplicity:EquivalencePolicyMultiplicity,trivia:EquivalencePolicyTrivia::Significant,datetime:EquivalencePolicyDatetime::TypedComponents,allowed_losses:&[]};
                    let dimensions=[&Dimension::FormatValidity]; let disclosure=Bool(false);
                    let policy=EvaluationPolicy {dimensions:&dimensions,equivalence:&equivalence,inverse_mode:&InverseMode::PrimaryOutputOnly,inverse:None,comparator:None,extractor:&extractor,expected_relation:None,isolation:EvaluationPolicyIsolation::ConfinedProcess,payload_disclosure_required:&disclosure};
                    let controls = [regen_build::policy_json(&policy, limits.control_bytes)?, regen_build::operation_json(&extractor, limits.control_bytes)?];
                    let fixture = fixture_artifacts(mode, input, two, media_type, [&profile, &config_schema, &common], controls, resource_count)?;
                    with_artifact_views(&fixture.iter().map(|(artifact, _)| artifact).collect::<Vec<_>>(), |artifacts| {
                        let [input, config, ..] = artifacts else { return Err(fixture_error("fixture is missing input or configuration")); };
                        let paths: Vec<_> = (1..artifacts.len()).map(|i| format!("resource-{i}")).collect();
                        let logical: Vec<_> = paths.iter().map(|p| Path(p)).collect();
                        let resources: Vec<_> = artifacts.iter().enumerate().skip(1).zip(&logical).map(|((i, artifact), logical_id)| Resource {
                            logical_id,
                            artifact,
                            kind: if (3..=5).contains(&i) { ResourceKind::Schema } else { ResourceKind::Data },
                            base: None,
                        }).collect();
                        let resource_refs:Vec<_>=resources.iter().collect(); let zero=Digest("0000000000000000000000000000000000000000000000000000000000000000");
                        let closure=resource_closure_sha256(&ResourceSet {format:ResourceSetFormat,resolution:ResourceSetResolution,resources:&resource_refs,closure_sha256:&zero})?;
                        let closure=Digest(&closure); let resources=ResourceSet {format:ResourceSetFormat,resolution:ResourceSetResolution,resources:&resource_refs,closure_sha256:&closure};
                        let document=BoundDocument {artifact:config,schema:config_view}; let operation=OperationBinding {implementation,operation:&Operation::Transform,profile:profile_view,config:&document};
                        let primary=Id("primary"); let expected=ExpectedOutput {role:&primary,kind:ExpectedOutputKind::PrimaryRequired,minimum:if two {2}else{1},maximum:if two {2}else{1},media_profiles:&media_refs};
                        let report_role=Id("provenance");
                        let report_expected=ExpectedOutput {role:&report_role,kind:ExpectedOutputKind::Report,minimum:1,maximum:1,media_profiles:&media_refs};
                        let mut expected_refs=vec![&expected];
                        if mode.starts_with("provenance-") { expected_refs.push(&report_expected); }
                        let node_id=Id("executable-node"); let input_id=Id("input"); let input_role=Id("input"); let port=ArtifactPort {artifact_id:&input_id,role:&input_role}; let ports=[&port];
                        let node=BuildNode {id:&node_id,kind:BuildNodeKind::Adapter,operation:&operation,inputs:&ports,resources:&resources,outputs:&expected_refs,depends_on:&[]}; let nodes=[&node]; let inputs=[input];
                        let out_ids=[Id("result"),Id("second")]; let out_paths=[Path("result.bin"),Path("second.bin")]; let destinations: Vec<_> = out_ids.iter().zip(&out_paths).take(if two {2} else {1}).map(|(artifact_id, relative_path)| InstallDestination {artifact_id, relative_path}).collect(); let destination_refs:Vec<_>=destinations.iter().collect();
                        let plan=BuildPlan {format:BuildPlanFormat,inputs:&inputs,nodes:&nodes,destinations:&destination_refs,limits:&limits};
                        let parser=Parser(&parser_descriptor); let mut registry=ProviderRegistry::default();
                        registry.register(None,&parser,&parser_identity,&limits)?; registry.register_executable(None,&executable,&identity,&limits)?; registry.bind_node("executable-node",&policy,&limits)?;
                        let mut reader=BorrowedReader::default(); for (artifact, bytes) in &fixture {reader.insert(artifact,bytes)?;}
                        let request=Id("cancel-backpressure");
                        let invocation=Invocation {format:InvocationFormat,request_id:&request,contract_major:InvocationContractMajor,contract_minor:InvocationContractMinor,operation:&operation,inputs:&inputs,resources:&resources,expected_outputs:&expected_refs,evaluation:&policy,limits:&limits};
                        let context = InvocationContext { invocation: &invocation, reader: &reader, cancellation: cancel };
                        invoke_fixture(mode, &executable, &plan, &registry, &context, &mut observations)
                    })
                })
            })
            })
            })
        })
        })
    })();
    (result, observations.0, observations.1)
}
fn renew(mode: &str) {
    let root = root();
    let registration_path = root.join(format!("{mode}.registration.json"));
    let descriptor_path = root.join(format!("{mode}.descriptor.json"));
    let mut registration: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&registration_path).unwrap()).unwrap();
    let mut descriptor: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&descriptor_path).unwrap()).unwrap();
    descriptor["package_sha256"] =
        sha256(&std::fs::read(registration["executable"].as_str().unwrap()).unwrap()).into();
    let raw = serde_json::to_vec(&descriptor).unwrap();
    let storage = DescriptorStorage::from_json(&raw, &Limits::bounded()).unwrap();
    let descriptor = storage
        .with_view(|d| descriptor_json(d, Limits::bounded().control_bytes))
        .unwrap();
    std::fs::write(&descriptor_path, &descriptor).unwrap();
    registration["descriptor_sha256"] = sha256(&descriptor).into();
    for member in registration["members"].as_array_mut().unwrap() {
        let bytes = std::fs::read(member["path"].as_str().unwrap()).unwrap();
        member["bytes"] = (bytes.len() as u64).into();
        member["sha256"] = sha256(&bytes).into();
    }
    std::fs::write(
        registration_path,
        serde_json::to_vec(&registration).unwrap(),
    )
    .unwrap();
}
fn check(mode: &str, two: bool) -> (Result<regen_build::Evaluation>, serde_json::Value) {
    run(
        mode,
        b"\x00\xff\x0a\x22\x5c",
        two,
        Limits::bounded(),
        &NeverCancel,
    )
}
fn assert_failure(
    case: (Result<regen_build::Evaluation>, serde_json::Value),
    disposition: Disposition,
    message: &str,
    content_sent: bool,
) -> serde_json::Value {
    let (result, observation) = case;
    assert_eq!(
        result
            .err()
            .expect("must reject without a generation")
            .disposition,
        disposition
    );
    assert!(
        !observation.is_null(),
        "must reach the actual native transport"
    );
    assert!(
        observation["failure_message"]
            .as_str()
            .unwrap()
            .contains(message),
        "wrong rejection phase: {observation}"
    );
    assert_eq!(
        observation["input_bytes_sent"].as_u64().unwrap() > 0,
        content_sent
    );
    assert_eq!(observation["root_reaped"], true);
    observation
}

#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn whole_input_executable_uses_its_declared_common_contract() -> Result<()> {
    let limits = regen_core::capacity::SiteCapacity::BoundedV2.limits();
    let input = b"whole input";
    let (result, process, _) =
        run_measured_with_resources("common-v1", input, false, limits, &NeverCancel, 1024);
    result?;
    let selected_limit = |path| process.pointer(path).and_then(serde_json::Value::as_u64);
    assert_eq!(selected_limit("/effective_limits/resources"), Some(1024));
    assert_eq!(selected_limit("/effective_limits/streams"), Some(2048));
    let child_memory = selected_limit("/effective_limits/memory_bytes");
    let registered_envelope = selected_limit("/address_space_bytes");
    assert!(
        child_memory
            .zip(registered_envelope)
            .is_some_and(|(child, envelope)| {
                child <= envelope && envelope < limits.memory_bytes
            })
    );

    let (result, process, transport) =
        run_measured_with_resources("common-v1", input, false, limits, &NeverCancel, 1025);
    let Err(error) = result else {
        return Err(fixture_error("a whole invocation must not be partitioned"));
    };
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(error.code, "executable_wire_count");
    for text in [
        "fixture-identity declares urn:regen:contract:common:1",
        "invocation resources: observed 1025, admitted 1024",
        "rebuild the executable against urn:regen:contract:common:2",
    ] {
        assert!(error.message.contains(text), "{error}");
    }
    assert!(process.is_null());
    assert!(transport.is_null());

    let (result, process, _) =
        run_measured_with_resources("common-v2", input, false, limits, &NeverCancel, 1025);
    let accepted = result?;
    let output = accepted
        .generation
        .get("result")
        .ok_or_else(|| fixture_error("missing whole-input output"))?;
    assert_eq!(output.read_bytes(1024, &NeverCancel)?.as_ref(), input);
    assert_eq!(
        process
            .pointer("/effective_limits/resources")
            .and_then(serde_json::Value::as_u64),
        Some(2048)
    );

    let descriptor_bytes =
        std::fs::read(root().join("common-v1.descriptor.json")).map_err(fixture_error)?;
    let mut descriptor: serde_json::Value =
        serde_json::from_slice(&descriptor_bytes).map_err(fixture_error)?;
    let major = descriptor
        .get_mut("contract_major")
        .ok_or_else(|| fixture_error("missing fixture contract major"))?;
    *major = 3.into();
    let descriptor_bytes = serde_json::to_vec(&descriptor).map_err(fixture_error)?;
    let Err(error) = DescriptorStorage::from_json(&descriptor_bytes, &limits) else {
        return Err(fixture_error("unknown executable contract must be refused"));
    };
    assert!(
        error.message.contains("urn:regen:contract:common:3"),
        "{error}"
    );
    assert!(error.message.contains("release that knows it"), "{error}");
    Ok(())
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad01_values_and_no_recompile_replacement() {
    let input = br#"{"enabled":false,"items":[],"value":null}"#;
    let (r, observation) = run("values", input, false, Limits::bounded(), &NeverCancel);
    assert_eq!(
        r.unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        input
    );
    assert_eq!(observation["stdout_eof"], true);
    assert_eq!(observation["exit_code"], 0);
    assert_eq!(observation["address_space_bytes"], 268_435_456);
    assert_eq!(
        observation["native_memory_control"],
        "linux-rlimit-as-and-private-data/1"
    );
    let registration_path = root().join("values.registration.json");
    let descriptor_path = root().join("values.descriptor.json");
    let registration = std::fs::read(&registration_path).unwrap();
    let descriptor = std::fs::read(&descriptor_path).unwrap();
    let parsed = Registration::from_json(&registration, &Limits::bounded()).unwrap();
    assert!(std::path::Path::new(&parsed.executable).starts_with(root()));
    let original = std::fs::read(&parsed.executable).unwrap();
    let _restore = Restore::capture([
        PathBuf::from(&parsed.executable),
        registration_path.clone(),
        descriptor_path.clone(),
    ]);
    let mut changed = original.clone();
    changed.push(0);
    std::fs::write(&parsed.executable, &changed).unwrap();
    let storage = DescriptorStorage::from_json(&descriptor, &Limits::bounded()).unwrap();
    storage.with_view(|d| {
        let error = ExecutableProvider::new(d, &registration, &descriptor, &Limits::bounded())
            .err()
            .unwrap();
        assert_eq!(error.disposition, Disposition::InvalidInput);
        assert_eq!(error.code, "runtime_changed");
    });
    renew("values");
    let (result, new_observation) = run("values", input, false, Limits::bounded(), &NeverCancel);
    assert_eq!(
        result
            .unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        input
    );
    assert_ne!(
        observation["registered_manifest_sha256"],
        new_observation["registered_manifest_sha256"]
    );
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad02_negotiation_before_content() {
    for mode in ["major", "raw-feature", "feature", "nonce", "minimum"] {
        let (r, o) = check(mode, false);
        assert_eq!(r.err().unwrap().disposition, Disposition::ProtocolError);
        assert_eq!(o["input_bytes_sent"], 0);
        assert!(!o.is_null());
    }
    let (r, o) = check("reject", false);
    assert_eq!(
        r.err().unwrap().disposition,
        Disposition::DependencyIncomplete
    );
    assert_eq!(o["input_bytes_sent"], 0);
    assert_eq!(o["exit_code"], 0);
    assert_eq!(o["stdout_eof"], true);
    assert!(o["failure_code"].is_null());
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad03_no_partial_or_nonzero_success() {
    assert_failure(
        check("missing-output", true),
        Disposition::ProtocolError,
        "incomplete output inventory",
        true,
    );
    for (mode, phase, sent) in [("early-exit", "before", false), ("nonzero", "after", true)] {
        let observation = assert_failure(
            check(mode, true),
            Disposition::ProviderError,
            &format!("nonzero exit {phase} terminal frame: exit status: 7"),
            sent,
        );
        assert_eq!(observation["exit_code"], 7);
        assert_eq!(observation["stdout_eof"], true);
    }
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad04_framing_closed_metadata_offsets_and_eof() {
    for (mode, disposition, message, content) in [
        (
            "duplicate-offset",
            Disposition::ProtocolError,
            "DATA offset/state/zero-credit violation",
            true,
        ),
        (
            "overlength",
            Disposition::ProtocolError,
            "DATA offset/state/zero-credit violation",
            true,
        ),
        (
            "oversize",
            Disposition::ProtocolError,
            "control has payload",
            false,
        ),
        (
            "duplicate-key",
            Disposition::ProtocolError,
            "duplicate/NUL control key",
            false,
        ),
        (
            "banner",
            Disposition::ProtocolError,
            "reserved/trailing frame kind",
            false,
        ),
        (
            "trailing",
            Disposition::ProtocolError,
            "reserved/trailing frame kind",
            true,
        ),
        (
            "no-eof",
            Disposition::Timeout,
            "executable wall deadline",
            true,
        ),
    ] {
        assert_failure(check(mode, false), disposition, message, content);
    }
}

#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad04_same_attempt_transport_measurements() {
    for (mode, stage, check, metadata_consumed) in [
        (
            "oversize-metadata",
            "before_metadata_resize",
            "metadata_bound",
            0,
        ),
        (
            "oversize-data",
            "before_metadata_resize",
            "data_frame_length",
            0,
        ),
        (
            "reserved-kind",
            "before_metadata_resize",
            "kind_or_terminal",
            0,
        ),
        ("banner", "before_metadata_resize", "kind_or_terminal", 0),
        ("trailing", "before_metadata_resize", "kind_or_terminal", 0),
        (
            "duplicate-key",
            "control_metadata_dispatch",
            "control_metadata",
            br#"{"protocol_major":1,"protocol_major":1}"#.len() as u64,
        ),
        ("gap-offset", "before_data_payload", "data_admission", 16),
        (
            "duplicate-offset",
            "before_data_payload",
            "data_admission",
            16,
        ),
        ("overlength", "before_data_payload", "data_admission", 16),
        ("zero-credit", "before_data_payload", "data_admission", 16),
    ] {
        let (result, process, transport) =
            run_measured(mode, b"abcde", false, Limits::bounded(), &NeverCancel);
        assert!(result.is_err(), "{mode} must not produce a generation");
        assert_eq!(transport["format"], "regen.transport-observation/1");
        assert_eq!(
            transport["registered_manifest_sha256"],
            process["registered_manifest_sha256"]
        );
        assert_eq!(transport["invocation_sha256"], process["invocation_sha256"]);
        assert_eq!(transport["effective_limits"], process["effective_limits"]);
        assert_eq!(transport["request_id"], "executable-regression");
        let registration: serde_json::Value = serde_json::from_slice(
            &std::fs::read(root().join(format!("{mode}.registration.json"))).unwrap(),
        )
        .unwrap();
        let executable_member = registration["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|member| member["path"] == registration["executable"])
            .unwrap();
        assert_eq!(
            transport["opened_executable_sha256"],
            executable_member["sha256"]
        );
        assert_eq!(
            transport["descriptor_sha256"],
            registration["descriptor_sha256"]
        );
        let rejection = &transport["rejection"];
        assert_eq!(rejection["stage"], stage, "{mode}: {transport}");
        assert_eq!(rejection["check"], check);
        assert_eq!(rejection["metadata_bytes_consumed"], metadata_consumed);
        assert_eq!(rejection["payload_bytes_consumed"], 0);
        if stage == "before_metadata_resize" {
            assert_eq!(
                rejection["metadata_capacity_at_rejection"],
                rejection["metadata_capacity_before"]
            );
            assert!(rejection["stream_id"].is_null());
        }
        if mode == "oversize-metadata" {
            assert_eq!(rejection["metadata_length"], u32::MAX);
            assert_eq!(rejection["payload_length"], 0);
        }
        if mode == "oversize-data" {
            assert!(
                rejection["payload_length"].as_u64().unwrap()
                    > transport["effective_limits"]["frame_bytes"]
                        .as_u64()
                        .unwrap()
            );
        }
        if mode == "gap-offset" {
            assert_eq!(rejection["offset"], 1);
            assert_eq!(rejection["expected_offset"], 0);
        }
        if mode == "duplicate-offset" {
            assert_eq!(rejection["offset"], 0);
            assert_eq!(rejection["expected_offset"], 2);
        }
        if mode == "zero-credit" {
            assert_eq!(rejection["available_credit"], 0);
        }
        assert_eq!(process["root_reaped"], true);
    }
    let (result, process, transport) = run_measured(
        "observation-reuse",
        b"abcde",
        false,
        Limits::bounded(),
        &NeverCancel,
    );
    assert!(result.is_ok());
    assert_eq!(transport["invocation_sha256"], process["invocation_sha256"]);
    assert!(
        transport["rejection"].is_null(),
        "ordinary accepted frames have no rejection record"
    );
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad05_credit_and_byte_bounds() {
    assert_failure(
        check("zero-credit", false),
        Disposition::ProtocolError,
        "DATA offset/state/zero-credit violation",
        true,
    );
    let mut limits = Limits::bounded();
    limits.output_bytes = 4;
    assert_failure(
        run("identity", b"12345", false, limits, &NeverCancel),
        Disposition::LimitExceeded,
        "aggregate output/report/spool bytes",
        true,
    );
    limits = Limits::bounded();
    limits.input_resource_bytes = 4;
    assert_eq!(
        run("identity", b"12345", false, limits, &NeverCancel)
            .0
            .err()
            .unwrap()
            .disposition,
        Disposition::LimitExceeded
    );
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad06_cancel_late_success_and_noncooperating_child() {
    for mode in ["blocked-output", "noncooperating-child"] {
        let (r, o) = run(mode, b"data", false, Limits::bounded(), &NeverCancel);
        assert_eq!(r.err().unwrap().disposition, Disposition::Cancelled);
        assert_eq!(o["cancelled"], true);
        assert_eq!(o["root_reaped"], true);
        if mode == "blocked-output" {
            assert_eq!(o["stdout_eof"], true);
            assert_eq!(o["exit_code"], 0);
        } else {
            assert!(
                o["stderr_utf8_lossy"]
                    .as_str()
                    .unwrap()
                    .contains("child-started\n"),
                "the noncooperating descendant must actually have been created"
            );
        }
    }
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad07_ambient_resource_refusal_and_cleared_environment() {
    assert!(
        std::env::var_os("REGEN_PARENT_SECRET").is_some(),
        "parent must supply a sentinel to exercise environment clearing"
    );
    for mode in ["escape", "undeclared", "network", "environment"] {
        let (result, observation) = check(mode, false);
        assert_eq!(
            result.err().unwrap().disposition,
            Disposition::DependencyIncomplete
        );
        assert_eq!(observation["exit_code"], 0);
        assert_eq!(observation["stdout_eof"], true);
        assert!(
            observation["failure_code"].is_null(),
            "provider must send a valid terminal"
        );
    }
    let (result, observation) = check("environment-cleared", false);
    assert_eq!(
        result
            .unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"\x00\xff\x0a\x22\x5c"
    );
    assert_eq!(observation["exit_code"], 0);
}
#[test]
fn ad08_catalog_is_inert_metadata() {
    let bytes=br#"[{"adapter_id":"never-executed","descriptor_sha256":"0000000000000000000000000000000000000000000000000000000000000000","package_sha256":"1111111111111111111111111111111111111111111111111111111111111111","publisher":"fixture","signature":"not-verified","qualification":"not_run"}]"#;
    assert_eq!(
        regen_build::executable::catalog(bytes, &Limits::bounded())
            .unwrap()
            .len(),
        1
    );
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad09_offline_supplied_schema_unicode_crlf() {
    let raw = "é\r\n𝄞e\u{301}\r\n".as_bytes();
    let (r, o) = run("unicode-span", raw, false, Limits::bounded(), &NeverCancel);
    assert_eq!(
        r.unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        raw
    );
    assert_eq!(
        o["provider_diagnostics"][0]["units"][0]["span"]["end"],
        raw.len()
    );
    for (mode, message) in [
        ("unicode-split", "span splits scalar/CRLF"),
        ("unicode-crlf", "span splits scalar/CRLF"),
        ("unicode-digest", "source span binding/range"),
    ] {
        assert_failure(
            run(mode, raw, false, Limits::bounded(), &NeverCancel),
            Disposition::ProtocolError,
            message,
            true,
        );
    }
}
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn ad10_raw_split_frames_batched_credit_and_minima() {
    for (frame, credit) in [(65_536, 131_072), (1024, 8192)] {
        let mut limits = Limits::bounded();
        limits.frame_bytes = frame;
        limits.credit_bytes = credit;
        let (r, o) = run(
            "identity",
            b"\x00\xff\x0a\x22\x5c",
            false,
            limits,
            &NeverCancel,
        );
        assert_eq!(
            r.unwrap()
                .generation
                .get("result")
                .unwrap()
                .read_bytes(16_777_216, &regen_core::NeverCancel)
                .unwrap()
                .as_ref(),
            b"\x00\xff\x0a\x22\x5c"
        );
        assert_eq!(o["effective_limits"]["frame_bytes"], frame);
        assert_eq!(o["effective_limits"]["credit_bytes"], credit);
    }
    let (r, _) = run("identity", b"", false, Limits::bounded(), &NeverCancel);
    assert!(
        r.unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .is_empty()
    );
    let (r, o) = check("early-output", false);
    assert_eq!(
        r.unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"\x00\xff\x0a\x22\x5c"
    );
    assert_eq!(
        o["provider_diagnostics"][0]["code"],
        "early-provisional-output"
    );
    let (r, o) = check("provider-minima", false);
    assert_eq!(
        r.unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"\x00\xff\x0a\x22\x5c"
    );
    assert_eq!(o["effective_limits"]["frame_bytes"], 4096);
    assert_eq!(o["effective_limits"]["credit_bytes"], 8192);
}
#[test]
#[ignore = "mutates only explicitly parent-prepared disposable fixture members; run serially"]
fn ad11_each_changed_closure_member_requires_renewal() {
    let registration_bytes = std::fs::read(root().join("identity.registration.json")).unwrap();
    let registration = Registration::from_json(&registration_bytes, &Limits::bounded()).unwrap();
    let descriptor_bytes = std::fs::read(root().join("identity.descriptor.json")).unwrap();
    for kind in [
        regen_build::executable::RuntimeKind::Script,
        regen_build::executable::RuntimeKind::Interpreter,
        regen_build::executable::RuntimeKind::Import,
        regen_build::executable::RuntimeKind::Asset,
    ] {
        let member = registration
            .members
            .iter()
            .find(|m| m.kind == kind && !m.path.ends_with("descriptor.json"))
            .unwrap();
        assert!(std::path::Path::new(&member.path).starts_with(root()));
        let original = std::fs::read(&member.path).unwrap();
        let _restore = Restore::capture([
            PathBuf::from(&member.path),
            root().join("identity.registration.json"),
            root().join("identity.descriptor.json"),
        ]);
        let mut changed = original.clone();
        changed.extend_from_slice(
            if kind == regen_build::executable::RuntimeKind::Interpreter {
                b"\0"
            } else {
                b"\n"
            },
        );
        std::fs::write(&member.path, &changed).unwrap();
        let storage = DescriptorStorage::from_json(&descriptor_bytes, &Limits::bounded()).unwrap();
        storage.with_view(|d| {
            let error = ExecutableProvider::new(
                d,
                &registration_bytes,
                &descriptor_bytes,
                &Limits::bounded(),
            )
            .err()
            .unwrap();
            assert_eq!(error.disposition, Disposition::InvalidInput);
            assert_eq!(error.code, "runtime_changed");
        });
        renew("identity");
        let (accepted, observation) = check("identity", false);
        assert_eq!(
            accepted
                .unwrap()
                .generation
                .get("result")
                .unwrap()
                .read_bytes(16_777_216, &regen_core::NeverCancel)
                .unwrap()
                .as_ref(),
            b"\x00\xff\x0a\x22\x5c"
        );
        assert_eq!(observation["exit_code"], 0);
        assert_eq!(
            observation["registered_manifest_sha256"],
            sha256(&std::fs::read(root().join("identity.registration.json")).unwrap())
        );
        assert_ne!(
            observation["registered_manifest_sha256"],
            sha256(&registration_bytes)
        );
    }
    assert!(check("identity", false).0.is_ok());
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
#[expect(
    unsafe_code,
    reason = "J-TEST: arrange a real inheritable descriptor for the supervised child"
)]
fn regression_inherited_undeclared_descriptor_is_closed() {
    use std::os::fd::{AsRawFd, FromRawFd};
    unsafe extern "C" {
        fn fcntl(fd: i32, command: i32, ...) -> i32;
    }
    let sentinel = root().join("undeclared-sentinel");
    std::fs::write(&sentinel, b"undeclared-private-sentinel").unwrap();
    let file = std::fs::File::open(&sentinel).unwrap();
    // SAFETY: F_DUPFD on a live descriptor creates a deliberately non-CLOEXEC ambient descriptor at >=200.
    let raw = unsafe { fcntl(file.as_raw_fd(), 0, 200) };
    assert!(raw >= 200);
    // SAFETY: F_DUPFD returned a newly owned descriptor.
    let ambient = unsafe { std::fs::File::from_raw_fd(raw) };
    // SAFETY: F_GETFD takes the descriptor now held by ambient and no other argument.
    assert_eq!(unsafe { fcntl(raw, 1) } & 1, 0);
    let (result, observation) = run(
        "inherited-fd",
        raw.to_string().as_bytes(),
        false,
        Limits::bounded(),
        &NeverCancel,
    );
    assert_eq!(
        result
            .unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"closed"
    );
    assert_eq!(observation["exit_code"], 0);
    drop(ambient);
}

#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn regression_configuration_rejection_precedes_launch() {
    for (mode, expected) in [
        ("config-invalid", Disposition::InvalidInput),
        ("config-malformed", Disposition::InvalidInput),
        ("config-unsupported", Disposition::Unsupported),
    ] {
        let (result, observation) = check(mode, false);
        assert_eq!(result.err().unwrap().disposition, expected, "{mode}");
        assert!(
            observation.is_null(),
            "caller admission must precede process launch"
        );
    }
}

#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn regression_provenance_relational_admission() {
    let (result, observation) = check("provenance-valid", false);
    let accepted = result.unwrap();
    assert_eq!(
        accepted
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"\x00\xff\x0a\x22\x5c"
    );
    let report: serde_json::Value = serde_json::from_slice(
        accepted
            .generation
            .get("provenance")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
    )
    .unwrap();
    assert_eq!(report["format"], "regen.provenance/1");
    assert_eq!(report["edges"].as_array().unwrap().len(), 1);
    assert_eq!(observation["exit_code"], 0);
    for (mode, message) in [
        ("provenance-invocation", "provenance invocation binding"),
        ("provenance-operation", "provenance operation binding"),
        ("provenance-artifact", "provenance source artifact"),
        ("provenance-digest", "source span binding/range"),
        ("provenance-range", "source span binding/range"),
        ("provenance-unit", "provenance unit span binding"),
        ("provenance-output-artifact", "provenance output artifact"),
        (
            "provenance-output-digest",
            "provenance output span binding/range",
        ),
        (
            "provenance-output-range",
            "provenance output span binding/range",
        ),
    ] {
        assert_failure(
            check(mode, false),
            Disposition::ProtocolError,
            message,
            true,
        );
    }
    assert_failure(
        check("provenance-unit-universe", false),
        Disposition::Unsupported,
        "only byte-bound source_bytes/1.0.0 units are reconciled",
        true,
    );
}

#[test]
#[ignore = "requires explicit parent fixture preparation and native isolation"]
fn regression_stderr_is_bounded_untrusted_lossy_data() {
    let (result, observation) = check("stderr-diagnostic", false);
    assert_eq!(
        result
            .unwrap()
            .generation
            .get("result")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"\x00\xff\x0a\x22\x5c"
    );
    let stderr = observation["stderr_utf8_lossy"].as_str().unwrap();
    assert!(stderr.contains("fixture-untrusted:\u{fffd}\"\\\n"));
    assert!(observation["stderr_bytes"].as_u64().unwrap() <= Limits::bounded().stderr_bytes);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&serde_json::to_vec(&observation).unwrap(),)
            .unwrap(),
        observation
    );
}

#[test]
#[ignore = "requires explicit disposable fixture root; run serially"]
fn regression_fixture_restores_all_mutations_on_panic() {
    let paths = [
        "identity.registration.json",
        "identity.descriptor.json",
        "fixture-asset.txt",
    ]
    .map(|name| root().join(name));
    let before = Restore::capture(paths.iter().cloned());
    let panic = std::panic::catch_unwind(|| {
        let _restore = Restore::capture(paths.iter().cloned());
        for path in &paths {
            std::fs::write(path, b"deliberate failed-case mutation").unwrap();
        }
        panic!("deliberate fixture failure");
    });
    assert!(panic.is_err());
    for (path, expected) in &before.0 {
        assert_eq!(&std::fs::read(path).unwrap(), expected);
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "executable/streaming.rs"]
mod streaming;
