// SPDX-License-Identifier: Apache-2.0
//! Optional ordinary assurance reports over actual codec output observations.
//! Every source occurrence is retained. Only unchanged exact byte/profile pairs
//! assert passthrough. Changed output units name actual emitted-byte locations
//! and their whole source contributor without claiming contextual preservation.
use super::extractor::{Report, SourceGrammar, units};
use super::*;
use regen_core::{ArtifactReader, ReadError, SinkError, StreamHandle};
use std::cell::RefCell;

pub(super) enum OutputBytes<'a> {
    Borrowed(&'a [u8]),
    Captured(&'a crate::sort::Captured),
}
pub(super) struct OutputReader<'a> {
    pub(super) outputs: &'a [ArtifactStorage],
    pub(super) bytes: &'a [(usize, OutputBytes<'a>)],
}
impl ArtifactReader for OutputReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let index = self
            .outputs
            .iter()
            .position(|output| output.matches(artifact))
            .ok_or(ReadError::UnknownHandle)?;
        let (_, bytes) = self
            .bytes
            .iter()
            .find(|(owner, _)| *owner == index)
            .ok_or(ReadError::UnknownHandle)?;
        match bytes {
            OutputBytes::Borrowed(bytes) => {
                let offset = usize::try_from(offset).map_err(|_| ReadError::OutOfBounds)?;
                let remaining = bytes.get(offset..).ok_or(ReadError::OutOfBounds)?;
                let count = remaining.len().min(buffer.len());
                buffer[..count].copy_from_slice(&remaining[..count]);
                Ok(count)
            }
            OutputBytes::Captured(captured) => captured.read_at(offset, buffer),
        }
    }
}

struct Shared<'a, 'b>(&'a RefCell<&'b mut dyn OutputSink>);
impl OutputSink for Shared<'_, '_> {
    fn begin(&mut self, d: &OutputDeclaration<'_>) -> std::result::Result<StreamHandle, SinkError> {
        self.0
            .try_borrow_mut()
            .map_err(|_| SinkError::InvalidState)?
            .begin(d)
    }
    fn write(&mut self, h: StreamHandle, b: &[u8]) -> std::result::Result<(), SinkError> {
        self.0
            .try_borrow_mut()
            .map_err(|_| SinkError::InvalidState)?
            .write(h, b)
    }
    fn end(&mut self, h: StreamHandle) -> std::result::Result<(), SinkError> {
        self.0
            .try_borrow_mut()
            .map_err(|_| SinkError::InvalidState)?
            .end(h)
    }
    fn diagnostic(&mut self, d: &Diagnostic<'_>) -> std::result::Result<(), SinkError> {
        self.0
            .try_borrow_mut()
            .map_err(|_| SinkError::InvalidState)?
            .diagnostic(d)
    }
}
pub(super) fn emit(
    context: &InvocationContext<'_>,
    config: &Config,
    outputs: &[ArtifactStorage],
    origins: &[&ArtifactRef<'_>],
    output_reader: Option<&dyn ArtifactReader>,
    sink: &mut dyn OutputSink,
    budget: &Budget<'_>,
) -> Result<()> {
    if standard_report_count(config)? == 0 {
        return Ok(());
    }
    if outputs.len() != origins.len() {
        return Err(invalid(
            "inconsistent_snapshot",
            "complete codec origin population required",
        ));
    }
    for (output, input) in outputs.iter().zip(origins) {
        if output.role() != input.role.0
            || output.media_type() != input.media_type
            || !output.profile().with_view(|p| {
                p.id.0 == input.profile.id.0
                    && p.version.0 == input.profile.version.0
                    && p.sha256.0 == input.profile.sha256.0
            })
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "codec origin/output media and profile differ",
            ));
        }
    }
    let maximum = context
        .invocation
        .limits
        .report_bytes
        .min(budget.limits.evidence_bytes);
    let refs = outputs.iter().collect::<Vec<_>>();
    regen_core::with_artifact_views(&refs, |artifacts| -> Result<()> {
        let entries = artifacts
            .iter()
            .map(|artifact| OutputEntry {
                artifact,
                kind: OutputEntryKind::PrimaryRequired,
            })
            .collect::<Vec<_>>();
        let entries = entries.iter().collect::<Vec<_>>();
        // The complete semantic package is the selected primary output. No
        // undeclared shadow original, residual or inverse-support payload exists.
        let inventory = OutputInventory {
            format: OutputInventoryFormat,
            request_id: context.invocation.request_id,
            entries: &entries,
            inverse_mode: &InverseMode::PrimaryOutputOnly,
            disclosure_state: OutputInventoryDisclosureState::Complete,
            disclosures: &[],
            source_carrying_codec: &Bool(false),
        };
        let mut report = Report::begin(find(config, "output-inventory")?, sink, budget, maximum)?;
        report.json(&inventory)?;
        report.finish()
    })?;
    let mut invocation_bytes =
        regen_core::BoundedBytes::new(context.invocation.limits.control_bytes);
    serde_json::to_writer(&mut invocation_bytes, context.invocation).map_err(|_| limit())?;
    let invocation_digest = regen_core::sha256(&invocation_bytes.into_bytes());
    let shared = RefCell::new(sink);
    let mut disposition_sink = Shared(&shared);
    let mut provenance_sink = Shared(&shared);
    let mut dispositions = Report::begin(
        find(config, "dispositions")?,
        &mut disposition_sink,
        budget,
        maximum,
    )?;
    let mut provenance = Report::begin(
        find(config, "provenance")?,
        &mut provenance_sink,
        budget,
        maximum,
    )?;
    dispositions.write(b"[\"regen.dispositions.compact/2\",")?;
    dispositions.json(&regen_formats::source::UNIVERSE_VERSION)?;
    dispositions.write(b",[")?;
    for (index, input) in origins.iter().enumerate() {
        if index != 0 {
            dispositions.write(b",")?;
        }
        dispositions.json(input)?;
    }
    dispositions.write(b"],[")?;
    for (index, output) in outputs.iter().enumerate() {
        if index != 0 {
            dispositions.write(b",")?;
        }
        dispositions.json(output)?;
    }
    dispositions.write(b"],")?;
    dispositions.json(&[
        "Exact unchanged native profile/role bytes; independent host/extractor checks retain all occurrences.",
        "Actual source occurrence retained; changed spelling or unavailable exact interval prevents a passthrough claim."
    ])?;
    // Each following tuple is one unchanged logical disposition record.
    provenance.write(b"{\"format\":\"regen.provenance/1\",\"invocation_sha256\":")?;
    provenance.json(&invocation_digest)?;
    provenance.write(b",\"edges\":[")?;
    let mut first_edge = true;
    for (owner, (output, input)) in outputs.iter().zip(origins).enumerate() {
        let grammar = match input.media_type {
            "application/json" => SourceGrammar::Metadata,
            "application/x-ndjson" => SourceGrammar::Table,
            _ => {
                return Err(unsupported(
                    "unsupported_type",
                    "native DB assurance requires a declared metadata/table structural grammar",
                ));
            }
        };
        let unchanged = output.len() == input.bytes && output.digest() == input.sha256.0;
        if !unchanged {
            let reader = output_reader.ok_or_else(|| {
                invalid(
                    "inconsistent_snapshot",
                    "changed output requires actual emitted-byte custody",
                )
            })?;
            output.with_view(|artifact| units(grammar,artifact,reader,context.invocation.limits,budget,|unit|{
                if !first_edge{provenance.write(b",")?;}first_edge=false;
                let source_span=Span{artifact_id:input.id,sha256:input.sha256,start:0,end:input.bytes};
                let source_selector=Selector{span:&source_span,json_pointer:None};
                let source=KnownLocation{kind:KnownLocationKind,selector:&source_selector,unit:None};
                let whole=Span{artifact_id:artifact.id,sha256:artifact.sha256,start:0,end:artifact.bytes};
                let target_selector=Selector{span:unit.span.unwrap_or(&whole),json_pointer:None};
                let target=KnownLocation{kind:KnownLocationKind,selector:&target_selector,unit:Some(unit)};
                provenance.json(&ProvenanceEdge{output:&Location::V0(&target),sources:&[&Location::V0(&source)],
                    relation:ProvenanceEdgeRelation::Normalization,operation:context.invocation.operation,
                    reason:&Text("Actual canonical output occurrence and whole source contributor; contextual preservation remains unestablished.")})
            }))?;
        } else {
            if !first_edge {
                provenance.write(b",")?;
            }
            first_edge = false;
            let source_span = Span {
                artifact_id: input.id,
                sha256: input.sha256,
                start: 0,
                end: input.bytes,
            };
            let output_id = Id(output.id());
            let output_digest = Digest(output.digest());
            let output_span = Span {
                artifact_id: &output_id,
                sha256: &output_digest,
                start: 0,
                end: output.len(),
            };
            let source_selector = Selector {
                span: &source_span,
                json_pointer: None,
            };
            let output_selector = Selector {
                span: &output_span,
                json_pointer: None,
            };
            let source = KnownLocation {
                kind: KnownLocationKind,
                selector: &source_selector,
                unit: None,
            };
            let target = KnownLocation {
                kind: KnownLocationKind,
                selector: &output_selector,
                unit: None,
            };
            provenance.json(&ProvenanceEdge{output:&Location::V0(&target),sources:&[&Location::V0(&source)],relation:ProvenanceEdgeRelation::Copy,
                operation:context.invocation.operation,reason:&Text("Exact unchanged whole-artifact bytes. Per-unit dispositions separately retain every source and target occurrence.")})?;
        }
        units(
            grammar,
            input,
            context.reader,
            context.invocation.limits,
            budget,
            |unit| {
                dispositions.write(b",")?;
                let reference = regen_core::unit_identity::OccurrenceRef {
                    owner,
                    universe: *unit.universe,
                    occurrence: unit.occurrence.0,
                };
                if unchanged && unit.span.is_some() {
                    dispositions.json(&(
                        reference,
                        DispositionRecordDisposition::Passthrough,
                        [reference],
                        Option::<&Binding<'_>>::None,
                        0u64,
                    ))
                } else {
                    let outputs: &[regen_core::unit_identity::OccurrenceRef] = &[];
                    dispositions.json(&(
                        reference,
                        DispositionRecordDisposition::Unknown,
                        outputs,
                        Option::<&Binding<'_>>::None,
                        1u64,
                    ))
                }
            },
        )?;
    }
    dispositions.write(b"]")?;
    provenance.write(b"]}")?;
    dispositions.finish()?;
    provenance.finish()
}
