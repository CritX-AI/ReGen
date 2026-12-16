// SPDX-License-Identifier: Apache-2.0
use regen_core::{BoundedBytes, Error, Result};
use std::io::Write;

pub(super) const MAX_COORDINATE: f64 = 16_384.0;

/// A bounded UTF-8 writer shared by SVG and its semantic HTML counterpart.
pub(super) struct Text(BoundedBytes, &'static str);
impl Text {
    pub fn new(maximum: u64) -> Self {
        Self::bounded(maximum, "diagram markup bytes")
    }
    pub fn bounded(maximum: u64, description: &'static str) -> Self {
        Self(BoundedBytes::new(maximum), description)
    }
    pub fn raw(&mut self, value: &str) -> Result<()> {
        self.0
            .write_all(value.as_bytes())
            .map_err(|e| Error::limit(format!("{}: {e}", self.1)))
    }
    pub fn escaped(&mut self, value: &str) -> Result<()> {
        for part in value.split_inclusive(['&', '<', '>', '\"', '\'']) {
            let (suffix, replacement) = match part.as_bytes().last() {
                Some(b'&') => (1, "&amp;"),
                Some(b'<') => (1, "&lt;"),
                Some(b'>') => (1, "&gt;"),
                Some(b'\"') => (1, "&quot;"),
                Some(b'\'') => (1, "&#39;"),
                _ => (0, ""),
            };
            self.raw(&part[..part.len() - suffix])?;
            self.raw(replacement)?;
        }
        Ok(())
    }
    pub fn number(&mut self, value: f64) -> Result<()> {
        if !value.is_finite() || value.abs() > MAX_COORDINATE {
            return Err(super::canvas::invalid(
                "diagram coordinate exceeds finite geometry bounds",
            ));
        }
        // Two decimals at most; whole and one-decimal values carry no padding zeros.
        let rounded = (value * 100.0).round() / 100.0;
        let rounded = if rounded == 0.0 { 0.0 } else { rounded };
        write!(&mut self.0, "{rounded}").map_err(|_| Error::limit("diagram coordinate bytes"))
    }
    /// Element text: quotes are literal there, so only markup characters are replaced.
    pub fn content(&mut self, value: &str) -> Result<()> {
        for part in value.split_inclusive(['&', '<', '>']) {
            let (suffix, replacement) = match part.as_bytes().last() {
                Some(b'&') => (1, "&amp;"),
                Some(b'<') => (1, "&lt;"),
                Some(b'>') => (1, "&gt;"),
                _ => (0, ""),
            };
            self.raw(&part[..part.len() - suffix])?;
            self.raw(replacement)?;
        }
        Ok(())
    }
    pub fn finish(self) -> Vec<u8> {
        self.0.into_bytes()
    }
}

/// Glyph advance for layout admission, in ems: the widest glyph of each class
/// in the packaged name face at weight 600, so a reserved line is never
/// shorter than its drawn text. It is not a browser font measurement.
/// Wide and non-Latin glyphs reserve a full em; no label is shortened to fit.
fn advance(c: char) -> f64 {
    match c {
        '\u{300}'..='\u{36f}' => 0.0,
        c if c as u32 >= 0x2e80 => 1.0,
        ' ' => 0.27,
        'i' | 'j' | 'l' | 'I' | '|' | '!' | '.' | ',' | ':' | ';' | '\'' | '\u{2019}'
        | '\u{b7}' => 0.30,
        'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '/' | '\\' | '-' | '{' | '}' | '*' => 0.46,
        'm' | 'w' => 0.86,
        'M' | 'W' | '\u{2014}' => 0.90,
        '@' => 1.02,
        '%' => 0.77,
        'a'..='z' => 0.64,
        '0'..='9' => 0.65,
        _ => 0.68,
    }
}
/// Technical and edge labels render at 11px monospace: every glyph takes .6em.
/// Their 8px and 9px layout sizes name those roles.
fn cell(c: char) -> f64 {
    match c {
        '\u{300}'..='\u{36f}' => 0.0,
        c if c as u32 >= 0x2e80 => 11.0,
        _ => 6.6,
    }
}
pub(super) fn width(value: &str, size: f64) -> f64 {
    if size < 11.0 {
        value.chars().map(cell).sum()
    } else {
        value.chars().map(advance).sum::<f64>() * size
    }
}
pub(super) fn uppercase_width(value: &str, size: f64) -> f64 {
    let upper = value.chars().flat_map(char::to_uppercase);
    if size < 11.0 {
        upper.map(cell).sum()
    } else {
        upper.map(advance).sum::<f64>() * size
    }
}

/// The narrowest measure that keeps `value` on the lines it takes at `measure`.
/// A card then hugs its text instead of the wrapping limit. Returns (width, lines).
/// Authored line breaks start a new line, as they do when the text is drawn.
pub(super) fn fit(value: &str, measure: f64, size: f64) -> (f64, usize) {
    let space = width(" ", size);
    let longest = value
        .split_whitespace()
        .map(|word| width(word, size))
        .fold(0.0, f64::max);
    let measure = measure.max(longest);
    let (mut widest, mut total) = (0.0_f64, 0);
    for paragraph in value.split('\n') {
        let words: Vec<f64> = paragraph
            .split_whitespace()
            .map(|word| width(word, size))
            .collect();
        if words.is_empty() {
            continue;
        }
        let count = |available: f64| {
            let (mut lines, mut used) = (1, 0.0);
            for word in &words {
                if used > 0.0 && used + space + word > available + 0.01 {
                    lines += 1;
                    used = *word;
                } else {
                    used += if used > 0.0 { space } else { 0.0 } + word;
                }
            }
            lines
        };
        let lines = count(measure);
        // Candidate measures are the widths of every run of consecutive words.
        let mut best = measure;
        for start in 0..words.len() {
            let mut run = 0.0;
            for (offset, word) in words[start..].iter().enumerate() {
                run += if offset > 0 { space } else { 0.0 } + word;
                if run > measure + 0.01 {
                    break;
                }
                if run < best && count(run) <= lines {
                    best = run;
                }
            }
        }
        widest = widest.max(best);
        total += lines;
    }
    (widest.max(if total > 0 { longest } else { 0.0 }), total)
}

pub(super) fn lines(value: &str, available: f64, size: f64, maximum: usize) -> Result<Vec<String>> {
    let mut result = Vec::new();
    let space = width(" ", size);
    for paragraph in value.split('\n') {
        let mut line = String::new();
        let mut line_width = 0.0;
        for word in paragraph.split_whitespace() {
            let word_width = width(word, size);
            if word_width > available + 0.01 {
                return Err(super::canvas::invalid(
                    "diagram label has an unbreakable word wider than its box; shorten the label or choose a wider view",
                ));
            }
            let addition = word_width + if line.is_empty() { 0.0 } else { space };
            if !line.is_empty() && line_width + addition > available + 0.01 {
                result.push(std::mem::take(&mut line));
                line_width = 0.0;
            }
            if !line.is_empty() {
                line.push(' ');
                line_width += space;
            }
            line.push_str(word);
            line_width += word_width;
        }
        if !line.is_empty() {
            result.push(line);
        }
    }
    if result.len() > maximum {
        return Err(super::canvas::invalid(
            "diagram label exceeds its readable line budget; shorten its label and keep the full description in details",
        ));
    }
    Ok(result)
}
