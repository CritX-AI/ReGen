// SPDX-License-Identifier: Apache-2.0
//! Graph rendering and format admission through the ordinary byte-reader/sink seam.
use super::*;
use regen_core::{ArtifactStorage, BindingStorage, Error, Result};
use regen_core::{InvocationContext, OperationProvider, OutputSink, contracts::*};
use regen_formats::json::Document;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
pub struct DiagramProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
}
impl<'a> DiagramProvider<'a> {
    pub fn new(descriptor: &'a AdapterDescriptor<'a>) -> Result<Self> {
        if descriptor.id.0 != "regen-diagram-render"
            || descriptor.operations.len() != 2
            || descriptor
                .operations
                .iter()
                .filter(|op| *op.operation == Operation::Render)
                .count()
                != 1
            || descriptor
                .operations
                .iter()
                .filter(|op| *op.operation == Operation::Parse)
                .count()
                != 1
        {
            return Err(invalid(
                "diagram provider requires its Render/Parse descriptor",
            ));
        }
        for op in descriptor.operations {
            if op.config_schema.id.0 != CONFIG_ID
                || op.config_schema.version.0 != "1.0.0"
                || op.config_schema.sha256.0 != regen_core::sha256(CONFIG_SCHEMA)
                || op.result_schema.id.0 != RESULT_ID
                || op.result_schema.version.0 != "1.0.0"
                || op.result_schema.sha256.0 != regen_core::sha256(RESULT_SCHEMA)
            {
                return Err(invalid(
                    "diagram descriptor requires exact leaf schema bindings",
                ));
            }
        }
        Ok(Self { descriptor })
    }
    fn execute(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Result<()> {
        let invocation = context.invocation;
        let limits = invocation.limits;
        limits.validate()?;
        crate::check(context.cancellation)?;
        let config_schema = invocation.operation.config.schema;
        if config_schema.id.0 != CONFIG_ID
            || config_schema.version.0 != "1.0.0"
            || config_schema.sha256.0 != regen_core::sha256(CONFIG_SCHEMA)
        {
            return Err(invalid("diagram invocation config schema mismatch"));
        }
        for schema in [
            CONFIG_SCHEMA,
            RESULT_SCHEMA,
            DATA_SCHEMA,
            PALETTE_SCHEMA,
            METADATA_SCHEMA,
            VIEW_CONTEXT_SCHEMA,
            palette::COLORS_SCHEMA,
            regen_core::COMMON_SCHEMA_BYTES,
            regen_core::PROFILES_BYTES,
        ] {
            crate::provider::require_schema(context, schema)?;
        }
        if invocation
            .resources
            .resources
            .iter()
            .any(|r| r.base.is_some())
        {
            return Err(invalid("diagram resources cannot use ambient bases"));
        }
        let config_bytes = crate::provider::read(
            context,
            invocation.operation.config.artifact,
            limits.control_bytes,
        )?;
        if *invocation.operation.operation == Operation::Parse {
            return parse(context, &config_bytes);
        }
        let operation_profile = profile()?;
        if *invocation.operation.operation != Operation::Render
            || !binding_matches(invocation.operation.profile, &operation_profile)
            || invocation.inputs.len() != 1
        {
            return Err(invalid(
                "diagram Render requires exact profile and one source diagram",
            ));
        }
        let input = invocation.inputs[0];
        let bytes = crate::provider::read(context, input, limits.control_bytes)?;
        let configuration = ArtifactStorage::from_view(invocation.operation.config.artifact)?;
        let source = ArtifactStorage::from_view(input)?;
        let rendered = render(
            &configuration,
            &config_bytes,
            &source,
            &bytes,
            limits,
            context.cancellation,
        )?;
        let mut declarations = BTreeMap::new();
        let mut roles = BTreeSet::new();
        for resource in invocation.resources.resources {
            crate::check(context.cancellation)?;
            if resource.artifact.role.0 != "output-declaration" {
                continue;
            }
            if resource.kind != ResourceKind::Data {
                return Err(invalid("output declaration must be a data resource"));
            }
            if declarations.len() as u64 >= limits.outputs {
                return Err(Error::limit("diagram output declarations"));
            }
            let bytes = crate::provider::read(context, resource.artifact, limits.control_bytes)?;
            Document::parse_with_cancel(&bytes, limits, context.cancellation)?;
            let declaration: Declaration =
                serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
            declaration.validate(limits)?;
            if !roles.insert(declaration.role.clone())
                || declarations
                    .insert(declaration.id.clone(), declaration)
                    .is_some()
            {
                return Err(invalid("duplicate diagram output declaration"));
            }
        }
        if declarations.len() != rendered.products.len() {
            return Err(invalid(
                "diagram declarations must cover all payloads and report exactly",
            ));
        }
        for product in &rendered.products {
            let declaration = declarations
                .get(product.artifact.id())
                .ok_or_else(|| invalid("missing diagram output declaration"))?;
            if declaration.role != product.artifact.role()
                || declaration.media_type != product.artifact.media_type()
                || declaration.profile != *product.artifact.profile()
                || product.bytes.len() as u64 > declaration.maximum_bytes
                || (declaration.kind == "report") != product.report
            {
                return Err(invalid("diagram output differs from declaration"));
            }
        }
        // All source/schema/diagram/declaration checks precede the first stream.
        for product in rendered.products {
            crate::check(context.cancellation)?;
            let declaration = &declarations[product.artifact.id()];
            let handle = declaration
                .with_view(|view| sink.begin(view))
                .map_err(sink_error)?;
            for chunk in product.bytes.chunks(65_536) {
                crate::check(context.cancellation)?;
                sink.write(handle, chunk).map_err(sink_error)?;
            }
            sink.end(handle).map_err(sink_error)?;
        }
        Ok(())
    }
}
impl OperationProvider for DiagramProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        match self.execute(context, sink) {
            Ok(()) => Disposition::Completed,
            Err(error) => {
                let _ = sink.diagnostic(&Diagnostic {
                    code: &Id(error.code),
                    severity: DiagnosticSeverity::Error,
                    message: &regen_core::contracts::Text(&error.message),
                    phase: error.phase,
                    related_ids: &[],
                    spans: &[],
                    units: &[],
                });
                error.disposition
            }
        }
    }
}
fn binding_matches(view: &Binding<'_>, binding: &BindingStorage) -> bool {
    view.id.0 == binding.id()
        && view.version.0 == binding.version()
        && view.sha256.0 == binding.digest()
}
fn sink_error(error: regen_core::SinkError) -> Error {
    Error::new(
        Disposition::ProviderError,
        "diagram_sink",
        format!("{error:?}"),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    id: String,
    role: String,
    media_type: String,
    profile: BindingStorage,
    kind: String,
    maximum_bytes: u64,
}
impl Declaration {
    fn validate(&self, limits: &Limits) -> Result<()> {
        self.profile.validate()?;
        if !regen_core::valid_id(&self.id)
            || !regen_core::valid_id(&self.role)
            || self.maximum_bytes == 0
            || self.maximum_bytes > limits.output_bytes
            || !matches!(self.kind.as_str(), "primary_required" | "report")
        {
            return Err(invalid("invalid diagram output declaration"));
        }
        Ok(())
    }
    fn with_view<T>(&self, f: impl FnOnce(&OutputDeclaration<'_>) -> T) -> T {
        self.profile.with_view(|profile| {
            f(&OutputDeclaration {
                id: &Id(&self.id),
                role: &Id(&self.role),
                media_type: &self.media_type,
                profile,
                kind: if self.kind == "report" {
                    OutputDeclarationKind::Report
                } else {
                    OutputDeclarationKind::PrimaryRequired
                },
                maximum_bytes: self.maximum_bytes,
            })
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParseConfig {
    format: String,
    profile: BindingStorage,
}
fn parse(context: &InvocationContext<'_>, config_bytes: &[u8]) -> Result<()> {
    let invocation = context.invocation;
    let limits = invocation.limits;
    if invocation.inputs.len() != 1 || invocation.expected_outputs.iter().any(|e| e.maximum != 0) {
        return Err(invalid(
            "diagram Parse requires one operand and zero outputs",
        ));
    }
    Document::parse_with_cancel(config_bytes, limits, context.cancellation)?;
    let config: ParseConfig =
        serde_json::from_slice(config_bytes).map_err(|e| invalid(e.to_string()))?;
    let input = invocation.inputs[0];
    if config.format != "regen.diagram-parse/1"
        || !binding_matches(input.profile, &config.profile)
        || !binding_matches(invocation.operation.profile, &config.profile)
    {
        return Err(invalid("diagram Parse profile binding mismatch"));
    }
    let maximum = limits
        .control_bytes
        .max(limits.report_bytes)
        .min(limits.memory_bytes / 32);
    let bytes = crate::provider::read(context, input, maximum)?;
    if config.profile == data_profile()? {
        let book = decode(&bytes, limits, context.cancellation)?;
        super::validate(&book, limits, context.cancellation)?;
    } else if config.profile == html_profile()? {
        // Format validity needs the native verdict, not the observation ledger.
        crate::html::validate(
            &bytes,
            input.id.0,
            &crate::html::ParsePolicy {
                recovery: crate::html::Recovery::Strict,
                fragment: None,
                scripting: false,
            },
            limits,
            context.cancellation,
        )?;
    } else {
        return Err(invalid("unsupported exact diagram Parse profile"));
    }
    Ok(())
}
/// Observed PackageIdentity owns the package binding. The descriptor helper
/// accepts that observed digest and does not derive identity from source/version.
pub fn with_descriptor<T>(
    package_sha256: &str,
    f: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    with_descriptor_for(&Limits::bounded(), package_sha256, f)
}
/// As `with_descriptor`, declaring the limits of an explicitly selected capacity:
/// a build evaluates each operation under the smaller of its plan's and its
/// descriptor's limits.
pub fn with_descriptor_for<T>(
    selected: &Limits,
    package_sha256: &str,
    f: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    selected.validate()?;
    if !regen_core::valid_digest(package_sha256) {
        return Err(invalid("observed diagram package digest required"));
    }
    let config = BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?;
    let result = result_profile()?;
    let diagram_profile = profile()?;
    let data = data_profile()?;
    let html = html_profile()?;
    Ok(config.with_view(|config| {
        result.with_view(|result| {
            diagram_profile.with_view(|diagram_profile| {
                data.with_view(|data| {
                    html.with_view(|html| {
                        let data_media = MediaProfile {
                            media_type: "application/json",
                            profile: data,
                        };
                        let html_media = MediaProfile {
                            media_type: "text/html",
                            profile: html,
                        };
                        let report_media = MediaProfile {
                            media_type: "application/json",
                            profile: diagram_profile,
                        };
                        let outputs = [&data_media, &html_media, &report_media];
                        let limits = *selected;
                        let streaming = Bool(false);
                        let parse_inputs = [&data_media, &html_media];
                        let render = OperationDescriptor {
                            operation: &Operation::Render,
                            inputs: &[&data_media],
                            outputs: &outputs,
                            config_schema: config,
                            result_schema: result,
                            determinism: OperationDescriptorDeterminism::PureDeterministic,
                            inverse_relations: &[],
                            limits: &limits,
                            required_capabilities: &[],
                            streaming: &streaming,
                        };
                        let parse = OperationDescriptor {
                            operation: &Operation::Parse,
                            inputs: &parse_inputs,
                            outputs: &[&data_media],
                            config_schema: config,
                            result_schema: result,
                            determinism: OperationDescriptorDeterminism::PureDeterministic,
                            inverse_relations: &[],
                            limits: &limits,
                            required_capabilities: &[],
                            streaming: &streaming,
                        };
                        f(&AdapterDescriptor {
                            format: AdapterDescriptorFormat,
                            id: &Id("regen-diagram-render"),
                            version: &Version(env!("CARGO_PKG_VERSION")),
                            package_sha256: &Digest(package_sha256),
                            contract_major: AdapterDescriptorContractMajor::new(
                                regen_core::CommonContract::V2,
                            ),
                            minor_min: AdapterDescriptorMinorMin,
                            minor_max: AdapterDescriptorMinorMax,
                            operations: &[&render, &parse],
                            license_expression: "Apache-2.0",
                            notices: &[],
                            dependencies: &[],
                            targets: &[&Id("compiled-pure")],
                        })
                    })
                })
            })
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarations_refuse_unbounded_or_unrecognized_outputs() {
        let limits = Limits::bounded();
        let mut declaration = Declaration {
            id: "diagram-html".into(),
            role: "diagram-html".into(),
            media_type: "text/html".into(),
            profile: html_profile().unwrap(),
            kind: "primary_required".into(),
            maximum_bytes: limits.output_bytes,
        };
        assert!(declaration.validate(&limits).is_ok());
        declaration.maximum_bytes = 0;
        assert!(declaration.validate(&limits).is_err());
        declaration.maximum_bytes = limits.output_bytes + 1;
        assert!(declaration.validate(&limits).is_err());
        declaration.maximum_bytes = 1;
        declaration.kind = "optional".into();
        assert!(declaration.validate(&limits).is_err());
    }

    #[test]
    fn descriptors_require_an_observed_package_digest() {
        assert!(with_descriptor("", |_| ()).is_err());
        assert!(with_descriptor("regen-render-2.0.0", |_| ()).is_err());
        assert!(
            with_descriptor(&"0".repeat(64), |descriptor| {
                DiagramProvider::new(descriptor).is_ok()
            })
            .unwrap()
        );
    }
}
