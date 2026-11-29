// SPDX-License-Identifier: Apache-2.0
//! Site assembly uses the ordinary operation/reader/sink seam, not RenderConfig.
use super::*;
use regen_core::{
    InvocationContext, OperationProvider, OutputSink,
    contracts::{
        AdapterDescriptor, AdapterDescriptorContractMajor, AdapterDescriptorFormat,
        AdapterDescriptorMinorMax, AdapterDescriptorMinorMin, Bool, Diagnostic, DiagnosticSeverity,
        Digest, Disposition, Id, MediaProfile, Operation, OperationDescriptor,
        OperationDescriptorDeterminism, OutputDeclaration, OutputDeclarationKind, Text, Version,
    },
};

pub struct SiteProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
}
impl<'a> SiteProvider<'a> {
    pub fn new(descriptor: &'a AdapterDescriptor<'a>) -> Result<Self> {
        let operation = descriptor
            .operations
            .iter()
            .find(|op| *op.operation == Operation::Render)
            .ok_or_else(|| invalid("site provider requires its declared Render operation"))?;
        if descriptor
            .operations
            .iter()
            .any(|op| !matches!(*op.operation, Operation::Render | Operation::Parse))
        {
            return Err(invalid(
                "site provider supports only Render and zero-output format validation",
            ));
        }
        if operation.config_schema.id.0 != CONFIG_ID
            || operation.config_schema.version.0 != "1.0.0"
            || operation.config_schema.sha256.0 != regen_core::sha256(CONFIG_SCHEMA)
            || operation.result_schema.id.0 != RESULT_ID
            || operation.result_schema.version.0 != "1.0.0"
            || operation.result_schema.sha256.0 != regen_core::sha256(RESULT_SCHEMA)
        {
            return Err(invalid(
                "site descriptor must bind exact auxiliary schema bytes",
            ));
        }
        if descriptor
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
                > 1
        {
            return Err(invalid("duplicate site operation descriptor"));
        }
        for parser in descriptor
            .operations
            .iter()
            .filter(|op| *op.operation == Operation::Parse)
        {
            if parser.config_schema.id.0 != "urn:regen:render:config:1"
                || parser.config_schema.version.0 != "1.0.0"
                || parser.config_schema.sha256.0
                    != regen_core::sha256(crate::provider::CONFIG_SCHEMA)
                || parser.result_schema.id.0 != "urn:regen:render:results:1"
                || parser.result_schema.version.0 != "1.0.0"
                || parser.result_schema.sha256.0
                    != regen_core::sha256(crate::provider::RESULT_SCHEMA)
            {
                return Err(invalid(
                    "site validation must bind the existing document schemas",
                ));
            }
        }
        Ok(Self { descriptor })
    }
    fn execute(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Result<()> {
        let invocation = context.invocation;
        let limits = invocation.limits;
        limits.validate()?;
        check(context.cancellation)?;
        let declared = self
            .descriptor
            .operations
            .iter()
            .find(|op| *op.operation == *invocation.operation.operation)
            .ok_or_else(|| invalid("operation is not declared by this site provider"))?;
        let schema = invocation.operation.config.schema;
        if schema.id.0 != declared.config_schema.id.0
            || schema.version.0 != declared.config_schema.version.0
            || schema.sha256.0 != declared.config_schema.sha256.0
        {
            return Err(invalid(
                "site invocation config schema differs from the exact descriptor binding",
            ));
        }
        if *invocation.operation.operation == Operation::Parse {
            return validate_output(context);
        }
        let selected = profile()?;
        if *invocation.operation.operation != Operation::Render
            || invocation.operation.profile.id.0 != selected.id()
            || invocation.operation.profile.version.0 != selected.version()
            || invocation.operation.profile.sha256.0 != selected.digest()
        {
            return Err(invalid("wrong exact site operation/profile binding"));
        }
        crate::provider::require_schema(context, CONFIG_SCHEMA)?;
        crate::provider::require_schema(context, RESULT_SCHEMA)?;
        crate::provider::require_schema(context, STATIC_INVENTORY_SCHEMA)?;
        let config_artifact = invocation.operation.config.artifact;
        let config_bytes = crate::provider::read(context, config_artifact, limits.control_bytes)?;
        let config_metadata = ArtifactStorage::from_view(config_artifact)?;
        let mut captured = Vec::new();
        let mut declarations = Vec::new();
        // Absent: a complete build. Present: one exact closure-bound selection.
        let mut mode = None;
        let mut total = config_bytes.len() as u64;
        for input in invocation.inputs {
            let maximum = (limits.memory_bytes / 8)
                .checked_sub(total)
                .ok_or_else(|| Error::limit("site captured closure"))?
                .min(limits.stream_bytes);
            let bytes = crate::provider::read(context, input, maximum)?;
            total = total
                .checked_add(bytes.len() as u64)
                .ok_or_else(|| Error::limit("site capture"))?;
            if total > limits.memory_bytes / 8 {
                return Err(Error::limit("site captured closure"));
            }
            captured.push((
                input.id.0.to_owned(),
                ResourceKind::Data,
                ArtifactStorage::from_view(input)?,
                bytes,
            ));
        }
        for resource in invocation.resources.resources {
            if resource.base.is_some() {
                return Err(invalid(
                    "site resources require explicit logical closure names, not ambient bases",
                ));
            }
            if resource.kind == regen_core::contracts::ResourceKind::Schema {
                continue;
            }
            let maximum = (limits.memory_bytes / 8)
                .checked_sub(total)
                .ok_or_else(|| Error::limit("site captured closure"))?
                .min(limits.stream_bytes);
            let bytes = crate::provider::read(context, resource.artifact, maximum)?;
            total = total
                .checked_add(bytes.len() as u64)
                .ok_or_else(|| Error::limit("site capture"))?;
            if total > limits.input_resource_bytes || total > limits.memory_bytes / 8 {
                return Err(Error::limit("site captured closure"));
            }
            if resource.artifact.role.0 == "output-declaration" {
                Document::parse_with_cancel(&bytes, limits, context.cancellation)?;
                let declaration: Declaration =
                    serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
                declaration.validate(limits)?;
                if declarations
                    .iter()
                    .any(|d: &Declaration| d.id == declaration.id || d.role == declaration.role)
                {
                    return Err(invalid("duplicate site output declaration"));
                }
                declarations.push(declaration);
                if declarations.len() as u64 > limits.outputs {
                    return Err(Error::limit("site declarations"));
                }
                continue;
            }
            if resource.artifact.role.0 == GENERATION_ROLE {
                let document = Document::parse_with_cancel(&bytes, limits, context.cancellation)?;
                document.root().closed(&["format", "mode"])?;
                document
                    .root()
                    .field("format")?
                    .constant(GENERATION_FORMAT)?;
                let selected = GenerationMode::from_name(document.root().field("mode")?.string()?)?;
                // A full build is the absence of this control, never a second spelling.
                if !selected.tailored() || mode.replace(selected).is_some() {
                    return Err(invalid("duplicate or redundant site generation selection"));
                }
                continue;
            }
            let kind = match resource.kind {
                regen_core::contracts::ResourceKind::Template
                | regen_core::contracts::ResourceKind::Include
                | regen_core::contracts::ResourceKind::Import
                | regen_core::contracts::ResourceKind::Partial => ResourceKind::Template,
                regen_core::contracts::ResourceKind::Data
                    if resource.artifact.role.0 == "site-original" =>
                {
                    ResourceKind::Original
                }
                regen_core::contracts::ResourceKind::Data
                    if resource.artifact.role.0 == "site-generated-data" =>
                {
                    ResourceKind::GeneratedData
                }
                regen_core::contracts::ResourceKind::Data
                    if resource.artifact.role.0 == "site-static-inventory" =>
                {
                    ResourceKind::StaticInventory
                }
                regen_core::contracts::ResourceKind::Data
                    if resource.artifact.role.0 == "site-asset" =>
                {
                    ResourceKind::Asset
                }
                regen_core::contracts::ResourceKind::Data => ResourceKind::Data,
                _ => {
                    return Err(invalid(
                        "unsupported resource kind in explicit site closure",
                    ));
                }
            };
            captured.push((
                resource.logical_id.0.to_owned(),
                kind,
                ArtifactStorage::from_view(resource.artifact)?,
                bytes,
            ));
        }
        let resources: Vec<_> = captured
            .iter()
            .map(|(name, kind, artifact, bytes)| Resource {
                name,
                kind: *kind,
                artifact,
                bytes,
            })
            .collect();
        let generation = Generation {
            limits: *limits,
            mode: mode.unwrap_or_default(),
        };
        let site = render_with(
            Resource {
                name: "site-config.json",
                kind: ResourceKind::Data,
                artifact: &config_metadata,
                bytes: &config_bytes,
            },
            &resources,
            &generation,
            context.cancellation,
        )?;
        if declarations.len() != site.products.len() {
            return Err(invalid(
                "site declarations do not cover the complete final payload/report inventory",
            ));
        }
        drop(site.report);
        // No stream begins until all render, source, route, resource and exact
        // declaration checks have succeeded. The host owns staging/installation.
        for product in &site.products {
            let declaration = declarations
                .iter()
                .find(|d| d.id == product.artifact.id())
                .ok_or_else(|| {
                    Error::missing(format!(
                        "missing site declaration for {}",
                        product.destination
                    ))
                })?;
            if declaration.role != product.artifact.role()
                || declaration.media_type != product.artifact.media_type()
                || &declaration.profile != product.artifact.profile()
                || product.bytes.len() as u64 > declaration.maximum_bytes
                || (declaration.kind == "report") != (product.artifact.profile() == &selected)
            {
                return Err(invalid("site output differs from its exact declaration"));
            }
        }
        for product in site.products {
            check(context.cancellation)?;
            let declaration = declarations
                .iter()
                .find(|d| d.id == product.artifact.id())
                .ok_or_else(|| invalid("missing accepted declaration"))?;
            let handle = declaration
                .with_view(|d| sink.begin(d))
                .map_err(sink_error)?;
            for bytes in product.bytes.chunks(65_536) {
                check(context.cancellation)?;
                sink.write(handle, bytes).map_err(sink_error)?;
            }
            sink.end(handle).map_err(sink_error)?;
        }
        Ok(())
    }
}
impl OperationProvider for SiteProvider<'_> {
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
                    message: &Text(&error.message),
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
/// Role and format of the explicit control selecting a tailored generation mode.
pub const GENERATION_ROLE: &str = "site-generation";
pub const GENERATION_FORMAT: &str = "regen.site-generation/1";
/// Exact control bytes for a tailored mode; a full build declares no control.
pub fn generation_control(mode: GenerationMode) -> Option<Vec<u8>> {
    mode.tailored().then(|| {
        format!(
            "{{\"format\":\"{GENERATION_FORMAT}\",\"mode\":\"{}\"}}",
            mode.name()
        )
        .into_bytes()
    })
}
fn sink_error(error: regen_core::SinkError) -> Error {
    Error::new(
        Disposition::ProviderError,
        "site_sink",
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
            || !matches!(self.kind.as_str(), "primary_required" | "report")
            || self.maximum_bytes > limits.output_bytes
        {
            return Err(invalid("invalid site output declaration"));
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
/// Reuse the existing native HTML/JSON parsers for zero-output validation.
/// Opaque assets, including XML, promise byte custody, not grammar validation.
fn validate_output(context: &InvocationContext<'_>) -> Result<()> {
    let invocation = context.invocation;
    if invocation.inputs.len() != 1 || invocation.expected_outputs.iter().any(|e| e.maximum != 0) {
        return Err(invalid(
            "site format validation requires one operand and no outputs",
        ));
    }
    crate::provider::require_schema(context, crate::provider::CONFIG_SCHEMA)?;
    crate::provider::require_schema(context, crate::provider::RESULT_SCHEMA)?;
    let input = invocation.inputs[0];
    let config = crate::provider::read(
        context,
        invocation.operation.config.artifact,
        invocation.limits.control_bytes,
    )?;
    let document = Document::parse_with_cancel(&config, invocation.limits, context.cancellation)?;
    let root = document.root();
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
    root.field("lossless_source")?.constant("not_requested")?;
    let mode = root.field("mode")?.string()?;
    if !matches!(mode, "strict" | "recovery_preview") {
        return Err(invalid("unknown parse mode"));
    }
    let binding = root.field("profile")?;
    binding.closed(&["id", "version", "sha256"])?;
    if binding.field("id")?.string()? != input.profile.id.0
        || binding.field("version")?.string()? != input.profile.version.0
        || binding.field("sha256")?.string()? != input.profile.sha256.0
        || invocation.operation.profile.id.0 != input.profile.id.0
        || invocation.operation.profile.version.0 != input.profile.version.0
        || invocation.operation.profile.sha256.0 != input.profile.sha256.0
    {
        return Err(invalid("site parser profile differs from actual operand"));
    }
    let bytes = crate::provider::read(context, input, invocation.limits.stream_bytes)?;
    if input.profile.version.0 != "1.0.0"
        || input.profile.sha256.0 != regen_core::sha256(regen_core::PROFILES_BYTES)
    {
        return Err(invalid("unbound site payload profile"));
    }
    match input.profile.id.0 {
        "html-pinned-tree-construction" => {
            // Format validity needs the native verdict, not the observation ledger.
            crate::html::validate(
                &bytes,
                input.id.0,
                &crate::html::ParsePolicy {
                    recovery: if mode == "strict" {
                        crate::html::Recovery::Strict
                    } else {
                        crate::html::Recovery::DeclaredRecovery
                    },
                    fragment: None,
                    scripting: false,
                },
                invocation.limits,
                context.cancellation,
            )?;
        }
        "json-rfc8259-unique-utf8" => {
            Document::parse_with_cancel(&bytes, invocation.limits, context.cancellation)?;
        }
        "asset-inventory-and-opaque-copy" => (),
        _ => return Err(invalid("unsupported site payload parser profile")),
    }
    Ok(())
}
/// Canonical compiled descriptor; package digest is supplied from observed
/// executable/package bytes by the host. No identity is synthesized from a version.
pub fn with_descriptor<T>(
    package_sha256: &str,
    asset_media: &[&str],
    f: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    with_descriptor_for(&Limits::bounded(), package_sha256, asset_media, f)
}
/// As `with_descriptor`, declaring the limits of an explicitly selected capacity.
pub fn with_descriptor_for<T>(
    selected: &Limits,
    package_sha256: &str,
    asset_media: &[&str],
    f: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    selected.validate()?;
    if !regen_core::valid_digest(package_sha256) {
        return Err(invalid("invalid observed site package digest"));
    }
    let asset_media: BTreeSet<_> = asset_media
        .iter()
        .copied()
        .filter(|m| *m != "application/xml")
        .collect();
    if asset_media.len() > 60 {
        return Err(Error::limit("site descriptor media alternatives"));
    }
    let config = BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?;
    let results = BindingStorage::new(RESULT_ID, "1.0.0", regen_core::sha256(RESULT_SCHEMA))?;
    let site_profile = profile()?;
    let json = json_profile()?;
    let html = BindingStorage::new(
        "html-pinned-tree-construction",
        "1.0.0",
        regen_core::sha256(regen_core::PROFILES_BYTES),
    )?;
    let opaque = BindingStorage::new(
        "asset-inventory-and-opaque-copy",
        "1.0.0",
        regen_core::sha256(regen_core::PROFILES_BYTES),
    )?;
    let parser_config = BindingStorage::new(
        "urn:regen:render:config:1",
        "1.0.0",
        regen_core::sha256(crate::provider::CONFIG_SCHEMA),
    )?;
    let parser_results = BindingStorage::new(
        "urn:regen:render:results:1",
        "1.0.0",
        regen_core::sha256(crate::provider::RESULT_SCHEMA),
    )?;
    Ok(site_profile.with_view(|site_profile| {
        config.with_view(|config| {
            results.with_view(|results| {
                json.with_view(|json| {
                    html.with_view(|html| {
                        opaque.with_view(|opaque| {
                            parser_config.with_view(|parser_config| {
                                parser_results.with_view(|parser_results| {
                                    let json_media = MediaProfile {
                                        media_type: "application/json",
                                        profile: json,
                                    };
                                    let html_media = MediaProfile {
                                        media_type: "text/html",
                                        profile: html,
                                    };
                                    let report_media = MediaProfile {
                                        media_type: "application/json",
                                        profile: site_profile,
                                    };
                                    let xml_media = MediaProfile {
                                        media_type: "application/xml",
                                        profile: opaque,
                                    };
                                    let assets: Vec<_> = asset_media
                                        .iter()
                                        .map(|media_type| MediaProfile {
                                            media_type,
                                            profile: opaque,
                                        })
                                        .collect();
                                    let mut outputs =
                                        vec![&html_media, &json_media, &report_media, &xml_media];
                                    outputs.extend(assets.iter());
                                    let parser_inputs: Vec<_> = outputs
                                        .iter()
                                        .copied()
                                        .filter(|media| media.profile.id.0 != PROFILE_ID)
                                        .collect();
                                    let limits = *selected;
                                    let streaming = Bool(false);
                                    let operation = OperationDescriptor {
                                        operation: &Operation::Render,
                                        inputs: &[&json_media],
                                        outputs: &outputs,
                                        config_schema: config,
                                        result_schema: results,
                                        determinism:
                                            OperationDescriptorDeterminism::PureDeterministic,
                                        inverse_relations: &[],
                                        limits: &limits,
                                        required_capabilities: &[],
                                        streaming: &streaming,
                                    };
                                    let parser = OperationDescriptor {
                                        operation: &Operation::Parse,
                                        inputs: &parser_inputs,
                                        outputs: &[&json_media],
                                        config_schema: parser_config,
                                        result_schema: parser_results,
                                        determinism:
                                            OperationDescriptorDeterminism::PureDeterministic,
                                        inverse_relations: &[],
                                        limits: &limits,
                                        required_capabilities: &[],
                                        streaming: &streaming,
                                    };
                                    f(&AdapterDescriptor {
                                        format: AdapterDescriptorFormat,
                                        id: &Id("regen-site"),
                                        version: &Version(env!("CARGO_PKG_VERSION")),
                                        package_sha256: &Digest(package_sha256),
                                        contract_major: AdapterDescriptorContractMajor,
                                        minor_min: AdapterDescriptorMinorMin,
                                        minor_max: AdapterDescriptorMinorMax,
                                        operations: &[&operation, &parser],
                                        license_expression: "Apache-2.0",
                                        notices: &[],
                                        dependencies: &[],
                                        targets: &[&Id("compiled-pure")],
                                    })
                                })
                            })
                        })
                    })
                })
            })
        })
    }))
}
