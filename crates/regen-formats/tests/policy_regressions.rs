// SPDX-License-Identifier: Apache-2.0
//! Original ordinary-provider checks. This is not a native build-plan admission
//! fixture: Main separately exercises the schema-admitted host integration.
#![cfg(feature = "json")]
mod common;
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, InvocationContext, NeverCancel,
    OperationProvider, OutputSink, SinkError, StreamHandle, contracts::*, sha256,
    with_artifact_views,
};
use regen_formats::{
    Profile,
    provider::{FormatProvider, with_descriptor},
    source_units,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
struct Reports {
    streams: Vec<(String, Vec<u8>)>,
    complete: BTreeMap<String, Vec<u8>>,
    diagnostics: Vec<String>,
}
impl OutputSink for Reports {
    fn begin(&mut self, declaration: &OutputDeclaration<'_>) -> Result<StreamHandle, SinkError> {
        let handle = StreamHandle(self.streams.len() as u32);
        self.streams
            .push((declaration.role.0.to_owned(), Vec::new()));
        Ok(handle)
    }
    fn write(&mut self, stream: StreamHandle, bytes: &[u8]) -> Result<(), SinkError> {
        self.streams[stream.0 as usize].1.extend_from_slice(bytes);
        Ok(())
    }
    fn end(&mut self, stream: StreamHandle) -> Result<(), SinkError> {
        let (role, bytes) = &self.streams[stream.0 as usize];
        assert!(self.complete.insert(role.clone(), bytes.clone()).is_none());
        Ok(())
    }
    fn diagnostic(&mut self, diagnostic: &Diagnostic<'_>) -> Result<(), SinkError> {
        self.diagnostics.push(diagnostic.code.0.to_owned());
        Ok(())
    }
}
#[derive(Clone, Copy)]
enum Mutation {
    None,
    TypedExcluded,
    Consumed,
    ForeignPolicy,
    PrecisionLoss,
    CompactOwner,
    CompactVersion,
    CompactOccurrence,
    CompactReference,
    CompactSpan,
}

fn run(mutation: Mutation, compact: bool) -> (Disposition, Reports, Value) {
    let limits = Limits::bounded();
    let profile = BindingStorage::new(
        Profile::Json.id(),
        "1.0.0",
        sha256(regen_core::PROFILES_BYTES),
    )
    .unwrap();
    let binding = |id, bytes: &[u8]| BindingStorage::new(id, "1.0.0", sha256(bytes)).unwrap();
    let config_schema = binding(
        "urn:regen:formats:config:1",
        regen_formats::CONFIG_SCHEMA_BYTES,
    );
    let result_schema = binding(
        "urn:regen:formats:results:1",
        regen_formats::RESULT_SCHEMA_BYTES,
    );
    let conversion_schema = binding(
        "urn:regen:formats:conversion:1",
        regen_formats::CONVERSION_SCHEMA_BYTES,
    );
    let loss_schema = binding("urn:regen:formats:loss:1", regen_formats::LOSS_SCHEMA_BYTES);
    let original = if matches!(mutation, Mutation::PrecisionLoss) {
        b"9007199254740993 \n".as_slice()
    } else {
        b"false \n"
    };
    let output = if matches!(mutation, Mutation::PrecisionLoss) {
        b"9007199254740992".as_slice()
    } else {
        b"false"
    };
    let capture = |id: &str, role: &str, profile: BindingStorage, bytes: &[u8]| {
        ArtifactStorage::capture(id, role, "application/json", profile, bytes).unwrap()
    };
    let original_meta = capture("original", "mapping-original", profile.clone(), original);
    let output_meta = capture("output", "mapping-output", profile.clone(), output);
    let units = |bytes, owner| {
        let mut units = Vec::new();
        source_units(Profile::Json, bytes, owner, &limits, &NeverCancel, |unit| {
            units.push(serde_json::to_value(unit).unwrap());
            Ok(())
        })
        .unwrap();
        units
    };
    let original_units = units(original, "original");
    let output_units = units(output, "output");
    let conversion = br#"{"format":"regen.format-conversion/1","mode":"same-profile"}"#;
    let loss = br#"{"format":"regen.format-loss/1","normalization":"syntax-and-trivia","aliases":"expand","references":"inline"}"#;
    let conversion_meta = capture(
        "conversion",
        "policy",
        conversion_schema.clone(),
        conversion,
    );
    let loss_meta = capture("normalization-loss", "policy", loss_schema.clone(), loss);
    let loss_binding = binding("normalization-loss", loss);
    let f_config = serde_json::to_vec(&json!({
        "format":"regen.serialize-config/1", "profile":profile, "unsupported":"reject",
        "conversion_policy":{"artifact":conversion_meta,"schema":conversion_schema},
        "loss_policy":{"artifact":loss_meta,"schema":loss_schema}, "final_newline":false
    }))
    .unwrap();
    let f_config_meta = capture("forward-config", "config", config_schema.clone(), &f_config);
    let package = include_bytes!("policy_regressions.rs");
    let package_digest = sha256(package);
    let mut policy = common::policy();
    let allowed = [&Id("normalization-loss")];
    policy.allowed_losses = &allowed;
    if matches!(mutation, Mutation::PrecisionLoss) {
        policy.number = EquivalencePolicyNumber::IeeeBits;
    }
    let c_config = serde_json::to_vec(
        &json!({"format":"regen.compare-config/1","policy":policy,"expected_relation":null}),
    )
    .unwrap();
    let c_config_meta = capture("compare-config", "config", config_schema.clone(), &c_config);
    config_schema.with_view(|config_schema_view| result_schema.with_view(|result_schema_view| {
        with_descriptor(Profile::Json, &package_digest, config_schema_view, result_schema_view, &[], &[], |descriptor| {
            let descriptor_bytes = serde_json::to_vec(descriptor).unwrap();
            let descriptor_digest = sha256(&descriptor_bytes);
            let implementation = Implementation {
                adapter_id: descriptor.id, version: descriptor.version, package_sha256: descriptor.package_sha256,
                descriptor_sha256: &Digest(&descriptor_digest),
                runtime_closure: &ByteBinding {sha256:&Digest(&package_digest),bytes:package.len() as u64},
            };
            let forward = f_config_meta.with_view(|config| profile.with_view(|profile| serde_json::to_value(OperationBinding {
                implementation:&implementation, operation:&Operation::Serialize, profile,
                config:&BoundDocument {artifact:config,schema:config_schema_view},
            }).unwrap()));
            let mut records = Vec::new();
            let mut edges = Vec::new();
            let typed_outputs: Vec<_> = output_units.iter().filter(|unit| unit["universe"] == "typed_values").collect();
            let mut typed_at = 0;
            for unit in &original_units {
                let typed = unit["universe"] == "typed_values";
                let targets = if typed { let target = typed_outputs[typed_at]; typed_at += 1; vec![target.clone()] } else { Vec::new() };
                let record = json!({"unit":unit,"disposition":if typed {"mapped"} else {"excluded"},
                    "outputs":targets,"policy":if typed {Value::Null} else {serde_json::to_value(&loss_binding).unwrap()},"reason":"original fixture normalization occurrence"});
                if typed {
                    let location = |id, digest: &str, length, unit: &Value| json!({"kind":"known",
                        "selector":{"span":{"artifact_id":id,"sha256":digest,"start":0,"end":length},"json_pointer":null},"unit":unit});
                    edges.push(json!({"output":location("output", &sha256(output), output.len(), &targets[0]),
                        "sources":[location("original", &sha256(original), original.len(), unit)],
                        "relation":"normalization","operation":forward,"reason":"actual scalar/root correspondence"}));
                }
                records.push(record);
            }
            let forged_unit = match mutation {
                Mutation::TypedExcluded => {
                    let record = records.iter_mut().find(|r| r["unit"]["universe"] == "typed_values").unwrap();
                    record["disposition"] = json!("excluded"); record["outputs"] = json!([]); record["policy"] = json!(loss_binding);
                    record["unit"].clone()
                }
                Mutation::Consumed => {
                    records[0]["disposition"] = json!("consumed"); records[0]["unit"].clone()
                }
                Mutation::ForeignPolicy => {
                    records[0]["policy"]["sha256"] = json!(sha256(b"unrelated loss meaning")); records[0]["unit"].clone()
                }
                _ => Value::Null,
            };
            let manifest = json!({"format":"regen.build-plan/1","nodes":[
                {"id":"extractor","inputs":[{"artifact_id":"original"}]},
                {"id":"output-extractor","inputs":[{"artifact_id":"output"}]},
                {"id":"forward","operation":forward}
            ]});
            let provenance = json!({"format":"regen.provenance/1","invocation_sha256":sha256(&serde_json::to_vec(&forward).unwrap()),"edges":edges});
            let report_bytes = |value: &Value| serde_json::to_vec(value).unwrap();
            let (mut source_report, output_report, mut disposition_report) = if compact {
                let units = |owner: &ArtifactStorage, rows: &[Value]| {
                    let mut report = vec![
                        json!("regen.source-units.compact/2"),
                        json!(owner),
                        json!(regen_formats::source::UNIVERSE_VERSION),
                    ];
                    report.extend(rows.iter().map(|unit| {
                        let universe: Universe = serde_json::from_value(unit["universe"].clone()).unwrap();
                        let span = if unit["span"].is_null() { Value::Null } else {
                            json!([unit["span"]["start"], unit["span"]["end"]])
                        };
                        json!([regen_core::unit_identity::universe_code(universe), unit["occurrence"], span, unit["path"]])
                    }));
                    Value::Array(report)
                };
                let reference = |unit: &Value| {
                    json!(regen_core::unit_identity::OccurrenceRef {
                        owner: 0,
                        universe: serde_json::from_value(unit["universe"].clone()).unwrap(),
                        occurrence: unit["occurrence"].as_u64().unwrap(),
                    })
                };
                let mut dispositions = vec![
                    json!("regen.dispositions.compact/2"),
                    json!(regen_formats::source::UNIVERSE_VERSION),
                    json!([original_meta]), json!([output_meta]),
                    json!(["original fixture normalization occurrence"]),
                ];
                dispositions.extend(records.iter().map(|record| json!([
                    reference(&record["unit"]), record["disposition"],
                    record["outputs"].as_array().unwrap().iter().map(reference).collect::<Vec<_>>(),
                    record["policy"], 0,
                ])));
                (units(&original_meta, &original_units), units(&output_meta, &output_units), Value::Array(dispositions))
            } else {
                (json!(original_units), json!(output_units), json!(records))
            };
            match mutation {
                Mutation::CompactOwner => disposition_report[2][0]["sha256"] = json!(sha256(b"foreign source")),
                Mutation::CompactVersion => disposition_report[1] = json!("999.0.0"),
                Mutation::CompactOccurrence => disposition_report[5][0] = json!("0/0/9007199254740991"),
                Mutation::CompactReference => disposition_report[5][0] = json!("00/0/0"),
                Mutation::CompactSpan => source_report[3][2] = json!([0, original.len() + 1]),
                _ => {}
            }
            let mut entries: Vec<(ArtifactStorage, Vec<u8>, ResourceKind)> = vec![
                (original_meta.clone(),original.to_vec(),ResourceKind::Data),
                (output_meta.clone(),output.to_vec(),ResourceKind::Data),
            ];
            for (id,role,value) in [
                ("mapping-source-units-0","mapping-source-units",source_report),
                ("mapping-output-units-0","mapping-output-units",output_report),
                ("mapping-dispositions","mapping-dispositions",disposition_report),
                ("mapping-provenance","mapping-provenance",provenance),
                ("mapping-manifest","mapping-manifest",manifest),
            ] { let bytes=report_bytes(&value); entries.push((capture(id,role,profile.clone(),&bytes),bytes,ResourceKind::Data)); }
            entries.push((c_config_meta.clone(),c_config.clone(),ResourceKind::Data));
            entries.push((f_config_meta.clone(),f_config.clone(),ResourceKind::Data));
            entries.push((conversion_meta.clone(),conversion.to_vec(),ResourceKind::Data));
            entries.push((loss_meta.clone(),loss.to_vec(),ResourceKind::Data));
            for (id,bytes) in [("config-schema",regen_formats::CONFIG_SCHEMA_BYTES),("conversion-schema",regen_formats::CONVERSION_SCHEMA_BYTES),("loss-schema",regen_formats::LOSS_SCHEMA_BYTES)] {
                entries.push((capture(id,"schema",profile.clone(),bytes),bytes.to_vec(),ResourceKind::Schema));
            }
            for (id,role) in [("checked","checked-mappings"),("comparison","comparison"),("checked-losses","checked-policy-dispositions")] {
                let bytes=report_bytes(&json!({"id":id,"role":role,"media_type":"application/json","profile":result_schema,"kind":"report","maximum_bytes":limits.report_bytes}));
                let declaration_id=format!("declaration-{id}");
                entries.push((capture(&declaration_id,"output-declaration",profile.clone(),&bytes),bytes,ResourceKind::Data));
            }
            let mut reader=BorrowedReader::default();
            for (metadata,bytes,_) in &entries {reader.insert(metadata,bytes).unwrap();}
            with_artifact_views(&entries.iter().map(|entry|&entry.0).collect::<Vec<_>>(),|artifacts| {
                let paths: Vec<_> = artifacts[7..].iter().map(|artifact|Path(artifact.id.0)).collect();
                let resources: Vec<_> = artifacts[7..].iter().zip(&paths).zip(&entries[7..]).map(|((artifact,path),entry)|Resource {logical_id:path,artifact,kind:entry.2,base:None}).collect();
                let resource_refs: Vec<_> = resources.iter().collect();
                let closure=sha256(&serde_json::to_vec(&resource_refs).unwrap());
                let resource_set=ResourceSet {format:ResourceSetFormat,resolution:ResourceSetResolution,resources:&resource_refs,closure_sha256:&Digest(&closure)};
                let operation=OperationBinding {implementation:&implementation,operation:&Operation::Compare,profile:artifacts[0].profile,
                    config:&BoundDocument {artifact:&artifacts[7],schema:config_schema_view}};
                let evaluation=EvaluationPolicy {dimensions:&[&Dimension::StructuralPreservation],equivalence:&policy,inverse_mode:&InverseMode::PrimaryOutputOnly,
                    inverse:None,comparator:None,extractor:&operation,expected_relation:None,isolation:EvaluationPolicyIsolation::TrustedInProcess,payload_disclosure_required:&Bool(false)};
                let inputs:Vec<_>=artifacts[..7].iter().collect();
                let invocation=Invocation {format:InvocationFormat,request_id:&Id("first-party-policy-regression"),contract_major:InvocationContractMajor,contract_minor:InvocationContractMinor,
                    operation:&operation,inputs:&inputs,resources:&resource_set,expected_outputs:&[],evaluation:&evaluation,limits:&limits};
                let context=InvocationContext {invocation:&invocation,reader:&reader,cancellation:&NeverCancel};
                let mut reports=Reports::default();
                let disposition=FormatProvider::new(descriptor,Profile::Json).unwrap().invoke(&context,&mut reports);
                (disposition,reports,forged_unit)
            })
        }).unwrap()
    }))
}

#[test]
fn first_party_normalization_report_binds_each_checked_loss_and_exact_artifact() {
    for compact in [false, true] {
        let (disposition, reports, _) = run(Mutation::None, compact);
        assert_eq!(
            disposition,
            Disposition::Completed,
            "{:?}",
            reports.diagnostics
        );
        let rows: &[u8] = &reports.complete["checked-policy-dispositions"];
        let decoded: Vec<Value> = serde_json::from_slice(rows).unwrap();
        let mut expected = Vec::new();
        source_units(
            Profile::Json,
            b"false \n",
            "original",
            &Limits::bounded(),
            &NeverCancel,
            |unit| {
                if *unit.universe != Universe::TypedValues {
                    expected.push(serde_json::to_value(unit).unwrap());
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            decoded
                .iter()
                .map(|row| row["unit"].clone())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(decoded.iter().all(|row| row["disposition"] == "excluded"
            && row["outputs"] == json!([])
            && row["unit"]["universe"] != "typed_values"));
        let comparison: Value = serde_json::from_slice(&reports.complete["comparison"]).unwrap();
        assert_eq!(comparison["verdict"], "pass");
        let evidence = comparison["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .find(|artifact| artifact["role"] == "checked-policy-dispositions")
            .unwrap();
        assert_eq!(evidence["id"], "checked-losses");
        assert_eq!(evidence["sha256"], sha256(rows));
        assert_eq!(evidence["bytes"], rows.len());
    }
}

#[test]
fn unrelated_typed_and_consumed_losses_never_receive_normalization_authorization() {
    for (mutation, compact) in [false, true].into_iter().flat_map(|compact| {
        [Mutation::TypedExcluded, Mutation::Consumed].map(|mutation| (mutation, compact))
    }) {
        let (disposition, reports, forged) = run(mutation, compact);
        assert_eq!(
            disposition,
            Disposition::Completed,
            "{:?}",
            reports.diagnostics
        );
        let rows: Vec<Value> =
            serde_json::from_slice(&reports.complete["checked-policy-dispositions"]).unwrap();
        assert!(rows.iter().all(|row| row["unit"] != forged));
        let comparison: Value = serde_json::from_slice(&reports.complete["comparison"]).unwrap();
        assert_eq!(comparison["verdict"], "unknown");
    }
}

#[test]
fn foreign_loss_binding_and_ieee_rounded_value_cannot_authorize_syntax_loss() {
    for compact in [false, true] {
        let (disposition, reports, _) = run(Mutation::ForeignPolicy, compact);
        assert_eq!(disposition, Disposition::InvalidInput);
        assert!(!reports.complete.contains_key("checked-policy-dispositions"));
        let (disposition, reports, _) = run(Mutation::PrecisionLoss, compact);
        assert_eq!(
            disposition,
            Disposition::Completed,
            "{:?}",
            reports.diagnostics
        );
        let rows: Vec<Value> =
            serde_json::from_slice(&reports.complete["checked-policy-dispositions"]).unwrap();
        assert!(rows.is_empty());
        let comparison: Value = serde_json::from_slice(&reports.complete["comparison"]).unwrap();
        assert_eq!(comparison["verdict"], "fail");
    }
}

#[test]
fn compact_mapping_rejects_rebound_owners_unknown_units_and_noncanonical_references() {
    for mutation in [
        Mutation::CompactOwner,
        Mutation::CompactVersion,
        Mutation::CompactOccurrence,
        Mutation::CompactReference,
        Mutation::CompactSpan,
    ] {
        let (disposition, reports, _) = run(mutation, true);
        assert!(matches!(
            disposition,
            Disposition::InvalidInput | Disposition::LimitExceeded
        ));
        assert!(!reports.complete.contains_key("checked-policy-dispositions"));
        assert!(!reports.complete.contains_key("checked-mappings"));
    }
}
