// SPDX-License-Identifier: Apache-2.0
//! Exact source inventory through the owning DB metadata/row parser. The row
//! envelope's physical nesting is separate from JSONB semantic depth64. No
//! generic JSON depth cap is raised and no whole table is loaded into memory.
use super::*;
use regen_core::ArtifactReader;
use std::io::{BufWriter, Write};

#[derive(Clone, Copy, Debug)]
pub enum SourceGrammar {
    Metadata,
    Table,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtractConfig {
    format: String,
    profile: BindingStorage,
    universes: Vec<Universe>,
    include_unexecuted_branches: bool,
    malformed_intervals: String,
}
/// Same frozen ExtractConfig and UnitRef reports over explicitly selected native
/// DB grammar. Original profile/occurrence identity is retained, never relabeled.
pub struct SourceExtractor<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    grammar: SourceGrammar,
    limits: Limits,
}
impl std::fmt::Debug for SourceExtractor<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceExtractor")
            .field("adapter", &self.descriptor.id)
            .field("grammar", &self.grammar)
            .finish_non_exhaustive()
    }
}
impl<'a> SourceExtractor<'a> {
    pub fn new(
        descriptor: &'a AdapterDescriptor<'a>,
        grammar: SourceGrammar,
        limits: Limits,
    ) -> Result<Self> {
        limits.validate()?;
        Ok(Self {
            descriptor,
            grammar,
            limits,
        })
    }
}
fn same(left: &Binding<'_>, right: &Binding<'_>) -> bool {
    left.id.0 == right.id.0 && left.version.0 == right.version.0 && left.sha256.0 == right.sha256.0
}
struct Stream<'a, 'b> {
    sink: &'a mut dyn OutputSink,
    handle: regen_core::StreamHandle,
    budget: &'a Budget<'b>,
    maximum: u64,
    total: u64,
    failed: bool,
    error: Option<regen_core::Error>,
}
impl Stream<'_, '_> {
    fn failure(&mut self, error: regen_core::Error) -> std::io::Error {
        self.failed = true;
        self.error = Some(error);
        std::io::Error::other("bounded source report refused")
    }
    fn take_error(&mut self) -> regen_core::Error {
        self.error
            .take()
            .unwrap_or_else(|| invalid("source_report", "native metadata serialization failed"))
    }
}
impl Write for Stream<'_, '_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.failed {
            return Err(std::io::Error::other("source report already failed"));
        }
        if let Err(error) = self.budget.check() {
            return Err(self.failure(error));
        }
        let total = self
            .total
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| self.failure(limit()))?;
        if total > self.maximum {
            return Err(self.failure(regen_core::Error::limit(format!(
                "source report bytes {total} exceed {}",
                self.maximum
            ))));
        }
        for chunk in bytes.chunks(self.budget.limits.frame_bytes as usize) {
            if let Err(error) = self.sink.write(self.handle, chunk) {
                return Err(self.failure(sink_error(error)));
            }
        }
        self.total = total;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if self.failed {
            Err(std::io::Error::other("source report already failed"))
        } else {
            Ok(())
        }
    }
}
pub(super) struct Report<'a, 'b> {
    writer: BufWriter<Stream<'a, 'b>>,
}
impl<'a, 'b> Report<'a, 'b> {
    pub(super) fn begin(
        declaration: &Declaration,
        sink: &'a mut dyn OutputSink,
        budget: &'a Budget<'b>,
        maximum: u64,
    ) -> Result<Self> {
        let handle = declaration.with_view(|d| sink.begin(d).map_err(sink_error))?;
        let stream = Stream {
            sink,
            handle,
            budget,
            maximum: declaration.maximum_bytes.min(maximum),
            total: 0,
            failed: false,
            error: None,
        };
        Ok(Self {
            writer: BufWriter::with_capacity(8192, stream),
        })
    }
    pub(super) fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.writer
            .write_all(bytes)
            .map_err(|_| self.writer.get_mut().take_error())
    }
    pub(super) fn json(&mut self, value: &impl serde::Serialize) -> Result<()> {
        serde_json::to_writer(&mut self.writer, value)
            .map_err(|_| self.writer.get_mut().take_error())
    }
    pub(super) fn finish(mut self) -> Result<()> {
        self.writer
            .flush()
            .map_err(|_| self.writer.get_mut().take_error())?;
        let stream = self.writer.get_mut();
        stream.sink.end(stream.handle).map_err(sink_error)
    }
}
/// Full streamed-byte binding completes before this call can succeed. Visitors
/// are provisional until then; callers must stage publication like OutputSink.
pub(super) fn units(
    grammar: SourceGrammar,
    input: &ArtifactRef<'_>,
    reader: &dyn ArtifactReader,
    host: &regen_core::contracts::Limits,
    budget: &Budget<'_>,
    visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    let mut structural = *host;
    structural.memory_bytes = budget.working_bytes()?;
    let mut inventory = regen_formats::source::Inventory::for_artifact(
        input,
        &structural,
        budget.cancellation,
        visitor,
    )?;
    inventory.root(match grammar {
        SourceGrammar::Metadata => "regen.db.metadata/1",
        SourceGrammar::Table => "regen.db.typed-text/1",
    })?;
    let length = usize::try_from(input.bytes).map_err(|_| limit())?;
    inventory.emit(Universe::Syntax, Some(0..length), &[])?;
    inventory.emit(Universe::TypedValues, Some(0..length), &[])?;
    match grammar {
        SourceGrammar::Metadata => {
            let bytes = codec::read_artifact(
                reader,
                input,
                budget,
                budget.limits.schema_bytes.max(budget.limits.control_bytes),
            )?;
            let text = std::str::from_utf8(&bytes)
                .map_err(|_| invalid("canonicalization_mismatch", "metadata UTF-8"))?;
            regen_formats::source::lexical(text, 0, &mut inventory)?;
            let parsed =
                crate::json::observe_structure(&bytes, budget, false, |start, end, kind| {
                    inventory.emit(Universe::Syntax, Some(start..end), &["metadata", kind])?;
                    inventory.emit(Universe::TypedValues, Some(start..end), &["metadata", kind])
                })?;
            drop(parsed);
        }
        SourceGrammar::Table => {
            if length == 0 {
                regen_formats::source::lexical("", 0, &mut inventory)?;
            }
            let stream = ArtifactStream::new(reader, input, budget)?;
            let mut stream = BufReader::with_capacity(8192, stream);
            let mut row = Vec::new();
            let mut offset = 0usize;
            let mut ordinal = 0u64;
            let reading = budget.with_reserved(8192)?;
            while codec::read_row_into(&mut stream, &reading, &mut row)? {
                if ordinal >= budget.limits.rows {
                    return Err(limit());
                }
                let text = std::str::from_utf8(&row)
                    .map_err(|_| invalid("canonicalization_mismatch", "table UTF-8"))?;
                regen_formats::source::lexical(text, offset, &mut inventory)?;
                let number = regen_formats::source::CounterText::new(ordinal);
                let parsing =
                    reading.with_reserved(row.capacity().saturating_sub(row.len()) as u64)?;
                let parsed =
                    crate::json::observe_structure(&row, &parsing, true, |start, end, kind| {
                        let start = offset.checked_add(start).ok_or_else(limit)?;
                        let end = offset.checked_add(end).ok_or_else(limit)?;
                        inventory.emit(
                            Universe::Syntax,
                            Some(start..end),
                            &["record", number.as_str(), kind],
                        )?;
                        inventory.emit(
                            Universe::TypedValues,
                            Some(start..end),
                            &["record", number.as_str(), kind],
                        )
                    })?;
                if !matches!(parsed, Json::Array(_)) {
                    return Err(invalid(
                        "canonicalization_mismatch",
                        "native table record must be an array",
                    ));
                }
                drop(parsed);
                offset = offset.checked_add(row.len()).ok_or_else(limit)?;
                ordinal += 1;
            }
            stream.get_mut().finish()?;
            if offset != length {
                return Err(invalid(
                    "inconsistent_snapshot",
                    "complete source inventory stream length differs",
                ));
            }
        }
    }
    budget.check()
}
fn execute(
    provider: &SourceExtractor<'_>,
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
) -> Result<()> {
    let invocation = context.invocation;
    let operation = invocation.operation;
    let limits = Limits::effective(invocation.limits, provider.limits, Limits::default())?;
    let budget = Budget::new(limits, context.cancellation)?;
    if *operation.operation != Operation::Index
        || invocation.inputs.len() != 1
        || operation.implementation.adapter_id.0 != provider.descriptor.id.0
        || operation.implementation.version.0 != provider.descriptor.version.0
        || operation.implementation.package_sha256.0 != provider.descriptor.package_sha256.0
        || !binding_matches(
            operation.config.schema,
            "urn:regen:formats:config:1",
            regen_formats::CONFIG_SCHEMA_BYTES,
        )
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "explicit one-artifact DB Index operation required",
        ));
    }
    let input = invocation.inputs[0];
    let mut operations = provider
        .descriptor
        .operations
        .iter()
        .filter(|d| *d.operation == Operation::Index);
    let descriptor = operations
        .next()
        .ok_or_else(|| invalid("canonicalization_mismatch", "Index descriptor missing"))?;
    if operations.next().is_some()
        || !same(descriptor.config_schema, operation.config.schema)
        || !binding_matches(
            descriptor.result_schema,
            "urn:regen:compact-source-units:2",
            regen_core::COMPACT_SOURCE_UNITS_SCHEMA_BYTES,
        )
        || !descriptor
            .inputs
            .iter()
            .any(|p| p.media_type == input.media_type && same(p.profile, input.profile))
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "extractor descriptor media/schema selection differs",
        ));
    }
    if input.media_type
        != match provider.grammar {
            SourceGrammar::Metadata => "application/json",
            SourceGrammar::Table => "application/x-ndjson",
        }
    {
        return Err(unsupported(
            "unsupported_type",
            "input media differs from explicitly installed grammar",
        ));
    }
    let mut declared = invocation
        .resources
        .resources
        .iter()
        .filter(|r| r.artifact.id.0 == operation.config.artifact.id.0);
    let configuration = declared
        .next()
        .ok_or_else(|| regen_core::Error::missing("original extractor configuration"))?;
    if declared.next().is_some()
        || configuration.kind != ResourceKind::Data
        || !ArtifactStorage::from_view(operation.config.artifact)?.matches(configuration.artifact)
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "exact extractor configuration resource required",
        ));
    }
    let bytes = codec::read_artifact(
        context.reader,
        operation.config.artifact,
        &budget,
        limits.control_bytes,
    )?;
    crate::json::parse(&bytes, &budget, false)?;
    let config: ExtractConfig = serde_json::from_slice(&bytes)
        .map_err(|e| invalid("canonicalization_mismatch", e.to_string()))?;
    config.profile.validate()?;
    if config.format != "regen.extract-config/1"
        || !config.include_unexecuted_branches
        || config.malformed_intervals != "retain_unknown"
        || config.universes.is_empty()
        || config.universes.len() > 6
        || config.universes.iter().collect::<BTreeSet<_>>().len() != config.universes.len()
        || !same(operation.profile, input.profile)
        || !config.profile.with_view(|p| same(p, input.profile))
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "frozen complete extraction configuration/profile required",
        ));
    }
    let mut declaration = None;
    for resource in invocation
        .resources
        .resources
        .iter()
        .filter(|r| r.artifact.role.0 == "output-declaration")
    {
        if resource.kind != ResourceKind::Data {
            return Err(invalid(
                "canonicalization_mismatch",
                "output declaration must be an explicit data resource",
            ));
        }
        let bytes = codec::read_artifact(
            context.reader,
            resource.artifact,
            &budget,
            limits.control_bytes,
        )?;
        crate::json::parse(&bytes, &budget, false)?;
        let selected: Declaration = serde_json::from_slice(&bytes)
            .map_err(|e| invalid("canonicalization_mismatch", e.to_string()))?;
        if declaration.is_some()
            || selected.kind != "report"
            || selected.role != "source-units"
            || selected.media_type != "application/json"
            || !selected
                .profile
                .with_view(|p| same(p, descriptor.result_schema))
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "one exact source-units report declaration required",
            ));
        }
        declaration = Some(selected);
    }
    let declaration =
        declaration.ok_or_else(|| regen_core::Error::missing("source-units report declaration"))?;
    if invocation.expected_outputs.len() != 1
        || invocation.expected_outputs[0].role.0 != "source-units"
        || invocation.expected_outputs[0].kind != ExpectedOutputKind::Report
        || invocation.expected_outputs[0].minimum != 1
        || invocation.expected_outputs[0].maximum != 1
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "exact source-units output population required",
        ));
    }
    let mut report = Report::begin(
        &declaration,
        sink,
        &budget,
        invocation.limits.report_bytes.min(limits.evidence_bytes),
    )?;
    report.write(b"[\"regen.source-units.compact/2\",")?;
    report.json(input)?;
    report.write(b",")?;
    report.json(&regen_formats::source::UNIVERSE_VERSION)?;
    units(
        provider.grammar,
        input,
        context.reader,
        invocation.limits,
        &budget,
        |unit| {
            if !config.universes.contains(unit.universe) {
                return Ok(());
            }
            if unit.universe_version.0 != regen_formats::source::UNIVERSE_VERSION
                || unit.span.is_some_and(|span| {
                    span.artifact_id.0 != input.id.0 || span.sha256.0 != input.sha256.0
                })
            {
                return Err(invalid(
                    "source_units_binding",
                    "compact source inventory cannot share a different owner or universe version",
                ));
            }
            report.write(b",")?;
            report.json(&(
                regen_core::unit_identity::universe_code(*unit.universe),
                unit.occurrence,
                unit.span.map(|span| [span.start, span.end]),
                unit.path,
            ))
        },
    )?;
    report.write(b"]")?;
    report.finish()
}
impl OperationProvider for SourceExtractor<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        let result = execute(self, context, sink);
        disposition(result, sink)
    }
}
