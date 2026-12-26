// SPDX-License-Identifier: Apache-2.0
//! Single-node application composition through the same compiled registry/DAG
//! used by custom providers. Actual executable identities are caller supplied.
use crate::EvaluationFailure;
use crate::{
    AcceptedGeneration, COMMON_SCHEMA_SHA256, DeclarationStorage, ExecutionIdentity,
    OUTPUT_DECLARATION_ROLE, PROFILES_SHA256,
};
use regen_core::{ArtifactStorage, BindingStorage, Error, Result, contracts::*};
use regen_formats::json::Document;
use serde::{Serialize, ser::SerializeStruct};
use serde_json::{Value, json};

#[derive(Debug)]
struct ResourceStorage {
    path: String,
    artifact: ArtifactStorage,
    kind: ResourceKind,
}
#[derive(Debug)]
pub struct BaselineClosure {
    pub source: ArtifactStorage,
    pub configuration: ArtifactStorage,
    additional_inputs: Vec<ArtifactStorage>,
    resources: Vec<ResourceStorage>,
    resource_closure_sha256: String,
}
impl Serialize for BaselineClosure {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let mut out = serializer.serialize_struct(
            "BaselineClosure",
            3 + usize::from(!self.additional_inputs.is_empty()),
        )?;
        out.serialize_field("source", &self.source)?;
        out.serialize_field("configuration", &self.configuration)?;
        if !self.additional_inputs.is_empty() {
            out.serialize_field("additional_inputs", &self.additional_inputs)?;
        }
        self.with_resources(|resources| {
            out.serialize_field("resource_set", resources)?;
            out.end()
        })
    }
}
impl BaselineClosure {
    pub fn with_resources<T>(&self, use_resources: impl FnOnce(&ResourceSet<'_>) -> T) -> T {
        let metadata: Vec<_> = self.resources.iter().map(|r| &r.artifact).collect();
        regen_core::with_artifact_views(&metadata, |artifacts| {
            let paths: Vec<_> = self.resources.iter().map(|r| Path(&r.path)).collect();
            let resources: Vec<_> = self
                .resources
                .iter()
                .enumerate()
                .map(|(i, r)| Resource {
                    logical_id: &paths[i],
                    artifact: &artifacts[i],
                    kind: r.kind,
                    base: None,
                })
                .collect();
            let refs: Vec<_> = resources.iter().collect();
            let digest = Digest(&self.resource_closure_sha256);
            use_resources(&ResourceSet {
                format: ResourceSetFormat,
                resolution: ResourceSetResolution,
                resources: &refs,
                closure_sha256: &digest,
            })
        })
    }
    fn resource(&self, id: &str) -> &ArtifactStorage {
        &self
            .resources
            .iter()
            .find(|r| r.artifact.id() == id)
            .expect("application resource construction")
            .artifact
    }
    fn push(
        &mut self,
        path: &str,
        id: &str,
        role: &str,
        profile: &BindingStorage,
        bytes: &[u8],
    ) -> Result<()> {
        self.resources.push(ResourceStorage {
            path: path.into(),
            artifact: ArtifactStorage::capture(
                id,
                role,
                "application/json",
                profile.clone(),
                bytes,
            )?,
            kind: ResourceKind::Data,
        });
        Ok(())
    }
    fn close(&mut self) -> Result<()> {
        self.resource_closure_sha256 = self.with_resources(crate::resource_closure_sha256)?;
        Ok(())
    }
}
fn artifact(
    id: &str,
    role: &str,
    document: &Document<'_>,
    profile: &BindingStorage,
) -> Result<ArtifactStorage> {
    profile.with_view(|profile| {
        let id = Id(id);
        let role = Id(role);
        let digest = Digest(document.digest());
        ArtifactStorage::from_view(&ArtifactRef {
            id: &id,
            role: &role,
            media_type: "application/json",
            profile,
            bytes: document.source().len() as u64,
            sha256: &digest,
            display_name: None,
        })
    })
}
fn prepare(
    inputs: &[(&str, &Document<'_>)],
    config: &Document<'_>,
    declaration: &Document<'_>,
    primary_resource: bool,
    limits: &Limits,
) -> Result<(BaselineClosure, DeclarationStorage)> {
    limits.validate()?;
    if inputs.is_empty() {
        return Err(Error::invalid(
            "baseline_inputs",
            "at least one named input is required",
        ));
    }
    if limits.resources
        < 7 + if primary_resource {
            inputs.len() as u64
        } else {
            0
        }
        || limits.artifacts < 1 + inputs.len() as u64
        || limits.outputs < 1
    {
        return Err(Error::limit("baseline closure counts"));
    }
    let mut ids = std::collections::BTreeSet::new();
    for (id, _) in inputs {
        if !regen_core::valid_id(id)
            || [
                "configuration",
                "common-schema",
                "profiles",
                "output-declaration",
                "source-parser-config",
                "output-parser-config",
                "evaluation-policy",
                "format-validator",
            ]
            .contains(id)
            || !ids.insert(*id)
        {
            return Err(Error::invalid(
                "baseline_inputs",
                "input IDs must be unique and separate from controls",
            ));
        }
    }
    let input = inputs[0].1;
    if config.source().len() as u64 > limits.control_bytes
        || declaration.source().len() as u64 > limits.control_bytes
    {
        return Err(Error::limit("configuration/declaration control bytes"));
    }
    let mut views = config
        .storage_bytes()
        .checked_add(declaration.storage_bytes())
        .ok_or_else(|| Error::limit("baseline view storage"))?;
    for (_, document) in inputs {
        views = views
            .checked_add(document.storage_bytes())
            .ok_or_else(|| Error::limit("baseline view storage"))?;
    }
    if views > limits.memory_bytes / 4 {
        return Err(Error::limit("baseline view storage"));
    }
    let mut total = (config.source().len() as u64)
        .checked_add(declaration.source().len() as u64)
        .and_then(|n| {
            n.checked_add(
                (regen_core::COMMON_SCHEMA_BYTES.len() + regen_core::PROFILES_BYTES.len()) as u64,
            )
        })
        .ok_or_else(|| Error::limit("baseline input closure bytes"))?;
    for (_, document) in inputs {
        total = total
            .checked_add(document.source().len() as u64)
            .ok_or_else(|| Error::limit("baseline input closure bytes"))?;
    }
    if total > limits.input_resource_bytes || total > limits.memory_bytes / 8 {
        return Err(Error::limit("baseline input closure storage"));
    }
    let output = DeclarationStorage::from_node(declaration.root())?;
    let json = BindingStorage::new("json-rfc8259-unique-utf8", "1.0.0", PROFILES_SHA256)?;
    let common = BindingStorage::new("urn:regen:contract:common:1", "1.0.0", COMMON_SCHEMA_SHA256)?;
    let schema = ArtifactStorage::capture(
        "common-schema",
        "schema",
        "application/json",
        json.clone(),
        regen_core::COMMON_SCHEMA_BYTES,
    )?;
    let profiles = ArtifactStorage::capture(
        "profiles",
        "schema",
        "application/json",
        json.clone(),
        regen_core::PROFILES_BYTES,
    )?;
    if schema.digest() != COMMON_SCHEMA_SHA256 || profiles.digest() != PROFILES_SHA256 {
        return Err(Error::invalid(
            "embedded_contract",
            "packaged contract bytes differ from frozen bindings",
        ));
    }
    let resources = vec![
        ResourceStorage {
            path: "common.schema.json".into(),
            artifact: schema,
            kind: ResourceKind::Schema,
        },
        ResourceStorage {
            path: "profiles.json".into(),
            artifact: profiles,
            kind: ResourceKind::Schema,
        },
        ResourceStorage {
            path: "output-declaration.json".into(),
            artifact: artifact(
                "output-declaration",
                OUTPUT_DECLARATION_ROLE,
                declaration,
                &common,
            )?,
            kind: ResourceKind::Data,
        },
    ];
    Ok((
        BaselineClosure {
            source: artifact(inputs[0].0, "input", input, &json)?,
            configuration: artifact("configuration", "configuration", config, &common)?,
            additional_inputs: Vec::new(),
            resources,
            resource_closure_sha256: String::new(),
        },
        output,
    ))
}
fn implementation(identity: &ExecutionIdentity<'_>) -> Value {
    json!({"adapter_id":identity.adapter_id,"version":identity.version,"package_sha256":identity.package.sha256(),"descriptor_sha256":regen_core::sha256(identity.descriptor),"runtime_closure":{"sha256":regen_core::sha256(identity.runtime_closure),"bytes":identity.runtime_closure.len()}})
}
fn parse_config(profile: &BindingStorage) -> Result<Vec<u8>> {
    crate::bounded_json(
        &json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}),
        Limits::bounded().control_bytes,
    )
}
fn decode<T>(plan: &Value, use_plan: impl FnOnce(&BuildPlan<'_>) -> Result<T>) -> Result<T> {
    let bytes = crate::bounded_json(plan, Limits::bounded().control_bytes)?;
    let document = Document::parse(&bytes, &Limits::bounded())?;
    crate::wire::with_plan(&document, use_plan)
}
enum BaselineOperation {
    Json(BuildNodeKind),
    Text,
}

fn execute(
    operation: BaselineOperation,
    inputs: &[(&str, &Document<'_>)],
    config: &Document<'_>,
    declaration: &Document<'_>,
    request_id: &str,
    identity: &ExecutionIdentity<'_>,
    limits: &Limits,
) -> std::result::Result<
    (
        crate::Evaluation,
        BaselineClosure,
        Option<crate::text::Selection>,
    ),
    EvaluationFailure,
> {
    let (kind, text) = match operation {
        BaselineOperation::Json(kind) => (kind, false),
        BaselineOperation::Text => (BuildNodeKind::Adapter, true),
    };
    if inputs.len() != 1 && !matches!(kind, BuildNodeKind::Collect | BuildNodeKind::Resolve) {
        return Err(Error::invalid(
            "baseline_inputs",
            "this operation requires exactly one input",
        )
        .into());
    }
    let (mut closure, output) = prepare(
        inputs,
        config,
        declaration,
        kind == BuildNodeKind::Resolve,
        limits,
    )?;
    let output_profile = if text {
        "asset-inventory-and-opaque-copy"
    } else {
        "json-rfc8259-unique-utf8"
    };
    let output_media = if text {
        "text/plain"
    } else {
        "application/json"
    };
    if output.media_type != output_media
        || output.profile.id() != output_profile
        || output.profile.version() != "1.0.0"
        || output.profile.digest() != PROFILES_SHA256
    {
        return Err(Error::new(
            Disposition::Unsupported,
            "output_profile",
            "output requires the selected exact media/profile",
        )
        .into());
    }
    let common = BindingStorage::new("urn:regen:contract:common:1", "1.0.0", COMMON_SCHEMA_SHA256)?;
    let json_profile = BindingStorage::new("json-rfc8259-unique-utf8", "1.0.0", PROFILES_SHA256)?;
    let source_config = parse_config(&json_profile)?;
    let output_config = parse_config(&output.profile)?;
    closure.push(
        "source-parser.json",
        "source-parser-config",
        "parser-configuration",
        &common,
        &source_config,
    )?;
    closure.push(
        "output-parser.json",
        "output-parser-config",
        "output-parser-configuration",
        &common,
        &output_config,
    )?;
    closure.close()?;
    let json_implementation = implementation(identity);
    let text_descriptor = crate::text::with_descriptor(identity.package, |descriptor| {
        crate::descriptor_json(descriptor, limits.control_bytes)
    })?;
    let text_identity = ExecutionIdentity {
        adapter_id: "regen-text",
        version: env!("CARGO_PKG_VERSION"),
        package: identity.package,
        descriptor: &text_descriptor,
        runtime_closure: identity.runtime_closure,
    };
    let forward_implementation = if text {
        implementation(&text_identity)
    } else {
        json_implementation.clone()
    };
    let forward = if kind == BuildNodeKind::Index {
        Operation::Index
    } else {
        Operation::Transform
    };
    let mut plan = json!({"format":"regen.build-plan/1","inputs":[closure.source],"nodes":[{"id":"baseline","kind":kind,"operation":{"implementation":json_implementation,"operation":forward,"profile":json_profile,"config":{"artifact":closure.configuration,"schema":common}},"inputs":[{"artifact_id":inputs[0].0,"role":"input"}],"resources":closure.with_resources(|resources| serde_json::to_value(resources)).map_err(|e| Error::invalid("resource_set",e.to_string()))?,"outputs":[{"role":output.role,"kind":output.kind,"minimum":1,"maximum":1,"media_profiles":[{"media_type":output.media_type,"profile":output.profile}]}],"depends_on":[]}],"destinations":[],"limits":limits});
    let policy_bytes = decode(&plan, |plan| {
        crate::json::with_policy(plan.nodes[0], |policy| {
            crate::policy_json(policy, limits.control_bytes)
        })
    })?;
    closure.push(
        "evaluation-policy.json",
        "evaluation-policy",
        "evaluation-policy",
        &common,
        &policy_bytes,
    )?;
    plan["nodes"][0]["operation"] = json!({"implementation":if text {implementation(&text_identity)} else {implementation(identity)},"operation":"parse","profile":output.profile,"config":{"artifact":closure.resource("output-parser-config"),"schema":common}});
    let validator_bytes = decode(&plan, |plan| {
        crate::operation_json(plan.nodes[0].operation, limits.control_bytes)
    })?;
    closure.push(
        "format-validator.json",
        "format-validator",
        "format-validator",
        &common,
        &validator_bytes,
    )?;
    if kind == BuildNodeKind::Resolve {
        for (index, (id, document)) in inputs.iter().enumerate() {
            closure.resources.push(ResourceStorage {
                path: format!("inputs/{index}.json"),
                artifact: artifact(id, "input", document, &json_profile)?,
                kind: ResourceKind::Data,
            });
        }
        // Resolve consumes explicit data resources, not a second occurrence of
        // each artifact in invocation inputs.
        plan["inputs"] = json!([]);
        plan["nodes"][0]["inputs"] = json!([]);
    } else if inputs.len() > 1 {
        let mut artifacts = vec![
            serde_json::to_value(&closure.source)
                .map_err(|e| Error::invalid("baseline_inputs", e.to_string()))?,
        ];
        let mut ports = vec![json!({"artifact_id": inputs[0].0, "role": "input"})];
        closure.additional_inputs.reserve_exact(inputs.len() - 1);
        for (id, document) in &inputs[1..] {
            let metadata = artifact(id, "input", document, &json_profile)?;
            artifacts.push(
                serde_json::to_value(&metadata)
                    .map_err(|e| Error::invalid("baseline_inputs", e.to_string()))?,
            );
            closure.additional_inputs.push(metadata);
            ports.push(json!({"artifact_id": id, "role": "input"}));
        }
        plan["inputs"] = json!(artifacts);
        plan["nodes"][0]["inputs"] = json!(ports);
    }
    closure.close()?;
    plan["nodes"][0]["operation"] = json!({"implementation":forward_implementation,"operation":forward,"profile":json_profile,"config":{"artifact":closure.configuration,"schema":common}});
    plan["nodes"][0]["resources"] = closure
        .with_resources(|resources| serde_json::to_value(resources))
        .map_err(|e| Error::invalid("resource_set", e.to_string()))?;
    let mut reader = regen_core::BorrowedReader::default();
    reader.insert(&closure.source, inputs[0].1.source().as_bytes())?;
    reader.insert(&closure.configuration, config.source().as_bytes())?;
    let resource_bytes = [
        regen_core::COMMON_SCHEMA_BYTES,
        regen_core::PROFILES_BYTES,
        declaration.source().as_bytes(),
        &source_config,
        &output_config,
        &policy_bytes,
        &validator_bytes,
    ];
    for (resource, bytes) in closure.resources.iter().zip(resource_bytes) {
        reader.insert(&resource.artifact, bytes)?;
    }
    if kind == BuildNodeKind::Resolve {
        for (id, document) in &inputs[1..] {
            reader.insert(closure.resource(id), document.source().as_bytes())?;
        }
    } else {
        for (metadata, (_, document)) in closure.additional_inputs.iter().zip(&inputs[1..]) {
            reader.insert(metadata, document.source().as_bytes())?;
        }
    }
    let diagnostics = std::cell::RefCell::new(None);
    let result = decode(&plan, |plan| {
        crate::json::with_registry(
            plan,
            identity,
            &reader,
            &[],
            |registry, providers, text_provider| {
                let result = crate::evaluate(
                    plan,
                    request_id,
                    &reader,
                    registry,
                    &regen_core::NeverCancel,
                );
                diagnostics.replace(Some(registry.take_provider_diagnostics()));
                let mut evaluation = result?;
                for provider in providers {
                    for observation in &mut evaluation.nodes {
                        if observation.node_id == provider.node_id() {
                            provider.record_selection(observation)?;
                        }
                    }
                }
                Ok((
                    evaluation,
                    if text {
                        Some(text_provider.take_selection()?)
                    } else {
                        None
                    },
                ))
            },
        )
    });
    let (evaluation, selection) = result.map_err(|error| EvaluationFailure {
        error,
        provider_diagnostics: diagnostics.into_inner().unwrap_or_default(),
    })?;
    drop(reader);
    Ok((evaluation, closure, selection))
}
fn report(evaluation: &crate::Evaluation) -> Result<Box<serde_json::value::RawValue>> {
    let text = String::from_utf8(evaluation.report_json()?)
        .map_err(|e| Error::invalid("report", e.to_string()))?;
    serde_json::value::RawValue::from_string(text)
        .map_err(|e| Error::invalid("report", e.to_string()))
}
#[derive(Debug, Serialize)]
pub struct JsonSelection {
    pub kind: BuildNodeKind,
    pub sources: Vec<String>,
    pub selected_occurrences: Vec<crate::Occurrence>,
    pub excluded_occurrences: Vec<crate::Occurrence>,
    pub lexical_loss: &'static str,
}
pub struct JsonTransformation {
    pub generation: AcceptedGeneration,
    pub closure: BaselineClosure,
    pub selection: JsonSelection,
    pub evaluation: Box<serde_json::value::RawValue>,
    pub provider_diagnostics: crate::ProviderDiagnostics,
}
impl std::fmt::Debug for JsonTransformation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JsonTransformation")
            .field("selection", &self.selection)
            .finish_non_exhaustive()
    }
}
pub fn transform_json(
    kind: BuildNodeKind,
    inputs: &[(&str, &Document<'_>)],
    configuration: &Document<'_>,
    declaration: &Document<'_>,
    request_id: &str,
    identity: &ExecutionIdentity<'_>,
    limits: &Limits,
) -> std::result::Result<JsonTransformation, EvaluationFailure> {
    let (mut evaluation, closure, _) = execute(
        BaselineOperation::Json(kind),
        inputs,
        configuration,
        declaration,
        request_id,
        identity,
        limits,
    )?;
    let report = report(&evaluation).map_err(|error| EvaluationFailure {
        error,
        provider_diagnostics: evaluation.provider_diagnostics.clone(),
    })?;
    let observation = evaluation.nodes.remove(0);
    Ok(JsonTransformation {
        generation: evaluation.generation,
        closure,
        selection: JsonSelection {
            kind,
            sources: observation.sources,
            selected_occurrences: observation.selected_occurrences,
            excluded_occurrences: observation.excluded_occurrences,
            lexical_loss: "JSON trivia and string escape spelling are not preserved; exact number spelling is retained; no whole-input inverse claim",
        },
        evaluation: report,
        provider_diagnostics: evaluation.provider_diagnostics,
    })
}
pub struct TextExtraction {
    pub generation: AcceptedGeneration,
    pub closure: BaselineClosure,
    pub selection: crate::text::Selection,
    pub provider_diagnostics: crate::ProviderDiagnostics,
    pub evaluation: Box<serde_json::value::RawValue>,
}
impl std::fmt::Debug for TextExtraction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextExtraction")
            .field("selection", &self.selection)
            .finish_non_exhaustive()
    }
}
/// String-only extraction through separately bound JSON and UTF-8 parsers,
/// with exact decoded bytes and no coercion or whole-input inverse assertion.
pub fn extract_text(
    input: &Document<'_>,
    selection: &Document<'_>,
    declaration: &Document<'_>,
    request_id: &str,
    identity: &ExecutionIdentity<'_>,
    limits: &Limits,
) -> std::result::Result<TextExtraction, EvaluationFailure> {
    let (evaluation, closure, selection) = execute(
        BaselineOperation::Text,
        &[("input", input)],
        selection,
        declaration,
        request_id,
        identity,
        limits,
    )?;
    let report = report(&evaluation).map_err(|error| EvaluationFailure {
        error,
        provider_diagnostics: evaluation.provider_diagnostics.clone(),
    })?;
    let selection = selection.ok_or_else(|| EvaluationFailure {
        error: Error::missing("text observation unavailable"),
        provider_diagnostics: evaluation.provider_diagnostics.clone(),
    })?;
    Ok(TextExtraction {
        generation: evaluation.generation,
        closure,
        selection,
        evaluation: report,
        provider_diagnostics: evaluation.provider_diagnostics,
    })
}
