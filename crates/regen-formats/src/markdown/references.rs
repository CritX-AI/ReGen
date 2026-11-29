// SPDX-License-Identifier: Apache-2.0
//! Supplement the parser's first-definition-wins lookup with every original
//! declaration occurrence. Original rendered leaves veto false definitions;
//! declaration boundaries are scanned without cloning/decontainerizing source.
use super::{Definition, Occurrence};
use crate::source::*;
use pulldown_cmark::{Event, Tag};
use regen_core::Result;
use std::ops::Range;

pub(super) fn collect(
    source: &str,
    offset: usize,
    events: &[Occurrence<'_>],
    definitions: &mut Vec<Definition>,
    budget: &mut Budget<'_>,
) -> Result<()> {
    let mut rendered: Vec<Range<usize>> = Vec::new();
    for occurrence in events {
        if matches!(
            occurrence.event,
            Event::Text(_)
                | Event::Code(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::Start(Tag::Link { .. } | Tag::Image { .. })
        ) {
            budget.push(
                &mut rendered,
                occurrence.span.start - offset..occurrence.span.end - offset,
            )?;
        }
    }
    rendered.sort_unstable_by_key(|span| (span.start, span.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for span in rendered {
        if let Some(previous) = merged
            .last_mut()
            .filter(|previous| previous.end >= span.start)
        {
            previous.end = previous.end.max(span.end);
        } else {
            budget.push(&mut merged, span)?;
        }
    }
    let original = definitions.len();
    let mut at = 0;
    let mut cover = 0;
    while at < source.len() {
        check_cancel(budget.cancel)?;
        let end = line_end(source, at, source.len());
        let label = content(source.as_bytes(), at, end);
        if source.as_bytes().get(label) != Some(&b'[') {
            at = next_line(source, end, source.len());
            continue;
        }
        while cover < merged.len() && merged[cover].end <= label {
            cover += 1;
        }
        if merged
            .get(cover)
            .is_some_and(|span| span.start <= label && label < span.end)
        {
            at = next_line(source, end, source.len());
            continue;
        }
        if let Ok(index) = definitions[..original]
            .binary_search_by_key(&(offset + label), |definition| definition.span.start)
        {
            at = next_line(
                source,
                line_end(source, definitions[index].span.end - offset, source.len()),
                source.len(),
            );
            continue;
        }
        let mut scanner = Scanner {
            source,
            end: source.len(),
            forbidden: merged.get(cover).map_or(source.len(), |span| span.start),
            budget,
        };
        if let Some(end) = scanner.definition(label)? {
            scanner.budget.unit()?;
            scanner.budget.push(
                definitions,
                Definition {
                    span: offset + label..offset + end,
                },
            )?;
            at = next_line(source, line_end(source, end, source.len()), source.len());
        } else {
            at = next_line(source, end, source.len());
        }
    }
    definitions.sort_unstable_by_key(|definition| (definition.span.start, definition.span.end));
    Ok(())
}
fn line_end(source: &str, start: usize, end: usize) -> usize {
    source.as_bytes()[start..end]
        .iter()
        .position(|b| matches!(b, b'\r' | b'\n'))
        .map_or(end, |n| start + n)
}
fn next_line(source: &str, mut at: usize, end: usize) -> usize {
    if at < end && source.as_bytes()[at] == b'\r' {
        at += 1;
    }
    if at < end && source.as_bytes()[at] == b'\n' {
        at += 1;
    }
    at
}
// Matches pulldown-cmark's reference spacing and trailing blank-line scan.
fn reference_space(byte: u8) -> bool {
    matches!(byte, b'\t' | 0x0b | 0x0c | b' ')
}
fn content(bytes: &[u8], mut at: usize, end: usize) -> usize {
    loop {
        while at < end && matches!(bytes[at], b' ' | b'\t') {
            at += 1;
        }
        if at < end && bytes[at] == b'>' {
            at += 1;
            continue;
        }
        let begin = at;
        if at < end && matches!(bytes[at], b'-' | b'+' | b'*') {
            at += 1;
        } else {
            while at < end && bytes[at].is_ascii_digit() && at - begin < 9 {
                at += 1;
            }
            if at > begin && at < end && matches!(bytes[at], b'.' | b')') {
                at += 1;
            } else {
                return begin;
            }
        }
        if at < end && matches!(bytes[at], b' ' | b'\t') {
            continue;
        }
        return begin;
    }
}
struct Scanner<'a, 'b, 'l> {
    source: &'a str,
    end: usize,
    forbidden: usize,
    budget: &'b mut Budget<'l>,
}
impl Scanner<'_, '_, '_> {
    fn byte(&self, at: usize) -> Option<u8> {
        if at < self.end && at < self.forbidden {
            self.source.as_bytes().get(at).copied()
        } else {
            None
        }
    }
    fn escaped_punctuation(&self, backslash: usize) -> bool {
        self.byte(backslash + 1)
            .is_some_and(|b| b.is_ascii_punctuation())
    }
    fn continued(&self, at: usize) -> Option<usize> {
        let next = next_line(self.source, at, self.end);
        let end = line_end(self.source, next, self.end);
        let at = content(self.source.as_bytes(), next, end);
        (at < end && at < self.forbidden).then_some(at)
    }
    fn space(&self, mut at: usize) -> Option<(usize, bool)> {
        let mut newline = false;
        loop {
            while self.byte(at).is_some_and(reference_space) {
                at += 1;
            }
            if self.byte(at).is_some_and(|b| matches!(b, b'\r' | b'\n')) {
                if newline {
                    return None;
                }
                newline = true;
                at = self.continued(at)?;
            } else {
                return Some((at, newline));
            }
        }
    }
    fn definition(&mut self, start: usize) -> Result<Option<usize>> {
        let mut at = start + 1;
        loop {
            if at.is_multiple_of(4096) {
                check_cancel(self.budget.cancel)?;
            }
            match self.byte(at) {
                Some(b'\\') if self.escaped_punctuation(at) => at += 2,
                Some(b']') => {
                    at += 1;
                    break;
                }
                Some(b'[') | None => return Ok(None),
                Some(b'\r' | b'\n') => {
                    let Some(next) = self.continued(at) else {
                        return Ok(None);
                    };
                    at = next;
                }
                Some(_) => {
                    let c = self.source[at..].chars().next().expect("scalar");
                    at += c.len_utf8();
                }
            }
        }
        if self.byte(at) != Some(b':') {
            return Ok(None);
        }
        let Some((begin, _)) = self.space(at + 1) else {
            return Ok(None);
        };
        at = begin;
        if self.byte(at) == Some(b'<') {
            at += 1;
            loop {
                match self.byte(at) {
                    Some(b'\\') if self.escaped_punctuation(at) => at += 2,
                    Some(b'>') => {
                        at += 1;
                        break;
                    }
                    Some(b'<' | b'\r' | b'\n') | None => return Ok(None),
                    Some(_) => at += 1,
                }
            }
        } else {
            let mut depth = 0;
            loop {
                match self.byte(at) {
                    Some(b'\\') if self.escaped_punctuation(at) => at += 2,
                    Some(b'(') => {
                        depth += 1;
                        at += 1;
                    }
                    Some(b')') if depth > 0 => {
                        depth -= 1;
                        at += 1;
                    }
                    Some(0..=b' ' | b')') | None => break,
                    Some(_) => at += 1,
                }
            }
            if at == begin || depth != 0 {
                return Ok(None);
            }
        }
        let destination_end = at;
        let Some((title, next_line)) = self.space(at) else {
            return Ok(Some(destination_end));
        };
        // Without a valid title, the destination must be followed by a line ending or EOF.
        let fallback = (next_line || title == self.end).then_some(destination_end);
        if title == at {
            return Ok(fallback);
        }
        let closing = match self.byte(title) {
            Some(b'\'') => b'\'',
            Some(b'"') => b'"',
            Some(b'(') => b')',
            _ => return Ok(fallback),
        };
        at = title + 1;
        loop {
            if at.is_multiple_of(4096) {
                check_cancel(self.budget.cancel)?;
            }
            match self.byte(at) {
                Some(b'\\') if self.escaped_punctuation(at) => at += 2,
                Some(b'(') if closing == b')' => return Ok(fallback),
                Some(b'\r' | b'\n') => {
                    let Some(next) = self.continued(at) else {
                        return Ok(fallback);
                    };
                    at = next;
                }
                Some(b) if b == closing => {
                    at += 1;
                    let title_end = at;
                    while self.byte(at).is_some_and(reference_space) {
                        at += 1;
                    }
                    return Ok(
                        if at == self.end || matches!(self.byte(at), Some(b'\r' | b'\n')) {
                            Some(title_end)
                        } else {
                            fallback
                        },
                    );
                }
                Some(_) => at += 1,
                None => return Ok(fallback),
            }
        }
    }
}
