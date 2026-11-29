// SPDX-License-Identifier: Apache-2.0
//! Derived, text-only HTML preview over the immutable html5ever-produced tree.
//!
//! This is neither source-preserving serialization nor browser qualification.
//! Embedders MUST independently prepend their fixed CSP and use sandbox=""
//! (no allow tokens), no credentialed `src`, and referrerpolicy="no-referrer".
use super::{DomNode, HtmlDocument, NodeValue};
use crate::{SourceSpan, check};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde::Serialize;
use std::{mem::size_of, ops::Range};

/// Exact selected semantic profile. Recognition also requires binding the
/// actual renderer implementation/source; a caller-provided label grants no trust.
pub const POLICY_BINDING: &str = "regen.html-inert/text-only-v1";
/// Exact UTF-8 policy bytes, available for the embedding owner's byte binding.
/// This auxiliary policy does not modify the common ArtifactRef/ABI contracts.
pub const POLICY_BYTES: &[u8] = br#"{"profile":"regen.html-inert/text-only-v1","parser":"html5ever/0.40.1-regen.1","parse":"whole-document-scripting-disabled","namespace":"http://www.w3.org/1999/xhtml","elements":["br","p","h1","h2","h3","h4","h5","h6","ul","ol","li","dl","dt","dd","blockquote","pre","code","em","strong","b","i","s","u","small","sub","sup","div","span","table","caption","colgroup","col","thead","tbody","tfoot","tr","td","th"],"wrappers":["html","head","body"],"text_attributes":{"names":["title","alt"],"max_utf8_bytes":512},"count_attributes":{"td":["colspan","rowspan"],"th":["colspan","rowspan"],"col":["span"],"colgroup":["span"],"syntax":"1-to-4-ascii-digits","min":1,"max":1000},"other_attributes":"remove","other_elements":"explain-entire-subtree-as-escaped-normalized-text","comments":"omit-unless-inside-explained-subtree","doctype_pi":"omit","raster":false,"embedding":"independent-first-CSP-and-empty-sandbox-required"}"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    TextOnlyV1,
}

/// Coordinates are relative to `Rendered::source()`, never invented origin IDs.
/// NativeToken identifies the parser's recorded token/checkpoint, NOT a DOM
/// subtree span. Normalized text, implied and reconstructed nodes use the whole
/// input bound, since the native tree exposes no exact text/subtree occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceExtent {
    NativeToken { start: usize, end: usize },
    WholeDocument,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Representation {
    Container,
    AllowedElement,
    EscapedText,
    ExplainedSubtree,
    ExplainedContent,
    Omitted,
}

#[derive(Debug, Serialize)]
pub struct Provenance {
    /// Preorder traversal ordinal, not a native/source identity.
    pub node: usize,
    /// Enclosing output range, including descendants. Ranges may overlap.
    pub output: Range<usize>,
    pub source: SourceExtent,
    pub native_origin: &'static str,
    pub representation: Representation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LossKind {
    NativeTreeNormalization,
    NativeParseRecovery,
    DocumentWrapperRemoved,
    NodeOmitted,
    SubtreeExplained,
    ForeignSubtreeExplained,
    ContentExplained,
    AttributeRemoved,
    AttributeValueRejected,
    AttributeExplained,
}

#[derive(Debug, Serialize)]
pub struct Loss {
    /// Refers to the preorder ordinal in the complete provenance population.
    pub node: usize,
    /// Native normalized attribute ordinal, NOT an exact lexical occurrence.
    pub attribute: Option<usize>,
    pub kind: LossKind,
}

/// Only `render` constructs this result; no Deserialize or caller JSON admission.
/// The source binding is borrowed unchanged from native parse custody.
#[derive(Debug)]
pub struct Rendered<'document> {
    bytes: Vec<u8>,
    source: &'document SourceSpan,
    losses: Vec<Loss>,
    provenance: Vec<Provenance>,
    native_diagnostic_count: usize,
}
impl Rendered<'_> {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn source(&self) -> &SourceSpan {
        self.source
    }
    pub fn losses(&self) -> &[Loss] {
        &self.losses
    }
    pub fn provenance(&self) -> &[Provenance] {
        &self.provenance
    }
    pub fn native_diagnostic_count(&self) -> usize {
        self.native_diagnostic_count
    }
    pub fn policy_binding(&self) -> &'static str {
        POLICY_BINDING
    }
    pub fn policy_bytes(&self) -> &'static [u8] {
        POLICY_BYTES
    }
    /// Parameter-free artifact MIME. HTTP charset is an embedding concern.
    pub fn media_type(&self) -> &'static str {
        "text/html"
    }
}

const HTML: &str = "http://www.w3.org/1999/xhtml";
// Conservative per-depth admission for this bounded recursive traversal, not
// an RSS/stack measurement. Selected Limits::validate also caps depth at 64.
const FRAME_STORAGE: usize = 4096;
const ATTRIBUTE_BYTES: usize = 512;

fn allowed(local: &str) -> bool {
    matches!(
        local,
        "br" | "p"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "blockquote"
            | "pre"
            | "code"
            | "em"
            | "strong"
            | "b"
            | "i"
            | "s"
            | "u"
            | "small"
            | "sub"
            | "sup"
            | "div"
            | "span"
            | "table"
            | "caption"
            | "colgroup"
            | "col"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "td"
            | "th"
    )
}
fn wrapper(local: &str) -> bool {
    matches!(local, "html" | "head" | "body")
}
fn void(local: &str) -> bool {
    matches!(
        local,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}
fn attribute(local: &str, namespace: &str, key: &str, value: &str) -> Attribute {
    if !namespace.is_empty() {
        return Attribute::Remove;
    }
    if matches!(key, "title" | "alt") {
        return if value.len() <= ATTRIBUTE_BYTES {
            Attribute::Keep
        } else {
            Attribute::RejectValue
        };
    }
    let count = match local {
        "td" | "th" => matches!(key, "colspan" | "rowspan"),
        "col" | "colgroup" => key == "span",
        _ => false,
    };
    if !count {
        return Attribute::Remove;
    }
    if value.is_empty() || value.len() > 4 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Attribute::RejectValue;
    }
    let count = value
        .bytes()
        .fold(0u16, |count, b| count * 10 + u16::from(b - b'0'));
    if (1..=1000).contains(&count) {
        Attribute::Keep
    } else {
        Attribute::RejectValue
    }
}
enum Attribute {
    Keep,
    Remove,
    RejectValue,
}

#[derive(Clone, Copy, Default)]
struct Totals {
    output: usize,
    nodes: usize,
    work: usize,
    losses: usize,
    depth: usize,
}
struct Buffers {
    bytes: Vec<u8>,
    losses: Vec<Loss>,
    provenance: Vec<Provenance>,
}
struct Pass<'a> {
    totals: Totals,
    buffers: Option<Buffers>,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    diagnostics: usize,
}
fn add(left: usize, right: usize) -> Result<usize> {
    left.checked_add(right)
        .ok_or_else(|| Error::limit("inert renderer size overflow"))
}
fn multiply(left: usize, right: usize) -> Result<usize> {
    left.checked_mul(right)
        .ok_or_else(|| Error::limit("inert renderer storage overflow"))
}
impl Pass<'_> {
    fn bounds(&self) -> Result<()> {
        let t = self.totals;
        if t.work as u64 > self.limits.units || t.nodes as u64 > self.limits.units {
            return Err(Error::limit("inert traversal population"));
        }
        if t.losses as u64 > self.limits.diagnostics {
            return Err(Error::limit("inert loss population"));
        }
        let reports = add(
            multiply(t.nodes, size_of::<Provenance>())?,
            multiply(t.losses, size_of::<Loss>())?,
        )?;
        if reports as u64 > self.limits.report_bytes {
            return Err(Error::limit("inert loss/provenance storage"));
        }
        let memory = add(
            add(reports, t.output)?,
            multiply(add(t.depth, 1)?, FRAME_STORAGE)?,
        )?;
        if memory as u64 > self.limits.memory_bytes {
            return Err(Error::limit("inert renderer memory admission"));
        }
        if t.output as u64 > self.limits.output_bytes {
            return Err(Error::limit("inert escaped output"));
        }
        Ok(())
    }
    fn work(&mut self) -> Result<()> {
        check(self.cancel)?;
        self.totals.work = add(self.totals.work, 1)?;
        self.bounds()
    }
    fn emit(&mut self, text: &str) -> Result<()> {
        for chunk in text.as_bytes().chunks(1024) {
            check(self.cancel)?;
            self.totals.output = add(self.totals.output, chunk.len())?;
            self.bounds()?;
            if let Some(buffers) = &mut self.buffers {
                // Exact preflight reservation: output never grows its buffer.
                if self.totals.output > buffers.bytes.capacity() {
                    return Err(Error::limit("inert output reservation"));
                }
                buffers.bytes.extend_from_slice(chunk);
            }
        }
        Ok(())
    }
    fn escaped(&mut self, text: &str) -> Result<()> {
        let mut start = 0;
        for (index, byte) in text.bytes().enumerate() {
            if index % 1024 == 0 {
                check(self.cancel)?;
            }
            let replacement = match byte {
                b'&' => "&amp;",
                b'<' => "&lt;",
                b'>' => "&gt;",
                b'\"' => "&quot;",
                b'\'' => "&#39;",
                0 => "&#xfffd;",
                _ => continue,
            };
            self.emit(&text[start..index])?;
            self.emit(replacement)?;
            start = index + 1;
        }
        self.emit(&text[start..])
    }
    fn loss(&mut self, node: usize, attribute: Option<usize>, kind: LossKind) -> Result<()> {
        check(self.cancel)?;
        self.totals.losses = add(self.totals.losses, 1)?;
        self.bounds()?;
        if let Some(buffers) = &mut self.buffers {
            if buffers.losses.len() == buffers.losses.capacity() {
                return Err(Error::limit("inert loss reservation"));
            }
            buffers.losses.push(Loss {
                node,
                attribute,
                kind,
            });
        }
        Ok(())
    }
    fn visit(&mut self, node: &DomNode, depth: usize, explain: bool) -> Result<()> {
        check(self.cancel)?;
        if depth as u64 > self.limits.depth {
            return Err(Error::limit("inert native tree depth"));
        }
        self.totals.depth = self.totals.depth.max(depth);
        let ordinal = self.totals.nodes;
        self.totals.nodes = add(ordinal, 1)?;
        self.work()?;
        let start = self.totals.output;
        if let Some(buffers) = &mut self.buffers {
            if buffers.provenance.len() == buffers.provenance.capacity() {
                return Err(Error::limit("inert provenance reservation"));
            }
            buffers.provenance.push(Provenance {
                node: ordinal,
                output: start..start,
                source: node
                    .source
                    .as_ref()
                    .map_or(SourceExtent::WholeDocument, |span| {
                        SourceExtent::NativeToken {
                            start: span.start,
                            end: span.end,
                        }
                    }),
                native_origin: node.origin,
                representation: Representation::Omitted,
            });
        }
        let representation;
        match &node.value {
            NodeValue::Document => {
                representation = Representation::Container;
                if ordinal == 0 {
                    self.loss(ordinal, None, LossKind::NativeTreeNormalization)?;
                    if self.diagnostics > 0 {
                        self.loss(ordinal, None, LossKind::NativeParseRecovery)?;
                    }
                }
                self.children(node, depth, explain)?;
            }
            NodeValue::Text { text } => {
                representation = if explain {
                    Representation::ExplainedContent
                } else {
                    Representation::EscapedText
                };
                if explain {
                    self.loss(ordinal, None, LossKind::ContentExplained)?;
                }
                self.escaped(text)?;
            }
            NodeValue::Element {
                namespace,
                local,
                attributes,
            } => {
                let container = !explain && namespace == HTML && wrapper(local);
                let retain = !explain && namespace == HTML && allowed(local);
                let escaped = !container && !retain;
                let removed_root = escaped && !explain;
                representation = if container {
                    Representation::Container
                } else if retain {
                    Representation::AllowedElement
                } else if removed_root {
                    Representation::ExplainedSubtree
                } else {
                    Representation::ExplainedContent
                };
                if container {
                    self.loss(ordinal, None, LossKind::DocumentWrapperRemoved)?;
                }
                if escaped {
                    let kind = if explain {
                        LossKind::ContentExplained
                    } else if namespace != HTML {
                        LossKind::ForeignSubtreeExplained
                    } else {
                        LossKind::SubtreeExplained
                    };
                    self.loss(ordinal, None, kind)?;
                    if removed_root {
                        self.emit("[removed subtree: ")?;
                    }
                    self.escaped("<")?;
                    self.escaped(local)?;
                } else if retain {
                    // Tag names are fixed by the allowlist, never author strings.
                    self.emit("<")?;
                    self.emit(local)?;
                }
                for (index, (ns, key, value)) in attributes.iter().enumerate() {
                    self.work()?;
                    if escaped {
                        self.loss(ordinal, Some(index), LossKind::AttributeExplained)?;
                        self.emit(" ")?;
                        if !ns.is_empty() {
                            self.escaped(ns)?;
                            self.emit(":")?;
                        }
                        self.escaped(key)?;
                        self.escaped("=\"")?;
                        self.escaped(value)?;
                        self.escaped("\"")?;
                    } else {
                        match if retain {
                            attribute(local, ns, key, value)
                        } else {
                            Attribute::Remove
                        } {
                            Attribute::Keep => {
                                self.emit(" ")?;
                                self.emit(key)?;
                                self.emit("=\"")?;
                                self.escaped(value)?;
                                self.emit("\"")?;
                            }
                            Attribute::Remove => {
                                self.loss(ordinal, Some(index), LossKind::AttributeRemoved)?
                            }
                            Attribute::RejectValue => {
                                self.loss(ordinal, Some(index), LossKind::AttributeValueRejected)?
                            }
                        }
                    }
                }
                if escaped {
                    self.escaped(">")?;
                } else if retain {
                    self.emit(">")?;
                    // A fresh HTML parse discards the first LF after <pre>.
                    // This renderer-owned LF preserves the native text run.
                    if local == "pre" {
                        self.emit("\n")?;
                    }
                }
                self.children(node, depth, escaped)?;
                if escaped {
                    if namespace != HTML || !void(local) {
                        self.escaped("</")?;
                        self.escaped(local)?;
                        self.escaped(">")?;
                    }
                    if removed_root {
                        self.emit("]")?;
                    }
                } else if retain && !void(local) {
                    self.emit("</")?;
                    self.emit(local)?;
                    self.emit(">")?;
                }
            }
            NodeValue::Comment { text } => {
                representation = if explain {
                    Representation::ExplainedContent
                } else {
                    Representation::Omitted
                };
                self.loss(
                    ordinal,
                    None,
                    if explain {
                        LossKind::ContentExplained
                    } else {
                        LossKind::NodeOmitted
                    },
                )?;
                if explain {
                    self.escaped("<!--")?;
                    self.escaped(text)?;
                    self.escaped("-->")?;
                }
            }
            NodeValue::Doctype { .. } | NodeValue::ProcessingInstruction { .. } => {
                representation = Representation::Omitted;
                self.loss(ordinal, None, LossKind::NodeOmitted)?;
            }
        }
        if let Some(buffers) = &mut self.buffers {
            buffers.provenance[ordinal].output.end = self.totals.output;
            buffers.provenance[ordinal].representation = representation;
        }
        Ok(())
    }
    fn children(&mut self, node: &DomNode, depth: usize, explain: bool) -> Result<()> {
        for child in &node.children {
            self.visit(child, depth + 1, explain)?;
        }
        if let Some(template) = &node.template {
            self.visit(template, depth + 1, true)?;
        }
        Ok(())
    }
}

/// Render a complete, networkless, text-only derived preview. No I/O or raster
/// decoding is performed. Native recovery is allowed and explicitly reported;
/// fragments and scripting-enabled source parses are rejected. Only the
/// immutable parser-produced snapshot can be consumed as an HtmlDocument.
///
/// Two native-tree walks count before reserving output or metadata. `units`
/// bounds nodes AND attribute work; `diagnostics` bounds complete losses;
/// `report_bytes` bounds typed loss/provenance storage; `output_bytes` bounds
/// escaped bytes; `memory_bytes` bounds their sum plus admitted traversal frames.
/// The already-parsed caller-owned document is not charged a second time.
/// Every overrun fails closed, without partial results or truncated ledgers.
pub fn render<'document>(
    document: &'document HtmlDocument<'_>,
    policy: &Policy,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Rendered<'document>> {
    check(cancel)?;
    limits.validate()?;
    match policy {
        Policy::TextOnlyV1 => {}
    }
    if !document.inert_document_mode {
        return Err(Error::invalid(
            "inert_parse_mode",
            "inert preview requires a whole document parsed with scripting disabled",
        ));
    }
    if document.source.len() as u64 > limits.input_resource_bytes {
        return Err(Error::limit("inert source bytes"));
    }
    let mut pass = Pass {
        totals: Totals::default(),
        buffers: None,
        limits,
        cancel,
        diagnostics: document.native_diagnostic_count,
    };
    pass.visit(document.tree(), 0, false)?;
    let expected = pass.totals;
    check(cancel)?;
    let mut buffers = Buffers {
        bytes: Vec::new(),
        losses: Vec::new(),
        provenance: Vec::new(),
    };
    buffers
        .bytes
        .try_reserve_exact(expected.output)
        .map_err(|_| Error::limit("inert output allocation"))?;
    check(cancel)?;
    buffers
        .losses
        .try_reserve_exact(expected.losses)
        .map_err(|_| Error::limit("inert loss allocation"))?;
    check(cancel)?;
    buffers
        .provenance
        .try_reserve_exact(expected.nodes)
        .map_err(|_| Error::limit("inert provenance allocation"))?;
    pass.totals = Totals::default();
    pass.buffers = Some(buffers);
    pass.visit(document.tree(), 0, false)?;
    check(cancel)?;
    let buffers = pass.buffers.expect("allocated native render buffers");
    Ok(Rendered {
        bytes: buffers.bytes,
        source: &document.native_source,
        losses: buffers.losses,
        provenance: buffers.provenance,
        native_diagnostic_count: document.native_diagnostic_count,
    })
}
