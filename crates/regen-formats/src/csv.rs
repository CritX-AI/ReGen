// SPDX-License-Identifier: Apache-2.0
//! UTF-8 comma-separated text, with a required unique header. Spans include field quotes.
//!
//! [`Reader`] and [`convert_stream`] retain the header and the current record. Conversions returning a
//! `Vec<u8>` collect the whole output. [`Document`] keeps every field and its span for element-level evidence.
use crate::{
    Profile, json, jsonl,
    source::{self, Budget, check_cancel, unsupported},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::{borrow::Cow, cell::OnceCell, collections::BTreeSet, ops::Range};

pub(crate) mod stream;
pub(crate) mod tables;

pub use stream::{Fields, Reader, convert_stream};

/// The fields one record may have: the named limit `fields_per_record` ([`source::MAX_FIELDS_PER_RECORD`]).
pub const MAX_FIELDS: usize = 4096;
pub const MAX_FIELD_BYTES: usize = 1 << 20;

#[derive(Debug)]
struct Field<'a> {
    text: Cow<'a, str>,
    span: Range<usize>,
}
/// The header and rows of a table, each field with its decoded text and its span in the source.
#[derive(Debug)]
struct Table<'a> {
    header: Vec<Field<'a>>,
    rows: Vec<Vec<Field<'a>>>,
}
/// A CSV table. On the evidence path ([`source::RunPath::Evidence`]) every field is read and kept when it is
/// parsed; on the plain path the table is checked record by record and nothing is kept, and the fields are read
/// again only where a caller asks for them (a requirements table, an inventory).
#[derive(Debug)]
pub struct Document<'a> {
    table: OnceCell<Table<'a>>,
    source: &'a [u8],
    limits: Limits,
    /// The data records and the decoded bytes of the header's names, counted as the table is read.
    rows: usize,
    names: usize,
}

// Reserve repeated name bytes before visiting any record. The size pass reads field lengths only.
fn charge_names(budget: &mut Budget<'_>, per_record: usize, records: usize) -> Result<()> {
    budget.charge_named(per_record.saturating_mul(records),
        "CSV memory_bytes: repeated header names for record addresses, labels or JSON members; select fewer records or shorter names")
}

fn invalid(code: &'static str, message: &str, at: usize) -> Error {
    Error::invalid(code, message).at(at)
}
fn field<'a>(source: &'a str, at: &mut usize, budget: &mut Budget<'_>) -> Result<Field<'a>> {
    let start = *at;
    let bytes = source.as_bytes();
    let quoted = bytes.get(start) == Some(&b'"');
    *at += usize::from(quoted);
    let content = *at;
    let mut escaped = false;
    let mut size: usize = 0;
    loop {
        if size.is_multiple_of(4096) {
            check_cancel(budget.cancel)?;
        }
        match bytes.get(*at) {
            Some(0) => return Err(invalid("csv_nul", "remove the NUL byte", *at)),
            Some(b'"') if !quoted => {
                return Err(invalid(
                    "csv_quote",
                    "quote the whole field and double its quotes",
                    *at,
                ));
            }
            Some(b'"') if bytes.get(*at + 1) == Some(&b'"') => {
                escaped = true;
                *at += 1;
            }
            None if quoted => {
                return Err(invalid("csv_unterminated", "close the quoted field", start));
            }
            None | Some(b'"') => break,
            Some(b',' | b'\r' | b'\n') if !quoted => break,
            _ => (),
        }
        size += 1;
        if size > MAX_FIELD_BYTES {
            return Err(source::exceeded(
                "field_bytes",
                "CSV field exceeds 1048576 decoded UTF-8 bytes",
                (size) as u64,
                MAX_FIELD_BYTES as u64,
                regen_core::Quantity::Bytes,
            )
            .at(*at));
        }
        *at += 1;
    }
    let raw = source
        .get(content..*at)
        .ok_or_else(|| invalid("utf8", "invalid field boundary", content))?;
    let text = if escaped {
        budget.charge(raw.len())?;
        Cow::Owned(raw.replace("\"\"", "\""))
    } else {
        Cow::Borrowed(raw)
    };
    *at += usize::from(quoted);
    if quoted && !matches!(bytes.get(*at), None | Some(b',' | b'\r' | b'\n')) {
        return Err(if bytes.get(*at) == Some(&0) {
            invalid("csv_nul", "remove the NUL byte", *at)
        } else {
            invalid(
                "csv_after_quote",
                "follow the closing quote with a comma or record end",
                *at,
            )
        });
    }
    Ok(Field {
        text,
        span: start..*at,
    })
}
impl<'a> Document<'a> {
    /// Read the header and data records. On the evidence path the original byte span of each field is kept; on
    /// the plain path ([`source::RunPath::limits`]) every record is read and checked and none is kept, so the
    /// memory a parse holds does not grow with the number of rows.
    ///
    /// # Errors
    /// Returns a located grammar error for malformed input, or a cancellation or limit error.
    pub fn parse(bytes: &'a [u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        if jsonl::streams(limits) {
            limits.validate_parser_budget()?;
            check_cancel(cancel)?;
            std::str::from_utf8(bytes)
                .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
            let mut reader = Reader::new(bytes, limits, cancel)?;
            let names = reader.header().iter().map(str::len).sum();
            while reader.next_record()?.is_some() {}
            return Ok(Self {
                table: OnceCell::new(),
                source: bytes,
                limits: *limits,
                rows: usize::try_from(reader.records()).unwrap_or(usize::MAX),
                names,
            });
        }
        let table = Table::parse(bytes, limits, cancel)?;
        Ok(Self {
            rows: table.rows.len(),
            names: table.header.iter().map(|f| f.text.len()).sum(),
            table: OnceCell::from(table),
            source: bytes,
            limits: *limits,
        })
    }
    /// The fields with their spans: kept by an evidence path parse, read again for one on the plain path under
    /// the same admission and charges, so that what the evidence path refuses is refused here.
    fn whole(&self) -> Result<&Table<'a>> {
        if let Some(table) = self.table.get() {
            return Ok(table);
        }
        let table = Table::parse(self.source, &self.limits, &regen_core::NeverCancel)?;
        Ok(self.table.get_or_init(|| table))
    }
}
impl<'a> Table<'a> {
    /// Read the header and data records, retaining the original byte span of each field.
    fn parse(bytes: &'a [u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        let source = source::admit(bytes, limits, 1, cancel)?;
        let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
        let mut at = if source.starts_with('\u{feff}') { 3 } else { 0 };
        if at == bytes.len() {
            return Err(invalid("csv_header", "supply a header record", at));
        }
        let mut doc = Self {
            header: Vec::new(),
            rows: Vec::new(),
        };
        while at < bytes.len() {
            let header = doc.header.is_empty();
            let mut row = Vec::new();
            loop {
                if row.len() == MAX_FIELDS {
                    return Err(budget
                        .fields(MAX_FIELDS as u64 + 1, "CSV exceeds 4096 fields per record")
                        .err()
                        .unwrap_or_else(|| {
                            source::exceeded(
                                "fields_per_record",
                                "CSV exceeds 4096 fields per record",
                                MAX_FIELDS as u64 + 1,
                                MAX_FIELDS as u64,
                                regen_core::Quantity::Fields,
                            )
                        })
                        .at(at));
                }
                if !header && row.len() == doc.header.len() {
                    return Err(invalid(
                        "csv_width",
                        "use the header field count for every record",
                        at,
                    ));
                }
                budget.unit()?;
                let f = field(source, &mut at, &mut budget)?;
                budget.push(&mut row, f)?;
                if bytes.get(at) != Some(&b',') {
                    break;
                }
                at += 1;
            }
            if header {
                let mut names = BTreeSet::new();
                for (column, f) in row.iter().enumerate() {
                    if f.text.is_empty() {
                        return Err(Error::invalid(
                            "csv_empty_name",
                            format!("empty header at column {}; supply a name", column + 1),
                        )
                        .at(f.span.start));
                    }
                    budget.charge(128)?;
                    if !names.insert(f.text.as_ref()) {
                        return Err(invalid(
                            "csv_duplicate_name",
                            "use distinct column names",
                            f.span.start,
                        ));
                    }
                }
                doc.header = row;
            } else {
                if row.len() != doc.header.len() {
                    return Err(invalid(
                        "csv_width",
                        "use the header field count for every record",
                        at,
                    ));
                }
                budget.push(&mut doc.rows, row)?;
            }
            if bytes.get(at) == Some(&b'\r') {
                if bytes.get(at + 1) != Some(&b'\n') {
                    return Err(invalid(
                        "csv_line_end",
                        "use LF or CRLF between records",
                        at,
                    ));
                }
                at += 1;
            }
            at += usize::from(at < bytes.len());
        }
        Ok(doc)
    }
}
impl Document<'_> {
    /// Borrow the decoded header names and data rows in document order.
    pub(crate) fn rows_with_header(&self) -> Result<(Vec<&str>, Vec<Vec<&str>>)> {
        let table = self.whole()?;
        let header = table.header.iter().map(|f| f.text.as_ref()).collect();
        let rows = table
            .rows
            .iter()
            .map(|row| row.iter().map(|f| f.text.as_ref()).collect())
            .collect();
        Ok((header, rows))
    }

    /// Borrow the header and decoded cells; all spans remain in the supplied CSV.
    #[cfg(feature = "requirements")]
    pub(crate) fn table(&self) -> Result<json::Node<'_>> {
        use crate::json::{Kind, Member, Node};
        let source = std::str::from_utf8(self.source)
            .map_err(|error| Error::invalid("utf8", error.to_string()).at(error.valid_up_to()))?;
        let table = self.whole()?;
        if table.rows.is_empty() {
            return Err(unsupported(
                "csv_header_only",
                "supply a data record to carry the column names",
                0,
            ));
        }
        let rows = table
            .rows
            .iter()
            .map(|row| {
                let span =
                    row.first().map_or(0, |f| f.span.start)..row.last().map_or(0, |f| f.span.end);
                let members = table
                    .header
                    .iter()
                    .zip(row)
                    .map(|(header, f)| Member {
                        key: Cow::Borrowed(&header.text),
                        key_span: header.span.clone(),
                        value: Node::table_node(
                            source,
                            Kind::String(Cow::Borrowed(&f.text)),
                            f.span.clone(),
                        ),
                    })
                    .collect();
                Node::table_node(source, Kind::Object(members), span)
            })
            .collect();
        Ok(Node::table_node(source, Kind::Array(rows), 0..source.len()))
    }
    /// Write normalized CSV text with the selected terminal LF policy: [`convert_stream`] to CSV over the
    /// table's bytes.
    ///
    /// # Errors
    /// Returns an error if cancelled or if the output exceeds the bound.
    pub fn serialize(
        &self,
        final_lf: bool,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        jsonl::collect(
            Profile::Csv,
            Profile::Csv,
            self.source,
            final_lf,
            limits,
            cancel,
        )
    }
    /// Write one JSON object per data row, as separate lines or as an array: [`convert_stream`] to JSON Lines
    /// or JSON over the table's bytes. The repeated member names are first charged to the memory budget as a
    /// whole, as the output this returns is held whole; [`convert_stream`] to a sink holds none of it.
    ///
    /// # Errors
    /// Refuses a header without rows. Cancellation and output limits also stop the writer.
    pub fn to_json(
        &self,
        lines: bool,
        final_lf: bool,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        if self.rows == 0 {
            return Err(unsupported(
                "csv_header_only",
                "supply a data record to carry the column names",
                0,
            ));
        }
        // The output this returns is held whole, and it repeats every name in every record: those are charged
        // before it is written. A control byte can occupy six bytes in a JSON member name.
        charge_names(
            &mut Budget::new(limits, cancel, self.source.len() as u64)?,
            self.names.saturating_mul(6),
            self.rows,
        )?;
        let target = if lines { Profile::Jsonl } else { Profile::Json };
        jsonl::collect(Profile::Csv, target, self.source, final_lf, limits, cancel)
    }
}
pub(crate) fn encode_table<H: AsRef<str>, C: AsRef<str>>(
    header: &[H],
    rows: &[Vec<C>],
    final_lf: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if header.is_empty() {
        return Err(invalid("csv_header", "supply a header record", 0));
    }
    if header.len() > MAX_FIELDS {
        return Err(source::exceeded(
            "fields_per_record",
            "CSV exceeds 4096 fields per record",
            header.len() as u64,
            MAX_FIELDS as u64,
            regen_core::Quantity::Fields,
        ));
    }
    let mut budget = Budget::new(limits, cancel, 0)?;
    let mut seen = BTreeSet::new();
    for (col, name) in header.iter().enumerate() {
        let text = name.as_ref();
        if text.is_empty() {
            return Err(Error::invalid(
                "csv_empty_name",
                format!("empty header at column {}; supply a name", col + 1),
            ));
        }
        stream::csv_text(text, 0)?;
        budget.charge(128)?;
        if !seen.insert(text) {
            return Err(invalid(
                "csv_duplicate_name",
                "use distinct column names",
                0,
            ));
        }
    }
    let maximum = limits.output_bytes;
    let mut out = Vec::new();
    for (col, name) in header.iter().enumerate() {
        stream::write_field(&mut out, name.as_ref(), col, maximum)?;
    }
    for row in rows {
        check_cancel(cancel)?;
        if row.len() != header.len() {
            return Err(invalid(
                "csv_width",
                "use the header field count for every record",
                0,
            ));
        }
        source::append(&mut out, b"\n", maximum)?;
        for (col, cell) in row.iter().enumerate() {
            let text = cell.as_ref();
            stream::csv_text(text, 0)?;
            stream::write_field(&mut out, text, col, maximum)?;
        }
    }
    if final_lf {
        source::append(&mut out, b"\n", maximum)?;
    }
    budget.charge_named(out.capacity(), "CSV encoded table output")?;
    Ok(out)
}

pub(super) fn equal(
    left: &[u8],
    right: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    // Each table is read whole first, so a malformed one is refused whichever differs first.
    Document::parse(left, limits, cancel)?;
    Document::parse(right, limits, cancel)?;
    let mut a = Reader::new(left, limits, cancel)?;
    let mut b = Reader::new(right, limits, cancel)?;
    if !a.header().iter().eq(b.header().iter()) {
        return Ok(false);
    }
    loop {
        check_cancel(cancel)?;
        // Both tables are well-formed: a record of one is compared with the other's at the same ordinal.
        let x: Option<Vec<String>> = a
            .next_record()?
            .map(|f| f.iter().map(str::to_owned).collect());
        let y = b.next_record()?;
        match (x, y) {
            (None, None) => return Ok(true),
            (Some(x), Some(y)) if x.iter().map(String::as_str).eq(y.iter()) => (),
            _ => return Ok(false),
        }
    }
}
impl Document<'_> {
    pub(crate) fn inventory<'d, F, B>(
        &'d self,
        inventory: &mut source::Inventory<'_, F>,
        bindings: &mut B,
        parent: Option<usize>,
    ) -> Result<()>
    where
        F: FnMut(&regen_core::contracts::UnitRef<'_>) -> Result<()>,
        B: crate::semantic::Binder<'d>,
    {
        use crate::semantic::{Native, Step};
        use regen_core::contracts::Universe;
        let table = self.whole()?;
        // Two hashes; two pointer-escaped addresses and their displayed labels (up to 2x each);
        // the name occurrence also displays the original, possibly quoted, source span.
        let per_record = table.header.iter().fold(0usize, |sum, f| {
            sum.saturating_add(f.text.len().saturating_mul(10))
                .saturating_add(f.span.len())
        });
        charge_names(&mut inventory.budget, per_record, table.rows.len())?;
        let mut bind = |span, role: &'static str, native, parent, step| {
            let mut id = 0;
            inventory.emit_bound(Universe::TypedValues, Some(span), &["csv", role], |unit| {
                id = bindings.bind(unit, native, parent, step)?;
                Ok(())
            })?;
            Ok::<usize, Error>(id)
        };
        let stream = bind(
            0..self.source.len(),
            "table",
            Native::Stream,
            parent,
            Step::Stream,
        )?;
        // A header-only table has names but no values. With rows each column occurrence is bound to the actual header field.
        if table.rows.is_empty() {
            for (column, f) in table.header.iter().enumerate() {
                bind(
                    f.span.clone(),
                    "name",
                    Native::Key(&f.text),
                    Some(stream),
                    Step::Ordinal(column as u64),
                )?;
            }
        }
        for (ordinal, row) in table.rows.iter().enumerate() {
            let (Some(first), Some(last)) = (row.first(), row.last()) else {
                return Err(Error::invalid("csv_width", "a record needs a field"));
            };
            let record = bind(
                first.span.start..last.span.end,
                "record",
                Native::CsvRecord,
                Some(stream),
                Step::Record(ordinal as u64),
            )?;
            for (name, f) in table.header.iter().zip(row) {
                bind(
                    name.span.clone(),
                    "name",
                    Native::Key(&name.text),
                    Some(record),
                    Step::Key(&name.text),
                )?;
                bind(
                    f.span.clone(),
                    "field",
                    Native::CsvField(&f.text),
                    Some(record),
                    Step::Value(&name.text),
                )?;
            }
        }
        // Keep the typed occurrences stable. Syntax follows the fields in physical order.
        let mut syntax = |role, span| inventory.emit(Universe::Syntax, Some(span), &["csv", role]);
        if self.source.starts_with(b"\xef\xbb\xbf") {
            syntax("bom", 0..3)?;
        }
        for row in std::iter::once(&table.header).chain(&table.rows) {
            for field in row {
                let span = &field.span;
                if self.source.get(span.start) == Some(&b'"') {
                    for (i, _) in self
                        .source
                        .get(span.clone())
                        .ok_or_else(|| Error::invalid("csv_span", "field outside source"))?
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| **b == b'"')
                    {
                        syntax("quote", span.start + i..span.start + i + 1)?;
                    }
                }
                let end = span.end;
                match self.source.get(end) {
                    Some(b',') => syntax("delimiter", end..end + 1)?,
                    Some(b'\r') => syntax("record-end", end..end + 2)?,
                    Some(b'\n') => syntax("record-end", end..end + 1)?,
                    _ => (),
                }
            }
        }
        let end = self.source.len();
        if self.source.ends_with(b"\n") {
            syntax("terminal-lf", end - 1..end)
        } else {
            syntax("no-terminal-lf", end..end)
        }
    }
}
/// Write a rectangular stream of ordered JSON objects as a CSV table: [`jsonl::convert_stream`] to CSV. On the
/// evidence path the stream is first read whole and the repeated member names are charged to the memory budget
/// as a whole, as that path holds its output.
///
/// # Errors
/// Refuses malformed JSON Lines, incompatible column names or values, cancellation or a limit.
pub fn from_jsonl(
    bytes: &[u8],
    final_lf: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if !jsonl::streams(limits) {
        let doc = jsonl::Document::parse_with_cancel(bytes, limits, cancel)?;
        let first = doc.records().first().ok_or_else(|| {
            unsupported("csv_no_records", "supply an object to define the header", 0)
        })?;
        let header = stream::header_of(&first.document, first.span.start)?;
        // Every object is checked against the first object's ordered member names.
        let per_record = header.iter().map(|m| m.key.len()).sum();
        charge_names(
            &mut Budget::new(limits, cancel, bytes.len() as u64)?,
            per_record,
            doc.records().len(),
        )?;
    }
    jsonl::collect(
        Profile::Jsonl,
        Profile::Csv,
        bytes,
        final_lf,
        limits,
        cancel,
    )
}

/// Write a uniform JSON array of flat string-valued objects as a CSV table.
///
/// # Errors
/// Refuses malformed JSON, a non-array root, an empty array, non-object elements, incompatible column
/// names or non-string values, cancellation or an exceeded limit.
pub fn from_json(
    bytes: &[u8],
    final_lf: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let doc = json::Document::parse_with_cancel(bytes, limits, cancel)?;
    let mut budget = Budget::new(
        limits,
        cancel,
        (bytes.len() as u64).saturating_add(doc.storage_bytes()),
    )?;
    let root = doc.root();
    let json::Kind::Array(items) = &root.kind else {
        return Err(unsupported(
            "csv_array",
            "use a JSON array of objects",
            root.span.start,
        ));
    };
    let Some(first) = items.first() else {
        return Err(unsupported(
            "csv_no_records",
            "supply an object to define the header",
            root.span.start,
        ));
    };
    let json::Kind::Object(header) = &first.kind else {
        return Err(unsupported(
            "csv_object",
            "use an object for every record",
            first.span.start,
        ));
    };
    if header.is_empty() {
        return Err(unsupported(
            "csv_no_columns",
            "supply at least one named string member",
            first.span.start,
        ));
    }
    if header.len() > MAX_FIELDS {
        return Err(source::Refusal {
            limit: "fields_per_record",
            what: "CSV exceeds 4096 fields per record",
            observed: header.len() as u64,
            allowed: source::MAX_FIELDS_PER_RECORD,
            quantity: regen_core::Quantity::Fields,
            exact: true,
        }
        .record()
        .at(first.span.start));
    }
    let per_record: usize = header.iter().map(|m| m.key.len()).sum();
    charge_names(&mut budget, per_record, items.len())?;
    let maximum = limits
        .output_bytes
        .min(limits.memory_bytes.saturating_sub(budget.charged()));
    let mut out = Vec::new();
    for (col, member) in header.iter().enumerate() {
        if member.key.is_empty() {
            return Err(unsupported(
                "csv_empty_name",
                "name every column",
                member.key_span.start,
            ));
        }
        stream::csv_text(&member.key, member.key_span.start)?;
        stream::write_field(&mut out, &member.key, col, maximum)?;
    }
    for item in items {
        check_cancel(cancel)?;
        let json::Kind::Object(members) = &item.kind else {
            return Err(unsupported(
                "csv_object",
                "use an object for every record",
                item.span.start,
            ));
        };
        source::append(&mut out, b"\n", maximum)?;
        for (col, m) in members.iter().enumerate() {
            if header.get(col).is_none_or(|h| h.key != m.key) {
                return Err(unsupported(
                    "csv_columns",
                    "use the first object's member names in order",
                    m.key_span.start,
                ));
            }
            let json::Kind::String(text) = &m.value.kind else {
                return Err(unsupported(
                    "csv_string",
                    "use a string value in every column",
                    m.value.span.start,
                ));
            };
            stream::csv_text(text, m.value.span.start)?;
            stream::write_field(&mut out, text, col, maximum)?;
        }
        if members.len() < header.len() {
            return Err(unsupported(
                "csv_columns",
                "include every member of the first object",
                item.span.end.saturating_sub(1),
            ));
        }
    }
    if final_lf {
        source::append(&mut out, b"\n", maximum)?;
    }
    budget.charge_named(out.capacity(), "retained row output")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CSV_CONVERSIONS;

    #[test]
    fn name_admission_is_atomic_and_inclusive()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let limits = Limits::bounded();
        for role_bytes in [1, 6, 11] {
            let mut budget = Budget::new(&limits, &regen_core::NeverCancel, 0)?;
            let error = charge_names(&mut budget, MAX_FIELD_BYTES * role_bytes, 50_000)
                .err()
                .ok_or("long names admitted")?;
            assert_eq!(error.code, "limit_exceeded");
            assert!(error.message.contains("memory_bytes"));
            // A refused reservation consumed zero repeated-name bytes. The short names fit,
            // and the exact remainder is available; one further byte is not.
            charge_names(&mut budget, role_bytes, 50_000)?;
            let full = usize::try_from(limits.memory_bytes)?;
            budget.charge(full - role_bytes * 50_000)?;
            assert_eq!(
                budget
                    .charge(1)
                    .err()
                    .ok_or("over-budget charge admitted")?
                    .code,
                "limit_exceeded"
            );
        }
        Ok(())
    }

    #[test]
    fn named_inverse_preserves_a_leading_bom_in_the_first_member_name() -> Result<()> {
        let bytes = br#"{"\uFEFFid":"007"}"#;
        let limits = Limits::bounded();
        let out = from_jsonl(bytes, true, &limits, &regen_core::NeverCancel)?;
        assert_eq!(out, "\"\u{feff}id\"\n007\n".as_bytes());
        assert!(CSV_CONVERSIONS.contains(&("jsonl-to-csv-checked", Profile::Jsonl, Profile::Csv)));
        Ok(())
    }
}
