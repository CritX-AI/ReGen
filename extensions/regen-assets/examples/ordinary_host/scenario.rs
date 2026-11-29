// SPDX-License-Identifier: Apache-2.0
use super::{binding, io_error, json_bytes, media, read, write};
use regen_assets::{Language, provider::policy_logical_id};
use regen_build::{self as build, ProviderRegistry, assurance};
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, BorrowedReader, Error, NeverCancel, ReadError,
    Result, contracts::*, sha256,
};
use regen_formats::json::Document;
use serde_json::{Value, json};
use std::{collections::BTreeSet, io::Write, path::Path};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mutation {
    None,
    Empty,
    Value,
    Branch,
    Syntax,
    Missing,
    Changed,
    Corrupt,
    Replay,
}
#[derive(Clone, Copy)]
pub struct Case {
    pub name: &'static str,
    family: usize,
    mode: &'static str,
    mutation: Mutation,
}
macro_rules! case {
    ($name:literal,$family:literal,$mode:literal,$mutation:ident) => {
        Case {
            name: $name,
            family: $family,
            mode: $mode,
            mutation: Mutation::$mutation,
        }
    };
}
pub const CASES: &[Case] = &[
    case!("opaque", 0, "opaque", None),
    case!("opaque-empty", 0, "opaque", Empty),
    case!("opaque-wrong-value", 0, "opaque", Value),
    case!("opaque-replayed-policy", 0, "opaque", Replay),
    case!("css", 1, "stylesheet", None),
    case!("css-empty", 1, "stylesheet", Empty),
    case!("css-wrong-value", 1, "stylesheet", Value),
    case!("css-malformed", 1, "stylesheet", Syntax),
    case!("css-replayed-policy", 1, "stylesheet", Replay),
    case!("script", 2, "script", None),
    case!("script-empty", 2, "script", Empty),
    case!("script-wrong-value", 2, "script", Value),
    case!("script-wrong-branch", 2, "script", Branch),
    case!("script-malformed", 2, "script", Syntax),
    case!("script-replayed-policy", 2, "script", Replay),
    case!("module", 2, "module", None),
    case!("module-empty", 2, "module", Empty),
    case!("module-wrong-value", 2, "module", Value),
    case!("module-malformed", 2, "module", Syntax),
    case!("module-missing-resource", 2, "module", Missing),
    case!("module-corrupt-resource", 2, "module", Corrupt),
    case!("module-replayed-policy", 2, "module", Replay),
    case!("scss", 3, "stylesheet", None),
    case!("scss-empty", 3, "stylesheet", Empty),
    case!("scss-wrong-value", 3, "stylesheet", Value),
    case!("scss-wrong-branch", 3, "stylesheet", Branch),
    case!("scss-malformed", 3, "stylesheet", Syntax),
    case!("scss-missing-resource", 3, "stylesheet", Missing),
    case!("scss-changed-resource", 3, "stylesheet", Changed),
    case!("scss-corrupt-resource", 3, "stylesheet", Corrupt),
    case!("scss-replayed-policy", 3, "stylesheet", Replay),
    case!("sass", 4, "stylesheet", None),
    case!("sass-empty", 4, "stylesheet", Empty),
    case!("sass-wrong-value", 4, "stylesheet", Value),
    case!("sass-wrong-branch", 4, "stylesheet", Branch),
    case!("sass-malformed", 4, "stylesheet", Syntax),
    case!("sass-missing-resource", 4, "stylesheet", Missing),
    case!("sass-changed-resource", 4, "stylesheet", Changed),
    case!("sass-corrupt-resource", 4, "stylesheet", Corrupt),
    case!("sass-replayed-policy", 4, "stylesheet", Replay),
];
const UNIVERSES: [&str; 6] = [
    "source_bytes",
    "lexical_trivia",
    "syntax",
    "typed_values",
    "domain_obligations",
    "program_branches",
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
        for (index, (artifact, bytes)) in self.entries.iter().enumerate() {
            let name = format!("{index:04}.bin");
            write(&root.join(&name), bytes)?;
            inventory.push(json!({"artifact":artifact,"path":name}));
        }
        write(&root.join("inventory.json"), &json_bytes(&inventory)?)
    }
}
fn resource(artifact: &Value, kind: &str) -> Value {
    json!({"logical_id":format!("{}.json",artifact["id"].as_str().expect("captured ID")),"kind":kind,"artifact":artifact,"base":null})
}
fn scoped_policy(artifact: &Value, adapter: &Value) -> Result<Value> {
    Ok(
        json!({"logical_id":policy_logical_id(adapter["adapter_id"].as_str().ok_or_else(||Error::missing("adapter ID"))?)?,"kind":"data","artifact":artifact,"base":null}),
    )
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
fn port(artifact: &Value) -> Value {
    json!({"role":artifact["role"],"artifact_id":artifact["id"]})
}
fn seal(plan: &mut Value, limits: &Limits) -> Result<Vec<u8>> {
    let bytes = json_bytes(plan)?;
    let document = Document::parse(&bytes, limits)?;
    build::wire::with_plan(&document, |typed| {
        for (index, node) in typed.nodes.iter().enumerate() {
            plan["nodes"][index]["resources"]["closure_sha256"] =
                json!(build::resource_closure_sha256(node.resources)?);
        }
        Ok(())
    })?;
    json_bytes(plan)
}
struct Product<'a> {
    id: String,
    role: &'a str,
    media: &'a str,
    profile: &'a BindingStorage,
    kind: &'a str,
}
fn reports<'a>(
    stage: &str,
    language: Language,
    operation: &str,
    profile: &'a BindingStorage,
) -> Vec<Product<'a>> {
    let mut roles = vec!["asset-inventory", "source-units", "output-inventory"];
    if operation == "transform" {
        roles.extend(["dispositions", "output-units", "disclosures", "provenance"]);
    }
    if operation == "compare" {
        roles.push("comparison");
    }
    if language != Language::Copy {
        roles.push("parser-observations");
        if !roles.contains(&"disclosures") {
            roles.push("disclosures");
        }
    }
    if operation == "index" {
        roles.push("empty-inventories");
    }
    roles
        .into_iter()
        .map(|role| Product {
            id: format!("{stage}-{role}"),
            role,
            media: "application/json",
            profile,
            kind: "report",
        })
        .collect()
}
fn stage(
    blobs: &mut Blobs,
    id: &str,
    operation: &Value,
    ports: Vec<Value>,
    products: Vec<Product<'_>>,
    resources: &[Value],
    common: &BindingStorage,
) -> Result<Value> {
    let mut resources = resources.to_vec();
    let mut outputs = Vec::new();
    for product in products {
        let declaration = json!({"id":product.id,"role":product.role,"media_type":product.media,"profile":product.profile,"kind":product.kind,"maximum_bytes":if product.kind=="report" {16_777_216} else {1_048_576}});
        let artifact = blobs.json(
            &format!("decl-{id}-{}", product.role),
            "output-declaration",
            common,
            &declaration,
        )?;
        resources.push(resource(&artifact, "data"));
        outputs.push(json!({"role":product.role,"kind":product.kind,"minimum":1,"maximum":1,"media_profiles":[{"media_type":product.media,"profile":product.profile}]}));
    }
    Ok(
        json!({"id":id,"kind":"adapter","operation":operation,"inputs":ports,
        "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},"outputs":outputs,"depends_on":[]}),
    )
}
pub fn require(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::invalid("consumer_invariant", message))
    }
}
fn dimension(evaluation: &assurance::AssuranceEvaluation, dimension: Dimension) -> Result<Verdict> {
    evaluation
        .dimensions
        .iter()
        .find(|d| d.dimension == dimension)
        .map(|d| d.verdict)
        .ok_or_else(|| Error::missing("requested dimension"))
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
        let name = format!("{index:04}.bin");
        write_payload(&root.join(&name), artifact)?;
        inventory.push(json!({"artifact":artifact.metadata,"path":name}));
    }
    write(&root.join("inventory.json"), &json_bytes(&inventory)?)
}
fn source(case: &Case) -> Vec<u8> {
    if case.mutation == Mutation::Empty {
        return Vec::new();
    }
    match case.family {
        0 => if case.mutation == Mutation::Value { b"opaque\0changed\xff\r\n".to_vec() } else { b"opaque\0original\xff\r\n".to_vec() },
        1 => match case.mutation { Mutation::Syntax => b"a{color:\"unterminated".to_vec(), Mutation::Value => b"/* original */a { width: 7px; }\r\n".to_vec(), _ => b"/* original */a { width: 6px; }\r\n".to_vec() },
        2 if case.mode == "script" => match case.mutation {
            Mutation::Syntax => b"export default 1;".to_vec(),
            Mutation::Value => b"if(false){globalThis.unselected=99;}globalThis.answer=1+3;".to_vec(),
            Mutation::Branch => b"if(true){globalThis.unselected=99;}globalThis.answer=1+2;".to_vec(),
            _ => b"if(false){globalThis.unselected=99;}globalThis.answer=1+2;".to_vec(),
        },
        2 => match case.mutation {
            Mutation::Syntax => b"with(scope){}".to_vec(),
            Mutation::Value => b"import {value} from './dep.js';export const answer=value+4;".to_vec(),
            _ => b"import {value} from './dep.js';export const answer=value+3;".to_vec(),
        },
        3 => match case.mutation {
            Mutation::Syntax => b"a{width:1px".to_vec(),
            Mutation::Value => b"@use 'tokens';@if false{.unselected{width:99px}}a{width:tokens.$n*4px}".to_vec(),
            Mutation::Branch => b"@use 'tokens';@if true{.unselected{width:99px}}a{width:tokens.$n*3px}".to_vec(),
            _ => b"@use 'tokens';@if false{.unselected{width:99px}}a{width:tokens.$n*3px}".to_vec(),
        },
        _ => match case.mutation {
            Mutation::Syntax => b"a\n width: (1 +\n".to_vec(),
            Mutation::Value => b"@use 'tokens'\n@if false\n  .unselected\n    width: 99px\na\n  width: tokens.$n * 4px\n".to_vec(),
            Mutation::Branch => b"@use 'tokens'\n@if true\n  .unselected\n    width: 99px\na\n  width: tokens.$n * 3px\n".to_vec(),
            _ => b"@use 'tokens'\n@if false\n  .unselected\n    width: 99px\na\n  width: tokens.$n * 3px\n".to_vec(),
        },
    }
}
fn expected_name(case: &Case) -> &'static str {
    match (case.family, case.mode, case.mutation == Mutation::Empty) {
        (0, _, false) => "opaque.bin",
        (0, _, true) => "opaque-empty.bin",
        (1, _, false) => "css.css",
        (1, _, true) => "css-empty.css",
        (2, "script", false) => "script.js",
        (2, "module", false) => "module.js",
        (2, _, true) => "javascript-empty.js",
        (3, _, false) => "scss.css",
        (4, _, false) => "sass.css",
        _ => "sass-empty.css",
    }
}
/// Adversarial artifact-reader boundary only; never a fake parser or engine.
/// The bound original is retained separately from these delivered changed bytes.
struct Challenge<'a> {
    reader: BorrowedReader<'a>,
    corrupt: bool,
}
impl ArtifactReader for Challenge<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        bytes: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let n = self.reader.read_at(artifact, offset, bytes)?;
        if self.corrupt && artifact.id.0 == "dependency" && offset == 0 && n != 0 {
            bytes[0] ^= 1;
        }
        Ok(n)
    }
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
    expected_root: &Path,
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
    let language = super::LANGUAGES[case.family];
    let output_provider = if case.family >= 3 { 5 } else { case.family };
    let output_language = if case.family >= 3 {
        Language::Css
    } else {
        language
    };
    let common = binding(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    )?;
    let profile = binding(language.profile(), regen_core::PROFILES_BYTES)?;
    let output_profile = binding(output_language.profile(), regen_core::PROFILES_BYTES)?;
    let config_schema = binding(
        "regen.assets-config/1",
        include_bytes!("../../contracts/config.schema.json"),
    )?;
    let result_profile = binding(
        "regen.assets-result/1",
        include_bytes!("../../contracts/result.schema.json"),
    )?;
    let json_profile = binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES)?;
    let mut blobs = Blobs::default();
    let mut shared = Vec::new();
    for (id, bytes) in [
        (
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        ),
        (
            "regen.assets-config/1",
            include_bytes!("../../contracts/config.schema.json").as_slice(),
        ),
        (
            "regen.assets-result/1",
            include_bytes!("../../contracts/result.schema.json").as_slice(),
        ),
        (
            "urn:regen:source:empty-inventories:1",
            regen_core::EMPTY_INVENTORIES_SCHEMA_BYTES,
        ),
        ("regen-profiles", regen_core::PROFILES_BYTES),
    ] {
        let artifact = blobs.add(
            &format!("schema-{}", shared.len()),
            "schema",
            "application/json",
            &binding(id, bytes)?,
            bytes.to_vec(),
        )?;
        shared.push(resource(&artifact, "schema"));
    }
    let extension = match language {
        Language::Copy => "bin",
        Language::Css => "css",
        Language::Javascript => "js",
        Language::Scss => "scss",
        Language::Sass => "sass",
    };
    let input_path = format!("entry.{extension}");
    let output_path = if case.family >= 3 {
        "output.css".to_owned()
    } else {
        format!("output.{extension}")
    };
    let input = blobs.add(
        "original",
        "source",
        media(language),
        &profile,
        source(case),
    )?;
    let mut source_resources = Vec::new();
    let mut resource_plans = Vec::new();
    let mut dependencies = Vec::new();
    let mut ledger = vec![input.clone()];
    if case.mutation != Mutation::Empty
        && (case.family >= 3 || (case.family == 2 && case.mode == "module"))
    {
        let (
            dependency_path,
            unused_path,
            syntax,
            resource_mode,
            dependency_bytes,
            unused_bytes,
            request,
        ) = match case.family {
            2 => (
                "dep.js",
                "unused.js",
                "javascript",
                "module",
                b"export const value=2;".as_slice(),
                b"export const unselected=97;".as_slice(),
                "./dep.js",
            ),
            3 => (
                "_tokens.scss",
                "_unused.scss",
                "scss",
                "stylesheet",
                if case.mutation == Mutation::Changed {
                    b"$n:3;".as_slice()
                } else {
                    b"$n:2;".as_slice()
                },
                b".unused{width:97px}".as_slice(),
                "tokens",
            ),
            _ => (
                "_tokens.sass",
                "_unused.sass",
                "sass",
                "stylesheet",
                if case.mutation == Mutation::Changed {
                    b"$n: 3\n".as_slice()
                } else {
                    b"$n: 2\n".as_slice()
                },
                b".unused\n  width: 97px\n".as_slice(),
                "tokens",
            ),
        };
        for (id, path, bytes, aliases) in [
            (
                "dependency",
                dependency_path,
                dependency_bytes,
                if case.family >= 3 {
                    vec!["tokens"]
                } else {
                    vec![]
                },
            ),
            ("unselected-resource", unused_path, unused_bytes, vec![]),
        ] {
            let artifact = blobs.add(
                id,
                "source-resource",
                media(language),
                &profile,
                bytes.to_vec(),
            )?;
            resource_plans.push(json!({"logical_id":path,"syntax":syntax,"mode":resource_mode,"aliases":aliases,"dependencies":[]}));
            if !(case.mutation == Mutation::Missing && id == "dependency") {
                source_resources.push(json!({"logical_id":path,"kind":if case.family>=3 {"partial"} else {"import"},"artifact":artifact,"base":null}));
                ledger.push(artifact);
            }
        }
        dependencies.push(json!({"request":request,"target":dependency_path}));
    }
    shared.extend(source_resources.clone());
    let source_policy_value = json!({"format":"regen.assets-config/1","files":[{"artifact":"original","path":input_path,
        "output_id":"primary","output_path":output_path,"source_support_id":null,"mode":case.mode,"minify":language!=Language::Copy,
        "stage_owner":implementations[case.family]["adapter_id"],"notices":[],"dependencies":dependencies}],
        "resources":resource_plans,"loss_policy":if language==Language::Copy {None} else {Some("source-loss")},"comparison":"not_requested"});
    let forward_config = blobs.json(
        "forward-config",
        "configuration",
        &config_schema,
        &source_policy_value,
    )?;
    let source_policy = blobs.json(
        "source-policy",
        "asset-policy",
        &config_schema,
        &source_policy_value,
    )?;
    shared.push(scoped_policy(
        &source_policy,
        &implementations[case.family],
    )?);
    // Generated CSS is not reinterpreted as SCSS/Sass. Its separate explicit
    // policy has no source @use edge; resource ownership remains independently
    // visible in the exact ordinary closure and original ledger.
    if output_provider != case.family {
        let output_policy = blobs.json("generated-policy","asset-policy",&config_schema,&json!({"format":"regen.assets-config/1",
            "files":[{"artifact":"primary","path":output_path,"output_id":null,"output_path":null,"source_support_id":null,
                "mode":"stylesheet","minify":false,"stage_owner":implementations[output_provider]["adapter_id"],"notices":[],"dependencies":[]}],
            "resources":resource_plans,"loss_policy":null,"comparison":"not_requested"}))?;
        shared.push(scoped_policy(
            &output_policy,
            &implementations[output_provider],
        )?);
    }
    shared.push(resource(&forward_config, "data"));
    let mut allowed_losses = vec![json!("forward-config")];
    if language != Language::Copy {
        let loss = blobs.add(
            "source-loss",
            "loss-policy",
            "application/json",
            &common,
            include_bytes!("../../contracts/source-loss.json").to_vec(),
        )?;
        shared.push(resource(&loss, "data"));
        allowed_losses.push(json!("source-loss"));
    }
    let parser_indices = [case.family, output_provider];
    let parser_count = if case.family == output_provider { 1 } else { 2 };
    for &index in &parser_indices[..parser_count] {
        let parser_profile = if index == output_provider {
            &output_profile
        } else {
            &profile
        };
        let parse_config = blobs.json(&format!("parse-config-{index}"),"configuration",&common,&json!({"format":"regen.parse-config/1","profile":parser_profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}))?;
        shared.push(resource(&parse_config, "data"));
        let parser = operation(
            &implementations[index],
            "parse",
            parser_profile,
            &parse_config,
            &common,
        );
        let validator = blobs.json(
            &format!("validator-{index}"),
            "format-validator",
            &common,
            &parser,
        )?;
        shared.push(resource(&validator, "data"));
    }
    let source_universes = if language == Language::Copy {
        vec!["source_bytes", "domain_obligations"]
    } else {
        UNIVERSES.to_vec()
    };
    let output_universes = if language == Language::Copy {
        vec!["source_bytes"]
    } else {
        vec![
            "source_bytes",
            "lexical_trivia",
            "syntax",
            "typed_values",
            "program_branches",
        ]
    };
    let mut extractors = Vec::new();
    for (name, index, profile, universes) in [
        ("source", case.family, &profile, source_universes),
        ("output", output_provider, &output_profile, output_universes),
    ] {
        let config = blobs.json(&format!("extract-config-{name}"),"configuration",&common,&json!({"format":"regen.extract-config/1","profile":profile,"universes":universes,"include_unexecuted_branches":true,"malformed_intervals":"retain_unknown"}))?;
        extractors.push(operation(
            &implementations[index],
            "index",
            profile,
            &config,
            &common,
        ));
    }
    let equivalence = json!({"id":{"id":"asset-source-policy","version":"1.0.0","sha256":config_schema.digest()},
        "object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported","unicode":"scalar_exact",
        "absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved","trivia":"significant","datetime":"typed_components","allowed_losses":allowed_losses});
    let relation_policy = blobs.json(
        "relation-policy",
        "configuration",
        &common,
        &json!({"format":"regen.compare-config/1","policy":equivalence,"expected_relation":null}),
    )?;
    let expected_bytes = read(
        &expected_root.join(expected_name(case)),
        limits.output_bytes.min(limits.memory_bytes / 16),
    )?;
    let expected = blobs.add(
        "expected-primary",
        "primary",
        media(output_language),
        &output_profile,
        expected_bytes,
    )?;
    let manifest = blobs.json(
        "expected-manifest",
        "expected-manifest",
        &common,
        &json!([expected]),
    )?;
    let specification = blobs.json("relation-specification","relation-specification",&json_profile,&json!({"format":"regen.assets-consumer-relation/1",
        "source_semantics":"opaque exact bytes; CSS width 6px; script answer 3 and dead branch absent; module preserves explicit import and adds 3; Sass tokens.n=2 times 3px and dead branch absent",
        "expected_file":expected_name(case),"expected_sha256":expected["sha256"],"expected_bytes":expected["bytes"],
        "selection":"caller freezes independent expected bytes before launching F; never generated by this consumer","comparison":"exact ordered primary bytes"}))?;
    let relation = json!({"id":{"id":"independent-expected-assets","version":"1.0.0","sha256":specification["sha256"]},
        "specification":{"sha256":specification["sha256"],"bytes":specification["bytes"]},"policy":{"artifact":relation_policy,"schema":common},
        "oracle":{"kind":"expected_artifacts","manifest":manifest,"artifacts":[expected]},"selection_manifest":manifest});
    let policy = json!({"dimensions":["format_validity","structural_reconciliation","structural_preservation","semantic_round_trip","host_byte_round_trip","forward_domain_validation","input_isolation","determinism_observation"],
        "equivalence":equivalence,"inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":extractors[0],"expected_relation":relation,"isolation":"trusted_in_process","payload_disclosure_required":true});
    let policy_bytes = json_bytes(&policy)?;
    let policy_artifact = blobs.add(
        "evaluation-policy",
        "evaluation-policy",
        "application/json",
        &common,
        policy_bytes.clone(),
    )?;
    let environment = json_bytes(
        &json!({"ambient_imports":false,"ambient_path_discovery":false,"worker_environment":"cleared by ordinary registration"}),
    )?;
    write(&root.join("environment.json"), &environment)?;
    let platform = blobs.json("platform","platform",&common,&json!({"os":std::env::consts::OS,"architecture":std::env::consts::ARCH,"target":"compiled-pure",
        "toolchain":toolchain,"runtime_closure":{"sha256":sha256(runtime),"bytes":runtime.len()},"environment_sha256":sha256(&environment),
        "isolation":{"requested":"trusted_in_process","actual":"input_isolation_not_enforced","controls":[],"ambient_capabilities":[],
            "limitations":["native worker controls do not isolate the trusted in-process wrapper","runtime/load races and independent native qualification remain outside this consumer"]}}))?;
    for artifact in [
        &policy_artifact,
        &platform,
        &expected,
        &manifest,
        &relation_policy,
        &specification,
    ] {
        shared.push(resource(artifact, "data"));
    }
    let forward = operation(
        &implementations[case.family],
        "transform",
        &profile,
        &forward_config,
        &config_schema,
    );
    let mut products = reports("forward", language, "transform", &result_profile);
    products.insert(
        0,
        Product {
            id: "primary".into(),
            role: "primary",
            media: media(output_language),
            profile: &output_profile,
            kind: "primary_required",
        },
    );
    let mut nodes = vec![stage(
        &mut blobs,
        "forward",
        &forward,
        vec![port(&input)],
        products,
        &shared,
        &common,
    )?];
    for (index, artifact) in ledger.iter().enumerate() {
        let id = if index == 0 {
            "extractor".to_owned()
        } else {
            format!("extractor-{index}")
        };
        nodes.push(stage(
            &mut blobs,
            &id,
            &extractors[0],
            vec![port(artifact)],
            reports(&id, language, "index", &result_profile),
            &shared,
            &common,
        )?);
    }
    nodes.push(stage(
        &mut blobs,
        "output-extractor",
        &extractors[1],
        vec![json!({"role":"primary","artifact_id":"primary"})],
        reports(
            "output-extractor",
            output_language,
            "index",
            &result_profile,
        ),
        &shared,
        &common,
    )?);
    let mut plan = json!({"format":"regen.build-plan/1","inputs":[input],"nodes":nodes,"destinations":[],"limits":limits});
    let plan_bytes = seal(&mut plan, limits)?;
    write(&root.join("plan.json"), &plan_bytes)?;
    blobs.retain(&root.join("source"))?;
    let registered = if case.mutation == Mutation::Replay {
        let mut stale = policy.clone();
        stale["equivalence"]["trivia"] = json!("ignored");
        json_bytes(&stale)?
    } else {
        policy_bytes
    };
    write(&root.join("registered-policy.json"), &registered)?;
    if case.mutation == Mutation::Corrupt {
        write(
            &root.join("reader-challenge.json"),
            &json_bytes(
                &json!({"artifact":"dependency","offset":0,"mutation":"first byte XOR 1 after binding; original source inventory retained","expected_boundary":"source_digest"}),
            )?,
        )?;
    }
    registry.bind_policy_bytes("forward", &registered, limits)?;
    let reader = Challenge {
        reader: blobs.reader()?,
        corrupt: case.mutation == Mutation::Corrupt,
    };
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
    if matches!(
        case.mutation,
        Mutation::Syntax | Mutation::Missing | Mutation::Corrupt | Mutation::Replay
    ) {
        let error = attempt.result.err().ok_or_else(|| {
            Error::invalid(
                "expected_rejection",
                "negative input unexpectedly completed",
            )
        })?;
        write(
            &root.join("rejection.json"),
            &json_bytes(
                &json!({"disposition":error.disposition,"code":error.code,"phase":error.phase,"message":error.message}),
            )?,
        )?;
        let code = match case.mutation {
            Mutation::Corrupt => "source_digest",
            Mutation::Replay => "evaluation_policy_binding",
            _ => "original_format_validity",
        };
        require(
            error.code == code,
            "negative case must fail its own integrity/policy/grammar/resource boundary",
        )?;
        if case.mutation == Mutation::Syntax {
            require(
                error.disposition == Disposition::InvalidInput,
                "malformed source must be invalid input, not a transport failure",
            )?;
            require(
                !attempt.rejection_evidence.is_empty(),
                "actual parser rejection must retain host-admitted reports",
            )?;
        }
        if case.mutation == Mutation::Missing {
            require(
                error.disposition == Disposition::DependencyIncomplete,
                "missing resource is not malformed grammar",
            )?;
        }
        return Ok(
            json!({"case":case.name,"expected_rejection":error.code,"disposition":error.disposition,"qualification":"not_claimed"}),
        );
    }
    let evaluation = match attempt.result {
        Ok(result) => result,
        Err(error) => {
            write(
                &root.join("rejection.json"),
                &json_bytes(
                    &json!({"disposition":error.disposition,"code":error.code,"phase":error.phase,"message":error.message}),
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
    let expected_verdict = if matches!(
        case.mutation,
        Mutation::Value | Mutation::Branch | Mutation::Changed
    ) {
        Verdict::Fail
    } else {
        Verdict::Pass
    };
    require(
        dimension(&evaluation, Dimension::ForwardDomainValidation)? == expected_verdict,
        "independent prebound primary oracle must challenge changed value/branch/resource",
    )?;
    for dimension_name in [
        Dimension::SemanticRoundTrip,
        Dimension::HostByteRoundTrip,
        Dimension::InputIsolation,
    ] {
        require(
            dimension(&evaluation, dimension_name)? == Verdict::Unsupported,
            "missing inverse and trusted wrapper isolation stay unsupported",
        )?;
    }
    require(
        evaluation.reconstruction.is_none() && evaluation.byte_observations.is_empty(),
        "no original/identity inverse substitution",
    )?;
    require(
        dimension(&evaluation, Dimension::FormatValidity)? == Verdict::Pass,
        "actual original/output grammar must validate",
    )?;
    require(
        dimension(&evaluation, Dimension::StructuralReconciliation)? == Verdict::Pass,
        "exact independent source populations must reconcile",
    )?;
    require(
        dimension(&evaluation, Dimension::StructuralPreservation)? != Verdict::Pass,
        "F policy consumption/exclusion is not preservation",
    )?;
    require(
        dimension(&evaluation, Dimension::DeterminismObservation)? == Verdict::NotRun,
        "one run does not prove determinism",
    )?;
    let invariants = inspect(&evaluation, &blobs, &ledger, language)?;
    write(
        &root.join("consumer-invariants.json"),
        &json_bytes(&invariants)?,
    )?;
    let actual = evaluation
        .forward
        .get("primary")
        .ok_or_else(|| Error::missing("actual primary"))?;
    let expected_bytes = &blobs
        .entries
        .iter()
        .find(|(a, _)| a.id() == "expected-primary")
        .ok_or_else(|| Error::missing("frozen expected bytes"))?
        .1;
    let comparison = compare(
        ComparisonInputs {
            case,
            root: &root,
            implementations,
            provider: output_provider,
            language: output_language,
            profile: &output_profile,
            common: &common,
            config_schema: &config_schema,
            result_profile: &result_profile,
            equivalence: &equivalence,
            actual: actual.read_bytes(1_048_576, &NeverCancel)?.as_ref(),
            expected: expected_bytes,
            limits,
            originals: &blobs,
            source_resources: &source_resources,
            resource_plans: &resource_plans,
            dependencies: &dependencies,
        },
        comparison_registry,
    )?;
    Ok(
        json!({"case":case.name,"forward_domain_validation":dimension(&evaluation,Dimension::ForwardDomainValidation)?,"native_source_comparison":comparison,
        "structural_preservation":dimension(&evaluation,Dimension::StructuralPreservation)?,"inverse":"absent","qualification":"not_claimed"}),
    )
}

fn inspect(
    evaluation: &assurance::AssuranceEvaluation,
    blobs: &Blobs,
    ledger: &[Value],
    language: Language,
) -> Result<Value> {
    let owners: BTreeSet<_> = ledger
        .iter()
        .map(|a| a["id"].as_str().expect("captured ID"))
        .collect();
    require(
        evaluation
            .coverage
            .iter()
            .map(|row| row.artifact.as_str())
            .collect::<BTreeSet<_>>()
            == owners,
        "every original import/partial/unselected source must retain its own independent owner",
    )?;
    let mut navigation = Vec::new();
    for (index, artifact) in ledger.iter().enumerate() {
        let id = if index == 0 {
            "extractor-source-units".to_owned()
        } else {
            format!("extractor-{index}-source-units")
        };
        let report = evaluation
            .evidence
            .iter()
            .find(|a| a.metadata.id() == id)
            .ok_or_else(|| Error::missing("independent per-artifact source report"))?;
        let units: Value = serde_json::from_slice(&report.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("units", e.to_string()))?;
        let owner = artifact["id"].as_str().expect("captured owner");
        let original = blobs
            .entries
            .iter()
            .find(|(a, _)| a.id() == owner)
            .ok_or_else(|| Error::missing("original bytes"))?;
        let mut end = 0u64;
        for unit in units
            .as_array()
            .ok_or_else(|| Error::invalid("units", "array required"))?
        {
            if unit["span"].is_null() {
                continue;
            }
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
                "source intervals bind exact original bytes and owner",
            )?;
            if unit["universe"] == "lexical_trivia" {
                require(start == end, "lexical leaves own all original bytes once")?;
                end = finish;
            }
            if language != Language::Copy {
                let source = std::str::from_utf8(&original.1)
                    .map_err(|e| Error::invalid("utf8", e.to_string()))?;
                require(
                    source.is_char_boundary(start as usize)
                        && source.is_char_boundary(finish as usize),
                    "text source intervals must align with Unicode scalar boundaries",
                )?;
                match (
                    regen_core::coordinates(source,start,regen_core::ColumnUnit::UnicodeScalar),
                    regen_core::coordinates(source,finish,regen_core::ColumnUnit::UnicodeScalar),
                ) {
                    (Ok(a),Ok(b)) => navigation.push(json!({"unit":unit["id"],"span":span,"start":{"line":a.line,"column":a.column},"end":{"line":b.line,"column":b.column}})),
                    (Err(error),_) | (_,Err(error)) => {
                        // A byte-owned leaf can end between CR and LF. Retain
                        // its denominator, but never invent an editor position.
                        if error.code != "span" { return Err(error); }
                        navigation.push(json!({"unit":unit["id"],"span":span,"start":null,"end":null,"unavailable":{"code":error.code,"reason":error.message}}));
                    }
                }
            }
        }
        if language != Language::Copy {
            require(
                end == original.0.len(),
                "unused and unselected original source must not disappear from lexical denominator",
            )?;
        }
        if language != Language::Copy {
            let empty_id = if index == 0 {
                "extractor-empty-inventories".to_owned()
            } else {
                format!("extractor-{index}-empty-inventories")
            };
            let empty = evaluation
                .evidence
                .iter()
                .find(|a| a.metadata.id() == empty_id)
                .ok_or_else(|| Error::missing("exact empty inventory report"))?;
            let empty: Value = serde_json::from_slice(&empty.read_bytes(16_777_216, &NeverCancel)?)
                .map_err(|e| Error::invalid("empty", e.to_string()))?;
            require(
                empty["artifact"] == *artifact,
                "zero inventory binds actual original artifact, not output or a guessed owner",
            )?;
            let has_branches = units
                .as_array()
                .expect("checked array")
                .iter()
                .any(|u| u["universe"] == "program_branches");
            require(
                empty["universes"].as_array().is_some_and(|rows| {
                    rows.iter().any(|row| row["universe"] == "program_branches") == !has_branches
                }),
                "native branch units or exact zero evidence, never a fabricated branch root",
            )?;
        }
    }
    let primary = evaluation
        .forward
        .get("primary")
        .ok_or_else(|| Error::missing("primary"))?;
    let output_report = evaluation
        .evidence
        .iter()
        .find(|a| a.metadata.id() == "output-extractor-source-units")
        .ok_or_else(|| Error::missing("independent output extraction"))?;
    let output_units: Value =
        serde_json::from_slice(&output_report.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("output_units", e.to_string()))?;
    let mut output_end = 0u64;
    for unit in output_units
        .as_array()
        .ok_or_else(|| Error::invalid("output_units", "array required"))?
    {
        if unit["span"].is_null() {
            continue;
        }
        let span = &unit["span"];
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
            "output extraction binds actual independent output bytes",
        )?;
        if unit["universe"] == "lexical_trivia" {
            require(
                start == output_end,
                "output lexical intervals are disjoint and complete",
            )?;
            output_end = end;
        }
    }
    if language != Language::Copy {
        require(
            output_end == primary.metadata.len(),
            "output lexical denominator covers the actual generated bytes",
        )?;
    }
    let inventory = evaluation
        .forward
        .get("forward-output-inventory")
        .ok_or_else(|| Error::missing("ordinary output inventory"))?;
    let inventory: Value = serde_json::from_slice(&inventory.read_bytes(16_777_216, &NeverCancel)?)
        .map_err(|e| Error::invalid("inventory", e.to_string()))?;
    require(
        inventory["entries"].as_array().is_some_and(|rows| {
            rows.len() == 1
                && rows[0]["artifact"]
                    == serde_json::to_value(&primary.metadata).expect("artifact serialization")
        }),
        "P/S inventory contains exact primary only, never reports",
    )?;
    let dispositions = evaluation
        .forward
        .get("forward-dispositions")
        .ok_or_else(|| Error::missing("dispositions"))?;
    let dispositions: Value =
        serde_json::from_slice(&dispositions.read_bytes(16_777_216, &NeverCancel)?)
            .map_err(|e| Error::invalid("dispositions", e.to_string()))?;
    for row in dispositions
        .as_array()
        .ok_or_else(|| Error::invalid("dispositions", "array required"))?
    {
        require(
            !row["unit"]["path"]
                .as_array()
                .is_some_and(|path| path.iter().any(|part| part == "static-branch-population")),
            "no artificial branches",
        )?;
        if row["unit"]["universe"] == "program_branches" {
            require(
                row["disposition"] == "excluded",
                "static original branches are source inventory, not observed runtime consumption",
            )?;
        }
    }
    Ok(
        json!({"original_owners":owners,"navigation":navigation,"exact_original_denominators":true,"report_outputs_separate_from_primary":true,
        "empty_branch_inventories_are_bound":true,"consumption_does_not_certify_preservation":true,"inverse":"absent","wrapper_input_isolation":"unsupported"}),
    )
}

struct ComparisonInputs<'a> {
    case: &'a Case,
    root: &'a Path,
    implementations: &'a [Value],
    provider: usize,
    language: Language,
    profile: &'a BindingStorage,
    common: &'a BindingStorage,
    config_schema: &'a BindingStorage,
    result_profile: &'a BindingStorage,
    equivalence: &'a Value,
    actual: &'a [u8],
    expected: &'a [u8],
    limits: &'a Limits,
    originals: &'a Blobs,
    source_resources: &'a [Value],
    resource_plans: &'a [Value],
    dependencies: &'a [Value],
}
fn compare(inputs: ComparisonInputs<'_>, registry: &mut ProviderRegistry<'_>) -> Result<Value> {
    let ComparisonInputs {
        case,
        root,
        implementations,
        provider,
        language,
        profile,
        common,
        config_schema,
        result_profile,
        equivalence,
        actual,
        expected,
        limits,
        originals,
        source_resources,
        resource_plans,
        dependencies,
    } = inputs;
    // This is an actual ordinary host Compare invocation, independent of F and
    // of the assurance host's exact expected-artifact byte oracle. The native
    // grammar implementation is shared/correlated, not a runtime-semantic proof.
    let mut blobs = Blobs::default();
    let mut resources = Vec::new();
    for (index, (id, bytes)) in [
        (
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        ),
        (
            "regen.assets-config/1",
            include_bytes!("../../contracts/config.schema.json").as_slice(),
        ),
        (
            "regen.assets-result/1",
            include_bytes!("../../contracts/result.schema.json").as_slice(),
        ),
        ("regen-profiles", regen_core::PROFILES_BYTES),
    ]
    .into_iter()
    .enumerate()
    {
        let artifact = blobs.add(
            &format!("comparison-schema-{index}"),
            "schema",
            "application/json",
            &binding(id, bytes)?,
            bytes.to_vec(),
        )?;
        resources.push(resource(&artifact, "schema"));
    }
    let left = blobs.add(
        "comparison-actual",
        "primary",
        media(language),
        profile,
        actual.to_vec(),
    )?;
    let right = blobs.add(
        "comparison-expected",
        "primary",
        media(language),
        profile,
        expected.to_vec(),
    )?;
    let module = language == Language::Javascript && case.mode == "module";
    if module {
        resources.extend_from_slice(source_resources);
    }
    // Exact source comparison also challenges changed minifier spelling. Native
    // grammar parsing still happens for both operands; no parser stand-in.
    let files = ["comparison-actual","comparison-expected"].map(|id|json!({"artifact":id,"path":"comparison.bin","output_id":null,"output_path":null,"source_support_id":null,"mode":case.mode,"minify":false,"stage_owner":implementations[provider]["adapter_id"],"notices":[],"dependencies":if module {dependencies} else {&[]}}));
    let asset_policy=blobs.json("comparison-asset-policy","asset-policy",config_schema,&json!({"format":"regen.assets-config/1","files":files,"resources":if module {resource_plans} else {&[]},"loss_policy":null,"comparison":"source_exact"}))?;
    resources.push(scoped_policy(&asset_policy, &implementations[provider])?);
    let config = blobs.json(
        "comparison-config",
        "configuration",
        common,
        &json!({"format":"regen.compare-config/1","policy":equivalence,"expected_relation":null}),
    )?;
    let compare = operation(
        &implementations[provider],
        "compare",
        profile,
        &config,
        common,
    );
    let parse_config=blobs.json("comparison-parse-config","configuration",common,&json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}))?;
    resources.push(resource(&parse_config, "data"));
    let parser = operation(
        &implementations[provider],
        "parse",
        profile,
        &parse_config,
        common,
    );
    let validator = blobs.json("comparison-validator", "format-validator", common, &parser)?;
    resources.push(resource(&validator, "data"));
    let policy = json!({"dimensions":["format_validity"],"equivalence":equivalence,"inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parser,"expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false});
    let policy_bytes = json_bytes(&policy)?;
    let policy_artifact = blobs.add(
        "comparison-policy",
        "evaluation-policy",
        "application/json",
        common,
        policy_bytes.clone(),
    )?;
    resources.push(resource(&policy_artifact, "data"));
    // Report products keep their actual bound asset-result schema/profile.
    // The ordinary host admits that schema; only P/S products need grammar
    // validation. Reports are not turned into an alternative JSON data profile.
    let node = stage(
        &mut blobs,
        "asset-comparison",
        &compare,
        vec![port(&left), port(&right)],
        reports("asset-comparison", language, "compare", result_profile),
        &resources,
        common,
    )?;
    let mut plan = json!({"format":"regen.build-plan/1","inputs":[left,right],"nodes":[node],"destinations":[],"limits":limits});
    let bytes = seal(&mut plan, limits)?;
    write(&root.join("comparison-plan.json"), &bytes)?;
    blobs.retain(&root.join("comparison-source"))?;
    registry.bind_policy_bytes("asset-comparison", &policy_bytes, limits)?;
    let mut reader = blobs.reader()?;
    if module {
        for resource in source_resources {
            let id = resource["artifact"]["id"]
                .as_str()
                .ok_or_else(|| Error::missing("resource ID"))?;
            let (metadata, bytes) = originals
                .entries
                .iter()
                .find(|(a, _)| a.id() == id)
                .ok_or_else(|| Error::missing("bound comparison dependency"))?;
            reader.insert(metadata, bytes)?;
        }
    }
    let document = Document::parse(&bytes, limits)?;
    let result = match build::wire::with_plan(&document, |plan| {
        build::evaluate(plan, case.name, &reader, registry, &NeverCancel)
    }) {
        Ok(result) => result,
        Err(error) => {
            write(
                &root.join("comparison-rejection.json"),
                &json_bytes(
                    &json!({"disposition":error.disposition,"code":error.code,"phase":error.phase,"message":error.message}),
                )?,
            )?;
            return Err(error);
        }
    };
    write(
        &root.join("comparison-evaluation.json"),
        &result.report_json()?,
    )?;
    retain_artifacts(&root.join("comparison-output"), result.generation.outputs())?;
    let output = result
        .generation
        .get("asset-comparison-comparison")
        .ok_or_else(|| Error::missing("actual asset comparator result"))?;
    let value: Value = serde_json::from_slice(&output.read_bytes(16_777_216, &NeverCancel)?)
        .map_err(|e| Error::invalid("comparison", e.to_string()))?;
    let expected_verdict = if actual == expected { "pass" } else { "fail" };
    require(
        value["verdict"] == expected_verdict,
        "actual comparator must reject changed primary output independently of F",
    )?;
    Ok(value["verdict"].clone())
}
