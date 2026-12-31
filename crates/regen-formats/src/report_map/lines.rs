// SPDX-License-Identifier: Apache-2.0
//! SARIF 2.1.0 §§3.14.27, 3.30.2: units belong to the producer; a BOM occupies no column.
use super::{fault, limit};
use regen_core::{MapLimit, Result};
use std::cell::Cell;

// SARIF 2.1.0 §3.14.26: the supported pair matches identically in either order.
#[derive(Clone, Copy)]
pub(super) enum Newlines {
    Default,
    Stated,
    Unsupported(usize),
}
impl Newlines {
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "default_with_caution",
            Self::Stated => "stated_crlf_lf",
            Self::Unsupported(_) => "unsupported_for_lines",
        }
    }
}

pub(super) struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
    ambiguous: Option<(usize, char)>,
}
impl<'a> Lines<'a> {
    pub fn new(bytes: &'a [u8], line: usize, at: Option<usize>) -> Result<Self> {
        let text = std::str::from_utf8(bytes).map_err(|e| {
            fault(
                "mapping_source_encoding",
                line,
                at,
                &format!(
                    "supply UTF-8 for line coordinates (invalid source byte {})",
                    e.valid_up_to()
                ),
            )
        })?;
        let mut starts = vec![if text.starts_with('\u{feff}') { 3 } else { 0 }];
        let mut ambiguous = None;
        for (i, ch) in text.char_indices() {
            match ch {
                '\n' => starts.push(i + 1),
                '\r' if bytes.get(i + 1) == Some(&b'\n') => (),
                '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' if ambiguous.is_none() => {
                    ambiguous = Some((i, ch));
                }
                _ => (),
            }
        }
        Ok(Self {
            text,
            starts,
            ambiguous,
        })
    }
    pub fn matches_characters(
        &self,
        range: &std::ops::Range<usize>,
        offset: usize,
        length: usize,
        unit: Option<&str>,
    ) -> bool {
        self.text
            .get(..range.start)
            .zip(self.text.get(range.clone()))
            .is_some_and(|(before, text)| {
                let count_matches = |s: &str, expected| match unit {
                    Some("utf16CodeUnits") => s.encode_utf16().count() == expected,
                    Some(_) => s.chars().count() == expected,
                    None => {
                        s.chars().count() == expected && s.chars().all(|ch| ch.len_utf16() == 1)
                    }
                };
                count_matches(before.strip_prefix('\u{feff}').unwrap_or(before), offset)
                    && count_matches(text, length)
            })
    }
    fn line(&self, index: usize) -> Option<(usize, &str, &str)> {
        let &start = self.starts.get(index)?;
        let tail = self.text.get(
            start
                ..self
                    .starts
                    .get(index + 1)
                    .copied()
                    .unwrap_or(self.text.len()),
        )?;
        let text = tail
            .strip_suffix("\r\n")
            .or_else(|| tail.strip_suffix('\n'))
            .unwrap_or(tail);
        Some((start, tail, text))
    }
    #[cfg(feature = "xml")]
    pub fn junit_range(
        &self,
        index: usize,
        file: &str,
        line: usize,
        at: usize,
    ) -> Result<std::ops::Range<usize>> {
        let range = self.line(index).and_then(|(start, tail, text)| {
            (!tail.is_empty()).then_some(start..start + text.len())
        });
        if let Some((i, ch)) = self.ambiguous
            && i < range.as_ref().map_or(self.text.len(), |r| r.end)
        {
            return Err(fault(
                "mapping_junit_newline",
                line,
                Some(at),
                &format!(
                    "possible unstated line break U+{:04X} at source byte {i}; set junit_line_base = \"none\" to map without positions in {file}",
                    u32::from(ch)
                ),
            ));
        }
        range.ok_or_else(|| {
            fault(
                "mapping_line_column",
                line,
                Some(at),
                "supply an existing test line under the mapping's line base",
            )
        })
    }
    pub fn position(
        &self,
        row: usize,
        column: Option<usize>,
        end: bool,
        policy: (Option<&str>, Newlines),
        work: &Cell<usize>,
        location: (usize, Option<usize>),
    ) -> Result<usize> {
        let (line, at) = location;
        let (unit, newlines) = policy;
        let invalid = || {
            fault(
                "mapping_line_column",
                line,
                at,
                "use existing one-based lines and columns on character boundaries",
            )
        };
        let check = |pos| {
            if let Some((i, ch)) = self.ambiguous
                && matches!(newlines, Newlines::Default)
                && i < pos
            {
                return Err(fault(
                    "mapping_line_column",
                    line,
                    at,
                    &format!(
                        "possible unstated line break U+{:04X} at source byte {i}; supply a capture whose run states newlineSequences, or byte coordinates",
                        u32::from(ch)
                    ),
                ));
            }
            Ok(pos)
        };
        let index = row.checked_sub(1).ok_or_else(invalid)?;
        let Some((start, tail, text)) = self.line(index) else {
            check(self.text.len())?;
            return Err(invalid());
        };
        check(start)?;
        // The index already locates both default endpoints.
        let Some(column) = column else {
            return check(if end { start + text.len() } else { start });
        };
        let target = column.checked_sub(1).ok_or_else(invalid)?;
        // Only the final line admits an explicit endpoint past its terminator.
        let scan = if start + tail.len() == self.text.len() {
            tail
        } else {
            text
        };
        let mut pos = start;
        let mut count = 0;
        let mut supplemental = false;
        let mut chars = scan.chars();
        while count < target {
            let Some(ch) = chars.next() else {
                check(pos)?;
                return Err(invalid());
            };
            work.set(
                work.get()
                    .checked_sub(ch.len_utf8())
                    .ok_or_else(|| limit(line, at, MapLimit::Work))?,
            );
            pos += ch.len_utf8();
            supplemental |= ch.len_utf16() == 2;
            count += match unit {
                Some("unicodeCodePoints") => 1,
                Some("utf8CodeUnits") => ch.len_utf8(),
                _ => ch.len_utf16(),
            };
        }
        check(pos)?;
        if unit.is_none() && supplemental {
            return Err(fault(
                "mapping_column_unit",
                line,
                at,
                "supply the producer's columnKind for a column after a supplementary character",
            ));
        }
        if count != target || (pos > start + text.len() && pos != self.text.len()) {
            return Err(invalid());
        }
        Ok(pos)
    }
}
