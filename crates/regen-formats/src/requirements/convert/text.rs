// SPDX-License-Identifier: Apache-2.0
//! Rich text between the three formats (design 3.2, 5.3): the XHTML of a ReqIF value, the body of a
//! need, the paragraphs of a SysML documentation.
//!
//! Runs are always kept. A construct the target spells is carried under the target's name for it
//! (`b` and `strong`, `i` and `em`, the `div` of a plain sentence and `p`); one it cannot spell is
//! dropped under `rich-text-reduction` where the run selects `text: reduce`, and refuses otherwise.
//! What no selection admits is refused by the code its conversion declares: an embedded object, a table
//! or another block into RST; a directive or a carried unit inside the content of a need.
use super::super::loss::{Extent, Loss, Losses, NORMALIZATION, OUTLINE, RESIDUE, TEXT};
use super::super::view::{Spanned, Text, TextNode};
use crate::source::unsupported;
use regen_core::Result;
use std::collections::BTreeMap;
use std::ops::Range;

/// What one conversion needs to convert its texts.
pub(super) struct Texts<'a> {
    pub loss: &'a Loss,
    pub losses: &'a mut Losses,
    /// The refusal of a construct the target spells under no selection.
    pub construct: &'static str,
    /// The refusal of a reducible construct where reduction is not selected; the loss selection's own refusal where the table names none.
    pub unreduced: Option<&'static str>,
    /// The refusal of a directive or a carried unit inside the content of a need.
    pub directive: &'static str,
    /// The refusal of a link address whose scheme RST would render as a live link.
    pub scheme: &'static str,
    /// The excluding rules of the table for a construct and for an attribute of one, where it has them.
    pub rule: Option<super::super::loss::By>,
    pub attribute_rule: Option<super::super::loss::By>,
    /// The carrying rule of a block that a conversion places at another address (into or out of the one `div` of a ReqIF value).
    pub block_rule: Option<super::super::loss::By>,
    /// The excluding rule of a run that a reduction joins with the runs beside it.
    pub joined: Option<super::super::loss::By>,
    /// Set where a construct was dropped under `rich-text-reduction`.
    pub reduced: bool,
}
type Span = Option<Range<usize>>;
fn at(span: &Span) -> usize {
    span.as_ref().map_or(0, |span| span.start)
}
fn element(
    tag: &str,
    attributes: Vec<(Spanned<String>, Spanned<String>)>,
    children: Vec<TextNode>,
    span: Span,
) -> TextNode {
    TextNode::Element {
        tag: Spanned::derived(tag.to_owned()),
        attributes,
        children,
        span,
    }
}
/// White space collapsed: each run of it is one space. Nothing is trimmed.
fn collapsed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\r' | '\n') {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) {
            out.push(' ');
        }
        out.push(c);
    }
    if space {
        out.push(' ');
    }
    out
}
fn blank(node: &TextNode) -> bool {
    matches!(node, TextNode::Run(run) if run.value.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n')))
}
/// The block elements of XHTML and of the RST body; every other element stands inside a line of text.
fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "div"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "pre"
            | "blockquote"
            | "hr"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "td"
            | "th"
            | "caption"
            | "colgroup"
            | "col"
            | "address"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "fields"
            | "field"
            | "attribution"
            | "directive"
            | "hyperlink-target"
    )
}
fn block(node: &TextNode) -> bool {
    matches!(node, TextNode::Element { tag, .. } if is_block(&tag.value))
}
/// What a node is to the matching of a text with the text written from it: a run, an element inside a line, a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Shape {
    Run,
    Inline,
    Block,
}
fn shape(node: &TextNode) -> Shape {
    match node {
        TextNode::Run(_) => Shape::Run,
        TextNode::Element { tag, .. } => {
            if is_block(&tag.value) {
                Shape::Block
            } else {
                Shape::Inline
            }
        }
    }
}
fn span_of(node: &TextNode) -> Option<(usize, usize)> {
    match node {
        TextNode::Run(run) => run.span.as_ref(),
        TextNode::Element { span, .. } => span.as_ref(),
    }
    .map(|span| (span.start, span.end))
}
/// The nodes of a written text that keep the span of the source node they were written from, by span and shape: their
/// address and, for a run, its text. A run joined from several has no span; an element the conversion makes has none, or
/// the span of an inline element where it is a paragraph around a line.
type Written<'t> = BTreeMap<((usize, usize), Shape), (String, Option<&'t str>)>;
fn written<'t>(nodes: &'t [TextNode], address: &str, found: &mut Written<'t>) {
    for (ordinal, node) in nodes.iter().enumerate() {
        let here = format!("{address}/{ordinal}");
        if let Some(span) = span_of(node) {
            found.entry((span, shape(node))).or_insert((
                here.clone(),
                match node {
                    TextNode::Run(run) => Some(run.value.as_str()),
                    TextNode::Element { .. } => None,
                },
            ));
        }
        if let TextNode::Element { children, .. } = node {
            written(children, &format!("{here}/c"), found);
        }
    }
}
/// Adjacent runs are one run, and a run without text is none: what a reader of the target returns.
fn joined(nodes: Vec<TextNode>) -> Vec<TextNode> {
    let mut out: Vec<TextNode> = Vec::with_capacity(nodes.len());
    for node in nodes {
        match (out.last_mut(), node) {
            (_, TextNode::Run(run)) if run.value.is_empty() => {}
            (Some(TextNode::Run(last)), TextNode::Run(run)) => {
                last.value.push_str(&run.value);
                last.span = None;
            }
            (_, node) => out.push(node),
        }
    }
    out
}
/// One paragraph of a target that writes a paragraph on one line: no white space at its ends.
fn trimmed(mut nodes: Vec<TextNode>) -> Vec<TextNode> {
    if let Some(TextNode::Run(first)) = nodes.first_mut() {
        let kept = first.value.trim_start_matches(' ').to_owned();
        if kept.len() != first.value.len() {
            first.value = kept;
        }
    }
    if let Some(TextNode::Run(last)) = nodes.last_mut() {
        let kept = last.value.trim_end_matches(' ').to_owned();
        if kept.len() != last.value.len() {
            last.value = kept;
        }
    }
    joined(nodes)
}
/// Every run below a node, in order.
fn runs(nodes: &[TextNode], out: &mut String) {
    for node in nodes {
        match node {
            TextNode::Run(run) => out.push_str(&run.value),
            TextNode::Element { tag, children, .. } => {
                if tag.value == "br" {
                    out.push(' ');
                }
                runs(children, out);
            }
        }
    }
}
/// The scheme of a link address, where it has one (RFC 3986, 3.1).
fn scheme(address: &str) -> Option<&str> {
    let end = address.find([':', '/', '?', '#'])?;
    let candidate = &address[..end];
    (address.as_bytes()[end] == b':'
        && candidate.starts_with(|c: char| c.is_ascii_alphabetic())
        && candidate
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-')))
    .then_some(candidate)
}
impl Texts<'_> {
    /// Drop a construct the target cannot spell and keep what it holds.
    fn reduce(&mut self, address: &str, span: &Span, what: &str) -> Result<()> {
        if !self.loss.reduce {
            return match self.unreduced {
                Some(code) => Err(unsupported(
                    code,
                    format!(
                        "{what} has no spelling in the target; select text: reduce to keep its text and drop the construct"
                    ),
                    at(span),
                )),
                None => self.loss.require(TEXT, what, at(span)),
            };
        }
        self.losses.drop_construct(address, TEXT, self.rule);
        self.reduced = true;
        Ok(())
    }
    /// Drop the attributes of a construct that the target has no place for.
    fn attributes(
        &mut self,
        address: &str,
        attributes: &[(Spanned<String>, Spanned<String>)],
        kept: &[&str],
    ) -> Result<()> {
        for (name, _) in attributes
            .iter()
            .filter(|(name, _)| !kept.contains(&name.value.as_str()))
        {
            if !self.loss.reduce {
                return match self.unreduced {
                    Some(code) => Err(unsupported(
                        code,
                        format!(
                            "the attribute {} has no spelling in the target; select text: reduce to drop it",
                            name.value
                        ),
                        at(&name.span),
                    )),
                    None => self.loss.require(
                        TEXT,
                        &format!("the attribute {}", name.value),
                        at(&name.span),
                    ),
                };
            }
            match self.attribute_rule {
                Some(rule) => self.losses.drop_by(
                    format!("{address}/{}", super::super::loss::token(&name.value)),
                    TEXT,
                    rule,
                ),
                None => self.losses.drop(
                    format!("{address}/{}", super::super::loss::token(&name.value)),
                    TEXT,
                ),
            }
            self.reduced = true;
        }
        Ok(())
    }
    /// The place of a nested need in its parent's text (`{e: need, id}`): the outline carries the nesting, so the marker goes under outline loss.
    fn nested(&mut self, address: &str, span: &Span) -> Result<()> {
        self.loss.require(
            OUTLINE,
            "the place of a nested need in its parent's text",
            at(span),
        )?;
        // Stated by the conversion's one excluding `rst/text-node` row, whose condition names a need's place beside the constructs it drops.
        match self.rule {
            Some(rule) => self.losses.drop_by(address.to_owned(), OUTLINE, rule),
            None => self.losses.drop(address.to_owned(), OUTLINE),
        }
        Ok(())
    }
    fn never<T>(&self, span: &Span, what: &str) -> Result<T> {
        Err(unsupported(
            self.construct,
            format!("{what} has no spelling in the target and no reduction keeps it"),
            at(span),
        ))
    }

    /// State where each node of a source text went in the text written from it (`output`, at `out`): a node that stands at
    /// another address than its own, or than the one its moved parent gives it, is moved there by the table's carrying rule of
    /// its kind; a run that went into a joined run is excluded by the table's excluding rule for a joined run; a construct that
    /// went is excluded with everything below it that is not stated otherwise, under the policy and rule it was dropped by.
    fn account(
        &mut self,
        source: &[TextNode],
        src: &str,
        output: &[TextNode],
        out: &str,
        run_rule: super::super::loss::By,
    ) {
        let mut found = Written::new();
        written(output, out, &mut found);
        self.walk(source, src, None, &found, run_rule);
    }
    fn walk(
        &mut self,
        nodes: &[TextNode],
        address: &str,
        expected: Option<&str>,
        found: &Written<'_>,
        run_rule: super::super::loss::By,
    ) {
        for (ordinal, node) in nodes.iter().enumerate() {
            let here = format!("{address}/{ordinal}");
            // Where the node stands where nothing is stated for it: its own address, or the one a moved parent gives it.
            let standing =
                expected.map_or_else(|| here.clone(), |base| format!("{base}/{ordinal}"));
            let place = span_of(node).and_then(|span| found.get(&(span, shape(node))));
            match (node, place) {
                (TextNode::Run(run), Some((there, value))) => {
                    if *value == Some(run.value.as_str()) && *there != standing {
                        self.losses.moved(here, there.clone(), run_rule);
                    }
                }
                (TextNode::Run(_), None) => match (blank(node), self.joined) {
                    // White space between blocks is spelling.
                    (true, _) => self.losses.drop(here, NORMALIZATION),
                    (_, Some(rule)) => self.losses.drop_by(here, TEXT, rule),
                    (_, None) => self.losses.drop(here, TEXT),
                },
                (TextNode::Element { children, .. }, Some((there, _))) => {
                    if *there != standing
                        && let Some(rule) = self.block_rule
                    {
                        self.losses.moved(here.clone(), there.clone(), rule);
                    }
                    self.walk(
                        children,
                        &format!("{here}/c"),
                        Some(format!("{there}/c").as_str()),
                        found,
                        run_rule,
                    );
                }
                (TextNode::Element { children, .. }, None) => {
                    // The construct went: what it held is stated below, the construct itself with all else it held by the statement that dropped it.
                    if let Some(dropped) = self.losses.dropped.iter_mut().rev().find(|dropped| {
                        dropped.address == here && dropped.extent == Extent::Construct
                    }) {
                        dropped.extent = Extent::Subtree;
                    }
                    self.walk(
                        children,
                        &format!("{here}/c"),
                        Some(format!("{standing}/c").as_str()),
                        found,
                        run_rule,
                    );
                }
            }
        }
    }

    // ReqIF XHTML into the body of a need.

    /// The XHTML of a ReqIF value as RST blocks. The `div` or `p` of a plain sentence is the paragraph, at the same address.
    pub fn reqif_to_rst(&mut self, text: &Text, address: &str) -> Result<Text> {
        let body = self.reqif_body(text, address)?;
        self.account(text, address, &body, address, ("reqif/text-run", ""));
        Ok(body)
    }
    fn reqif_body(&mut self, text: &Text, address: &str) -> Result<Text> {
        if let [
            TextNode::Element {
                tag,
                attributes,
                children,
                span,
            },
        ] = text.as_slice()
            && matches!(tag.value.as_str(), "div" | "p")
        {
            let root = format!("{address}/0");
            self.attributes(&root, attributes, &[])?;
            if tag.value == "p" || !children.iter().any(block) {
                let line = trimmed(self.xhtml_inline(children, &format!("{root}/c"))?);
                return Ok(if line.is_empty() {
                    Vec::new()
                } else {
                    vec![element("p", Vec::new(), line, span.clone())]
                });
            }
            // A wrapper around blocks is what only XHTML has: the blocks stand in the body themselves, each moved to its place.
            self.losses.drop_construct(root.clone(), RESIDUE, self.rule);
            return self.xhtml_flow(children, &format!("{root}/c"));
        }
        self.xhtml_flow(text, address)
    }
    /// State the moves of the block elements of `children` (at `from/k`) to the blocks of `out` (at `to/j`): the k-th block element is the j-th
    /// block written from one, in order. A run of text that becomes a paragraph of its own is a new block, not a move.
    fn blocks_moved(&mut self, children: &[TextNode], from: &str, out: &[TextNode], to: &str) {
        let Some(rule) = self.block_rule else { return };
        let sources: Vec<(usize, &TextNode)> = children
            .iter()
            .enumerate()
            .filter(|(_, node)| block(node))
            .collect();
        let targets: Vec<(usize, &TextNode)> = out
            .iter()
            .enumerate()
            .filter(|(_, node)| matches!(node, TextNode::Element { span: Some(_), .. }))
            .collect();
        for ((k, source), (j, _)) in sources.iter().zip(targets) {
            let TextNode::Element { span, .. } = source else {
                continue;
            };
            if out.get(j).is_some_and(
                |written| matches!(written, TextNode::Element { span: found, .. } if found == span),
            ) {
                self.losses
                    .moved(format!("{from}/{k}"), format!("{to}/{j}"), rule);
            }
        }
    }
    /// Text and blocks side by side: each run of text is a paragraph.
    fn xhtml_flow(&mut self, nodes: &[TextNode], address: &str) -> Result<Vec<TextNode>> {
        let (mut out, mut line, mut first) = (Vec::new(), Vec::new(), None);
        let flush = |texts: &mut Self,
                     line: &mut Vec<(usize, &TextNode)>,
                     out: &mut Vec<TextNode>,
                     first: &mut Span|
         -> Result<()> {
            let mut converted = Vec::new();
            for (ordinal, node) in line.drain(..) {
                converted.extend(texts.xhtml_inline_one(node, &format!("{address}/{ordinal}"))?);
            }
            let converted = trimmed(joined(converted));
            if !converted.is_empty() {
                out.push(element("p", Vec::new(), converted, first.take()));
            }
            Ok(())
        };
        for (ordinal, node) in nodes.iter().enumerate() {
            let TextNode::Element {
                tag,
                attributes,
                children,
                span,
            } = node
            else {
                line.push((ordinal, node));
                continue;
            };
            if !is_block(&tag.value) {
                if first.is_none() {
                    first = span.clone();
                }
                line.push((ordinal, node));
                continue;
            }
            flush(self, &mut line, &mut out, &mut first)?;
            let here = format!("{address}/{ordinal}");
            let below = format!("{here}/c");
            match tag.value.as_str() {
                "p" => {
                    self.attributes(&here, attributes, &[])?;
                    let converted = trimmed(self.xhtml_inline(children, &below)?);
                    if !converted.is_empty() {
                        out.push(element("p", Vec::new(), converted, span.clone()));
                    }
                }
                "div" => {
                    self.attributes(&here, attributes, &[])?;
                    self.losses.drop_construct(here.clone(), RESIDUE, self.rule);
                    out.extend(self.xhtml_flow(children, &below)?);
                }
                "ul" | "ol" => {
                    self.attributes(&here, attributes, &[])?;
                    let mut items = Vec::new();
                    for (ordinal, item) in children.iter().enumerate() {
                        match item {
                            TextNode::Element {
                                tag,
                                attributes,
                                children,
                                span,
                            } if tag.value == "li" => {
                                self.attributes(&format!("{below}/{ordinal}"), attributes, &[])?;
                                items.push(element(
                                    "li",
                                    Vec::new(),
                                    self.xhtml_flow(children, &format!("{below}/{ordinal}/c"))?,
                                    span.clone(),
                                ));
                            }
                            _ if blank(item) => {}
                            _ => {
                                return self
                                    .never(span, "a list that holds something else than items");
                            }
                        }
                    }
                    out.push(element(&tag.value, Vec::new(), items, span.clone()));
                }
                "pre" => {
                    self.attributes(&here, attributes, &[])?;
                    for (ordinal, child) in children.iter().enumerate() {
                        if let TextNode::Element { span, .. } = child {
                            self.reduce(
                                &format!("{below}/{ordinal}"),
                                span,
                                "markup inside preformatted text",
                            )?;
                        }
                    }
                    let mut text = String::new();
                    runs(children, &mut text);
                    // One run is that run; runs joined from several have no span of their own.
                    let kept = match children.as_slice() {
                        [TextNode::Run(only)] => only.span.clone(),
                        _ => None,
                    };
                    out.push(element(
                        "pre",
                        Vec::new(),
                        vec![TextNode::Run(Spanned {
                            value: text,
                            span: kept,
                        })],
                        span.clone(),
                    ));
                }
                "blockquote" => {
                    self.attributes(&here, attributes, &[])?;
                    out.push(element(
                        "blockquote",
                        Vec::new(),
                        self.xhtml_flow(children, &below)?,
                        span.clone(),
                    ));
                }
                "hr" => {
                    self.attributes(&here, attributes, &[])?;
                    out.push(element("hr", Vec::new(), Vec::new(), span.clone()));
                }
                other => return self.never(span, &format!("the block {other}")),
            }
        }
        flush(self, &mut line, &mut out, &mut first)?;
        Ok(out)
    }
    fn xhtml_inline(&mut self, nodes: &[TextNode], address: &str) -> Result<Vec<TextNode>> {
        let mut out = Vec::new();
        for (ordinal, node) in nodes.iter().enumerate() {
            out.extend(self.xhtml_inline_one(node, &format!("{address}/{ordinal}"))?);
        }
        Ok(joined(out))
    }
    fn xhtml_inline_one(&mut self, node: &TextNode, address: &str) -> Result<Vec<TextNode>> {
        let (tag, attributes, children, span) = match node {
            TextNode::Run(run) => {
                return Ok(vec![TextNode::Run(Spanned {
                    value: collapsed(&run.value),
                    span: run.span.clone(),
                })]);
            }
            TextNode::Element {
                tag,
                attributes,
                children,
                span,
            } => (tag.value.as_str(), attributes, children, span),
        };
        let below = format!("{address}/c");
        let name = match tag {
            "b" | "strong" => "strong",
            "i" | "em" => "em",
            "code" | "sub" | "sup" => tag,
            "a" if attributes.iter().any(|(name, _)| name.value == "href") => "a",
            "object" => return self.never(span, "an embedded object"),
            tag if is_block(tag) => {
                return self.never(span, &format!("the block {tag} inside a line of text"));
            }
            // Formatting without a counterpart: the text it holds stays.
            _ => {
                self.reduce(address, span, &format!("the construct {tag}"))?;
                return self.xhtml_inline(children, &below);
            }
        };
        let kept: &[&str] = if name == "a" { &["href"] } else { &[] };
        self.attributes(address, attributes, kept)?;
        let attributes: Vec<_> = attributes
            .iter()
            .filter(|(name, _)| kept.contains(&name.value.as_str()))
            .cloned()
            .collect();
        if let Some((_, href)) = attributes.first()
            && scheme(&href.value).is_some_and(|scheme| {
                !["http", "https", "mailto", "ftp"]
                    .iter()
                    .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
            })
        {
            return Err(unsupported(
                self.scheme,
                format!(
                    "the link address {:?} has a scheme other than http, https, mailto or ftp: Sphinx would render it as a live link",
                    href.value
                ),
                at(&href.span),
            ));
        }
        let inner = self.xhtml_inline(children, &below)?;
        // RST inline markup holds one run and does not nest.
        match inner.as_slice() {
            [TextNode::Run(_)] => Ok(vec![element(name, attributes, inner, span.clone())]),
            _ => {
                self.reduce(
                    address,
                    span,
                    &format!("the construct {tag} around nested markup or no text"),
                )?;
                Ok(inner)
            }
        }
    }

    // The body of a need into ReqIF XHTML.

    /// The content of a need as the XHTML of a ReqIF value: one `div`, which is the paragraph of a plain sentence at the same address.
    pub fn rst_to_reqif(&mut self, text: &Text, address: &str) -> Result<Text> {
        let body = self.rst_body(text, address)?;
        self.account(text, address, &body, address, ("rst/text-run", ""));
        Ok(body)
    }
    fn rst_body(&mut self, text: &Text, address: &str) -> Result<Text> {
        if text.is_empty() {
            return Ok(Vec::new());
        }
        if let [
            TextNode::Element {
                tag,
                attributes,
                children,
                span,
            },
        ] = text.as_slice()
            && tag.value == "p"
            && attributes.is_empty()
        {
            return Ok(vec![element(
                "div",
                Vec::new(),
                self.rst_inline(children, &format!("{address}/0/c"))?,
                span.clone(),
            )]);
        }
        Ok(vec![element(
            "div",
            Vec::new(),
            self.rst_blocks(text, address)?,
            None,
        )])
    }
    fn carried(
        &self,
        tag: &str,
        attributes: &[(Spanned<String>, Spanned<String>)],
        span: &Span,
    ) -> Result<()> {
        if tag == "directive" || attributes.iter().any(|(name, _)| name.value == "raw") {
            return Err(unsupported(
                self.directive,
                format!(
                    "the content of a need holds a {tag} that is carried and not read: no other format has a place for it"
                ),
                at(span),
            ));
        }
        Ok(())
    }
    fn rst_blocks(&mut self, nodes: &[TextNode], address: &str) -> Result<Vec<TextNode>> {
        let mut out = Vec::new();
        for (ordinal, node) in nodes.iter().enumerate() {
            let here = format!("{address}/{ordinal}");
            let below = format!("{here}/c");
            let TextNode::Element {
                tag,
                attributes,
                children,
                span,
            } = node
            else {
                out.push(node.clone());
                continue;
            };
            if tag.value == "need" {
                self.nested(&here, span)?;
                continue;
            }
            self.carried(&tag.value, attributes, span)?;
            match tag.value.as_str() {
                "p" => {
                    self.attributes(&here, attributes, &[])?;
                    out.push(element(
                        "p",
                        Vec::new(),
                        self.rst_inline(children, &below)?,
                        span.clone(),
                    ));
                }
                "ul" | "ol" => {
                    self.attributes(&here, attributes, &[])?;
                    let mut items = Vec::new();
                    for (ordinal, item) in children.iter().enumerate() {
                        match item {
                            TextNode::Element {
                                tag,
                                children,
                                span,
                                ..
                            } if tag.value == "li" => items.push(element(
                                "li",
                                Vec::new(),
                                self.rst_blocks(children, &format!("{below}/{ordinal}/c"))?,
                                span.clone(),
                            )),
                            _ => {
                                return self
                                    .never(span, "a list that holds something else than items");
                            }
                        }
                    }
                    out.push(element(&tag.value, Vec::new(), items, span.clone()));
                }
                "pre" => {
                    self.attributes(&here, attributes, &[])?;
                    out.push(element("pre", Vec::new(), children.clone(), span.clone()));
                }
                "hr" => out.push(element("hr", Vec::new(), Vec::new(), span.clone())),
                "blockquote" => {
                    let mut inner = Vec::new();
                    for (ordinal, child) in children.iter().enumerate() {
                        match child {
                            // An attribution is a paragraph to XHTML.
                            TextNode::Element {
                                tag,
                                children,
                                span,
                                ..
                            } if tag.value == "attribution" => {
                                self.reduce(
                                    &format!("{below}/{ordinal}"),
                                    span,
                                    "the attribution of a block quote",
                                )?;
                                inner.push(element(
                                    "p",
                                    Vec::new(),
                                    self.rst_inline(children, &format!("{below}/{ordinal}/c"))?,
                                    span.clone(),
                                ));
                            }
                            _ => inner.extend(
                                self.rst_blocks(std::slice::from_ref(child), &below).map(
                                    |mut blocks| {
                                        blocks.truncate(1);
                                        blocks
                                    },
                                )?,
                            ),
                        }
                    }
                    out.push(element("blockquote", Vec::new(), inner, span.clone()));
                }
                // Any other block of the body: its blocks stay, the construct goes.
                other => {
                    self.reduce(&here, span, &format!("the block {other}"))?;
                    let mut inner = Vec::new();
                    for (ordinal, child) in children.iter().enumerate() {
                        match child {
                            TextNode::Element {
                                tag,
                                children,
                                span,
                                ..
                            } if !is_block(&tag.value)
                                || matches!(tag.value.as_str(), "field" | "dt" | "dd") =>
                            {
                                if is_block(&tag.value) {
                                    self.reduce(
                                        &format!("{below}/{ordinal}"),
                                        span,
                                        &format!("the block {}", tag.value),
                                    )?;
                                }
                                if children.iter().any(block) {
                                    inner.extend(
                                        self.rst_blocks(children, &format!("{below}/{ordinal}/c"))?,
                                    );
                                } else {
                                    inner.push(element(
                                        "p",
                                        Vec::new(),
                                        self.rst_inline(children, &format!("{below}/{ordinal}/c"))?,
                                        span.clone(),
                                    ));
                                }
                            }
                            TextNode::Run(_) => {
                                inner.push(element("p", Vec::new(), vec![child.clone()], None))
                            }
                            _ => {
                                inner.extend(self.rst_blocks(std::slice::from_ref(child), &below)?)
                            }
                        }
                    }
                    out.extend(inner);
                }
            }
        }
        Ok(out)
    }
    fn rst_inline(&mut self, nodes: &[TextNode], address: &str) -> Result<Vec<TextNode>> {
        let mut out = Vec::new();
        for (ordinal, node) in nodes.iter().enumerate() {
            let here = format!("{address}/{ordinal}");
            let TextNode::Element {
                tag,
                attributes,
                children,
                span,
            } = node
            else {
                out.push(node.clone());
                continue;
            };
            self.carried(&tag.value, attributes, span)?;
            let name = match tag.value.as_str() {
                // Guide 2.8: bold is `b`, italic is `i`.
                "strong" => "b",
                "em" => "i",
                "code" | "sub" | "sup" => tag.value.as_str(),
                "a" if attributes.iter().any(|(name, _)| name.value == "href") => "a",
                // A role, a reference by name, a target: the written text stays under reduction.
                other => {
                    self.reduce(&here, span, &format!("the construct {other}"))?;
                    out.extend(self.rst_inline(children, &format!("{here}/c"))?);
                    continue;
                }
            };
            let kept: &[&str] = if name == "a" { &["href"] } else { &[] };
            self.attributes(&here, attributes, kept)?;
            out.push(element(
                name,
                attributes
                    .iter()
                    .filter(|(name, _)| kept.contains(&name.value.as_str()))
                    .cloned()
                    .collect(),
                self.rst_inline(children, &format!("{here}/c"))?,
                span.clone(),
            ));
        }
        Ok(joined(out))
    }

    // Any text into the paragraphs of a SysML documentation.

    /// A text as paragraphs of one single-line run each. A plain paragraph stays at its address; everything else is reduced to its runs.
    #[expect(
        clippy::wrong_self_convention,
        reason = "J-INTERFACE: converts a text with the converter's state; self is the converter, not the value converted"
    )]
    pub fn to_paragraphs(&mut self, text: &Text, address: &str) -> Result<Text> {
        let run = |run: &Spanned<String>, span: &Span| -> Option<TextNode> {
            let value = collapsed(&run.value).trim_matches(' ').to_owned();
            (!value.is_empty()).then(|| {
                element(
                    "p",
                    Vec::new(),
                    vec![TextNode::Run(Spanned {
                        value,
                        span: run.span.clone(),
                    })],
                    span.clone(),
                )
            })
        };
        let plain = |node: &TextNode| -> Option<Option<TextNode>> {
            match node {
                TextNode::Element {
                    tag,
                    attributes,
                    children,
                    span,
                } if matches!(tag.value.as_str(), "p" | "div") && attributes.is_empty() => {
                    match children.as_slice() {
                        [TextNode::Run(only)] => Some(run(only, span)),
                        [] => Some(None),
                        _ => None,
                    }
                }
                _ => None,
            }
        };
        if let Some(paragraphs) = text.iter().map(plain).collect::<Option<Vec<_>>>() {
            return Ok(paragraphs.into_iter().flatten().collect());
        }
        // The XHTML wrapper around plain paragraphs is what only ReqIF has.
        if let [
            TextNode::Element {
                tag,
                attributes,
                children,
                ..
            },
        ] = text.as_slice()
            && tag.value == "div"
            && attributes.is_empty()
            && let Some(paragraphs) = children
                .iter()
                .filter(|child| !blank(child))
                .map(plain)
                .collect::<Option<Vec<_>>>()
        {
            self.losses
                .drop_construct(format!("{address}/0"), RESIDUE, self.rule);
            let paragraphs: Vec<TextNode> = paragraphs.into_iter().flatten().collect();
            self.blocks_moved(children, &format!("{address}/0/c"), &paragraphs, address);
            return Ok(paragraphs);
        }
        let mut out = Vec::new();
        let mut line = String::new();
        self.flatten(text, address, true, &mut line, &mut out)?;
        if let Some(paragraph) = run(&Spanned::derived(std::mem::take(&mut line)), &None) {
            out.push(paragraph);
        }
        Ok(out)
    }
    fn flatten(
        &mut self,
        nodes: &[TextNode],
        address: &str,
        top: bool,
        line: &mut String,
        out: &mut Vec<TextNode>,
    ) -> Result<()> {
        // Runs beside a construct that is reduced join into one run of the paragraph: each is excluded as joined, by the table's excluding row
        // for any kind; its text survives inside the joined run. A run that is not joined keeps its ordinary rule.
        let joins = !top
            && nodes
                .iter()
                .any(|node| matches!(node, TextNode::Element { .. }));
        let flush = |line: &mut String, out: &mut Vec<TextNode>| {
            let value = collapsed(&std::mem::take(line))
                .trim_matches(' ')
                .to_owned();
            if !value.is_empty() {
                out.push(element(
                    "p",
                    Vec::new(),
                    vec![TextNode::Run(Spanned::derived(value))],
                    None,
                ));
            }
        };
        for (ordinal, node) in nodes.iter().enumerate() {
            let here = format!("{address}/{ordinal}");
            match node {
                TextNode::Run(run) => {
                    if joins {
                        match self.joined {
                            Some(rule) => self.losses.drop_by(here.clone(), TEXT, rule),
                            None => self.losses.drop(here.clone(), TEXT),
                        }
                    }
                    line.push_str(&run.value);
                }
                TextNode::Element { tag, span, .. } if tag.value == "need" => {
                    self.nested(&here, span)?
                }
                TextNode::Element {
                    tag,
                    attributes,
                    children,
                    span,
                } => {
                    self.carried(&tag.value, attributes, span)?;
                    // A paragraph at the top stays a paragraph; the `div` around blocks is what only XHTML has.
                    if top && matches!(tag.value.as_str(), "p" | "div") && attributes.is_empty() {
                        if children.iter().any(block) {
                            self.losses.drop_construct(here.clone(), RESIDUE, self.rule);
                        }
                    } else {
                        self.reduce(&here, span, &format!("the construct {}", tag.value))?;
                        // Its runs join the paragraph's run: the construct goes whole, by its own excluding row.
                        if !top
                            && let Some(dropped) =
                                self.losses.dropped.last_mut().filter(|dropped| {
                                    dropped.address == here && dropped.extent == Extent::Construct
                                })
                        {
                            dropped.extent = Extent::Subtree;
                        }
                    }
                    if tag.value == "br" {
                        line.push(' ');
                    }
                    if is_block(&tag.value) {
                        flush(line, out);
                    }
                    self.flatten(children, &format!("{here}/c"), false, line, out)?;
                    if is_block(&tag.value) {
                        flush(line, out);
                    }
                }
            }
        }
        Ok(())
    }
}
/// The paragraphs of a SysML documentation as the XHTML of a ReqIF value: one paragraph is the `div` itself.
pub(super) fn sysml_to_reqif(
    text: &Text,
    address: &str,
    losses: &mut Losses,
    rule: Option<super::super::loss::By>,
) -> Text {
    match text.as_slice() {
        [] => Vec::new(),
        [TextNode::Element { children, span, .. }] => {
            vec![element("div", Vec::new(), children.clone(), span.clone())]
        }
        _ => {
            // Several paragraphs stand in one div: each moves from /text/k to /text/0/c/k.
            if let Some(rule) = rule {
                for k in 0..text.len() {
                    losses.moved(format!("{address}/{k}"), format!("{address}/0/c/{k}"), rule);
                }
            }
            vec![element("div", Vec::new(), text.clone(), None)]
        }
    }
}
