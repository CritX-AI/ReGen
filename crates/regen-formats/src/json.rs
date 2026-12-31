// SPDX-License-Identifier: Apache-2.0
use crate::{
    json_support::{self, KeyIndex},
    source::{Budget, Quantity, Refusal},
};
use regen_core::{Error, Result, contracts::Limits};
use std::{borrow::Cow, cmp::Ordering, ops::Range, sync::OnceLock};

#[derive(Debug)]
pub struct Document<'a> {
    source: &'a str,
    root: Node<'a>,
    // Computed on first use: a plain conversion never asks for it.
    digest: OnceLock<String>,
    storage_bytes: u64,
}
#[derive(Debug)]
pub struct Node<'a> {
    pub kind: Kind<'a>,
    pub span: Range<usize>,
    pub occurrence: u64,
}
#[derive(Debug)]
pub enum Kind<'a> {
    Null,
    Bool(bool),
    Number(&'a str),
    String(Cow<'a, str>),
    Array(Vec<Node<'a>>),
    Object(Vec<Member<'a>>),
}
#[derive(Debug)]
pub struct Member<'a> {
    pub key: Cow<'a, str>,
    pub key_span: Range<usize>,
    pub value: Node<'a>,
}
/// What the parser charges its storage as, in every refusal of the memory budget.
const STORAGE: &str = "JSON view storage";
impl<'a> Document<'a> {
    pub fn parse(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        Self::parse_with_cancel(bytes, limits, &regen_core::NeverCancel)
    }
    pub fn parse_with_cancel(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn regen_core::Cancellation,
    ) -> Result<Self> {
        let mut budget = Budget::new(limits, cancel, 0)?;
        Self::parse_tree(bytes, &mut budget, false)
    }
    #[cfg(feature = "jsonl")]
    pub(crate) fn parse_record(bytes: &'a [u8], budget: &mut Budget<'_>) -> Result<Self> {
        Self::parse_tree(bytes, budget, true)
    }
    fn parse_tree(bytes: &'a [u8], budget: &mut Budget<'_>, record: bool) -> Result<Self> {
        let held = budget.charged();
        let mut parser = Parser::open(bytes, budget, record)?;
        let root = parser.value(0)?;
        parser.end()?;
        // The scratch stacks go with the parser; what remains charged is the input and the tree.
        let Parser {
            source,
            budget,
            values,
            members,
            ..
        } = parser;
        budget.release(scratch_bytes(&values) + scratch_bytes(&members));
        Ok(Self {
            source,
            root,
            digest: OnceLock::new(),
            storage_bytes: budget.charged() - held,
        })
    }
    pub fn root(&self) -> &Node<'a> {
        &self.root
    }
    #[cfg(any(feature = "requirements", feature = "foundation"))]
    pub(crate) fn into_root(self) -> Node<'a> {
        self.root
    }
    pub fn source(&self) -> &'a str {
        self.source
    }
    /// The SHA-256 of the parsed bytes, computed when it is first asked for.
    pub fn digest(&self) -> &str {
        self.digest
            .get_or_init(|| regen_core::sha256(self.source.as_bytes()))
    }
    /// The bytes the input and the parsed view hold, as charged against the memory budget.
    pub fn storage_bytes(&self) -> u64 {
        self.storage_bytes
    }
    pub fn raw(&self, node: &Node<'_>) -> Result<&'a str> {
        if !self.holds(node) {
            return Err(Error::invalid(
                "span_identity",
                "node belongs to another captured source",
            ));
        }
        self.source
            .get(node.span.clone())
            .ok_or_else(|| Error::invalid("span", "node outside document"))
    }
    /// Whether `node` is one of this document's own nodes (by address, not by value).
    fn holds(&self, node: &Node<'_>) -> bool {
        let wanted = std::ptr::from_ref(node).cast::<()>();
        let mut pending = vec![&self.root];
        while let Some(current) = pending.pop() {
            if std::ptr::from_ref(current).cast::<()>() == wanted {
                return true;
            }
            match &current.kind {
                Kind::Array(values) => pending.extend(values.iter()),
                Kind::Object(members) => pending.extend(members.iter().map(|m| &m.value)),
                _ => (),
            }
        }
        false
    }
}
/// Check the JSON grammar and limits without allocating a tree. A document can fit this check but
/// exceed the budget for a retained tree.
///
/// # Errors
///
/// As [`Document::parse_with_cancel`], except that no storage for a tree is charged.
pub fn check(bytes: &[u8], limits: &Limits, cancel: &dyn regen_core::Cancellation) -> Result<()> {
    stream(bytes, limits, cancel, None, 0)
}
/// Read one JSON document and write it in the native spelling into `output`, as [`Value::write_json`] writes
/// its parsed tree, without building the tree. A document that does not fit in `maximum` output bytes is
/// read to its end, so that a refusal of its syntax comes first, and is then refused for its output.
pub(crate) fn stream(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn regen_core::Cancellation,
    output: Option<&mut Vec<u8>>,
    maximum: u64,
) -> Result<()> {
    stream_with(bytes, limits, cancel, output, maximum, &mut |_, _| Ok(()))
}
/// Offsets from the JSON writer, delivered in document order. A container
/// opens before its children and closes with the two end offsets.
pub(crate) enum Event {
    Open {
        object: bool,
        input: usize,
        output: usize,
    },
    Close {
        input: usize,
        output: usize,
    },
    Leaf {
        kind: u8,
        input: Range<usize>,
        output: Range<usize>,
        same: bool,
    },
}
pub(crate) fn stream_with(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn regen_core::Cancellation,
    output: Option<&mut Vec<u8>>,
    maximum: u64,
    rows: &mut impl FnMut(Event, &mut Budget<'_>) -> Result<()>,
) -> Result<()> {
    let mut budget = Budget::new(limits, cancel, 0)?;
    let mut parser = Parser::open(bytes, &mut budget, false)?;
    let mut output = Output {
        buffer: output,
        maximum,
        refused: None,
    };
    parser.stream(0, &mut output, rows)?;
    parser.end()?;
    output.refused.map_or(Ok(()), Err)
}
/// Where a streamed document is written; a write that is refused is kept and the document read on.
struct Output<'o> {
    buffer: Option<&'o mut Vec<u8>>,
    maximum: u64,
    refused: Option<Error>,
}
impl Output<'_> {
    fn len(&self) -> usize {
        self.buffer.as_ref().map_or(0, |v| v.len())
    }
    fn leaf(&self, kind: u8, source: &str, input: Range<usize>, before: usize) -> Event {
        let output = before..self.len();
        let same = self
            .buffer
            .as_ref()
            .and_then(|bytes| bytes.get(output.clone()))
            .is_some_and(|bytes| Some(bytes) == source.as_bytes().get(input.clone()));
        Event::Leaf {
            kind,
            input,
            output,
            same,
        }
    }
    fn put(&mut self, data: &[u8], budget: &mut Budget<'_>) {
        let Some(buffer) = self.buffer.as_deref_mut() else {
            return;
        };
        if self.refused.is_some() {
            return;
        }
        let needed = buffer.len().saturating_add(data.len());
        if needed as u64 > self.maximum {
            self.refused = Some(crate::source::output_exceeded(needed as u64, self.maximum));
            return;
        }
        let old = buffer.capacity();
        if needed > old {
            // Both allocations can be live during a reallocation.
            let available = budget.limits.memory_bytes - budget.charged();
            let wanted = old
                .saturating_mul(2)
                .min(usize::try_from(available.min(self.maximum)).unwrap_or(usize::MAX))
                .max(needed);
            if let Err(error) = budget.reserve_buffer(
                buffer,
                wanted,
                "JSON output storage",
                "serialized output allocation",
            ) {
                self.refused = Some(error);
                return;
            }
        }
        buffer.extend_from_slice(data);
    }
    fn string(&mut self, text: &str, budget: &mut Budget<'_>) {
        struct Writer<'a, 'o, 'l>(&'a mut Output<'o>, &'a mut Budget<'l>);
        impl std::io::Write for Writer<'_, '_, '_> {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.put(bytes, self.1);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        if self.buffer.is_none() || self.refused.is_some() {
            return;
        }
        if let Err(error) = serde_json::to_writer(Writer(self, budget), text) {
            self.refused = Some(Error::invalid("json_string", error.to_string()));
        }
    }
}
impl<'s, 'b, 'l> Parser<'s, 'b, 'l> {
    /// Admit `bytes` as one JSON text under `limits` and charge the input it borrows.
    fn open(bytes: &'s [u8], budget: &'b mut Budget<'l>, record: bool) -> Result<Self> {
        let limits = budget.limits;
        let length = bytes.len() as u64;
        let (ceiling, allowed) = if limits.input_resource_bytes < limits.stream_bytes {
            ("input_resource_bytes", limits.input_resource_bytes)
        } else {
            ("stream_bytes", limits.stream_bytes)
        };
        if length > allowed || length > limits.memory_bytes {
            let (limit, allowed) = if length > allowed {
                (ceiling, allowed)
            } else {
                ("memory_bytes", limits.memory_bytes)
            };
            return Err(Refusal {
                limit,
                what: "JSON input bytes",
                observed: length,
                allowed,
                quantity: Quantity::Bytes,
                exact: true,
            }
            .record());
        }
        if !record {
            budget.charge_named(bytes.len(), "JSON input bytes")?;
        }
        let source = std::str::from_utf8(bytes)
            .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
        if source.starts_with('\u{feff}') {
            return Err(Error::invalid("bom", "UTF-8 BOM is not admitted").at(0));
        }
        let parser = Parser {
            source,
            at: 0,
            record,
            count: 0,
            limits,
            budget,
            values: Vec::new(),
            members: Vec::new(),
            names: Vec::new(),
        };
        parser
            .budget
            .charge_named(64 + size_of::<Node<'_>>(), STORAGE)?;
        Ok(parser)
    }
    /// Nothing but whitespace may follow the document.
    fn end(&mut self) -> Result<()> {
        self.ws()?;
        if self.at != self.source.len() {
            return Err(self.error("trailing bytes after JSON value"));
        }
        Ok(())
    }
}
/// The bytes a scratch stack's buffer holds.
fn scratch_bytes<T>(values: &Vec<T>) -> usize {
    values.capacity() * size_of::<T>()
}
impl<'a> Node<'a> {
    #[cfg(all(feature = "requirements", feature = "jsonl"))]
    /// A node of a table's own source text; its span addresses `source`.
    pub(crate) fn table_node(source: &'a str, kind: Kind<'a>, span: Range<usize>) -> Self {
        let _ = source;
        Self {
            kind,
            span,
            occurrence: 0,
        }
    }
    #[cfg(all(feature = "requirements", feature = "jsonl"))]
    pub(crate) fn relocate(&mut self, source: &'a str, base: usize) {
        // A node keeps no reference to its source text: only its spans move.
        let _ = source;
        self.span = self.span.start + base..self.span.end + base;
        match &mut self.kind {
            Kind::Object(members) => {
                for member in members {
                    member.key_span = member.key_span.start + base..member.key_span.end + base;
                    member.value.relocate(source, base);
                }
            }
            Kind::Array(nodes) => {
                for node in nodes {
                    node.relocate(source, base);
                }
            }
            _ => {}
        }
    }
    pub fn boolean(&self) -> Result<bool> {
        if let Kind::Bool(value) = self.kind {
            Ok(value)
        } else {
            Err(Error::invalid("type", "expected boolean").at(self.span.start))
        }
    }
    pub fn string(&self) -> Result<&str> {
        if let Kind::String(s) = &self.kind {
            Ok(s)
        } else {
            Err(Error::invalid("type", "expected string").at(self.span.start))
        }
    }
    pub fn array(&self) -> Result<&[Node<'a>]> {
        if let Kind::Array(v) = &self.kind {
            Ok(v)
        } else {
            Err(Error::invalid("type", "expected array").at(self.span.start))
        }
    }
    pub fn object(&self) -> Result<&[Member<'a>]> {
        if let Kind::Object(v) = &self.kind {
            Ok(v)
        } else {
            Err(Error::invalid("type", "expected object").at(self.span.start))
        }
    }
    /// None is absent, and is never confused with a present Kind::Null.
    pub fn get(&self, key: &str) -> Option<&Node<'a>> {
        if let Kind::Object(v) = &self.kind {
            v.iter().find(|m| m.key == key).map(|m| &m.value)
        } else {
            None
        }
    }
    pub fn field(&self, key: &str) -> Result<&Node<'a>> {
        self.get(key).ok_or_else(|| {
            Error::invalid("missing_field", format!("missing field {key}")).at(self.span.start)
        })
    }
    pub fn closed(&self, fields: &[&str]) -> Result<()> {
        let members = self.object()?;
        if members.len() != fields.len()
            || members.iter().any(|m| !fields.contains(&m.key.as_ref()))
        {
            return Err(Error::invalid(
                "closed_object",
                format!("expected exactly: {}", fields.join(", ")),
            )
            .at(self.span.start));
        }
        Ok(())
    }
    pub fn constant(&self, expected: &str) -> Result<()> {
        if self.string()? != expected {
            return Err(
                Error::invalid("constant", format!("expected {expected}")).at(self.span.start)
            );
        }
        Ok(())
    }
    pub fn integer(&self, maximum: u64) -> Result<u64> {
        let Kind::Number(s) = self.kind else {
            return Err(Error::invalid(
                "integer",
                "expected bounded unsigned integer",
            ));
        };
        regen_core::unsigned_integer_token(s, maximum)
    }
}
struct Parser<'s, 'b, 'l> {
    source: &'s str,
    at: usize,
    count: u64,
    limits: &'l Limits,
    record: bool,
    budget: &'b mut Budget<'l>,
    // Scratch stacks of the open containers' children: a closed container takes its own as one exact
    // allocation, so a one-element array holds one node and not the four of a growing vector.
    values: Vec<Node<'s>>,
    members: Vec<Member<'s>>,
    // A streamed document keeps the member names of its open objects alone, for the duplicate check.
    names: Vec<Cow<'s, str>>,
}
fn allocation(error: &std::collections::TryReserveError) -> Error {
    json_support::allocation(error, "JSON allocation")
}
impl<'s> Parser<'s, '_, '_> {
    fn error(&self, message: &str) -> Error {
        Error::invalid("json_syntax", message).at(self.at)
    }
    /// Make room for one more element on a scratch stack, charging the larger buffer before it is
    /// allocated and releasing the smaller one after it was freed.
    fn grow<T>(budget: &mut Budget<'_>, values: &mut Vec<T>) -> Result<()> {
        if values.len() < values.capacity() {
            return Ok(());
        }
        let old = scratch_bytes(values);
        let capacity = values.capacity().saturating_mul(2).max(16);
        let bytes = capacity
            .checked_mul(size_of::<T>())
            .ok_or_else(|| Error::limit("JSON capacity arithmetic"))?;
        budget.charge_named(bytes, STORAGE)?;
        values
            .try_reserve_exact(capacity - values.len())
            .map_err(|error| allocation(&error))?;
        if scratch_bytes(values) > bytes {
            budget.charge_named(scratch_bytes(values) - bytes, STORAGE)?;
        }
        budget.release(old);
        Ok(())
    }
    /// Move the elements above `start` of a scratch stack into one allocation of exactly their number.
    fn take<T>(budget: &mut Budget<'_>, scratch: &mut Vec<T>, start: usize) -> Result<Vec<T>> {
        let count = scratch.len() - start;
        let mut values = Vec::new();
        if count == 0 {
            return Ok(values);
        }
        budget.charge_named(count * size_of::<T>(), STORAGE)?;
        values
            .try_reserve_exact(count)
            .map_err(|error| allocation(&error))?;
        if values.capacity() > count {
            budget.charge_named((values.capacity() - count) * size_of::<T>(), STORAGE)?;
        }
        values.extend(scratch.drain(start..));
        Ok(values)
    }
    fn ws(&mut self) -> Result<()> {
        let bytes = self.source.as_bytes();
        while bytes
            .get(self.at)
            .is_some_and(|b| matches!(b, b' ' | b'\r' | b'\n' | b'\t'))
        {
            if self.at.is_multiple_of(4096) {
                self.budget.cancelled()?;
            }
            self.at += 1;
        }
        Ok(())
    }
    fn take_byte(&mut self, byte: u8) -> bool {
        if self.source.as_bytes().get(self.at) == Some(&byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn string(&mut self) -> Result<(Cow<'s, str>, Range<usize>)> {
        let start = self.at;
        if !self.take_byte(b'"') {
            return Err(self.error("expected string"));
        }
        let bytes = self.source.as_bytes();
        let mut escaped = false;
        loop {
            // Ordinary bytes need no decision each: skip a run of them at once, then decide on the
            // byte that ends it exactly as for any other.
            let run = bytes
                .get(self.at..)
                .unwrap_or_default()
                .iter()
                .take(1 << 16)
                .position(|&b| b == b'"' || b == b'\\' || b < 0x20);
            if let Some(length) = run {
                self.at += length;
            } else {
                self.at = (self.at + (1 << 16)).min(bytes.len());
                self.budget.cancelled()?;
                if self.at < bytes.len() {
                    continue;
                }
            }
            let b = *bytes
                .get(self.at)
                .ok_or_else(|| self.error("unterminated string"))?;
            self.at += 1;
            match b {
                b'"' => break,
                0..=31 => return Err(self.error("unescaped control in string")),
                b'\\' => {
                    escaped = true;
                    let c = *bytes
                        .get(self.at)
                        .ok_or_else(|| self.error("unfinished escape"))?;
                    self.at += 1;
                    if c == b'u' {
                        for _ in 0..4 {
                            if !bytes.get(self.at).is_some_and(u8::is_ascii_hexdigit) {
                                return Err(self.error("invalid Unicode escape"));
                            }
                            self.at += 1;
                        }
                    } else if !b"\"\\/bfnrt".contains(&c) {
                        return Err(self.error("invalid escape"));
                    }
                }
                _ => (),
            }
        }
        let span = start..self.at;
        if !escaped {
            self.budget.scalar(self.at - start - 2, "JSON scalar")?;
        }
        let value = if escaped {
            Cow::Owned(self.decode(start)?)
        } else {
            Cow::Borrowed(&self.source[start + 1..self.at - 1])
        };
        Ok((value, span))
    }
    /// The decoded text of the escaped string that began at `start` and ended before `self.at`.
    fn decode(&mut self, start: usize) -> Result<String> {
        let raw = &self.source[start + 1..self.at - 1];
        self.budget.charge_named(raw.len(), STORAGE)?;
        let mut decoded = String::new();
        decoded
            .try_reserve_exact(raw.len())
            .map_err(|error| json_support::allocation(&error, "JSON string allocation"))?;
        if decoded.capacity() > raw.len() {
            self.budget
                .charge_named(decoded.capacity() - raw.len(), STORAGE)?;
        }
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                decoded.push(c);
                continue;
            }
            let c = chars
                .next()
                .ok_or_else(|| self.error("unfinished escape"))?;
            decoded.push(match c {
                '"' => '"',
                '\\' => '\\',
                '/' => '/',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'u' => {
                    let mut unit = 0u32;
                    for _ in 0..4 {
                        unit = unit * 16
                            + chars
                                .next()
                                .and_then(|c| c.to_digit(16))
                                .ok_or_else(|| self.error("invalid Unicode escape"))?;
                    }
                    let scalar = if (0xd800..=0xdbff).contains(&unit) {
                        if chars.next() != Some('\\') || chars.next() != Some('u') {
                            return Err(self.error("unpaired high surrogate"));
                        }
                        let mut low = 0u32;
                        for _ in 0..4 {
                            low = low * 16
                                + chars
                                    .next()
                                    .and_then(|c| c.to_digit(16))
                                    .ok_or_else(|| self.error("invalid low surrogate"))?;
                        }
                        if !(0xdc00..=0xdfff).contains(&low) {
                            return Err(self.error("invalid low surrogate"));
                        }
                        0x10000 + ((unit - 0xd800) << 10) + low - 0xdc00
                    } else {
                        unit
                    };
                    char::from_u32(scalar)
                        .ok_or_else(|| self.error("invalid Unicode scalar escape"))?
                }
                _ => return Err(self.error("invalid escape")),
            });
        }
        self.budget.scalar(decoded.len(), "JSON scalar")?;
        Ok(decoded)
    }
    fn value(&mut self, depth: u64) -> Result<Node<'s>> {
        self.ws()?;
        // Checks cancellation too.
        self.budget.depth(depth, "JSON depth")?;
        self.count += 1;
        if self.count > self.limits.units {
            return Err(crate::source::exceeded(
                "units",
                "JSON value count",
                self.count,
                self.limits.units,
                Quantity::Records,
            ));
        }
        // Container backing capacities, decoded strings and the scratch stacks are charged before
        // allocation; scalar lexemes stay borrowed.
        let occurrence = self.count - 1;
        let start = self.at;
        let kind = match self.source.as_bytes().get(self.at).copied() {
            Some(b'n') => {
                self.literal("null")?;
                Kind::Null
            }
            Some(b't') => {
                self.literal("true")?;
                Kind::Bool(true)
            }
            Some(b'f') => {
                self.literal("false")?;
                Kind::Bool(false)
            }
            Some(b'"') => Kind::String(self.string()?.0),
            Some(b'[') => Kind::Array(self.array(depth)?),
            Some(b'{') => Kind::Object(self.object(depth)?),
            Some(b'-' | b'0'..=b'9') => Kind::Number(self.number(start)?),
            _ => return Err(self.error("expected JSON value")),
        };
        Ok(Node {
            kind,
            span: start..self.at,
            occurrence,
        })
    }
    fn array(&mut self, depth: u64) -> Result<Vec<Node<'s>>> {
        self.at += 1;
        self.ws()?;
        let first = self.values.len();
        if !self.take_byte(b']') {
            loop {
                Self::grow(self.budget, &mut self.values)?;
                let value = self.value(depth + 1)?;
                self.values.push(value);
                self.ws()?;
                if self.take_byte(b']') {
                    break;
                }
                if !self.take_byte(b',') {
                    return Err(self.error("expected comma or array end"));
                }
            }
        }
        Self::take(self.budget, &mut self.values, first)
    }
    fn object(&mut self, depth: u64) -> Result<Vec<Member<'s>>> {
        self.at += 1;
        self.ws()?;
        let first = self.members.len();
        let mut names = KeyIndex::default();
        if !self.take_byte(b'}') {
            loop {
                self.ws()?;
                if self.record && depth == 0 {
                    self.budget.fields(
                        (self.members.len() - first + 1) as u64,
                        "JSON Lines fields per record",
                    )?;
                }
                let (key, key_span) = self.string()?;
                Self::grow(self.budget, &mut self.members)?;
                let earlier = self.members.get(first..).unwrap_or_default();
                // Without an index every earlier name is compared; with one, only a name whose
                // fingerprint was seen before.
                if names.seen(&key, self.budget, STORAGE)?.unwrap_or(true)
                    && earlier.iter().any(|m| m.key == key)
                {
                    return Err(Error::invalid(
                        "duplicate_key",
                        format!("duplicate object member {}", crate::source::sample(&key)),
                    )
                    .at(key_span.start));
                }
                if names.full(earlier.len() + 1) {
                    names.index(
                        earlier.len() + 1,
                        earlier.iter().map(|m| m.key.as_ref()).chain([key.as_ref()]),
                        self.budget,
                        STORAGE,
                    )?;
                }
                self.ws()?;
                if !self.take_byte(b':') {
                    return Err(self.error("expected colon"));
                }
                let value = self.value(depth + 1)?;
                self.members.push(Member {
                    key,
                    key_span,
                    value,
                });
                self.ws()?;
                if self.take_byte(b'}') {
                    break;
                }
                if !self.take_byte(b',') {
                    return Err(self.error("expected comma or object end"));
                }
            }
        }
        names.release(self.budget);
        Self::take(self.budget, &mut self.members, first)
    }
    /// Read one value as [`Parser::value`] does and write it to `out`, keeping nothing of it once written
    /// but the names of the objects that are still open.
    fn stream(
        &mut self,
        depth: u64,
        out: &mut Output<'_>,
        rows: &mut impl FnMut(Event, &mut Budget<'_>) -> Result<()>,
    ) -> Result<()> {
        self.ws()?;
        // Checks cancellation too.
        self.budget.depth(depth, "JSON depth")?;
        self.count += 1;
        if self.count > self.limits.units {
            return Err(crate::source::exceeded(
                "units",
                "JSON value count",
                self.count,
                self.limits.units,
                Quantity::Records,
            ));
        }
        let start = self.at;
        let before = out.len();
        let token = self.source.as_bytes().get(self.at).copied();
        match token {
            Some(b'n') => {
                self.literal("null")?;
                out.put(b"null", self.budget);
            }
            Some(b't') => {
                self.literal("true")?;
                out.put(b"true", self.budget);
            }
            Some(b'f') => {
                self.literal("false")?;
                out.put(b"false", self.budget);
            }
            Some(b'"') => {
                let (text, _) = self.string()?;
                out.string(&text, self.budget);
                self.forget(text);
            }
            Some(open @ (b'[' | b'{')) => {
                rows(
                    Event::Open {
                        object: open == b'{',
                        input: start,
                        output: before,
                    },
                    self.budget,
                )?;
                if open == b'[' {
                    self.stream_array(depth, out, rows)?;
                } else {
                    self.stream_object(depth, out, rows)?;
                }
                return rows(
                    Event::Close {
                        input: self.at,
                        output: out.len(),
                    },
                    self.budget,
                );
            }
            Some(b'-' | b'0'..=b'9') => {
                let lexeme = self.number(start)?;
                out.put(lexeme.as_bytes(), self.budget);
            }
            _ => return Err(self.error("expected JSON value")),
        }
        rows(
            out.leaf(
                token.ok_or_else(|| self.error("expected JSON value"))?,
                self.source,
                start..self.at,
                before,
            ),
            self.budget,
        )
    }
    /// Return the charge of a decoded string that was freed.
    fn forget(&mut self, text: Cow<'s, str>) {
        if let Cow::Owned(text) = text {
            self.budget.release(text.capacity());
        }
    }
    fn stream_array(
        &mut self,
        depth: u64,
        out: &mut Output<'_>,
        rows: &mut impl FnMut(Event, &mut Budget<'_>) -> Result<()>,
    ) -> Result<()> {
        self.at += 1;
        self.ws()?;
        out.put(b"[", self.budget);
        if !self.take_byte(b']') {
            let mut first = true;
            loop {
                if !first {
                    out.put(VALUE_SEPARATOR, self.budget);
                }
                first = false;
                self.stream(depth + 1, out, rows)?;
                self.ws()?;
                if self.take_byte(b']') {
                    break;
                }
                if !self.take_byte(b',') {
                    return Err(self.error("expected comma or array end"));
                }
            }
        }
        out.put(b"]", self.budget);
        Ok(())
    }
    fn stream_object(
        &mut self,
        depth: u64,
        out: &mut Output<'_>,
        rows: &mut impl FnMut(Event, &mut Budget<'_>) -> Result<()>,
    ) -> Result<()> {
        self.at += 1;
        self.ws()?;
        out.put(b"{", self.budget);
        let first = self.names.len();
        let mut index = KeyIndex::default();
        if !self.take_byte(b'}') {
            loop {
                self.ws()?;
                let (key, key_span) = self.string()?;
                Self::grow(self.budget, &mut self.names)?;
                let earlier = self.names.get(first..).unwrap_or_default();
                // Without an index every earlier name is compared; with one, only a name whose
                // fingerprint was seen before.
                if index.seen(&key, self.budget, STORAGE)?.unwrap_or(true) && earlier.contains(&key)
                {
                    return Err(Error::invalid(
                        "duplicate_key",
                        format!("duplicate object member {}", crate::source::sample(&key)),
                    )
                    .at(key_span.start));
                }
                if index.full(earlier.len() + 1) {
                    index.index(
                        earlier.len() + 1,
                        earlier.iter().map(AsRef::as_ref).chain([key.as_ref()]),
                        self.budget,
                        STORAGE,
                    )?;
                }
                self.ws()?;
                if !self.take_byte(b':') {
                    return Err(self.error("expected colon"));
                }
                if self.names.len() > first {
                    out.put(VALUE_SEPARATOR, self.budget);
                }
                let before = out.len();
                out.string(&key, self.budget);
                rows(out.leaf(b'k', self.source, key_span, before), self.budget)?;
                out.put(NAME_SEPARATOR, self.budget);
                self.stream(depth + 1, out, rows)?;
                self.names.push(key);
                self.ws()?;
                if self.take_byte(b'}') {
                    break;
                }
                if !self.take_byte(b',') {
                    return Err(self.error("expected comma or object end"));
                }
            }
        }
        index.release(self.budget);
        let decoded: usize = self
            .names
            .drain(first..)
            .map(|name| match name {
                Cow::Owned(name) => name.capacity(),
                Cow::Borrowed(_) => 0,
            })
            .sum();
        self.budget.release(decoded);
        out.put(b"}", self.budget);
        Ok(())
    }
    fn number(&mut self, start: usize) -> Result<&'s str> {
        self.take_byte(b'-');
        if !self.take_byte(b'0') {
            if !self
                .source
                .as_bytes()
                .get(self.at)
                .is_some_and(|b| (b'1'..=b'9').contains(b))
            {
                return Err(self.error("expected number digit"));
            }
            self.digits()?;
        }
        if self.take_byte(b'.') {
            let p = self.at;
            self.digits()?;
            if p == self.at {
                return Err(self.error("missing fraction digits"));
            }
        }
        if self.take_byte(b'e') || self.take_byte(b'E') {
            if !self.take_byte(b'+') {
                self.take_byte(b'-');
            }
            let p = self.at;
            self.digits()?;
            if p == self.at {
                return Err(self.error("missing exponent digits"));
            }
        }
        self.budget.scalar(self.at - start, "JSON scalar")?;
        Ok(&self.source[start..self.at])
    }
    fn digits(&mut self) -> Result<()> {
        let bytes = self.source.as_bytes();
        while bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
            if self.at.is_multiple_of(4096) {
                self.budget.cancelled()?;
            }
            self.at += 1;
        }
        Ok(())
    }
    fn literal(&mut self, value: &str) -> Result<()> {
        if !self.source[self.at..].starts_with(value) {
            return Err(self.error("invalid literal"));
        }
        self.at += value.len();
        Ok(())
    }
}

/// A transformation borrows original subtrees; copying a selected subtree does
/// not clone its strings, number lexemes, member keys, or descendants.
#[derive(Debug)]
pub enum Value<'a> {
    Source(&'a Node<'a>),
    Array(Vec<Value<'a>>),
    Object(Vec<(Cow<'a, str>, Value<'a>)>),
}
impl<'a> Value<'a> {
    pub fn field(&self, key: &str) -> Option<&Self> {
        if let Self::Object(v) = self {
            v.iter().find(|(k, _)| k == key).map(|(_, v)| v)
        } else {
            None
        }
    }
    pub fn write_json(&self, out: &mut Vec<u8>, maximum: u64) -> Result<()> {
        fn node(out: &mut Vec<u8>, value: &Node<'_>, maximum: u64) -> Result<()> {
            match &value.kind {
                Kind::Null => append(out, b"null", maximum),
                Kind::Bool(b) => append(out, if *b { b"true" } else { b"false" }, maximum),
                Kind::Number(s) => append(out, s.as_bytes(), maximum),
                Kind::String(s) => write_string(out, s, maximum),
                Kind::Array(v) => {
                    append(out, b"[", maximum)?;
                    for (i, v) in v.iter().enumerate() {
                        if i > 0 {
                            append(out, VALUE_SEPARATOR, maximum)?;
                        }
                        node(out, v, maximum)?;
                    }
                    append(out, b"]", maximum)
                }
                Kind::Object(v) => {
                    append(out, b"{", maximum)?;
                    for (i, m) in v.iter().enumerate() {
                        if i > 0 {
                            append(out, VALUE_SEPARATOR, maximum)?;
                        }
                        write_string(out, &m.key, maximum)?;
                        append(out, NAME_SEPARATOR, maximum)?;
                        node(out, &m.value, maximum)?;
                    }
                    append(out, b"}", maximum)
                }
            }
        }
        match self {
            Self::Source(v) => node(out, v, maximum),
            Self::Array(v) => {
                append(out, b"[", maximum)?;
                for (i, v) in v.iter().enumerate() {
                    if i > 0 {
                        append(out, VALUE_SEPARATOR, maximum)?;
                    }
                    v.write_json(out, maximum)?;
                }
                append(out, b"]", maximum)
            }
            Self::Object(v) => {
                append(out, b"{", maximum)?;
                for (i, (k, v)) in v.iter().enumerate() {
                    if i > 0 {
                        append(out, VALUE_SEPARATOR, maximum)?;
                    }
                    write_string(out, k, maximum)?;
                    append(out, NAME_SEPARATOR, maximum)?;
                    v.write_json(out, maximum)?;
                }
                append(out, b"}", maximum)
            }
        }
    }
}

/// The one native JSON spelling: no insignificant whitespace between tokens,
/// and strings escaped by `write_string`. `Value::write_json` and every native
/// conversion into JSON write these, so JSON produced by formatting and JSON
/// produced by a conversion are byte-identical for equal values.
pub const VALUE_SEPARATOR: &[u8] = b",";
pub const NAME_SEPARATOR: &[u8] = b":";
fn append(out: &mut Vec<u8>, data: &[u8], maximum: u64) -> Result<()> {
    let length = (out.len() as u64).saturating_add(data.len() as u64);
    if length > maximum {
        return Err(crate::source::output_exceeded(length, maximum));
    }
    if length > out.capacity() as u64 {
        let capacity = length
            .max((out.capacity() as u64).saturating_mul(2))
            .min(maximum);
        let capacity = usize::try_from(capacity)
            .map_err(|_| Error::limit("serialized output platform capacity"))?;
        out.try_reserve_exact(capacity - out.len())
            .map_err(|_| Error::limit("serialized output allocation"))?;
        if out.capacity() as u64 > maximum {
            return Err(crate::source::exceeded(
                "output_bytes",
                "serialized output capacity",
                out.capacity() as u64,
                maximum,
                Quantity::Bytes,
            ));
        }
    }
    out.extend_from_slice(data);
    Ok(())
}
/// One JSON string or member name in the native spelling, within `maximum`
/// total output bytes.
pub fn write_string(out: &mut Vec<u8>, value: &str, maximum: u64) -> Result<()> {
    struct Writer<'a> {
        out: &'a mut Vec<u8>,
        maximum: u64,
    }
    impl std::io::Write for Writer<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            append(self.out, bytes, self.maximum).map_err(std::io::Error::other)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(&mut Writer { out, maximum }, value).map_err(|e| {
        std::io::Error::from(e)
            .downcast::<Error>()
            .unwrap_or_else(|error| Error::invalid("json_string", error.to_string()))
    })
}

/// Arbitrary-length decimal exponent. Digits are little endian; no f64 or
/// exponent truncation, including for exponent strings beyond machine integers.
#[derive(Debug, Eq, PartialEq)]
struct Integer {
    negative: bool,
    digits: Vec<u8>,
}
impl Integer {
    fn parse(s: &str) -> Self {
        let negative = s.starts_with('-');
        let s = s.trim_start_matches(['+', '-']);
        let mut digits: Vec<_> = s.bytes().rev().map(|b| b - b'0').collect();
        while digits.last() == Some(&0) {
            digits.pop();
        }
        Self {
            negative: negative && !digits.is_empty(),
            digits,
        }
    }
    fn add_small(&mut self, n: i64) {
        let other = Self::parse(&n.to_string());
        if self.negative == other.negative {
            let mut carry = 0;
            for i in 0..self.digits.len().max(other.digits.len()) {
                if i == self.digits.len() {
                    self.digits.push(0);
                }
                let sum = self.digits[i] + other.digits.get(i).copied().unwrap_or(0) + carry;
                self.digits[i] = sum % 10;
                carry = sum / 10;
            }
            if carry != 0 {
                self.digits.push(carry);
            }
        } else {
            let cmp = self.abs_cmp(&other);
            let (large, small, sign) = if cmp == Ordering::Less {
                (&other.digits, &self.digits, other.negative)
            } else {
                (&self.digits, &other.digits, self.negative)
            };
            let mut result = Vec::with_capacity(large.len());
            let mut borrow = 0i16;
            for (i, d) in large.iter().enumerate() {
                let mut digit = *d as i16 - small.get(i).copied().unwrap_or(0) as i16 - borrow;
                borrow = if digit < 0 {
                    digit += 10;
                    1
                } else {
                    0
                };
                result.push(digit as u8);
            }
            while result.last() == Some(&0) {
                result.pop();
            }
            self.digits = result;
            self.negative = sign && !self.digits.is_empty();
        }
    }
    fn abs_cmp(&self, other: &Self) -> Ordering {
        self.digits
            .len()
            .cmp(&other.digits.len())
            .then_with(|| self.digits.iter().rev().cmp(other.digits.iter().rev()))
    }
}
impl Ord for Integer {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.negative, other.negative) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (true, true) => self.abs_cmp(other).reverse(),
            _ => self.abs_cmp(other),
        }
    }
}
impl PartialOrd for Integer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
#[derive(Debug)]
pub struct Decimal {
    negative: bool,
    digits: Vec<u8>,
    magnitude: Integer,
}
impl PartialEq for Decimal {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Decimal {}
impl Decimal {
    /// Call only on a token from a validated Document.
    pub fn from_token(token: &str) -> Self {
        let negative = token.starts_with('-');
        let s = token.trim_start_matches('-');
        let (coefficient, exponent) = s.split_once(['e', 'E']).unwrap_or((s, "0"));
        let fraction = coefficient.split_once('.').map_or(0, |(_, f)| f.len());
        let mut digits: Vec<_> = coefficient
            .bytes()
            .filter(|b| *b != b'.')
            .map(|b| b - b'0')
            .collect();
        let leading = digits.iter().position(|d| *d != 0).unwrap_or(digits.len());
        digits.drain(..leading);
        let mut magnitude = Integer::parse(exponent);
        magnitude.add_small(digits.len() as i64 - fraction as i64);
        while digits.last() == Some(&0) {
            digits.pop();
        }
        Self {
            negative,
            digits,
            magnitude,
        }
    }
}
impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.negative != other.negative {
            return if self.negative {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        let cmp = if self.digits.is_empty() || other.digits.is_empty() {
            self.digits
                .is_empty()
                .cmp(&other.digits.is_empty())
                .reverse()
        } else {
            self.magnitude.cmp(&other.magnitude).then_with(|| {
                self.digits
                    .iter()
                    .copied()
                    .chain(std::iter::repeat(0))
                    .zip(other.digits.iter().copied().chain(std::iter::repeat(0)))
                    .take(self.digits.len().max(other.digits.len()))
                    .map(|(a, b)| a.cmp(&b))
                    .find(|c| *c != Ordering::Equal)
                    .unwrap_or(Ordering::Equal)
            })
        };
        if self.negative { cmp.reverse() } else { cmp }
    }
}
impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
