// SPDX-License-Identifier: Apache-2.0
//! Located CSV and TSV records shared by the table reader and the telemetry report mapper.
pub(crate) mod grammar;
use crate::source::{self, Budget};
use grammar::{Fault, Name};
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
    let escaped = grammar::scan(bytes, at, delimiter, quoted, || {
        budget.cancel.is_cancelled()
    })
    .map_err(|why| match why {
        Fault::Nul => invalid("csv_nul", "remove the NUL byte", *at),
        Fault::Quote => invalid(
            "csv_quote",
            "quote the whole field and double its quotes",
            *at,
        ),
        Fault::Unterminated => invalid("csv_unterminated", "close the quoted field", start),
        Fault::Cancelled => Error::new(
            regen_core::contracts::Disposition::Cancelled,
            "cancelled",
            "format operation cancelled",
        ),
        Fault::TooLong => source::exceeded(
            "field_bytes",
            "CSV field exceeds 1048576 decoded UTF-8 bytes",
            MAX_FIELD_BYTES as u64 + 1,
            MAX_FIELD_BYTES as u64,
            regen_core::Quantity::Bytes,
        )
        .at(*at),
    })?;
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

pub(crate) fn check_name(
    empty: bool,
    column: usize,
    offset: usize,
    insert: impl FnOnce() -> Result<bool>,
) -> Result<()> {
    match grammar::header_name(empty, insert)? {
        Name::New => Ok(()),
        Name::Empty => Err(Error::invalid(
            "csv_empty_name",
            format!("empty header at column {}; supply a name", column + 1),
        )
        .at(offset)),
        Name::Duplicate => Err(invalid(
            "csv_duplicate_name",
            "use distinct column names",
            offset,
        )),
    }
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
        if !grammar::rectangular(expected, row.len()) {
            return Err(invalid(
                "csv_width",
                "use the header field count for every record",
                at,
            ));
        }
    } else {
        let mut names = BTreeSet::new();
        for (column, f) in row.iter().enumerate() {
            check_name(f.text.is_empty(), column, f.span.start, || {
                budget.charge(128)?;
                Ok(names.insert(f.text.as_ref()))
            })?;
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
