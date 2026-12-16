// SPDX-License-Identifier: Apache-2.0
//! Stylesheet compaction: the tokenizer of CSS Syntax Level 3, section 4, with
//! comments tracked.
//!
//! Removed: comments (except `/*!`, `@license` and `@preserve` comments, and a
//! comment whose removal would join its neighbours into other tokens); the
//! whitespace at the start and end; whitespace next to `{`, `}` and `;` outside
//! parentheses and brackets, next to `,`, and next to the delimiters `>` and
//! `~` (not between one of them and `=`); whitespace next to a colon at the top
//! level of a leaf block (a `{}` block containing no `{`); and the last `;`
//! before a `}` where the token before it is not `;` either. Every other
//! whitespace run of two or more bytes becomes one space.
//!
//! Never touched: whitespace next to `(` (also after a function token, which
//! ends with it), `)`, and the delimiters `+`, `-` and `!`; everything from the colon of a custom property
//! to the end of its declaration; an `@charset` rule at the start and the
//! byte order mark; strings, urls, numbers, names and escapes.
//!
//! Files kept unchanged: a bad string or bad url, a comment naming a source
//! map, a string, url or comment not closed before the end, and bytes that are
//! not UTF-8.
use super::{
    Budget, Construct, Difference, DifferenceKind, Edits, Exhausted, Joined, Outcome, Replacement,
    Source, Unchanged, admit, notes, outcome,
};
use regen_core::contracts::Limits;
use std::{iter::Peekable, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Whitespace,
    Comment,
    Ident,
    Function,
    AtKeyword,
    Hash,
    String,
    BadString,
    Url,
    BadUrl,
    Delim(u8),
    Number,
    Percentage,
    Dimension,
    Cdo,
    Cdc,
    Colon,
    Semicolon,
    Comma,
    OpenBracket,
    CloseBracket,
    OpenParen,
    CloseParen,
    OpenBrace,
    CloseBrace,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
    /// A string, url or comment that the end of the input closed.
    open: bool,
}

const fn is_newline(byte: Option<u8>) -> bool {
    matches!(byte, Some(b'\n' | b'\r' | 0x0C))
}

const fn is_whitespace(byte: Option<u8>) -> bool {
    matches!(byte, Some(b'\n' | b'\r' | 0x0C | b'\t' | b' '))
}

/// An ident-start code point. Every byte of a non-ASCII code point counts, and
/// NUL, which the input stream reads as U+FFFD.
const fn is_name_start(byte: Option<u8>) -> bool {
    matches!(
        byte,
        Some(b'a'..=b'z' | b'A'..=b'Z' | b'_' | 0 | 0x80..=0xFF)
    )
}

const fn is_name(byte: Option<u8>) -> bool {
    is_name_start(byte) || matches!(byte, Some(b'0'..=b'9' | b'-'))
}

const fn is_digit(byte: Option<u8>) -> bool {
    matches!(byte, Some(b'0'..=b'9'))
}

const fn is_hex(byte: Option<u8>) -> bool {
    matches!(byte, Some(b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F'))
}

/// A backslash that starts an escape: not followed by a newline.
fn valid_escape<S: Source + ?Sized>(s: &S, i: usize) -> bool {
    s.at(i) == Some(b'\\') && !is_newline(s.at(i + 1))
}

fn starts_name<S: Source + ?Sized>(s: &S, i: usize) -> bool {
    match s.at(i) {
        Some(b'-') => {
            is_name_start(s.at(i + 1)) || s.at(i + 1) == Some(b'-') || valid_escape(s, i + 1)
        }
        Some(b'\\') => valid_escape(s, i),
        byte => is_name_start(byte),
    }
}

fn starts_number<S: Source + ?Sized>(s: &S, i: usize) -> bool {
    match s.at(i) {
        Some(b'+' | b'-') => {
            is_digit(s.at(i + 1)) || (s.at(i + 1) == Some(b'.') && is_digit(s.at(i + 2)))
        }
        Some(b'.') => is_digit(s.at(i + 1)),
        byte => is_digit(byte),
    }
}

/// Consumes an escape whose backslash is at `i - 1`; returns the end.
fn escape<S: Source + ?Sized>(s: &S, i: usize) -> usize {
    if !is_hex(s.at(i)) {
        return if s.at(i).is_some() { i + 1 } else { i };
    }
    let mut j = i;
    while j < i + 6 && is_hex(s.at(j)) {
        j += 1;
    }
    if s.at(j) == Some(b'\r') && s.at(j + 1) == Some(b'\n') {
        j + 2
    } else if is_whitespace(s.at(j)) {
        j + 1
    } else {
        j
    }
}

fn name<S: Source + ?Sized>(s: &S, mut i: usize) -> usize {
    loop {
        if is_name(s.at(i)) {
            i += 1;
        } else if valid_escape(s, i) {
            i = escape(s, i + 1);
        } else {
            return i;
        }
    }
}

/// Matches an ASCII prefix of an identifier, consuming CSS escapes and their
/// optional whitespace terminator. The returned offset is after the prefix.
fn name_prefix<S: Source + ?Sized>(s: &S, mut i: usize, prefix: &[u8]) -> Option<usize> {
    for &expected in prefix {
        let mut byte = s.at(i)?;
        i += 1;
        if byte == b'\\' {
            let end = escape(s, i);
            if is_hex(s.at(i)) {
                let mut value = 0u32;
                while i < end && is_hex(s.at(i)) {
                    value = value * 16 + char::from(s.at(i)?).to_digit(16)?;
                    i += 1;
                }
                byte = u8::try_from(value).ok()?;
            } else {
                byte = s.at(i)?;
            }
            i = end;
        }
        if !byte.eq_ignore_ascii_case(&expected) {
            return None;
        }
    }
    Some(i)
}

fn numeric<S: Source + ?Sized>(s: &S, i: usize) -> (Kind, usize) {
    let mut j = i;
    if matches!(s.at(j), Some(b'+' | b'-')) {
        j += 1;
    }
    while is_digit(s.at(j)) {
        j += 1;
    }
    if s.at(j) == Some(b'.') && is_digit(s.at(j + 1)) {
        j += 1;
        while is_digit(s.at(j)) {
            j += 1;
        }
    }
    if matches!(s.at(j), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(s.at(j + 1), Some(b'+' | b'-')));
        if is_digit(s.at(j + 1 + sign)) {
            j += 1 + sign;
            while is_digit(s.at(j)) {
                j += 1;
            }
        }
    }
    if starts_name(s, j) {
        (Kind::Dimension, name(s, j))
    } else if s.at(j) == Some(b'%') {
        (Kind::Percentage, j + 1)
    } else {
        (Kind::Number, j)
    }
}

fn string<S: Source + ?Sized>(s: &S, i: usize, quote: u8) -> Token {
    let mut j = i + 1;
    loop {
        match s.at(j) {
            None => return token(Kind::String, i, j, true),
            Some(b) if b == quote => return token(Kind::String, i, j + 1, false),
            Some(b'\n' | b'\r' | 0x0C) => return token(Kind::BadString, i, j, false),
            Some(b'\\') => match s.at(j + 1) {
                None => j += 1,
                Some(b'\r') if s.at(j + 2) == Some(b'\n') => j += 3,
                Some(b'\n' | b'\r' | 0x0C) => j += 2,
                Some(_) => j = escape(s, j + 1),
            },
            Some(_) => j += 1,
        }
    }
}

const fn is_non_printable(byte: u8) -> bool {
    matches!(byte, 0..=8 | 0x0B | 0x0E..=0x1F | 0x7F)
}

fn url<S: Source + ?Sized>(s: &S, start: usize, i: usize) -> Token {
    let mut j = i;
    while is_whitespace(s.at(j)) {
        j += 1;
    }
    loop {
        match s.at(j) {
            Some(b')') => return token(Kind::Url, start, j + 1, false),
            None => return token(Kind::Url, start, j, true),
            Some(b'\n' | b'\r' | 0x0C | b'\t' | b' ') => {
                while is_whitespace(s.at(j)) {
                    j += 1;
                }
                match s.at(j) {
                    Some(b')') => return token(Kind::Url, start, j + 1, false),
                    None => return token(Kind::Url, start, j, true),
                    Some(_) => return bad_url(s, start, j),
                }
            }
            Some(b) if matches!(b, b'"' | b'\'' | b'(') || is_non_printable(b) => {
                return bad_url(s, start, j);
            }
            Some(b'\\') => {
                if valid_escape(s, j) {
                    j = escape(s, j + 1);
                } else {
                    return bad_url(s, start, j);
                }
            }
            Some(_) => j += 1,
        }
    }
}

fn bad_url<S: Source + ?Sized>(s: &S, start: usize, mut j: usize) -> Token {
    loop {
        match s.at(j) {
            Some(b')') => return token(Kind::BadUrl, start, j + 1, false),
            None => return token(Kind::BadUrl, start, j, false),
            Some(_) if valid_escape(s, j) => j = escape(s, j + 1),
            Some(_) => j += 1,
        }
    }
}

fn ident_like<S: Source + ?Sized>(s: &S, i: usize) -> Token {
    let j = name(s, i);
    if s.at(j) != Some(b'(') {
        return token(Kind::Ident, i, j, false);
    }
    if name_prefix(s, i, b"url") != Some(j) {
        return token(Kind::Function, i, j + 1, false);
    }
    let mut k = j + 1;
    while is_whitespace(s.at(k)) && is_whitespace(s.at(k + 1)) {
        k += 1;
    }
    let quoted = |byte: Option<u8>| matches!(byte, Some(b'"' | b'\''));
    if quoted(s.at(k)) || (is_whitespace(s.at(k)) && quoted(s.at(k + 1))) {
        token(Kind::Function, i, j + 1, false)
    } else {
        url(s, i, j + 1)
    }
}

const fn token(kind: Kind, start: usize, end: usize, open: bool) -> Token {
    Token {
        kind,
        start,
        end,
        open,
    }
}

/// The token starting at `i`, or `None` at the end.
fn next<S: Source + ?Sized>(s: &S, i: usize) -> Option<Token> {
    let single = |kind| Some(token(kind, i, i + 1, false));
    match s.at(i)? {
        b'/' if s.at(i + 1) == Some(b'*') => {
            let mut j = i + 2;
            loop {
                match s.at(j) {
                    None => return Some(token(Kind::Comment, i, j, true)),
                    Some(b'*') if s.at(j + 1) == Some(b'/') => {
                        return Some(token(Kind::Comment, i, j + 2, false));
                    }
                    Some(_) => j += 1,
                }
            }
        }
        b'\n' | b'\r' | 0x0C | b'\t' | b' ' => {
            let mut j = i + 1;
            while is_whitespace(s.at(j)) {
                j += 1;
            }
            Some(token(Kind::Whitespace, i, j, false))
        }
        quote @ (b'"' | b'\'') => Some(string(s, i, quote)),
        b'#' if is_name(s.at(i + 1)) || valid_escape(s, i + 1) => {
            Some(token(Kind::Hash, i, name(s, i + 1), false))
        }
        b'(' => single(Kind::OpenParen),
        b')' => single(Kind::CloseParen),
        b'[' => single(Kind::OpenBracket),
        b']' => single(Kind::CloseBracket),
        b'{' => single(Kind::OpenBrace),
        b'}' => single(Kind::CloseBrace),
        b',' => single(Kind::Comma),
        b':' => single(Kind::Colon),
        b';' => single(Kind::Semicolon),
        b'+' | b'-' | b'.' | b'0'..=b'9' if starts_number(s, i) => {
            let (kind, end) = numeric(s, i);
            Some(token(kind, i, end, false))
        }
        b'-' if s.at(i + 1) == Some(b'-') && s.at(i + 2) == Some(b'>') => {
            Some(token(Kind::Cdc, i, i + 3, false))
        }
        b'-' if starts_name(s, i) => Some(ident_like(s, i)),
        b'<' if s.starts_with(i + 1, b"!--") => Some(token(Kind::Cdo, i, i + 4, false)),
        b'@' if starts_name(s, i + 1) => Some(token(Kind::AtKeyword, i, name(s, i + 1), false)),
        b'\\' if valid_escape(s, i) => Some(ident_like(s, i)),
        byte if is_name_start(Some(byte)) => Some(ident_like(s, i)),
        byte => single(Kind::Delim(byte)),
    }
}

/// Whether two tokens stay the same two tokens when nothing separates them.
fn apart(input: &[u8], first: Token, second: Token) -> bool {
    let punctuation = |kind| {
        matches!(
            kind,
            Kind::OpenBrace
                | Kind::CloseBrace
                | Kind::OpenParen
                | Kind::CloseParen
                | Kind::OpenBracket
                | Kind::CloseBracket
                | Kind::Comma
                | Kind::Colon
                | Kind::Semicolon
        )
    };
    // A punctuation token never grows, and no token reads backwards.
    if punctuation(first.kind) {
        return true;
    }
    if punctuation(second.kind)
        && second.kind != Kind::OpenParen
        && first.kind != Kind::Delim(b'\\')
    {
        return true;
    }
    let (Some(a), Some(b)) = (
        input.get(first.start..first.end),
        input.get(second.start..second.end),
    ) else {
        return false;
    };
    let joined = Joined {
        first: a,
        second: b,
    };
    matches!(next(&joined, 0), Some(t) if t.kind == first.kind && t.end == a.len())
        && matches!(next(&joined, a.len()), Some(t) if t.kind == second.kind && t.end == a.len() + b.len())
}

/// The whitespace and comments between two significant tokens.
#[derive(Clone, Copy, Debug)]
struct Gap {
    start: usize,
    end: usize,
    whitespace: bool,
    kept: bool,
}

impl Gap {
    const fn at(start: usize) -> Self {
        Self {
            start,
            end: start,
            whitespace: false,
            kept: false,
        }
    }
    const fn is_empty(&self) -> bool {
        self.start == self.end
    }
}

/// Reads one gap and the significant token after it; `None` at the end.
fn step(input: &[u8], from: usize) -> Result<(Gap, Option<Token>), Unchanged> {
    let mut gap = Gap::at(from);
    let mut at = from;
    loop {
        let Some(t) = next(input, at) else {
            gap.end = at;
            return Ok((gap, None));
        };
        match t.kind {
            Kind::Whitespace => gap.whitespace = true,
            Kind::Comment => {
                let bytes = input.get(t.start..t.end).unwrap_or_default();
                if t.open {
                    return Err(Unchanged::Unterminated {
                        offset: t.start,
                        construct: Construct::Comment,
                    });
                }
                // A comment that stays: `/*!`, `@license`, `@preserve`.
                let notes = notes(bytes);
                if notes.source_map {
                    return Err(Unchanged::SourceMap { offset: t.start });
                }
                gap.kept |= notes.licence;
            }
            Kind::BadString => return Err(Unchanged::BadString { offset: t.start }),
            Kind::BadUrl => return Err(Unchanged::BadUrl { offset: t.start }),
            Kind::String | Kind::Url if t.open => {
                return Err(Unchanged::Unterminated {
                    offset: t.start,
                    construct: if t.kind == Kind::String {
                        Construct::String
                    } else {
                        Construct::Url
                    },
                });
            }
            _ => {
                gap.end = t.start;
                return Ok((gap, Some(t)));
            }
        }
        at = t.end;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opened {
    Brace,
    Paren,
    Bracket,
}

/// No enclosing `{}` block.
const NO_BLOCK: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
struct Frame {
    opened: Opened,
    /// The stack index of the nearest `{}` block: this frame for a block.
    block: u32,
    /// For a block: the index of the first edit made inside it.
    mark: u32,
    /// For a block: a `{` was seen inside it, so it is not a leaf block.
    inner: bool,
    /// For a block, in the checker: the input offset of a colon removal that
    /// requires it to be a leaf block.
    leaf_needed: Option<u32>,
}

/// Where a gap may lose its whitespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Removal {
    No,
    Yes,
    /// Only while the enclosing block turns out to be a leaf block.
    Leaf,
}

/// The block structure, custom properties and the `@charset` rule: what the
/// compactor and the checker both follow along the significant tokens.
#[derive(Debug)]
struct Structure {
    stack: Vec<Frame>,
    /// Inside a custom property's value: the stack depth of its declaration.
    custom: Option<usize>,
    /// Inside the `@charset` rule at the start.
    charset: bool,
    previous: Option<Token>,
    before_previous: Option<Token>,
    /// The previous token is the `;` that ended a custom property.
    previous_ends_custom: bool,
}

impl Structure {
    const fn new() -> Self {
        Self {
            stack: Vec::new(),
            custom: None,
            charset: false,
            previous: None,
            before_previous: None,
            previous_ends_custom: false,
        }
    }

    fn top_is_block(&self) -> bool {
        self.stack
            .last()
            .is_some_and(|frame| frame.opened == Opened::Brace)
    }

    fn nearest_block(&mut self) -> Option<&mut Frame> {
        let index = self.stack.last()?.block;
        self.stack.get_mut(index as usize)
    }

    /// Whether the gap before `next` is kept byte for byte.
    fn verbatim(&self, input: &[u8], next: Option<Token>) -> bool {
        if self.charset || self.custom.is_some() {
            return true;
        }
        // The `@charset` rule keeps its position at the start.
        self.previous.is_none() && next.is_some_and(|t| is_charset(input, t))
    }

    /// Whether `next` ends the custom property value: `;` or `}` at the
    /// declaration's depth.
    fn ends_custom(&self, next: Token) -> bool {
        self.custom.is_some_and(|depth| {
            self.stack.len() == depth
                && (next.kind == Kind::Semicolon
                    || (next.kind == Kind::CloseBrace && self.top_is_block()))
        })
    }

    /// Where the whitespace between the previous token and `next` may go.
    fn removal(&self, next: Token) -> Removal {
        let Some(previous) = self.previous else {
            return Removal::Yes;
        };
        // A function token ends with its `(`: only the whitespace after it
        // is next to the parenthesis.
        let protected = |kind| {
            matches!(
                kind,
                Kind::OpenParen | Kind::CloseParen | Kind::Delim(b'+' | b'-' | b'!')
            )
        };
        if protected(previous.kind) || previous.kind == Kind::Function || protected(next.kind) {
            return Removal::No;
        }
        let combinator = |kind| matches!(kind, Kind::Delim(b'>' | b'~'));
        let equals = |kind| kind == Kind::Delim(b'=');
        if (combinator(previous.kind) && equals(next.kind))
            || (equals(previous.kind) && combinator(next.kind))
        {
            return Removal::No;
        }
        let in_block = self.stack.is_empty() || self.top_is_block();
        let hard = |kind| match kind {
            Kind::OpenBrace | Kind::CloseBrace | Kind::Semicolon => in_block,
            Kind::Comma => true,
            kind => combinator(kind),
        };
        if hard(previous.kind) || hard(next.kind) {
            return Removal::Yes;
        }
        if (previous.kind == Kind::Colon || next.kind == Kind::Colon)
            && self
                .stack
                .last()
                .is_some_and(|frame| frame.opened == Opened::Brace && !frame.inner)
        {
            return Removal::Leaf;
        }
        Removal::No
    }

    /// Whether `next`, a `}` closing a block, may take the `;` before it: the
    /// `;` ends no custom property and does not follow another `;`.
    fn drops_semicolon(&self, next: Token) -> bool {
        next.kind == Kind::CloseBrace
            && self.top_is_block()
            && self.previous.is_some_and(|t| t.kind == Kind::Semicolon)
            && !self.previous_ends_custom
            && !self
                .before_previous
                .is_some_and(|t| t.kind == Kind::Semicolon)
    }

    /// Follows `t` after its gap has been handled. Returns the first edit of
    /// the block that a `{` showed not to be a leaf block, if it was still
    /// taken for one.
    fn advance(
        &mut self,
        input: &[u8],
        t: Token,
        budget: &mut Budget,
        marks: u32,
    ) -> Result<Option<u32>, Exhausted> {
        let mut settle = None;
        let ends_custom = self.ends_custom(t);
        let block = self.stack.last().map_or(NO_BLOCK, |frame| frame.block);
        let frame = |opened, block| Frame {
            opened,
            block,
            mark: marks,
            inner: false,
            leaf_needed: None,
        };
        match t.kind {
            Kind::OpenBrace => {
                if let Some(nearest) = self.nearest_block()
                    && !nearest.inner
                {
                    nearest.inner = true;
                    settle = Some(nearest.mark);
                }
                let index = u32::try_from(self.stack.len()).map_err(|_overflow| Exhausted)?;
                budget.push(&mut self.stack, frame(Opened::Brace, index))?;
            }
            Kind::OpenParen | Kind::Function => {
                budget.push(&mut self.stack, frame(Opened::Paren, block))?;
            }
            Kind::OpenBracket => budget.push(&mut self.stack, frame(Opened::Bracket, block))?,
            Kind::CloseBrace | Kind::CloseParen | Kind::CloseBracket => {
                let closes = match t.kind {
                    Kind::CloseBrace => Opened::Brace,
                    Kind::CloseParen => Opened::Paren,
                    _ => Opened::Bracket,
                };
                if self
                    .stack
                    .last()
                    .is_some_and(|frame| frame.opened == closes)
                {
                    self.stack.pop();
                }
            }
            _ => {}
        }
        if ends_custom {
            self.custom = None;
        }
        if self.charset && t.kind == Kind::Semicolon {
            self.charset = false;
        }
        if self.previous.is_none() && is_charset(input, t) {
            self.charset = true;
        }
        // A custom property: `--name` then `:`, where a declaration can start.
        if t.kind == Kind::Colon
            && self.custom.is_none()
            && self.previous.is_some_and(|p| {
                p.kind == Kind::Ident && name_prefix(input, p.start, b"--").is_some()
            })
            && self.before_previous.is_none_or(|p| {
                matches!(p.kind, Kind::OpenBrace | Kind::Semicolon | Kind::CloseBrace)
            })
        {
            self.custom = Some(self.stack.len());
        }
        self.previous_ends_custom = ends_custom && t.kind == Kind::Semicolon;
        self.before_previous = self.previous;
        self.previous = Some(t);
        Ok(settle)
    }
}

fn is_charset(input: &[u8], t: Token) -> bool {
    t.kind == Kind::AtKeyword && input.get(t.start..t.end) == Some(b"@charset")
}

/// Compacts a stylesheet.
#[must_use]
pub fn compact(input: &[u8], limits: &Limits) -> Outcome {
    if let Err(reason) = admit(input, limits) {
        return Outcome::Unchanged(reason);
    }
    let mut budget = Budget::new(limits.memory_bytes / 4);
    let mut edits = Edits::with_capacity(&mut budget, input.len() / 8);
    match run(input, &mut budget, &mut edits) {
        Ok(()) => outcome(input, edits, budget),
        Err(Stop::Unchanged(reason)) => Outcome::Unchanged(reason),
        Err(Stop::Exhausted) => Outcome::Unchanged(Unchanged::MemoryBound {
            allowed: budget.allowed(),
        }),
    }
}

enum Stop {
    Unchanged(Unchanged),
    Exhausted,
}

impl From<Exhausted> for Stop {
    fn from(_: Exhausted) -> Self {
        Self::Exhausted
    }
}

impl From<Unchanged> for Stop {
    fn from(reason: Unchanged) -> Self {
        Self::Unchanged(reason)
    }
}

fn byte_order_mark(input: &[u8]) -> usize {
    if input.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    }
}

/// HTML elements whose text stays byte-exact, in addition to `svg` and `math`.
pub(crate) const PROTECTED_HTML: [&str; 11] = [
    "pre",
    "textarea",
    "script",
    "style",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
    "listing",
    "title",
];

/// The byte range of the first declaration that can preserve whitespace in
/// text outside a protected element. When the input cannot be read safely,
/// returns the range where the scan lost certainty instead.
#[must_use]
pub fn stylesheet_guard(input: &[u8]) -> Option<Range<usize>> {
    let bom = byte_order_mark(input);
    if bom == 0
        && let Some(label) = input.strip_prefix(b"@charset \"")
        && let Some(end) = label.windows(2).position(|pair| pair == b"\";")
        && !label
            .get(..end)
            .is_some_and(|label| label.eq_ignore_ascii_case(b"utf-8"))
    {
        return Some(0..end + 12);
    }
    whitespace_guard(input, bom, GuardRule::ROOT)
}

#[cfg(feature = "html")]
pub(crate) fn style_attribute_guard(input: &[u8]) -> Option<Range<usize>> {
    whitespace_guard(input, 0, GuardRule::ROOT.unresolved())
}

fn whitespace_guard(input: &[u8], at: usize, rule: GuardRule) -> Option<Range<usize>> {
    if let Err(error) = std::str::from_utf8(input) {
        let at = error.valid_up_to();
        return Some(at..at + 1);
    }
    if let Some(at) = input.iter().position(|&byte| matches!(byte, 0 | 0x1B)) {
        return Some(at..at + 1);
    }
    guard_block(&mut GuardTokens { input, at }, rule, 0).err()
}

/// The stylesheet tokenizer without the compactor's policy on comments or
/// recovered bad strings and URLs. Comments alone are not a descendant axis.
#[derive(Clone)]
struct GuardTokens<'a> {
    input: &'a [u8],
    at: usize,
}

impl Iterator for GuardTokens<'_> {
    type Item = (bool, Token);

    fn next(&mut self) -> Option<Self::Item> {
        let mut space = false;
        loop {
            let token = next(self.input, self.at)?;
            self.at = token.end;
            match token.kind {
                Kind::Whitespace => space = true,
                Kind::Comment if !token.open => {}
                _ => return Some((space, token)),
            }
        }
    }
}

impl Token {
    fn named(self, input: &[u8], expected: &[u8]) -> bool {
        let start = self.start + usize::from(self.kind == Kind::AtKeyword);
        let end = self.end - usize::from(self.kind == Kind::Function);
        name_prefix(input, start, expected) == Some(end)
    }
}

// Bound both nested rules and nested component values in untrusted CSS.
const GUARD_DEPTH: usize = 64;

const fn component_end(kind: Kind) -> Option<Kind> {
    match kind {
        Kind::Function | Kind::OpenParen => Some(Kind::CloseParen),
        Kind::OpenBracket => Some(Kind::CloseBracket),
        Kind::OpenBrace => Some(Kind::CloseBrace),
        _ => None,
    }
}

fn guard_component(
    tokens: &mut impl Iterator<Item = (bool, Token)>,
    opening: Token,
    end: Kind,
    depth: usize,
) -> Result<Token, Range<usize>> {
    if depth < GUARD_DEPTH {
        while let Some((_, token)) = tokens.next() {
            if token.kind == end {
                return Ok(token);
            }
            if let Some(close) = component_end(token.kind) {
                guard_component(tokens, token, close, depth + 1)?;
            }
        }
    }
    Err(opening.start..opening.end)
}

fn guard_statement(
    tokens: &mut GuardTokens<'_>,
    mut token: Token,
) -> Result<(usize, Option<Token>), Range<usize>> {
    loop {
        let end = match component_end(token.kind) {
            Some(close) => guard_component(tokens, token, close, 0)?.end,
            None if token.open => return Err(token.start..token.end),
            None => token.end,
        };
        match tokens.next() {
            Some((_, next))
                if !matches!(
                    next.kind,
                    Kind::OpenBrace | Kind::CloseBrace | Kind::Semicolon
                ) =>
            {
                token = next;
            }
            stop => return Ok((end, stop.map(|(_, token)| token))),
        }
    }
}

#[derive(Clone, Copy)]
struct GuardRule {
    nested: bool,
    resolvable: bool,
    protected: bool,
}

impl GuardRule {
    const ROOT: Self = Self {
        nested: false,
        resolvable: true,
        protected: false,
    };

    const fn unresolved(self) -> Self {
        Self {
            resolvable: false,
            protected: false,
            ..self
        }
    }

    fn qualify(self, form: Option<SelectorForm>) -> Self {
        Self {
            nested: true,
            resolvable: self.resolvable && form.is_some_and(|form| form.descendant_only),
            protected: self.resolvable
                && form
                    .is_some_and(|form| form.protected && (!self.nested || form.descendant_only)),
        }
    }

    fn at_rule(self, input: &[u8], start: Token) -> Self {
        // Other blocks, particularly @scope, cannot grant an exemption.
        if self.resolvable
            && [
                b"media" as &[u8],
                b"supports",
                b"layer",
                b"container",
                b"starting-style",
            ]
            .iter()
            .any(|name| start.named(input, name))
        {
            self
        } else {
            self.unresolved()
        }
    }
}

fn guard_block(
    tokens: &mut GuardTokens<'_>,
    rule: GuardRule,
    depth: usize,
) -> Result<(), Range<usize>> {
    while let Some((_, first)) = tokens.next() {
        match first.kind {
            Kind::CloseBrace if depth > 0 => return Ok(()),
            Kind::Semicolon | Kind::Cdo | Kind::Cdc | Kind::CloseBrace => continue,
            _ => {}
        }
        let (end, stop) = if first.kind == Kind::OpenBrace {
            (first.start, Some(first))
        } else {
            guard_statement(tokens, first)?
        };
        if let Some(open) = stop.filter(|token| token.kind == Kind::OpenBrace) {
            if depth == GUARD_DEPTH {
                return Err(open.start..open.end);
            }
            let input = tokens.input;
            let child = if first.kind == Kind::AtKeyword {
                rule.at_rule(input, first)
            } else {
                let form = selector_form(input, first.start, end, rule);
                if form.is_none()
                    && !rule.protected
                    && declaration_value(input, first, end).is_some()
                {
                    // A brace after a property may be part of an unknown value.
                    let (end, _) = guard_statement(tokens, open)?;
                    return Err(first.start..end);
                }
                rule.qualify(form)
            };
            guard_block(tokens, child, depth + 1)?;
        } else {
            if !rule.protected
                && let Some(value) = declaration_value(tokens.input, first, end)
                && !collapsing_value(value)
            {
                return Err(first.start..end);
            }
            if depth > 0 && stop.is_some_and(|token| token.kind == Kind::CloseBrace) {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn declaration_value(input: &[u8], first: Token, end: usize) -> Option<GuardTokens<'_>> {
    if first.kind != Kind::Ident
        || !(first.named(input, b"white-space") || first.named(input, b"white-space-collapse"))
    {
        return None;
    }
    let mut tokens = GuardTokens {
        input: input.get(..end)?,
        at: first.end,
    };
    (tokens.next()?.1.kind == Kind::Colon).then_some(tokens)
}

fn collapsing_value(mut value: GuardTokens<'_>) -> bool {
    let Some((_, first)) = value.next() else {
        return false;
    };
    if first.kind != Kind::Ident
        || ![
            b"normal" as &[u8],
            b"nowrap",
            b"collapse",
            b"initial",
            b"inherit",
            b"unset",
            b"revert",
            b"revert-layer",
        ]
        .iter()
        .any(|keyword| first.named(value.input, keyword))
    {
        return false;
    }
    match value.next() {
        None => true,
        Some((_, token)) if token.kind == Kind::Delim(b'!') => {
            value.next().is_some_and(|(_, token)| {
                token.kind == Kind::Ident && token.named(value.input, b"important")
            }) && value.next().is_none()
        }
        _ => false,
    }
}

#[derive(Clone, Copy)]
struct SelectorForm {
    protected: bool,
    descendant_only: bool,
}

fn selector_form(input: &[u8], start: usize, end: usize, rule: GuardRule) -> Option<SelectorForm> {
    let mut selector = Selector {
        tokens: GuardTokens {
            input: input.get(..end)?,
            at: start,
        }
        .peekable(),
        input,
        rule,
    };
    let mut form = SelectorForm {
        protected: true,
        descendant_only: true,
    };
    loop {
        let member = selector.member()?;
        form.protected &= member.protected;
        form.descendant_only &= member.descendant_only;
        match selector.tokens.next() {
            None => return Some(form),
            Some((_, token)) if token.kind == Kind::Comma => {}
            _ => return None,
        }
    }
}

struct Selector<'a> {
    tokens: Peekable<GuardTokens<'a>>,
    input: &'a [u8],
    rule: GuardRule,
}

#[derive(Default)]
struct Compound {
    anchor: bool,
    nesting: bool,
    selector_argument: bool,
}

impl Selector<'_> {
    fn member(&mut self) -> Option<SelectorForm> {
        let leading = self.axis();
        if leading.is_some() && !self.rule.nested {
            return None;
        }
        let mut descendant_only = leading.unwrap_or(true);
        // A nested selector with no `&` starts at an implicit descendant of
        // the parent. An explicit `&` can supply proof at its own position.
        let mut implicit = self.rule.protected && descendant_only;
        let mut explicit_nesting = false;
        let mut anchored = false;
        loop {
            let compound = self.compound()?;
            explicit_nesting |= compound.nesting;
            descendant_only &= !compound.selector_argument;
            implicit &= !compound.selector_argument;
            // Only a child or descendant can carry a compound's proof forward.
            anchored = !compound.selector_argument
                && (anchored || compound.anchor || compound.nesting && self.rule.protected);
            match self.tokens.peek() {
                None
                | Some((
                    _,
                    Token {
                        kind: Kind::Comma, ..
                    },
                )) => {
                    return Some(SelectorForm {
                        protected: anchored || implicit && !explicit_nesting,
                        descendant_only,
                    });
                }
                Some(&(space, _)) => match self.axis() {
                    Some(false) => {
                        descendant_only = false;
                        implicit = false;
                        anchored = false;
                    }
                    Some(true) => {}
                    None if space => {}
                    None => return None,
                },
            }
        }
    }

    /// An explicit combinator. `true` is a child, `false` is not an ancestor.
    fn axis(&mut self) -> Option<bool> {
        let (_, token) = *self.tokens.peek()?;
        match token.kind {
            Kind::Delim(b'>') => {
                self.tokens.next()?;
                Some(true)
            }
            Kind::Delim(b'+' | b'~') => {
                self.tokens.next()?;
                Some(false)
            }
            Kind::Delim(b'|') if self.column() => {
                self.tokens.next()?;
                self.tokens.next()?;
                Some(false)
            }
            _ => None,
        }
    }

    fn column(&self) -> bool {
        self.tokens
            .clone()
            .nth(1)
            .is_some_and(|(space, token)| !space && token.kind == Kind::Delim(b'|'))
    }

    /// Type or attribute name, possibly namespace-qualified. Only the name
    /// after a namespace separator may anchor a compound.
    fn qualified_name(&mut self, first: Token) -> Option<Token> {
        let name = match first.kind {
            Kind::Delim(b'|') => self.adjacent()?,
            Kind::Ident | Kind::Delim(b'*') => {
                if self
                    .tokens
                    .peek()
                    .is_some_and(|(space, token)| !space && token.kind == Kind::Delim(b'|'))
                    && !self.tokens.clone().nth(1).is_some_and(|(space, token)| {
                        !space && matches!(token.kind, Kind::Delim(b'=' | b'|'))
                    })
                {
                    self.tokens.next()?;
                    self.adjacent()?
                } else {
                    first
                }
            }
            _ => return None,
        };
        matches!(name.kind, Kind::Ident | Kind::Delim(b'*')).then_some(name)
    }

    fn adjacent(&mut self) -> Option<Token> {
        let (space, token) = self.tokens.next()?;
        (!space).then_some(token)
    }

    fn compound(&mut self) -> Option<Compound> {
        let mut proof = Compound::default();
        let (_, first) = *self.tokens.peek()?;
        let typed = matches!(first.kind, Kind::Ident | Kind::Delim(b'*' | b'|'));
        if typed {
            self.tokens.next()?;
            let name = self.qualified_name(first)?;
            let name = std::str::from_utf8(self.input.get(name.start..name.end)?).ok()?;
            proof.anchor = PROTECTED_HTML.contains(&name) || matches!(name, "svg" | "math");
        }
        let mut found = typed;
        while let Some(&(space, token)) = self.tokens.peek() {
            if found && space {
                break;
            }
            match token.kind {
                Kind::Hash if starts_name(self.input, token.start + 1) => {
                    self.tokens.next()?;
                }
                Kind::Delim(b'.') => {
                    self.tokens.next()?;
                    (self.adjacent()?.kind == Kind::Ident).then_some(())?;
                }
                Kind::OpenBracket => {
                    self.tokens.next()?;
                    self.attribute()?;
                }
                Kind::Colon => {
                    self.tokens.next()?;
                    proof.selector_argument |= self.pseudo()?;
                }
                Kind::Delim(b'&') if self.rule.nested => {
                    self.tokens.next()?;
                    proof.nesting = true;
                }
                _ => break,
            }
            found = true;
        }
        found.then_some(proof)
    }

    fn attribute(&mut self) -> Option<()> {
        let (_, first) = self.tokens.next()?;
        (self.qualified_name(first)?.kind == Kind::Ident).then_some(())?;
        let (_, operator) = self.tokens.next()?;
        match operator.kind {
            Kind::CloseBracket => return Some(()),
            Kind::Delim(b'=') => {}
            Kind::Delim(b'~' | b'|' | b'^' | b'$' | b'*') => {
                (self.adjacent()?.kind == Kind::Delim(b'=')).then_some(())?;
            }
            _ => return None,
        }
        let (_, value) = self.tokens.next()?;
        (matches!(value.kind, Kind::Ident | Kind::String) && !value.open).then_some(())?;
        let (space, mut close) = self.tokens.next()?;
        if space
            && close.kind == Kind::Ident
            && (close.named(self.input, b"i") || close.named(self.input, b"s"))
        {
            close = self.tokens.next()?.1;
        }
        (close.kind == Kind::CloseBracket).then_some(())
    }

    /// Returns whether the pseudo might take a selector argument.
    fn pseudo(&mut self) -> Option<bool> {
        let mut name = self.adjacent()?;
        if name.kind == Kind::Colon {
            name = self.adjacent()?;
        }
        match name.kind {
            Kind::Ident => return Some(false),
            Kind::Function => {}
            _ => return None,
        }
        let nth_child =
            name.named(self.input, b"nth-child") || name.named(self.input, b"nth-last-child");
        let mut selector_argument = !nth_child
            && ![
                b"dir" as &[u8],
                b"lang",
                b"state",
                b"nth-of-type",
                b"nth-last-of-type",
            ]
            .iter()
            .any(|keyword| name.named(self.input, keyword));
        while let Some((_, token)) = self.tokens.next() {
            if token.kind == Kind::CloseParen {
                return Some(selector_argument);
            }
            if let Some(close) = component_end(token.kind) {
                guard_component(&mut self.tokens, token, close, 0).ok()?;
            } else if nth_child && token.kind == Kind::Ident && token.named(self.input, b"of") {
                selector_argument = true;
            }
        }
        None
    }
}

fn run(input: &[u8], budget: &mut Budget, edits: &mut Edits) -> Result<(), Stop> {
    let mut structure = Structure::new();
    let mut at = byte_order_mark(input);
    loop {
        let (gap, next) = step(input, at)?;
        let keep = gap.kept || structure.verbatim(input, next);
        let Some(t) = next else {
            if !gap.is_empty() && !keep {
                edits.push(budget, gap.start..gap.end, Replacement::Nothing, false)?;
            }
            return Ok(());
        };
        if !keep {
            let removal = structure.removal(t);
            let apart = structure.previous.is_none_or(|p| apart(input, p, t));
            if let Some(semicolon) = structure.previous
                && structure.drops_semicolon(t)
                && removal != Removal::No
                && apart
            {
                edits.push(
                    budget,
                    semicolon.start..semicolon.end,
                    Replacement::Nothing,
                    false,
                )?;
            }
            gap_edit(budget, edits, gap, removal, apart)?;
        }
        let marks = u32::try_from(edits.len()).map_err(|_overflow| Exhausted)?;
        if let Some(mark) = structure.advance(input, t, budget, marks)? {
            edits.settle_from(mark as usize);
        }
        at = t.end;
    }
}

fn gap_edit(
    budget: &mut Budget,
    edits: &mut Edits,
    gap: Gap,
    removal: Removal,
    apart: bool,
) -> Result<(), Exhausted> {
    let range = gap.start..gap.end;
    if gap.is_empty() {
        return Ok(());
    }
    if !gap.whitespace {
        // Comments only: they go unless the neighbours would join.
        return if apart {
            edits.push(budget, range, Replacement::Nothing, false)
        } else {
            Ok(())
        };
    }
    if removal != Removal::No && apart {
        return edits.push(
            budget,
            range,
            Replacement::Nothing,
            removal == Removal::Leaf,
        );
    }
    if range.len() > 1 {
        return edits.push(budget, range, Replacement::Space, false);
    }
    Ok(())
}

/// Decides whether `output` is `input` with only the removals and shortenings
/// of the stylesheet rules: equal significant tokens apart from removed final
/// semicolons, and whitespace present between two tokens in the output exactly
/// where it was in the input, except where the rules remove it.
///
/// # Errors
///
/// The first difference outside the relation.
pub fn check(input: &[u8], output: &[u8], limits: &Limits) -> Result<(), Difference> {
    if input == output {
        return Ok(());
    }
    let differ = |input, output, kind| Difference {
        input,
        output,
        kind,
    };
    if output.len() > input.len() {
        return Err(differ(0, 0, DifferenceKind::Longer));
    }
    if admit(input, limits).is_err() {
        return Err(differ(0, 0, DifferenceKind::Unreadable));
    }
    if let Err(error) = std::str::from_utf8(output) {
        return Err(differ(0, error.valid_up_to(), DifferenceKind::Unreadable));
    }
    let bom = byte_order_mark(input);
    if byte_order_mark(output) != bom {
        return Err(differ(0, 0, DifferenceKind::Verbatim));
    }
    let mut budget = Budget::new(limits.memory_bytes / 8);
    let mut structure = Structure::new();
    let (mut at_in, mut at_out) = (bom, bom);
    loop {
        let unreadable = differ(at_in, at_out, DifferenceKind::Unreadable);
        let (gap_in, next_in) = step(input, at_in).map_err(|_overflow| unreadable)?;
        let (gap_out, next_out) = step(output, at_out).map_err(|_overflow| unreadable)?;
        let here = |kind| differ(gap_in.start, gap_out.start, kind);
        let Some(mut t_in) = next_in else {
            let keep = gap_in.kept || structure.verbatim(input, None);
            let same =
                input.get(gap_in.start..gap_in.end) == output.get(gap_out.start..gap_out.end);
            return if next_out.is_none() && (same || (!keep && gap_out.is_empty())) {
                Ok(())
            } else {
                Err(here(DifferenceKind::Token))
            };
        };
        let Some(t_out) = next_out else {
            return Err(differ(t_in.start, gap_out.end, DifferenceKind::Token));
        };
        let leaf = gap_check(input, output, &structure, gap_in, gap_out, t_in).map_err(here)?;
        if leaf && let Some(top) = structure.stack.last_mut() {
            top.leaf_needed
                .get_or_insert(u32::try_from(gap_in.start).unwrap_or(u32::MAX));
        }
        if t_in.kind == Kind::Semicolon && t_out.kind != Kind::Semicolon {
            // A removed final semicolon: the output gap stood for the gap
            // before the `;`, and the gap after it has to be removable.
            structure
                .advance(input, t_in, &mut budget, 0)
                .map_err(|_overflow| here(DifferenceKind::MemoryBound))?;
            let (after, close) = step(input, t_in.end).map_err(|_overflow| unreadable)?;
            let removable = close.is_some_and(|close| {
                structure.drops_semicolon(close)
                    && !after.kept
                    && !structure.verbatim(input, Some(close))
                    && structure.removal(close) != Removal::No
            });
            match close {
                Some(close) if removable => t_in = close,
                _ => return Err(differ(t_in.start, t_out.start, DifferenceKind::Token)),
            }
        }
        if t_in.kind != t_out.kind
            || input.get(t_in.start..t_in.end) != output.get(t_out.start..t_out.end)
        {
            return Err(differ(t_in.start, t_out.start, DifferenceKind::Token));
        }
        // A colon removal needed its block to be a leaf block.
        if t_in.kind == Kind::OpenBrace
            && let Some(offset) = structure
                .nearest_block()
                .and_then(|frame| frame.leaf_needed)
        {
            return Err(differ(
                offset as usize,
                t_out.start,
                DifferenceKind::Whitespace,
            ));
        }
        structure
            .advance(input, t_in, &mut budget, 0)
            .map_err(|_overflow| differ(t_in.start, t_out.start, DifferenceKind::MemoryBound))?;
        at_in = t_in.end;
        at_out = t_out.end;
    }
}

/// Checks the output gap before `next` against the input gap. Returns whether
/// the gap's removal holds only in a leaf block.
fn gap_check(
    input: &[u8],
    output: &[u8],
    structure: &Structure,
    gap_in: Gap,
    gap_out: Gap,
    next: Token,
) -> Result<bool, DifferenceKind> {
    let bytes_out = output.get(gap_out.start..gap_out.end);
    if input.get(gap_in.start..gap_in.end) == bytes_out {
        return Ok(false);
    }
    if gap_in.kept || structure.verbatim(input, Some(next)) {
        return Err(DifferenceKind::Verbatim);
    }
    if structure.previous.is_none() {
        return if gap_out.is_empty() {
            Ok(false)
        } else {
            Err(DifferenceKind::Whitespace)
        };
    }
    match bytes_out {
        Some(b" ") if gap_in.whitespace && gap_in.end - gap_in.start > 1 => Ok(false),
        Some(b"") if !gap_in.whitespace => Ok(false),
        Some(b"") => match structure.removal(next) {
            Removal::No => Err(DifferenceKind::Whitespace),
            Removal::Yes => Ok(false),
            Removal::Leaf => Ok(true),
        },
        _ => Err(DifferenceKind::Whitespace),
    }
}

#[test]
fn the_whitespace_guard_reports_the_first_firing_value_not_comments_or_protected_rules() {
    let declaration =
        r"WHite-\73 pace-collapse /* note */ : var(--value, {preserve-breaks}) ! IMPORTANT";
    let sheet = format!(
        "\u{FEFF}/* p {{ white-space: pre-wrap }} */ pre {{ white-space: pre }} \
         p {{ white-space: N\\6f rmal !\\69 mportant; background:url(a:b); {declaration} }} \
         q {{ white-space: break-spaces }} /*# sourceMappingURL=sheet.css.map */"
    );
    assert_eq!(
        stylesheet_guard(sheet.as_bytes()).and_then(|range| sheet.get(range)),
        Some(declaration)
    );
    assert_eq!(
        stylesheet_guard(b"p {white-space: normal} /*# sourceMappingURL=sheet.css.map */"),
        None
    );
}
