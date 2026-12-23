// SPDX-License-Identifier: Apache-2.0
//! Build the ordered tree as the grammar emits events. A header selects a path
//! from the root; open arrays and inline tables are attached on their closing event.
use super::tree::{Form, Key, Kind, Node, STORAGE, Table, grow, range};
use crate::source::Budget;
use regen_core::{Error, Result, contracts::Disposition};
use std::{borrow::Cow, cell::Cell};
use toml_parser::{
    ParseError, Raw, Source, Span,
    decoder::{ScalarKind, StringBuilder},
    lexer::{Token, TokenKind},
    parser::{Event, EventKind, RecursionGuard, parse_document},
};

fn syntax(offset: usize, message: &str) -> Error {
    Error::invalid("toml_syntax", message).at(offset)
}
fn invalid(error: &ParseError) -> Error {
    syntax(
        error
            .unexpected()
            .or(error.context())
            .map_or(0, |s| s.start()),
        error.description(),
    )
}

/// The decoder normally emits one borrowed slice. An escape, CRLF folding
/// or a numeric separator can split it. Only error recovery can expand a lexeme.
struct Decoder<'s, 'b, 'l> {
    text: Cow<'s, str>,
    budget: &'b mut Budget<'l>,
    length: usize,
    overflow: bool,
    failure: Option<Error>,
}
impl Decoder<'_, '_, '_> {
    fn buffer(&mut self) -> Result<&mut String> {
        if let Cow::Borrowed(first) = self.text {
            self.budget.charge_named(self.length, STORAGE)?;
            let mut buffer = String::new();
            buffer
                .try_reserve_exact(self.length)
                .map_err(|error| crate::json_support::allocation(&error, STORAGE))?;
            if buffer.capacity() > self.length {
                self.budget
                    .charge_named(buffer.capacity() - self.length, STORAGE)?;
            }
            buffer.push_str(first);
            self.text = Cow::Owned(buffer);
        }
        Ok(self.text.to_mut())
    }
    fn append(&mut self, part: &str) -> bool {
        if self.failure.is_some() || self.overflow {
            return false;
        }
        if part.len() > self.length - self.text.len() {
            self.overflow = true;
            return false;
        }
        match self.buffer() {
            Ok(text) => {
                text.push_str(part);
                true
            }
            Err(e) => {
                self.failure = Some(e);
                false
            }
        }
    }
}
impl<'s> StringBuilder<'s> for Decoder<'s, '_, '_> {
    fn clear(&mut self) {
        match &mut self.text {
            Cow::Borrowed(s) => *s = "",
            Cow::Owned(s) => s.clear(),
        }
    }
    fn push_str(&mut self, part: &'s str) -> bool {
        if part.is_empty() {
            return true;
        }
        if matches!(self.text, Cow::Borrowed("")) {
            self.text = Cow::Borrowed(part);
            true
        } else {
            self.append(part)
        }
    }
    fn push_char(&mut self, c: char) -> bool {
        self.append(c.encode_utf8(&mut [0; 4]))
    }
}

fn decode<'s>(
    raw: Raw<'s>,
    key: bool,
    budget: &mut Budget<'_>,
) -> Result<(ScalarKind, Cow<'s, str>)> {
    budget.scalar(raw.len(), if key { "TOML key" } else { "TOML scalar" })?;
    let mut text = Decoder {
        text: Cow::Borrowed(""),
        length: raw.len(),
        overflow: false,
        budget,
        failure: None,
    };
    let mut error = None;
    let kind = if key {
        raw.decode_key(&mut text, &mut error);
        ScalarKind::String
    } else {
        raw.decode_scalar(&mut text, &mut error)
    };
    if let Some(e) = text.failure {
        return Err(e);
    }
    if let Some(e) = error {
        return Err(invalid(&e));
    }
    if text.overflow {
        return Err(Error::limit(STORAGE));
    }
    Ok((kind, text.text))
}

fn scalar<'s>(raw: Raw<'s>, span: Span, budget: &mut Budget<'_>) -> Result<Node<'s>> {
    let (kind, text) = decode(raw, false, budget)?;
    let offset = span.start();
    let value = match kind {
        ScalarKind::String => {
            return Ok(Node {
                kind: Kind::String(text),
                span: range(span)?,
            });
        }
        ScalarKind::Boolean(b) => Kind::Boolean(b),
        ScalarKind::DateTime => Kind::Datetime(
            text.parse()
                .map_err(|e: toml_edit::DatetimeParseError| syntax(offset, &e.to_string()))?,
        ),
        ScalarKind::Integer(radix) => Kind::Integer(
            i64::from_str_radix(&text, radix.value())
                .map_err(|e| syntax(offset, &e.to_string()))?,
        ),
        ScalarKind::Float => {
            let f = text
                .parse::<f64>()
                .map_err(|e| syntax(offset, &e.to_string()))?;
            if f.is_infinite() && !matches!(text.as_ref(), "inf" | "+inf" | "-inf") {
                return Err(syntax(offset, "floating-point number overflowed"));
            }
            Kind::Float(f)
        }
    };
    if let Cow::Owned(buffer) = text {
        let capacity = buffer.capacity();
        drop(buffer);
        budget.release(capacity);
    }
    Ok(Node {
        kind: value,
        span: range(span)?,
    })
}

fn release_key(key: Key<'_>, budget: &mut Budget<'_>) {
    if let Cow::Owned(text) = key.name {
        let bytes = text.capacity();
        drop(text);
        budget.release(bytes);
    }
}
fn duplicate(start: u32) -> Error {
    syntax(start as usize, "duplicate key or table")
}
fn table_mut<'n, 's>(node: &'n mut Node<'s>) -> Result<&'n mut Table<'s>> {
    match &mut node.kind {
        Kind::Table(t) => Ok(t),
        _ => Err(duplicate(node.span.start)),
    }
}
fn entry<'n, 's>(table: &'n mut Table<'s>, index: usize) -> Result<&'n mut Node<'s>> {
    table
        .entries
        .get_mut(index)
        .map(|(_, node)| node)
        .ok_or_else(|| Error::limit(STORAGE))
}
fn latest<'n, 's>(node: &'n mut Node<'s>) -> Result<&'n mut Node<'s>> {
    match node {
        Node {
            kind: Kind::Tables(rows),
            ..
        } => rows.last_mut().ok_or_else(|| Error::limit(STORAGE)),
        other => Ok(other),
    }
}

/// An ordinary header can open an implicit parent once. A dotted key
/// creates a different kind of parent: it cannot subsequently be declared.
fn descend<'n, 's>(
    table: &'n mut Table<'s>,
    key: Key<'s>,
    form: Form,
    budget: &mut Budget<'_>,
) -> Result<(usize, &'n mut Node<'s>)> {
    let start = key.span.start;
    let index = if let Some(i) = table.position(&key.name) {
        release_key(key, budget);
        i
    } else {
        let node = Node::table(form, key.span.clone(), budget)?;
        table.insert(key, node, budget)?
    };
    let value = entry(table, index)?;
    let allowed = match &value.kind {
        Kind::Table(t) => match form {
            Form::Implicit => matches!(t.form, Form::Implicit | Form::Header | Form::Dotted),
            Form::Dotted => matches!(t.form, Form::Dotted | Form::Implicit),
            Form::InlineDotted => t.form == Form::InlineDotted,
            _ => false,
        },
        Kind::Tables(_) => form == Form::Implicit,
        _ => false,
    };
    if !allowed {
        return Err(duplicate(start));
    }
    Ok((index, value))
}

struct Open<'s> {
    node: Node<'s>,
    keys: usize,
    depth: u64,
}
struct Location<'a> {
    byte: usize,
    pointer: &'a mut Option<String>,
}

struct Reader<'s, 'b, 'l> {
    source: Source<'s>,
    budget: &'b mut Budget<'l>,
    root: Node<'s>,
    header: Span,
    reordered: bool,
    path: Vec<usize>,
    depth: u64,
    keys: Vec<Key<'s>>,
    open: Vec<Open<'s>>,
}
impl<'s> Reader<'s, '_, '_> {
    fn header(&mut self, close: Span, array: bool) -> Result<()> {
        let span = range(self.header.append(close))?;
        let last = self
            .keys
            .pop()
            .ok_or_else(|| syntax(close.start(), "missing table name"))?;
        self.path.clear();
        self.depth = 0;
        let mut table = table_mut(&mut self.root)?;
        for key in self.keys.drain(..) {
            self.depth += 1;
            self.budget.depth(self.depth, "TOML ownership depth")?;
            let (i, child) = descend(table, key, Form::Implicit, self.budget)?;
            if matches!(child.kind, Kind::Tables(_)) {
                self.depth += 1;
            }
            grow(&mut self.path, self.budget, 4, STORAGE)?;
            self.path.push(i);
            table = table_mut(latest(child)?)?;
        }
        self.depth += if array { 2 } else { 1 };
        self.budget.depth(self.depth, "TOML ownership depth")?;
        let start = last.span.start;
        let existing = table.position(&last.name);
        let index = if array {
            let i = if let Some(i) = existing {
                release_key(last, self.budget);
                i
            } else {
                table.insert(
                    last,
                    Node {
                        kind: Kind::Tables(Vec::new()),
                        span: span.clone(),
                    },
                    self.budget,
                )?
            };
            let array = entry(table, i)?;
            let Kind::Tables(rows) = &mut array.kind else {
                return Err(duplicate(start));
            };
            array.span.end = span.end;
            grow(rows, self.budget, 1, STORAGE)?;
            rows.push(Node::table(Form::Header, span, self.budget)?);
            i
        } else if let Some(i) = existing {
            let (key, node) = table.entries.get_mut(i).ok_or_else(|| duplicate(start))?;
            let Kind::Table(t) = &mut node.kind else {
                return Err(duplicate(start));
            };
            if t.form != Form::Implicit {
                return Err(duplicate(start));
            }
            t.form = Form::Header;
            node.span = span;
            release_key(std::mem::replace(key, last), self.budget);
            self.reordered = true;
            i
        } else {
            let node = Node::table(Form::Header, span, self.budget)?;
            table.insert(last, node, self.budget)?
        };
        grow(&mut self.path, self.budget, 4, STORAGE)?;
        self.path.push(index);
        Ok(())
    }
    fn position(&self) -> (usize, u64) {
        self.open
            .last()
            .map_or((0, self.depth), |open| (open.keys, open.depth))
    }
    fn value(&mut self, node: Node<'s>) -> Result<()> {
        let (base, _) = self.position();
        let (mut table, form) = if let Some(open) = self.open.last_mut() {
            if let Kind::Array(values) = &mut open.node.kind {
                grow(values, self.budget, 1, STORAGE)?;
                values.push(node);
                return Ok(());
            }
            (table_mut(&mut open.node)?, Form::InlineDotted)
        } else {
            let mut table = table_mut(&mut self.root)?;
            for i in &self.path {
                table = table_mut(latest(entry(table, *i)?)?)?;
            }
            (table, Form::Dotted)
        };
        if self.keys.len() <= base {
            return Err(syntax(node.span.start as usize, "missing key"));
        }
        let last = self
            .keys
            .pop()
            .ok_or_else(|| syntax(node.span.start as usize, "missing key"))?;
        let dotted = self.keys.len() > base;
        for key in self.keys.drain(base..) {
            table = table_mut(descend(table, key, form, self.budget)?.1)?;
        }
        if (dotted && table.form != form) || table.position(&last.name).is_some() {
            return Err(duplicate(last.span.start));
        }
        table.insert(last, node, self.budget)?;
        Ok(())
    }
    fn event(&mut self, event: Event) -> Result<()> {
        let span = event.span();
        let raw = || {
            self.source
                .get(event)
                .ok_or_else(|| syntax(span.start(), "invalid source span"))
        };
        match event.kind() {
            EventKind::StdTableOpen | EventKind::ArrayTableOpen => self.header = span,
            EventKind::StdTableClose | EventKind::ArrayTableClose => {
                self.header(span, event.kind() == EventKind::ArrayTableClose)?;
            }
            EventKind::SimpleKey => {
                let (base, _) = self.position();
                self.budget
                    .depth((self.keys.len() - base + 1) as u64, "TOML ownership depth")?;
                let (_, name) = decode(raw()?, true, self.budget)?;
                grow(&mut self.keys, self.budget, 4, STORAGE)?;
                self.keys.push(Key {
                    name,
                    span: range(span)?,
                });
            }
            EventKind::ArrayOpen | EventKind::InlineTableOpen | EventKind::Scalar => {
                let (base, depth) = self.position();
                let depth = depth + (self.keys.len() - base).max(1) as u64;
                self.budget.depth(depth, "TOML ownership depth")?;
                if event.kind() == EventKind::Scalar {
                    let node = scalar(raw()?, span, self.budget)?;
                    self.value(node)?;
                } else {
                    let span = range(span)?;
                    let node = if event.kind() == EventKind::ArrayOpen {
                        Node {
                            kind: Kind::Array(Vec::new()),
                            span,
                        }
                    } else {
                        Node::table(Form::Inline, span, self.budget)?
                    };
                    grow(&mut self.open, self.budget, 4, STORAGE)?;
                    self.open.push(Open {
                        node,
                        keys: self.keys.len(),
                        depth,
                    });
                }
            }
            EventKind::ArrayClose | EventKind::InlineTableClose => {
                let mut open = self
                    .open
                    .pop()
                    .ok_or_else(|| syntax(span.start(), "unexpected closing delimiter"))?;
                open.node.span.end = range(span)?.end;
                self.value(open.node)?;
            }
            EventKind::Comment | EventKind::Newline => {
                let mut error = None;
                if event.kind() == EventKind::Comment {
                    raw()?.decode_comment(&mut error);
                } else {
                    raw()?.decode_newline(&mut error);
                }
                if let Some(e) = error {
                    return Err(invalid(&e));
                }
            }
            EventKind::Error => return Err(syntax(span.start(), "invalid TOML expression")),
            _ => (),
        }
        Ok(())
    }
    fn diagnostic_pointer(&self) -> Option<String> {
        use super::PathPart;
        let mut pointer = String::new();
        let mut table = self.root.as_table_like()?;
        for index in &self.path {
            let (key, node) = table.entries.get(*index)?;
            PathPart::Key(&key.name).append(&mut pointer)?;
            table = if let Kind::Tables(rows) = &node.kind {
                PathPart::Index(rows.len().checked_sub(1)?).append(&mut pointer)?;
                rows.last()?.as_table_like()?
            } else {
                node.as_table_like()?
            };
        }
        let mut base = 0;
        for open in &self.open {
            for key in self.keys.get(base..open.keys)? {
                PathPart::Key(&key.name).append(&mut pointer)?;
            }
            if let Kind::Array(items) = &open.node.kind {
                PathPart::Index(items.len()).append(&mut pointer)?;
            }
            base = open.keys;
        }
        for key in self.keys.get(base..)? {
            PathPart::Key(&key.name).append(&mut pointer)?;
        }
        Some(pointer)
    }

    fn batch(
        &mut self,
        tokens: &[Token],
        depth: u32,
        location: &mut Option<Location<'_>>,
    ) -> Result<()> {
        let mut failure = None;
        let mut grammar = None;
        let mut exceeded = None;
        // The push parser has no break signal. Stop both receivers on a
        // resource failure, even if grammar recovery emits more diagnostics.
        let stopped = Cell::new(false);
        parse_document(
            tokens,
            &mut RecursionGuard::new(
                &mut |event: Event| {
                    if failure.is_some() {
                        return;
                    }
                    // Capture before the event consumes pending keys or attaches an
                    // array item; a key event first contributes its decoded name.
                    let locate = location.as_ref().is_some_and(|target| {
                        event.span().end() > target.byte
                            && !matches!(event.kind(), EventKind::Comment | EventKind::Newline)
                    });
                    let key = event.kind() == EventKind::SimpleKey;
                    if locate && !key && let Some(target) = location.take() {
                        *target.pointer = self.diagnostic_pointer();
                    }
                    if let Err(error) = self.event(event) {
                        stopped.set(error.disposition != Disposition::InvalidInput);
                        failure = Some(error);
                    }
                    if locate && key && let Some(target) = location.take() {
                        *target.pointer = self.diagnostic_pointer();
                    }
                },
                depth,
            ),
            &mut |error: ParseError| {
                if stopped.get() {
                    return;
                }
                if error.description() == "cannot recurse further; max recursion depth met" {
                    exceeded.get_or_insert(error.unexpected().map_or(0, |s| s.start()));
                } else {
                    grammar.get_or_insert(error);
                }
            },
        );
        if let Some(error) = failure.take_if(|_| stopped.get()) {
            return Err(error);
        }
        if let Some(offset) = exceeded {
            return Err(crate::source::exceeded(
                "depth",
                "TOML lexical nesting",
                u64::from(depth) + 1,
                u64::from(depth),
                regen_core::Quantity::Levels,
            )
            .at(offset));
        }
        if let Some(e) = grammar {
            return Err(invalid(&e));
        }
        if let Some(e) = failure {
            return Err(e);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Frame {
    Array,
    BeforeKey,
    Key,
    BeforeValue,
    Value,
}

/// Scan quoted text to its closing delimiter even on malformed input. The
/// grammar lexer recovers an unterminated single-line string at the newline;
/// that must not change which delimiter owns a lexical depth refusal.
fn quoted_end(bytes: &[u8], start: usize, quote: u8, budget: &Budget<'_>) -> Result<usize> {
    let triple = bytes.get(start..start + 3) == Some(&[quote; 3]);
    let mut at = start + if triple { 3 } else { 1 };
    while let Some(&b) = bytes.get(at) {
        if at.is_multiple_of(4096) {
            budget.cancelled()?;
        }
        if quote == b'"' && b == b'\\' {
            at += 2;
        } else if b == quote && !triple {
            return Ok(at + 1);
        } else if b == quote && bytes.get(at..at + 3) == Some(&[quote; 3]) {
            at += 3;
            while bytes.get(at) == Some(&quote) {
                at += 1;
            }
            return Ok(at);
        } else {
            at += 1;
        }
    }
    Ok(bytes.len())
}

/// The key, equals sign and value of an inline pair start on one line.
/// Delay reporting a split until the lexical depth scan has succeeded.
fn preflight(source: &str, budget: &Budget<'_>) -> Result<()> {
    let bytes = source.as_bytes();
    let mut frames = [Frame::Array; 64];
    let mut depth = 0usize;
    let mut split = None;
    let mut at = 0;
    while let Some(&b) = bytes.get(at) {
        if at.is_multiple_of(4096) {
            budget.cancelled()?;
        }
        let current = depth.checked_sub(1).and_then(|i| frames.get_mut(i));
        let mut key = false;
        if let Some(frame) = current {
            match b {
                b'\r' | b'\n' if matches!(frame, Frame::Key | Frame::BeforeValue) => {
                    split.get_or_insert(at);
                }
                b',' if !matches!(frame, Frame::Array) => *frame = Frame::BeforeKey,
                b'=' if matches!(frame, Frame::Key) => *frame = Frame::BeforeValue,
                b' ' | b'\t' | b'\r' | b'\n' | b'#' | b']' | b'}' => (),
                _ => match frame {
                    Frame::BeforeKey => *frame = Frame::Key,
                    Frame::BeforeValue => *frame = Frame::Value,
                    _ => (),
                },
            }
            key = matches!(frame, Frame::Key);
        }
        match b {
            b'#' => {
                while let Some(&c) = bytes.get(at) {
                    if c == b'\n' || (c == b'\r' && bytes.get(at + 1) == Some(&b'\n')) {
                        break;
                    }
                    if at.is_multiple_of(4096) {
                        budget.cancelled()?;
                    }
                    at += 1;
                }
            }
            b'"' | b'\'' => {
                let end = quoted_end(bytes, at, b, budget)?;
                if key
                    && let Some(raw) = source.get(at..end)
                    && let Some(offset) = raw.find(['\r', '\n'])
                {
                    split.get_or_insert(at + offset);
                }
                at = end;
            }
            b'[' | b'{' => {
                budget
                    .depth(depth as u64 + 1, "TOML lexical nesting")
                    .map_err(|e| e.at(at))?;
                let frame = frames.get_mut(depth).ok_or_else(|| {
                    crate::source::exceeded(
                        "depth",
                        "TOML lexical nesting",
                        depth as u64 + 1,
                        64,
                        regen_core::Quantity::Levels,
                    )
                    .at(at)
                })?;
                *frame = if b == b'{' {
                    Frame::BeforeKey
                } else {
                    Frame::Array
                };
                depth += 1;
                at += 1;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                at += 1;
            }
            _ => at += 1,
        }
    }
    if let Some(offset) = split {
        return Err(Error::invalid(
            "toml_inline_pair_layout",
            "inline table key, equals sign and value must start on the same physical line",
        )
        .at(offset));
    }
    Ok(())
}

pub(super) fn parse<'s>(source: &'s str, depth: u32, budget: &mut Budget<'_>) -> Result<Node<'s>> {
    parse_located(source, depth, budget, None)
}

pub(super) fn diagnostic_pointer(
    source: &str,
    depth: u32,
    budget: &mut Budget<'_>,
    byte: usize,
) -> Option<String> {
    let mut pointer = None;
    // The rejection is already known. This read only identifies the path at
    // the provider's byte offset and stops if the additional read is refused.
    let parsed = parse_located(
        source,
        depth,
        budget,
        Some(Location {
            byte,
            pointer: &mut pointer,
        }),
    );
    if parsed.is_err_and(|error| error.disposition != Disposition::InvalidInput) {
        return None;
    }
    pointer
}

fn parse_located<'s>(
    source: &'s str,
    depth: u32,
    budget: &mut Budget<'_>,
    mut location: Option<Location<'_>>,
) -> Result<Node<'s>> {
    if let Err(error) = preflight(source, budget)
        && (error.code != "toml_inline_pair_layout" || location.is_none())
    {
        return Err(error);
    }
    let span = range(Span::new_unchecked(0, source.len()))?;
    let root = Node::table(Form::Header, span, budget)?;
    let source = Source::new(source);
    let mut reader = Reader {
        source,
        budget,
        root,
        header: Span::new_unchecked(0, 0),
        reordered: false,
        path: Vec::new(),
        depth: 0,
        keys: Vec::new(),
        open: Vec::new(),
    };
    let mut tokens = Vec::new();
    let mut level = 0usize;
    for (count, token) in reader.source.lex().enumerate() {
        if count.is_multiple_of(4096) {
            reader.budget.cancelled()?;
        }
        match token.kind() {
            TokenKind::LeftSquareBracket | TokenKind::LeftCurlyBracket => level += 1,
            TokenKind::RightSquareBracket | TokenKind::RightCurlyBracket => {
                level = level.saturating_sub(1);
            }
            _ => (),
        }
        grow(&mut tokens, reader.budget, 64, "TOML parser storage")?;
        tokens.push(token);
        // A top-level newline completes an expression. Keep token spans relative
        // to the original source and reuse the buffer across batches.
        if tokens.len() >= 1024 && level == 0 && token.kind() == TokenKind::Newline {
            reader.batch(&tokens, depth, &mut location)?;
            tokens.clear();
        }
    }
    reader.batch(&tokens, depth, &mut location)?;
    let scratch = tokens.capacity() * size_of::<Token>()
        + reader.keys.capacity() * size_of::<Key<'_>>()
        + reader.path.capacity() * size_of::<usize>()
        + reader.open.capacity() * size_of::<Open<'_>>();
    drop((tokens, reader.keys, reader.path, reader.open));
    reader.budget.release(scratch);
    if reader.reordered {
        table_mut(&mut reader.root)?.order(reader.budget)?;
    }
    Ok(reader.root)
}
