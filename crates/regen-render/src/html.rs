// SPDX-License-Identifier: Apache-2.0
//! Full selected html5ever tokenizer/tree construction with an original-source
//! ledger. Normalized-tree equality is never a browser/layout/script claim.
use crate::{SourceSpan, check};
use html5ever::{
    Attribute, LocalName, Namespace, QualName, ns,
    tendril::StrTendril,
    tokenizer::{
        BufferQueue, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts, states::State,
    },
    tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeBuilder, TreeBuilderOpts, TreeSink},
};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Limits, UnitRef, Universe},
};
use regen_formats::source::Inventory;
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::BTreeSet,
    ops::Range,
    rc::{Rc, Weak},
};

mod admission;
#[cfg(feature = "html-convert")]
pub mod conversion;
mod fragments;
pub mod inert;
use admission::{attribute_bytes, slots};
pub use fragments::{
    FragmentIdentifiers, Validity, fragment_identifiers, validate, validity_reservation,
};

pub const IMPLEMENTATION: &str = "html5ever/0.40.1-regen.1";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fragment {
    pub namespace: String,
    pub local: String,
    pub attributes: Vec<(String, String)>,
    pub scripting: bool,
    pub form_ancestor: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recovery {
    Strict,
    DeclaredRecovery,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParsePolicy {
    pub recovery: Recovery,
    pub fragment: Option<Fragment>,
    pub scripting: bool,
}
impl ParsePolicy {
    pub fn document_recovery() -> Self {
        Self {
            recovery: Recovery::DeclaredRecovery,
            fragment: None,
            scripting: false,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeValue {
    Document,
    Doctype {
        #[serde(serialize_with = "crate::serialize_text")]
        name: String,
        #[serde(serialize_with = "crate::serialize_text")]
        public_id: String,
        #[serde(serialize_with = "crate::serialize_text")]
        system_id: String,
    },
    Element {
        #[serde(serialize_with = "crate::serialize_text")]
        namespace: String,
        #[serde(serialize_with = "crate::serialize_text")]
        local: String,
        #[serde(serialize_with = "crate::serialize_attributes")]
        attributes: Vec<(String, String, String)>,
    },
    Text {
        #[serde(serialize_with = "crate::serialize_text")]
        text: String,
    },
    Comment {
        #[serde(serialize_with = "crate::serialize_text")]
        text: String,
    },
    ProcessingInstruction {
        #[serde(serialize_with = "crate::serialize_text")]
        target: String,
        #[serde(serialize_with = "crate::serialize_text")]
        text: String,
    },
}
#[derive(Clone, Debug, Serialize)]
pub struct DomNode {
    pub value: NodeValue,
    pub children: Vec<DomNode>,
    pub template: Option<Box<DomNode>>,
    pub source: Option<SourceSpan>,
    pub origin: &'static str,
}
#[derive(Clone, Debug, Serialize)]
pub struct LexicalToken {
    pub kind: &'static str,
    pub name: Option<String>,
    pub span: SourceSpan,
}
#[derive(Clone, Debug, Serialize)]
pub struct AttributeToken {
    pub normalized_name: String,
    pub duplicate: bool,
    pub span: SourceSpan,
    #[serde(serialize_with = "crate::serialize_optional_text")]
    pub value: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Transition {
    pub offset: usize,
    pub state: String,
    pub reconsume: bool,
    pub character_reference: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct ParseDiagnostic {
    #[serde(serialize_with = "crate::serialize_text")]
    pub message: String,
    pub observed_interval: SourceSpan,
}
#[derive(Debug, Serialize)]
pub struct HtmlDocument<'a> {
    #[serde(skip)]
    source: &'a [u8],
    #[serde(skip)]
    native_source: SourceSpan,
    #[serde(skip)]
    inert_document_mode: bool,
    #[serde(skip)]
    native_diagnostic_count: usize,
    #[serde(skip)]
    accounted_bytes: u64,
    pub implementation: &'static str,
    tree: DomNode,
    pub quirks: String,
    pub tokens: Vec<LexicalToken>,
    pub attributes: Vec<AttributeToken>,
    pub transitions: Vec<Transition>,
    pub diagnostics: Vec<ParseDiagnostic>,
    pub recovered_input: bool,
}
impl HtmlDocument<'_> {
    /// Immutable native-produced observation tree. Consume into_tree() for
    /// detached edits, or clone explicitly if this parsed document must survive.
    pub fn tree(&self) -> &DomNode {
        &self.tree
    }
    /// Transfer the snapshot into detached ownership without cloning. The
    /// detached tree is not a parsed document and cannot enter inert::render.
    pub fn into_tree(self) -> DomNode {
        self.tree
    }
    /// Actual source-preserving serialization, not normalized DOM printing.
    pub fn serialize(&self) -> &[u8] {
        self.source
    }
    /// The bytes this parse charged against `memory_bytes`: its admission and
    /// the layouts charged at the native callbacks. An account of requested
    /// allocations, not RSS.
    pub fn accounted_bytes(&self) -> u64 {
        self.accounted_bytes
    }
    pub fn insertion_forbidden_ranges(&self) -> Vec<Range<usize>> {
        let mut ranges: Vec<_> = self
            .tokens
            .iter()
            .map(|token| token.span.start..token.span.end)
            .collect();
        ranges.extend(self.raw_insertion_forbidden_ranges());
        ranges
    }
    pub fn raw_insertion_forbidden_ranges(&self) -> Vec<Range<usize>> {
        let mut ranges = Vec::new();
        let mut active: Option<usize> = None;
        for token in &self.tokens {
            let raw = token.name.as_deref().is_some_and(|name| {
                matches!(
                    name,
                    "script" | "style" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext"
                )
            });
            if raw && token.kind == "start_tag" {
                active = Some(token.span.end);
            }
            if raw
                && token.kind == "end_tag"
                && let Some(start) = active.take()
            {
                ranges.push(start..token.span.start);
            }
        }
        if let Some(start) = active {
            ranges.push(start..self.source.len());
        }
        ranges
    }
    // Static native macro text may create its own markup, but may not become
    // an unchecked value inside a tag/raw-text context created by its caller.
    #[cfg(feature = "tera")]
    pub(crate) fn self_contained_expansion(
        &self,
        range: Range<usize>,
        expansion: Range<usize>,
        raw_ranges: &[Range<usize>],
    ) -> bool {
        let contains = |start, end| expansion.start <= start && end <= expansion.end;
        if self.tokens.iter().any(|token| {
            range.start < token.span.end
                && token.span.start < range.end
                && !contains(token.span.start, token.span.end)
        }) {
            return false;
        }
        for raw in raw_ranges {
            if range.start < raw.end && raw.start < range.end {
                let opening = self
                    .tokens
                    .iter()
                    .find(|token| token.kind == "start_tag" && token.span.end == raw.start);
                if !opening.is_some_and(|token| contains(token.span.start, token.span.end)) {
                    return false;
                }
                if self
                    .tokens
                    .iter()
                    .find(|token| token.kind == "end_tag" && token.span.start == raw.end)
                    .is_none_or(|token| !contains(token.span.start, token.span.end))
                {
                    return false;
                }
            }
        }
        true
    }
    /// Admit complete quoted site values from native parser coordinates. Script
    /// sources and SVG use references require established template/value trust.
    #[cfg(feature = "tera")]
    pub(crate) fn safe_site_attribute_ranges(
        &self,
        trusted_active_resources: bool,
    ) -> Vec<Range<usize>> {
        self.attributes
            .iter()
            .filter_map(|attribute| {
                if attribute.duplicate {
                    return None;
                }
                let raw = &self.source[attribute.span.start..attribute.span.end];
                let equal = raw.iter().position(|byte| *byte == b'=')?;
                let mut start = equal + 1;
                while raw.get(start).is_some_and(u8::is_ascii_whitespace) {
                    start += 1;
                }
                let quote @ (b'\'' | b'"') = raw.get(start).copied()? else {
                    return None;
                };
                let close = raw[start + 1..].iter().position(|byte| *byte == quote)?;
                let value_start = attribute.span.start + start + 1;
                let value_end = value_start + close;
                let owner = || {
                    self.tokens.iter().find(|token| {
                        token.kind == "start_tag"
                            && token.span.start <= attribute.span.start
                            && attribute.span.end <= token.span.end
                    })
                };
                let tag = || owner().and_then(|token| token.name.as_deref());
                let allowed = match attribute.normalized_name.as_str() {
                    "class" | "id" | "title" | "alt" | "role" | "lang" | "dir" | "hreflang" => true,
                    "datetime" => matches!(tag(), Some("time" | "ins" | "del")),
                    name if ["aria-", "data-"].iter().any(|prefix| {
                        name.strip_prefix(prefix).is_some_and(|suffix| {
                            !suffix.is_empty()
                                && suffix.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric()
                                        || matches!(byte, b'-' | b'_' | b'.')
                                })
                        })
                    }) =>
                    {
                        true
                    }
                    "content" => owner().is_some_and(|token| {
                        if token.name.as_deref() != Some("meta") {
                            return false;
                        }
                        let siblings = || {
                            self.attributes.iter().filter(|other| {
                                token.span.start <= other.span.start
                                    && other.span.end <= token.span.end
                            })
                        };
                        !siblings().any(|other| other.normalized_name == "http-equiv")
                            && siblings().any(|other| {
                                !other.duplicate
                                    && matches!(other.normalized_name.as_str(), "name" | "property")
                                    && other
                                        .value
                                        .as_deref()
                                        .is_some_and(|value| !value.is_empty())
                            })
                    }),
                    // These values are inert geometry, not CSS, URLs, event
                    // handlers or SVG animation target selection.
                    "viewbox" => matches!(tag(), Some("svg" | "symbol")),
                    "d" => tag() == Some("path"),
                    "x" | "y" => matches!(tag(), Some("text" | "tspan")),
                    "width" | "height" => matches!(tag(), Some("img" | "source" | "video" | "svg")),
                    "srcset" => {
                        matches!(tag(), Some("img" | "source"))
                            && attribute.value.as_deref().is_some_and(|value| {
                                responsive_image_urls(value)
                                    .all(|url| url.is_ok_and(|url| safe_site_url(url, false)))
                            })
                    }
                    "href" | "src" | "poster" => {
                        let allowed = match attribute.normalized_name.as_str() {
                            "href" => {
                                matches!(tag(), Some("a" | "area" | "link" | "image"))
                                    || (trusted_active_resources && tag() == Some("use"))
                            }
                            "poster" => tag() == Some("video"),
                            _ => {
                                matches!(
                                    tag(),
                                    Some("img" | "source" | "video" | "audio" | "track")
                                ) || (trusted_active_resources && tag() == Some("script"))
                            }
                        };
                        allowed
                            && attribute.value.as_deref().is_some_and(|value| {
                                safe_site_url(
                                    value,
                                    attribute.normalized_name == "href"
                                        && matches!(tag(), Some("a" | "area" | "link")),
                                )
                            })
                    }
                    _ => false,
                };
                allowed.then_some(value_start..value_end)
            })
            .collect()
    }
    fn protected_ranges(&self) -> Vec<Range<usize>> {
        let mut ranges = Vec::new();
        let mut active: Vec<(&str, usize)> = Vec::new();
        for token in &self.tokens {
            let Some(name) = token.name.as_deref() else {
                continue;
            };
            if token.kind == "start_tag"
                && matches!(
                    name,
                    "pre"
                        | "textarea"
                        | "script"
                        | "style"
                        | "xmp"
                        | "iframe"
                        | "noembed"
                        | "noframes"
                        | "plaintext"
                        | "listing"
                )
            {
                active.push((name, token.span.end));
            }
            if token.kind == "end_tag"
                && let Some(index) = active.iter().rposition(|(current, _)| *current == name)
            {
                let (_, start) = active.remove(index);
                ranges.push(start..token.span.start);
            }
        }
        ranges.extend(
            active
                .into_iter()
                .map(|(_, start)| start..self.source.len()),
        );
        ranges
    }
}
#[cfg(feature = "tera")]
fn safe_site_url(value: &str, link: bool) -> bool {
    // Check the complete native entity-decoded value, including static prefixes
    // and adjacent interpolations. No javascript/data/file schemes, browser
    // whitespace normalization, backslash authority tricks or protocol-relative
    // authority. HTML escaping is still performed by the ordinary evaluator.
    if value
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        || value.starts_with("//")
    {
        return false;
    }
    let prefix = value.split(['/', '?', '#']).next().unwrap_or("");
    match prefix.split_once(':') {
        None => true,
        Some((scheme, _)) => {
            scheme.eq_ignore_ascii_case("https")
                || scheme.eq_ignore_ascii_case("http")
                || link
                    && (scheme.eq_ignore_ascii_case("mailto") || scheme.eq_ignore_ascii_case("tel"))
        }
    }
}
/// Selected responsive-image grammar shared by insertion admission and the
/// complete site resource closure. Borrowed candidates, no second parse tree.
#[cfg(feature = "tera")]
pub(crate) fn responsive_image_urls(
    value: &str,
) -> impl Iterator<Item = std::result::Result<&str, &'static str>> {
    value.split(',').map(|candidate| {
        let mut parts = candidate.split_ascii_whitespace();
        let url = parts.next().ok_or("empty responsive image candidate")?;
        let (mut width, mut height, mut density) = (false, false, false);
        for descriptor in parts {
            let valid = if let Some(number) = descriptor.strip_suffix('w') {
                let valid = !width && !density && number.parse::<u64>().is_ok_and(|n| n > 0);
                width = true;
                valid
            } else if let Some(number) = descriptor.strip_suffix('h') {
                let valid = !height && !density && number.parse::<u64>().is_ok_and(|n| n > 0);
                height = true;
                valid
            } else if let Some(number) = descriptor.strip_suffix('x') {
                let valid = !width
                    && !height
                    && !density
                    && number
                        .parse::<f64>()
                        .is_ok_and(|n| n.is_finite() && n > 0.0);
                density = true;
                valid
            } else {
                false
            };
            if !valid {
                return Err("invalid responsive image descriptor");
            }
        }
        if height && !width {
            return Err("responsive height descriptor requires width");
        }
        Ok(url)
    })
}
struct Node {
    value: NodeValue,
    text: RefCell<String>,
    name: Option<QualName>,
    attributes: RefCell<Vec<Attribute>>,
    parent: RefCell<Weak<Node>>,
    template_host: RefCell<Weak<Node>>,
    children: RefCell<Vec<Rc<Node>>>,
    template: Option<Rc<Node>>,
    integration: bool,
    source: Option<SourceSpan>,
    origin: &'static str,
}
impl Node {
    fn new(
        mut value: NodeValue,
        name: Option<QualName>,
        attributes: Vec<Attribute>,
        template: Option<Rc<Node>>,
        integration: bool,
        source: Option<SourceSpan>,
        origin: &'static str,
    ) -> Rc<Self> {
        let text = if let NodeValue::Text { text } = &mut value {
            std::mem::take(text)
        } else {
            String::new()
        };
        let node = Rc::new(Self {
            value,
            text: RefCell::new(text),
            name,
            attributes: RefCell::new(attributes),
            parent: RefCell::new(Weak::new()),
            template_host: RefCell::new(Weak::new()),
            children: RefCell::new(Vec::new()),
            template,
            integration,
            source,
            origin,
        });
        if let Some(template) = &node.template {
            *template.template_host.borrow_mut() = Rc::downgrade(&node);
        }
        node
    }
    fn document() -> Rc<Self> {
        Self::new(
            NodeValue::Document,
            None,
            Vec::new(),
            None,
            false,
            None,
            "synthetic_document",
        )
    }
}
impl Drop for Node {
    fn drop(&mut self) {
        let mut pending = std::mem::take(self.children.get_mut());
        if let Some(template) = self.template.take() {
            pending.push(template);
        }
        while let Some(node) = pending.pop() {
            if let Ok(mut node) = Rc::try_unwrap(node) {
                pending.append(node.children.get_mut());
                if let Some(template) = node.template.take() {
                    pending.push(template);
                }
            }
        }
    }
}

fn check_native_tree(root: &Rc<Node>, limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    let mut pending = vec![(root.clone(), 0u64)];
    while let Some((node, depth)) = pending.pop() {
        check(cancel)?;
        if depth > limits.depth {
            return Err(Error::limit("HTML native tree depth"));
        }
        for child in node.children.borrow().iter().rev() {
            #[cfg(any(test, fuzzing))]
            assert!(
                child
                    .parent
                    .borrow()
                    .upgrade()
                    .is_some_and(|parent| Rc::ptr_eq(&parent, &node)),
                "native child parent"
            );
            pending.push((child.clone(), depth + 1));
        }
        if let Some(template) = &node.template {
            #[cfg(any(test, fuzzing))]
            assert!(
                template
                    .template_host
                    .borrow()
                    .upgrade()
                    .is_some_and(|host| Rc::ptr_eq(&host, &node)),
                "native template host"
            );
            pending.push((template.clone(), depth + 1));
        }
    }
    Ok(())
}

struct Shared<'a> {
    bytes: &'a [u8],
    artifact: &'a str,
    digest: String,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    cursor: Cell<usize>,
    token_start: Cell<usize>,
    current: RefCell<Option<LexicalToken>>,
    claimed: Cell<bool>,
    tokens: RefCell<Vec<LexicalToken>>,
    transitions: RefCell<Vec<Transition>>,
    diagnostics: RefCell<Vec<ParseDiagnostic>>,
    count: Cell<u64>,
    memory: Cell<u64>,
    error: RefCell<Option<Error>>,
    attribute_start: Cell<Option<usize>>,
    attributes: RefCell<Vec<AttributeToken>>,
    lean: bool,
    native_attributes: Cell<u64>,
    native_attribute_slots: Cell<u64>,
    /// Whether the observed parse keeps one transition record per tokenizer step.
    record_transitions: bool,
    /// Whether the native builder may be holding pending table text.
    table_text: Cell<bool>,
}
/// Start tags (and fragment contexts) after which character tokens may wait as
/// pending table text: table structure, and templates, whose contents can
/// enter the table modes without a table element.
const TABLE_TEXT_CONTEXTS: [&str; 11] = [
    "table", "tbody", "thead", "tfoot", "tr", "td", "th", "caption", "colgroup", "col", "template",
];
impl Shared<'_> {
    fn span(&self, range: Range<usize>) -> SourceSpan {
        SourceSpan {
            artifact_id: self.artifact.into(),
            sha256: self.digest.clone(),
            start: range.start.min(self.bytes.len()),
            end: range.end.min(self.bytes.len()),
        }
    }
    /// Charge `bytes` that belong to no observation record: no unit is counted.
    fn reserve(&self, bytes: u64) -> bool {
        if self.error.borrow().is_some() {
            return false;
        }
        let memory = self.memory.get().saturating_add(bytes);
        if memory > self.limits.memory_bytes {
            *self.error.borrow_mut() = Some(self.memory_refusal());
            return false;
        }
        self.memory.set(memory);
        true
    }
    /// The refusal of a charge above `memory_bytes`. The parse stopped there,
    /// so a larger capacity is named as one that may admit the rest.
    fn memory_refusal(&self) -> Error {
        let larger = regen_core::capacity::SiteCapacity::ALL
            .into_iter()
            .find(|capacity| capacity.limits().memory_bytes > self.limits.memory_bytes);
        Error::limit(format!(
            "HTML observation/tree budget: above memory_bytes {}{}",
            self.limits.memory_bytes,
            larger.map_or_else(String::new, |capacity| format!(
                "; the {} capacity has memory_bytes {} (--capacity {})",
                capacity.name(),
                capacity.limits().memory_bytes,
                capacity.name()
            ))
        ))
    }
    fn charge(&self, bytes: u64) -> bool {
        if self.error.borrow().is_some() {
            return false;
        }
        let count = self.count.get().saturating_add(1);
        let memory = self.memory.get().saturating_add(bytes);
        if self.cancel.is_cancelled() {
            *self.error.borrow_mut() = Some(Error::new(
                regen_core::contracts::Disposition::Cancelled,
                "cancelled",
                "HTML observation cancelled",
            ));
            return false;
        }
        if count > self.limits.units {
            *self.error.borrow_mut() = Some(Error::limit(format!(
                "HTML observation/tree budget: more than units {} records, the same in every named capacity",
                self.limits.units
            )));
            return false;
        }
        if memory > self.limits.memory_bytes {
            *self.error.borrow_mut() = Some(self.memory_refusal());
            return false;
        }
        self.count.set(count);
        self.memory.set(memory);
        true
    }
    fn diagnostic(&self, message: String) {
        if self.error.borrow().is_some() {
            return;
        }
        let storage = if self.lean {
            message.len() + std::mem::size_of::<ParseDiagnostic>() + self.artifact.len() + 64
        } else {
            slots::<ParseDiagnostic>() + message.capacity() + self.span_strings()
        };
        if !self.charge(storage as u64) {
            return;
        }
        if self.diagnostics.borrow().len() as u64 >= self.limits.diagnostics {
            *self.error.borrow_mut() = Some(Error::limit("HTML diagnostics"));
            return;
        }
        if self.lean && !self.lean_vector(&mut self.diagnostics.borrow_mut()) {
            return;
        }
        self.diagnostics.borrow_mut().push(ParseDiagnostic {
            message,
            observed_interval: self.span(self.token_start.get()..self.cursor.get()),
        });
    }
}
struct Sink<'a> {
    document: Rc<Node>,
    shared: Rc<Shared<'a>>,
    quirks: Cell<QuirksMode>,
}
impl Sink<'_> {
    /// A text, comment, doctype or processing-instruction node whose strings
    /// total `strings` bytes, charged before `value` builds them. After a failed
    /// charge the admitted document handle stands in and nothing is allocated.
    fn allocate(
        &self,
        strings: usize,
        value: impl FnOnce() -> NodeValue,
        source: Option<SourceSpan>,
        origin: &'static str,
    ) -> Rc<Node> {
        let admitted = if self.shared.lean {
            self.shared.lean_node(strings, 0)
        } else {
            self.shared
                .charge(self.shared.node_bytes(strings, source.is_some()))
        };
        if !admitted {
            return self.document.clone();
        }
        Node::new(value(), None, Vec::new(), None, false, source, origin)
    }
    fn detach(node: &Rc<Node>) {
        if let Some(parent) = node.parent.borrow().upgrade() {
            parent
                .children
                .borrow_mut()
                .retain(|child| !Rc::ptr_eq(child, node));
        }
        *node.parent.borrow_mut() = Weak::new();
    }
    fn absolute_depth(&self, node: &Rc<Node>) -> Option<u64> {
        let mut ancestor = Some(node.clone());
        let mut depth = 0u64;
        while let Some(node) = ancestor {
            depth += 1;
            if depth > self.shared.limits.depth {
                *self.shared.error.borrow_mut() = Some(Error::limit("HTML native tree depth"));
                return None;
            }
            ancestor = node
                .parent
                .borrow()
                .upgrade()
                .or_else(|| node.template_host.borrow().upgrade());
        }
        Some(depth)
    }

    fn insert(&self, parent: &Rc<Node>, child: NodeOrText<Rc<Node>>, before: Option<&Rc<Node>>) {
        if self.shared.error.borrow().is_some() {
            return;
        }
        if self.absolute_depth(parent).is_none() {
            return;
        }
        let index = before
            .and_then(|before| {
                parent
                    .children
                    .borrow()
                    .iter()
                    .position(|child| Rc::ptr_eq(child, before))
            })
            .unwrap_or_else(|| parent.children.borrow().len());
        let node = match child {
            NodeOrText::AppendNode(node) => {
                Self::detach(&node);
                node
            }
            NodeOrText::AppendText(text) => {
                if index > 0 {
                    let previous = parent.children.borrow()[index - 1].clone();
                    if matches!(&previous.value, NodeValue::Text { .. }) {
                        let mut buffer = previous.text.borrow_mut();
                        let needed = buffer.len().saturating_add(text.len());
                        // A grown run's new buffer; the observed parse also
                        // charges the snapshot's copy of the appended text.
                        let capacity = if needed > buffer.capacity() {
                            needed.max(buffer.capacity().saturating_mul(2)).max(8)
                        } else {
                            0
                        };
                        // Appending creates no record or node: bytes, not a unit.
                        let admitted = if self.shared.lean {
                            capacity == 0 || self.shared.lean_charge(capacity)
                        } else {
                            self.shared
                                .reserve(capacity.saturating_add(text.len()) as u64)
                        };
                        if !admitted {
                            return;
                        }
                        let additional = capacity.saturating_sub(buffer.len());
                        if capacity > 0 && buffer.try_reserve_exact(additional).is_err() {
                            *self.shared.error.borrow_mut() =
                                Some(Error::limit("HTML text allocation"));
                            return;
                        }
                        buffer.push_str(&text);
                        return;
                    }
                }
                let node = self.allocate(
                    text.len(),
                    || NodeValue::Text {
                        text: text.to_string(),
                    },
                    None,
                    "normalized_text_run",
                );
                if Rc::ptr_eq(&node, &self.document) {
                    return;
                }
                node
            }
        };
        if self.shared.error.borrow().is_some() {
            return;
        }
        *node.parent.borrow_mut() = Rc::downgrade(parent);
        // Detaching an existing node can change the insertion index.
        let index = before
            .and_then(|before| {
                parent
                    .children
                    .borrow()
                    .iter()
                    .position(|child| Rc::ptr_eq(child, before))
            })
            .unwrap_or_else(|| parent.children.borrow().len());
        if self.shared.lean && !self.shared.lean_vector(&mut parent.children.borrow_mut()) {
            return;
        }
        parent.children.borrow_mut().insert(index, node);
    }
}
impl TreeSink for Sink<'_> {
    type Handle = Rc<Node>;
    type Output = Rc<Node>;
    type ElemName<'a>
        = &'a QualName
    where
        Self: 'a;
    fn finish(self) -> Rc<Node> {
        self.document
    }
    fn parse_error(&self, message: Cow<'static, str>) {
        self.shared.diagnostic(message.into_owned());
    }
    fn stopped(&self) -> bool {
        self.shared.error.borrow().is_some()
    }
    fn get_document(&self) -> Rc<Node> {
        self.document.clone()
    }
    fn elem_name<'a>(&'a self, node: &'a Rc<Node>) -> &'a QualName {
        node.name.as_ref().expect("native element handle")
    }
    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<Attribute>,
        flags: ElementFlags,
    ) -> Rc<Node> {
        if self.shared.lean {
            let strings =
                AsRef::<str>::as_ref(&name.ns).len() + AsRef::<str>::as_ref(&name.local).len();
            if !self.shared.lean_node(strings, attrs.capacity()) {
                return self.document.clone();
            }
            if flags.template && !self.shared.lean_node(0, 0) {
                return self.document.clone();
            }
        } else {
            let strings =
                AsRef::<str>::as_ref(&name.ns).len() + AsRef::<str>::as_ref(&name.local).len();
            let template = if flags.template {
                self.shared.node_bytes(0, false)
            } else {
                0
            };
            let bytes = attrs.iter().fold(
                self.shared
                    .node_bytes(strings, true)
                    .saturating_add(template),
                |total, attribute| total.saturating_add(attribute_bytes(attribute)),
            );
            if !self.shared.charge(bytes) {
                return self.document.clone();
            }
        }
        let source = self
            .shared
            .current
            .borrow()
            .as_ref()
            .filter(|token| {
                token.kind == "start_tag"
                    && token.name.as_deref() == Some(name.local.as_ref())
                    && !self.shared.claimed.get()
            })
            .map(|token| token.span.clone());
        if source.is_some() {
            self.shared.claimed.set(true);
        }
        let origin = if source.is_some() {
            "source_start_tag"
        } else {
            "implied_or_reconstructed"
        };
        let template = flags.template.then(Node::document);
        Node::new(
            NodeValue::Element {
                namespace: name.ns.to_string(),
                local: name.local.to_string(),
                attributes: Vec::new(),
            },
            Some(name),
            attrs,
            template,
            flags.mathml_annotation_xml_integration_point,
            source,
            origin,
        )
    }
    fn create_comment(&self, text: StrTendril) -> Rc<Node> {
        if self.shared.lean && !self.shared.lean_charge(text.len()) {
            return self.document.clone();
        }
        self.allocate(
            text.len(),
            || NodeValue::Comment {
                text: text.to_string(),
            },
            self.shared
                .current
                .borrow()
                .as_ref()
                .map(|token| token.span.clone()),
            "source_comment",
        )
    }
    fn create_pi(&self, target: StrTendril, text: StrTendril) -> Rc<Node> {
        if self.shared.lean && !self.shared.lean_charge(target.len() + text.len()) {
            return self.document.clone();
        }
        self.allocate(
            target.len() + text.len(),
            || NodeValue::ProcessingInstruction {
                target: target.to_string(),
                text: text.to_string(),
            },
            None,
            "normalized_processing_instruction",
        )
    }
    fn append(&self, parent: &Rc<Node>, child: NodeOrText<Rc<Node>>) {
        self.insert(parent, child, None);
    }
    fn append_based_on_parent_node(
        &self,
        node: &Rc<Node>,
        previous: &Rc<Node>,
        child: NodeOrText<Rc<Node>>,
    ) {
        let parent = node.parent.borrow().upgrade();
        if let Some(parent) = parent {
            self.insert(&parent, child, Some(node));
        } else {
            self.insert(previous, child, None);
        }
    }
    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        public_id: StrTendril,
        system_id: StrTendril,
    ) {
        if self.shared.lean
            && !self
                .shared
                .lean_charge(name.len() + public_id.len() + system_id.len())
        {
            return;
        }
        let source = self
            .shared
            .current
            .borrow()
            .as_ref()
            .map(|token| token.span.clone());
        let node = self.allocate(
            name.len() + public_id.len() + system_id.len(),
            || NodeValue::Doctype {
                name: name.to_string(),
                public_id: public_id.to_string(),
                system_id: system_id.to_string(),
            },
            source,
            "source_doctype",
        );
        self.insert(&self.document, NodeOrText::AppendNode(node), None);
    }
    // After a latched failure the admitted document handle stands in for any
    // node; these callbacks then change nothing.
    fn get_template_contents(&self, node: &Rc<Node>) -> Rc<Node> {
        if self.shared.error.borrow().is_some() {
            return self.document.clone();
        }
        node.template
            .as_ref()
            .expect("native template handle")
            .clone()
    }
    fn same_node(&self, left: &Rc<Node>, right: &Rc<Node>) -> bool {
        Rc::ptr_eq(left, right)
    }
    fn set_quirks_mode(&self, mode: QuirksMode) {
        self.quirks.set(mode);
    }
    fn append_before_sibling(&self, sibling: &Rc<Node>, child: NodeOrText<Rc<Node>>) {
        if self.shared.error.borrow().is_some() {
            return;
        }
        let parent = sibling
            .parent
            .borrow()
            .upgrade()
            .expect("native sibling parent");
        self.insert(&parent, child, Some(sibling));
    }
    fn add_attrs_if_missing(&self, target: &Rc<Node>, attrs: Vec<Attribute>) {
        if self.shared.error.borrow().is_some() {
            return;
        }
        let mut current = target.attributes.borrow_mut();
        for attr in attrs {
            if !current.iter().any(|old| old.name == attr.name) {
                if self.shared.lean {
                    if !self.shared.lean_vector(&mut current) {
                        return;
                    }
                } else if !self.shared.charge(attribute_bytes(&attr)) {
                    return;
                }
                current.push(attr);
            }
        }
    }
    fn remove_from_parent(&self, target: &Rc<Node>) {
        Self::detach(target);
    }
    fn reparent_children(&self, node: &Rc<Node>, new_parent: &Rc<Node>) {
        let children = node.children.take();
        for child in children {
            self.insert(new_parent, NodeOrText::AppendNode(child), None);
        }
    }
    fn is_mathml_annotation_xml_integration_point(&self, node: &Rc<Node>) -> bool {
        node.integration
    }
    fn maybe_clone_an_option_into_selectedcontent(&self, option: &Rc<Node>) {
        // The selected parser's 2026 selectedcontent behavior needs an actual
        // deep DOM clone, including template contents and detached parent links.
        fn element(node: &Rc<Node>, local: &str) -> bool {
            node.name.as_ref().is_some_and(|name| {
                name.ns == ns!(html) && AsRef::<str>::as_ref(&name.local) == local
            })
        }
        fn attr(node: &Rc<Node>, local: &str) -> bool {
            node.attributes.borrow().iter().any(|attr| {
                attr.name.ns == ns!() && AsRef::<str>::as_ref(&attr.name.local) == local
            })
        }
        fn clone_node(node: &Rc<Node>, sink: &Sink<'_>, depth: u64) -> Option<Rc<Node>> {
            if depth > sink.shared.limits.depth {
                *sink.shared.error.borrow_mut() = Some(Error::limit("HTML native tree depth"));
                return None;
            }
            let text = node.text.borrow();
            let bytes = node
                .attributes
                .borrow()
                .iter()
                .map(|attr| attr.value.len() as u64 + 128)
                .sum::<u64>()
                .saturating_add(text.len() as u64)
                .saturating_add(512);
            let value_bytes = match &node.value {
                NodeValue::Element {
                    namespace, local, ..
                } => namespace.len() + local.len(),
                NodeValue::Comment { text } => text.len(),
                NodeValue::Doctype {
                    name,
                    public_id,
                    system_id,
                } => name.len() + public_id.len() + system_id.len(),
                NodeValue::ProcessingInstruction { target, text } => target.len() + text.len(),
                _ => 0,
            };
            let admitted = if sink.shared.lean {
                sink.shared.lean_node(
                    (bytes as usize).saturating_add(value_bytes),
                    node.attributes.borrow().capacity(),
                )
            } else {
                // The clone, its snapshot and every copied attribute.
                let attributes = node
                    .attributes
                    .borrow()
                    .iter()
                    .fold(0u64, |total, attribute| {
                        total.saturating_add(attribute_bytes(attribute))
                    });
                sink.shared.charge(
                    sink.shared
                        .node_bytes(value_bytes.saturating_add(text.len()), false)
                        .saturating_add(attributes),
                )
            };
            if !admitted {
                return None;
            }
            let value = if matches!(&node.value, NodeValue::Text { .. }) {
                NodeValue::Text { text: text.clone() }
            } else {
                node.value.clone()
            };
            let template = match &node.template {
                Some(node) => Some(clone_node(node, sink, depth + 1)?),
                None => None,
            };
            let cloned = Node::new(
                value,
                node.name.clone(),
                node.attributes.borrow().clone(),
                template,
                node.integration,
                None,
                "generated_selectedcontent_clone",
            );
            for child in node.children.borrow().iter() {
                sink.insert(
                    &cloned,
                    NodeOrText::AppendNode(clone_node(child, sink, depth + 1)?),
                    None,
                );
            }
            Some(cloned)
        }
        let mut ancestor = option.parent.borrow().upgrade();
        let mut optgroup = false;
        let select = loop {
            let Some(node) = ancestor else {
                return;
            };
            if element(&node, "datalist") || element(&node, "hr") || element(&node, "option") {
                return;
            }
            if element(&node, "optgroup") {
                if optgroup {
                    return;
                }
                optgroup = true;
            }
            if element(&node, "select") {
                break node;
            }
            ancestor = node.parent.borrow().upgrade();
        };
        if attr(&select, "multiple") {
            return;
        }
        if self.shared.lean
            && !self.shared.lean_charge(
                (self.shared.count.get() as usize)
                    .saturating_mul(8 * std::mem::size_of::<Rc<Node>>()),
            )
        {
            return;
        }
        let mut pending = vec![select.clone()];
        let mut options = Vec::new();
        let mut selectedcontents = Vec::new();
        while let Some(node) = pending.pop() {
            if !Rc::ptr_eq(&node, &select) && element(&node, "select") {
                continue;
            }
            if element(&node, "option") {
                options.push(node);
                continue;
            }
            if element(&node, "selectedcontent") {
                selectedcontents.push(node);
                continue;
            }
            pending.extend(node.children.borrow().iter().rev().cloned());
        }
        let selected = options
            .iter()
            .rev()
            .find(|node| attr(node, "selected"))
            .or_else(|| options.iter().find(|node| !attr(node, "disabled")));
        for target in selectedcontents {
            let Some(depth) = self.absolute_depth(&target) else {
                return;
            };
            for old in target.children.take() {
                *old.parent.borrow_mut() = Weak::new();
            }
            if let Some(selected) = selected {
                for child in selected.children.borrow().iter() {
                    let Some(cloned) = clone_node(child, self, depth) else {
                        return;
                    };
                    self.insert(&target, NodeOrText::AppendNode(cloned), None);
                }
            }
        }
    }
}
struct Tokens<'a, 'b> {
    tree: TreeBuilder<Rc<Node>, Sink<'a>>,
    queue: &'b BufferQueue,
    shared: Rc<Shared<'a>>,
    pending_text: RefCell<StrTendril>,
}
fn remaining(queue: &BufferQueue) -> usize {
    queue.byte_len()
}
impl TokenSink for Tokens<'_, '_> {
    type Handle = Rc<Node>;
    fn observe_source(
        &self,
        state: State,
        reconsume: bool,
        character_reference: bool,
        input: &BufferQueue,
    ) -> bool {
        if self.shared.lean {
            if let Err(error) = check(self.shared.cancel) {
                if self.shared.error.borrow().is_none() {
                    *self.shared.error.borrow_mut() = Some(error);
                }
                return false;
            }
            let offset = self.shared.bytes.len().saturating_sub(remaining(input));
            self.shared.cursor.set(offset);
            // A bounded diagnostic interval, not a claimed token/source trace.
            self.shared.token_start.set(offset);
            if self.shared.error.borrow().is_some() {
                return false;
            }
            return self.shared.native_attribute_slot();
        }
        if self.shared.error.borrow().is_some() {
            return false;
        }
        // The state's name is at most a few dozen bytes; it is charged with its record.
        let name = self.shared.record_transitions.then(|| format!("{state:?}"));
        let admitted = match &name {
            Some(name) => self
                .shared
                .charge((slots::<Transition>() + name.capacity()) as u64),
            None => check(self.shared.cancel)
                .map_err(|error| *self.shared.error.borrow_mut() = Some(error))
                .is_ok(),
        };
        if !admitted {
            return false;
        }
        let offset = self.shared.bytes.len().saturating_sub(remaining(input));
        self.shared.cursor.set(offset);
        if matches!(state, State::TagOpen | State::RawLessThanSign(_)) {
            self.shared.token_start.set(offset.saturating_sub(1));
        }
        if let Some(state) = name {
            self.shared.transitions.borrow_mut().push(Transition {
                offset,
                state,
                reconsume,
                character_reference,
            });
        }
        true
    }
    fn observe_attribute_start(&self) {
        if self.shared.lean {
            self.shared
                .native_attributes
                .set(self.shared.native_attributes.get().saturating_add(1));
            return;
        }
        let end = self
            .shared
            .bytes
            .len()
            .saturating_sub(remaining(self.queue));
        let start = previous_scalar(self.shared.bytes, end);
        self.shared.attribute_start.set(Some(start));
    }
    fn observe_attribute_end(
        &self,
        name: &str,
        before_new: bool,
        self_closing: bool,
        duplicate: bool,
    ) {
        if self.shared.lean {
            return;
        }
        let Some(start) = self.shared.attribute_start.take() else {
            return;
        };
        let cursor = self
            .shared
            .bytes
            .len()
            .saturating_sub(remaining(self.queue));
        let mut end = if before_new {
            previous_scalar(self.shared.bytes, cursor)
        } else {
            cursor.saturating_sub(if self_closing { 2 } else { 1 })
        };
        while end > start
            && matches!(
                self.shared.bytes[end - 1],
                b' ' | b'\t' | b'\r' | b'\n' | 0x0c
            )
        {
            end -= 1;
        }
        if self
            .shared
            .charge((slots::<AttributeToken>() + name.len() + self.shared.span_strings()) as u64)
        {
            self.shared.attributes.borrow_mut().push(AttributeToken {
                normalized_name: name.into(),
                duplicate,
                span: self.shared.span(start..end.max(start)),
                value: None,
            });
        }
    }
    fn process_token(&self, token: Token, line: u64) -> TokenSinkResult<Rc<Node>> {
        if self.shared.lean {
            if self.shared.error.borrow().is_some() {
                return TokenSinkResult::Continue;
            }
            if let Token::CharacterTokens(text) = &token
                && self.tree.may_coalesce_character_tokens()
            {
                self.pending_text.borrow_mut().push_slice(text);
                return TokenSinkResult::Continue;
            }
            let text = self.pending_text.take();
            if !text.is_empty() {
                if !self
                    .shared
                    .lean_charge(4 * std::mem::size_of::<(u64, StrTendril)>())
                {
                    return TokenSinkResult::Continue;
                }
                let _ = self.tree.process_token(Token::CharacterTokens(text), line);
            }
            if self.shared.error.borrow().is_some() {
                return TokenSinkResult::Continue;
            }
            return self.tree.process_token(token, line);
        }
        let end = self
            .shared
            .bytes
            .len()
            .saturating_sub(remaining(self.queue));
        self.shared.cursor.set(end);
        if self.shared.error.borrow().is_some() {
            return TokenSinkResult::Continue;
        }
        // In table text the native builder holds each character token (one a
        // character under exact errors) until the run ends, one vector entry
        // each, grown by doubling. The lean sink coalesces them; the observed
        // one charges that entry (bytes, not a unit) once a table structure,
        // template or table fragment context makes table text possible.
        if let Token::TagToken(tag) = &token
            && tag.kind == html5ever::tokenizer::StartTag
            && TABLE_TEXT_CONTEXTS.contains(&tag.name.as_ref())
        {
            self.shared.table_text.set(true);
        }
        if matches!(token, Token::CharacterTokens(_))
            && self.shared.table_text.get()
            && !self.shared.reserve(slots::<(u64, StrTendril)>() as u64)
        {
            return TokenSinkResult::Continue;
        }
        if let Token::TagToken(tag) = &token {
            let mut attributes = self.shared.attributes.borrow_mut();
            let first = attributes
                .partition_point(|attribute| attribute.span.start < self.shared.token_start.get());
            let mut values = tag.attrs.iter();
            for attribute in &mut attributes[first..] {
                if !attribute.duplicate {
                    attribute.value = values
                        .next()
                        .filter(|value| {
                            AsRef::<str>::as_ref(&value.name.local) == attribute.normalized_name
                        })
                        .filter(|value| self.shared.charge(value.value.len() as u64))
                        .map(|value| value.value.to_string());
                }
            }
        }
        let (kind, name) = match &token {
            Token::TagToken(tag) if tag.kind == html5ever::tokenizer::StartTag => {
                (Some("start_tag"), Some(&tag.name))
            }
            Token::TagToken(tag) => (Some("end_tag"), Some(&tag.name)),
            Token::CommentToken(_) => (Some("comment"), None),
            Token::DoctypeToken(_) => (Some("doctype"), None),
            _ => (None, None),
        };
        self.shared.claimed.set(false);
        let Some(kind) = kind else {
            *self.shared.current.borrow_mut() = None;
            return self.tree.process_token(token, line);
        };
        // The ledger record and the current token's copy, each with its name and span.
        let strings = name.map_or(0, |name| name.len()) + self.shared.span_strings();
        if !self
            .shared
            .charge((slots::<LexicalToken>() + 2 * strings) as u64)
        {
            return TokenSinkResult::Continue;
        }
        let lexical = LexicalToken {
            kind,
            name: name.map(|name| name.to_string()),
            span: self.shared.span(self.shared.token_start.get()..end),
        };
        *self.shared.current.borrow_mut() = Some(lexical.clone());
        self.shared.tokens.borrow_mut().push(lexical);
        self.tree.process_token(token, line)
    }
    fn end(&self) {
        if self.shared.error.borrow().is_some() {
            return;
        }
        self.tree.end();
    }
    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        self.tree
            .adjusted_current_node_present_but_not_in_html_namespace()
    }
}
// Admission already validated the entire input. Inspect at most one scalar,
// never revalidate a growing prefix for each attribute boundary.
fn previous_scalar(bytes: &[u8], end: usize) -> usize {
    let mut start = end.saturating_sub(1);
    while start > 0 && bytes[start] & 0xc0 == 0x80 {
        start -= 1;
    }
    start
}
fn snapshot(
    node: &Rc<Node>,
    depth: u64,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<DomNode> {
    check(cancel)?;
    if depth > limits.depth {
        return Err(Error::limit("HTML DOM depth"));
    }
    let mut value = node.value.clone();
    if let NodeValue::Text { text } = &mut value {
        *text = node.text.borrow().clone();
    }
    if let NodeValue::Element { attributes, .. } = &mut value {
        *attributes = node
            .attributes
            .borrow()
            .iter()
            .map(|attr| {
                (
                    attr.name.ns.to_string(),
                    attr.name.local.to_string(),
                    attr.value.to_string(),
                )
            })
            .collect();
    }
    Ok(DomNode {
        value,
        source: node.source.clone(),
        origin: node.origin,
        children: node
            .children
            .borrow()
            .iter()
            .map(|child| snapshot(child, depth + 1, limits, cancel))
            .collect::<Result<_>>()?,
        template: node
            .template
            .as_ref()
            .map(|child| snapshot(child, depth + 1, limits, cancel).map(Box::new))
            .transpose()?,
    })
}
fn native_tree<'a>(
    sink: Sink<'a>,
    policy: &ParsePolicy,
) -> Result<TreeBuilder<Rc<Node>, Sink<'a>>> {
    let opts = TreeBuilderOpts {
        exact_errors: true,
        scripting_enabled: policy.scripting,
        ..Default::default()
    };
    let tree = if let Some(fragment) = &policy.fragment {
        if !matches!(
            fragment.namespace.as_str(),
            "http://www.w3.org/1999/xhtml"
                | "http://www.w3.org/2000/svg"
                | "http://www.w3.org/1998/Math/MathML"
        ) || fragment.local.is_empty()
        {
            return Err(Error::invalid(
                "fragment_context",
                "explicit HTML/SVG/MathML context name required",
            ));
        }
        if sink.shared.lean {
            let bytes = fragment.attributes.iter().try_fold(
                fragment
                    .namespace
                    .len()
                    .saturating_add(fragment.local.len()),
                |total, (key, value)| {
                    total
                        .checked_add(key.len())
                        .and_then(|n| n.checked_add(value.len()))
                        .and_then(|n| n.checked_add(std::mem::size_of::<Attribute>()))
                        .ok_or_else(|| Error::limit("HTML fragment context storage"))
                },
            )?;
            if !sink.shared.lean_charge(bytes.saturating_mul(8)) {
                return Err(sink
                    .shared
                    .error
                    .borrow_mut()
                    .take()
                    .expect("latched fragment context budget"));
            }
        }
        let name = QualName::new(
            None,
            Namespace::from(fragment.namespace.as_str()),
            LocalName::from(fragment.local.as_str()),
        );
        let attrs = fragment
            .attributes
            .iter()
            .map(|(key, value)| Attribute {
                name: QualName::new(None, ns!(), LocalName::from(key.as_str())),
                value: StrTendril::from(value.as_str()),
            })
            .collect();
        let context = html5ever::tree_builder::create_element(&sink, name, attrs);
        let form = fragment.form_ancestor.then(|| {
            html5ever::tree_builder::create_element(
                &sink,
                QualName::new(None, ns!(html), LocalName::from("form")),
                Vec::new(),
            )
        });
        if let Some(error) = sink.shared.error.borrow_mut().take() {
            return Err(error);
        }
        TreeBuilder::new_for_fragment(sink, context, form, opts)
    } else {
        TreeBuilder::new(sink, opts)
    };
    Ok(tree)
}
/// The observed parse: the normalized tree with its original-source ledger
/// (tokens, attributes, one transition per tokenizer step, diagnostics). Its
/// input-proportional storage is reserved before the native tokenizer starts
/// and every record, node and snapshot is charged where it is created, all
/// against `memory_bytes` (see the `admission` module); a format validator that
/// needs no ledger uses [`validate`].
pub fn parse<'a>(
    bytes: &'a [u8],
    artifact: &str,
    policy: &ParsePolicy,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<HtmlDocument<'a>> {
    observed(bytes, artifact, policy, limits, cancel, true)
}
/// As [`parse`], without the transition ledger: tokens, attributes, the tree
/// and diagnostics only, for a consumer (template insertion safety) that reads
/// no transition. Its document's `transitions` stay empty.
#[cfg(feature = "tera")]
pub(crate) fn parse_lexical<'a>(
    bytes: &'a [u8],
    artifact: &str,
    policy: &ParsePolicy,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<HtmlDocument<'a>> {
    observed(bytes, artifact, policy, limits, cancel, false)
}
fn observed<'a>(
    bytes: &'a [u8],
    artifact: &str,
    policy: &ParsePolicy,
    limits: &Limits,
    cancel: &dyn Cancellation,
    record_transitions: bool,
) -> Result<HtmlDocument<'a>> {
    // Reserve input-proportional storage here; charge each ledger record, tree node and snapshot where it is created (`admission`).
    let (text, reserved) = admission::admit(bytes, artifact, limits, cancel)?;
    if !regen_core::valid_id(artifact) {
        return Err(Error::invalid(
            "artifact_id",
            "invalid HTML source artifact",
        ));
    }
    let shared = Rc::new(Shared {
        bytes,
        artifact,
        digest: regen_core::sha256(bytes),
        limits,
        cancel,
        cursor: Cell::new(0),
        token_start: Cell::new(0),
        current: RefCell::new(None),
        claimed: Cell::new(false),
        tokens: RefCell::new(Vec::new()),
        transitions: RefCell::new(Vec::new()),
        diagnostics: RefCell::new(Vec::new()),
        attribute_start: Cell::new(None),
        attributes: RefCell::new(Vec::new()),
        count: Cell::new(0),
        memory: Cell::new(reserved),
        error: RefCell::new(None),
        lean: false,
        native_attributes: Cell::new(0),
        native_attribute_slots: Cell::new(0),
        record_transitions,
        table_text: Cell::new(
            policy
                .fragment
                .as_ref()
                .is_some_and(|fragment| TABLE_TEXT_CONTEXTS.contains(&fragment.local.as_str())),
        ),
    });
    // As in the lean parse, the document's otherwise-unused name makes it an
    // admitted element handle for infallible callbacks after a latched failure.
    let sink = Sink {
        document: Node::new(
            NodeValue::Document,
            Some(QualName::new(None, ns!(html), LocalName::from("html"))),
            Vec::new(),
            None,
            false,
            None,
            "synthetic_document",
        ),
        shared: shared.clone(),
        quirks: Cell::new(QuirksMode::NoQuirks),
    };
    let tree = native_tree(sink, policy)?;
    let initial_state = policy
        .fragment
        .as_ref()
        .map(|fragment| tree.tokenizer_state_for_context_elem(fragment.scripting));
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from(text));
    let tokens = Tokens {
        tree,
        queue: &queue,
        shared: shared.clone(),
        pending_text: RefCell::new(StrTendril::new()),
    };
    let tokenizer = Tokenizer::new(
        tokens,
        TokenizerOpts {
            exact_errors: true,
            discard_bom: false,
            initial_state,
            ..Default::default()
        },
    );
    loop {
        let status = tokenizer.feed(&queue);
        if let Some(error) = shared.error.borrow_mut().take() {
            return Err(error);
        }
        if matches!(status, html5ever::TokenizerResult::Done) {
            break;
        }
    }
    tokenizer.end();
    if let Some(error) = shared.error.borrow_mut().take() {
        return Err(error);
    }
    check_native_tree(&tokenizer.sink.tree.sink.document, limits, cancel)?;
    let document = &tokenizer.sink.tree.sink.document;
    let dom = snapshot(document, 0, limits, cancel)?;
    let quirks = format!("{:?}", tokenizer.sink.tree.sink.quirks.get());
    let recovered_input = !shared.diagnostics.borrow().is_empty();
    if recovered_input && matches!(policy.recovery, Recovery::Strict) {
        return Err(Error::invalid(
            "html_parse",
            "original HTML contains parse errors under strict selected policy",
        )
        .at(shared.diagnostics.borrow()[0].observed_interval.start));
    }
    let native_diagnostic_count = shared.diagnostics.borrow().len();
    // Admit the additional private source-custody binding before cloning its
    // two strings. No second DOM is retained and no observation unit is added.
    let custody_storage = std::mem::size_of::<SourceSpan>()
        .checked_add(artifact.len())
        .and_then(|storage| storage.checked_add(shared.digest.len()))
        .ok_or_else(|| Error::limit("HTML source custody storage"))?;
    let Some(accounted_bytes) = shared
        .memory
        .get()
        .checked_add(custody_storage as u64)
        .filter(|storage| *storage <= limits.memory_bytes)
    else {
        return Err(Error::limit("HTML source custody storage"));
    };
    check(cancel)?;
    Ok(HtmlDocument {
        source: bytes,
        native_source: shared.span(0..bytes.len()),
        inert_document_mode: policy.fragment.is_none() && !policy.scripting,
        native_diagnostic_count,
        accounted_bytes,
        implementation: IMPLEMENTATION,
        tree: dom,
        quirks,
        tokens: shared.tokens.take(),
        attributes: shared.attributes.take(),
        transitions: shared.transitions.take(),
        diagnostics: shared.diagnostics.take(),
        recovered_input,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub comments: bool,
    pub whitespace: bool,
    pub attribute_order: bool,
}
/// This relation has no access to a forward verdict. It compares actual parsed
/// operands and caller-selected text/comment/order sensitivity independently.
pub fn compare(left: &HtmlDocument<'_>, right: &HtmlDocument<'_>, policy: &Comparison) -> bool {
    fn text(value: &DomNode) -> Option<&str> {
        if let NodeValue::Text { text } = &value.value {
            Some(text)
        } else {
            None
        }
    }
    fn comment(value: &DomNode) -> bool {
        matches!(&value.value, NodeValue::Comment { .. })
    }
    fn skip(nodes: &[DomNode], mut index: usize, policy: &Comparison) -> usize {
        while !policy.comments && nodes.get(index).is_some_and(comment) {
            index += 1;
        }
        index
    }
    fn run(nodes: &[DomNode], mut index: usize, policy: &Comparison) -> usize {
        while let Some(node) = nodes.get(index) {
            if text(node).is_some() || (!policy.comments && comment(node)) {
                index += 1;
            } else {
                break;
            }
        }
        index
    }
    struct Collapsed<I: Iterator<Item = char>> {
        input: std::iter::Peekable<I>,
        started: bool,
    }
    impl<I: Iterator<Item = char>> Iterator for Collapsed<I> {
        type Item = char;
        fn next(&mut self) -> Option<char> {
            loop {
                let c = self.input.next()?;
                if c.is_ascii_whitespace() {
                    while self.input.peek().is_some_and(char::is_ascii_whitespace) {
                        self.input.next();
                    }
                    if !self.started {
                        continue;
                    }
                    return self.input.peek().map(|_| ' ');
                }
                self.started = true;
                return Some(c);
            }
        }
    }
    fn children(left: &[DomNode], right: &[DomNode], policy: &Comparison, protected: bool) -> bool {
        let (mut a, mut b) = (0, 0);
        loop {
            a = skip(left, a, policy);
            b = skip(right, b, policy);
            let (Some(x), Some(y)) = (left.get(a), right.get(b)) else {
                return a == left.len() && b == right.len();
            };
            if text(x).is_some() && text(y).is_some() {
                let (end_a, end_b) = (run(left, a, policy), run(right, b, policy));
                let chars_a = left[a..end_a].iter().filter_map(text).flat_map(str::chars);
                let chars_b = right[b..end_b].iter().filter_map(text).flat_map(str::chars);
                let equal = if policy.whitespace || protected {
                    chars_a.eq(chars_b)
                } else {
                    Collapsed {
                        input: chars_a.peekable(),
                        started: false,
                    }
                    .eq(Collapsed {
                        input: chars_b.peekable(),
                        started: false,
                    })
                };
                if !equal {
                    return false;
                }
                a = end_a;
                b = end_b;
            } else {
                if !node(x, y, policy, protected) {
                    return false;
                }
                a += 1;
                b += 1;
            }
        }
    }
    fn node(left: &DomNode, right: &DomNode, policy: &Comparison, protected: bool) -> bool {
        let protected = protected
            || matches!(&left.value, NodeValue::Element { local, .. } if matches!(local.as_str(), "pre" | "textarea" | "script" | "style" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext" | "listing"));
        let values = match (&left.value, &right.value) {
            (
                NodeValue::Element {
                    namespace: a,
                    local: b,
                    attributes: c,
                },
                NodeValue::Element {
                    namespace: x,
                    local: y,
                    attributes: z,
                },
            ) => {
                a == x
                    && b == y
                    && if policy.attribute_order {
                        c == z
                    } else {
                        c.len() == z.len() && c.iter().all(|attribute| z.contains(attribute))
                    }
            }
            _ => left.value == right.value,
        };
        values
            && children(&left.children, &right.children, policy, protected)
            && match (&left.template, &right.template) {
                (None, None) => true,
                (Some(a), Some(b)) => node(a, b, policy, protected),
                _ => false,
            }
    }
    left.quirks == right.quirks && node(&left.tree, &right.tree, policy, false)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MinifyPolicy {
    pub remove_comments: bool,
    pub remove_optional_end_tags: bool,
    pub normalize_interelement_whitespace: bool,
    pub inline_languages: InlineLanguages,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InlineLanguages {
    Untouched,
}
#[derive(Debug, Serialize)]
pub struct Loss {
    pub source: SourceSpan,
    pub reason: &'static str,
    pub replacement_bytes: usize,
}
#[derive(Debug, Serialize)]
pub struct Minified {
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub losses: Vec<Loss>,
    pub policy: MinifyPolicy,
}
pub fn minify(
    document: &HtmlDocument<'_>,
    parse_policy: &ParsePolicy,
    policy: &MinifyPolicy,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Minified> {
    let protected = document.protected_ranges();
    let mut edits: Vec<(Range<usize>, &'static [u8], &'static str)> = Vec::new();
    for (index, token) in document.tokens.iter().enumerate() {
        check(cancel)?;
        if protected
            .iter()
            .any(|range| token.span.start < range.end && range.start < token.span.end)
        {
            continue;
        }
        if token.kind == "comment" && policy.remove_comments {
            edits.push((token.span.start..token.span.end, b"", "removed_comment"));
        }
        if policy.remove_optional_end_tags
            && token.kind == "end_tag"
            && let Some(next) = document.tokens.get(index + 1)
        {
            let name = token.name.as_deref().unwrap_or("");
            let next_name = next.name.as_deref().unwrap_or("");
            // Only adjacent sibling starts, whose omission rule has no
            // whitespace/parent-boundary ambiguity. All other spelling stays.
            let allowed = match name {
                "li" => next_name == "li",
                "dt" | "dd" => matches!(next_name, "dt" | "dd"),
                "tr" => next_name == "tr",
                "td" | "th" => matches!(next_name, "td" | "th"),
                "option" => matches!(next_name, "option" | "optgroup"),
                "p" => matches!(
                    next_name,
                    "address"
                        | "article"
                        | "aside"
                        | "blockquote"
                        | "div"
                        | "dl"
                        | "fieldset"
                        | "footer"
                        | "form"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "header"
                        | "hgroup"
                        | "hr"
                        | "main"
                        | "menu"
                        | "nav"
                        | "ol"
                        | "p"
                        | "pre"
                        | "search"
                        | "section"
                        | "table"
                        | "ul"
                ),
                _ => false,
            };
            if allowed && next.kind == "start_tag" && token.span.end == next.span.start {
                edits.push((
                    token.span.start..token.span.end,
                    b"",
                    "removed_optional_end_tag",
                ));
            }
        }
    }
    if policy.normalize_interelement_whitespace {
        for tokens in document.tokens.windows(2) {
            let range = tokens[0].span.end..tokens[1].span.start;
            if range.start >= range.end
                || protected
                    .iter()
                    .any(|p| range.start < p.end && p.start < range.end)
            {
                continue;
            }
            let bytes = &document.source[range.clone()];
            if bytes != b" "
                && bytes
                    .iter()
                    .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | 0x0c))
            {
                edits.push((range, b" ", "normalized_interelement_whitespace"));
            }
        }
    }
    edits.sort_by_key(|edit| edit.0.start);
    if edits.windows(2).any(|pair| pair[0].0.end > pair[1].0.start) {
        return Err(Error::invalid(
            "html_edits",
            "overlapping original lexical losses",
        ));
    }
    let length = edits
        .iter()
        .try_fold(document.source.len(), |length, (range, replacement, _)| {
            length
                .checked_sub(range.len())?
                .checked_add(replacement.len())
        })
        .ok_or_else(|| Error::limit("HTML output length"))?;
    if length as u64 > limits.output_bytes.min(limits.memory_bytes / 4) {
        return Err(Error::limit("HTML minification output"));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| Error::limit("HTML output allocation"))?;
    let mut losses = Vec::new();
    let mut previous = 0;
    for (range, replacement, reason) in edits {
        bytes.extend_from_slice(&document.source[previous..range.start]);
        bytes.extend_from_slice(replacement);
        previous = range.end;
        let original = &document
            .tokens
            .first()
            .expect("native lexical edit requires an observed token")
            .span;
        losses.push(Loss {
            source: SourceSpan {
                artifact_id: original.artifact_id.clone(),
                sha256: original.sha256.clone(),
                start: range.start,
                end: range.end,
            },
            reason,
            replacement_bytes: replacement.len(),
        });
    }
    bytes.extend_from_slice(&document.source[previous..]);
    // Guard the declared structural relation; this does not establish visual or
    // script equivalence, and is not the independently selected host comparator.
    let reparsed = parse(&bytes, "minified", parse_policy, limits, cancel)?;
    let relation = Comparison {
        comments: !policy.remove_comments,
        whitespace: !policy.normalize_interelement_whitespace,
        attribute_order: true,
    };
    if !compare(document, &reparsed, &relation) {
        return Err(Error::invalid(
            "html_minify_relation",
            "declared conservative minification changed the selected tree relation",
        ));
    }
    Ok(Minified {
        bytes,
        losses,
        policy: policy.clone(),
    })
}
pub fn source_units(
    bytes: &[u8],
    artifact: &str,
    policy: &ParsePolicy,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    let document = parse(bytes, artifact, policy, limits, cancel)?;
    let mut inventory = Inventory::new(artifact, bytes, limits, cancel, visitor)?;
    inventory.emit(Universe::SourceBytes, Some(0..bytes.len()), &["original"])?;
    inventory.emit(Universe::Syntax, Some(0..bytes.len()), &[])?;
    inventory.emit(Universe::TypedValues, Some(0..bytes.len()), &[])?;
    if bytes.is_empty() {
        inventory.emit(Universe::LexicalTrivia, Some(0..0), &[])?;
    }
    let mut boundaries = BTreeSet::from([0, bytes.len()]);
    for token in &document.tokens {
        boundaries.insert(token.span.start);
        boundaries.insert(token.span.end);
        inventory.emit(
            Universe::Syntax,
            Some(token.span.start..token.span.end),
            &[token.kind, &token.span.start.to_string()],
        )?;
    }
    for attribute in &document.attributes {
        boundaries.insert(attribute.span.start);
        boundaries.insert(attribute.span.end);
        inventory.emit(
            Universe::Syntax,
            Some(attribute.span.start..attribute.span.end),
            &[
                "original-attribute",
                &attribute.normalized_name,
                &attribute.span.start.to_string(),
            ],
        )?;
        inventory.emit(
            Universe::TypedValues,
            Some(attribute.span.start..attribute.span.end),
            &[
                if attribute.duplicate {
                    "duplicate-attribute-occurrence"
                } else {
                    "attribute-value-occurrence"
                },
                &attribute.span.start.to_string(),
            ],
        )?;
    }
    for transition in &document.transitions {
        boundaries.insert(transition.offset);
    }
    let mut previous = 0;
    for end in boundaries {
        if end > previous {
            inventory.emit(
                Universe::LexicalTrivia,
                Some(previous..end),
                &["original-leaf", &previous.to_string()],
            )?;
        }
        previous = end;
    }
    fn nodes(
        node: &DomNode,
        inventory: &mut Inventory<'_, impl FnMut(&UnitRef<'_>) -> Result<()>>,
        ordinal: &mut usize,
    ) -> Result<()> {
        let id = ordinal.to_string();
        *ordinal += 1;
        inventory.emit(
            Universe::TypedValues,
            node.source.as_ref().map(|span| span.start..span.end),
            &[node.origin, &id],
        )?;
        for child in &node.children {
            nodes(child, inventory, ordinal)?;
        }
        if let Some(child) = &node.template {
            nodes(child, inventory, ordinal)?;
        }
        Ok(())
    }
    nodes(&document.tree, &mut inventory, &mut 0)?;
    inventory.emit(Universe::DomainObligations, None, &["recovery-policy"])?;
    inventory.emit(
        Universe::DomainObligations,
        None,
        &["inline-stage-ownership"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{NeverCancel, contracts::Disposition};
    fn shared<'a>(limits: &'a Limits, cancel: &'a dyn Cancellation) -> Rc<Shared<'a>> {
        Rc::new(Shared {
            bytes: b"",
            artifact: "original",
            digest: regen_core::sha256(b""),
            limits,
            cancel,
            cursor: Cell::new(0),
            token_start: Cell::new(0),
            current: RefCell::new(None),
            claimed: Cell::new(false),
            tokens: RefCell::new(Vec::new()),
            transitions: RefCell::new(Vec::new()),
            diagnostics: RefCell::new(Vec::new()),
            attribute_start: Cell::new(None),
            attributes: RefCell::new(Vec::new()),
            count: Cell::new(0),
            memory: Cell::new(0),
            error: RefCell::new(None),
            lean: false,
            native_attributes: Cell::new(0),
            native_attribute_slots: Cell::new(0),
            record_transitions: true,
            table_text: Cell::new(false),
        })
    }
    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "thread construction and completion are test assertions"
    )]
    fn native_node_drop_uses_a_bounded_call_stack() {
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(|| {
                let root = Node::document();
                let mut parent = root.clone();
                for _ in 0..50_000 {
                    let child = Node::document();
                    *child.parent.borrow_mut() = Rc::downgrade(&parent);
                    parent.children.borrow_mut().push(child.clone());
                    parent = child;
                }
                drop(parent);
                drop(root);
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn actual_native_diagnostic_callback_preserves_first_cancel_or_memory_error() {
        struct Cancel;
        impl Cancellation for Cancel {
            fn is_cancelled(&self) -> bool {
                true
            }
        }
        let mut limits = Limits::bounded();
        limits.diagnostics = 0;
        let state = shared(&limits, &Cancel);
        let sink = Sink {
            document: Node::document(),
            shared: state.clone(),
            quirks: Cell::new(QuirksMode::NoQuirks),
        };
        sink.parse_error(Cow::Borrowed("native error"));
        sink.parse_error(Cow::Borrowed("later native error"));
        assert_eq!(
            state.error.borrow().as_ref().unwrap().disposition,
            Disposition::Cancelled
        );
        assert!(state.diagnostics.borrow().is_empty());
        let mut memory_limits = Limits::bounded();
        memory_limits.diagnostics = 0;
        memory_limits.memory_bytes = 0;
        let state = shared(&memory_limits, &NeverCancel);
        let sink = Sink {
            document: Node::document(),
            shared: state.clone(),
            quirks: Cell::new(QuirksMode::NoQuirks),
        };
        sink.parse_error(Cow::Borrowed("native error"));
        sink.parse_error(Cow::Borrowed("later native error"));
        let error = state.error.borrow();
        let error = error.as_ref().unwrap();
        assert_eq!(error.disposition, Disposition::LimitExceeded);
        assert!(
            error.message.starts_with(
                "HTML observation/tree budget: above memory_bytes 0; the bounded capacity"
            ),
            "{}",
            error.message
        );
    }
}
