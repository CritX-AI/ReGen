// SPDX-License-Identifier: Apache-2.0
//! Byte grammar shared by the table readers and writer. The caller owns
//! the UTF-8 check, storage budget, name set and diagnostic offsets.
use super::{MAX_FIELD_BYTES, MAX_FIELDS, ends_field};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Name {
    Empty,
    Duplicate,
    New,
}

pub(crate) fn header_name<E>(
    empty: bool,
    insert: impl FnOnce() -> Result<bool, E>,
) -> Result<Name, E> {
    Ok(if empty {
        Name::Empty
    } else if insert()? {
        Name::New
    } else {
        Name::Duplicate
    })
}

pub(crate) fn rectangular(width: usize, fields: usize) -> bool {
    width != 0 && width <= MAX_FIELDS && fields == width
}

pub(crate) fn field_fits(decoded: usize) -> bool {
    decoded <= MAX_FIELD_BYTES
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    Nul,
    TooLong,
    Quote,
    Unterminated,
    Cancelled,
}

/// Locate the raw content. A pair of quotes consumes one decoded byte.
/// Leave the closing quote (if any) and the separator to the record reader.
pub(crate) fn scan(
    bytes: &[u8],
    at: &mut usize,
    delimiter: u8,
    quoted: bool,
    mut cancelled: impl FnMut() -> bool,
) -> Result<bool, Fault> {
    let mut escaped = false;
    let mut size = 0usize;
    loop {
        if size.is_multiple_of(4096) && cancelled() {
            return Err(Fault::Cancelled);
        }
        match bytes.get(*at) {
            Some(0) => return Err(Fault::Nul),
            Some(b'"') if !quoted => return Err(Fault::Quote),
            Some(b'"') if bytes.get(*at + 1) == Some(&b'"') => {
                escaped = true;
                *at += 1;
            }
            None if quoted => return Err(Fault::Unterminated),
            None | Some(b'"') => return Ok(escaped),
            Some(&b) if !quoted && ends_field(Some(b), delimiter) => return Ok(escaped),
            _ => (),
        }
        size += 1;
        if !field_fits(size) {
            return Err(Fault::TooLong);
        }
        *at += 1;
    }
}

#[cfg(any(feature = "csv", kani))]
pub(crate) fn needs_quotes(text: &[u8], delimiter: u8) -> bool {
    text.is_empty()
        || text.starts_with(b"\xef\xbb\xbf")
        || text
            .iter()
            .any(|&b| b == delimiter || matches!(b, b'"' | b'\r' | b'\n'))
}

#[cfg(any(feature = "csv", kani))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Cell<'a>(&'a [u8]);

#[cfg(any(feature = "csv", kani))]
pub(crate) fn validate(text: &[u8]) -> Result<Cell<'_>, Fault> {
    if text.contains(&0) {
        Err(Fault::Nul)
    } else if !field_fits(text.len()) {
        Err(Fault::TooLong)
    } else {
        Ok(Cell(text))
    }
}

/// Emit an admitted field. A delimiter or line break always requires a
/// quoted field. Empty fields must survive even without a terminal LF.
#[cfg(any(feature = "csv", kani))]
pub(crate) fn emit<E>(
    Cell(text): Cell<'_>,
    column: usize,
    delimiter: u8,
    mut put: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<(), E> {
    if column != 0 {
        put(&[delimiter])?;
    }
    if !needs_quotes(text, delimiter) {
        return put(text);
    }
    put(b"\"")?;
    for (i, part) in text.split(|&byte| byte == b'"').enumerate() {
        if i != 0 {
            put(b"\"\"")?;
        }
        put(part)?;
    }
    put(b"\"")
}

#[cfg(kani)]
mod proofs;
