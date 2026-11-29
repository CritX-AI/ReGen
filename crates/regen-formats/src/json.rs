// SPDX-License-Identifier: Apache-2.0
use regen_core::{Error, Result, contracts::Limits};
use std::{borrow::Cow, cmp::Ordering, ops::Range};

#[derive(Debug)]
pub struct Document<'a> {
    source: &'a str,
    root: Node<'a>,
    digest: String,
    storage_bytes: u64,
}
#[derive(Debug)]
pub struct Node<'a> {
    pub kind: Kind<'a>,
    pub span: Range<usize>,
    pub occurrence: u64,
    source: &'a str,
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
impl<'a> Document<'a> {
    pub fn parse(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        Self::parse_with_cancel(bytes, limits, &regen_core::NeverCancel)
    }
    pub fn parse_with_cancel(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn regen_core::Cancellation,
    ) -> Result<Self> {
        crate::source::check_cancel(cancel)?;
        limits.validate()?;
        if bytes.len() as u64 > limits.stream_bytes
            || bytes.len() as u64 > limits.input_resource_bytes
            || bytes.len() as u64 > limits.memory_bytes
        {
            return Err(Error::limit("JSON input bytes"));
        }
        let source = std::str::from_utf8(bytes)
            .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
        if source.starts_with('\u{feff}') {
            return Err(Error::invalid("bom", "UTF-8 BOM is not admitted").at(0));
        }
        let mut parser = Parser {
            source,
            at: 0,
            count: 0,
            memory: bytes.len() as u64,
            limits,
            cancel,
        };
        parser.charge(64 + std::mem::size_of::<Node<'_>>())?;
        let root = parser.value(0)?;
        parser.ws()?;
        if parser.at != bytes.len() {
            return Err(parser.error("trailing bytes after JSON value"));
        }
        Ok(Self {
            source,
            root,
            digest: regen_core::sha256(bytes),
            storage_bytes: parser.memory,
        })
    }
    pub fn root(&self) -> &Node<'a> {
        &self.root
    }
    pub fn source(&self) -> &'a str {
        self.source
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn storage_bytes(&self) -> u64 {
        self.storage_bytes
    }
    pub fn raw(&self, node: &Node<'_>) -> Result<&'a str> {
        if !std::ptr::eq(self.source, node.source) {
            return Err(Error::invalid(
                "span_identity",
                "node belongs to another captured source",
            ));
        }
        self.source
            .get(node.span.clone())
            .ok_or_else(|| Error::invalid("span", "node outside document"))
    }
}
impl<'a> Node<'a> {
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
struct Parser<'s, 'l> {
    source: &'s str,
    at: usize,
    count: u64,
    memory: u64,
    limits: &'l Limits,
    cancel: &'l dyn regen_core::Cancellation,
}
impl<'s> Parser<'s, '_> {
    fn error(&self, message: &str) -> Error {
        Error::invalid("json_syntax", message).at(self.at)
    }
    fn charge(&mut self, n: usize) -> Result<()> {
        self.memory = self
            .memory
            .checked_add(n as u64)
            .ok_or_else(|| Error::limit("JSON memory arithmetic"))?;
        if self.memory > self.limits.memory_bytes {
            return Err(Error::limit("JSON view storage"));
        }
        Ok(())
    }
    // Admit the replacement allocation while the old buffer is still live.
    // Retaining this peak charge is conservative across nested decoding.
    fn reserve<T>(&mut self, values: &mut Vec<T>) -> Result<()> {
        if values.len() < values.capacity() {
            return Ok(());
        }
        let capacity = values.capacity().saturating_mul(2).max(4);
        let bytes = capacity
            .checked_mul(std::mem::size_of::<T>())
            .ok_or_else(|| Error::limit("JSON capacity arithmetic"))?;
        self.charge(bytes)?;
        values
            .try_reserve_exact(capacity - values.len())
            .map_err(|_| Error::limit("JSON allocation"))?;
        if values.capacity() > capacity {
            self.charge(
                (values.capacity() - capacity)
                    .checked_mul(std::mem::size_of::<T>())
                    .ok_or_else(|| Error::limit("JSON allocation arithmetic"))?,
            )?;
        }
        Ok(())
    }
    fn ws(&mut self) -> Result<()> {
        while self
            .source
            .as_bytes()
            .get(self.at)
            .is_some_and(|b| b" \r\n\t".contains(b))
        {
            if self.at.is_multiple_of(4096) {
                crate::source::check_cancel(self.cancel)?;
            }
            self.at += 1;
        }
        Ok(())
    }
    fn take(&mut self, byte: u8) -> bool {
        if self.source.as_bytes().get(self.at) == Some(&byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn string(&mut self) -> Result<(Cow<'s, str>, Range<usize>)> {
        let start = self.at;
        if !self.take(b'"') {
            return Err(self.error("expected string"));
        }
        let mut escaped = false;
        loop {
            if self.at.is_multiple_of(4096) {
                crate::source::check_cancel(self.cancel)?;
            }
            let b = *self
                .source
                .as_bytes()
                .get(self.at)
                .ok_or_else(|| self.error("unterminated string"))?;
            self.at += 1;
            match b {
                b'"' => break,
                0..=31 => return Err(self.error("unescaped control in string")),
                b'\\' => {
                    escaped = true;
                    let c = *self
                        .source
                        .as_bytes()
                        .get(self.at)
                        .ok_or_else(|| self.error("unfinished escape"))?;
                    self.at += 1;
                    if c == b'u' {
                        for _ in 0..4 {
                            if !self
                                .source
                                .as_bytes()
                                .get(self.at)
                                .is_some_and(u8::is_ascii_hexdigit)
                            {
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
        let value = if escaped {
            let raw = &self.source[start + 1..self.at - 1];
            self.charge(raw.len())?;
            let mut decoded = String::new();
            decoded
                .try_reserve_exact(raw.len())
                .map_err(|_| Error::limit("JSON string allocation"))?;
            if decoded.capacity() > raw.len() {
                self.charge(decoded.capacity() - raw.len())?;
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
            Cow::Owned(decoded)
        } else {
            Cow::Borrowed(&self.source[start + 1..self.at - 1])
        };
        Ok((value, span))
    }
    fn value(&mut self, depth: u64) -> Result<Node<'s>> {
        crate::source::check_cancel(self.cancel)?;
        self.ws()?;
        if depth > self.limits.depth {
            return Err(Error::limit("JSON depth"));
        }
        self.count += 1;
        if self.count > self.limits.units {
            return Err(Error::limit("JSON value count"));
        }
        // Container backing capacities, decoded strings and digest storage are
        // charged separately, before allocation; scalar lexemes stay borrowed.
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
            Some(b'[') => {
                self.at += 1;
                self.ws()?;
                let mut values = Vec::new();
                if !self.take(b']') {
                    loop {
                        self.reserve(&mut values)?;
                        values.push(self.value(depth + 1)?);
                        self.ws()?;
                        if self.take(b']') {
                            break;
                        }
                        if !self.take(b',') {
                            return Err(self.error("expected comma or array end"));
                        }
                    }
                }
                Kind::Array(values)
            }
            Some(b'{') => {
                self.at += 1;
                self.ws()?;
                let mut members = Vec::<Member<'s>>::new();
                let mut keys = Vec::new();
                if !self.take(b'}') {
                    loop {
                        self.ws()?;
                        let (key, key_span) = self.string()?;
                        self.reserve(&mut members)?;
                        self.reserve(&mut keys)?;
                        // Deterministic fingerprints avoid cloning decoded keys.
                        // A collision always falls back to exact decoded equality.
                        use std::hash::{Hash, Hasher};
                        let mut hash = std::hash::DefaultHasher::new();
                        key.as_ref().hash(&mut hash);
                        let fingerprint = hash.finish();
                        if keys.contains(&fingerprint) && members.iter().any(|m| m.key == key) {
                            return Err(Error::invalid(
                                "duplicate_key",
                                format!("duplicate object member {key}"),
                            )
                            .at(key_span.start));
                        }
                        keys.push(fingerprint);
                        self.ws()?;
                        if !self.take(b':') {
                            return Err(self.error("expected colon"));
                        }
                        let value = self.value(depth + 1)?;
                        members.push(Member {
                            key,
                            key_span,
                            value,
                        });
                        self.ws()?;
                        if self.take(b'}') {
                            break;
                        }
                        if !self.take(b',') {
                            return Err(self.error("expected comma or object end"));
                        }
                    }
                }
                Kind::Object(members)
            }
            Some(b'-' | b'0'..=b'9') => {
                self.take(b'-');
                if !self.take(b'0') {
                    if !self
                        .source
                        .as_bytes()
                        .get(self.at)
                        .is_some_and(|b| (b'1'..=b'9').contains(b))
                    {
                        return Err(self.error("expected number digit"));
                    }
                    self.digits();
                }
                if self.take(b'.') {
                    let p = self.at;
                    self.digits();
                    if p == self.at {
                        return Err(self.error("missing fraction digits"));
                    }
                }
                if self.take(b'e') || self.take(b'E') {
                    if !self.take(b'+') {
                        self.take(b'-');
                    }
                    let p = self.at;
                    self.digits();
                    if p == self.at {
                        return Err(self.error("missing exponent digits"));
                    }
                }
                Kind::Number(&self.source[start..self.at])
            }
            _ => return Err(self.error("expected JSON value")),
        };
        Ok(Node {
            kind,
            span: start..self.at,
            occurrence,
            source: self.source,
        })
    }
    fn digits(&mut self) {
        while self
            .source
            .as_bytes()
            .get(self.at)
            .is_some_and(u8::is_ascii_digit)
        {
            self.at += 1;
        }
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
    let length = (out.len() as u64)
        .checked_add(data.len() as u64)
        .filter(|n| *n <= maximum)
        .ok_or_else(|| Error::limit("serialized output bytes"))?;
    if length > out.capacity() as u64 {
        let capacity = length
            .max((out.capacity() as u64).saturating_mul(2))
            .min(maximum);
        let capacity = usize::try_from(capacity)
            .map_err(|_| Error::limit("serialized output platform capacity"))?;
        out.try_reserve_exact(capacity - out.len())
            .map_err(|_| Error::limit("serialized output allocation"))?;
        if out.capacity() as u64 > maximum {
            return Err(Error::limit("serialized output capacity"));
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
            append(self.out, bytes, self.maximum)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(&mut Writer { out, maximum }, value).map_err(|e| {
        if e.is_io() {
            Error::limit("serialized output bytes")
        } else {
            Error::invalid("json_string", e.to_string())
        }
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
