// SPDX-License-Identifier: Apache-2.0
//! Ordinary first-party policy composition, following assurance_policy.rs (not its test platform).
use super::{
    adversary,
    cases::Case,
    package::{Writer, encode},
};
use regen_build as build;
use regen_core::*;
use regen_formats::Profile;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const RELATION: &[u8] = b"Frozen TA01/TA02/TA03 literal forward-output relation, revision 1. Expected artifacts describe the exact selected control or deliberate challenge, not preservation. Semantic round trip separately compares the unchanged original with actual primary-only reconstruction. Original inventories and lexical losses are never reduced to the output population.\n";
pub fn common() -> Result<BindingStorage> {
    BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        build::COMMON_SCHEMA_SHA256,
    )
}
pub fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", sha256(bytes))
}
pub fn profile() -> Result<BindingStorage> {
    binding(Profile::Json.id(), regen_core::PROFILES_BYTES)
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Experiment {
    pub activity_id: String,
    pub request_id: String,
    pub plan: ArtifactStorage,
    pub policy: ArtifactStorage,
    pub input: ArtifactStorage,
    pub oracle: ArtifactStorage,
    pub inventory: ArtifactStorage,
}
pub struct Identities<'a> {
    pub first_party: &'a Value,
    pub challenge: &'a Value,
    pub platform: &'a ArtifactStorage,
    pub subjects: &'a ArtifactStorage,
}
fn resource(a: &ArtifactStorage, kind: &str) -> Value {
    json!({"logical_id":format!("{}.json",a.id()),"kind":kind,"artifact":a,"base":null})
}
pub fn make(w: &mut Writer, case: &Case, identity: &Identities<'_>) -> Result<(Experiment, Value)> {
    let limits = w.limits;
    let common = common()?;
    let config = binding(
        "urn:regen:formats:config:1",
        regen_formats::CONFIG_SCHEMA_BYTES,
    )?;
    let result = binding(
        "urn:regen:formats:results:1",
        regen_formats::RESULT_SCHEMA_BYTES,
    )?;
    let conversion = binding(
        "urn:regen:formats:conversion:1",
        regen_formats::CONVERSION_SCHEMA_BYTES,
    )?;
    let loss = binding("urn:regen:formats:loss:1", regen_formats::LOSS_SCHEMA_BYTES)?;
    let profile = profile()?;
    let mut schemas = Vec::new();
    for (id, p, data) in [
        ("common-schema", &common, regen_core::COMMON_SCHEMA_BYTES),
        (
            "format-config-schema",
            &config,
            regen_formats::CONFIG_SCHEMA_BYTES,
        ),
        (
            "format-result-schema",
            &result,
            regen_formats::RESULT_SCHEMA_BYTES,
        ),
        (
            "conversion-schema",
            &conversion,
            regen_formats::CONVERSION_SCHEMA_BYTES,
        ),
        ("loss-schema", &loss, regen_formats::LOSS_SCHEMA_BYTES),
        ("profiles", &profile, regen_core::PROFILES_BYTES),
        ("challenge-schema", &adversary::schema()?, adversary::SCHEMA),
    ] {
        schemas.push(w.add(id, "schema", "application/json", p.clone(), data)?);
    }
    let original = w.add(
        &format!("input-{}", case.input_name),
        "source",
        "application/json",
        profile.clone(),
        case.input,
    )?;
    let oracle = w.add(
        &format!("oracle-{}", sha256(case.output)),
        "source",
        "application/json",
        profile.clone(),
        case.output,
    )?;
    let inventory = w.add(
        &format!("inventory-{}", case.input_name),
        "independent-original-inventory",
        "application/json",
        super::package::private_profile()?,
        &encode(&super::cases::inventory(case), limits.control_bytes)?,
    )?;
    let relation_spec = w.add(
        "literal-relation-specification",
        "relation-specification",
        "text/plain",
        super::package::private_profile()?,
        RELATION,
    )?;
    let loss_policy=w.add("normalization-loss","loss-policy","application/json",loss.clone(),br#"{"format":"regen.format-loss/1","normalization":"syntax-and-trivia","aliases":"expand","references":"inline"}"#)?;
    let conversion_policy = w.add(
        "same-profile",
        "conversion-policy",
        "application/json",
        conversion.clone(),
        br#"{"format":"regen.format-conversion/1","mode":"same-profile"}"#,
    )?;
    let serialize=w.add("serialize-config","config","application/json",config.clone(),&encode(&json!({"format":"regen.serialize-config/1","profile":profile,"unsupported":"reject","conversion_policy":{"artifact":conversion_policy,"schema":conversion},"loss_policy":{"artifact":loss_policy,"schema":loss},"final_newline":false}),limits.control_bytes)?)?;
    let extract=w.add("extract-config","config","application/json",config.clone(),&encode(&json!({"format":"regen.extract-config/1","profile":profile,"universes":["source_bytes","lexical_trivia","syntax","typed_values"],"include_unexecuted_branches":true,"malformed_intervals":"retain_unknown"}),limits.control_bytes)?)?;
    let parse=w.add("parse-config","config","application/json",config.clone(),&encode(&json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}),limits.control_bytes)?)?;
    let equivalence = json!({"id":{"id":if case.spelling {"exact-json-spelling"}else{"exact-json-values"},"version":"1.0.0","sha256":sha256(RELATION)},"object_order":"significant","number":if case.spelling {"exact_spelling"}else{"exact_value"},"negative_zero":"distinct","nan":"kind_equal","unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved","trivia":"ignored","datetime":"typed_components","allowed_losses":[]});
    let compare=w.add(if case.spelling {"compare-spelling-config"}else{"compare-value-config"},"config","application/json",config.clone(),&encode(&json!({"format":"regen.compare-config/1","policy":equivalence,"expected_relation":null}),limits.control_bytes)?)?;
    let operation = |implementation: &Value,
                     kind: &str,
                     a: &ArtifactStorage,
                     s: &BindingStorage| json!({"implementation":implementation,"operation":kind,"profile":profile,"config":{"artifact":a,"schema":s}});
    let inverse = operation(identity.first_party, "serialize", &serialize, &config);
    let extractor = operation(identity.first_party, "index", &extract, &config);
    let comparator = operation(identity.first_party, "compare", &compare, &config);
    let parser = operation(identity.first_party, "parse", &parse, &config);
    let validator = w.add(
        "json-validator",
        "format-validator",
        "application/json",
        common.clone(),
        &encode(&parser, limits.control_bytes)?,
    )?;
    let forward_config = if let Some(mode) = case.challenge {
        w.add(&format!("{}-forward-config",case.id),"config","application/json",adversary::schema()?,&encode(&json!({"format":"regen.example.format-challenge/1","mode":mode,"source_sha256":sha256(case.input)}),limits.control_bytes)?)?
    } else {
        serialize.clone()
    };
    let forward = if case.challenge.is_some() {
        operation(
            identity.challenge,
            "transform",
            &forward_config,
            &adversary::schema()?,
        )
    } else {
        operation(identity.first_party, "serialize", &forward_config, &config)
    };
    let oracle_selection = w.add(
        &format!("{}-oracle-selection", case.id),
        "expected-manifest",
        "application/json",
        common.clone(),
        &encode(&vec![oracle.clone()], limits.control_bytes)?,
    )?;
    let relation = json!({"id":{"id":"frozen-literal-forward-output","version":"1.0.0","sha256":sha256(RELATION)},"specification":{"sha256":relation_spec.digest(),"bytes":relation_spec.len()},"policy":{"artifact":compare,"schema":config},"oracle":{"kind":"expected_artifacts","manifest":oracle_selection,"artifacts":[oracle]},"selection_manifest":oracle_selection});
    let policy_bytes = encode(
        &json!({"dimensions":["format_validity","structural_reconciliation","structural_preservation","semantic_round_trip","host_byte_round_trip","forward_domain_validation","input_isolation"],"equivalence":equivalence,"inverse_mode":"primary_output_only","inverse":inverse,"comparator":comparator,"extractor":extractor,"expected_relation":relation,"isolation":"trusted_in_process","payload_disclosure_required":true}),
        limits.control_bytes,
    )?;
    let policy = w.add(
        &format!("{}-policy", case.id),
        "evaluation-policy",
        "application/json",
        common.clone(),
        &policy_bytes,
    )?;
    let stages = [
        (
            "forward",
            &forward,
            vec![(original.id(), "source")],
            vec!["source", "output-inventory", "dispositions", "provenance"],
        ),
        (
            "extractor",
            &extractor,
            vec![(original.id(), "source")],
            vec!["source-units"],
        ),
        (
            "output-extractor",
            &extractor,
            vec![("primary", "source")],
            vec!["source-units"],
        ),
        (
            "inverse",
            &inverse,
            vec![("codec-0", "source")],
            vec!["source"],
        ),
        (
            "reconstruction-extractor",
            &extractor,
            vec![("reconstructed", "source")],
            vec!["source-units"],
        ),
        (
            "comparator",
            &comparator,
            vec![(original.id(), "source"), ("reconstructed", "source")],
            vec!["comparison"],
        ),
        (
            "mapping-comparator",
            &comparator,
            vec![
                (original.id(), "mapping-original"),
                ("primary", "mapping-output"),
                ("mapping-source-units-0", "mapping-source-units"),
                ("mapping-output-units-0", "mapping-output-units"),
                ("mapping-dispositions", "mapping-dispositions"),
                ("mapping-provenance", "mapping-provenance"),
                ("mapping-manifest", "mapping-manifest"),
            ],
            vec!["comparison", "checked-mappings"],
        ),
    ];
    let mut nodes = Vec::new();
    for (stage, operation, inputs, roles) in stages {
        let mut resources: Vec<_> = schemas.iter().map(|a| resource(a, "schema")).collect();
        resources.extend([
            resource(&loss_policy, "data"),
            resource(&conversion_policy, "data"),
        ]);
        let mut outputs = Vec::new();
        for role in roles {
            let primary = role == "source";
            let declaration = json!({"id":if primary {if stage=="forward" {"primary".into()}else{"reconstructed".into()}}else{format!("{stage}-{role}")},"role":role,"media_type":"application/json","profile":if primary {&profile}else{&result},"kind":if primary {"primary_required"}else{"report"},"maximum_bytes":if primary {limits.output_bytes.min(limits.stream_bytes).min(limits.memory_bytes/8)}else{limits.report_bytes}});
            let declaration_artifact = w.add(
                &format!("decl-{stage}-{role}"),
                "output-declaration",
                "application/json",
                common.clone(),
                &encode(&declaration, limits.control_bytes)?,
            )?;
            resources.push(resource(&declaration_artifact, "data"));
            outputs.push(json!({"role":role,"minimum":1,"maximum":1,"media_profiles":[{"media_type":"application/json","profile":declaration["profile"]}],"kind":declaration["kind"]}));
        }
        if stage == "forward" {
            resources.extend(
                [
                    &policy,
                    identity.platform,
                    &parse,
                    &validator,
                    &oracle,
                    &oracle_selection,
                    &relation_spec,
                    &inventory,
                    identity.subjects,
                ]
                .into_iter()
                .map(|a| resource(a, "data")),
            );
        }
        if stage == "inverse" {
            resources.extend([resource(&parse, "data"), resource(&validator, "data")]);
        }
        if stage == "mapping-comparator" {
            resources.push(resource(&forward_config, "data"));
        }
        nodes.push(json!({"id":stage,"kind":"adapter","operation":operation,"inputs":inputs.iter().map(|(id,role)|json!({"artifact_id":id,"role":role})).collect::<Vec<_>>(),"resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},"outputs":outputs,"depends_on":[]}));
    }
    let mut plan = json!({"format":"regen.build-plan/1","inputs":[original],"nodes":nodes,"destinations":[],"limits":limits});
    let provisional = encode(&plan, limits.control_bytes)?;
    let document = regen_formats::json::Document::parse(&provisional, &limits)?;
    build::wire::with_plan(&document, |view| {
        for (i, node) in view.nodes.iter().enumerate() {
            plan["nodes"][i]["resources"]["closure_sha256"] =
                json!(build::resource_closure_sha256(node.resources)?);
        }
        Ok(())
    })?;
    let plan = w.add(
        &format!("{}-plan", case.id),
        "experiment-manifest",
        "application/json",
        common.clone(),
        &encode(&plan, limits.control_bytes)?,
    )?;
    let omitted = case.challenge == Some("omit-root");
    let dimensions = if omitted {
        Vec::new()
    } else {
        vec![
            json!({"dimension":"format_validity","verdict":"pass"}),
            json!({"dimension":"structural_reconciliation","verdict":"pass"}),
            json!({"dimension":"structural_preservation","verdict":if case.challenge.is_none() {"pass"}else{"fail"}}),
            json!({"dimension":"semantic_round_trip","verdict":case.semantic}),
            json!({"dimension":"host_byte_round_trip","verdict":if case.input==case.output {"pass"}else{"fail"}}),
            json!({"dimension":"forward_domain_validation","verdict":"pass"}),
            json!({"dimension":"input_isolation","verdict":"unsupported"}),
        ]
    };
    let request_id = format!("format-{}", case.id);
    let activity = json!({"id":case.id,"execution":{"kind":"assurance","experiment_manifest":plan},"request_id":request_id,"observer":null,"subjects":[identity.subjects, &inventory],"inputs":[original],"oracles":[oracle],"subject_applicability":"applicable","expected_disposition":if omitted {"invalid_input"}else{"completed"},"expected_phase":if omitted {json!("output")}else{Value::Null},"expected_validation_stage":if omitted {json!("forward_output_format_validity")}else{Value::Null},"expected_dimensions":dimensions,"native_assertions":[]});
    Ok((
        Experiment {
            activity_id: case.id.clone(),
            request_id,
            plan,
            policy,
            input: original,
            oracle,
            inventory,
        },
        activity,
    ))
}
