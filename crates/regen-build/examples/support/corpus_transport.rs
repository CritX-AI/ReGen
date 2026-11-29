// SPDX-License-Identifier: Apache-2.0
use regen_build::{self as build, assurance::*, executable::*, *};
use regen_core::{contracts::*, *};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const PROFILE: &[u8] = b"all finite octet sequences; opaque transport conformance, edition 1\n";
pub const CONFIG: &[u8] =
    b"{\"type\":\"object\",\"properties\":{},\"required\":[],\"additionalProperties\":false}";

pub fn invocation_limits(mut limits: Limits) -> Result<Limits> {
    limits.wall_ms = limits.wall_ms.min(5000);
    limits.cancel_grace_ms = limits.cancel_grace_ms.min(100);
    limits.kill_grace_ms = limits.kill_grace_ms.min(100);
    limits.validate()?;
    Ok(limits)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub activity_id: String,
    pub ledger_activity_id: String,
    pub mode: String,
    pub request_id: String,
    pub registration: ArtifactStorage,
    pub descriptor: ArtifactStorage,
    pub runtime: ArtifactStorage,
    pub observer: ArtifactStorage,
    pub plan: ArtifactStorage,
    pub plan_artifacts: Vec<ArtifactStorage>,
    pub input: ArtifactStorage,
    pub limits: Limits,
}

pub fn bytes(
    reader: &dyn ArtifactReader,
    a: &ArtifactStorage,
    maximum: u64,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if a.len() > maximum {
        return Err(Error::limit("consumer captured bytes"));
    }
    let mut bytes =
        vec![0; usize::try_from(a.len()).map_err(|_| Error::limit("consumer address space"))?];
    let mut offset = 0;
    while offset < bytes.len() {
        if cancel.is_cancelled() {
            return Err(Error::new(
                Disposition::Cancelled,
                "consumer_cancelled",
                "cancelled during capture",
            ));
        }
        let count = a
            .with_view(|a| reader.read_at(a, offset as u64, &mut bytes[offset..]))
            .map_err(|e| Error::invalid("consumer_read", format!("{e:?}")))?;
        if count == 0 {
            return Err(Error::invalid("consumer_read", "short captured artifact"));
        }
        offset += count;
    }
    a.verify(&bytes)?;
    Ok(bytes)
}
fn bounded_json(value: &impl Serialize, maximum: u64) -> Result<Vec<u8>> {
    let mut writer = BoundedBytes::new(maximum);
    serde_json::to_writer(&mut writer, value).map_err(encoding)?;
    Ok(writer.into_bytes())
}

pub struct Observer<'a> {
    pub observer: &'a ArtifactStorage,
    pub package: &'a PackageIdentity,
    pub store: &'a PayloadStore,
    pub limits: &'a Limits,
}
fn capture(
    id: &str,
    role: &str,
    profile: BindingStorage,
    bytes: &[u8],
    store: &PayloadStore,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<NativeEvidence> {
    let metadata = ArtifactStorage::capture(id, role, "application/json", profile, bytes)?;
    let mut reader = BorrowedReader::default();
    reader.insert(&metadata, bytes)?;
    NativeEvidence::capture(
        "transport",
        id,
        metadata.clone(),
        &reader,
        store,
        limits,
        cancel,
    )
}
fn source(e: &NativeEvidence) -> NativeEvidenceRef {
    NativeEvidenceRef {
        stage: e.stage.clone(),
        occurrence: e.occurrence.clone(),
        artifact: e.artifact.metadata.clone(),
    }
}
fn integer(facts: &mut Vec<NativeFact>, e: &NativeEvidence, id: &str, value: u64) {
    facts.push(NativeFact {
        id: id.into(),
        source: source(e),
        value: NativeValue::Integer {
            value: value.into(),
        },
    });
}
fn scalar(facts: &mut Vec<NativeFact>, e: &NativeEvidence, id: &str, value: NativeScalar) {
    facts.push(NativeFact {
        id: id.into(),
        source: source(e),
        value: NativeValue::Scalar { value },
    });
}

impl NativeObserver for Observer<'_> {
    fn observe(
        &self,
        actual: NativeRequest<'_>,
        assurance: Option<&AssuranceAttempt>,
        cancel: &dyn Cancellation,
    ) -> Result<NativeAttempt> {
        if assurance.is_some() {
            return Err(Error::invalid("consumer_request", "native-only observer"));
        }
        let request: Request = serde_json::from_slice(&bytes(
            actual.reader,
            actual.request,
            self.limits.control_bytes,
            cancel,
        )?)
        .map_err(|e| Error::invalid("consumer_request", e.to_string()))?;
        if request.request_id != actual.request_id
            || !request.observer.with_view(|a| self.observer.matches(a))
            || serde_json::to_vec(&request.limits).map_err(encoding)?
                != serde_json::to_vec(&invocation_limits(*self.limits)?).map_err(encoding)?
        {
            return Err(Error::invalid(
                "consumer_request",
                "request/observer/limits rebind",
            ));
        }
        // Only exact admitted subject/input bindings are readable here. Oracles are not exposed.
        let registration = bytes(
            actual.reader,
            &request.registration,
            self.limits.control_bytes,
            cancel,
        )?;
        let descriptor_bytes = bytes(
            actual.reader,
            &request.descriptor,
            self.limits.control_bytes,
            cancel,
        )?;
        let runtime_bytes = bytes(
            actual.reader,
            &request.runtime,
            self.limits.control_bytes,
            cancel,
        )?;
        let input = bytes(
            actual.reader,
            &request.input,
            self.limits
                .input_resource_bytes
                .min(self.limits.memory_bytes / 8),
            cancel,
        )?;
        let descriptor = DescriptorStorage::from_json(&descriptor_bytes, &request.limits)?;
        descriptor.with_view(|descriptor| {
            // Setup/admission failures are observer infrastructure failures, never expected subject results.
            let executable = ExecutableProvider::new(descriptor,&registration,&descriptor_bytes,&request.limits)?;
            let identity = executable.identity();
            if identity.runtime_closure != runtime_bytes { return Err(Error::invalid("consumer_runtime","runtime closure differs from prebound bytes")); }
            let result = with_plan(&executable,&identity,&input,&request.limits,self.package,|plan,metadata,data,reader,registry| {
                request.plan.verify(&bounded_json(plan,self.limits.control_bytes)?)?;
                if metadata.len() != request.plan_artifacts.len() { return Err(Error::invalid("consumer_plan","plan artifact count differs")); }
                for ((metadata,data),bound) in metadata.iter().zip(data).zip(&request.plan_artifacts) {
                    if !bound.with_view(|a|metadata.matches(a)) { return Err(Error::invalid("consumer_plan","plan artifact identity differs")); }
                    if bytes(actual.reader,bound,self.limits.input_resource_bytes.min(self.limits.memory_bytes / 8),cancel)? != *data { return Err(Error::invalid("consumer_plan","plan artifact bytes differ")); }
                }
                build::evaluate(plan,&request.request_id,reader,registry,cancel)
            });
            let result=match result { Err(error) if error.code!="provider_operation" => return Err(error), result => result };
            // Observe the very same provider object immediately after its sole actual evaluation.
            // A prelaunch/no-process failure cannot manufacture a subject failure observation.
            let process = executable.observation();
            let transport = executable.transport_observation();
            let process = match process.as_ref() {
                Some(process) => process,
                None => return match result { Err(error) => Err(error), Ok(_) => Err(Error::invalid("consumer_process","completed evaluation has no process observation")) },
            };
            let profile = super::package::private_profile()?;
            let process_e = capture(&format!("{}-process",request.mode),"native-process-observation",profile.clone(),&bounded_json(process,self.limits.control_bytes)?,self.store,self.limits,cancel)?;
            let mut facts = Vec::new();
            integer(&mut facts,&process_e,"input-bytes-sent",process.input_bytes_sent);
            scalar(&mut facts,&process_e,"root-reaped",NativeScalar::Boolean(process.root_reaped));
            scalar(&mut facts,&process_e,"stdout-eof",NativeScalar::Boolean(process.stdout_eof));
            if let Some(code)=process.exit_code {
                facts.push(NativeFact {id:"exit-code".into(),source:source(&process_e),value:NativeValue::Integer {value:i64::from(code).into()}});
            }
            scalar(&mut facts,&process_e,"host-failure-recorded",NativeScalar::Boolean(process.failure_code.is_some()));
            scalar(&mut facts,&process_e,"registered-manifest-sha256",NativeScalar::Text(process.registered_manifest_sha256.clone()));
            if let Some(hash) = &process.invocation_sha256 { scalar(&mut facts,&process_e,"process-invocation-sha256",NativeScalar::Text(hash.clone())); }
            scalar(&mut facts,&process_e,"invocation-written",NativeScalar::Boolean(process.invocation_sha256.is_some()));
            let registered=Registration::from_json(&registration,&request.limits)?;
            let opened_join=registered.members.len()==process.opened_members.len() && registered.members.iter().zip(&process.opened_members).all(|(a,b)|a.path==b.path && a.kind==b.kind && a.bytes==b.bytes && a.sha256==b.sha256);
            scalar(&mut facts,&process_e,"opened-members-join-registration",NativeScalar::Boolean(opened_join));
            let mut evidence = vec![process_e];
            if let Some(t) = transport.as_ref() {
                let e = capture(&format!("{}-transport",request.mode),"native-transport-observation",BindingStorage::new("urn:regen:host:transport-observation:1","1.0.0",sha256(TRANSPORT_OBSERVATION_SCHEMA_BYTES))?,&bounded_json(t,self.limits.control_bytes)?,self.store,self.limits,cancel)?;
                scalar(&mut facts,&e,"rejection-present",NativeScalar::Boolean(t.rejection.is_some()));
                scalar(&mut facts,&e,"transport-registration-joins-process",NativeScalar::Boolean(t.registered_manifest_sha256 == process.registered_manifest_sha256));
                scalar(&mut facts,&e,"transport-registration-joins-request",NativeScalar::Boolean(t.registered_manifest_sha256 == request.registration.digest()));
                scalar(&mut facts,&e,"transport-descriptor-joins-request",NativeScalar::Boolean(t.descriptor_sha256 == request.descriptor.digest()));
                scalar(&mut facts,&e,"transport-request-joins-request",NativeScalar::Boolean(t.request_id.as_deref() == Some(actual.request_id)));
                scalar(&mut facts,&e,"transport-invocation-joins-process",NativeScalar::Boolean(t.invocation_sha256 == process.invocation_sha256));
                let registered_executable=registered.members.iter().find(|m|m.path==registered.executable);
                let opened_executable=process.opened_members.iter().find(|m|m.path==registered.executable);
                scalar(&mut facts,&e,"transport-executable-joins-registration",NativeScalar::Boolean(registered_executable.is_some_and(|m|m.sha256==t.opened_executable_sha256)));
                scalar(&mut facts,&e,"transport-executable-joins-opened",NativeScalar::Boolean(opened_executable.is_some_and(|m|m.sha256==t.opened_executable_sha256)));
                if let Some(hash) = &t.invocation_sha256 { scalar(&mut facts,&e,"transport-invocation-sha256",NativeScalar::Text(hash.clone())); }
                integer(&mut facts,&e,"effective-frame-bytes",t.effective_limits.frame_bytes);
                integer(&mut facts,&e,"effective-credit-bytes",t.effective_limits.credit_bytes);
                if let Some(r) = &t.rejection {
                    integer(&mut facts,&e,"prefix-kind",u64::from(r.kind));
                    integer(&mut facts,&e,"frames-at-rejection",r.frames_at_rejection);
                    scalar(&mut facts,&e,"rejection-stage",NativeScalar::Text(enum_text(r.stage)?));
                    scalar(&mut facts,&e,"rejection-check",NativeScalar::Text(enum_text(r.check)?));
                    scalar(&mut facts,&e,"metadata-capacity-unchanged",NativeScalar::Boolean(r.metadata_capacity_before == r.metadata_capacity_at_rejection));
                    integer(&mut facts,&e,"metadata-length",r.metadata_length);
                    integer(&mut facts,&e,"payload-length",r.payload_length);
                    integer(&mut facts,&e,"metadata-capacity-before",r.metadata_capacity_before);
                    integer(&mut facts,&e,"metadata-capacity-at-rejection",r.metadata_capacity_at_rejection);
                    integer(&mut facts,&e,"metadata-bytes-consumed",r.metadata_bytes_consumed);
                    scalar(&mut facts,&e,"metadata-completely-consumed",NativeScalar::Boolean(r.metadata_bytes_consumed==r.metadata_length));
                    integer(&mut facts,&e,"payload-bytes-consumed",r.payload_bytes_consumed);
                    integer(&mut facts,&e,"output-bytes-at-rejection",r.output_bytes_at_rejection);
                    for (id,value) in [("offset",r.offset),("expected-offset",r.expected_offset),("available-credit",r.available_credit),("checked-end",r.checked_end),("stream-id",r.stream_id),("declaration-maximum-bytes",r.declaration_maximum_bytes)] {
                        if let Some(value) = value { integer(&mut facts,&e,id,value); }
                    }
                }
                evidence.push(e);
            }
            let runtime = NativeEvidence::capture("transport","runtime",request.runtime.clone(),actual.reader,self.store,self.limits,cancel)?;
            evidence.push(runtime);
            let (disposition,phase) = match result {
                Ok(evaluation) => {
                    let e = capture(&format!("{}-result",request.mode),"native-evaluation-report",profile.clone(),&evaluation.report_json()?,self.store,self.limits,cancel)?;
                    integer(&mut facts,&e,"accepted-output-count",evaluation.generation.outputs().len() as u64);
                    struct OutputReader<'a>(&'a AcceptedArtifact);
                    impl ArtifactReader for OutputReader<'_> {
                        fn read_at(&self, a: &ArtifactRef<'_>, offset: u64, buffer: &mut [u8]) -> std::result::Result<usize,ReadError> {
                            if !self.0.metadata.matches(a) { return Err(ReadError::UnknownHandle); }
                            self.0.read_at(offset,buffer)
                        }
                    }
                    for output in evaluation.generation.outputs() {
                        let captured = NativeEvidence::capture("output",output.metadata.id(),output.metadata.clone(),&OutputReader(output),self.store,self.limits,cancel)?;
                        facts.push(NativeFact {id:"raw-output".into(),source:source(&captured),value:NativeValue::Bytes {artifact:output.metadata.clone()}});
                        evidence.push(captured);
                    }
                    evidence.push(e);
                    (Disposition::Completed,None)
                },
                Err(error) => {
                    // Preserve the actual subject disposition, separately from expectation matching.
                    let e = capture(&format!("{}-failure",request.mode),"native-subject-error",profile,&bounded_json(&json!({"disposition":error.disposition,"phase":error.phase,"code":error.code,"message":error.message,"node":"forward","basis":"the sole registered forward process was actually observed; original transport error is retained in process.failure_code/failure_message"}),self.limits.control_bytes)?,self.store,self.limits,cancel)?;
                    integer(&mut facts,&e,"accepted-output-count",0);
                    evidence.push(e);
                    (error.disposition,Some(error.phase))
                },
            };
            Ok(NativeAttempt {request:actual.request.clone(),request_id:actual.request_id.into(),observer:self.observer.clone(),subjects:actual.subjects.to_vec(),runtime:request.runtime,disposition:Some(disposition),phase,facts,evidence})
        })
    }
}
fn encoding(e: serde_json::Error) -> Error {
    Error::invalid("consumer_json", e.to_string())
}
fn enum_text(value: impl Serialize) -> Result<String> {
    serde_json::to_value(value)
        .map_err(encoding)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::invalid("consumer_enum", "expected serialized enum string"))
}

// The selected profile admits every finite byte sequence. This parser deliberately
// has no JSON/UTF-8 guess, repair, semantic comparison, or independent-custody claim.
struct OpaqueParser<'a>(&'a AdapterDescriptor<'a>);
impl OperationProvider for OpaqueParser<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.0
    }
    fn invoke(&self, context: &InvocationContext<'_>, _: &mut dyn OutputSink) -> Disposition {
        if context.cancellation.is_cancelled() {
            Disposition::Cancelled
        } else {
            Disposition::Completed
        }
    }
}
fn implementation<T>(
    identity: &ExecutionIdentity<'_>,
    use_identity: impl FnOnce(&Implementation<'_>) -> T,
) -> T {
    let id = Id(identity.adapter_id);
    let version = Version(identity.version);
    let package = Digest(identity.package.sha256());
    let descriptor = sha256(identity.descriptor);
    let descriptor = Digest(&descriptor);
    let runtime = sha256(identity.runtime_closure);
    let runtime = Digest(&runtime);
    let closure = ByteBinding {
        sha256: &runtime,
        bytes: identity.runtime_closure.len() as u64,
    };
    use_identity(&Implementation {
        adapter_id: &id,
        version: &version,
        package_sha256: &package,
        descriptor_sha256: &descriptor,
        runtime_closure: &closure,
    })
}
pub fn with_plan<T>(
    executable: &ExecutableProvider<'_>,
    identity: &ExecutionIdentity<'_>,
    input: &[u8],
    limits: &Limits,
    parser_package: &PackageIdentity,
    use_plan: impl FnOnce(
        &BuildPlan<'_>,
        &[ArtifactStorage],
        &[Vec<u8>],
        &dyn ArtifactReader,
        &ProviderRegistry<'_>,
    ) -> Result<T>,
) -> Result<T> {
    let profile = BindingStorage::new("opaque-conformance", "1.0.0", sha256(PROFILE))?;
    let config = BindingStorage::new("urn:regen:fixture:config:1", "1.0.0", sha256(CONFIG))?;
    let common = super::package::common_profile()?;
    profile.with_view(|p| config.with_view(|c| {
        let media=MediaProfile {media_type:"application/octet-stream",profile:p}; let media_refs=[&media]; let streaming=Bool(false);
        let parse=OperationDescriptor {operation:&Operation::Parse,inputs:&media_refs,outputs:&media_refs,config_schema:c,result_schema:c,determinism:OperationDescriptorDeterminism::PureDeterministic,inverse_relations:&[],limits,required_capabilities:&[],streaming:&streaming};
        let parser_id=Id("corpus-opaque-parser"); let version=Version("1.0.0"); let package=Digest(parser_package.sha256()); let target=Id("compiled-pure"); let operations=[&parse]; let targets=[&target];
        let descriptor=AdapterDescriptor {format:AdapterDescriptorFormat,id:&parser_id,version:&version,package_sha256:&package,contract_major:AdapterDescriptorContractMajor,minor_min:AdapterDescriptorMinorMin,minor_max:AdapterDescriptorMinorMax,operations:&operations,license_expression:"Apache-2.0",notices:&[],dependencies:&[],targets:&targets};
        let descriptor_bytes=descriptor_json(&descriptor,limits.control_bytes)?;
        let parser_identity=ExecutionIdentity {adapter_id:"corpus-opaque-parser",version:"1.0.0",package:parser_package,descriptor:&descriptor_bytes,runtime_closure:b"same consumer binary; opaque finite-octet grammar only; no independent parser custody"};
        implementation(identity,|imp| implementation(&parser_identity,|parser_imp| {
            let parser_config=ArtifactStorage::capture("parser-config","parser-configuration","application/json",config.clone(),b"{}")?;
            parser_config.with_view(|parser_config| {
                let parser_document=BoundDocument {artifact:parser_config,schema:c};
                let extractor=OperationBinding {implementation:parser_imp,operation:&Operation::Parse,profile:p,config:&parser_document};
                let equivalence=EquivalencePolicy {id:p,object_order:EquivalencePolicyObjectOrder::Significant,number:EquivalencePolicyNumber::ExactSpelling,negative_zero:EquivalencePolicyNegativeZero::Distinct,nan:EquivalencePolicyNan::Unsupported,unicode:EquivalencePolicyUnicode,absence:EquivalencePolicyAbsence,record_order:EquivalencePolicyRecordOrder,multiplicity:EquivalencePolicyMultiplicity,trivia:EquivalencePolicyTrivia::Significant,datetime:EquivalencePolicyDatetime::TypedComponents,allowed_losses:&[]};
                let dimensions=[&Dimension::FormatValidity]; let disclosure=Bool(false);
                let policy=EvaluationPolicy {dimensions:&dimensions,equivalence:&equivalence,inverse_mode:&InverseMode::PrimaryOutputOnly,inverse:None,comparator:None,extractor:&extractor,expected_relation:None,isolation:EvaluationPolicyIsolation::ConfinedProcess,payload_disclosure_required:&disclosure};
                let declaration=DeclarationStorage::new("result","primary","application/octet-stream",profile.clone(),1024)?;
                let data=vec![input.to_vec(),b"{}".to_vec(),b"{}".to_vec(),CONFIG.to_vec(),PROFILE.to_vec(),regen_core::COMMON_SCHEMA_BYTES.to_vec(),serde_json::to_vec(&declaration).map_err(encoding)?,policy_json(&policy,limits.control_bytes)?,operation_json(&extractor,limits.control_bytes)?];
                let mut metadata=Vec::new();
                for (i,bytes) in data.iter().enumerate() {
                    let (id,role,media,binding)=match i {
                        0=>("input","input","application/octet-stream",profile.clone()),1=>("config","configuration","application/json",config.clone()),2=>("parser-config","parser-configuration","application/json",config.clone()),3=>("config-schema","schema","application/json",config.clone()),4=>("opaque-schema","schema","text/plain",profile.clone()),5=>("common","schema","application/json",common.clone()),6=>("declaration","output-declaration","application/json",common.clone()),7=>("policy","evaluation-policy","application/json",common.clone()),_=>("validator","format-validator","application/json",common.clone())};
                    metadata.push(ArtifactStorage::capture(id,role,media,binding,bytes)?);
                }
                with_artifact_views(&metadata.iter().collect::<Vec<_>>(),|artifacts| {
                    let paths:Vec<_>=(1..artifacts.len()).map(|i|format!("resource-{i}")).collect(); let logical:Vec<_>=paths.iter().map(|p|Path(p)).collect();
                    let resource_values:Vec<_>=artifacts.iter().enumerate().skip(1).map(|(i,a)|Resource {logical_id:&logical[i-1],artifact:a,kind:if (3..=5).contains(&i) {ResourceKind::Schema} else {ResourceKind::Data},base:None}).collect();
                    let resource_refs:Vec<_>=resource_values.iter().collect(); let zero=Digest("0000000000000000000000000000000000000000000000000000000000000000");
                    let closure=resource_closure_sha256(&ResourceSet {format:ResourceSetFormat,resolution:ResourceSetResolution,resources:&resource_refs,closure_sha256:&zero})?;
                    let closure=Digest(&closure); let resources=ResourceSet {format:ResourceSetFormat,resolution:ResourceSetResolution,resources:&resource_refs,closure_sha256:&closure};
                    let document=BoundDocument {artifact:&artifacts[1],schema:c}; let operation=OperationBinding {implementation:imp,operation:&Operation::Transform,profile:p,config:&document};
                    let role=Id("primary"); let expected=ExpectedOutput {role:&role,kind:ExpectedOutputKind::PrimaryRequired,minimum:1,maximum:1,media_profiles:&media_refs}; let expected_refs=[&expected];
                    let node_id=Id("forward"); let input_id=Id("input"); let input_role=Id("input"); let port=ArtifactPort {artifact_id:&input_id,role:&input_role}; let ports=[&port];
                    let node=BuildNode {id:&node_id,kind:BuildNodeKind::Adapter,operation:&operation,inputs:&ports,resources:&resources,outputs:&expected_refs,depends_on:&[]}; let nodes=[&node]; let inputs=[&artifacts[0]];
                    let out_id=Id("result"); let path=Path("result.bin"); let destination=InstallDestination {artifact_id:&out_id,relative_path:&path}; let destinations=[&destination];
                    let plan=BuildPlan {format:BuildPlanFormat,inputs:&inputs,nodes:&nodes,destinations:&destinations,limits};
                    let parser=OpaqueParser(&descriptor); let mut registry=ProviderRegistry::default();
                    registry.register(None,&parser,&parser_identity,limits)?;
                    registry.register_executable(None,executable,identity,limits)?;
                    registry.bind_node("forward",&policy,limits)?;
                    let mut reader=BorrowedReader::default(); for (a,b) in metadata.iter().zip(&data) {reader.insert(a,b)?;}
                    use_plan(&plan,&metadata,&data,&reader,&registry)
                })
            })
        }))
    }))
}
