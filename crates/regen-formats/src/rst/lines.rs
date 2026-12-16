// SPDX-License-Identifier: Apache-2.0
//! Lines as Docutils reads them: tabs expanded to 8-column stops, form feed and vertical tab read as a
//! space, trailing white space dropped (Docutils 0.23 `statemachine.string2lines`, called by the RST parser
//! with `tab_width=8, convert_whitespace=True`). Every column keeps the byte it came from.
//!
//! Python's `str.splitlines` also ends a line at a lone carriage return, at U+001C to U+001E, U+0085,
//! U+2028 and U+2029. A file that holds one of these, or a NUL (which Docutils uses to mark an escape), is
//! refused: the profile reads LF and CRLF line ends.
use crate::source::Budget;
use regen_core::{Error, Result};

pub(crate) fn unsupported(message: impl Into<String>, offset: usize) -> Error {
    Error::invalid("rst_syntax_unsupported", message).at(offset)
}

/// The white space of Python's `str.isspace` beyond ASCII space and line feed, which Docutils' patterns
/// (`\s`) and `str.strip` read as white space.
pub(crate) fn unicode_space(c: char) -> bool {
    matches!(
        c,
        '\x1f' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}
pub(crate) fn space(c: char) -> bool {
    c == ' ' || c == '\n' || unicode_space(c)
}

pub(crate) struct Line {
    /// The line with tabs expanded and trailing white space dropped.
    pub text: String,
    /// The byte of the artifact where the line starts.
    pub start: usize,
    /// For a line with a tab: the byte, relative to `start`, of each byte of `text` and of its end.
    map: Option<Box<[u32]>>,
}
impl Line {
    /// The byte of the artifact at a column (a byte index into `text`; a column past the end is the end).
    pub fn at(&self, column: usize) -> usize {
        let column = column.min(self.text.len());
        match &self.map {
            Some(map) => self.start + map[column] as usize,
            None => self.start + column,
        }
    }
}

/// Admit the new buffer while the old one may still be live during growth.
pub(crate) fn push<T>(
    budget: &mut Budget<'_>,
    values: &mut Vec<T>,
    value: T,
    what: &'static str,
) -> Result<()> {
    let old = values.capacity();
    if values.len() == old {
        let wanted = old.saturating_mul(2).max(4);
        budget.charge_named(wanted.saturating_mul(size_of::<T>()), what)?;
        values
            .try_reserve_exact(wanted - old)
            .map_err(|error| Error::limit(format!("{what}: {error}")))?;
        budget.release(old * size_of::<T>());
    }
    values.push(value);
    Ok(())
}

pub(crate) fn drop_vec<T>(budget: &mut Budget<'_>, values: Vec<T>) {
    let bytes = values.capacity() * size_of::<T>();
    drop(values);
    budget.release(bytes);
}

pub(crate) fn drop_string(budget: &mut Budget<'_>, text: String) {
    let bytes = text.capacity();
    drop(text);
    budget.release(bytes);
}
fn expanded_bytes(raw: &str) -> usize {
    let (mut length, mut column) = (0, 0);
    for c in raw.chars() {
        let width = if c == '\t' { 8 - column % 8 } else { 1 };
        length += if c == '\t' { width } else { c.len_utf8() };
        column += width;
    }
    length
}
/// Split a document into lines. `base` is the byte where `source` starts in the artifact (after a byte order mark).
/// Each line is charged to `budget` before it is kept.
pub(crate) fn split(source: &str, base: usize, budget: &mut Budget<'_>) -> Result<Vec<Line>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let bytes = source.as_bytes();
    while start < source.len() {
        let end = bytes[start..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(source.len(), |at| start + at);
        let raw = &source[start..if end > start && bytes[end - 1] == b'\r' {
            end - 1
        } else {
            end
        }];
        budget.scalar(raw.len(), "reStructuredText line")?;
        let raw =
            raw.trim_end_matches(|c| matches!(c, ' ' | '\t' | '\x0b' | '\x0c') || unicode_space(c));
        let tabs = raw.as_bytes().contains(&b'\t');
        let expanded = if tabs { expanded_bytes(raw) } else { raw.len() };
        let offsets = if tabs {
            (expanded + 1).saturating_mul(size_of::<u32>())
        } else {
            0
        };
        budget.charge_named(
            expanded.saturating_add(offsets),
            "reStructuredText line storage",
        )?;
        let (mut text, mut map, mut column) = (
            String::with_capacity(expanded),
            tabs.then(|| Vec::with_capacity(expanded + 1)),
            0usize,
        );
        for (at, c) in raw.char_indices() {
            match c {
                '\t' => {
                    let width = 8 - column % 8;
                    if let Some(map) = &mut map {
                        map.extend(std::iter::repeat_n(at as u32, width));
                    }
                    text.extend(std::iter::repeat_n(' ', width));
                    column += width;
                    continue;
                }
                '\x0b' | '\x0c' => text.push(' '),
                '\0' | '\r' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                    return Err(unsupported(
                        format!(
                            "the character U+{:04X} ends a line for Docutils or is its escape mark; the profile reads LF and CRLF line ends",
                            c as u32
                        ),
                        base + start + at,
                    ));
                }
                c => text.push(c),
            }
            if let Some(map) = &mut map {
                for byte in 0..c.len_utf8() {
                    map.push((at + byte) as u32);
                }
            }
            column += 1;
        }
        if let Some(c) = text.chars().next().filter(|c| unicode_space(*c)) {
            // Python counts it as indentation (`str.lstrip`); the profile measures indentation in spaces and does not guess.
            return Err(unsupported(
                format!(
                    "a line starts with the white space character U+{:04X}",
                    c as u32
                ),
                base + start,
            ));
        }
        let map = map.map(|mut map| {
            map.push(raw.len() as u32);
            map.into_boxed_slice()
        });
        push(
            budget,
            &mut lines,
            Line {
                text,
                start: base + start,
                map,
            },
            "reStructuredText line storage",
        )?;
        if end == source.len() {
            break;
        }
        start = end + 1;
    }
    Ok(lines)
}
