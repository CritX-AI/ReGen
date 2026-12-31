// SPDX-License-Identifier: Apache-2.0
//! Ordinary generic OperationProvider: no special renderer registry or installer.
use crate::{check, encode};
use regen_core::{
    ArtifactStorage, BindingStorage, Error, InvocationContext, OperationProvider, OutputSink,
    Result, contracts::*,
};
use regen_formats::json::{Document, Kind, Node};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const CONFIG_SCHEMA: &[u8] = include_bytes!("../contracts/config.schema.json");
pub const RESULT_SCHEMA: &[u8] = include_bytes!("../contracts/results.schema.json");
pub const ESCAPING_SCHEMA: &[u8] = include_bytes!("../contracts/escaping.schema.json");
pub const DOMAIN_SCHEMA: &[u8] = include_bytes!("../contracts/domain.schema.json");
pub const HTML_POLICY_SCHEMA: &[u8] = include_bytes!("../contracts/html-policy.schema.json");
pub const HTML_CONVERSION_SCHEMA: &[u8] =
    include_bytes!("../contracts/html-conversion.schema.json");
pub const HTML_LOSS_SCHEMA: &[u8] = include_bytes!("../contracts/html-loss.schema.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Html,
    Tera,
    Context,
}
impl Profile {
    pub fn id(self) -> &'static str {
        match self {
            Self::Html => "html-pinned-tree-construction",
            Self::Tera | Self::Context => "tera-pinned-renderer",
        }
    }
    pub fn available(self) -> bool {
        match self {
            Self::Html => cfg!(feature = "html"),
            Self::Tera => cfg!(feature = "tera"),
            Self::Context => true,
        }
    }
}
#[derive(Debug)]
pub struct RenderProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    profile: Profile,
}
impl<'a> RenderProvider<'a> {
    pub fn new(descriptor: &'a AdapterDescriptor<'a>, profile: Profile) -> Result<Self> {
        if !profile.available() {
            return Err(unsupported(
                "selected document grammar feature is not installed",
            ));
        }
        // Supplied descriptor/runtime/package identities are not fabricated from
        // version strings. Host admission separately binds the actual package.
        for operation in descriptor.operations {
            if operation.config_schema.sha256.0 != regen_core::sha256(CONFIG_SCHEMA)
                || operation.result_schema.sha256.0 != regen_core::sha256(RESULT_SCHEMA)
            {
                return Err(Error::invalid(
                    "render_schema",
                    "descriptor must bind the actual shipped renderer config/result schema bytes",
                ));
            }
        }
        Ok(Self {
            descriptor,
            profile,
        })
    }
    fn execute(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Result<()> {
        let invocation = context.invocation;
        let limits = invocation.limits;
        limits.validate()?;
        check(context.cancellation)?;
        binding(
            invocation.operation.profile,
            self.profile.id(),
            &regen_core::sha256(regen_core::PROFILES_BYTES),
        )?;
        let config_bytes = read(
            context,
            invocation.operation.config.artifact,
            limits.control_bytes,
        )?;
        let config = Document::parse_with_cancel(&config_bytes, limits, context.cancellation)?;
        let root = config.root();
        let declarations = declarations(context, self.descriptor)?;
        let mut products = BTreeMap::<String, Vec<u8>>::new();
        match *invocation.operation.operation {
            Operation::Render => {
                root.closed(&[
                    "format",
                    "profile",
                    "context",
                    "template",
                    "escaping_policy",
                    "trusted_safe_inputs",
                    "domain_schema",
                ])?;
                root.field("format")?.constant("regen.render-config/1")?;
                node_binding(root.field("profile")?, invocation.operation.profile)?;
                if invocation.inputs.len() != 1 {
                    return Err(Error::invalid(
                        "render_inputs",
                        "one exact JSON context artifact is required",
                    ));
                }
                let input = invocation.inputs[0];
                let bytes = read(context, input, limits.stream_bytes)?;
                // This renderer's declared domain is exact, unique-key JSON;
                // applications compose their own stricter validator beforehand.
                let domain =
                    bound_resource(context, root.field("domain_schema")?, ResourceKind::Schema)?;
                if read(context, domain, limits.control_bytes)? != DOMAIN_SCHEMA {
                    return Err(unsupported(
                        "domain schema is not the exact selected unique-key JSON renderer domain",
                    ));
                }
                let policy_artifact =
                    bound_resource(context, root.field("escaping_policy")?, ResourceKind::Data)?;
                let policy_bytes = read(context, policy_artifact, limits.control_bytes)?;
                require_schema(context, ESCAPING_SCHEMA)?;
                let policy: Escaping = decode(&policy_bytes, context)?;
                if policy.format != "regen.escape-policy/1" || policy.embedded_html {
                    return Err(Error::invalid(
                        "escaping_policy",
                        "unsafe embedded HTML context or wrong policy version",
                    ));
                }
                if !matches!(policy.attributes.as_str(), "deny" | "safe_quoted_site") {
                    return Err(Error::invalid(
                        "attribute_policy",
                        "unknown selected attribute policy",
                    ));
                }
                let trusted = root.field("trusted_safe_inputs")?.array()?;
                let mut trusted_ids = BTreeSet::new();
                for id in trusted {
                    let id = id.string()?;
                    if !trusted_ids.insert(id)
                        || !(input.id.0 == id
                            || invocation
                                .resources
                                .resources
                                .iter()
                                .any(|resource| resource.artifact.id.0 == id))
                    {
                        return Err(Error::invalid(
                            "trusted_safe_inputs",
                            "trust grants must name distinct actual input/resource artifacts",
                        ));
                    }
                }
                if matches!(root.field("template")?.kind, Kind::Null) {
                    if !trusted_ids.is_empty()
                        || !policy.environment.is_empty()
                        || policy.attributes != "deny"
                    {
                        return Err(Error::invalid(
                            "context_policy",
                            "typed encoders do not consume template trust/environment/attribute grants",
                        ));
                    }
                    let selected = match root.field("context")?.string()? {
                        "html_text" => encode::Context::HtmlText,
                        "json_document" => encode::Context::JsonDocument,
                        "css_string" => encode::Context::CssString,
                        "javascript_string" => encode::Context::JsString,
                        "javascript_module" => encode::Context::JsModule,
                        "plain_text" => encode::Context::PlainText,
                        _ => {
                            return Err(unsupported(
                                "HTML attribute context requires a separately selected attribute/URL policy",
                            ));
                        }
                    };
                    let output = encode::encode(
                        &bytes,
                        selected,
                        policy.conversion,
                        false,
                        limits,
                        context.cancellation,
                    )?;
                    products.insert("document".into(), output);
                    products.insert(
                        "observations".into(),
                        crate::json(
                            &EncodingObservation {
                                format: "regen.encoding-observation/1",
                                input: ArtifactStorage::from_view(input)?,
                                context: selected,
                                conversion: policy.conversion,
                                policy: ArtifactStorage::from_view(policy_artifact)?,
                                lossless_typed_conversion: true,
                            },
                            limits.report_bytes,
                        )?,
                    );
                } else {
                    #[cfg(feature = "tera")]
                    {
                        let template_id = root.field("template")?.string()?;
                        let mut captured = Vec::new();
                        let mut entry = None;
                        let mut all_trusted = trusted_ids.contains(input.id.0);
                        for resource in invocation.resources.resources.iter().filter(|resource| {
                            matches!(
                                resource.kind,
                                ResourceKind::Template
                                    | ResourceKind::Include
                                    | ResourceKind::Import
                                    | ResourceKind::Partial
                            )
                        }) {
                            if resource.base.is_some() {
                                return Err(Error::invalid(
                                    "template_base",
                                    "template logical names are explicit closure keys, not ambient relative bases",
                                ));
                            }
                            if resource.artifact.id.0 == template_id {
                                entry = Some(resource.logical_id.0);
                            }
                            all_trusted &= trusted_ids.contains(resource.artifact.id.0);
                            captured.push((
                                resource.logical_id.0,
                                resource.artifact.id.0,
                                read(context, resource.artifact, limits.stream_bytes)?,
                            ));
                        }
                        let entry = entry.ok_or_else(|| Error::missing("RenderConfig.template must identify an actual declared template resource"))?;
                        let resources: Vec<_> = captured
                            .iter()
                            .map(|(name, artifact, bytes)| crate::template::Resource {
                                name,
                                artifact,
                                bytes,
                            })
                            .collect();
                        let output_context = match root.field("context")?.string()? {
                            "html_text" => crate::template::OutputContext::HtmlText,
                            "plain_text" => crate::template::OutputContext::PlainText,
                            _ => {
                                return Err(Error::invalid(
                                    "template_context",
                                    "JSON/CSS/JS use typed context encoders, never HTML interpolation",
                                ));
                            }
                        };
                        let attributes = match policy.attributes.as_str() {
                            "deny" => crate::template::AttributePolicy::Deny,
                            "safe_quoted_site" => crate::template::AttributePolicy::SafeQuotedSite,
                            _ => {
                                return Err(Error::invalid(
                                    "attribute_policy",
                                    "unknown selected attribute policy",
                                ));
                            }
                        };
                        let rendered = crate::template::render(
                            &resources,
                            entry,
                            crate::template::ContextInput {
                                bytes: &bytes,
                                artifact: input.id.0,
                            },
                            &crate::template::Policy {
                                context: output_context,
                                trusted_safe: all_trusted,
                                environment: policy.environment,
                                attributes,
                            },
                            Some(crate::template::Resource {
                                name: "escaping-policy",
                                artifact: policy_artifact.id.0,
                                bytes: &policy_bytes,
                            }),
                            limits,
                            context.cancellation,
                        )?;
                        products.insert(
                            "observations".into(),
                            crate::json(&rendered, limits.report_bytes)?,
                        );
                        products.insert("document".into(), rendered.bytes);
                    }
                    #[cfg(not(feature = "tera"))]
                    return Err(unsupported("Tera feature is not installed"));
                }
            }
            Operation::Parse | Operation::Index => {
                if invocation.inputs.len() != 1 {
                    return Err(Error::invalid(
                        "document_inputs",
                        "parse/index requires one original artifact",
                    ));
                }
                let input = invocation.inputs[0];
                let bytes = read(context, input, limits.stream_bytes)?;
                let indexing = *invocation.operation.operation == Operation::Index;
                let mut universes = BTreeSet::new();
                if indexing {
                    root.closed(&[
                        "format",
                        "profile",
                        "universes",
                        "include_unexecuted_branches",
                        "malformed_intervals",
                    ])?;
                    root.field("format")?.constant("regen.extract-config/1")?;
                    if !root.field("include_unexecuted_branches")?.boolean()? {
                        return Err(Error::invalid(
                            "branches",
                            "unexecuted static source population is required",
                        ));
                    }
                    root.field("malformed_intervals")?
                        .constant("retain_unknown")?;
                    for value in root.field("universes")?.array()? {
                        if !universes.insert(value.string()?) {
                            return Err(Error::invalid("universes", "duplicate universe"));
                        }
                    }
                    if universes.is_empty()
                        || universes.iter().any(|value| {
                            ![
                                "source_bytes",
                                "lexical_trivia",
                                "syntax",
                                "typed_values",
                                "domain_obligations",
                                "program_branches",
                            ]
                            .contains(value)
                        })
                    {
                        return Err(Error::invalid(
                            "universes",
                            "invalid selected extraction universes",
                        ));
                    }
                } else {
                    root.closed(&[
                        "format",
                        "profile",
                        "mode",
                        "frontmatter",
                        "unicode",
                        "lossless_source",
                    ])?;
                    root.field("format")?.constant("regen.parse-config/1")?;
                    root.field("frontmatter")?.constant("none")?;
                    root.field("unicode")?.constant("scalar_exact")?;
                    if !matches!(root.field("mode")?.string()?, "strict" | "recovery_preview")
                        || !matches!(
                            root.field("lossless_source")?.string()?,
                            "not_requested" | "declared_codec_support"
                        )
                    {
                        return Err(Error::invalid("parse_policy", "unsupported parse policy"));
                    }
                }
                node_binding(root.field("profile")?, invocation.operation.profile)?;
                let mut units = Vec::new();
                let mut unit_bytes = 2u64;
                let mut visitor = |unit: &UnitRef<'_>| -> Result<()> {
                    let name = regen_core::unit_identity::universe_name(*unit.universe);
                    if (indexing || declarations.iter().any(|d| d.role == "source-units"))
                        && (!indexing || universes.contains(name))
                    {
                        let wire = serde_json::to_value(unit)
                            .map_err(|e| Error::invalid("unit", e.to_string()))?;
                        unit_bytes = unit_bytes.saturating_add(
                            crate::json(&wire, limits.report_bytes)?.len() as u64 + 1,
                        );
                        if unit_bytes > limits.report_bytes.min(limits.memory_bytes / 8) {
                            return Err(Error::limit("retained source-unit report"));
                        }
                        units.push(wire);
                    }
                    Ok(())
                };
                match self.profile {
                    #[cfg(feature = "html")]
                    Profile::Html => {
                        let mut policy: crate::html::ParsePolicy =
                            resource_policy(context, "html-policy", HTML_POLICY_SCHEMA)?;
                        if !indexing {
                            policy.recovery = if root.field("mode")?.string()? == "strict" {
                                crate::html::Recovery::Strict
                            } else {
                                crate::html::Recovery::DeclaredRecovery
                            };
                        }
                        if indexing || declarations.iter().any(|d| d.role == "source-units") {
                            crate::html::source_units(
                                &bytes,
                                input.id.0,
                                &policy,
                                limits,
                                context.cancellation,
                                &mut visitor,
                            )?;
                        } else {
                            // Format validity alone needs the native verdict, not
                            // the observation ledger or a unit inventory.
                            crate::html::validate(
                                &bytes,
                                input.id.0,
                                &policy,
                                limits,
                                context.cancellation,
                            )?;
                        }
                        if !indexing && declarations.iter().any(|d| d.role == "observations") {
                            products.insert(
                                "observations".into(),
                                crate::json(
                                    &crate::html::parse(
                                        &bytes,
                                        input.id.0,
                                        &policy,
                                        limits,
                                        context.cancellation,
                                    )?,
                                    limits.report_bytes,
                                )?,
                            );
                        }
                    }
                    #[cfg(feature = "tera")]
                    Profile::Tera => {
                        crate::template::source_units(
                            &bytes,
                            input.id.0,
                            limits,
                            context.cancellation,
                            &mut visitor,
                        )?;
                        if !indexing {
                            crate::template::validate_source(&bytes, limits, context.cancellation)?;
                        }
                    }
                    _ => {
                        return Err(unsupported(
                            "selected provider is not a source grammar extractor",
                        ));
                    }
                }
                if indexing && declarations.iter().any(|d| d.role == "empty-inventories") {
                    let empty: Vec<_> = universes
                        .iter()
                        .filter(|name| {
                            matches!(**name, "domain_obligations" | "program_branches")
                                && !units.iter().any(|unit| unit["universe"] == **name)
                        })
                        .map(|name| {
                            serde_json::json!({
                                "universe": name,
                                "universe_version": regen_formats::source::UNIVERSE_VERSION,
                            })
                        })
                        .collect();
                    products.insert(
                        "empty-inventories".into(),
                        crate::json(
                            &serde_json::json!({
                                "format": "regen.empty-source-inventories/1",
                                "artifact": input,
                                "configuration": invocation.operation.config.artifact,
                                "universes": empty,
                            }),
                            limits.report_bytes,
                        )?,
                    );
                }
                if indexing || declarations.iter().any(|d| d.role == "source-units") {
                    products.insert(
                        "source-units".into(),
                        crate::json(&units, limits.report_bytes)?,
                    );
                }
                if !indexing && root.field("lossless_source")?.string()? == "declared_codec_support"
                {
                    products.insert("source".into(), bytes);
                }
            }
            Operation::Serialize | Operation::Transform => {
                #[cfg(feature = "html")]
                {
                    if self.profile != Profile::Html || invocation.inputs.len() != 1 {
                        return Err(Error::invalid(
                            "html_serialize",
                            "HTML source-preserving serialization requires one HTML original",
                        ));
                    }
                    root.closed(&[
                        "format",
                        "profile",
                        "unsupported",
                        "conversion_policy",
                        "loss_policy",
                        "final_newline",
                    ])?;
                    root.field("format")?.constant("regen.serialize-config/1")?;
                    root.field("unsupported")?.constant("reject")?;
                    node_binding(root.field("profile")?, invocation.operation.profile)?;
                    let conversion: HtmlConversion = bound_policy(
                        context,
                        root.field("conversion_policy")?,
                        HTML_CONVERSION_SCHEMA,
                    )?;
                    let loss: HtmlLoss =
                        bound_policy(context, root.field("loss_policy")?, HTML_LOSS_SCHEMA)?;
                    if conversion.format != "regen.html-conversion/1"
                        || conversion.mode != "source_preserving"
                        || loss.format != "regen.html-loss-policy/1"
                    {
                        return Err(Error::invalid(
                            "html_policy",
                            "wrong selected serialization/loss policy",
                        ));
                    }
                    let input = invocation.inputs[0];
                    let bytes = read(context, input, limits.stream_bytes)?;
                    if root.field("final_newline")?.boolean()? != bytes.ends_with(b"\n") {
                        return Err(Error::invalid(
                            "final_newline",
                            "source-preserving serialization does not silently add or remove a final newline",
                        ));
                    }
                    let document = crate::html::parse(
                        &bytes,
                        input.id.0,
                        &conversion.parse,
                        limits,
                        context.cancellation,
                    )?;
                    if let Some(policy) = loss.minify {
                        let result = crate::html::minify(
                            &document,
                            &conversion.parse,
                            &policy,
                            limits,
                            context.cancellation,
                        )?;
                        products.insert(
                            "observations".into(),
                            crate::json(&result, limits.report_bytes)?,
                        );
                        products.insert("document".into(), result.bytes);
                    } else {
                        if document.serialize().len() as u64 > limits.output_bytes {
                            return Err(Error::limit("source-preserving serialized output"));
                        }
                        products.insert(
                            "observations".into(),
                            crate::json(&document, limits.report_bytes)?,
                        );
                        products.insert("document".into(), document.serialize().to_vec());
                    }
                }
                #[cfg(not(feature = "html"))]
                return Err(unsupported("HTML feature is not installed"));
            }
            Operation::Compare => {
                root.closed(&["format", "policy", "expected_relation"])?;
                root.field("format")?.constant("regen.compare-config/1")?;
                equal_metadata(
                    root.field("policy")?,
                    invocation.evaluation.equivalence,
                    context,
                )?;
                let domain = invocation.evaluation.expected_relation;
                equal_metadata(root.field("expected_relation")?, &domain, context)?;
                let (equal, dimension) = if let Some(relation) = domain {
                    // Expected-artifact comparison is preselected before F and
                    // reads actual expected bytes, never a forward-generated oracle.
                    let Oracle::V1(oracle) = relation.oracle else {
                        return Err(unsupported(
                            "this provider requires an independently selected expected-artifacts oracle",
                        ));
                    };
                    let _ = read(context, relation.selection_manifest, limits.control_bytes)?;
                    let _ = read(context, oracle.manifest, limits.control_bytes)?;
                    if oracle.artifacts.len() != invocation.inputs.len() {
                        return Err(Error::invalid(
                            "oracle_cardinality",
                            "expected artifact population differs from actual outputs",
                        ));
                    }
                    let mut equal = true;
                    for (actual, expected) in invocation.inputs.iter().zip(oracle.artifacts) {
                        equal &= read(context, actual, limits.stream_bytes)?
                            == read(context, expected, limits.stream_bytes)?;
                    }
                    (equal, Dimension::ForwardDomainValidation)
                } else {
                    if invocation.inputs.len() != 2 {
                        return Err(Error::invalid(
                            "comparison_inputs",
                            "comparison requires exactly two actual operands",
                        ));
                    }
                    let left = read(context, invocation.inputs[0], limits.stream_bytes)?;
                    let right = read(context, invocation.inputs[1], limits.stream_bytes)?;
                    #[cfg(feature = "html")]
                    let equal = if self.profile == Profile::Html {
                        let policy: crate::html::ParsePolicy =
                            resource_policy(context, "html-policy", HTML_POLICY_SCHEMA)?;
                        let a = crate::html::parse(
                            &left,
                            invocation.inputs[0].id.0,
                            &policy,
                            limits,
                            context.cancellation,
                        )?;
                        let b = crate::html::parse(
                            &right,
                            invocation.inputs[1].id.0,
                            &policy,
                            limits,
                            context.cancellation,
                        )?;
                        let significant = invocation.evaluation.equivalence.trivia
                            == EquivalencePolicyTrivia::Significant;
                        crate::html::compare(
                            &a,
                            &b,
                            &crate::html::Comparison {
                                comments: significant,
                                whitespace: significant,
                                attribute_order: invocation.evaluation.equivalence.object_order
                                    == EquivalencePolicyObjectOrder::Significant,
                            },
                        )
                    } else {
                        left == right
                    };
                    #[cfg(not(feature = "html"))]
                    let equal = left == right;
                    (equal, Dimension::SemanticRoundTrip)
                };
                let verdict = if equal { Verdict::Pass } else { Verdict::Fail };
                let report = DimensionResult {
                    dimension: &dimension,
                    verdict: &verdict,
                    reason: &Text(if equal {
                        "actual operands satisfy independently selected document relation; no browser/runtime semantics asserted"
                    } else {
                        "actual operands differ under independently selected document relation"
                    }),
                    evidence: &[],
                    comparison_artifacts: invocation.inputs,
                    expected_relation: domain,
                };
                products.insert(
                    "comparison".into(),
                    crate::json(&report, limits.report_bytes)?,
                );
            }
        }
        crate::evidence::annotate(context, &declarations, &mut products)?;
        // Every output and annotation is complete and bounded before any stream
        // starts. The generic host subsequently hashes/stages/installs once.
        let mut total = 0u64;
        for (role, bytes) in &products {
            let declaration = declarations
                .iter()
                .find(|d| &d.role == role)
                .ok_or_else(|| {
                    Error::missing(format!("required {role} output declaration is absent"))
                })?;
            if bytes.len() as u64 > declaration.maximum {
                return Err(Error::limit("declared renderer output"));
            }
            total = total
                .checked_add(bytes.len() as u64)
                .ok_or_else(|| Error::limit("renderer aggregate output"))?;
        }
        if total > limits.output_bytes || total > limits.memory_bytes / 2 {
            return Err(Error::limit("renderer complete output inventory"));
        }
        if declarations
            .iter()
            .any(|declaration| !products.contains_key(&declaration.role))
        {
            return Err(Error::invalid(
                "output_inventory",
                "declaration has no actual operation product",
            ));
        }
        for declaration in &declarations {
            check(context.cancellation)?;
            let bytes = &products[&declaration.role];
            let handle = declaration
                .with_view(|view| sink.begin(view))
                .map_err(sink_error)?;
            for chunk in bytes.chunks(65_536) {
                check(context.cancellation)?;
                sink.write(handle, chunk).map_err(sink_error)?;
            }
            sink.end(handle).map_err(sink_error)?;
        }
        Ok(())
    }
}
impl OperationProvider for RenderProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        match self.execute(context, sink) {
            Ok(()) => Disposition::Completed,
            Err(error) => {
                let diagnostic = Diagnostic {
                    code: &Id(error.code),
                    severity: DiagnosticSeverity::Error,
                    message: &Text(&error.message),
                    phase: error.phase,
                    related_ids: &[],
                    spans: &[],
                    units: &[],
                };
                let _ = sink.diagnostic(&diagnostic);
                error.disposition
            }
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Escaping {
    format: String,
    conversion: encode::Conversion,
    embedded_html: bool,
    environment: BTreeMap<String, String>,
    attributes: String,
}
#[cfg(feature = "html")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HtmlConversion {
    format: String,
    mode: String,
    parse: crate::html::ParsePolicy,
}
#[cfg(feature = "html")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HtmlLoss {
    format: String,
    minify: Option<crate::html::MinifyPolicy>,
}
#[derive(Serialize)]
struct EncodingObservation {
    format: &'static str,
    input: ArtifactStorage,
    context: encode::Context,
    conversion: encode::Conversion,
    policy: ArtifactStorage,
    lossless_typed_conversion: bool,
}
fn unsupported(message: &str) -> Error {
    Error::new(Disposition::Unsupported, "render_unsupported", message)
}
fn binding(value: &Binding<'_>, id: &str, digest: &str) -> Result<()> {
    if value.id.0 != id || value.version.0 != "1.0.0" || value.sha256.0 != digest {
        Err(Error::invalid(
            "profile_binding",
            "profile is not the selected exact frozen binding",
        ))
    } else {
        Ok(())
    }
}
fn node_binding(node: &Node<'_>, value: &Binding<'_>) -> Result<()> {
    node.closed(&["id", "version", "sha256"])?;
    if node.field("id")?.string()? != value.id.0
        || node.field("version")?.string()? != value.version.0
        || node.field("sha256")?.string()? != value.sha256.0
    {
        Err(Error::invalid(
            "binding",
            "config differs from independently bound operation profile",
        ))
    } else {
        Ok(())
    }
}
fn equal_metadata(
    node: &Node<'_>,
    value: &impl Serialize,
    context: &InvocationContext<'_>,
) -> Result<()> {
    let bytes = crate::json(value, context.invocation.limits.control_bytes)?;
    let expected =
        Document::parse_with_cancel(&bytes, context.invocation.limits, context.cancellation)?;
    fn equal(a: &Node<'_>, b: &Node<'_>) -> bool {
        match (&a.kind, &b.kind) {
            (Kind::Null, Kind::Null) => true,
            (Kind::Bool(a), Kind::Bool(b)) => a == b,
            (Kind::String(a), Kind::String(b)) => a == b,
            (Kind::Number(a), Kind::Number(b)) => a == b,
            (Kind::Array(a), Kind::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
            }
            (Kind::Object(a), Kind::Object(b)) => {
                a.len() == b.len()
                    && a.iter().all(|member| {
                        b.iter()
                            .find(|other| other.key == member.key)
                            .is_some_and(|other| equal(&member.value, &other.value))
                    })
            }
            _ => false,
        }
    }
    if equal(node, expected.root()) {
        Ok(())
    } else {
        Err(Error::invalid(
            "prebound_policy",
            "operation config differs from independent evaluation policy",
        ))
    }
}
pub(crate) fn read(
    context: &InvocationContext<'_>,
    artifact: &ArtifactRef<'_>,
    maximum: u64,
) -> Result<Vec<u8>> {
    regen_core::validate_artifact(artifact)?;
    if artifact.bytes > maximum || artifact.bytes > context.invocation.limits.memory_bytes / 8 {
        return Err(Error::limit("renderer input capture"));
    }
    let size =
        usize::try_from(artifact.bytes).map_err(|_| Error::limit("platform input length"))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| Error::limit("input allocation"))?;
    bytes.resize(size, 0);
    let mut offset = 0;
    while offset < size {
        check(context.cancellation)?;
        let end = (offset + 65_536).min(size);
        let count = context
            .reader
            .read_at(artifact, offset as u64, &mut bytes[offset..end])
            .map_err(|e| Error::invalid("render_reader", format!("{e:?}")))?;
        if count == 0 || count > end - offset {
            return Err(Error::invalid(
                "render_reader",
                "short or oversized artifact read",
            ));
        }
        offset += count;
    }
    if regen_core::sha256(&bytes) != artifact.sha256.0 {
        return Err(Error::invalid(
            "render_digest",
            "captured original differs from byte binding",
        ));
    }
    Ok(bytes)
}
fn decode<T: for<'de> Deserialize<'de>>(
    bytes: &[u8],
    context: &InvocationContext<'_>,
) -> Result<T> {
    Document::parse_with_cancel(bytes, context.invocation.limits, context.cancellation)?;
    serde_json::from_slice(bytes).map_err(|e| Error::invalid("render_policy", e.to_string()))
}
fn bound_resource<'a>(
    context: &'a InvocationContext<'a>,
    binding: &Node<'_>,
    kind: ResourceKind,
) -> Result<&'a ArtifactRef<'a>> {
    binding.closed(&["id", "version", "sha256"])?;
    let id = binding.field("id")?.string()?;
    let digest = binding.field("sha256")?.string()?;
    let mut matching = context
        .invocation
        .resources
        .resources
        .iter()
        .filter(|resource| {
            resource.kind == kind
                && resource.artifact.id.0 == id
                && resource.artifact.sha256.0 == digest
        });
    let resource = matching.next().ok_or_else(|| {
        Error::missing("bound renderer policy/schema bytes are not in explicit resource closure")
    })?;
    if matching.next().is_some() || binding.field("version")?.string()? != "1.0.0" {
        return Err(Error::invalid(
            "policy_binding",
            "ambiguous or wrong-version policy binding",
        ));
    }
    Ok(resource.artifact)
}
pub(crate) fn require_schema(context: &InvocationContext<'_>, schema: &[u8]) -> Result<()> {
    let digest = regen_core::sha256(schema);
    let resource = context
        .invocation
        .resources
        .resources
        .iter()
        .find(|resource| {
            resource.kind == ResourceKind::Schema && resource.artifact.sha256.0 == digest
        })
        .ok_or_else(|| Error::missing("offline renderer policy schema bytes are required"))?;
    if read(
        context,
        resource.artifact,
        context.invocation.limits.control_bytes,
    )? != schema
    {
        return Err(Error::invalid(
            "policy_schema",
            "schema resource bytes changed",
        ));
    }
    Ok(())
}
#[cfg(feature = "html")]
pub(crate) fn resource_policy<T: for<'de> Deserialize<'de>>(
    context: &InvocationContext<'_>,
    role: &str,
    schema: &[u8],
) -> Result<T> {
    require_schema(context, schema)?;
    let mut resources = context
        .invocation
        .resources
        .resources
        .iter()
        .filter(|resource| resource.kind == ResourceKind::Data && resource.artifact.role.0 == role);
    let resource = resources
        .next()
        .ok_or_else(|| Error::missing(format!("explicit {role} resource required")))?;
    if resources.next().is_some() {
        return Err(Error::invalid("policy_resource", "duplicate policy role"));
    }
    decode(
        &read(
            context,
            resource.artifact,
            context.invocation.limits.control_bytes,
        )?,
        context,
    )
}
#[cfg(feature = "html")]
fn bound_policy<T: for<'de> Deserialize<'de>>(
    context: &InvocationContext<'_>,
    node: &Node<'_>,
    schema: &[u8],
) -> Result<T> {
    node.closed(&["artifact", "schema"])?;
    require_schema(context, schema)?;
    let value = node.field("artifact")?;
    let id = value.field("id")?.string()?;
    let artifact = context
        .invocation
        .resources
        .resources
        .iter()
        .map(|resource| resource.artifact)
        .find(|artifact| artifact.id.0 == id)
        .ok_or_else(|| Error::missing("bound serialization policy resource absent"))?;
    equal_metadata(value, artifact, context)?;
    let selected_schema = node.field("schema")?;
    selected_schema.closed(&["id", "version", "sha256"])?;
    if selected_schema.field("sha256")?.string()? != regen_core::sha256(schema)
        || selected_schema.field("version")?.string()? != "1.0.0"
    {
        return Err(Error::invalid(
            "policy_schema",
            "serialization policy schema is not selected exact bytes",
        ));
    }
    decode(
        &read(context, artifact, context.invocation.limits.control_bytes)?,
        context,
    )
}
pub(crate) struct Declaration {
    pub(crate) id: String,
    pub(crate) role: String,
    pub(crate) media: String,
    pub(crate) profile: BindingStorage,
    pub(crate) kind: OutputDeclarationKind,
    maximum: u64,
}
impl Declaration {
    fn with_view<T>(&self, f: impl FnOnce(&OutputDeclaration<'_>) -> T) -> T {
        self.profile.with_view(|profile| {
            f(&OutputDeclaration {
                id: &Id(&self.id),
                role: &Id(&self.role),
                media_type: &self.media,
                profile,
                kind: self.kind,
                maximum_bytes: self.maximum,
            })
        })
    }
}
fn declarations(
    context: &InvocationContext<'_>,
    descriptor: &AdapterDescriptor<'_>,
) -> Result<Vec<Declaration>> {
    let mut declarations: Vec<Declaration> = Vec::new();
    let validation_only = *context.invocation.operation.operation == Operation::Parse
        && context
            .invocation
            .expected_outputs
            .iter()
            .all(|output| output.maximum == 0);
    for resource in context
        .invocation
        .resources
        .resources
        .iter()
        .filter(|resource| {
            resource.kind == ResourceKind::Data && resource.artifact.role.0 == "output-declaration"
        })
    {
        let bytes = read(
            context,
            resource.artifact,
            context.invocation.limits.control_bytes,
        )?;
        let document =
            Document::parse_with_cancel(&bytes, context.invocation.limits, context.cancellation)?;
        let root = document.root();
        root.closed(&[
            "id",
            "role",
            "media_type",
            "profile",
            "kind",
            "maximum_bytes",
        ])?;
        let id = root.field("id")?.string()?;
        let role = root.field("role")?.string()?;
        if !regen_core::valid_id(id)
            || !regen_core::valid_id(role)
            || declarations.iter().any(|d| d.id == id || d.role == role)
        {
            return Err(Error::invalid(
                "declarations",
                "invalid/duplicate renderer output id or role",
            ));
        }
        let profile = root.field("profile")?;
        profile.closed(&["id", "version", "sha256"])?;
        let kind = match root.field("kind")?.string()? {
            "primary_required" => OutputDeclarationKind::PrimaryRequired,
            "primary_optional" => OutputDeclarationKind::PrimaryOptional,
            "inverse_support" => OutputDeclarationKind::InverseSupport,
            "report" => OutputDeclarationKind::Report,
            _ => return Err(Error::invalid("output_kind", "unknown output kind")),
        };
        // A format validator shares its caller's resource closure, not its
        // output contract. Match the host's actual parser capability selection;
        // primary and unrelated report declarations belong to the caller.
        if validation_only {
            let media = root.field("media_type")?.string()?;
            let profile_id = profile.field("id")?.string()?;
            let profile_version = profile.field("version")?.string()?;
            let profile_digest = profile.field("sha256")?.string()?;
            let admitted = kind == OutputDeclarationKind::Report
                && descriptor.operations.iter().any(|operation| {
                    *operation.operation == Operation::Parse
                        && operation.outputs.iter().any(|output| {
                            output.media_type == media
                                && output.profile.id.0 == profile_id
                                && output.profile.version.0 == profile_version
                                && output.profile.sha256.0 == profile_digest
                        })
                });
            if !admitted {
                continue;
            }
        }
        if declarations.len() as u64 >= context.invocation.limits.outputs {
            return Err(Error::limit("renderer declarations"));
        }
        declarations.push(Declaration {
            id: id.into(),
            role: role.into(),
            media: root.field("media_type")?.string()?.into(),
            profile: BindingStorage::new(
                profile.field("id")?.string()?,
                profile.field("version")?.string()?,
                profile.field("sha256")?.string()?,
            )?,
            kind,
            maximum: root
                .field("maximum_bytes")?
                .integer(context.invocation.limits.output_bytes)?,
        });
    }
    Ok(declarations)
}
fn sink_error(error: regen_core::SinkError) -> Error {
    match error {
        regen_core::SinkError::Cancelled => Error::new(
            Disposition::Cancelled,
            "cancelled",
            "renderer sink cancelled",
        ),
        regen_core::SinkError::LimitExceeded => Error::limit("renderer sink"),
        _ => Error::new(
            Disposition::ProviderError,
            "render_sink",
            format!("{error:?}"),
        ),
    }
}
