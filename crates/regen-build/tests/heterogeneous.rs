// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "json")]
use regen_build::{DeclarationStorage, ExecutionIdentity, PackageIdentity, ProviderRegistry};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, Error, InvocationContext, NeverCancel,
    OperationProvider, OutputSink, Result, contracts::*,
};
use serde_json::{Value, json};
use std::{cell::Cell, fs::File};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Valid,
    InvalidRight,
    MissingParser,
    AmbiguousParser,
}
struct Provider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    parse_a: Cell<u32>,
    parse_b: Cell<u32>,
    transforms: Cell<u32>,
}
impl OperationProvider for Provider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        let mut execute = || -> Result<()> {
            if *context.invocation.operation.operation == Operation::Parse {
                let input = context
                    .invocation
                    .inputs
                    .first()
                    .ok_or_else(|| Error::missing("probe input"))?;
                if context.invocation.inputs.len() != 1 {
                    return Err(Error::invalid("probe", "parser cardinality"));
                }
                let mut bytes = [0u8; 64];
                let size = context
                    .reader
                    .read_at(input, 0, &mut bytes)
                    .map_err(|_| Error::invalid("probe", "read"))?;
                let valid = match input.profile.id.0 {
                    "probe-A" => {
                        self.parse_a.set(self.parse_a.get() + 1);
                        matches!(&bytes[..size], b"left" | b"leftright")
                    }
                    "probe-B" => {
                        self.parse_b.set(self.parse_b.get() + 1);
                        &bytes[..size] == b"right"
                    }
                    _ => false,
                };
                if !valid {
                    return Err(Error::invalid(
                        "probe_grammar",
                        "selected exact literal grammar rejected bytes",
                    ));
                }
                return Ok(());
            }
            self.transforms.set(self.transforms.get() + 1);
            let reference = context
                .invocation
                .resources
                .resources
                .iter()
                .find(|r| r.artifact.role.0 == "output-declaration")
                .ok_or_else(|| Error::missing("declaration"))?
                .artifact;
            let mut bytes = vec![0u8; reference.bytes as usize];
            let size = context
                .reader
                .read_at(reference, 0, &mut bytes)
                .map_err(|_| Error::invalid("probe", "declaration read"))?;
            if size != bytes.len() {
                return Err(Error::invalid("probe", "short declaration"));
            }
            let declaration = DeclarationStorage::from_json(&bytes)?;
            let stream = declaration
                .with_view(|d| sink.begin(d))
                .map_err(|_| Error::invalid("probe", "begin"))?;
            for input in context.invocation.inputs {
                let mut bytes = [0u8; 64];
                let size = context
                    .reader
                    .read_at(input, 0, &mut bytes)
                    .map_err(|_| Error::invalid("probe", "input read"))?;
                sink.write(stream, &bytes[..size])
                    .map_err(|_| Error::invalid("probe", "write"))?;
            }
            sink.end(stream)
                .map_err(|_| Error::invalid("probe", "end"))?;
            Ok(())
        };
        match execute() {
            Ok(()) => Disposition::Completed,
            Err(error) => error.disposition,
        }
    }
}
fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes))
}
fn body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}
struct Blobs(Vec<(ArtifactStorage, Vec<u8>)>);
impl Blobs {
    fn add(
        &mut self,
        id: &str,
        role: &str,
        media: &str,
        profile: &BindingStorage,
        bytes: Vec<u8>,
    ) -> Result<Value> {
        let artifact = ArtifactStorage::capture(id, role, media, profile.clone(), &bytes)?;
        let value = serde_json::to_value(&artifact).unwrap();
        self.0.push((artifact, bytes));
        Ok(value)
    }
}
fn resource(id: &str, artifact: Value, kind: &str) -> Value {
    json!({"logical_id":id,"artifact":artifact,"kind":kind,"base":null})
}
fn operation(
    implementation: &Value,
    op: &str,
    profile: &BindingStorage,
    config: &Value,
    schema: &BindingStorage,
) -> Value {
    json!({"implementation":implementation,"operation":op,"profile":profile,"config":{"artifact":config,"schema":schema}})
}
fn run(case: Case) -> Result<(bool, Value)> {
    let limits = Limits::bounded();
    let mut executable = File::open(std::env::current_exe().unwrap()).unwrap();
    let size = executable.metadata().unwrap().len();
    let package =
        PackageIdentity::from_reader(&mut executable, size, limits.stream_bytes, &NeverCancel)?;
    let a = binding("probe-A", b"exact literal left or leftright")?;
    let b = binding("probe-B", b"exact literal right")?;
    let common = binding(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    )?;
    a.with_view(|av|b.with_view(|bv|->Result<(bool, Value)>{
        let ma=MediaProfile{media_type:"application/x-probe",profile:av};let mb=MediaProfile{media_type:"application/x-probe",profile:bv};let media=[&ma,&mb];let output_media=[&ma];let streaming=Bool(true);
        let parse=OperationDescriptor{operation:&Operation::Parse,inputs:&media,outputs:&media,config_schema:av,result_schema:av,determinism:OperationDescriptorDeterminism::PureDeterministic,inverse_relations:&[],limits:&limits,required_capabilities:&[],streaming:&streaming};
        let transform=OperationDescriptor{operation:&Operation::Transform,inputs:&media,outputs:&output_media,config_schema:av,result_schema:av,determinism:OperationDescriptorDeterminism::PureDeterministic,inverse_relations:&[],limits:&limits,required_capabilities:&[],streaming:&streaming};
        let operations=[&parse,&transform];let descriptor=AdapterDescriptor{format:AdapterDescriptorFormat,id:&Id("probe"),version:&Version("1.0.0"),package_sha256:&Digest(package.sha256()),contract_major:AdapterDescriptorContractMajor,minor_min:AdapterDescriptorMinorMin,minor_max:AdapterDescriptorMinorMax,operations:&operations,license_expression:"Apache-2.0",notices:&[],dependencies:&[],targets:&[&Id("compiled-pure")]};
        let descriptor_bytes=regen_build::descriptor_json(&descriptor,limits.control_bytes)?;let runtime=include_bytes!("heterogeneous.rs");
        let identity=ExecutionIdentity{adapter_id:"probe",version:"1.0.0",package:&package,descriptor:&descriptor_bytes,runtime_closure:runtime};
        let implementation=json!({"adapter_id":"probe","version":"1.0.0","package_sha256":package.sha256(),"descriptor_sha256":regen_core::sha256(&descriptor_bytes),"runtime_closure":{"sha256":regen_core::sha256(runtime),"bytes":runtime.len()}});
        let mut blobs=Blobs(Vec::new());let left=blobs.add("left","left","application/x-probe",&a,b"left".to_vec())?;
        let wrong=case==Case::InvalidRight;let right=blobs.add("right","right","application/x-probe",&b,if wrong{b"WRONG"}else{b"right"}.to_vec())?;
        let config=blobs.add("join-config","configuration","application/x-probe",&a,b"join".to_vec())?;
        let parser_config=blobs.add("parse-config","parser-configuration","application/x-probe",&a,b"parse".to_vec())?;
        let mut resources=Vec::new();
        for (id,profile,bytes,media) in [("schema-a",&a,b"exact literal left or leftright".as_slice(),"application/x-probe"),("schema-b",&b,b"exact literal right".as_slice(),"application/x-probe"),("common",&common,regen_core::COMMON_SCHEMA_BYTES,"application/json")]{let value=blobs.add(id,"schema",media,profile,bytes.to_vec())?;resources.push(resource(id,value,"schema"));}
        resources.push(resource("parse-config",parser_config.clone(),"data"));
        let pa=operation(&implementation,"parse",&a,&parser_config,&a);let pb=operation(&implementation,"parse",&b,&parser_config,&a);
        for (id,parser) in [("validator-a",&pa),("validator-b",&pb),("validator-b-duplicate",&pb)]{if (id=="validator-b"&&case==Case::MissingParser)||(id=="validator-b-duplicate"&&case!=Case::AmbiguousParser){continue;}let artifact=blobs.add(id,"format-validator","application/json",&common,body(parser))?;resources.push(resource(id,artifact,"data"));}
        let declaration=json!({"id":"joined","role":"joined","media_type":"application/x-probe","profile":a,"kind":"primary_required","maximum_bytes":64});
        let artifact=blobs.add("declaration","output-declaration","application/json",&common,body(&declaration))?;resources.push(resource("declaration",artifact,"data"));
        let policy=json!({"dimensions":["format_validity"],"equivalence":{"id":a,"object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported","unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved","trivia":"significant","datetime":"typed_components","allowed_losses":[]},"inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":pa,"expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false});
        let policy_bytes=body(&policy);let artifact=blobs.add("policy","evaluation-policy","application/json",&common,policy_bytes.clone())?;resources.push(resource("policy",artifact,"data"));
        let mut plan=json!({"format":"regen.build-plan/1","inputs":[left,right],"nodes":[{"id":"join","kind":"adapter","operation":operation(&implementation,"transform",&a,&config,&a),"inputs":[{"role":"left","artifact_id":"left"},{"role":"right","artifact_id":"right"}],"resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},"outputs":[{"role":"joined","kind":"primary_required","minimum":1,"maximum":1,"media_profiles":[{"media_type":"application/x-probe","profile":a}]}],"depends_on":[]}],"destinations":[{"artifact_id":"joined","relative_path":"joined.bin"}],"limits":limits});
        let provisional=body(&plan);let document=regen_formats::json::Document::parse(&provisional,&limits)?;let closure=regen_build::wire::with_plan(&document,|plan|regen_build::resource_closure_sha256(plan.nodes[0].resources))?;plan["nodes"][0]["resources"]["closure_sha256"]=json!(closure);
        let plan_bytes=body(&plan);let document=regen_formats::json::Document::parse(&plan_bytes,&limits)?;
        let mut reader=BorrowedReader::default();for (artifact,bytes) in &blobs.0{reader.insert(artifact,bytes)?;}
        let provider=Provider{descriptor:&descriptor,parse_a:Cell::new(0),parse_b:Cell::new(0),transforms:Cell::new(0)};let mut registry=ProviderRegistry::default();registry.register(None,&provider,&identity,&limits)?;registry.bind_policy_bytes("join",&policy_bytes,&limits)?;
        let result=regen_build::wire::with_plan(&document,|plan|regen_build::evaluate(plan,"mixed-format-real-consumer",&reader,&registry,&NeverCancel));
        let calls=json!({"parse_a":provider.parse_a.get(),"parse_b":provider.parse_b.get(),"transforms":provider.transforms.get()});
        match result {
            Ok(result) => {
                let actual=result.generation.get("joined").ok_or_else(||Error::missing("joined"))?.read_bytes(64,&NeverCancel)?;
                Ok((actual.as_ref()==b"leftright", json!({"calls":calls,"bytes":actual.as_ref()})))
            }
            Err(error) => Ok((false,json!({"code":error.code,"disposition":format!("{:?}",error.disposition),"calls":calls}))),
        }
    }))
}
#[test]
fn heterogeneous_sources_use_their_explicit_parsers_before_transformation() {
    let (exact, observed) = run(Case::Valid).unwrap();
    assert!(exact);
    assert_eq!(observed["bytes"], json!(b"leftright".as_slice()));
    assert_eq!(
        observed["calls"],
        json!({"parse_a":2,"parse_b":1,"transforms":1})
    );
}
#[test]
fn malformed_secondary_language_never_reaches_the_transform() {
    let (accepted, observed) = run(Case::InvalidRight).unwrap();
    assert!(!accepted);
    assert_eq!(observed["disposition"], "InvalidInput");
    assert_eq!(
        observed["calls"],
        json!({"parse_a":1,"parse_b":1,"transforms":0})
    );
}
#[test]
fn missing_or_ambiguous_secondary_parser_is_not_inferred_from_another_profile() {
    for (case, disposition) in [
        (Case::MissingParser, "DependencyIncomplete"),
        (Case::AmbiguousParser, "InvalidInput"),
    ] {
        let (accepted, observed) = run(case).unwrap();
        assert!(!accepted);
        assert_eq!(observed["disposition"], disposition);
        assert_eq!(
            observed["calls"],
            json!({"parse_a":1,"parse_b":0,"transforms":0})
        );
    }
}
