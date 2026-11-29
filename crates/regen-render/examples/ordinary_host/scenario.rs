// SPDX-License-Identifier: Apache-2.0
use super::{binding, io_error, json_bytes, write};
use regen_build::{self as build, ProviderRegistry, assurance};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, Error, NeverCancel, Result, contracts::*,
    sha256,
};
use regen_formats::json::Document;
use regen_render::provider;
use serde_json::{Value, json};
use std::{collections::BTreeSet, io::Write, path::Path};

const CONTENT: &[u8] = br#"{"enabled":false,"user":{"name":"Bob"}}"#;
const BASE: &[u8] = br#"{% macro unused() %}UNUSED{% endmacro unused %}<main>{% block body %}BASE{% endblock body %}</main>"#;
const CHILD: &[u8] = br#"{% extends "base.html" %}{% block body %}{% if enabled %}<p>WRONG-BRANCH</p>{% else %}{% include "include.html" %}{% endif %}{% endblock body %}"#;
const INCLUDE: &[u8] = b"<p>{{ user.name }}</p>";
const ENV_INCLUDE: &[u8] = br#"<p>{{ get_env(name="GREETING") }} {{ user.name }}</p>"#;
const EXPECTED: &[u8] = b"<main><p>Bob</p></main>";
const ENV_EXPECTED: &[u8] = b"<main><p>Hello Bob</p></main>";
const UNIVERSES: [&str; 6] = [
    "source_bytes",
    "lexical_trivia",
    "syntax",
    "typed_values",
    "domain_obligations",
    "program_branches",
];

#[derive(Clone, Copy)]
pub struct Case {
    name: &'static str,
    environment: bool,
    mutation: &'static str,
}
pub const CASES: &[Case] = &[
    Case {
        name: "correct",
        environment: false,
        mutation: "none",
    },
    Case {
        name: "wrong-value",
        environment: false,
        mutation: "value",
    },
    Case {
        name: "wrong-branch",
        environment: false,
        mutation: "branch",
    },
    Case {
        name: "environment",
        environment: true,
        mutation: "none",
    },
    Case {
        name: "replayed-environment",
        environment: true,
        mutation: "environment",
    },
    Case {
        name: "replayed-evaluation-policy",
        environment: false,
        mutation: "policy",
    },
    Case {
        name: "malformed-template",
        environment: false,
        mutation: "syntax",
    },
];
#[derive(Default)]
struct Blobs {
    entries: Vec<(ArtifactStorage, Vec<u8>)>,
}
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
        let value = serde_json::to_value(&artifact)
            .map_err(|e| Error::invalid("artifact", e.to_string()))?;
        self.entries.push((artifact, bytes));
        Ok(value)
    }
    fn json(
        &mut self,
        id: &str,
        role: &str,
        profile: &BindingStorage,
        value: &Value,
    ) -> Result<Value> {
        self.add(id, role, "application/json", profile, json_bytes(value)?)
    }
    fn reader(&self) -> Result<BorrowedReader<'_>> {
        let mut reader = BorrowedReader::default();
        for (artifact, bytes) in &self.entries {
            reader.insert(artifact, bytes)?;
        }
        Ok(reader)
    }
    fn retain(&self, root: &Path) -> Result<()> {
        std::fs::create_dir(root).map_err(io_error)?;
        let mut inventory = Vec::new();
        for (artifact, bytes) in &self.entries {
            let name = format!("{}.bin", artifact.id());
            write(&root.join(&name), bytes)?;
            inventory.push(json!({"artifact":artifact,"path":name}));
        }
        write(&root.join("inventory.json"), &json_bytes(&inventory)?)
    }
}
fn resource(artifact: &Value, kind: &str) -> Value {
    json!({"logical_id":format!("{}.json",artifact["id"].as_str().expect("captured id")),"kind":kind,"artifact":artifact,"base":null})
}
fn operation(
    implementation: &Value,
    kind: &str,
    profile: &BindingStorage,
    config: &Value,
    schema: &BindingStorage,
) -> Value {
    json!({"implementation":implementation,"operation":kind,"profile":profile,"config":{"artifact":config,"schema":schema}})
}
fn seal(plan: &mut Value, limits: &Limits) -> Result<Vec<u8>> {
    let provisional = json_bytes(plan)?;
    let document = Document::parse(&provisional, limits)?;
    build::wire::with_plan(&document, |typed| {
        for (index, node) in typed.nodes.iter().enumerate() {
            plan["nodes"][index]["resources"]["closure_sha256"] =
                json!(build::resource_closure_sha256(node.resources)?);
        }
        Ok(())
    })?;
    json_bytes(plan)
}
struct Stage<'a> {
    id: &'a str,
    operation: &'a Value,
    ports: Vec<Value>,
    products: Vec<(&'a str, &'a str, &'a BindingStorage, &'a str)>,
}
fn stage(
    blobs: &mut Blobs,
    spec: Stage<'_>,
    shared: &[Value],
    extra: Vec<Value>,
    common: &BindingStorage,
) -> Result<Value> {
    let mut resources = shared.to_vec();
    resources.extend(extra);
    let mut outputs = Vec::new();
    for (role, media, profile, kind) in spec.products {
        let id = if role == "document" {
            "primary".to_owned()
        } else {
            format!("{}-{role}", spec.id)
        };
        let declaration = json!({"id":id,"role":role,"media_type":media,"profile":profile,"kind":kind,"maximum_bytes":1048576});
        let artifact = blobs.json(
            &format!("decl-{}-{role}", spec.id),
            "output-declaration",
            common,
            &declaration,
        )?;
        resources.push(resource(&artifact, "data"));
        outputs.push(json!({"role":role,"kind":kind,"minimum":1,"maximum":1,"media_profiles":[{"media_type":media,"profile":profile}]}));
    }
    Ok(
        json!({"id":spec.id,"kind":"adapter","operation":spec.operation,"inputs":spec.ports,
        "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},
        "outputs":outputs,"depends_on":[]}),
    )
}
fn port(artifact: &Value) -> Value {
    json!({"role":artifact["role"],"artifact_id":artifact["id"]})
}
fn dimension(evaluation: &assurance::AssuranceEvaluation, dimension: Dimension) -> Result<Verdict> {
    evaluation
        .dimensions
        .iter()
        .find(|d| d.dimension == dimension)
        .map(|d| d.verdict)
        .ok_or_else(|| Error::invalid("consumer_dimension", "missing requested dimension"))
}
fn require(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::invalid("consumer_invariant", message))
    }
}
fn write_payload(path: &Path, artifact: &build::AcceptedArtifact) -> Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error)?;
    let mut offset = 0;
    let mut buffer = [0; 65_536];
    let mut hash = regen_core::StreamHasher::default();
    while offset < artifact.metadata.len() {
        let count = (artifact.metadata.len() - offset).min(buffer.len() as u64) as usize;
        let n = artifact
            .read_at(offset, &mut buffer[..count])
            .map_err(|e| Error::invalid("consumer_payload", format!("{e:?}")))?;
        if n == 0 || n > count {
            return Err(Error::invalid(
                "consumer_payload",
                "invalid held payload length",
            ));
        }
        file.write_all(&buffer[..n]).map_err(io_error)?;
        hash.update(&buffer[..n]);
        offset += n as u64;
    }
    require(
        hash.finish() == artifact.metadata.digest(),
        "retained payload must match completed byte observation",
    )
}
fn retain_artifacts(root: &Path, artifacts: &[build::AcceptedArtifact]) -> Result<()> {
    std::fs::create_dir(root).map_err(io_error)?;
    let mut inventory = Vec::new();
    for (index, artifact) in artifacts.iter().enumerate() {
        let path = format!("{index:04}-{}.bin", artifact.metadata.id());
        write_payload(&root.join(&path), artifact)?;
        inventory.push(json!({"artifact":artifact.metadata,"path":path}));
    }
    write(&root.join("inventory.json"), &json_bytes(&inventory)?)
}

pub struct ConsumerInputs<'a> {
    pub implementations: &'a [Value],
    pub runtime: &'a [u8],
    pub toolchain: &'a BindingStorage,
    pub limits: &'a Limits,
}
pub fn run(
    case: &Case,
    root: &Path,
    inputs: &ConsumerInputs<'_>,
    registry: &mut ProviderRegistry<'_>,
    comparison_registry: &mut ProviderRegistry<'_>,
) -> Result<Value> {
    let ConsumerInputs {
        implementations,
        runtime,
        toolchain,
        limits,
    } = *inputs;
    let root = root.join(case.name);
    std::fs::create_dir(&root).map_err(io_error)?;
    let common = binding(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    )?;
    let json_profile = binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES)?;
    let tera = binding("tera-pinned-renderer", regen_core::PROFILES_BYTES)?;
    let html = binding("html-pinned-tree-construction", regen_core::PROFILES_BYTES)?;
    let render_config = binding("urn:regen:render:config:1", provider::CONFIG_SCHEMA)?;
    let format_config = binding(
        "urn:regen:formats:config:1",
        regen_formats::CONFIG_SCHEMA_BYTES,
    )?;
    let mut blobs = Blobs::default();
    let mut shared = Vec::new();
    for (id, bytes) in [
        (
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        ),
        ("urn:regen:render:config:1", provider::CONFIG_SCHEMA),
        ("urn:regen:render:results:1", provider::RESULT_SCHEMA),
        (
            "urn:regen:formats:config:1",
            regen_formats::CONFIG_SCHEMA_BYTES,
        ),
        (
            "urn:regen:formats:results:1",
            regen_formats::RESULT_SCHEMA_BYTES,
        ),
        ("urn:regen:render:escaping:1", provider::ESCAPING_SCHEMA),
        ("urn:regen:render:domain:1", provider::DOMAIN_SCHEMA),
        (
            "urn:regen:render:html-policy:1",
            provider::HTML_POLICY_SCHEMA,
        ),
        (
            "urn:regen:render:consumption:1",
            regen_render::CONSUMPTION_SCHEMA,
        ),
        ("regen-profiles", regen_core::PROFILES_BYTES),
    ] {
        // Resource IDs are valid artifact IDs, never logical filenames or URNs.
        let name = format!("schema-{}", shared.len());
        let artifact = blobs.add(
            &name,
            "schema",
            "application/json",
            &binding(id, bytes)?,
            bytes.to_vec(),
        )?;
        shared.push(resource(&artifact, "schema"));
    }
    let html_policy = blobs.json("html-policy","html-policy",&json_profile,&json!({
        "recovery":"strict","fragment":{"namespace":"http://www.w3.org/1999/xhtml","local":"div","attributes":[],"scripting":false,"form_ancestor":false},"scripting":false}))?;
    shared.push(resource(&html_policy, "data"));
    let consumption = blobs.json("consumption","render-consumption-policy",&common,&json!({
        "format":"regen.render-consumption/1","observed_contributions":true,"unreferenced_source":true}))?;
    shared.push(resource(&consumption, "data"));
    let mut original = CONTENT.to_vec();
    if case.mutation == "value" {
        original = br#"{"enabled":false,"user":{"name":"Eve"}}"#.to_vec();
    }
    if case.mutation == "branch" {
        original = br#"{"enabled":true,"user":{"name":"Bob"}}"#.to_vec();
    }
    let content = blobs.add(
        "content",
        "source",
        "application/json",
        &json_profile,
        original,
    )?;
    let base = blobs.add(
        "base-template",
        "template",
        "text/x-tera",
        &tera,
        BASE.to_vec(),
    )?;
    let child = blobs.add(
        "child-template",
        "template",
        "text/x-tera",
        &tera,
        if case.mutation == "syntax" {
            b"{% if enabled %}"
        } else {
            CHILD
        }
        .to_vec(),
    )?;
    let include = blobs.add(
        "include-template",
        "include",
        "text/x-tera",
        &tera,
        if case.environment {
            ENV_INCLUDE
        } else {
            INCLUDE
        }
        .to_vec(),
    )?;
    let environment = if case.environment {
        json!({"GREETING":if case.mutation=="environment" {"Goodbye"} else {"Hello"}})
    } else {
        json!({})
    };
    let escaping = blobs.json("escaping-policy",if case.environment {"structural-source"} else {"escaping-policy"},&json_profile,&json!({
        "format":"regen.escape-policy/1","conversion":"string_only","embedded_html":false,"environment":environment,"attributes":"deny"}))?;
    let domain = shared[6]["artifact"].clone();
    let config = blobs.json("render-config","configuration",&render_config,&json!({
        "format":"regen.render-config/1","profile":tera,"context":"html_text","template":"child-template",
        "escaping_policy":{"id":escaping["id"],"version":"1.0.0","sha256":escaping["sha256"]},
        "trusted_safe_inputs":[],"domain_schema":{"id":domain["id"],"version":"1.0.0","sha256":domain["sha256"]}}))?;
    let forward = operation(
        &implementations[0],
        "render",
        &tera,
        &config,
        &render_config,
    );
    let mut extractors = Vec::new();
    let mut parsers = Vec::new();
    for (index, (profile, implementation, schema, universes)) in [
        (
            &json_profile,
            &implementations[3],
            &format_config,
            &UNIVERSES[..4],
        ),
        (&tera, &implementations[1], &render_config, &UNIVERSES[..]),
        (&html, &implementations[2], &render_config, &UNIVERSES[..5]),
    ]
    .iter()
    .enumerate()
    {
        let extract = blobs.json(&format!("extract-config-{index}"),"configuration",schema,&json!({
            "format":"regen.extract-config/1","profile":profile,"universes":universes,"include_unexecuted_branches":true,"malformed_intervals":"retain_unknown"}))?;
        extractors.push(operation(
            implementation,
            "index",
            profile,
            &extract,
            schema,
        ));
        let parse = blobs.json(&format!("parse-config-{index}"),"configuration",schema,&json!({
            "format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}))?;
        shared.push(resource(&parse, "data"));
        let parser = operation(implementation, "parse", profile, &parse, schema);
        let validator = blobs.json(
            &format!("validator-{index}"),
            "format-validator",
            &common,
            &parser,
        )?;
        shared.push(resource(&validator, "data"));
        parsers.push(parser);
    }
    let equivalence = json!({"id":{"id":"exact-document-policy","version":"1.0.0","sha256":sha256(regen_core::PROFILES_BYTES)},
        "object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported",
        "unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved",
        "trivia":"significant","datetime":"typed_components","allowed_losses":[consumption["id"]]});
    let compare_config = blobs.json(
        "compare-config",
        "configuration",
        &render_config,
        &json!({"format":"regen.compare-config/1","policy":equivalence,"expected_relation":null}),
    )?;
    let compare = operation(
        &implementations[2],
        "compare",
        &html,
        &compare_config,
        &render_config,
    );
    let expected_bytes = if case.environment {
        ENV_EXPECTED
    } else {
        EXPECTED
    };
    let expected = blobs.add(
        "expected-document",
        "document",
        "text/html",
        &html,
        expected_bytes.to_vec(),
    )?;
    let manifest = blobs.json(
        "expected-manifest",
        "expected-manifest",
        &common,
        &json!([expected]),
    )?;
    let relation = json!({"id":{"id":"literal-expected-html","version":"1.0.0","sha256":sha256(expected_bytes)},
        "specification":{"sha256":sha256(expected_bytes),"bytes":expected_bytes.len()},
        "policy":{"artifact":compare_config,"schema":render_config},
        "oracle":{"kind":"expected_artifacts","manifest":manifest,"artifacts":[expected]},"selection_manifest":manifest});
    let policy = json!({"dimensions":["format_validity","structural_reconciliation","structural_preservation","semantic_round_trip","host_byte_round_trip","forward_domain_validation","input_isolation","determinism_observation"],
        "equivalence":equivalence,"inverse_mode":"primary_output_only","inverse":null,"comparator":null,
        "extractor":extractors[0],"expected_relation":relation,"isolation":"trusted_in_process","payload_disclosure_required":true});
    let policy_bytes = json_bytes(&policy)?;
    let policy_artifact = blobs.add(
        "evaluation-policy",
        "evaluation-policy",
        "application/json",
        &common,
        policy_bytes.clone(),
    )?;
    let environment_bytes = json_bytes(
        &json!({"template_environment":environment,"ambient_template_environment":false}),
    )?;
    let platform = blobs.json("platform","platform",&common,&json!({
        "os":std::env::consts::OS,"architecture":std::env::consts::ARCH,"target":"compiled-pure",
        "toolchain":toolchain,"runtime_closure":{"sha256":sha256(runtime),"bytes":runtime.len()},"environment_sha256":sha256(&environment_bytes),
        "isolation":{"requested":"trusted_in_process","actual":"input_isolation_not_enforced","controls":[],"ambient_capabilities":[],
            "limitations":["compiled in-process consumer; no native or runtime closure qualification"]}}))?;
    write(&root.join("environment.json"), &environment_bytes)?;
    let mut extra = vec![
        resource(&escaping, "data"),
        resource(&policy_artifact, "data"),
        resource(&platform, "data"),
        resource(&expected, "data"),
        resource(&manifest, "data"),
        resource(&compare_config, "data"),
    ];
    for (artifact, name, kind) in [
        (&base, "base.html", "template"),
        (&child, "child.html", "template"),
        (&include, "include.html", "include"),
    ] {
        extra.push(json!({"logical_id":name,"kind":kind,"artifact":artifact,"base":null}));
    }
    let mut nodes = vec![stage(
        &mut blobs,
        Stage {
            id: "forward",
            operation: &forward,
            ports: vec![port(&content)],
            products: vec![
                ("document", "text/html", &html, "primary_required"),
                ("observations", "application/json", &common, "report"),
                ("output-inventory", "application/json", &common, "report"),
                ("dispositions", "application/json", &common, "report"),
                ("provenance", "application/json", &common, "report"),
            ],
        },
        &shared,
        extra,
        &common,
    )?];
    // Host order is input, then structural-source policy, then template resources
    // in the exact F resource order. No templates are duplicated into plan.inputs.
    let mut ledger = vec![(&content, 0)];
    if case.environment {
        ledger.push((&escaping, 0));
    }
    ledger.extend([(&base, 1), (&child, 1), (&include, 1)]);
    for (index, (artifact, extractor)) in ledger.iter().enumerate() {
        let id = if index == 0 {
            "extractor".to_owned()
        } else {
            format!("extractor-{index}")
        };
        let mut products = vec![("source-units", "application/json", &common, "report")];
        if *extractor == 1 {
            products.push(("empty-inventories", "application/json", &common, "report"));
        }
        nodes.push(stage(
            &mut blobs,
            Stage {
                id: &id,
                operation: &extractors[*extractor],
                ports: vec![port(artifact)],
                products,
            },
            &shared,
            vec![],
            &common,
        )?);
    }
    nodes.push(stage(
        &mut blobs,
        Stage {
            id: "output-extractor",
            operation: &extractors[2],
            ports: vec![json!({"role":"document","artifact_id":"primary"})],
            products: vec![("source-units", "application/json", &common, "report")],
        },
        &shared,
        vec![],
        &common,
    )?);
    let mut plan = json!({"format":"regen.build-plan/1","inputs":[content],"nodes":nodes,"destinations":[],"limits":limits});
    let plan_bytes = seal(&mut plan, limits)?;
    write(&root.join("plan.json"), &plan_bytes)?;
    blobs.retain(&root.join("source"))?;
    let selected_policy = if case.mutation == "policy" {
        let mut stale = policy.clone();
        stale["equivalence"]["trivia"] = json!("ignored");
        json_bytes(&stale)?
    } else {
        policy_bytes
    };
    write(&root.join("registered-policy.json"), &selected_policy)?;
    registry.bind_policy_bytes("forward", &selected_policy, limits)?;
    let reader = blobs.reader()?;
    let document = Document::parse(&plan_bytes, limits)?;
    let attempt = build::wire::with_plan(&document, |plan| {
        Ok(assurance::evaluate_bound_observed(
            plan,
            &plan_bytes,
            case.name,
            &reader,
            registry,
            &NeverCancel,
        ))
    })?;
    retain_artifacts(
        &root.join("rejection-evidence"),
        &attempt.rejection_evidence,
    )?;
    if matches!(case.mutation, "policy" | "syntax") {
        let error = attempt.result.err().ok_or_else(|| {
            Error::invalid(
                "expected_rejection",
                "invalid policy/source unexpectedly completed",
            )
        })?;
        write(
            &root.join("rejection.json"),
            &json_bytes(
                &json!({"disposition":error.disposition,"code":error.code,"message":error.message}),
            )?,
        )?;
        let expected_code = if case.mutation == "policy" {
            "evaluation_policy_binding"
        } else {
            "original_format_validity"
        };
        require(
            error.code == expected_code,
            "invalid policy/source must fail its exact admission/grammar boundary, not an unrelated error",
        )?;
        if case.mutation == "syntax" {
            require(
                error.disposition == Disposition::InvalidInput,
                "native malformed-template validation must remain invalid input",
            )?;
            require(
                !attempt.rejection_evidence.is_empty(),
                "native source rejection must retain actual host evidence",
            )?;
        }
        return Ok(json!({"case":case.name,"expected_rejection":error.code,"qualified":false}));
    }
    let evaluation = match attempt.result {
        Ok(evaluation) => evaluation,
        Err(error) => {
            write(
                &root.join("rejection.json"),
                &json_bytes(
                    &json!({"disposition":error.disposition,"code":error.code,"message":error.message}),
                )?,
            )?;
            return Err(error);
        }
    };
    write(
        &root.join("assurance-report.json"),
        evaluation.report_json(),
    )?;
    retain_artifacts(&root.join("forward"), evaluation.forward.outputs())?;
    retain_artifacts(&root.join("evidence"), &evaluation.evidence)?;
    write(
        &root.join("consumer-invariants.json"),
        &json_bytes(&check(&evaluation, &blobs, &ledger, case)?)?,
    )?;
    // Independently registered actual HTML comparator, through the ordinary DAG
    // host as well as the assurance host's stronger exact-artifact byte oracle.
    let actual = evaluation
        .forward
        .get("primary")
        .ok_or_else(|| Error::missing("primary document"))?;
    let mut compare_blobs = Blobs::default();
    let actual_ref = compare_blobs.add(
        "actual-document",
        "document",
        "text/html",
        &html,
        actual.read_bytes(1_048_576, &NeverCancel)?.into_owned(),
    )?;
    let expected_ref = compare_blobs.add(
        "comparison-expected",
        "document",
        "text/html",
        &html,
        expected_bytes.to_vec(),
    )?;
    let comparison_policy = json!({"expected_relation":null,"dimensions":["format_validity"],"equivalence":equivalence,
        "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[2],"isolation":"trusted_in_process","payload_disclosure_required":false});
    let comparison_policy_bytes = json_bytes(&comparison_policy)?;
    let comparison_policy_artifact = blobs.add(
        "comparison-policy",
        "evaluation-policy",
        "application/json",
        &common,
        comparison_policy_bytes.clone(),
    )?;
    let compare_node = stage(
        &mut blobs,
        Stage {
            id: "html-comparison",
            operation: &compare,
            ports: vec![port(&actual_ref), port(&expected_ref)],
            products: vec![("comparison", "application/json", &common, "report")],
        },
        &shared,
        vec![resource(&comparison_policy_artifact, "data")],
        &common,
    )?;
    let mut compare_plan = json!({"format":"regen.build-plan/1","inputs":[actual_ref,expected_ref],"nodes":[compare_node],"destinations":[],"limits":limits});
    let comparison_plan_bytes = seal(&mut compare_plan, limits)?;
    write(&root.join("comparison-plan.json"), &comparison_plan_bytes)?;
    blobs.retain(&root.join("comparison-source"))?;
    compare_blobs.retain(&root.join("comparison-inputs"))?;
    let mut comparison_reader = blobs.reader()?;
    for (artifact, bytes) in &compare_blobs.entries {
        comparison_reader.insert(artifact, bytes)?;
    }
    comparison_registry.bind_policy_bytes("html-comparison", &comparison_policy_bytes, limits)?;
    let comparison_document = Document::parse(&comparison_plan_bytes, limits)?;
    let comparison = build::wire::with_plan(&comparison_document, |plan| {
        build::evaluate(
            plan,
            case.name,
            &comparison_reader,
            comparison_registry,
            &NeverCancel,
        )
    })?;
    write(
        &root.join("comparison-evaluation.json"),
        &comparison.report_json()?,
    )?;
    retain_artifacts(
        &root.join("comparison-output"),
        comparison.generation.outputs(),
    )?;
    let comparison_output = comparison
        .generation
        .get("html-comparison-comparison")
        .ok_or_else(|| Error::missing("comparison result"))?;
    let comparison_value: Value =
        serde_json::from_slice(&comparison_output.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("comparison", e.to_string()))?;
    let expected_verdict = if case.mutation == "none" {
        "pass"
    } else {
        "fail"
    };
    require(
        comparison_value["verdict"] == expected_verdict,
        "actual HTML comparator must challenge changed text/branch/environment",
    )?;
    Ok(
        json!({"case":case.name,"forward_domain_validation":dimension(&evaluation,Dimension::ForwardDomainValidation)?,
        "html_comparison":comparison_value["verdict"],"structural_preservation":dimension(&evaluation,Dimension::StructuralPreservation)?,
        "inverse":"absent","qualification":"not_claimed"}),
    )
}

fn check(
    evaluation: &assurance::AssuranceEvaluation,
    blobs: &Blobs,
    ledger: &[(&Value, usize)],
    case: &Case,
) -> Result<Value> {
    let expected = if case.mutation == "none" {
        Verdict::Pass
    } else {
        Verdict::Fail
    };
    require(
        dimension(evaluation, Dimension::ForwardDomainValidation)? == expected,
        "independent precommitted expected HTML must reject wrong value/branch/replayed environment",
    )?;
    require(
        evaluation.reconstruction.is_none() && evaluation.byte_observations.is_empty(),
        "missing inverse must never substitute the original",
    )?;
    for d in [
        Dimension::SemanticRoundTrip,
        Dimension::HostByteRoundTrip,
        Dimension::InputIsolation,
    ] {
        require(
            dimension(evaluation, d)? == Verdict::Unsupported,
            "inverse/isolation absence must stay explicit",
        )?;
    }
    require(
        dimension(evaluation, Dimension::FormatValidity)? == Verdict::Pass,
        "actual original/output grammars must validate",
    )?;
    require(
        dimension(evaluation, Dimension::StructuralReconciliation)? == Verdict::Pass,
        "ordinary independent ledgers must reconcile",
    )?;
    require(
        dimension(evaluation, Dimension::StructuralPreservation)? != Verdict::Pass,
        "F consumption/coverage alone must not certify preservation",
    )?;
    let owners: BTreeSet<_> = ledger
        .iter()
        .map(|(artifact, _)| artifact["id"].as_str().expect("captured id"))
        .collect();
    require(
        evaluation
            .coverage
            .iter()
            .map(|r| r.artifact.as_str())
            .collect::<BTreeSet<_>>()
            == owners,
        "host ledger must contain exactly original content/templates/include and selected environment policy",
    )?;
    let mut navigation = Vec::new();
    for (index, (artifact, _)) in ledger.iter().enumerate() {
        let id = if index == 0 {
            "extractor-source-units".to_owned()
        } else {
            format!("extractor-{index}-source-units")
        };
        let report = evaluation
            .evidence
            .iter()
            .find(|a| a.metadata.id() == id)
            .ok_or_else(|| Error::missing("independent source extraction report"))?;
        let units: Value = serde_json::from_slice(&report.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("source_units", e.to_string()))?;
        let owner = artifact["id"].as_str().expect("captured owner");
        let original = blobs
            .entries
            .iter()
            .find(|(a, _)| a.id() == owner)
            .ok_or_else(|| Error::missing("original source"))?;
        let text = std::str::from_utf8(&original.1)
            .map_err(|e| Error::invalid("source_utf8", e.to_string()))?;
        require(
            text.is_ascii(),
            "these explicit fixture coordinate challenges use ASCII sources",
        )?;
        let mut end = 0;
        for unit in units
            .as_array()
            .ok_or_else(|| Error::invalid("source_units", "expected array"))?
        {
            if unit["span"].is_null() {
                continue;
            } // Artifact-owned normalized units remain nullable.
            let span = &unit["span"];
            let start = span["start"]
                .as_u64()
                .ok_or_else(|| Error::missing("span start"))?;
            let finish = span["end"]
                .as_u64()
                .ok_or_else(|| Error::missing("span end"))?;
            require(
                span["artifact_id"] == owner
                    && span["sha256"] == artifact["sha256"]
                    && start <= finish
                    && finish <= original.0.len(),
                "independent units must bind exact original owned intervals",
            )?;
            let a = regen_core::coordinates(text, start, regen_core::ColumnUnit::UnicodeScalar)?;
            let b = regen_core::coordinates(text, finish, regen_core::ColumnUnit::UnicodeScalar)?;
            for (offset, coordinate) in [(start, a), (finish, b)] {
                let prefix = &original.1[..offset as usize];
                let line = 1 + prefix.iter().filter(|byte| **byte == b'\n').count() as u64;
                let column = 1 + prefix
                    .iter()
                    .rev()
                    .take_while(|byte| **byte != b'\n')
                    .count() as u64;
                require(
                    coordinate.line == line && coordinate.column == column,
                    "navigation must resolve actual original source, not rendered output coordinates",
                )?;
            }
            navigation.push(json!({"unit_id":unit["id"],"span":span,"start":{"line":a.line,"column":a.column},"end":{"line":b.line,"column":b.column}}));
            if unit["universe"] == "lexical_trivia" {
                require(
                    start == end,
                    "lexical denominator must partition the complete original",
                )?;
                end = finish;
            }
        }
        require(
            end == original.0.len(),
            "unused branches/macros remain in complete original lexical denominator",
        )?;
    }
    let get = |id: &str| evaluation.forward.get(id).ok_or_else(|| Error::missing(id));
    let inventory: Value = serde_json::from_slice(
        &get("forward-output-inventory")?.read_bytes(16_777_216, &NeverCancel)?,
    )
    .map_err(|e| Error::invalid("inventory", e.to_string()))?;
    require(
        inventory["entries"]
            .as_array()
            .is_some_and(|a| a.len() == 1 && a[0]["artifact"]["id"] == "primary"),
        "ordinary output inventory contains primary/support only, never reports",
    )?;
    let primary = get("primary")?;
    require(
        inventory["entries"][0]["artifact"]
            == serde_json::to_value(&primary.metadata)
                .map_err(|e| Error::invalid("inventory", e.to_string()))?,
        "inventory must bind the exact ordinary host accepted primary metadata",
    )?;
    let output_report = evaluation
        .evidence
        .iter()
        .find(|a| a.metadata.id() == "output-extractor-source-units")
        .ok_or_else(|| Error::missing("independent output extraction report"))?;
    let output_units: Value =
        serde_json::from_slice(&output_report.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("output_units", e.to_string()))?;
    let mut output_end = 0;
    for unit in output_units
        .as_array()
        .ok_or_else(|| Error::invalid("output_units", "expected array"))?
    {
        let span = &unit["span"];
        if span.is_null() {
            continue;
        }
        let start = span["start"]
            .as_u64()
            .ok_or_else(|| Error::missing("output span start"))?;
        let end = span["end"]
            .as_u64()
            .ok_or_else(|| Error::missing("output span end"))?;
        require(
            span["artifact_id"] == "primary"
                && span["sha256"] == primary.metadata.digest()
                && start <= end
                && end <= primary.metadata.len(),
            "independent HTML output units must bind actual emitted bytes, not template coordinates",
        )?;
        if unit["universe"] == "lexical_trivia" {
            require(
                start == output_end,
                "output lexical units must partition actual emitted bytes",
            )?;
            output_end = end;
        }
    }
    require(
        output_end == primary.metadata.len(),
        "independent output extraction cannot omit bytes",
    )?;
    let dispositions: Value =
        serde_json::from_slice(&get("forward-dispositions")?.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("dispositions", e.to_string()))?;
    for (owner, marker) in [
        ("base-template", "UNUSED"),
        ("child-template", "WRONG-BRANCH"),
    ] {
        if owner == "child-template" && case.mutation == "branch" {
            continue;
        }
        let bytes = &blobs
            .entries
            .iter()
            .find(|(a, _)| a.id() == owner)
            .ok_or_else(|| Error::missing("template"))?
            .1;
        let text =
            std::str::from_utf8(bytes).map_err(|e| Error::invalid("template", e.to_string()))?;
        let start = text
            .find(marker)
            .ok_or_else(|| Error::missing("unselected marker"))? as u64;
        let rows: Vec<_> = dispositions
            .as_array()
            .ok_or_else(|| Error::invalid("dispositions", "expected array"))?
            .iter()
            .filter(|row| {
                let span = &row["unit"]["span"];
                span["artifact_id"] == owner
                    && span["start"].as_u64().is_some_and(|a| a <= start)
                    && span["end"]
                        .as_u64()
                        .is_some_and(|b| b >= start + marker.len() as u64)
                    && row["unit"]["universe"] == "lexical_trivia"
            })
            .collect();
        require(
            !rows.is_empty() && rows.iter().all(|row| row["disposition"] != "consumed"),
            "unused macro/unselected body is a denominator, never actual consumption",
        )?;
    }
    let observation: Value =
        serde_json::from_slice(&get("forward-observations")?.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("observations", e.to_string()))?;
    require(
        observation["static_branches_are_runtime_coverage"] == false,
        "static branches are not runtime coverage",
    )?;
    let events = observation["observations"]
        .as_array()
        .ok_or_else(|| Error::missing("native observations"))?;
    require(
        events.iter().any(|event| {
            event["event"] == "lookup"
                && event["direct"]["pointer"] == "/enabled"
                && event["direct"]["span"]["artifact_id"] == "content"
        }),
        "branch decision must bind actual original JSON condition",
    )?;
    if case.mutation != "branch" {
        require(
            events.iter().any(|event| {
                event["event"] == "lookup"
                    && event["direct"]["pointer"] == "/user/name"
                    && event["direct"]["span"]["artifact_id"] == "content"
            }),
            "selected included name must bind original JSON value",
        )?;
        require(
            observation["dependencies"]
                .as_array()
                .is_some_and(|dependencies| {
                    dependencies.iter().any(|d| {
                        d["kind"] == "include"
                            && d["target"] == "include.html"
                            && d["present"] == true
                    })
                }),
            "actual include must remain explicit dependency",
        )?;
        if case.environment {
            require(
                events.iter().any(|event| {
                    event["event"] == "function"
                        && event["name"] == "get_env"
                        && event["origin_unknown"] == false
                        && event["direct"]["span"]["artifact_id"] == "escaping-policy"
                        && event["direct"]["pointer"] == "/environment/GREETING"
                }),
                "environment contribution must have actual selected structural-source policy ownership",
            )?;
        }
    }
    let provenance: Value =
        serde_json::from_slice(&get("forward-provenance")?.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("provenance", e.to_string()))?;
    let mut invocation_sha256 = None;
    for artifact in evaluation
        .evidence
        .iter()
        .filter(|a| a.metadata.role() == "invocation")
    {
        let bytes = artifact.read_bytes(16_777_216, &NeverCancel)?;
        if serde_json::from_slice::<Value>(&bytes)
            .is_ok_and(|v| v["operation"]["operation"] == "render")
        {
            invocation_sha256 = Some(sha256(&bytes));
            break;
        }
    }
    let invocation_sha256 =
        invocation_sha256.ok_or_else(|| Error::missing("forward invocation"))?;
    require(
        provenance["invocation_sha256"] == invocation_sha256,
        "provenance must bind exact ordinary forward invocation",
    )?;
    for edge in provenance["edges"]
        .as_array()
        .ok_or_else(|| Error::missing("provenance edges"))?
    {
        if edge["output"]["kind"] == "known" {
            require(
                edge["output"]["selector"]["span"]["artifact_id"] == "primary",
                "known output provenance must refer to the actual primary document",
            )?;
        }
        for source in edge["sources"]
            .as_array()
            .ok_or_else(|| Error::missing("edge sources"))?
        {
            if source["kind"] == "known" {
                require(
                    source["selector"]["span"]["artifact_id"]
                        .as_str()
                        .is_some_and(|id| owners.contains(id)),
                    "known provenance cannot invent owners outside host ledger",
                )?;
            }
        }
    }
    Ok(json!({"original_owners":owners,"navigation":navigation,
        "complete_original_lexical_partitions":true,"complete_output_lexical_partition":true,"unselected_units_not_consumed":true,
        "forward_invocation_sha256":invocation_sha256,
        "inverse":"absent","preservation_not_certified_by_consumption":true}))
}
