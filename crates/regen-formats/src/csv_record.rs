// SPDX-License-Identifier: Apache-2.0
//! Located CSV and TSV records shared by the table reader and the telemetry report mapper.
use crate::source::{self, Budget, check_cancel};
use regen_core::{Error, Result};
use std::{borrow::Cow, collections::BTreeSet, ops::Range};

/// The fields one record may have: the named limit `fields_per_record` ([`source::MAX_FIELDS_PER_RECORD`]).
pub const MAX_FIELDS: usize = 4096;
pub const MAX_FIELD_BYTES: usize = 1 << 20;

#[derive(Debug)]
pub(crate) struct Field<'a> {
    pub(crate) text: Cow<'a, str>,
    pub(crate) span: Range<usize>,
}

pub(crate) fn invalid(code: &'static str, message: &str, at: usize) -> Error {
    Error::invalid(code, message).at(at)
}
pub(crate) fn ends_field(next: Option<u8>, delimiter: u8) -> bool {
    matches!(next, None | Some(b'\r' | b'\n')) || next == Some(delimiter)
}

fn field<'a>(
    source: &'a str,
    delimiter: u8,
    at: &mut usize,
    budget: &mut Budget<'_>,
) -> Result<Field<'a>> {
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
            Some(&b) if !quoted && ends_field(Some(b), delimiter) => break,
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
    if quoted && !ends_field(bytes.get(*at).copied(), delimiter) {
        return Err(if bytes.get(*at) == Some(&0) {
            invalid("csv_nul", "remove the NUL byte", *at)
        } else {
            invalid(
                "csv_after_quote",
                "follow the closing quote with the delimiter or record end",
                *at,
            )
        });
    }
    Ok(Field {
        text,
        span: start..*at,
    })
}

/// Read one record, including its terminator. A missing width selects the header.
pub(crate) fn read<'a>(
    source: &'a str,
    delimiter: u8,
    offset: &mut usize,
    width: Option<usize>,
    budget: &mut Budget<'_>,
) -> Result<Vec<Field<'a>>> {
    let bytes = source.as_bytes();
    let mut at = *offset;
    if at == bytes.len() {
        return Err(invalid("csv_header", "supply a header record", at));
    }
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
        if width == Some(row.len()) {
            return Err(invalid(
                "csv_width",
                "use the header field count for every record",
                at,
            ));
        }
        budget.unit()?;
        let f = field(source, delimiter, &mut at, budget)?;
        budget.push(&mut row, f)?;
        if bytes.get(at) != Some(&delimiter) {
            break;
        }
        at += 1;
    }

    if let Some(expected) = width {
        if row.len() != expected {
            return Err(invalid(
                "csv_width",
                "use the header field count for every record",
                at,
            ));
        }
    } else {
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

    *offset = at;
    Ok(row)
}
