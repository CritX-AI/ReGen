// SPDX-License-Identifier: Apache-2.0
//! Checked HTML body fragments. Write from the source tree, read the product
//! with its own parser and compare the two trees before releasing the bytes.
use super::{
    Child, Document, Element, Grammar, StreamOut, escaped_segments, profile::XHTML_NAMESPACE,
};
use crate::{
    Context,
    html_conversion::{Body, BodyChild, reader},
    source::{Budget, check_cancel, unsupported},
};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{DiagnosticPhase, Disposition, Limits},
};

mod tables;
pub(crate) use tables::{FROM_HTML, TO_HTML};

fn envelope(at: usize) -> Error {
    unsupported(
        "html_xhtml_envelope",
        "use only html with the default XHTML namespace, an optional empty head and one plain body",
        at,
    )
}

fn space(doc: &Document<'_>, child: Child) -> bool {
    matches!(child, Child::Text(i) if doc.text(i).value.bytes().all(super::is_space))
}

// A document's child numbers include whitespace, even outside the body.
fn body(doc: &Document<'_>, bytes: &[u8]) -> Result<(usize, usize)> {
    if let Some(extra) = doc.presentation.misc.first() {
        return Err(envelope(extra.span.start));
    }
    let root = doc.element(doc.root());
    // With comments, instructions and doctypes excluded, the parsed prolog
    // contains only encoding/version syntax, whitespace and any standalone flag.
    if bytes
        .get(..root.tag.start)
        .is_some_and(|prolog| prolog.windows(10).any(|s| s == b"standalone"))
    {
        return Err(envelope(0));
    }
    if root.name != "html"
        || !root.attributes.is_empty()
        || !matches!(root.declarations.as_slice(), [("", _)])
        || doc.presentation.declarations(doc.root()).count() != 1
    {
        return Err(envelope(root.tag.start));
    }
    let mut head = false;
    let mut body = None;
    for (ordinal, &child) in root.children.iter().enumerate() {
        if space(doc, child) {
            continue;
        }
        let Child::Element(i) = child else {
            return Err(envelope(root.tag.end));
        };
        let el = doc.element(i);
        if body.is_some()
            || !el.attributes.is_empty()
            || doc.presentation.declarations(i).next().is_some()
        {
            return Err(envelope(el.tag.start));
        }
        match el.name {
            "head" if !head && el.children.iter().all(|child| space(doc, *child)) => head = true,
            "body" => body = Some((ordinal, i)),
            _ => return Err(envelope(el.tag.start)),
        }
    }
    body.ok_or_else(|| envelope(root.tag.start))
}

fn void(name: &str) -> bool {
    matches!(name, "br" | "hr" | "img")
}

fn element(name: &str, at: usize) -> Result<()> {
    if void(name)
        || matches!(
            name,
            "h1" | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "p"
                | "blockquote"
                | "pre"
                | "code"
                | "div"
                | "span"
                | "section"
                | "article"
                | "ul"
                | "ol"
                | "li"
                | "table"
                | "thead"
                | "tbody"
                | "tr"
                | "th"
                | "td"
                | "a"
                | "em"
                | "strong"
                | "b"
                | "i"
                | "s"
                | "small"
                | "sub"
                | "sup"
                | "kbd"
                | "samp"
                | "mark"
                | "del"
                | "ins"
        )
    {
        Ok(())
    } else {
        Err(unsupported(
            "html_xhtml_element",
            "use a supported HTML body element, not active, foreign or document markup",
            at,
        ))
    }
}

// Restrict the vocabulary; do not resolve, fetch or rewrite a destination.
fn destination(value: &str) -> bool {
    let value = value.trim_start_matches(|c| c <= ' ');
    match value.find([':', '/', '?', '#']) {
        Some(at) if value.as_bytes().get(at) == Some(&b':') => value.get(..at).is_some_and(|s| {
            ["https", "http", "mailto"]
                .iter()
                .any(|scheme| s.eq_ignore_ascii_case(scheme))
        }),
        _ => true,
    }
}

fn attribute(tag: &str, key: &str, value: &str, at: usize) -> Result<()> {
    let accepted = match (tag, key) {
        (_, "class" | "id" | "title" | "lang" | "dir" | "role")
        | ("ol", "start" | "type" | "reversed")
        | ("li", "value")
        | ("img", "alt" | "width" | "height")
        | ("a", "rel" | "hreflang") => true,
        ("a", "href") | ("img", "src") => destination(value),
        _ => key
            .strip_prefix("data-")
            .or_else(|| key.strip_prefix("aria-"))
            .is_some_and(|tail| {
                !tail.is_empty()
                    && tail.bytes().all(|b| {
                        b.is_ascii_lowercase()
                            || b.is_ascii_digit()
                            || matches!(b, b'-' | b'_' | b'.')
                    })
            }),
    };
    if !accepted {
        return Err(unsupported(
            "html_xhtml_attribute",
            "use supported unprefixed attributes and relative, HTTP(S) or mailto destinations",
            at,
        ));
    }
    Ok(())
}

impl StreamOut<'_> {
    fn value(&mut self, value: &str, attribute: bool, at: usize) -> Result<()> {
        self.budget
            .scalar(value.len(), "markup text or attribute")?;
        if super::first_illegal(value).is_some() {
            return Err(unsupported(
                "html_xhtml_character",
                "use characters permitted in XML 1.0",
                at,
            ));
        }
        escaped_segments(value, attribute, |s| {
            check_cancel(self.budget.cancel)?;
            self.raw(s)
        })
    }

    fn attr(&mut self, tag: &str, key: &str, value: &str, at: usize) -> Result<()> {
        attribute(tag, key, value, at)?;
        self.raw(" ")?;
        self.raw(key)?;
        self.raw("=\"")?;
        self.value(value, true, at)?;
        self.raw("\"")
    }

    fn close(&mut self, name: &str) -> Result<()> {
        self.raw("</")?;
        self.raw(name)?;
        self.raw(">")
    }

    // All admitted attributes are unprefixed. Order their borrowed entries
    // by local name, as the XHTML normalizer does, without copying values.
    fn xhtml_attributes(
        &mut self,
        tag: &str,
        attributes: &[(String, String, String)],
        at: usize,
    ) -> Result<()> {
        let Some(first) = attributes.first() else {
            return Ok(());
        };
        let mut order = [first; super::MAX_ATTRIBUTES];
        let order = order.get_mut(..attributes.len()).ok_or_else(|| {
            crate::source::exceeded(
                "attributes_per_element",
                "use at most 64 attributes on an XHTML element",
                65,
                64,
                regen_core::Quantity::Fields,
            )
            .at(at)
        })?;
        for (slot, attr) in order.iter_mut().zip(attributes) {
            if attr.1.len() > super::MAX_NAME_BYTES {
                return Err(crate::source::exceeded(
                    "name_bytes",
                    "use XHTML attribute names of at most 256 bytes",
                    257,
                    256,
                    regen_core::Quantity::Bytes,
                )
                .at(at));
            }
            *slot = attr;
        }
        order.sort_unstable_by_key(|&attr| &attr.1);
        for (_, key, value) in order {
            self.attr(tag, key, value, at)?;
        }
        Ok(())
    }

    // The start tag waits for the first child, including for the body itself.
    fn xhtml(&mut self, tag: &str, parent: &dyn Body, start: usize) -> Result<()> {
        let mut i = 0;
        while let Some(child) = parent.child(i)? {
            self.budget.unit()?;
            if i == 0 {
                self.raw(">")?;
            }
            match child {
                BodyChild::Text { text, .. } => self.value(text, false, start)?,
                BodyChild::Element {
                    name,
                    attributes,
                    children,
                    at,
                    ..
                } => {
                    element(name, at)?;
                    self.raw("<")?;
                    self.raw(name)?;
                    self.xhtml_attributes(name, attributes, at)?;
                    self.xhtml(name, children, at)?;
                }
            }
            i += 1;
        }
        if i == 0 {
            self.raw("/>")
        } else {
            self.close(tag)
        }
    }

    fn html(&mut self, doc: &Document<'_>, parent: &Element<'_>) -> Result<()> {
        for (index, child) in parent.children.iter().enumerate() {
            self.budget.unit()?;
            match *child {
                Child::Text(i) => {
                    let text = doc.text(i);
                    // The HTML tree builder consumes one initial LF after <pre>.
                    if index == 0 && parent.name == "pre" && text.value.starts_with('\n') {
                        self.raw("\n")?;
                    }
                    self.value(&text.value, false, text.span.start)?;
                }
                Child::Element(i) => {
                    let el = doc.element(i);
                    if doc.presentation.declarations(i).next().is_some()
                        || doc.namespace_name(el.namespace) != XHTML_NAMESPACE
                    {
                        return Err(unsupported(
                            "html_xhtml_node",
                            "inherit the XHTML namespace without additional declarations",
                            el.tag.start,
                        ));
                    }
                    element(el.name, el.tag.start)?;
                    self.raw("<")?;
                    self.raw(el.name)?;
                    for a in &el.attributes {
                        self.attr(el.name, a.name, &a.value, a.span.start)?;
                    }
                    self.raw(">")?;
                    if !void(el.name) {
                        self.html(doc, el)?;
                        self.close(el.name)?;
                    } else if !el.children.is_empty() {
                        return Err(unsupported(
                            "html_xhtml_void",
                            "leave br, hr and img empty",
                            el.tag.start,
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    // The writer already bounded this buffer by output_bytes. The second
    // reader charges its length again, but not its slack or the source tree.
    fn read_back_limits(&self) -> Result<Limits> {
        let len = self.bytes.len() as u64;
        let memory_bytes = self
            .budget
            .charged()
            .checked_sub(len)
            .and_then(|held| self.budget.limits.memory_bytes.checked_sub(held))
            .filter(|&room| room > 0)
            .ok_or_else(|| {
                crate::source::exceeded(
                    "memory_bytes",
                    "markup read-back storage",
                    self.budget.charged().saturating_sub(len).saturating_add(1),
                    self.budget.limits.memory_bytes,
                    regen_core::Quantity::Bytes,
                )
            })?;
        // Parser bounds must be positive even for an empty HTML fragment.
        Ok(Limits {
            stream_bytes: len.max(1),
            input_resource_bytes: len.max(1),
            memory_bytes,
            ..*self.budget.limits
        })
    }
}

fn retain_tree(budget: &mut Budget<'_>, cost: u64, held: usize) -> Result<()> {
    // On read-back the product storage is already charged to the writer.
    let extra = cost.saturating_sub(held as u64);
    budget.charge_named(
        usize::try_from(extra)
            .map_err(|error| Error::limit(format!("markup tree storage: {error}")))?,
        "markup tree storage",
    )
}

fn mismatch() -> Error {
    Error::new(
        Disposition::Unsupported,
        "html_xhtml_relation",
        "use body content that parses with the same nesting, text and attributes in HTML and XHTML",
    )
    .in_phase(DiagnosticPhase::Comparison)
}

struct Check<'a, 'b> {
    doc: &'a Document<'a>,
    context: &'a Context<'a>,
    to_html: bool,
    budget: &'a mut Budget<'b>,
}

impl Check<'_, '_> {
    fn pair(&mut self, html: &str, xml: &str, kind: &str, leaf: &str) -> Result<()> {
        let (table, from, to, source, target) = if self.to_html {
            (&TO_HTML, xml, html, ["xml", leaf], ["html", kind])
        } else {
            (&FROM_HTML, html, xml, ["html", kind], ["xml", leaf])
        };
        let rule = table
            .observed_at("typed_values", &source, Some(&target))
            .ok_or_else(|| Error::missing("body occurrence rule"))?;
        self.budget
            .charge_named(from.len() + to.len() + 192, "body occurrence addresses")?;
        self.context.moved(from, to, rule);
        Ok(())
    }

    // A difference belongs to the XML operand. Keep it separate from reader
    // failures so only the XHTML source direction can report its location.
    fn children(
        &mut self,
        parent: &Element<'_>,
        body: &dyn Body,
        xml: &str,
        html: &str,
    ) -> Result<Option<usize>> {
        let recording = self.context.excluded.is_some();
        let mut ordinal = 0;
        for (i, child) in parent.children.iter().enumerate() {
            check_cancel(self.budget.cancel)?;
            let at = || match *child {
                Child::Element(e) => self.doc.element(e).tag.start,
                Child::Text(t) => self.doc.text(t).span.start,
            };
            let Some(node) = body.child(i)? else {
                return Ok(Some(at()));
            };
            // Only HTML numbers layout whitespace separately.
            let (x, h) = if recording {
                let h = if matches!(node, BodyChild::Text { layout: true, .. }) {
                    format!("{html}.layout{i}")
                } else {
                    let key = format!("{html}.{ordinal}");
                    ordinal += 1;
                    key
                };
                (format!("{xml}/{i}"), h)
            } else {
                (String::new(), String::new())
            };
            match (*child, node) {
                (Child::Text(t), BodyChild::Text { text, .. })
                    if self.doc.text(t).value == text =>
                {
                    if recording {
                        self.pair(&h, &x, "decoded-text", "text")?;
                    }
                }
                (
                    Child::Element(e),
                    BodyChild::Element {
                        name,
                        attributes,
                        children,
                        kind,
                        ..
                    },
                ) => {
                    let el = self.doc.element(e);
                    if el.name != name || el.attributes.len() != attributes.len() {
                        return Ok(Some(el.tag.start));
                    }
                    if recording {
                        self.pair(&h, &format!("{x}/$name"), kind, "name")?;
                    }
                    for a in &el.attributes {
                        if !attributes.iter().any(|(ns, key, value)| {
                            ns.is_empty() && key == a.name && value.as_str() == a.value.as_ref()
                        }) {
                            return Ok(Some(a.span.start));
                        }
                        if recording {
                            self.pair(
                                &format!("{h}@{}", a.name),
                                &format!("{x}/{}/$value", a.name),
                                "attribute",
                                "attribute-value",
                            )?;
                        }
                    }
                    if let Some(at) = self.children(el, children, &x, &h)? {
                        return Ok(Some(at));
                    }
                }
                _ => return Ok(Some(at())),
            }
        }
        Ok(body
            .child(parent.children.len())?
            .is_some()
            .then_some(parent.tag.start))
    }
}

pub(crate) fn convert(
    bytes: &[u8],
    to_html: bool,
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    newline: bool,
) -> Result<Vec<u8>> {
    let reader = reader(context)?;
    let mut out = StreamOut {
        bytes: Vec::new(),
        budget: Budget::new(limits, cancel, 0)?,
    };
    if to_html {
        let (doc, charged) = Document::scan(bytes, limits, cancel, Grammar::Xhtml, true, true)?;
        let (ordinal, i) = body(&doc, bytes)?;
        retain_tree(&mut out.budget, charged, 0)?;
        out.html(&doc, doc.element(i))?;
        let mut difference = None;
        reader
            .body(
                &out.bytes,
                &out.read_back_limits()?,
                cancel,
                &mut |fragment, cost| {
                    retain_tree(&mut out.budget, cost, out.bytes.len())?;
                    difference = Check {
                        doc: &doc,
                        context,
                        to_html,
                        budget: &mut out.budget,
                    }
                    .children(
                        doc.element(i),
                        fragment,
                        &format!("/{ordinal}"),
                        "/node.0",
                    )?;
                    Ok(())
                },
            )
            .map_err(product_error)?;
        if let Some(at) = difference {
            return Err(mismatch().at(at));
        }
    } else {
        reader.body(bytes, limits, cancel, &mut |fragment, cost| {
            retain_tree(&mut out.budget, cost, 0)?;
            out.raw("<html xmlns=\"http://www.w3.org/1999/xhtml\"><body")?;
            out.xhtml("body", fragment, 0)?;
            out.raw("</html>")?;
            if newline {
                out.raw("\n")?;
            }
            let (doc, charged) = Document::scan(
                &out.bytes,
                &out.read_back_limits()?,
                cancel,
                Grammar::Xhtml,
                true,
                true,
            )
            .map_err(product_error)?;
            let (_, i) = body(&doc, &out.bytes).map_err(product_error)?;
            retain_tree(&mut out.budget, charged, out.bytes.len())?;
            let difference = Check {
                doc: &doc,
                context,
                to_html,
                budget: &mut out.budget,
            }
            .children(doc.element(i), fragment, "/0", "/node.0")?;
            if difference.is_some() {
                return Err(mismatch());
            }
            Ok(())
        })?;
    }
    check_cancel(cancel)?;
    Ok(out.bytes)
}

// Never report an offset in a generated product as an input position.
fn product_error(mut error: Error) -> Error {
    if matches!(
        error.disposition,
        Disposition::InvalidInput | Disposition::Unsupported
    ) {
        return mismatch();
    }
    if error.offset.take().is_some() {
        error.phase = DiagnosticPhase::Comparison;
    }
    error
}

#[test]
fn empty_body_still_needs_read_back_storage() -> Result<()> {
    let limits = Limits::bounded();
    let out = StreamOut {
        bytes: Vec::new(),
        budget: Budget::new(&limits, &regen_core::NeverCancel, limits.memory_bytes)?,
    };
    let error = out.read_back_limits().err();
    assert_eq!(
        error.as_ref().map(|e| (e.code, e.message.as_str())),
        Some(("limit_exceeded", "markup read-back storage"))
    );
    Ok(())
}
