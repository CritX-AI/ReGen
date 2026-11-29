// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "json")]
//! Actual first-party F/extractors/C through ordinary registry admission.
use regen_build::{self as build, assurance};
use regen_core::{contracts::*, *};
use regen_formats::{
    Profile,
    provider::{self, FormatProvider},
};
use serde_json::{Value, json};

#[test]
fn first_party_normalization_requires_exact_independent_per_loss_rows() {
    for checked_report in [false, true] {
        normalization(b" false \r\n", checked_report, false).unwrap();
    }
}
#[test]
fn escaped_nul_key_remains_data_through_full_assurance() {
    normalization(b" {\"\\u0000\":false} \r\n", true, false).unwrap();
}
#[test]
fn unchanged_output_units_bind_the_actual_independent_inventory() {
    for source in [
        b"false".as_slice(),
        br#"{"repeat":[1,1],"text":"a\u0000b"}"#.as_slice(),
    ] {
        normalization(source, true, true).unwrap();
    }
}
fn normalization(source: &[u8], checked_report: bool, exact: bool) -> Result<()> {
    let limits = Limits::bounded();
    let package = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let binding = |id: &str, bytes: &[u8]| BindingStorage::new(id, "1.0.0", sha256(bytes)).unwrap();
    let common = binding(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    );
    let config = binding(
        "urn:regen:formats:config:1",
        regen_formats::CONFIG_SCHEMA_BYTES,
    );
    let results = binding(
        "urn:regen:formats:results:1",
        regen_formats::RESULT_SCHEMA_BYTES,
    );
    let conversion = binding(
        "urn:regen:formats:conversion:1",
        regen_formats::CONVERSION_SCHEMA_BYTES,
    );
    let loss = binding("urn:regen:formats:loss:1", regen_formats::LOSS_SCHEMA_BYTES);
    let profile = binding(Profile::Json.id(), regen_core::PROFILES_BYTES);
    let observed_package = build::PackageIdentity::from_bytes(
        &package,
        limits.stream_bytes,
        &regen_core::NeverCancel,
    )?;
    config.with_view(|config_view|results.with_view(|results_view|provider::with_descriptor(Profile::Json,observed_package.sha256(),config_view,results_view,&[],&[],|descriptor|->Result<()> {
        let descriptor_bytes=build::descriptor_json(descriptor,limits.control_bytes)?;
        let runtime=b"first-party policy consumer fixture; trusted-in-process, not native qualification";
        let identity=build::ExecutionIdentity{adapter_id:descriptor.id.0,version:descriptor.version.0,package:&observed_package,descriptor:&descriptor_bytes,runtime_closure:runtime};
        let provider=FormatProvider::new(descriptor,Profile::Json)?;
        let mut registry=build::ProviderRegistry::default();registry.register(None,&provider,&identity,&limits)?;
        let implementation=json!({"adapter_id":identity.adapter_id,"version":identity.version,"package_sha256":sha256(&package),"descriptor_sha256":sha256(&descriptor_bytes),"runtime_closure":{"sha256":sha256(runtime),"bytes":runtime.len()}});
        let original=ArtifactStorage::capture("original","source","application/json",profile.clone(),source)?;
        let mut blobs=vec![(original.clone(),source.to_vec())];
        let mut add=|id:&str,role:&str,profile:&BindingStorage,bytes:Vec<u8>|->Result<Value>{let artifact=ArtifactStorage::capture(id,role,"application/json",profile.clone(),&bytes)?;let value=serde_json::to_value(&artifact).unwrap();blobs.push((artifact,bytes));Ok(value)};
        let mut schemas=Vec::new();
        for (id,binding,bytes) in [("common-schema",&common,regen_core::COMMON_SCHEMA_BYTES),("config-schema",&config,regen_formats::CONFIG_SCHEMA_BYTES),("results-schema",&results,regen_formats::RESULT_SCHEMA_BYTES),("conversion-schema",&conversion,regen_formats::CONVERSION_SCHEMA_BYTES),("loss-schema",&loss,regen_formats::LOSS_SCHEMA_BYTES),("profiles",&profile,regen_core::PROFILES_BYTES)] {schemas.push(add(id,"schema",binding,bytes.to_vec())?);}
        let loss_artifact=add("normalization-loss","loss-policy",&loss,br#"{"format":"regen.format-loss/1","normalization":"syntax-and-trivia","aliases":"expand","references":"inline"}"#.to_vec())?;
        let conversion_artifact=add("same-profile","conversion-policy",&conversion,br#"{"format":"regen.format-conversion/1","mode":"same-profile"}"#.to_vec())?;
        let forward_config=add("serialize-config","config",&config,serde_json::to_vec(&json!({"format":"regen.serialize-config/1","profile":profile,"unsupported":"reject","conversion_policy":{"artifact":conversion_artifact,"schema":conversion},"loss_policy":{"artifact":loss_artifact,"schema":loss},"final_newline":false})).unwrap())?;
        let extraction=add("extract-config","config",&config,serde_json::to_vec(&json!({"format":"regen.extract-config/1","profile":profile,"universes":["source_bytes","lexical_trivia","syntax","typed_values"],"include_unexecuted_branches":true,"malformed_intervals":"retain_unknown"})).unwrap())?;
        let parse=add("parse-config","config",&config,serde_json::to_vec(&json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"})).unwrap())?;
        let equivalence=json!({"id":{"id":"exact-json-values","version":"1.0.0","sha256":sha256(b"independent exact JSON fixture policy")},"object_order":"significant","number":"exact_value","negative_zero":"distinct","nan":"kind_equal","unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved","trivia":"ignored","datetime":"typed_components","allowed_losses":["normalization-loss"]});
        let compare=add("compare-config","config",&config,serde_json::to_vec(&json!({"format":"regen.compare-config/1","policy":equivalence,"expected_relation":null})).unwrap())?;
        let operation=|kind:&str,artifact:&Value|json!({"implementation":implementation,"operation":kind,"profile":profile,"config":{"artifact":artifact,"schema":config}});
        let forward=operation("serialize",&forward_config);let extractor=operation("index",&extraction);let comparator=operation("compare",&compare);
        let validator=add("validator","format-validator",&common,serde_json::to_vec(&operation("parse",&parse)).unwrap())?;
        let policy=json!({"dimensions":["format_validity","structural_reconciliation","structural_preservation"],"equivalence":equivalence,"inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":extractor,"expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":true});
        let policy_bytes=serde_json::to_vec(&policy).unwrap();let policy=add("policy","evaluation-policy",&common,policy_bytes.clone())?;
        let platform=add("platform","platform",&common,serde_json::to_vec(&json!({"os":"linux","architecture":"x86_64","target":"test-only-local","toolchain":{"id":"rustc","version":"1.99.1","sha256":sha256(b"declared-test-toolchain")},"runtime_closure":{"sha256":sha256(runtime),"bytes":runtime.len()},"environment_sha256":sha256(b"explicit-test-environment"),"isolation":{"requested":"trusted_in_process","actual":"input_isolation_not_enforced","controls":[],"ambient_capabilities":[],"limitations":["finite in-process fixture"]}})).unwrap())?;
        let resource=|artifact:Value,kind:&str|json!({"logical_id":format!("{}.json",artifact["id"].as_str().unwrap()),"kind":kind,"artifact":artifact,"base":null});
        let mut mappings=vec!["comparison","checked-mappings"];if checked_report{mappings.push("checked-policy-dispositions");}
        let stages=[("forward",&forward,vec![("original","source")],vec!["primary","output-inventory","dispositions","provenance"]),("extractor",&extractor,vec![("original","source")],vec!["source-units"]),("output-extractor",&extractor,vec![("primary","primary")],vec!["source-units"]),("mapping-comparator",&comparator,vec![("original","mapping-original"),("primary","mapping-output"),("mapping-source-units-0","mapping-source-units"),("mapping-output-units-0","mapping-output-units"),("mapping-dispositions","mapping-dispositions"),("mapping-provenance","mapping-provenance"),("mapping-manifest","mapping-manifest")],mappings)];
        let mut nodes=Vec::new();
        for (stage,operation,inputs,roles) in stages {
            let mut resources:Vec<_>=schemas.iter().cloned().map(|a|resource(a,"schema")).collect();
            resources.extend([resource(loss_artifact.clone(),"data"),resource(conversion_artifact.clone(),"data")]);
            if stage=="mapping-comparator"{resources.push(json!({"logical_id":"mapping-forward-config","kind":"data","artifact":forward_config,"base":null}));}
            let mut outputs=Vec::new();
            for role in roles {
                let primary=role=="primary";let declaration=json!({"id":if primary{"primary".into()}else{format!("{stage}-{role}")},"role":role,"media_type":"application/json","profile":if primary{serde_json::to_value(&profile).unwrap()}else{serde_json::to_value(&results).unwrap()},"kind":if primary{"primary_required"}else{"report"},"maximum_bytes":if primary{65536}else{limits.report_bytes}});
                let artifact=add(&format!("decl-{stage}-{role}"),"output-declaration",&common,serde_json::to_vec(&declaration).unwrap())?;resources.push(resource(artifact,"data"));
                outputs.push(json!({"role":role,"minimum":1,"maximum":1,"media_profiles":[{"media_type":"application/json","profile":declaration["profile"]}],"kind":declaration["kind"]}));
            }
            if stage=="forward"{resources.extend([resource(policy.clone(),"data"),resource(platform.clone(),"data"),resource(parse.clone(),"data"),resource(validator.clone(),"data")]);}
            nodes.push(json!({"id":stage,"kind":"adapter","operation":operation,"inputs":inputs.iter().map(|(id,role)|json!({"artifact_id":id,"role":role})).collect::<Vec<_>>(),"resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},"outputs":outputs,"depends_on":[]}));
        }
        drop(add);registry.bind_policy_bytes("forward",&policy_bytes,&limits)?;
        let mut plan=json!({"format":"regen.build-plan/1","inputs":[original],"nodes":nodes,"destinations":[],"limits":limits});
        let provisional=serde_json::to_vec(&plan).unwrap();let doc=regen_formats::json::Document::parse(&provisional,&limits)?;
        build::wire::with_plan(&doc,|view|{for (index,node) in view.nodes.iter().enumerate(){plan["nodes"][index]["resources"]["closure_sha256"]=json!(build::resource_closure_sha256(node.resources)?);}Ok(())})?;
        let bytes=serde_json::to_vec(&plan).unwrap();let doc=regen_formats::json::Document::parse(&bytes,&limits)?;
        let mut reader=BorrowedReader::default();for (artifact,bytes) in &blobs{reader.insert(artifact,bytes)?;}
        let evaluation=build::wire::with_plan(&doc,|plan|assurance::evaluate_bound(plan,&bytes,"first-party-normalization",&reader,&registry,&NeverCancel))?;
        let bytes=evaluation.coverage.iter().find(|c|c.universe==Universe::SourceBytes).unwrap();
        if exact {
            assert!(bytes.full_preservation);
            assert!(evaluation.measurements.iter().filter(|m|m.universe==Universe::SourceBytes).all(|m|m.preserved==m.total));
        } else {
            assert_eq!(bytes.policy_authorization,if checked_report{Verdict::Pass}else{Verdict::Unknown});assert_eq!(bytes.complete_for_policy,checked_report);assert!(!bytes.full_preservation);
            assert!(evaluation.measurements.iter().filter(|m|m.universe==Universe::SourceBytes).all(|m|m.preserved<m.total));
            if checked_report{assert!(evaluation.evidence.iter().any(|a|a.metadata.role()=="checked-policy-dispositions"));}
        }
        Ok(())
    })?))
}
