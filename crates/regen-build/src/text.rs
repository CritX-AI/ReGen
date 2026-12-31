// SPDX-License-Identifier: Apache-2.0
//! Compiled JSON-string → exact UTF-8 text conversion and a distinct UTF-8
//! format parser. Both are explicitly composed through ProviderRegistry.
use crate::{COMMON_SCHEMA_SHA256, DeclarationStorage, OUTPUT_DECLARATION_ROLE, PROFILES_SHA256};
use regen_core::{Error, InvocationContext, OperationProvider, OutputSink, Result, contracts::*};
use regen_formats::json::Document;
use std::cell::RefCell;
#[derive(Debug, serde::Serialize)]
pub struct Selection {
    pub source_sha256: String,
    pub start: u64,
    pub end: u64,
    pub occurrence: u64,
    pub loss: &'static str,
}
pub struct TextProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    selection: RefCell<Option<Selection>>,
}
impl std::fmt::Debug for TextProvider<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextProvider")
            .field("adapter", &self.descriptor.id)
            .finish_non_exhaustive()
    }
}
impl<'a> TextProvider<'a> {
    pub fn new(descriptor: &'a AdapterDescriptor<'a>) -> Self {
        Self {
            descriptor,
            selection: RefCell::new(None),
        }
    }
    pub fn take_selection(&self) -> Result<Selection> {
        self.selection
            .borrow_mut()
            .take()
            .ok_or_else(|| Error::missing("text selection observation unavailable"))
    }
    fn execute(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Result<()> {
        let invocation = context.invocation;
        let limits = invocation.limits;
        crate::check_cancel(context.cancellation)?;
        if invocation.inputs.len() != 1 {
            return Err(Error::invalid(
                "text_inputs",
                "text operations require exactly one input",
            ));
        }
        let source = invocation.inputs[0];
        let config = invocation.operation.config.artifact;
        let total = source
            .bytes
            .checked_add(config.bytes)
            .ok_or_else(|| Error::limit("text active inputs"))?;
        if total > limits.memory_bytes / 8 || config.bytes > limits.control_bytes {
            return Err(Error::limit("text active input storage"));
        }
        let source_bytes = crate::read(context.reader, source, limits.stream_bytes)?;
        let config_bytes = crate::read(context.reader, config, limits.control_bytes)?;
        let mut document_limits = *limits;
        document_limits.memory_bytes = limits.memory_bytes / 8;
        let config_document = Document::parse(&config_bytes, &document_limits)?;
        if *invocation.operation.operation == Operation::Parse {
            crate::json::validate_parse_config(
                config_document.root(),
                invocation.operation.profile,
            )?;
            std::str::from_utf8(&source_bytes)
                .map_err(|e| Error::invalid("text_utf8", e.to_string()))?;
            if invocation.expected_outputs.iter().any(|e| e.maximum != 0) {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "text_parse_output",
                    "UTF-8 validity parser accepts an explicit zero-output request",
                ));
            }
            return Ok(());
        }
        if *invocation.operation.operation != Operation::Transform {
            return Err(Error::new(
                Disposition::Unsupported,
                "text_operation",
                "unsupported compiled text operation",
            ));
        }
        document_limits.memory_bytes = (limits.memory_bytes / 4)
            .checked_sub(config_document.storage_bytes())
            .ok_or_else(|| Error::limit("text source document"))?;
        let document = Document::parse(&source_bytes, &document_limits)?;
        let node = crate::operations::path(document.root(), config_document.root())?
            .ok_or_else(|| Error::missing("text selection absent"))?;
        let bytes = node.string()?.as_bytes();
        for resource in invocation.resources.resources {
            if resource.kind == ResourceKind::Data
                && resource.artifact.role.0 == OUTPUT_DECLARATION_ROLE
            {
                let metadata =
                    crate::read(context.reader, resource.artifact, limits.control_bytes)?;
                let declaration = DeclarationStorage::from_json(&metadata)?;
                let stream = declaration
                    .with_view(|d| sink.begin(d))
                    .map_err(crate::sink_error)?;
                sink.write(stream, bytes).map_err(crate::sink_error)?;
                sink.end(stream).map_err(crate::sink_error)?;
            }
        }
        *self.selection.borrow_mut() = Some(Selection {
            source_sha256: source.sha256.0.into(),
            start: node.span.start as u64,
            end: node.span.end as u64,
            occurrence: node.occurrence,
            loss: "unselected data, string delimiters and escape spelling excluded; decoded Unicode scalars retained; no whole-input inverse",
        });
        crate::check_cancel(context.cancellation)
    }
}
impl OperationProvider for TextProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        match self.execute(context, sink) {
            Ok(()) => Disposition::Completed,
            Err(error) => {
                let code = Id(error.code);
                let message = Text(&error.message);
                let diagnostic = Diagnostic {
                    code: &code,
                    severity: DiagnosticSeverity::Error,
                    message: &message,
                    phase: DiagnosticPhase::Operation,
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
pub fn with_descriptor<T>(
    package: &crate::PackageIdentity,
    use_descriptor: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> T {
    let id = Id("regen-text");
    let version = Version(env!("CARGO_PKG_VERSION"));
    let package = Digest(package.sha256());
    let profile_version = Version("1.0.0");
    let profile_digest = Digest(PROFILES_SHA256);
    let json_id = Id("json-rfc8259-unique-utf8");
    let json = Binding {
        id: &json_id,
        version: &profile_version,
        sha256: &profile_digest,
    };
    let text_id = Id("asset-inventory-and-opaque-copy");
    let text = Binding {
        id: &text_id,
        version: &profile_version,
        sha256: &profile_digest,
    };
    let schema_id = Id("urn:regen:contract:common:1");
    let schema_digest = Digest(COMMON_SCHEMA_SHA256);
    let schema = Binding {
        id: &schema_id,
        version: &profile_version,
        sha256: &schema_digest,
    };
    let json_media = MediaProfile {
        media_type: "application/json",
        profile: &json,
    };
    let text_media = MediaProfile {
        media_type: "text/plain",
        profile: &text,
    };
    let input = [&json_media];
    let output = [&text_media];
    let limits = Limits::bounded();
    let streaming = Bool(false);
    let transform = OperationDescriptor {
        operation: &Operation::Transform,
        inputs: &input,
        outputs: &output,
        config_schema: &schema,
        result_schema: &schema,
        determinism: OperationDescriptorDeterminism::PureDeterministic,
        inverse_relations: &[],
        limits: &limits,
        required_capabilities: &[],
        streaming: &streaming,
    };
    let parse = OperationDescriptor {
        operation: &Operation::Parse,
        inputs: &output,
        outputs: &output,
        config_schema: &schema,
        result_schema: &schema,
        determinism: OperationDescriptorDeterminism::PureDeterministic,
        inverse_relations: &[],
        limits: &limits,
        required_capabilities: &[],
        streaming: &streaming,
    };
    let operations = [&transform, &parse];
    let target = Id("compiled-pure");
    let targets = [&target];
    use_descriptor(&AdapterDescriptor {
        format: AdapterDescriptorFormat,
        id: &id,
        version: &version,
        package_sha256: &package,
        contract_major: AdapterDescriptorContractMajor,
        minor_min: AdapterDescriptorMinorMin,
        minor_max: AdapterDescriptorMinorMax,
        operations: &operations,
        license_expression: "Apache-2.0",
        notices: &[],
        dependencies: &[],
        targets: &targets,
    })
}
