// SPDX-License-Identifier: Apache-2.0
use super::{Budget, Result, at, bad};
use std::io::Read;

const BLOCK: usize = 64 * 1024;

/// Keep the unfinished statement, VALUES tuple or COPY line when sliding. The
/// last zero to three bytes of a split scalar stay in the read buffer.
pub(super) struct Window {
    pub text: String,
    pub base: usize,
    pub eof: bool,
    block: Vec<u8>,
    carry: usize,
}
impl Window {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            base: 0,
            eof: false,
            block: vec![0; BLOCK],
            carry: 0,
        }
    }

    /// Double the available prefix on a retry so even a long unterminated
    /// token is scanned in linear time, including on short reads.
    pub fn refill(
        &mut self,
        input: &mut dyn Read,
        consumed: usize,
        maximum: usize,
        budget: &Budget<'_>,
    ) -> Result<()> {
        self.text.drain(..consumed);
        self.base = self.base.checked_add(consumed).ok_or_else(crate::limit)?;
        let target = self
            .text
            .len()
            .saturating_mul(2)
            .max(BLOCK)
            .min(maximum.saturating_add(BLOCK));
        while self.text.len() < target {
            budget.check()?;
            let stop = BLOCK.min(self.carry + target - self.text.len() + 3);
            let buf = self
                .block
                .get_mut(self.carry..stop)
                .ok_or_else(crate::limit)?;
            let n = match input.read(buf) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                result => result.map_err(crate::io)?,
            };
            let offset = self
                .base
                .checked_add(self.text.len())
                .ok_or_else(crate::limit)?;
            if n == 0 {
                if self.carry != 0 {
                    return Err(at(bad("invalid UTF-8"), offset));
                }
                self.eof = true;
                break;
            }
            let end = n + self.carry;
            offset.checked_add(end).ok_or_else(crate::limit)?;
            let bytes = self.block.get(..end).ok_or_else(crate::limit)?;
            let valid = match std::str::from_utf8(bytes) {
                Ok(s) => s,
                Err(e) if e.error_len().is_none() => {
                    std::str::from_utf8(bytes.split_at(e.valid_up_to()).0)
                        .map_err(|err| at(bad("invalid UTF-8"), offset + err.valid_up_to()))?
                }
                Err(e) => return Err(at(bad("invalid UTF-8"), offset + e.valid_up_to())),
            };
            if let Some(i) = valid.find('\0') {
                return Err(at(bad("NUL in SQL source"), offset + i));
            }
            let len = valid.len();
            if self.text.len() + len > self.text.capacity() {
                let target = target.max(self.text.len() + len);
                self.text
                    .try_reserve_exact(target - self.text.len())
                    .map_err(|_allocation| crate::limit())?;
            }
            self.text.push_str(valid);
            self.block.copy_within(len..end, 0);
            self.carry = end - len;
        }
        Ok(())
    }
}

/// A short tail can still extend a token (doubled quote, exponent, `-.1`,
/// comment opener or a dollar tag). Never commit it on a refill boundary.
pub(super) fn complete(s: &str, pg: bool, eof: bool) -> Result<Option<&str>> {
    let tok = match token(s, pg) {
        Ok(tok) => tok,
        Err(e) if eof || pg && s.starts_with('\\') && s.contains('\n') => return Err(e),
        Err(_) => return Ok(None),
    };
    if !eof && (s.len() - tok.len() < 3 || pg && tok == "$" && s.bytes().skip(1).all(word)) {
        return Ok(None);
    }
    Ok(Some(tok))
}

#[derive(Default)]
pub(super) struct Delimiter {
    pub parens: usize,
    trigger: bool,
    routine: bool,
    atomic: usize,
}
impl Delimiter {
    pub fn ends_statement(&self, tok: &str, tokens: &[&str]) -> bool {
        // sqlite3_complete recognizes a trigger terminator only as "; END ;".
        tok == ";"
            && self.parens == 0
            && self.atomic == 0
            && (!self.trigger
                || matches!(tokens, [.., ";", end] if end.eq_ignore_ascii_case("end")))
    }

    pub fn values(&self, tok: &str, tokens: &[&str]) -> bool {
        self.parens == 0
            && tok.eq_ignore_ascii_case("values")
            && tokens
                .first()
                .is_some_and(|s| s.eq_ignore_ascii_case("insert"))
    }

    pub fn note(&mut self, tok: &str, tokens: &[&str], pg: bool) {
        if tok == "(" {
            self.parens += 1;
        } else if tok == ")" {
            self.parens = self.parens.saturating_sub(1);
        }
        if tokens
            .first()
            .is_some_and(|s| s.eq_ignore_ascii_case("create"))
        {
            if pg
                && matches!(tokens.len(), 1 | 3)
                && (tok.eq_ignore_ascii_case("function") || tok.eq_ignore_ascii_case("procedure"))
            {
                self.routine = true;
            } else if !pg
                && tok.eq_ignore_ascii_case("trigger")
                && (tokens.len() == 1
                    || matches!(tokens, [_, t] if t.eq_ignore_ascii_case("temp") || t.eq_ignore_ascii_case("temporary")))
            {
                self.trigger = true;
            }
        }
        if self.routine
            && tok.eq_ignore_ascii_case("atomic")
            && tokens
                .last()
                .is_some_and(|s| s.eq_ignore_ascii_case("begin"))
            || self.atomic != 0 && tok.eq_ignore_ascii_case("case")
        {
            self.atomic += 1;
        } else if tok.eq_ignore_ascii_case("end") {
            self.atomic = self.atomic.saturating_sub(1);
        }
    }
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 128
}

fn digits(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_ascii_digit())
}

// A second unquoted backslash starts another psql command, even on the same line.
fn directive(s: &str) -> Result<&str> {
    let mut quote = None;
    let mut chars = s.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        match (quote, c) {
            (None, '\\' | '\n') => return Ok(s.split_at(i).0),
            (_, '\n') => break,
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            (Some('\''), '\\') => {
                if matches!(chars.next(), None | Some((_, '\n'))) {
                    break;
                }
            }
            _ => {}
        }
    }
    if quote.is_some() {
        return Err(bad("unterminated psql directive argument"));
    }
    Ok(s)
}

/// One borrowed token. ASCII delimiters always fall on scalar boundaries.
pub(super) fn token(s: &str, pg: bool) -> Result<&str> {
    let mut bytes = s.bytes();
    let Some(b) = bytes.next() else {
        return Err(bad("unexpected end of SQL"));
    };
    let n = if pg && b == b'\\' {
        return directive(s);
    } else if s.starts_with("--") {
        s.find('\n').unwrap_or(s.len())
    } else if let Some(mut tail) = s.strip_prefix("/*") {
        let mut depth = 1usize;
        while depth != 0 {
            let i = tail
                .find(['/', '*'])
                .ok_or_else(|| bad("unterminated comment"))?;
            tail = tail.split_at(i).1;
            let len = if tail.starts_with("*/") {
                depth -= 1;
                2
            } else if pg && tail.starts_with("/*") {
                depth += 1;
                2
            } else {
                1
            };
            tail = tail.split_at(len).1;
        }
        s.len() - tail.len()
    } else if pg && (s.starts_with("E'") || s.starts_with("e'")) {
        // Keep escaped quotes inside omitted statements from exposing spurious SQL.
        let mut tail = s.split_at(2).1.chars();
        loop {
            match tail.next() {
                Some('\\') => {
                    tail.next().ok_or_else(|| bad("incomplete escape string"))?;
                }
                Some('\'') if tail.as_str().starts_with('\'') => {
                    tail.next();
                }
                Some('\'') => break,
                Some(_) => (),
                None => return Err(bad("unterminated escape string")),
            }
        }
        s.len() - tail.as_str().len()
    } else if matches!(b, b'\'' | b'"') || !pg && matches!(b, b'`' | b'[') {
        let end = if b == b'[' { ']' } else { char::from(b) };
        let mut tail = s.split_at(1).1;
        loop {
            let i = tail
                .find(end)
                .ok_or_else(|| bad("unterminated SQL quote"))?;
            tail = tail.split_at(i + 1).1;
            if b != b'['
                && let Some(rest) = tail.strip_prefix(end)
            {
                tail = rest;
            } else {
                break;
            }
        }
        s.len() - tail.len()
    } else if pg && b == b'$' && s.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        // A positional parameter cannot open a dollar-quoted string.
        s.len() - digits(s.split_at(1).1).len()
    } else if pg && b == b'$' {
        let tag_end = 1 + bytes.take_while(|b| word(*b)).count();
        let (prefix, rest) = s.split_at(tag_end);
        if let Some(body) = rest.strip_prefix('$') {
            let tag = s.split_at(prefix.len() + 1).0;
            tag.len() * 2
                + body
                    .find(tag)
                    .ok_or_else(|| bad("unterminated dollar quote"))?
        } else {
            1
        }
    } else if b.is_ascii_digit()
        || matches!(b, b'-' | b'+') && s.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
        || pg && matches!(s.as_bytes(), [b'-' | b'+', b'.', b'0'..=b'9', ..])
    {
        let mut rest = digits(s.strip_prefix(['-', '+']).unwrap_or(s));
        if let Some(fraction) = rest.strip_prefix('.') {
            rest = digits(fraction);
        }
        if let Some(exponent) = rest.strip_prefix(['e', 'E']) {
            let exponent = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
            let tail = digits(exponent);
            if tail.len() != exponent.len() {
                rest = tail;
            }
        }
        s.len() - rest.len()
    } else if word(b) {
        1 + bytes.take_while(|b| word(*b) || *b == b'$').count()
    } else {
        1
    };
    Ok(s.split_at(n).0)
}

#[derive(Clone, Copy)]
pub(super) struct Tokens<'a, 'b>(pub &'a [&'b str]);
impl<'b> Tokens<'_, 'b> {
    pub fn pop(&mut self) -> Result<&'b str> {
        let (t, rest) = self
            .0
            .split_first()
            .ok_or_else(|| bad("incomplete SQL statement"))?;
        self.0 = rest;
        Ok(t)
    }
    pub fn eat(&mut self, s: &str) -> bool {
        if let Some((t, rest)) = self.0.split_first()
            && t.eq_ignore_ascii_case(s)
        {
            self.0 = rest;
            true
        } else {
            false
        }
    }
    pub fn need(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(bad(format!("expected {s}")))
        }
    }
    pub fn skip_group(&mut self) -> Result<()> {
        self.need("(")?;
        let mut depth = 1usize;
        while depth != 0 {
            match self.pop()? {
                "(" => depth += 1,
                ")" => depth -= 1,
                _ => (),
            }
        }
        Ok(())
    }
    pub fn end(self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(bad("unexpected SQL clause"))
        }
    }
    pub fn name(&mut self, pg: bool) -> Result<String> {
        let t = self.pop()?;
        for (start, end) in [('"', '"'), ('`', '`'), ('[', ']'), ('\'', '\'')] {
            if let Some(s) = t.strip_prefix(start).and_then(|s| s.strip_suffix(end)) {
                if pg && start != '"' {
                    return Err(bad("expected PostgreSQL identifier"));
                }
                let name = if s.contains(end) {
                    s.replace(&format!("{end}{end}"), &end.to_string())
                } else {
                    s.to_owned()
                };
                if pg && name.len() > super::writer::PG_IDENTIFIER_BYTES {
                    return Err(super::writer::pg_identifier(&name));
                }
                return Ok(name);
            }
        }
        if pg
            && t.len() > super::writer::PG_IDENTIFIER_BYTES
            && t.bytes().all(|b| word(b) || b == b'$')
        {
            return Err(super::writer::pg_identifier(&t.to_ascii_lowercase()));
        }
        if t.as_bytes().first().is_none_or(u8::is_ascii_digit)
            || !t.bytes().all(|b| word(b) || b == b'$')
        {
            return Err(bad("expected identifier"));
        }
        Ok(if pg {
            t.to_ascii_lowercase()
        } else {
            t.to_owned()
        })
    }
    pub fn qualified(&mut self, pg: bool) -> Result<(String, String)> {
        let mut n = self.name(pg)?;
        if self.eat(".") {
            if !pg {
                n.make_ascii_lowercase();
                if n != "main" {
                    return Err(bad("SQLite dump requires the main namespace"));
                }
            }
            Ok((n, self.name(pg)?))
        } else {
            Ok(((if pg { "public" } else { "main" }).into(), n))
        }
    }
    pub fn names(&mut self, pg: bool) -> Result<Vec<String>> {
        self.need("(")?;
        let mut names = vec![self.name(pg)?];
        while self.eat(",") {
            names.push(self.name(pg)?);
        }
        self.need(")")?;
        Ok(names)
    }
}
