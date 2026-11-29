// SPDX-License-Identifier: Apache-2.0
use crate::*;
use regen_core::{ArtifactStorage, BindingStorage, InvocationContext, OutputSink, StreamHandle};
use serde::Deserialize;

pub(super) fn read(
    context: &InvocationContext<'_>,
    artifact: &ArtifactRef<'_>,
    maximum: u64,
) -> Result<Vec<u8>> {
    regen_core::validate_artifact(artifact)?;
    if artifact.bytes > maximum || artifact.bytes > context.invocation.limits.memory_bytes / 8 {
        return Err(Error::limit("asset captured input"));
    }
    let length =
        usize::try_from(artifact.bytes).map_err(|_| Error::limit("asset input platform length"))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| Error::limit("asset allocation"))?;
    bytes.resize(length, 0);
    let mut offset = 0;
    while offset < length {
        cancelled(context.cancellation)?;
        let end = (offset + 65536).min(length);
        let count = context
            .reader
            .read_at(artifact, offset as u64, &mut bytes[offset..end])
            .map_err(|_| Error::missing("asset source handle unavailable/changed"))?;
        if count == 0 || count > end - offset {
            return Err(Error::invalid(
                "asset_reader",
                "input ended early or exceeded requested bytes",
            ));
        }
        offset += count;
    }
    if regen_core::sha256(&bytes) != artifact.sha256.0 {
        return Err(Error::invalid(
            "asset_digest",
            "source artifact bytes changed",
        ));
    }
    Ok(bytes)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
    pub id: String,
    pub role: String,
    pub media_type: String,
    pub profile: BindingStorage,
    #[serde(deserialize_with = "kind")]
    pub kind: OutputDeclarationKind,
    pub maximum_bytes: u64,
}
fn kind<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<OutputDeclarationKind, D::Error> {
    let name = String::deserialize(deserializer)?;
    match name.as_str() {
        "primary_required" => Ok(OutputDeclarationKind::PrimaryRequired),
        "primary_optional" => Ok(OutputDeclarationKind::PrimaryOptional),
        "inverse_support" => Ok(OutputDeclarationKind::InverseSupport),
        "report" => Ok(OutputDeclarationKind::Report),
        _ => Err(serde::de::Error::custom("unknown output declaration kind")),
    }
}
impl Declaration {
    pub fn view<T>(&self, action: impl FnOnce(&OutputDeclaration<'_>) -> T) -> T {
        self.profile.with_view(|profile| {
            action(&OutputDeclaration {
                id: &Id(&self.id),
                role: &Id(&self.role),
                media_type: &self.media_type,
                profile,
                kind: self.kind,
                maximum_bytes: self.maximum_bytes,
            })
        })
    }
}
pub(super) fn declarations(context: &InvocationContext<'_>) -> Result<Vec<Declaration>> {
    let mut result: Vec<Declaration> = Vec::new();
    for resource in context.invocation.resources.resources {
        if resource.kind != ResourceKind::Data || resource.artifact.role.0 != "output-declaration" {
            continue;
        }
        if result.len() as u64 >= context.invocation.limits.outputs {
            return Err(Error::limit("asset output count"));
        }
        let raw = read(
            context,
            resource.artifact,
            context.invocation.limits.control_bytes,
        )?;
        regen_formats::json::Document::parse_with_cancel(
            &raw,
            context.invocation.limits,
            context.cancellation,
        )?;
        let declaration: Declaration = serde_json::from_slice(&raw)
            .map_err(|e| Error::invalid("asset_declaration", e.to_string()))?;
        if !regen_core::valid_id(&declaration.id)
            || !regen_core::valid_id(&declaration.role)
            || declaration.maximum_bytes > context.invocation.limits.output_bytes
            || result.iter().any(|d| d.id == declaration.id)
        {
            return Err(Error::invalid(
                "asset_declaration",
                "invalid/duplicate declared output",
            ));
        }
        result.push(declaration);
    }
    Ok(result)
}
pub(super) fn sink_error(error: regen_core::SinkError) -> Error {
    match error {
        regen_core::SinkError::Cancelled => {
            Error::new(Disposition::Cancelled, "cancelled", "asset sink cancelled")
        }
        regen_core::SinkError::LimitExceeded => Error::limit("asset sink"),
        _ => Error::new(
            Disposition::ProviderError,
            "asset_sink",
            format!("{error:?}"),
        ),
    }
}
pub(super) struct Stream<'a> {
    sink: &'a mut dyn OutputSink,
    handle: StreamHandle,
    maximum: u64,
    count: u64,
    cancel: &'a dyn Cancellation,
    hash: Option<regen_core::StreamHasher>,
}
impl<'a> Stream<'a> {
    pub fn begin(
        declaration: &Declaration,
        sink: &'a mut dyn OutputSink,
        maximum: u64,
        cancel: &'a dyn Cancellation,
    ) -> Result<Self> {
        cancelled(cancel)?;
        let handle = declaration.view(|d| sink.begin(d)).map_err(sink_error)?;
        Ok(Self {
            sink,
            handle,
            maximum: maximum.min(declaration.maximum_bytes),
            count: 0,
            cancel,
            hash: None,
        })
    }
    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        cancelled(self.cancel)?;
        self.count = self
            .count
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= self.maximum)
            .ok_or_else(|| Error::limit("asset output/report stream"))?;
        self.sink.write(self.handle, bytes).map_err(sink_error)?;
        if let Some(hash) = &mut self.hash {
            hash.update(bytes);
        }
        Ok(())
    }
    pub fn json(&mut self, value: &impl Serialize) -> Result<()> {
        struct Writer<'a, 'b>(&'a mut Stream<'b>, Option<Error>);
        impl std::io::Write for Writer<'_, '_> {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                match self.0.write(bytes) {
                    Ok(()) => Ok(bytes.len()),
                    Err(e) => {
                        self.1 = Some(e);
                        Err(std::io::Error::other("asset report write"))
                    }
                }
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut writer = Writer(self, None);
        let result = serde_json::to_writer(&mut writer, value);
        if let Some(error) = writer.1 {
            return Err(error);
        }
        result.map_err(|e| Error::new(Disposition::ProviderError, "asset_json", e.to_string()))
    }
    pub fn capture(mut self) -> Self {
        self.hash = Some(regen_core::StreamHasher::new());
        self
    }
    pub fn finish_artifact(mut self, declaration: &Declaration) -> Result<ArtifactStorage> {
        let hash = self.hash.take().ok_or_else(|| {
            Error::new(
                Disposition::ProviderError,
                "asset_capture",
                "report was not captured",
            )
        })?;
        cancelled(self.cancel)?;
        self.sink.end(self.handle).map_err(sink_error)?;
        let digest = hash.finish();
        declaration.view(|d| {
            ArtifactStorage::from_view(&ArtifactRef {
                id: d.id,
                role: d.role,
                media_type: d.media_type,
                profile: d.profile,
                bytes: self.count,
                sha256: &Digest(&digest),
                display_name: None,
            })
        })
    }
    pub fn finish(self) -> Result<()> {
        cancelled(self.cancel)?;
        self.sink.end(self.handle).map_err(sink_error)
    }
}
pub(super) fn find<'a>(declarations: &'a [Declaration], role: &str) -> Result<&'a Declaration> {
    let mut matched = declarations.iter().filter(|d| d.role == role);
    let result = matched
        .next()
        .ok_or_else(|| Error::missing(format!("missing asset report declaration {role}")))?;
    if matched.next().is_some() {
        return Err(Error::invalid("asset_report", "ambiguous report role"));
    }
    if result.kind != OutputDeclarationKind::Report {
        return Err(Error::invalid(
            "asset_report",
            "report declaration has primary kind",
        ));
    }
    Ok(result)
}
pub(super) fn admit_declarations(
    context: &InvocationContext<'_>,
    config: &crate::inventory::Config,
    declarations: &[Declaration],
    native: bool,
) -> Result<()> {
    let transform = *context.invocation.operation.operation == Operation::Transform;
    let compare = *context.invocation.operation.operation == Operation::Compare;
    let mut used = std::collections::BTreeSet::new();
    let base: &[&str] = if transform {
        &[
            "output-inventory",
            "asset-inventory",
            "source-units",
            "dispositions",
            "output-units",
            "disclosures",
            "provenance",
        ]
    } else if compare {
        &[
            "output-inventory",
            "asset-inventory",
            "source-units",
            "comparison",
        ]
    } else {
        &["output-inventory", "asset-inventory", "source-units"]
    };
    for role in base.iter().copied().chain(
        [
            native.then_some("parser-observations"),
            (native && !transform).then_some("disclosures"),
        ]
        .into_iter()
        .flatten(),
    ) {
        let declaration = find(declarations, role)?;
        used.insert(declaration.id.as_str());
    }
    if *context.invocation.operation.operation == Operation::Index
        && declarations.iter().any(|d| d.role == "empty-inventories")
    {
        if context.invocation.inputs.len() != 1 {
            return Err(Error::invalid(
                "empty_inventory_binding",
                "empty-inventories requires one exact extraction input",
            ));
        }
        used.insert(find(declarations, "empty-inventories")?.id.as_str());
    }
    for plan in &config.files {
        if let Some(id) = &plan.output_id {
            let declaration = declarations
                .iter()
                .find(|d| &d.id == id)
                .ok_or_else(|| Error::missing("predeclared primary output"))?;
            if !matches!(
                declaration.kind,
                OutputDeclarationKind::PrimaryRequired | OutputDeclarationKind::PrimaryOptional
            ) {
                return Err(Error::invalid(
                    "asset_declaration",
                    "configured primary has non-primary kind",
                ));
            }
            used.insert(declaration.id.as_str());
        }
        if let Some(id) = &plan.source_support_id {
            let declaration = declarations
                .iter()
                .find(|d| &d.id == id)
                .ok_or_else(|| Error::missing("predeclared original-source support"))?;
            if declaration.kind != OutputDeclarationKind::InverseSupport {
                return Err(Error::invalid(
                    "asset_declaration",
                    "source support has non-support kind",
                ));
            }
            used.insert(declaration.id.as_str());
        }
    }
    if used.len() != declarations.len() {
        return Err(Error::invalid(
            "asset_declaration",
            "unexpected output declaration outside exact operation inventory",
        ));
    }
    Ok(())
}
