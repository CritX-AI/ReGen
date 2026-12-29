// SPDX-License-Identifier: Apache-2.0
//! CSV and TSV streams retain the header and the current record.
use super::{MAX_FIELD_BYTES, MAX_FIELDS, delimiter, invalid};
use crate::{
    Profile,
    csv_record::ends_field,
    json,
    jsonl::{Lines, Sink, Streamed, ceiling},
    source::{Budget, MAX_FIELDS_PER_RECORD, Quantity, Refusal, append, unsupported},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::{
    collections::BTreeSet,
    io::{BufRead, Write},
};

/// The bytes a reader takes from its source at a time.
const CHUNK: usize = 64 << 10;

/// Where one field of the record being read lies, relative to the record's first byte.
#[derive(Clone, Copy, Debug)]
struct Located {
    /// The field's first byte, its opening quote where it is quoted.
    start: usize,
    content: usize,
    end: usize,
    escaped: bool,
}

impl Located {
    /// The end of the field: after its closing quote where it is quoted.
    fn after(self) -> usize {
        self.end + usize::from(self.content != self.start)
    }
}
/// Reads a CSV or TSV table one record at a time from a byte source. It holds the header, the record being read and
/// one chunk of input; each is charged to the budget before it grows, so [`Reader::peak`] is the largest record
/// with the header and not the table. Errors are reported in record order. The whole-table reader checks
/// UTF-8 before parsing, so a later encoding error can take precedence there.
pub struct Reader<'l, R> {
    input: R,
    delimiter: u8,
    /// Unconsumed input; `window[record]` is the first byte of the record being read.
    window: Vec<u8>,
    /// The offset in the source of `window[0]`.
    base: u64,
    record: usize,
    eof: bool,
    budget: Budget<'l>,
    counting: bool,
    located: Vec<Located>,
    text: String,
    ends: Vec<usize>,
    header_text: String,
    header_ends: Vec<usize>,
    records: u64,
    charged: Charged,
    failed: bool,
}
/// The capacity charged for each buffer a reader reuses.
#[derive(Clone, Copy, Debug, Default)]
struct Charged {
    window: usize,
    located: usize,
    text: usize,
    ends: usize,
    header_text: usize,
    header_ends: usize,
}
/// The fields of one record: the header or a data record.
#[derive(Clone, Copy, Debug)]
pub struct Fields<'r> {
    text: &'r str,
    ends: &'r [usize],
}
impl<'r> Fields<'r> {
    #[must_use]
    pub fn len(&self) -> usize {
        self.ends.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
    /// The decoded fields in order.
    pub fn iter(&self) -> impl Iterator<Item = &'r str> + use<'r> {
        let (text, ends) = (self.text, self.ends);
        ends.iter().scan(0, move |start, end| {
            let field = text.get(*start..*end);
            *start = *end;
            field
        })
    }
}
fn read_error(error: &std::io::Error) -> Error {
    Error::new(
        regen_core::contracts::Disposition::ProviderError,
        "input_io",
        format!("reading the input failed: {error}"),
    )
}
/// Reserve room for `more` elements of `values`, charged to `budget` before it is allocated.
fn reserve<T>(
    budget: &mut Budget<'_>,
    charged: &mut usize,
    values: &mut Vec<T>,
    more: usize,
) -> Result<()> {
    let needed = values.len().saturating_add(more);
    if needed > values.capacity() {
        let capacity = needed.max(values.capacity().saturating_mul(2)).max(16);
        let bytes = capacity.saturating_mul(size_of::<T>());
        budget.charge_named(bytes, "CSV record storage")?;
        values
            .try_reserve_exact(capacity - values.len())
            .map_err(|_reserve| Error::limit("CSV record storage"))?;
        budget.release(*charged);
        *charged = values.capacity().saturating_mul(size_of::<T>());
        if *charged > bytes {
            budget.charge_named(*charged - bytes, "CSV record storage")?;
        }
    }
    Ok(())
}
impl<R> std::fmt::Debug for Reader<'_, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("offset", &(self.base + self.record as u64))
            .field("records", &self.records)
            .field("peak", &self.budget.peak())
            .finish_non_exhaustive()
    }
}
impl<'l, R: BufRead> Reader<'l, R> {
    /// Begin reading CSV and read its header.
    ///
    /// # Errors
    /// Invalid limits, a malformed or missing header, a limit, cancellation or a failed read.
    pub fn new(input: R, limits: &'l Limits, cancel: &'l dyn Cancellation) -> Result<Self> {
        Self::for_profile(Profile::Csv, input, limits, cancel)
    }

    /// Begin a CSV or TSV stream with the selected profile's delimiter.
    ///
    /// # Errors
    /// Refuses other profiles and reports header, budget, cancellation and I/O errors.
    pub fn for_profile(
        profile: Profile,
        input: R,
        limits: &'l Limits,
        cancel: &'l dyn Cancellation,
    ) -> Result<Self> {
        Self::with_budget(input, delimiter(profile)?, Budget::new(limits, cancel, 0)?)
    }

    fn with_budget(input: R, delimiter: u8, budget: Budget<'l>) -> Result<Self> {
        let counting = budget.limits.unit_ceiling().is_some();
        let mut reader = Self {
            input,
            delimiter,
            window: Vec::new(),
            base: 0,
            record: 0,
            eof: false,
            budget,
            counting,
            located: Vec::new(),
            text: String::new(),
            ends: Vec::new(),
            header_text: String::new(),
            header_ends: Vec::new(),
            records: 0,
            charged: Charged::default(),
            failed: true,
        };
        while reader.window.len() < 3 && reader.fill()? {}
        if reader.window.starts_with(b"\xef\xbb\xbf") {
            reader.record = 3;
        }
        if !reader.ensure(0)? {
            return Err(invalid(
                "csv_header",
                "supply a header record",
                reader.at(0),
            ));
        }
        reader.read(true)?;
        std::mem::swap(&mut reader.text, &mut reader.header_text);
        std::mem::swap(&mut reader.ends, &mut reader.header_ends);
        let charged = &mut reader.charged;
        std::mem::swap(&mut charged.text, &mut charged.header_text);
        std::mem::swap(&mut charged.ends, &mut charged.header_ends);
        reader.failed = false;
        Ok(reader)
    }
    /// The header's names.
    #[must_use]
    pub fn header(&self) -> Fields<'_> {
        Fields {
            text: &self.header_text,
            ends: &self.header_ends,
        }
    }
    /// The most bytes charged at once so far.
    #[must_use]
    pub fn peak(&self) -> u64 {
        self.budget.peak()
    }
    /// The bytes read so far.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.base + self.record as u64
    }
    /// The data records read so far.
    #[must_use]
    pub fn records(&self) -> u64 {
        self.records
    }
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }
    /// Read the next data record; `None` after the last.
    ///
    /// # Errors
    /// The grammar and limit errors of [`super::Document::parse`] at their offsets, a refused charge,
    /// cancellation or a failed read.
    pub fn next_record(&mut self) -> Result<Option<Fields<'_>>> {
        Ok(self.next_budgeted()?.map(|(fields, _)| fields))
    }
    fn next_budgeted(&mut self) -> Result<Option<(Fields<'_>, &mut Budget<'l>)>> {
        if !self.ensure(0)? {
            return Ok(None);
        }
        self.budget.cancelled()?;
        self.failed = true;
        self.read(false)?;
        self.failed = false;
        self.records += 1;
        Ok(Some((
            Fields {
                text: &self.text,
                ends: &self.ends,
            },
            &mut self.budget,
        )))
    }
    /// The offset in the source of `i` bytes after the record's first byte.
    fn at(&self, i: usize) -> usize {
        usize::try_from(self.base)
            .unwrap_or(usize::MAX)
            .saturating_add(self.record)
            .saturating_add(i)
    }
    /// Take another chunk of input, first dropping what precedes the record being read; false at its end.
    fn fill(&mut self) -> Result<bool> {
        if self.eof {
            return Ok(false);
        }
        self.budget.cancelled()?;
        if self.record != 0 {
            self.window.drain(..self.record);
            self.base += self.record as u64;
            self.record = 0;
        }
        let chunk = self.input.fill_buf().map_err(|e| read_error(&e))?;
        // A small budget reads in smaller pieces.
        let most = usize::try_from(self.budget.limits.memory_bytes / 16).unwrap_or(CHUNK);
        let take = chunk.len().min(CHUNK.min(most).max(1));
        if take == 0 {
            self.eof = true;
            return Ok(false);
        }
        reserve(
            &mut self.budget,
            &mut self.charged.window,
            &mut self.window,
            take,
        )?;
        // Not consumed yet: the same bytes again.
        let chunk = self.input.fill_buf().map_err(|e| read_error(&e))?;
        self.window
            .extend_from_slice(chunk.get(..take).unwrap_or_default());
        self.input.consume(take);
        Ok(true)
    }
    /// Whether the record has a byte `i` bytes after its first, reading more input where needed.
    fn ensure(&mut self, i: usize) -> Result<bool> {
        while self.record + i >= self.window.len() {
            if !self.fill()? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn byte(&mut self, i: usize) -> Result<Option<u8>> {
        Ok(if self.ensure(i)? {
            self.window.get(self.record + i).copied()
        } else {
            None
        })
    }
    /// The next byte the grammar looks at from `i` on (`None` at the end of the input), the bytes before it in
    /// the last piece of input looked at, and `i` and the field's decoded `size` past the pieces before that. It
    /// stops early, with `None`, where those bytes would take the field past its limit.
    fn scan(
        &mut self,
        mut i: usize,
        quoted: bool,
        mut size: usize,
    ) -> Result<(Option<u8>, usize, usize, usize)> {
        loop {
            let available = self.window.get(self.record + i..).unwrap_or_default();
            let stop = if quoted {
                available.iter().position(|b| matches!(b, b'"' | 0))
            } else {
                available
                    .iter()
                    .position(|&b| b == self.delimiter || matches!(b, b'\r' | b'\n' | b'"' | 0))
            };
            if let Some(n) = stop {
                return Ok((available.get(n).copied(), n, i, size));
            }
            let n = available.len();
            if size + n > MAX_FIELD_BYTES {
                return Ok((None, n, i, size));
            }
            size += n;
            i += n;
            if !self.fill()? {
                return Ok((None, 0, i, size));
            }
        }
    }
    /// Read one field starting `i` bytes into the record.
    fn field(&mut self, mut i: usize) -> Result<Located> {
        let start = i;
        let quoted = self.byte(i)? == Some(b'"');
        i += usize::from(quoted);
        let content = i;
        let mut size = 0usize;
        let mut escaped = false;
        loop {
            let (found, run);
            (found, run, i, size) = self.scan(i, quoted, size)?;
            if size + run > MAX_FIELD_BYTES {
                return Err(crate::source::exceeded(
                    "field_bytes",
                    "CSV field exceeds 1048576 decoded UTF-8 bytes",
                    (size + run) as u64,
                    MAX_FIELD_BYTES as u64,
                    Quantity::Bytes,
                )
                .at(self.at(i + (MAX_FIELD_BYTES - size))));
            }
            size += run;
            i += run;
            let Some(byte) = found else {
                if quoted {
                    return Err(invalid(
                        "csv_unterminated",
                        "close the quoted field",
                        self.at(start),
                    ));
                }
                return Ok(Located {
                    start,
                    content,
                    end: i,
                    escaped,
                });
            };
            match byte {
                0 => return Err(invalid("csv_nul", "remove the NUL byte", self.at(i))),
                b'"' if !quoted => {
                    return Err(invalid(
                        "csv_quote",
                        "quote the whole field and double its quotes",
                        self.at(i),
                    ));
                }
                b'"' if self.byte(i + 1)? == Some(b'"') => {
                    escaped = true;
                    size += 1;
                    if size > MAX_FIELD_BYTES {
                        return Err(crate::source::exceeded(
                            "field_bytes",
                            "CSV field exceeds 1048576 decoded UTF-8 bytes",
                            (size) as u64,
                            MAX_FIELD_BYTES as u64,
                            Quantity::Bytes,
                        )
                        .at(self.at(i + 1)));
                    }
                    i += 2;
                }
                b'"' => {
                    let end = i;
                    i += 1;
                    return match self.byte(i)? {
                        next if ends_field(next, self.delimiter) => Ok(Located {
                            start,
                            content,
                            end,
                            escaped,
                        }),
                        Some(0) => Err(invalid("csv_nul", "remove the NUL byte", self.at(i))),
                        _ => Err(invalid(
                            "csv_after_quote",
                            "follow the closing quote with the delimiter or record end",
                            self.at(i),
                        )),
                    };
                }
                // A delimiter or record end ends an unquoted field.
                _ => {
                    return Ok(Located {
                        start,
                        content,
                        end: i,
                        escaped,
                    });
                }
            }
        }
    }

    /// Read one record into `text` and `ends`; the header where `header`.
    fn read(&mut self, header: bool) -> Result<()> {
        self.located.clear();
        let mut i = 0;
        loop {
            if self.located.len() == MAX_FIELDS {
                return Err(self
                    .budget
                    .fields(MAX_FIELDS as u64 + 1, "CSV exceeds 4096 fields per record")
                    .err()
                    .unwrap_or_else(|| {
                        crate::source::exceeded(
                            "fields_per_record",
                            "CSV exceeds 4096 fields per record",
                            MAX_FIELDS as u64 + 1,
                            MAX_FIELDS as u64,
                            Quantity::Fields,
                        )
                    })
                    .at(self.at(i)));
            }
            if !header && self.located.len() == self.header_ends.len() {
                return Err(invalid(
                    "csv_width",
                    "use the header field count for every record",
                    self.at(i),
                ));
            }
            if self.counting {
                self.budget.unit()?;
            }
            let f = self.field(i)?;
            reserve(
                &mut self.budget,
                &mut self.charged.located,
                &mut self.located,
                1,
            )?;
            self.located.push(f);
            i = f.after();
            if self.byte(i)? != Some(self.delimiter) {
                break;
            }
            i += 1;
        }
        let raw = self
            .window
            .get(self.record..self.record + i)
            .unwrap_or_default();
        if let Err(e) = std::str::from_utf8(raw) {
            return Err(Error::invalid("utf8", "malformed UTF-8").at(self.at(e.valid_up_to())));
        }
        if header {
            self.names()?;
        } else if self.located.len() != self.header_ends.len() {
            return Err(invalid(
                "csv_width",
                "use the header field count for every record",
                self.at(i),
            ));
        }
        if self.byte(i)? == Some(b'\r') {
            if self.byte(i + 1)? != Some(b'\n') {
                return Err(invalid(
                    "csv_line_end",
                    "use LF or CRLF between records",
                    self.at(i),
                ));
            }
            i += 1;
        }
        let ended = self.byte(i)?.is_some();
        self.decode(i)?;
        self.record += i + usize::from(ended);
        Ok(())
    }
    /// The header's names: each nonempty and distinct, compared decoded.
    fn names(&mut self) -> Result<()> {
        let raw = self.window.get(self.record..).unwrap_or_default();
        let raw = std::str::from_utf8(
            raw.get(..self.located.last().map_or(0, |f| f.end))
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        let mut names = BTreeSet::new();
        for (column, f) in self.located.iter().enumerate() {
            if f.content == f.end {
                return Err(Error::invalid(
                    "csv_empty_name",
                    format!("empty header at column {}; supply a name", column + 1),
                )
                .at(self.at(f.start)));
            }
            self.budget.charge(128)?;
            let name = raw.get(f.content..f.end).unwrap_or_default();
            let name = if f.escaped {
                std::borrow::Cow::Owned(name.replace("\"\"", "\""))
            } else {
                std::borrow::Cow::Borrowed(name)
            };
            if !names.insert(name) {
                return Err(invalid(
                    "csv_duplicate_name",
                    "use distinct column names",
                    self.at(f.start),
                ));
            }
        }
        Ok(())
    }
    /// Decode the fields of the record whose bytes are the window's first `i` from the record on.
    fn decode(&mut self, i: usize) -> Result<()> {
        let raw = self
            .window
            .get(self.record..self.record + i)
            .and_then(|raw| std::str::from_utf8(raw).ok())
            .unwrap_or_default();
        self.text.clear();
        self.ends.clear();
        // The decoded text is never longer than the record's bytes.
        let bytes = self.located.last().map_or(0, |f| f.end);
        if bytes > self.text.capacity() {
            self.budget.charge_named(
                bytes.saturating_sub(self.charged.text),
                "CSV record storage",
            )?;
            self.text
                .try_reserve_exact(bytes)
                .map_err(|_reserve| Error::limit("CSV record storage"))?;
            self.charged.text = self.charged.text.max(self.text.capacity());
        }
        reserve(
            &mut self.budget,
            &mut self.charged.ends,
            &mut self.ends,
            self.located.len(),
        )?;
        for f in &self.located {
            let content = raw.get(f.content..f.end).unwrap_or_default();
            if f.escaped {
                for (n, part) in content.split("\"\"").enumerate() {
                    if n != 0 {
                        self.text.push('"');
                    }
                    self.text.push_str(part);
                }
            } else {
                self.text.push_str(content);
            }
            self.ends.push(self.text.len());
        }
        Ok(())
    }
}

/// One JSON string in the native spelling of [`json::write_string`]: copied as it is where nothing in it is
/// escaped, which is the same bytes.
fn json_string(out: &mut Vec<u8>, value: &str, maximum: u64) -> Result<()> {
    if value.bytes().any(|b| b < 0x20 || b == b'"' || b == b'\\') {
        return json::write_string(out, value, maximum);
    }
    append(out, b"\"", maximum)?;
    append(out, value.as_bytes(), maximum)?;
    append(out, b"\"", maximum)
}
fn needs_quotes(text: &str, delimiter: u8) -> bool {
    text.is_empty()
        || text.starts_with('\u{feff}')
        || text.contains([char::from(delimiter), '"', '\r', '\n'])
}

pub(super) fn write_field(
    out: &mut Vec<u8>,
    text: &str,
    column: usize,
    delimiter: u8,
    max: u64,
) -> Result<()> {
    if column != 0 {
        append(out, &[delimiter], max)?;
    }
    if !needs_quotes(text, delimiter) {
        return append(out, text.as_bytes(), max);
    }
    append(out, b"\"", max)?;
    for (i, part) in text.split('"').enumerate() {
        if i != 0 {
            append(out, b"\"\"", max)?;
        }
        append(out, part.as_bytes(), max)?;
    }
    append(out, b"\"", max)
}

/// Convert a CSV table from `input` to `output`, one record at a time: to CSV, TSV, JSON Lines (one
/// object per row) or to one JSON array of them. `final_newline` selects whether the output ends with LF. The
/// output is complete only where this returns `Ok`: a caller stages it and installs it whole or not at all.
///
/// On the plain path ([`crate::source::RunPath::limits`]) no ceiling on total input, output or records applies;
/// on the evidence path the output ceiling of [`super::Document::serialize`] and
/// [`super::Document::to_json`] does. Where a record cannot be written, the rest of the input is still read, so
/// that a malformed later record is the refusal, as it is for the whole-table reader.
///
/// # Errors
/// A malformed table, a header without rows for JSON, a limit, cancellation, or a failed read or write.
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
        Profile::Csv,
        target,
        final_newline,
        Budget::new(limits, cancel, 0)?,
    )
}
pub(crate) fn convert_budgeted<R: BufRead, W: Write>(
    input: R,
    output: W,
    source: Profile,
    target: Profile,
    final_newline: bool,
    budget: Budget<'_>,
) -> Result<Streamed> {
    let limits = budget.limits;
    let mut reader = Reader::with_budget(input, delimiter(source)?, budget)?;
    let mut sink = Sink::new(output);
    let converted = match target {
        Profile::Csv | Profile::Tsv => to_delimited(
            &mut reader,
            &mut sink,
            delimiter(target)?,
            final_newline,
            limits,
        ),
        Profile::Jsonl | Profile::Json => to_json(
            &mut reader,
            &mut sink,
            target == Profile::Jsonl,
            final_newline,
            limits,
        ),
        _ => Err(unsupported(
            "conversion_profile",
            "tables stream to CSV, TSV, JSON Lines or JSON",
            0,
        )),
    };
    if let Err(error) = converted {
        if reader.failed()
            || matches!(
                error.disposition,
                regen_core::contracts::Disposition::Cancelled
                    | regen_core::contracts::Disposition::ProviderError
            )
        {
            return Err(error);
        }
        // A malformed later record is the whole-table reader's refusal, so it outranks this one.
        loop {
            match reader.next_record() {
                Ok(Some(_)) => (),
                Ok(None) => return Err(error),
                Err(later) => return Err(later),
            }
        }
    }
    let peak = reader.peak();
    Ok(Streamed {
        records: reader.records(),
        input_bytes: reader.offset(),
        output_bytes: sink.finish()?,
        peak,
    })
}
fn field_size(text: &str, delimiter: u8) -> usize {
    let quotes = text.bytes().filter(|&b| b == b'"').count();
    let enclose = quotes != 0 || needs_quotes(text, delimiter);
    text.len() + quotes + usize::from(enclose) * 2
}
fn json_string_size(text: &str) -> usize {
    text.bytes().fold(2, |n, b| {
        n + match b {
            b'"' | b'\\' | 8 | 9 | 10 | 12 | 13 => 2,
            0..=31 => 6,
            _ => 1,
        }
    })
}
fn row_size(fields: &Fields<'_>, delimiter: u8) -> usize {
    fields
        .iter()
        .map(|text| field_size(text, delimiter))
        .sum::<usize>()
        + fields.len().saturating_sub(1)
}
fn to_delimited<R: BufRead, W: Write>(
    reader: &mut Reader<'_, R>,
    sink: &mut Sink<W>,
    delimiter: u8,
    final_newline: bool,
    limits: &Limits,
) -> Result<()> {
    let maximum = ceiling(limits, limits.output_bytes);
    let size = row_size(&reader.header(), delimiter);
    let bound = sink.prepare(size, maximum, &mut reader.budget)?;
    for (column, field) in reader.header().iter().enumerate() {
        write_field(&mut sink.line, field, column, delimiter, bound)?;
    }
    sink.flush()?;
    while let Some((fields, budget)) = reader.next_budgeted()? {
        sink.put(b"\n", maximum)?;
        let bound = sink.prepare(row_size(&fields, delimiter), maximum, budget)?;
        for (column, field) in fields.iter().enumerate() {
            write_field(&mut sink.line, field, column, delimiter, bound)?;
        }
        sink.flush()?;
    }
    if final_newline {
        sink.put(b"\n", maximum)?;
    }
    Ok(())
}
fn to_json<R: BufRead, W: Write>(
    reader: &mut Reader<'_, R>,
    sink: &mut Sink<W>,
    lines: bool,
    final_newline: bool,
    limits: &Limits,
) -> Result<()> {
    let maximum = ceiling(limits, limits.output_bytes);
    // Each header name as a member name, written once and repeated in every object.
    let kept: usize = reader
        .header()
        .iter()
        .map(|name| size_of::<Vec<u8>>() + json_string_size(name) + 1)
        .sum();
    reader.budget.charge_named(kept, "CSV record storage")?;
    let mut names = Vec::with_capacity(reader.header().len());
    for name in reader.header().iter() {
        let mut member = Vec::with_capacity(json_string_size(name) + 1);
        json_string(&mut member, name, u64::MAX)?;
        member.extend_from_slice(json::NAME_SEPARATOR);
        names.push(member);
    }
    let name_bytes: usize = names.iter().map(Vec::len).sum();
    let mut first = true;
    while let Some((fields, budget)) = reader.next_budgeted()? {
        if first {
            if !lines {
                sink.put(b"[", maximum)?;
            }
        } else {
            sink.put(if lines { b"\n" } else { b"," }, maximum)?;
        }
        first = false;
        let size = 2
            + name_bytes
            + fields.len().saturating_sub(1)
            + fields.iter().map(json_string_size).sum::<usize>();
        let bound = sink.prepare(size, maximum, budget)?;
        append(&mut sink.line, b"{", bound)?;
        for (j, (value, name)) in fields.iter().zip(&names).enumerate() {
            if j != 0 {
                append(&mut sink.line, json::VALUE_SEPARATOR, bound)?;
            }
            append(&mut sink.line, name, bound)?;
            json_string(&mut sink.line, value, bound)?;
        }
        append(&mut sink.line, b"}", bound)?;
        sink.flush()?;
    }
    if first {
        return Err(unsupported(
            "csv_header_only",
            "supply a data record to carry the column names",
            0,
        ));
    }
    if !lines {
        sink.put(b"]", maximum)?;
    }
    if final_newline {
        sink.put(b"\n", maximum)?;
    }
    Ok(())
}

/// The first object of a JSON Lines stream as a table header: its members, refused where it is not an object,
/// has no member or has more than a record may.
pub(super) fn header_of<'d>(
    document: &'d json::Document<'_>,
    start: usize,
) -> Result<&'d [json::Member<'d>]> {
    let root = document.root();
    let json::Kind::Object(header) = &root.kind else {
        return Err(unsupported(
            "csv_object",
            "use an object for every record",
            start + root.span.start,
        ));
    };
    if header.is_empty() {
        return Err(unsupported(
            "csv_no_columns",
            "supply at least one named string member",
            root.span.start,
        ));
    }
    if header.len() > MAX_FIELDS {
        return Err(Refusal {
            limit: "fields_per_record",
            what: "CSV exceeds 4096 fields per record",
            observed: header.len() as u64,
            allowed: MAX_FIELDS_PER_RECORD,
            quantity: Quantity::Fields,
            exact: true,
        }
        .record()
        .at(root.span.start));
    }
    Ok(header)
}
pub(super) fn csv_text(text: &str, pos: usize) -> Result<()> {
    if text.contains('\0') {
        return Err(unsupported(
            "csv_nul",
            "remove the NUL from the string",
            pos,
        ));
    }
    if text.len() > MAX_FIELD_BYTES {
        return Err(crate::source::exceeded(
            "field_bytes",
            "CSV field exceeds 1048576 decoded UTF-8 bytes",
            (text.len()) as u64,
            MAX_FIELD_BYTES as u64,
            Quantity::Bytes,
        )
        .at(pos));
    }
    Ok(())
}
/// JSON Lines to CSV or TSV, one record at a time: the first object's member names are the header and every object has
/// the same names in the same order, each with a string.
pub(crate) fn from_lines<R: BufRead, W: Write>(
    lines: &mut Lines<'_, R>,
    sink: &mut Sink<W>,
    delimiter: u8,
    final_newline: bool,
    limits: &Limits,
) -> Result<u64> {
    let maximum = ceiling(limits, limits.output_bytes);
    let mut header: Vec<String> = Vec::new();
    let mut count = 0u64;
    while let Some((line, budget)) = lines.next_budgeted()? {
        let start = usize::try_from(line.start).unwrap_or(usize::MAX);
        let document = line.document;
        let root = document.root();
        if count != 0 {
            sink.put(b"\n", maximum)?;
        }
        // The JSON spelling quotes every name and value and escapes inner quotes.
        let bound = sink.prepare(root.span.len(), maximum, budget)?;
        if count == 0 {
            // The first object's member names are the header, kept for the records that follow.
            let members = header_of(&document, start)?;
            for (col, member) in members.iter().enumerate() {
                if member.key.is_empty() {
                    return Err(unsupported(
                        "csv_empty_name",
                        "name every column",
                        member.key_span.start,
                    ));
                }
                csv_text(&member.key, member.key_span.start)?;
                write_field(&mut sink.line, &member.key, col, delimiter, bound)?;
            }
            let kept = members
                .iter()
                .map(|m| m.key.len() + size_of::<String>())
                .sum();
            budget.charge_named(kept, "JSONL to CSV header storage")?;
            header = members.iter().map(|m| m.key.to_string()).collect();
        }
        let json::Kind::Object(members) = &root.kind else {
            return Err(unsupported(
                "csv_object",
                "use an object for every record",
                start + root.span.start,
            ));
        };
        if count == 0 {
            append(&mut sink.line, b"\n", bound)?;
        }
        for (col, m) in members.iter().enumerate() {
            if header.get(col).is_none_or(|h| *h != m.key) {
                return Err(unsupported(
                    "csv_columns",
                    "use the first object's member names in order",
                    start + m.key_span.start,
                ));
            }
            let pos = start + m.value.span.start;
            let json::Kind::String(text) = &m.value.kind else {
                return Err(unsupported(
                    "csv_string",
                    "use a string value in every column",
                    pos,
                ));
            };
            csv_text(text, pos)?;
            write_field(&mut sink.line, text, col, delimiter, bound)?;
        }
        if members.len() < header.len() {
            return Err(unsupported(
                "csv_columns",
                "include every member of the first object",
                start + root.span.end - 1,
            ));
        }
        sink.flush()?;
        count += 1;
    }
    if count == 0 {
        return Err(unsupported(
            "csv_no_records",
            "supply an object to define the header",
            0,
        ));
    }
    if final_newline {
        sink.put(b"\n", maximum)?;
    }
    Ok(count)
}
