// SPDX-License-Identifier: Apache-2.0
//! Page compaction for site builds: comments and insignificant whitespace
//! removed from a parsed page, and the relation that checks the delivered page
//! against it.
//!
//! [`compact`] reads a page's parse and returns either the compacted bytes with
//! their edit list or the page unchanged with a [`Reason`]. It removes three
//! things and nothing else:
//!
//! - comments, except conditional comments (text starting `[if`, `[endif` or
//!   `<![endif]`), comments starting `!` and server-side includes (starting
//!   `#`), and only in a page that no script can read: one whose parse has no
//!   `script` element and no inline script in an attribute (an event-handler
//!   attribute, a `javascript:` URL, an `srcdoc` document);
//! - whitespace inside start and end tags: a run between the tag name and an
//!   attribute or between attributes becomes one space, a run before `>` goes,
//!   and a run before `/>` goes after a quote and becomes one space otherwise;
//! - every run of two or more spaces, tabs, line feeds and carriage returns in
//!   text outside protected elements (`pre`, `textarea`, `script`, `style`,
//!   `xmp`, `iframe`, `noembed`, `noframes`, `plaintext`, `listing`, `title`)
//!   and outside `svg` and `math`, which becomes one line feed if it held a line
//!   end and one space otherwise. This is the same rendering under
//!   `white-space: normal` and `nowrap` only, so it is skipped for the whole
//!   page when the site's stylesheets ([`Options::text_whitespace`]) or the
//!   page's own `style` elements and attributes ([`page_white_space`]) can
//!   preserve whitespace outside protected elements.
//!
//! Attribute values and quotes, character references, the doctype, names,
//! optional tags, non-ASCII whitespace and form feeds stay, and so does every
//! byte of `script` and `style` elements and of `style` and event-handler
//! attributes. Every replacement is shorter than what it replaces.
//!
//! [`relation`] decides, from the two parses alone, whether the delivered page
//! is the same tree under the stated relation; [`check`] parses the delivered
//! bytes and applies it. The relation is structural: it does not establish
//! rendering or script equivalence beyond the rules above.
use super::{AttributeToken, DomNode, HtmlDocument, LexicalToken, NodeValue, ParsePolicy};
use crate::compact::css::{PROTECTED_HTML, style_attribute_guard, stylesheet_guard};
use regen_core::{Cancellation, Result, contracts::Limits};
use serde::Serialize;
use std::ops::Range;

const HTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";
const MATHML: &str = "http://www.w3.org/1998/Math/MathML";
/// Elements whose comments stay because a browser may read them as raw text
/// include `noscript` as well as the protected elements.
const NOSCRIPT: &str = "noscript";

/// What the site build knows before it compacts a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Options {
    /// False when a staged stylesheet can preserve whitespace outside
    /// protected elements ([`stylesheet_guard`]); it then stays on every page.
    pub text_whitespace: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            text_whitespace: true,
        }
    }
}

/// The bytes an edit puts in place of its range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Replacement {
    Remove,
    Space,
    LineFeed,
    /// The single whitespace byte of a run that a removed comment joined.
    Byte(u8),
}
impl Replacement {
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Remove => b"",
            Self::Space => b" ",
            Self::LineFeed => b"\n",
            Self::Byte(byte) => std::slice::from_ref(byte),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EditKind {
    /// One or more comments, with the whitespace run they interrupted.
    Comment,
    TagWhitespace,
    TextWhitespace,
}
/// One replacement of an input byte range; the list is ordered and disjoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Edit {
    pub range: Range<usize>,
    pub replacement: Replacement,
    pub kind: EditKind,
}
/// Whether text whitespace was reduced, and if not, which guard kept it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextWhitespace {
    Reduced,
    /// [`Options::text_whitespace`] was false.
    KeptForSite,
    /// The page declares another value; the input byte range of the
    /// declaration, or of the start tag that carries it.
    KeptForPage(Range<usize>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Comments {
    Removed,
    /// The page has a script that could read them.
    KeptForScripts,
}
/// Why a page was delivered unchanged: a closed list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// No rule removes anything from this page.
    NothingToRemove,
    /// The page's parse has diagnostics, so its delivered form could not pass
    /// the strict parse.
    InputDiagnostics,
    /// The parse's token records do not cover the page in order.
    TokenLedger,
    /// The output and edit list need more than the bound allows.
    MemoryBound { needed: u64, allowed: u64 },
}
impl Reason {
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::NothingToRemove => "nothing_to_remove",
            Self::InputDiagnostics => "input_diagnostics",
            Self::TokenLedger => "token_ledger",
            Self::MemoryBound { .. } => "memory_bound",
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Compacted {
    /// The delivered bytes: the input with every edit applied.
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub edits: Vec<Edit>,
    pub text_whitespace: TextWhitespace,
    pub comments: Comments,
}
#[derive(Debug, Serialize)]
pub struct Unchanged {
    pub reason: Reason,
    pub text_whitespace: TextWhitespace,
    pub comments: Comments,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Compaction {
    Compacted(Compacted),
    Unchanged(Unchanged),
}

/// What the rules need to know about a whole page, from its tree.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Facts {
    script: bool,
    white_space: Option<Range<usize>>,
}

/// Compact one parsed page. Never panics. It allocates only the edit list and
/// the output, and charges both against `min(output_bytes, memory_bytes / 4)`
/// of `limits` before allocating; a page that needs more is returned unchanged.
/// The output is never longer than the input.
#[must_use]
pub fn compact(document: &HtmlDocument<'_>, options: Options, limits: &Limits) -> Compaction {
    let facts = facts(document);
    let text_whitespace = if !options.text_whitespace {
        TextWhitespace::KeptForSite
    } else if let Some(range) = facts.white_space.clone() {
        TextWhitespace::KeptForPage(range)
    } else {
        TextWhitespace::Reduced
    };
    let comments = if facts.script {
        Comments::KeptForScripts
    } else {
        Comments::Removed
    };
    let unchanged = |reason| {
        Compaction::Unchanged(Unchanged {
            reason,
            text_whitespace: text_whitespace.clone(),
            comments,
        })
    };
    let source = document.serialize();
    if !document.diagnostics.is_empty() {
        return unchanged(Reason::InputDiagnostics);
    }
    if !ledger(document) {
        return unchanged(Reason::TokenLedger);
    }
    let rules = Rules {
        comments: !facts.script,
        text: text_whitespace == TextWhitespace::Reduced,
    };
    let (mut count, mut removed) = (0usize, 0usize);
    scan(document, rules, &mut |edit| {
        count += 1;
        removed += edit
            .range
            .len()
            .saturating_sub(edit.replacement.bytes().len());
    });
    if count == 0 {
        return unchanged(Reason::NothingToRemove);
    }
    let length = source.len().saturating_sub(removed);
    let needed =
        (length as u64).saturating_add((count as u64).saturating_mul(size_of::<Edit>() as u64));
    let allowed = limits.output_bytes.min(limits.memory_bytes / 4);
    let mut edits = Vec::new();
    let mut bytes = Vec::new();
    if needed > allowed
        || edits.try_reserve_exact(count).is_err()
        || bytes.try_reserve_exact(length).is_err()
    {
        return unchanged(Reason::MemoryBound { needed, allowed });
    }
    scan(document, rules, &mut |edit| edits.push(edit));
    let mut previous = 0;
    for edit in &edits {
        bytes.extend_from_slice(source.get(previous..edit.range.start).unwrap_or_default());
        bytes.extend_from_slice(edit.replacement.bytes());
        previous = edit.range.end;
    }
    bytes.extend_from_slice(source.get(previous..).unwrap_or_default());
    Compaction::Compacted(Compacted {
        bytes,
        edits,
        text_whitespace,
        comments,
    })
}

/// Every token lies inside the page, after the one before it, and is spelled
/// from `<` to `>`.
fn ledger(document: &HtmlDocument<'_>) -> bool {
    let source = document.serialize();
    let mut end = 0;
    document.tokens.iter().all(|token| {
        let span = token.span.start..token.span.end;
        let shaped = span.start >= end
            && span.end > span.start
            && source.get(span.start) == Some(&b'<')
            && span.end.checked_sub(1).and_then(|last| source.get(last)) == Some(&b'>');
        end = span.end;
        shaped
    })
}

#[derive(Clone, Copy)]
struct Rules {
    comments: bool,
    text: bool,
}
/// The output's state at the end of what has been delivered so far, as far as
/// it decides whether removing a comment joins its neighbours into markup.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Join {
    Free,
    /// After `<`, possibly followed by `/` or `!`: a tag could start.
    Markup,
    /// After `&` and alphanumerics or `#`: a character reference could form.
    Reference,
    /// After a carriage return: a line feed after the comment would join it
    /// into one line end. Inside a reduced run the run absorbs both.
    Return,
}
impl Join {
    fn after(self, byte: u8) -> Self {
        match byte {
            b'<' => Self::Markup,
            b'&' => Self::Reference,
            b'\r' => Self::Return,
            b'/' | b'!' if self == Self::Markup => Self::Markup,
            b'#' if self == Self::Reference => Self::Reference,
            byte if byte.is_ascii_alphanumeric() && self == Self::Reference => Self::Reference,
            _ => Self::Free,
        }
    }
}
/// A whitespace run in text, possibly joined across removed comments.
struct Run {
    start: usize,
    whitespace: usize,
    first: u8,
    line_end: bool,
    comments: bool,
}
struct Scanner<'a, 'e> {
    source: &'a [u8],
    rules: Rules,
    emit: &'e mut dyn FnMut(Edit),
    context: Context,
    run: Option<Run>,
    join: Join,
}

fn scan(document: &HtmlDocument<'_>, rules: Rules, emit: &mut dyn FnMut(Edit)) {
    let mut scanner = Scanner {
        source: document.serialize(),
        rules,
        emit,
        context: Context::default(),
        run: None,
        join: Join::Free,
    };
    let attributes = &document.attributes;
    let mut next = 0;
    let mut position = 0;
    for token in &document.tokens {
        let span = token.span.start..token.span.end;
        scanner.text(position..span.start);
        position = span.end;
        match token.kind {
            "comment" => scanner.comment(span),
            "start_tag" | "end_tag" => {
                scanner.flush(span.start);
                while attributes
                    .get(next)
                    .is_some_and(|attribute| attribute.span.start < span.start)
                {
                    next += 1;
                }
                let first = next;
                while attributes
                    .get(next)
                    .is_some_and(|attribute| attribute.span.end <= span.end)
                {
                    next += 1;
                }
                let owned = attributes.get(first..next).unwrap_or_default();
                let name = token.name.as_deref();
                let raw = scanner.source.get(span.clone()).unwrap_or_default();
                let closed = if scanner.context.inline(name) || raw.contains(&0x0c) {
                    self_closing(raw, span.end, owned)
                } else {
                    scanner.tag(span, owned)
                };
                scanner
                    .context
                    .enter(token.kind == "start_tag", name, closed);
                scanner.join = Join::Free;
            }
            _ => {
                scanner.flush(span.start);
                scanner.join = Join::Free;
            }
        }
    }
    scanner.text(position..scanner.source.len());
    scanner.flush(scanner.source.len());
}

const fn run_byte(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

impl Scanner<'_, '_> {
    fn reducible(&self) -> bool {
        self.context.reducible(self.rules)
    }
    fn text(&mut self, range: Range<usize>) {
        let reducible = self.reducible();
        let Some(bytes) = self.source.get(range.clone()) else {
            return;
        };
        for (offset, &byte) in bytes.iter().enumerate() {
            self.join = self.join.after(byte);
            if !reducible || !run_byte(byte) {
                self.flush(range.start + offset);
                continue;
            }
            let run = self.run.get_or_insert(Run {
                start: range.start + offset,
                whitespace: 0,
                first: byte,
                line_end: false,
                comments: false,
            });
            if run.whitespace == 0 {
                run.first = byte;
            }
            run.whitespace += 1;
            run.line_end |= matches!(byte, b'\n' | b'\r');
        }
    }
    fn flush(&mut self, end: usize) {
        let Some(run) = self.run.take() else {
            return;
        };
        let replacement = match (run.whitespace, run.comments) {
            (0, _) => Replacement::Remove,
            (1, true) => Replacement::Byte(run.first),
            (1, false) => return,
            _ if run.line_end => Replacement::LineFeed,
            _ => Replacement::Space,
        };
        (self.emit)(Edit {
            range: run.start..end,
            replacement,
            kind: if run.comments {
                EditKind::Comment
            } else {
                EditKind::TextWhitespace
            },
        });
    }
    fn comment(&mut self, span: Range<usize>) {
        let removable = self
            .source
            .get(span.clone())
            .is_some_and(|raw| self.context.removable(raw, self.join, self.rules));
        if !removable {
            self.flush(span.start);
            self.join = Join::Free;
            return;
        }
        if self.reducible() {
            self.run
                .get_or_insert(Run {
                    start: span.start,
                    whitespace: 0,
                    first: b' ',
                    line_end: false,
                    comments: true,
                })
                .comments = true;
        } else {
            self.flush(span.start);
            (self.emit)(Edit {
                range: span,
                replacement: Replacement::Remove,
                kind: EditKind::Comment,
            });
        }
    }
    /// Whitespace inside one tag, given its attributes' spans in order;
    /// whether the tag ends in a self-closing `/>`. A tag whose spans do not
    /// line up is left alone and counted as not self-closing.
    fn tag(&mut self, span: Range<usize>, attributes: &[AttributeToken]) -> bool {
        let source = self.source;
        let mut name = span.start + 1;
        if source.get(name) == Some(&b'/') {
            name += 1;
        }
        let mut cursor = name;
        while source
            .get(cursor)
            .is_some_and(|byte| !matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'/' | b'>'))
        {
            cursor += 1;
        }
        let close = span.end.saturating_sub(1);
        if cursor == name || cursor > close {
            return false;
        }
        let mut end = cursor;
        for attribute in attributes {
            if attribute.span.start < end
                || attribute.span.end > close
                || attribute.span.end < attribute.span.start
            {
                return false;
            }
            end = attribute.span.end;
        }
        for attribute in attributes {
            self.gap(cursor..attribute.span.start, Replacement::Space);
            cursor = attribute.span.end;
        }
        let solidus = close > cursor && source.get(close - 1) == Some(&b'/');
        let tail = cursor..if solidus { close - 1 } else { close };
        let quoted = cursor
            .checked_sub(1)
            .and_then(|index| source.get(index))
            .is_some_and(|byte| matches!(byte, b'"' | b'\''));
        if !solidus || quoted {
            self.gap(tail, Replacement::Remove);
        } else {
            self.gap(tail, Replacement::Space);
        }
        solidus
    }
    /// Replace a whitespace-only range when the replacement is shorter.
    fn gap(&mut self, range: Range<usize>, replacement: Replacement) {
        let Some(bytes) = self.source.get(range.clone()) else {
            return;
        };
        if bytes.len() > replacement.bytes().len() && bytes.iter().all(|byte| run_byte(*byte)) {
            (self.emit)(Edit {
                range,
                replacement,
                kind: EditKind::TagWhitespace,
            });
        }
    }
}

fn self_closing(raw: &[u8], end: usize, attributes: &[AttributeToken]) -> bool {
    raw.ends_with(b"/>")
        && attributes
            .last()
            .is_none_or(|attr| attr.span.end <= end.saturating_sub(2))
}

#[derive(Default)]
struct Context {
    zones: [u32; PROTECTED_HTML.len()],
    noscript: u32,
    foreign: u32,
}

impl Context {
    fn inline(&self, name: Option<&str>) -> bool {
        matches!(name, Some("script" | "style"))
            || self
                .zones
                .get(2..4)
                .is_some_and(|counts| counts.iter().any(|&count| count != 0))
    }

    fn reducible(&self, rules: Rules) -> bool {
        rules.text && self.foreign == 0 && self.zones.iter().all(|&count| count == 0)
    }

    fn removable(&self, raw: &[u8], join: Join, rules: Rules) -> bool {
        rules.comments
            && self.noscript == 0
            && self.zones.iter().all(|&count| count == 0)
            && (join == Join::Free || join == Join::Return && self.reducible(rules))
            && raw
                .strip_prefix(b"<!--")
                .and_then(|s| s.strip_suffix(b"-->"))
                .is_some_and(|text| !kept_comment(text))
    }

    /// Track protected and foreign content from the tag sequence. Where the
    /// tree builder closes an element implicitly this stays inside it longer,
    /// which only leaves text alone.
    fn enter(&mut self, start: bool, name: Option<&str>, closed: bool) {
        let Some(name) = name else {
            return;
        };
        if matches!(name, "svg" | "math") {
            if start && !closed {
                self.foreign += 1;
            } else if !start {
                self.foreign = self.foreign.saturating_sub(1);
            }
            return;
        }
        if name == NOSCRIPT {
            if start && !(closed && self.foreign > 0) {
                self.noscript += 1;
            } else if !start {
                self.noscript = self.noscript.saturating_sub(1);
            }
        } else if let Some(index) = PROTECTED_HTML.iter().position(|zone| *zone == name)
            && let Some(count) = self.zones.get_mut(index)
        {
            if !start {
                *count = count.saturating_sub(1);
            } else if !(closed && self.foreign > 0) {
                *count += 1;
            }
        }
    }
}

/// Conditional comments, `<!--!` and server-side includes stay.
fn kept_comment(text: &[u8]) -> bool {
    let prefix = |expected: &[u8]| {
        text.get(..expected.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(expected))
    };
    prefix(b"[if") || prefix(b"[endif") || prefix(b"<![endif]") || prefix(b"!") || prefix(b"#")
}

fn facts(document: &HtmlDocument<'_>) -> Facts {
    let mut facts = Facts {
        script: false,
        white_space: None,
    };
    collect(document, document.tree(), false, &mut facts);
    facts
}
fn collect(document: &HtmlDocument<'_>, node: &DomNode, mut protected: bool, facts: &mut Facts) {
    if facts.script && facts.white_space.is_some() {
        return;
    }
    if let NodeValue::Element {
        namespace,
        local,
        attributes,
    } = &node.value
    {
        let start = node.source.as_ref().map(|span| span.start..span.end);
        protected |= protected_element(namespace, local);
        facts.script |= local == "script";
        for (_, name, value) in attributes {
            facts.script |= name
                .get(..2)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("on"))
                || name == "srcdoc"
                || javascript_url(value);
            if name == "style"
                && !protected
                && facts.white_space.is_none()
                && style_attribute_guard(value.as_bytes()).is_some()
            {
                facts.white_space = Some(
                    attribute_span(document, start.clone(), name)
                        .unwrap_or_else(|| start.clone().unwrap_or_default()),
                );
            }
        }
        if local == "style" && facts.white_space.is_none() {
            facts.white_space = style_element(document, node, start, namespace == HTML);
        }
    }
    for child in node.children.iter().chain(node.template.as_deref()) {
        collect(document, child, protected, facts);
    }
}

fn protected_element(namespace: &str, local: &str) -> bool {
    matches!(namespace, SVG | MATHML) || PROTECTED_HTML.contains(&local)
}

/// A `style` element's declaration in page coordinates. An HTML `style`
/// element's one text node is raw text starting right after the start tag;
/// anything else is reported at the start tag.
fn style_element(
    document: &HtmlDocument<'_>,
    node: &DomNode,
    start: Option<Range<usize>>,
    raw: bool,
) -> Option<Range<usize>> {
    if raw && let Some(tag) = &start {
        let next = document
            .tokens
            .partition_point(|token| token.span.start < tag.end);
        if let Some(close) = document.tokens.get(next)
            && close.kind == "end_tag"
            && close.name.as_deref() == Some("style")
            && let Some(css) = document.serialize().get(tag.end..close.span.start)
        {
            return stylesheet_guard(css).map(|range| tag.end + range.start..tag.end + range.end);
        }
    }
    let mut texts = node.children.iter().filter_map(|child| match &child.value {
        NodeValue::Text { text } => Some(text),
        _ => None,
    });
    let (Some(text), None) = (texts.next(), texts.next()) else {
        let any = node
            .children
            .iter()
            .any(|child| matches!(child.value, NodeValue::Text { .. }));
        return any.then(|| start.unwrap_or_default());
    };
    stylesheet_guard(text.as_bytes()).map(|_| start.unwrap_or_default())
}
fn attribute_span(
    document: &HtmlDocument<'_>,
    tag: Option<Range<usize>>,
    name: &str,
) -> Option<Range<usize>> {
    let tag = tag?;
    let first = document
        .attributes
        .partition_point(|attribute| attribute.span.start < tag.start);
    document
        .attributes
        .get(first..)?
        .iter()
        .take_while(|attribute| attribute.span.end <= tag.end)
        .find(|attribute| !attribute.duplicate && attribute.normalized_name == name)
        .map(|attribute| attribute.span.start..attribute.span.end)
}
/// Whether a value contains `javascript:` as a URL parser reads it: ASCII
/// tabs and line ends removed, letters in any case.
fn javascript_url(value: &str) -> bool {
    const SCHEME: &[u8] = b"javascript:";
    let mut matched = 0;
    for byte in value
        .bytes()
        .filter(|byte| !matches!(byte, b'\t' | b'\n' | b'\r'))
    {
        let byte = byte.to_ascii_lowercase();
        matched = if SCHEME.get(matched) == Some(&byte) {
            matched + 1
        } else {
            usize::from(byte == b'j')
        };
        if matched == SCHEME.len() {
            return true;
        }
    }
    false
}

/// The first `style` rule or attribute that can preserve whitespace in
/// unprotected text, in page coordinates. An attribute is reported at its
/// source span.
#[must_use]
pub fn page_white_space(document: &HtmlDocument<'_>) -> Option<Range<usize>> {
    facts(document).white_space
}
/// Whether a script could read the page's comments and text nodes: a `script`
/// element in any namespace, an event-handler attribute, an `srcdoc` document
/// or a `javascript:` URL anywhere in the page's parse.
#[must_use]
pub fn readable_by_script(document: &HtmlDocument<'_>) -> bool {
    facts(document).script
}

/// Where the relation first fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DifferenceKind {
    /// The delivered page does not parse strictly.
    OutputDiagnostic,
    /// The delivered page is longer than the input.
    OutputLonger,
    Quirks,
    /// Two nodes of different kinds, or a doctype or processing instruction
    /// that differs.
    Node,
    /// An element's namespace or name.
    Element,
    /// An element's attributes, in order, with their values.
    Attributes,
    /// A comment that may not be removed is missing or changed.
    Comment,
    /// Text differs under the relation's whitespace rule.
    Text,
    /// The input has a node the output lacks.
    Missing,
    /// The output has a node the input lacks.
    Extra,
}
/// Compare an output text gap with input fragments separated by removed
/// comments. Delay the last whitespace run until we know whether it continues.
#[derive(Clone, Copy)]
struct Gap<'a> {
    rest: &'a [u8],
    pending: Option<(u8, u8)>,
}

fn extend_run(run: Option<u8>, byte: u8) -> u8 {
    match run {
        None => byte,
        Some(b'\r' | b'\n') => b'\n',
        Some(_) if matches!(byte, b'\r' | b'\n') => b'\n',
        Some(_) => b' ',
    }
}

impl Gap<'_> {
    fn output_run(&mut self) -> Option<u8> {
        let mut got = None;
        while let Some((&c, rest)) = self.rest.split_first() {
            if !run_byte(c) {
                break;
            }
            got = Some(extend_run(got, c));
            self.rest = rest;
        }
        got
    }

    fn matches(&mut self, input: &[u8], reduce: bool) -> bool {
        if !reduce {
            if let Some(rest) = self.rest.strip_prefix(input) {
                self.rest = rest;
                return true;
            }
            return false;
        }
        for &c in input {
            if run_byte(c) {
                self.pending = if let Some((previous, out)) = self.pending {
                    Some((extend_run(Some(previous), c), out))
                } else {
                    let Some(out) = self.output_run() else {
                        return false;
                    };
                    Some((c, out))
                };
            } else if self.pending.take().is_none_or(|(a, b)| a == b)
                && let Some(rest) = self.rest.strip_prefix(&[c])
            {
                self.rest = rest;
            } else {
                return false;
            }
        }
        true
    }

    fn complete(self) -> bool {
        self.pending.is_none_or(|(a, b)| a == b) && self.rest.is_empty()
    }
}

fn take_attrs<'a>(rest: &mut &'a [AttributeToken], end: usize) -> &'a [AttributeToken] {
    let n = rest.iter().take_while(|attr| attr.span.end <= end).count();
    let (here, next) = rest.split_at(n);
    *rest = next;
    here
}

/// A tag gap may stay or take its one permitted shorter spelling. The
/// prefix includes the literal tag name when this is the tag's first gap.
fn tag_gap(input: &[u8], output: &[u8], replacement: &[u8]) -> bool {
    if input == output {
        return true;
    }
    let end = input
        .iter()
        .rposition(|&b| !run_byte(b))
        .map_or(0, |i| i + 1);
    input.len() - end > replacement.len() && output.strip_suffix(replacement) == input.get(..end)
}

struct Tag<'a> {
    bytes: &'a [u8],
    at: usize,
    end: usize,
    attrs: &'a [AttributeToken],
}

impl Tag<'_> {
    /// Check only changed tags. Text between attribute spans includes the
    /// tag name and final solidus, neither of which may be rewritten.
    fn matches(mut self, mut other: Self, closed: bool) -> bool {
        if self.attrs.len() != other.attrs.len() {
            return false;
        }
        for (x, y) in self.attrs.iter().zip(other.attrs) {
            let (Some(a), Some(b)) = (
                self.bytes.get(self.at..x.span.start),
                other.bytes.get(other.at..y.span.start),
            ) else {
                return false;
            };
            if !tag_gap(a, b, b" ")
                || self.bytes.get(x.span.start..x.span.end)
                    != other.bytes.get(y.span.start..y.span.end)
            {
                return false;
            }
            self.at = x.span.end;
            other.at = y.span.end;
        }
        let close: &[u8] = if closed { b"/>" } else { b">" };
        let (Some(a), Some(b)) = (
            self.bytes
                .get(self.at..self.end)
                .and_then(|tail| tail.strip_suffix(close)),
            other
                .bytes
                .get(other.at..other.end)
                .and_then(|tail| tail.strip_suffix(close)),
        ) else {
            return false;
        };
        let quoted = self
            .attrs
            .last()
            .and_then(|attr| self.bytes.get(attr.span.start..attr.span.end))
            .and_then(<[u8]>::last)
            .is_some_and(|c| matches!(c, b'\'' | b'"'));
        tag_gap(a, b, if closed && !quoted { b" " } else { b"" })
    }
}

fn source_token_relation(
    (t, n): (&LexicalToken, &LexicalToken),
    (source, delivered): (&[u8], &[u8]),
    (raw, raw_out): (&[u8], Option<&[u8]>),
    (aa, ba): (&mut &[AttributeToken], &mut &[AttributeToken]),
    context: &mut Context,
) -> std::result::Result<(), Difference> {
    let anchor = (t.span.start, n.span.start);
    if t.kind != n.kind || t.name != n.name {
        return Walk::differ(
            if n.kind == "comment" {
                DifferenceKind::Comment
            } else {
                DifferenceKind::Element
            },
            anchor,
        );
    }
    let attrs = take_attrs(aa, t.span.end);
    let others = take_attrs(ba, n.span.end);
    let closed = self_closing(raw, t.span.end, attrs);
    if Some(raw) != raw_out {
        if !matches!(t.kind, "start_tag" | "end_tag")
            || context.inline(t.name.as_deref())
            || raw.contains(&0x0c)
        {
            return Walk::differ(DifferenceKind::Node, anchor);
        }
        let original = Tag {
            bytes: source,
            at: t.span.start,
            end: t.span.end,
            attrs,
        };
        let result = Tag {
            bytes: delivered,
            at: n.span.start,
            end: n.span.end,
            attrs: others,
        };
        if !original.matches(result, closed) {
            return Walk::differ(DifferenceKind::Attributes, anchor);
        }
    }
    if matches!(t.kind, "start_tag" | "end_tag") {
        context.enter(t.kind == "start_tag", t.name.as_deref(), closed);
    }
    Ok(())
}

/// Walk both lexical ledgers in order. Only the input cursor can pass an
/// unmatched comment. Text is read from the source, before HTML normalization.
fn source_relation(
    input: &HtmlDocument<'_>,
    output: &HtmlDocument<'_>,
    rules: Rules,
) -> std::result::Result<(), Difference> {
    let (source, delivered) = (input.serialize(), output.serialize());
    let (mut aa, mut ba) = (input.attributes.as_slice(), output.attributes.as_slice());
    let (mut a, mut b) = (input.tokens.iter(), output.tokens.iter());
    let (mut left, mut right) = (0, 0);
    let mut context = Context::default();
    let mut join = Join::Free;
    loop {
        let next = b.next();
        let end = next.map_or(delivered.len(), |t| t.span.start);
        let error = |kind, at| Difference {
            kind,
            input: Some(at),
            output: right,
        };
        let mut gap = Gap {
            rest: delivered
                .get(right..end)
                .ok_or_else(|| error(DifferenceKind::Node, left))?,
            pending: None,
        };
        let raw_out = next.and_then(|t| delivered.get(t.span.start..t.span.end));
        loop {
            let token = a.next();
            let start = token.map_or(source.len(), |t| t.span.start);
            let text = source
                .get(left..start)
                .ok_or_else(|| error(DifferenceKind::Node, left))?;
            if !gap.matches(text, context.reducible(rules)) {
                return Err(error(DifferenceKind::Text, left));
            }
            let Some(t) = token else {
                return if next.is_none() && gap.complete() {
                    Ok(())
                } else {
                    Err(error(DifferenceKind::Extra, left))
                };
            };
            let raw = source
                .get(start..t.span.end)
                .ok_or_else(|| error(DifferenceKind::Node, left))?;
            if t.kind == "comment" {
                join = text.iter().copied().fold(join, Join::after);
                if !(next.is_some_and(|n| n.kind == "comment")
                    && Some(raw) == raw_out
                    && gap.complete())
                {
                    if context.removable(raw, join, rules) {
                        left = t.span.end;
                        continue;
                    }
                    return Err(error(DifferenceKind::Comment, start));
                }
            }
            if !gap.complete() {
                return Err(error(DifferenceKind::Text, left));
            }
            let n = next.ok_or_else(|| error(DifferenceKind::Missing, start))?;
            source_token_relation(
                (t, n),
                (source, delivered),
                (raw, raw_out),
                (&mut aa, &mut ba),
                &mut context,
            )?;
            left = t.span.end;
            right = n.span.end;
            join = Join::Free;
            break;
        }
    }
}

/// Byte anchors in the two sources. An output parse error has no corresponding
/// input token, so its input coordinate is absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Difference {
    pub kind: DifferenceKind,
    pub input: Option<usize>,
    pub output: usize,
}

/// Whether `output` is `input` compacted under the stated relation:
/// - the output has no parse diagnostic, is no longer than the input, and has
///   the same quirks mode;
/// - doctypes, element namespaces, names and attributes (in order, with
///   values) are identical. Only eligible input comments may disappear;
///   retained comments keep their source position relative to text and tags.
///   Inline script and style elements and raw attribute spellings are exact.
/// - text inside protected elements and inside `svg` and `math` is equal;
/// - all other text is equal after every run of two or more spaces, tabs, line
///   feeds and carriage returns becomes one line feed if it holds a line end
///   and one space otherwise, unless `options` or the input page's own styles
///   ([`page_white_space`]) keep text whitespace, in which case it is equal.
///
/// A function of the two parses alone; it allocates nothing.
///
/// # Errors
/// The first difference, with its position.
pub fn relation(
    input: &HtmlDocument<'_>,
    output: &HtmlDocument<'_>,
    options: Options,
) -> std::result::Result<(), Difference> {
    if let Some(diagnostic) = output.diagnostics.first() {
        return Err(Difference {
            kind: DifferenceKind::OutputDiagnostic,
            input: None,
            output: diagnostic.observed_interval.start,
        });
    }
    if output.serialize().len() > input.serialize().len() {
        return Err(Difference {
            kind: DifferenceKind::OutputLonger,
            input: Some(input.serialize().len()),
            output: output.serialize().len(),
        });
    }
    if input.quirks != output.quirks {
        return Err(Difference {
            kind: DifferenceKind::Quirks,
            input: Some(0),
            output: 0,
        });
    }
    let facts = facts(input);
    let walk = Walk {
        comments: !facts.script,
        text: options.text_whitespace && facts.white_space.is_none(),
    };
    if input.serialize() != output.serialize() {
        source_relation(
            input,
            output,
            Rules {
                comments: walk.comments,
                text: walk.text,
            },
        )?;
    }
    walk.node(input.tree(), output.tree(), Exact::No, (0, 0))
}

/// Parse the delivered bytes as the site build parses a page and apply
/// [`relation`].
///
/// # Errors
/// A parse that cannot run within `limits` or is cancelled; the inner result
/// is the relation's.
pub fn check(
    input: &HtmlDocument<'_>,
    output: &[u8],
    options: Options,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<std::result::Result<(), Difference>> {
    if output.len() > input.serialize().len() {
        return Ok(Err(Difference {
            kind: DifferenceKind::OutputLonger,
            input: Some(input.serialize().len()),
            output: output.len(),
        }));
    }
    let policy = ParsePolicy::document_recovery();
    #[cfg(feature = "tera")]
    let parsed = super::parse_ranges(output, "compacted", &policy, limits, cancel)?;
    #[cfg(not(feature = "tera"))]
    let parsed = super::parse(output, "compacted", &policy, limits, cancel)?;
    Ok(relation(input, &parsed, options))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Exact {
    No,
    Yes,
}
#[derive(Clone, Copy)]
struct Walk {
    comments: bool,
    text: bool,
}
type Anchor = (usize, usize);
impl Walk {
    fn differ(kind: DifferenceKind, anchor: Anchor) -> std::result::Result<(), Difference> {
        Err(Difference {
            kind,
            input: Some(anchor.0),
            output: anchor.1,
        })
    }
    fn ignored(self, node: &DomNode) -> bool {
        match &node.value {
            NodeValue::Text { .. } => true,
            NodeValue::Comment { text } => self.comments && !kept_comment(text.as_bytes()),
            _ => false,
        }
    }
    fn node(
        mut self,
        left: &DomNode,
        right: &DomNode,
        exact: Exact,
        anchor: Anchor,
    ) -> std::result::Result<(), Difference> {
        let anchor = (
            left.source.as_ref().map_or(anchor.0, |span| span.start),
            right.source.as_ref().map_or(anchor.1, |span| span.start),
        );
        let mut exact = exact;
        match (&left.value, &right.value) {
            (
                NodeValue::Element {
                    namespace,
                    local,
                    attributes,
                },
                NodeValue::Element {
                    namespace: other_namespace,
                    local: other_local,
                    attributes: other_attributes,
                },
            ) => {
                if namespace != other_namespace || local != other_local {
                    return Self::differ(DifferenceKind::Element, anchor);
                }
                if attributes != other_attributes {
                    return Self::differ(DifferenceKind::Attributes, anchor);
                }
                self.comments &= local != NOSCRIPT && !PROTECTED_HTML.contains(&local.as_str());
                if protected_element(namespace, local) {
                    exact = Exact::Yes;
                }
            }
            (value, other) if value != other => {
                let comment = |value: &NodeValue| matches!(value, NodeValue::Comment { .. });
                let kind = if comment(value) || comment(other) {
                    DifferenceKind::Comment
                } else {
                    DifferenceKind::Node
                };
                return Self::differ(kind, anchor);
            }
            _ => {}
        }
        let inner = (
            left.source.as_ref().map_or(anchor.0, |span| span.end),
            right.source.as_ref().map_or(anchor.1, |span| span.end),
        );
        self.children(&left.children, &right.children, exact, inner)?;
        match (&left.template, &right.template) {
            (None, None) => Ok(()),
            (Some(a), Some(b)) => self.node(a, b, exact, inner),
            (Some(_), None) => Self::differ(DifferenceKind::Missing, inner),
            (None, Some(_)) => Self::differ(DifferenceKind::Extra, inner),
        }
    }
    fn children(
        self,
        left: &[DomNode],
        right: &[DomNode],
        exact: Exact,
        mut anchor: Anchor,
    ) -> std::result::Result<(), Difference> {
        let (mut a, mut b) = (0, 0);
        loop {
            let end_a = a + left.get(a..).map_or(0, |rest| {
                rest.iter().take_while(|node| self.ignored(node)).count()
            });
            let end_b = b + right.get(b..).map_or(0, |rest| {
                rest.iter().take_while(|node| self.ignored(node)).count()
            });
            // Within this tree run each delivered comment must have an input
            // counterpart. The lexical comparison binds its position in text.
            let mut candidates = left.get(a..end_a).unwrap_or_default().iter();
            for node in right.get(b..end_b).unwrap_or_default() {
                if matches!(node.value, NodeValue::Comment { .. })
                    && !candidates.any(|candidate| candidate.value == node.value)
                {
                    return Self::differ(DifferenceKind::Comment, anchor);
                }
            }
            let texts_a = Texts::new(left.get(a..end_a).unwrap_or_default());
            let texts_b = Texts::new(right.get(b..end_b).unwrap_or_default());
            let equal = if exact == Exact::Yes || !self.text {
                texts_a.eq(texts_b)
            } else {
                Mapped::new(texts_a).eq(Mapped::new(texts_b))
            };
            if !equal {
                return Self::differ(DifferenceKind::Text, anchor);
            }
            for node in left.get(a..end_a).unwrap_or_default() {
                if let Some(span) = &node.source {
                    anchor.0 = span.end;
                }
            }
            for node in right.get(b..end_b).unwrap_or_default() {
                if let Some(span) = &node.source {
                    anchor.1 = span.end;
                }
            }
            (a, b) = (end_a, end_b);
            match (left.get(a), right.get(b)) {
                (None, None) => return Ok(()),
                (Some(_), None) => return Self::differ(DifferenceKind::Missing, anchor),
                (None, Some(_)) => return Self::differ(DifferenceKind::Extra, anchor),
                (Some(x), Some(y)) => {
                    self.node(x, y, exact, anchor)?;
                    anchor = (
                        x.source.as_ref().map_or(anchor.0, |span| span.end),
                        y.source.as_ref().map_or(anchor.1, |span| span.end),
                    );
                }
            }
            a += 1;
            b += 1;
        }
    }
}
/// The characters of the text nodes in a run of nodes; comments contribute
/// nothing.
struct Texts<'a> {
    nodes: std::slice::Iter<'a, DomNode>,
    current: std::str::Chars<'a>,
}
impl<'a> Texts<'a> {
    fn new(nodes: &'a [DomNode]) -> Self {
        Self {
            nodes: nodes.iter(),
            current: "".chars(),
        }
    }
}
impl Iterator for Texts<'_> {
    type Item = char;
    fn next(&mut self) -> Option<char> {
        loop {
            if let Some(c) = self.current.next() {
                return Some(c);
            }
            let node = self.nodes.next()?;
            if let NodeValue::Text { text } = &node.value {
                self.current = text.chars();
            }
        }
    }
}
/// Text with every run of two or more of space, tab, line feed and carriage
/// return replaced by one line feed if it holds a line end and one space
/// otherwise.
struct Mapped<I: Iterator<Item = char>> {
    input: std::iter::Peekable<I>,
}
impl<I: Iterator<Item = char>> Mapped<I> {
    fn new(input: I) -> Self {
        Self {
            input: input.peekable(),
        }
    }
}
impl<I: Iterator<Item = char>> Iterator for Mapped<I> {
    type Item = char;
    fn next(&mut self) -> Option<char> {
        let first = self.input.next()?;
        let run = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
        if !run(first) {
            return Some(first);
        }
        let mut length = 1;
        let mut line_end = matches!(first, '\n' | '\r');
        while let Some(&c) = self.input.peek() {
            if !run(c) {
                break;
            }
            length += 1;
            line_end |= matches!(c, '\n' | '\r');
            self.input.next();
        }
        Some(match (length, line_end) {
            (1, _) => first,
            (_, true) => '\n',
            _ => ' ',
        })
    }
}
