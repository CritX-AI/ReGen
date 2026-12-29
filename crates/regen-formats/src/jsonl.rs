// SPDX-License-Identifier: Apache-2.0
//! Any JSON root per nonempty physical line; record ordinals are identities.
//!
//! [`Lines`] and [`convert_stream`] process one record at a time. Conversions returning a `Vec<u8>` retain
//! the complete output. The whole-document reader ([`Document`]) keeps every record for element-level evidence.
use crate::{
    Profile, json, json_support,
    source::{
        Budget, CounterText, Inventory, Quantity, Refusal, admit, append, check_cancel, unsupported,
    },
};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::{
    cell::OnceCell,
    io::{BufRead, Write},
    ops::Range,
};

#[derive(Debug)]
pub struct Record<'a> {
    pub ordinal: u64,
    pub span: Range<usize>,
    pub delimiter: Range<usize>,
    pub document: json::Document<'a>,
}
/// A JSON Lines document. On the evidence path ([`RunPath::Evidence`]) every record is read and kept when it is
/// parsed; on the plain path the document is checked record by record and nothing is kept, and the records are
/// read again only where a caller asks for them.
#[derive(Debug)]
pub struct Document<'a> {
    source: &'a str,
    records: OnceCell<Vec<Record<'a>>>,
    limits: Limits,
}

/// Whether `limits` are those of the plain path ([`RunPath::limits`]), where a row or line format streams: no
/// ceiling on source units, and none on total input, output or records ([`Holding::Records`]).
pub(crate) fn streams(limits: &Limits) -> bool {
    limits.unit_ceiling().is_none()
}
/// The ceiling on total output a streaming writer keeps: none on the plain path, `maximum` on the evidence path.
pub(crate) fn ceiling(limits: &Limits, maximum: u64) -> Option<u64> {
    (!streams(limits)).then_some(maximum)
}

/// What a streaming conversion read and wrote, and the most memory its reader and writer charged at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Streamed {
    /// Data records read: rows below a CSV header, lines of JSON Lines.
    pub records: u64,
    /// Bytes read from the source.
    pub input_bytes: u64,
    /// Bytes written to the sink.
    pub output_bytes: u64,
    /// The most bytes the reader and the writer charged at once ([`Budget::peak`]): one record and its output,
    /// the header, and the buffers they reuse.
    pub peak: u64,
}

fn read_error(error: &std::io::Error) -> Error {
    Error::new(
        Disposition::ProviderError,
        "input_io",
        format!("reading the input failed: {error}"),
    )
}
fn write_error(error: &std::io::Error) -> Error {
    Error::new(
        Disposition::ProviderError,
        "output_io",
        format!("writing the output failed: {error}"),
    )
}

/// The byte sink of a streaming conversion: the bytes written so far, and the record being written, which is
/// built whole before it is passed on so that a refused record leaves no part of itself behind it.
pub(crate) struct Sink<W> {
    out: W,
    pub(crate) written: u64,
    pub(crate) line: Vec<u8>,
}
impl<W: Write> Sink<W> {
    pub(crate) fn new(out: W) -> Self {
        Self {
            out,
            written: 0,
            line: Vec::new(),
        }
    }
    /// Write `bytes`, refused where they take the output past `maximum` (the evidence path's ceiling).
    pub(crate) fn put(&mut self, bytes: &[u8], maximum: Option<u64>) -> Result<()> {
        let total = self.written.saturating_add(bytes.len() as u64);
        if let Some(allowed) = maximum
            && total > allowed
        {
            return Err(Refusal {
                limit: "output_bytes",
                what: "serialized output bytes",
                observed: total,
                allowed,
                quantity: Quantity::Bytes,
                exact: false,
            }
            .record());
        }
        self.out.write_all(bytes).map_err(|e| write_error(&e))?;
        self.written = total;
        Ok(())
    }
    /// Reserve the encoded record before writing. A smaller output ceiling still
    /// applies to the actual bytes, even if `size` is only an upper bound.
    pub(crate) fn prepare(
        &mut self,
        size: usize,
        maximum: Option<u64>,
        budget: &mut Budget<'_>,
    ) -> Result<u64> {
        let bound = maximum.map_or(u64::MAX, |max| max.saturating_sub(self.written));
        let size = size.min(usize::try_from(bound).unwrap_or(usize::MAX));
        budget.reserve_buffer(
            &mut self.line,
            size,
            "serialized record storage",
            "serialized record allocation",
        )?;
        Ok(bound)
    }
    pub(crate) fn flush(&mut self) -> Result<()> {
        self.out
            .write_all(&self.line)
            .map_err(|e| write_error(&e))?;
        self.written = self.written.saturating_add(self.line.len() as u64);
        self.line.clear();
        Ok(())
    }
    pub(crate) fn finish(mut self) -> Result<u64> {
        self.out.flush().map_err(|e| write_error(&e))?;
        Ok(self.written)
    }
}

/// One record of a JSON Lines stream, read by [`Lines`]: its ordinal, the offset of its line in the source and
/// its value.
#[derive(Debug)]
pub struct Line<'r> {
    pub ordinal: u64,
    pub start: u64,
    pub document: json::Document<'r>,
    /// The memory budget left with this record charged.
    pub remaining: u64,
}
/// Reads a JSON Lines stream in record order. It retains the current line and its value, not prior records.
/// A grammar error can precede an encoding error in a later line; the whole-document reader checks UTF-8 first.
pub struct Lines<'l, R> {
    input: R,
    line: Vec<u8>,
    next: u64,
    ordinal: u64,
    budget: Budget<'l>,
    held: u64,
    ended: bool,
    failed: bool,
}
impl<R> std::fmt::Debug for Lines<'_, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lines")
            .field("next", &self.next)
            .field("ordinal", &self.ordinal)
            .field("peak", &self.budget.peak())
            .finish_non_exhaustive()
    }
}
impl<'l, R: BufRead> Lines<'l, R> {
    /// Begin reading `input`.
    ///
    /// # Errors
    /// Invalid limits, cancellation, or a leading byte order mark.
    pub fn new(input: R, limits: &'l Limits, cancel: &'l dyn Cancellation) -> Result<Self> {
        Self::with_budget(input, Budget::new(limits, cancel, 0)?)
    }
    fn with_budget(mut input: R, budget: Budget<'l>) -> Result<Self> {
        let head = input.fill_buf().map_err(|e| read_error(&e))?;
        if head.starts_with(b"\xef\xbb\xbf") {
            return Err(Error::invalid("bom", "JSONL BOM is not admitted").at(0));
        }
        Ok(Self {
            input,
            line: Vec::new(),
            next: 0,
            ordinal: 0,
            budget,
            held: 0,
            ended: false,
            failed: false,
        })
    }
    /// The most bytes charged at once so far.
    #[must_use]
    pub fn peak(&self) -> u64 {
        self.budget.peak()
    }
    /// The bytes read so far.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.next
    }
    fn grow(&mut self, more: usize) -> Result<()> {
        let needed = self.line.len().saturating_add(more);
        if needed > self.line.capacity() {
            let capacity = needed.max(self.line.capacity().saturating_mul(2));
            self.budget.reserve_buffer(
                &mut self.line,
                capacity,
                "JSONL record storage",
                "JSONL record storage",
            )?;
        }
        Ok(())
    }
    /// Read the next record; `None` after the last.
    ///
    /// # Errors
    /// The grammar and limit errors of [`Document::parse_with_cancel`] at their offsets in the stream, a refused
    /// charge, cancellation or a failed read.
    pub fn next_record(&mut self) -> Result<Option<Line<'_>>> {
        Ok(self.next_budgeted()?.map(|(line, _)| line))
    }
    pub(crate) fn next_budgeted(&mut self) -> Result<Option<(Line<'_>, &mut Budget<'l>)>> {
        self.budget
            .release(usize::try_from(self.held).unwrap_or(usize::MAX));
        self.held = 0;
        if self.ended {
            return Ok(None);
        }
        // Cleared once the record is read: a reader that refused stays refused.
        self.failed = true;
        self.budget.cancelled()?;
        self.line.clear();
        let start = self.next;
        let mut terminated = false;
        loop {
            let buffer = self.input.fill_buf().map_err(|e| read_error(&e))?;
            if buffer.is_empty() {
                break;
            }
            let (take, found) = match buffer.iter().position(|b| *b == b'\n') {
                Some(n) => (n, true),
                None => (buffer.len(), false),
            };
            if self.line.len() + take > self.line.capacity() {
                self.grow(take)?;
            }
            // Not consumed yet: the same bytes again.
            let buffer = self.input.fill_buf().map_err(|e| read_error(&e))?;
            self.line
                .extend_from_slice(buffer.get(..take).unwrap_or_default());
            self.input.consume(take + usize::from(found));
            if found {
                terminated = true;
                break;
            }
            self.budget.cancelled()?;
        }
        if !terminated && self.line.is_empty() {
            self.ended = true;
            self.failed = false;
            return Ok(None);
        }
        self.ended = !terminated;
        self.next = start
            .saturating_add(self.line.len() as u64)
            .saturating_add(u64::from(terminated));
        let at = |n: usize| {
            usize::try_from(start)
                .unwrap_or(usize::MAX)
                .saturating_add(n)
        };
        let content = if terminated && self.line.last() == Some(&b'\r') {
            self.line.len() - 1
        } else {
            self.line.len()
        };
        if start == 0 && self.line.starts_with(b"\xef\xbb\xbf") {
            return Err(Error::invalid("bom", "JSONL BOM is not admitted").at(0));
        }
        std::str::from_utf8(&self.line)
            .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(at(e.valid_up_to())))?;
        let text = self.line.get(..content).unwrap_or_default();
        if text.iter().all(|b| b" \t\r".contains(b)) {
            return Err(
                Error::invalid("jsonl_blank_line", "blank JSONL record is not admitted").at(at(0)),
            );
        }
        let document = json::Document::parse_record(text, &mut self.budget).map_err(|mut e| {
            e.offset = e.offset.map(|n| n + start);
            e
        })?;
        self.held = document.storage_bytes();
        if self.budget.limits.unit_ceiling().is_some() {
            self.budget.unit()?;
        }
        let ordinal = self.ordinal;
        self.ordinal += 1;
        self.failed = false;
        Ok(Some((
            Line {
                ordinal,
                start,
                document,
                remaining: self
                    .budget
                    .limits
                    .memory_bytes
                    .saturating_sub(self.budget.charged()),
            },
            &mut self.budget,
        )))
    }
}

/// Convert a JSON Lines stream from `input` to `output`, one record at a time: to JSON Lines (one compact record
/// a line, LF between them), to one JSON array, or to a CSV or TSV table whose header is the first object's member
/// names. `final_newline` selects whether the output ends with LF. The output is complete only where this
/// returns `Ok`: a caller stages it and installs it whole or not at all.
///
/// On the plain path ([`RunPath::limits`]) no ceiling on total input, output or records applies; on the
/// evidence path the output ceilings of [`Document::serialize`], [`Document::to_json_checked`] and
/// [`crate::csv::from_jsonl`] do. Where a record cannot be converted, the rest of the input is still read, so
/// that a malformed later record is the refusal, as it is for the whole-document reader.
///
/// # Errors
/// A malformed record, a record the target cannot hold, a limit, cancellation, or a failed read or write.
pub fn convert_stream<R: BufRead, W: Write>(
    input: R,
    output: W,
    target: Profile,
    final_newline: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Streamed> {
    convert_budgeted(
        input,
        output,
        target,
        final_newline,
        Budget::new(limits, cancel, 0)?,
    )
}
fn convert_budgeted<R: BufRead, W: Write>(
    input: R,
    output: W,
    target: Profile,
    final_newline: bool,
    budget: Budget<'_>,
) -> Result<Streamed> {
    let limits = budget.limits;
    let mut lines = Lines::with_budget(input, budget)?;
    let mut sink = Sink::new(output);
    let converted = match target {
        Profile::Jsonl => lines_to_lines(&mut lines, &mut sink, final_newline, limits),
        Profile::Json => lines_to_array(&mut lines, &mut sink, final_newline, limits),
        #[cfg(feature = "csv")]
        Profile::Csv | Profile::Tsv => crate::csv::stream::from_lines(
            &mut lines,
            &mut sink,
            crate::csv::delimiter(target)?,
            final_newline,
            limits,
        ),
        _ => Err(unsupported(
            "conversion_profile",
            "JSON Lines streams to JSON Lines, JSON, CSV or TSV",
            0,
        )),
    };
    let records = match converted {
        Ok(records) => records,
        Err(error) => return Err(drain(&mut lines, error)),
    };
    let peak = lines.peak();
    Ok(Streamed {
        records,
        input_bytes: lines.offset(),
        output_bytes: sink.finish()?,
        peak,
    })
}
/// An in-memory caller must admit the complete output as well as its input and working record.
/// Size the exact result before reserving it; a raw `Write` caller does not need this pass.
pub(crate) fn collect(
    source: Profile,
    target: Profile,
    input: &[u8],
    final_newline: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let write = |sink: &mut dyn Write, budget: Budget<'_>| {
        #[cfg(feature = "csv")]
        if matches!(source, Profile::Csv | Profile::Tsv) {
            return crate::csv::stream::convert_budgeted(
                input,
                sink,
                source,
                target,
                final_newline,
                budget,
            );
        }
        let _ = source;
        convert_budgeted(input, sink, target, final_newline, budget)
    };
    let mut result = Vec::new();
    let reserved = input.len() as u64;
    let size = write(&mut std::io::sink(), Budget::new(limits, cancel, reserved)?)?.output_bytes;
    let mut budget = Budget::new(limits, cancel, reserved)?;
    crate::source::Ceiling {
        limit: "output_bytes",
        allowed: limits.output_bytes,
        quantity: Quantity::Bytes,
    }
    .admit(size, "serialized output bytes")?;
    let size =
        usize::try_from(size).map_err(|_platform| Error::limit("serialized output bytes"))?;
    budget.reserve_buffer(
        &mut result,
        size,
        "retained row output",
        "serialized output allocation",
    )?;
    write(&mut result, budget)?;
    Ok(result)
}

/// Read the rest of the stream after `error` stopped a conversion: a malformed record later in the input is the
/// refusal the whole-document reader gives, so it outranks `error`. A cancellation is returned as it is.
pub(crate) fn drain<R: BufRead>(lines: &mut Lines<'_, R>, error: Error) -> Error {
    // The reader's own refusal, a cancellation and a failed read or write are the answer as they are.
    if lines.failed
        || matches!(
            error.disposition,
            Disposition::Cancelled | Disposition::ProviderError
        )
    {
        return error;
    }
    loop {
        match lines.next_record() {
            Ok(Some(_)) => (),
            Ok(None) => return error,
            Err(later) => return later,
        }
    }
}
fn lines_to_lines<R: BufRead, W: Write>(
    lines: &mut Lines<'_, R>,
    sink: &mut Sink<W>,
    final_newline: bool,
    limits: &Limits,
) -> Result<u64> {
    let separators = ceiling(limits, limits.output_bytes);
    let records = ceiling(limits, limits.output_bytes.min(limits.memory_bytes / 2));
    let mut count = 0u64;
    while let Some((line, budget)) = lines.next_budgeted()? {
        if line.ordinal != 0 {
            sink.put(b"\n", separators)?;
        }
        let document = line.document;
        let bound = sink.prepare(document.root().span.len(), records, budget)?;
        json::Value::Source(document.root()).write_json(&mut sink.line, bound)?;
        sink.flush()?;
        count += 1;
    }
    if final_newline && count != 0 {
        sink.put(b"\n", separators)?;
    }
    Ok(count)
}
fn lines_to_array<R: BufRead, W: Write>(
    lines: &mut Lines<'_, R>,
    sink: &mut Sink<W>,
    final_newline: bool,
    limits: &Limits,
) -> Result<u64> {
    let maximum = ceiling(limits, limits.output_bytes.min(limits.memory_bytes / 2));
    sink.put(b"[", maximum)?;
    let mut count = 0u64;
    while let Some((line, budget)) = lines.next_budgeted()? {
        if line.ordinal != 0 {
            sink.put(json::VALUE_SEPARATOR, maximum)?;
        }
        let document = line.document;
        let bound = sink.prepare(document.root().span.len(), maximum, budget)?;
        json::Value::Source(document.root()).write_json(&mut sink.line, bound)?;
        sink.flush()?;
        count += 1;
    }
    sink.put(b"]", maximum)?;
    if final_newline {
        sink.put(b"\n", ceiling(limits, limits.output_bytes))?;
    }
    Ok(count)
}
impl<'a> Document<'a> {
    pub fn parse(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        Self::parse_with_cancel(bytes, limits, &regen_core::NeverCancel)
    }
    /// Read a JSON Lines document. On the plain path ([`RunPath::limits`]) every record is read and checked and
    /// none is kept, so its memory does not grow with the number of records; on the evidence path every record
    /// is kept, charged to the memory budget, and counted against the ceiling on source units.
    ///
    /// # Errors
    /// A malformed record at its offset, a limit, or cancellation.
    pub fn parse_with_cancel(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        if streams(limits) {
            limits.validate_parser_budget()?;
            check_cancel(cancel)?;
            let source = std::str::from_utf8(bytes)
                .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
            let mut lines = Lines::new(bytes, limits, cancel)?;
            while lines.next_record()?.is_some() {}
            return Ok(Self {
                source,
                records: OnceCell::new(),
                limits: *limits,
            });
        }
        let source = admit(bytes, limits, 1, cancel)?;
        if source.starts_with('\u{feff}') {
            return Err(Error::invalid("bom", "JSONL BOM is not admitted").at(0));
        }
        let records = Self::whole(source, limits, cancel, true)?;
        Ok(Self {
            source,
            records: OnceCell::from(records),
            limits: *limits,
        })
    }
    /// Every record of `source`, kept; `budgeted` charges them to the memory budget as the evidence path does.
    fn whole(
        source: &'a str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        budgeted: bool,
    ) -> Result<Vec<Record<'a>>> {
        let bytes = source.as_bytes();
        let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
        let mut records = Vec::new();
        let mut start = 0;
        while start < bytes.len() {
            check_cancel(cancel)?;
            let rest = bytes.get(start..).unwrap_or_default();
            let end = rest
                .iter()
                .position(|b| *b == b'\n')
                .map_or(bytes.len(), |n| start + n);
            let content_end =
                if end < bytes.len() && end > start && rest.get(end - start - 1) == Some(&b'\r') {
                    end - 1
                } else {
                    end
                };
            let content = bytes.get(start..content_end).unwrap_or_default();
            if content.iter().all(|b| b" \t\r".contains(b)) {
                return Err(Error::invalid(
                    "jsonl_blank_line",
                    "blank JSONL record is not admitted",
                )
                .at(start));
            }
            let previous = budget.charged() - bytes.len() as u64;
            let aggregate = |error| crate::source::retained_records_error(error, previous);
            let mut independent;
            let record_budget = if budgeted {
                &mut budget
            } else {
                independent = Budget::new(limits, cancel, content.len() as u64)?;
                &mut independent
            };
            let document =
                json::Document::parse_record(content, record_budget).map_err(|mut e| {
                    e.offset = e.offset.map(|n| n + start as u64);
                    aggregate(e)
                })?;
            let ordinal = records.len() as u64;
            let record = Record {
                ordinal,
                span: start..content_end,
                delimiter: content_end..if end < bytes.len() { end + 1 } else { end },
                document,
            };
            if budgeted {
                budget.unit()?;
                budget.push(&mut records, record).map_err(aggregate)?;
            } else {
                records.push(record);
            }
            start = if end < bytes.len() { end + 1 } else { end };
        }
        Ok(records)
    }
    /// The records of a document read on the plain path, read again and kept, charged as the evidence path does.
    fn kept(&self) -> Result<&[Record<'a>]> {
        if let Some(records) = self.records.get() {
            return Ok(records);
        }
        // The admission and the charges of the evidence path's reader, so that what it refuses is refused here.
        admit(
            self.source.as_bytes(),
            &self.limits,
            1,
            &regen_core::NeverCancel,
        )?;
        let records = Self::whole(self.source, &self.limits, &regen_core::NeverCancel, true)?;
        Ok(self.records.get_or_init(|| records))
    }
    pub fn source(&self) -> &'a str {
        self.source
    }
    /// Every record. A document read on the plain path keeps none: they are read again here, charged to its
    /// memory budget where they fit it and otherwise kept regardless (a caller that must refuse instead uses a
    /// fallible accessor).
    pub fn records(&self) -> &[Record<'a>] {
        if let Ok(records) = self.kept() {
            return records;
        }
        self.records.get_or_init(|| {
            Self::whole(self.source, &self.limits, &regen_core::NeverCancel, false)
                .unwrap_or_default()
        })
    }
    /// The records as one JSON array whose spans are offsets in the whole stream, refused where they do not fit
    /// the memory budget.
    ///
    /// # Errors
    /// The memory budget or the ceiling on source units, for a document read on the plain path.
    #[cfg(feature = "requirements")]
    pub fn try_into_table(self) -> Result<json::Node<'a>> {
        self.kept()?;
        let records = self
            .records
            .into_inner()
            .ok_or_else(|| Error::missing("JSON Lines records"))?;
        let reserved = records
            .iter()
            .fold(self.source.len() as u64, |sum, record| {
                sum.saturating_add(record.document.storage_bytes())
            })
            .saturating_add((records.capacity() * size_of::<Record<'_>>()) as u64);
        let mut budget = Budget::new(&self.limits, &regen_core::NeverCancel, reserved)?;
        budget.charge_named(
            records.len().saturating_mul(size_of::<json::Node<'_>>()),
            "JSONL table storage",
        )?;
        let mut rows = Vec::new();
        rows.try_reserve_exact(records.len())
            .map_err(|_allocation| Error::limit("JSONL table storage"))?;
        for record in records {
            let mut row = record.document.into_root();
            row.relocate(self.source, record.span.start);
            rows.push(row);
        }
        Ok(json::Node::table_node(
            self.source,
            json::Kind::Array(rows),
            0..self.source.len(),
        ))
    }
    pub fn final_newline(&self) -> bool {
        self.source.ends_with('\n')
    }
    pub fn inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &self,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        self.inventory_bound(inventory, &mut crate::semantic::Ignore, None)
    }
    pub(crate) fn inventory_bound<
        'd,
        F: FnMut(&UnitRef<'_>) -> Result<()>,
        B: crate::semantic::Binder<'d>,
    >(
        &'d self,
        inventory: &mut Inventory<'_, F>,
        bindings: &mut B,
        parent: Option<usize>,
    ) -> Result<()> {
        use crate::semantic::{Native, Step};
        let records = self.kept()?;
        inventory.emit(
            Universe::Syntax,
            Some(0..self.source.len()),
            &["jsonl", "stream"],
        )?;
        let mut stream = 0;
        inventory.emit_bound(
            Universe::TypedValues,
            Some(0..self.source.len()),
            &["jsonl", "ordered-record-stream"],
            |unit| {
                stream = bindings.bind(unit, Native::Stream, parent, Step::Stream)?;
                Ok(())
            },
        )?;
        for record in records {
            let ordinal = CounterText::new(record.ordinal);
            inventory.emit(
                Universe::Syntax,
                Some(record.span.clone()),
                &["jsonl", "record", ordinal.as_str()],
            )?;
            inventory.emit(
                Universe::Syntax,
                Some(record.delimiter.clone()),
                &["jsonl", "delimiter", ordinal.as_str()],
            )?;
            json_support::inventory_bound(
                &record.document,
                record.span.start,
                inventory,
                bindings,
                Some(stream),
                Step::Record(record.ordinal),
            )?;
        }
        inventory.emit(
            Universe::Syntax,
            Some(self.source.len()..self.source.len()),
            &[
                "jsonl",
                if self.final_newline() {
                    "terminal-lf"
                } else {
                    "no-terminal-lf"
                },
            ],
        )
    }
    /// Collect ordered records without flattening array-valued records: [`convert_stream`] to JSON over the
    /// document's bytes.
    ///
    /// # Errors
    /// The output exceeds the selected limits or the conversion is cancelled.
    pub fn to_json_checked(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        collect(
            Profile::Jsonl,
            Profile::Json,
            self.source.as_bytes(),
            false,
            limits,
            cancel,
        )
    }
    /// Normalizes record JSON and separators to LF: [`convert_stream`] to JSON Lines over the document's bytes.
    /// The caller explicitly chooses final-LF policy; this operation does not promise source-byte reconstruction.
    ///
    /// # Errors
    /// The output exceeds the selected limits or the conversion is cancelled.
    pub fn serialize(
        &self,
        final_newline: bool,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        collect(
            Profile::Jsonl,
            Profile::Jsonl,
            self.source.as_bytes(),
            final_newline,
            limits,
            cancel,
        )
    }
}
/// Write one compact record per array element; an empty array is an empty stream.
///
/// # Errors
/// The root is not an array, the output exceeds the limits, or the conversion is cancelled.
pub fn from_json_checked(
    doc: &json::Document<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let json::Kind::Array(items) = &doc.root().kind else {
        return Err(unsupported(
            "json_jsonl_root",
            "supply an array with one element per record",
            doc.root().span.start,
        ));
    };
    let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
    let mut output = Vec::new();
    for item in items {
        check_cancel(cancel)?;
        json::Value::Source(item).write_json(&mut output, maximum)?;
        append(&mut output, b"\n", maximum)?;
    }
    Ok(output)
}
pub fn compare(
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    json_support::validate_policy(policy)?;
    let mut limits = *limits;
    limits.memory_bytes /= 2;
    let a = Document::parse_with_cancel(left, &limits, cancel)?;
    let b = Document::parse_with_cancel(right, &limits, cancel)?;
    let (a, b) = (a.kept()?, b.kept()?);
    if a.len() != b.len() {
        return Ok(false);
    }
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    for (a, b) in a.iter().zip(b) {
        if !json_support::nodes(a.document.root(), b.document.root(), policy, cancel)? {
            return Ok(false);
        }
    }
    Ok(true)
}

#[test]
fn direct_streams_use_the_selected_memory_allowance() {
    let limits = Limits {
        memory_bytes: 1024,
        ..Limits::bounded()
    };
    let input = format!("\"{}\"\n", "a".repeat(2048));
    let refused = |result: Result<Streamed>| {
        assert!(result.is_err());
        assert_eq!(
            result
                .as_ref()
                .err()
                .and_then(Refusal::of)
                .map(|r| (r.limit, r.allowed)),
            Some(("memory_bytes", limits.memory_bytes))
        );
    };
    refused(convert_stream(
        input.as_bytes(),
        std::io::sink(),
        Profile::Json,
        false,
        &limits,
        &regen_core::NeverCancel,
    ));
    #[cfg(feature = "csv")]
    refused(crate::csv::convert_stream(
        input.as_bytes(),
        std::io::sink(),
        Profile::Csv,
        false,
        &limits,
        &regen_core::NeverCancel,
    ));
}
