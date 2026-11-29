// SPDX-License-Identifier: Apache-2.0
//! UTF-8 comma-separated text, with a required unique header. Spans include field quotes.
use crate::{
    json, jsonl,
    source::{self, Budget, append, check_cancel, unsupported},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::{borrow::Cow, collections::BTreeSet, ops::Range};

pub(crate) mod tables;

pub const MAX_FIELDS: usize = 4096;
pub const MAX_FIELD_BYTES: usize = 1 << 20;
pub const MAX_RECORDS: usize = 100_000;

#[derive(Debug)]
struct Field<'a> {
    text: Cow<'a, str>,
    span: Range<usize>,
}
#[derive(Debug)]
pub struct Document<'a> {
    header: Vec<Field<'a>>,
    rows: Vec<Vec<Field<'a>>>,
    source: &'a [u8],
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
            return Err(Error::limit("CSV field exceeds 1048576 decoded UTF-8 bytes").at(*at));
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
    /// Read the header and data records, retaining the original byte span of each field.
    ///
    /// # Errors
    /// Returns a located grammar error for malformed input, or a cancellation or limit error.
    pub fn parse(bytes: &'a [u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        let source = source::admit(bytes, limits, 1, cancel)?;
        let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
        let mut at = if source.starts_with('\u{feff}') { 3 } else { 0 };
        if at == bytes.len() {
            return Err(invalid("csv_header", "supply a header record", at));
        }
        let mut doc = Self {
            header: Vec::new(),
            rows: Vec::new(),
            source: bytes,
        };
        while at < bytes.len() {
            if doc.rows.len() == MAX_RECORDS {
                return Err(Error::limit("CSV exceeds 100000 data records").at(at));
            }
            let header = doc.header.is_empty();
            let mut row = Vec::new();
            loop {
                if row.len() == MAX_FIELDS {
                    return Err(Error::limit("CSV exceeds 4096 fields per record").at(at));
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
                for f in &row {
                    if f.text.is_empty() {
                        return Err(invalid("csv_empty_name", "name every column", f.span.start));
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
    /// Write normalized CSV text with the selected terminal LF policy.
    ///
    /// # Errors
    /// Returns an error if cancelled or if the output exceeds the bound.
    pub fn serialize(
        &self,
        final_lf: bool,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for (index, row) in std::iter::once(&self.header).chain(&self.rows).enumerate() {
            if index != 0 {
                append(&mut out, b"\n", limits.output_bytes)?;
            }
            for (column, field) in row.iter().enumerate() {
                check_cancel(cancel)?;
                write_field(&mut out, &field.text, column, limits.output_bytes)?;
            }
        }
        if final_lf {
            append(&mut out, b"\n", limits.output_bytes)?;
        }
        Ok(out)
    }
    /// Write one JSON object per data row, as separate lines or as an array.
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
        if self.rows.is_empty() {
            return Err(unsupported(
                "csv_header_only",
                "supply a data record to carry the column names",
                0,
            ));
        }
        // A control byte can occupy six bytes in a JSON member name.
        let per_record = self
            .header
            .iter()
            .map(|f| f.text.len())
            .sum::<usize>()
            .saturating_mul(6);
        charge_names(
            &mut Budget::new(limits, cancel, self.source.len() as u64)?,
            per_record,
            self.rows.len(),
        )?;
        let mut out = Vec::new();
        let max = limits.output_bytes;
        if !lines {
            append(&mut out, b"[", max)?;
        }
        for (i, row) in self.rows.iter().enumerate() {
            if i != 0 {
                append(&mut out, if lines { b"\n" } else { b"," }, max)?;
            }
            append(&mut out, b"{", max)?;
            for (j, (name, f)) in self.header.iter().zip(row).enumerate() {
                check_cancel(cancel)?;
                if j != 0 {
                    append(&mut out, b",", max)?;
                }
                json::write_string(&mut out, &name.text, max)?;
                append(&mut out, b":", max)?;
                json::write_string(&mut out, &f.text, max)?;
            }
            append(&mut out, b"}", max)?;
        }
        if !lines {
            append(&mut out, b"]", max)?;
        }
        if final_lf {
            append(&mut out, b"\n", max)?;
        }
        Ok(out)
    }
}
pub(super) fn equal(
    left: &[u8],
    right: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    let a = Document::parse(left, limits, cancel)?;
    let b = Document::parse(right, limits, cancel)?;
    if a.rows.len() != b.rows.len() || a.header.len() != b.header.len() {
        return Ok(false);
    }
    for (x, y) in std::iter::once(&a.header)
        .chain(&a.rows)
        .flatten()
        .zip(std::iter::once(&b.header).chain(&b.rows).flatten())
    {
        check_cancel(cancel)?;
        if x.text != y.text {
            return Ok(false);
        }
    }
    Ok(true)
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
        // Two hashes; two pointer-escaped addresses and their displayed labels (up to 2x each);
        // the name occurrence also displays the original, possibly quoted, source span.
        let per_record = self.header.iter().fold(0usize, |sum, f| {
            sum.saturating_add(f.text.len().saturating_mul(10))
                .saturating_add(f.span.len())
        });
        charge_names(&mut inventory.budget, per_record, self.rows.len())?;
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
        if self.rows.is_empty() {
            for (column, f) in self.header.iter().enumerate() {
                bind(
                    f.span.clone(),
                    "name",
                    Native::Key(&f.text),
                    Some(stream),
                    Step::Ordinal(column as u64),
                )?;
            }
        }
        for (ordinal, row) in self.rows.iter().enumerate() {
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
            for (name, f) in self.header.iter().zip(row) {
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
        for row in std::iter::once(&self.header).chain(&self.rows) {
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
fn write_field(out: &mut Vec<u8>, text: &str, column: usize, max: u64) -> Result<()> {
    if column != 0 {
        append(out, b",", max)?;
    }
    if !text.is_empty() && !text.starts_with('\u{feff}') && !text.contains([',', '"', '\r', '\n']) {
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
fn csv_text(text: &str, pos: usize) -> Result<()> {
    if text.contains('\0') {
        return Err(unsupported(
            "csv_nul",
            "remove the NUL from the string",
            pos,
        ));
    }
    if text.len() > MAX_FIELD_BYTES {
        return Err(Error::limit("CSV field exceeds 1048576 decoded UTF-8 bytes").at(pos));
    }
    Ok(())
}
/// Write a rectangular stream of ordered JSON objects as a CSV table.
///
/// # Errors
/// Refuses malformed JSON Lines, incompatible column names or values, cancellation or a limit.
pub fn from_jsonl(
    bytes: &[u8],
    final_lf: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let doc = jsonl::Document::parse_with_cancel(bytes, limits, cancel)?;
    let mut records = doc.records().iter();
    let first = records
        .next()
        .ok_or_else(|| unsupported("csv_no_records", "supply an object to define the header", 0))?;
    let object = |r: &jsonl::Record<'_>| {
        unsupported(
            "csv_object",
            "use an object for every record",
            r.span.start + r.document.root().span.start,
        )
    };
    let json::Kind::Object(header) = &first.document.root().kind else {
        return Err(object(first));
    };
    if header.is_empty() {
        return Err(unsupported(
            "csv_no_columns",
            "supply at least one named string member",
            first.document.root().span.start,
        ));
    }
    if header.len() > MAX_FIELDS {
        return Err(Error::limit("CSV exceeds 4096 fields per record").at(first
            .document
            .root()
            .span
            .start));
    }
    // Every object is checked against the first object's ordered member names.
    let per_record = header.iter().map(|m| m.key.len()).sum();
    charge_names(
        &mut Budget::new(limits, cancel, bytes.len() as u64)?,
        per_record,
        doc.records().len(),
    )?;
    let mut out = Vec::new();
    let max = limits.output_bytes;
    for (col, member) in header.iter().enumerate() {
        check_cancel(cancel)?;
        if member.key.is_empty() {
            return Err(unsupported(
                "csv_empty_name",
                "name every column",
                member.key_span.start,
            ));
        }
        csv_text(&member.key, member.key_span.start)?;
        write_field(&mut out, &member.key, col, max)?;
    }
    for (i, r) in std::iter::once(first).chain(records).enumerate() {
        if i == MAX_RECORDS {
            return Err(Error::limit("CSV exceeds 100000 data records").at(r.span.start));
        }
        let json::Kind::Object(members) = &r.document.root().kind else {
            return Err(object(r));
        };
        append(&mut out, b"\n", max)?;
        for (col, m) in members.iter().enumerate() {
            check_cancel(cancel)?;
            if header.get(col).is_none_or(|h| h.key != m.key) {
                return Err(unsupported(
                    "csv_columns",
                    "use the first object's member names in order",
                    r.span.start + m.key_span.start,
                ));
            }
            let pos = r.span.start + m.value.span.start;
            let json::Kind::String(text) = &m.value.kind else {
                return Err(unsupported(
                    "csv_string",
                    "use a string value in every column",
                    pos,
                ));
            };
            csv_text(text, pos)?;
            write_field(&mut out, text, col, max)?;
        }
        if members.len() < header.len() {
            return Err(unsupported(
                "csv_columns",
                "include every member of the first object",
                r.span.start + r.document.root().span.end - 1,
            ));
        }
    }
    if final_lf {
        append(&mut out, b"\n", max)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CSV_CONVERSIONS, Profile};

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
