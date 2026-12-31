// SPDX-License-Identifier: Apache-2.0
//! A source inventory needs declaration boundaries and comments. Keep quoted
//! strings and nested comments opaque so their punctuation cannot close a body.
use super::{Result, invalid};

#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) enum Kind {
    Code,
    Quoted,
    Module,
    Doc,
    Comment,
}

#[derive(Clone, Copy)]
pub(super) struct Token<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub line: usize,
}

fn block_end(mut text: &str, open: &str, close: &str) -> Option<usize> {
    let len = text.len();
    let mut depth = 1u32;
    while !text.is_empty() {
        if let Some(tail) = text.strip_prefix(close) {
            depth -= 1;
            if depth == 0 {
                return Some(len - tail.len());
            }
            text = tail;
        } else if let Some(tail) = text.strip_prefix(open) {
            depth = depth.checked_add(1)?;
            text = tail;
        } else {
            text = text.split_at(text.chars().next()?.len_utf8()).1;
        }
    }
    None
}

fn quoted_end(source: &str, quote: char) -> Option<usize> {
    let mut chars = source.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        if c == '\\' {
            chars.next()?;
        } else if c == quote {
            return Some(at + c.len_utf8());
        }
    }
    None
}

fn raw_end(text: &str) -> Option<Option<usize>> {
    let rest = text.strip_prefix("br").or_else(|| text.strip_prefix('r'))?;
    let hashes = rest.bytes().take_while(|b| *b == b'#').count();
    let body = rest.split_at(hashes).1.strip_prefix('"')?;
    if hashes > 255 {
        return Some(None);
    }
    let close = format!("\"{}", "#".repeat(hashes));
    Some(
        body.find(&close)
            .map(|pos| text.len() - body.len() + pos + close.len()),
    )
}

pub(super) fn tokens<'a>(path: &str, mut text: &'a str, lean: bool) -> Result<Vec<Token<'a>>> {
    let (line_comment, open, close) = if lean {
        ("--", "/-", "-/")
    } else {
        ("//", "/*", "*/")
    };
    let mut line = 1;
    let mut result = Vec::new();
    while let Some(first) = text.chars().next() {
        if result.len() >= 262_144 && !first.is_whitespace() {
            return Err(invalid(format!(
                "{path}:{line}: more than 262144 tokens; split this source file"
            )));
        }
        let unterminated = || invalid(format!("{path}:{line}: close the comment or literal"));
        let (kind, len) = if first.is_whitespace() {
            line += usize::from(first == '\n');
            text = text.split_at(first.len_utf8()).1;
            continue;
        } else if text.starts_with(line_comment) {
            let kind = if text.starts_with("//!") {
                Kind::Module
            } else if text.starts_with("///") && !text.starts_with("////") {
                Kind::Doc
            } else {
                Kind::Comment
            };
            (kind, text.find('\n').unwrap_or(text.len()))
        } else if let Some(rest) = text.strip_prefix(open) {
            let kind = if text.starts_with("/--") || text.starts_with("/**") {
                Kind::Doc
            } else if lean || text.starts_with("/*!") {
                Kind::Module
            } else {
                Kind::Comment
            };
            (
                kind,
                open.len() + block_end(rest, open, close).ok_or_else(unterminated)?,
            )
        } else if !lean && let Some(end) = raw_end(text) {
            (Kind::Quoted, end.ok_or_else(unterminated)?)
        } else if first == '"' || first == '«' && lean {
            (
                Kind::Quoted,
                quoted_end(text, if first == '«' { '»' } else { '"' }).ok_or_else(unterminated)?,
            )
        } else if first == '\'' && (text.starts_with("'\\") || text.chars().nth(2) == Some('\'')) {
            (
                Kind::Quoted,
                quoted_end(text, '\'').ok_or_else(unterminated)?,
            )
        } else if first.is_alphanumeric() || first == '_' {
            let rest = text.trim_start_matches(|c: char| {
                c.is_alphanumeric() || c == '_' || lean && matches!(c, '\'' | '.' | '?' | '!')
            });
            (Kind::Code, text.len() - rest.len())
        } else {
            let pair = [
                ":=", "::", "=>", "->", "<=", ">=", "!=", "==", "&&", "||", "↔", "<->",
            ]
            .into_iter()
            .find(|p| text.starts_with(p));
            (Kind::Code, pair.map_or(first.len_utf8(), str::len))
        };
        let (raw, tail) = text.split_at(len);
        let value = match kind {
            Kind::Code | Kind::Quoted => raw,
            _ => raw
                .strip_prefix(line_comment)
                .or_else(|| raw.strip_prefix(open).and_then(|s| s.strip_suffix(close)))
                .unwrap_or_default()
                .trim_start_matches(['!', '/', '*', '-'])
                .trim(),
        };
        result.push(Token {
            kind,
            text: value,
            line,
        });
        line += raw.matches('\n').count();
        text = tail;
    }
    Ok(result)
}
