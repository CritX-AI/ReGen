// SPDX-License-Identifier: Apache-2.0
//! Conversion of a scripting-disabled WHATWG HTML body fragment. The candidate is
//! rendered and read back before returning it; unsupported structure never disappears.
use super::admission::plain::{self, Batch, Purpose};
use super::{DomNode, Fragment, HtmlDocument, NodeValue, ParsePolicy, Recovery};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, LinkType, Tag};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{EquivalencePolicy, EquivalencePolicyTrivia, Limits},
};
use regen_formats::{
    html_conversion::{Body, BodyChild, Mark, Marks, Reader},
    markdown::{Frontmatter, Occurrence, render_html_in, write_events_in},
    source::{Budget, Quantity, Refusal, unsupported},
};

#[derive(Debug)]
pub struct BodyFragment;
pub const READER: BodyFragment = BodyFragment;
const HTML: &str = "http://www.w3.org/1999/xhtml";
pub(super) fn policy() -> ParsePolicy {
    ParsePolicy {
        fragment: Some(Fragment {
            namespace: HTML.into(),
            local: "body".into(),
            attributes: Vec::new(),
            scripting: false,
            form_ancestor: false,
        }),
        recovery: Recovery::DeclaredRecovery,
        scripting: false,
    }
}
fn local(node: &DomNode) -> &str {
    match &node.value {
        NodeValue::Element { local, .. } => local,
        _ => "",
    }
}
fn refuse(node: &DomNode, code: &'static str, message: &str) -> Error {
    let mut error = unsupported(code, message, 0);
    error.offset = node.source.as_ref().map(|span| span.start as u64);
    error
}
fn content(node: &DomNode) -> Result<&str> {
    match node.children.as_slice() {
        [] => Ok(""),
        [only] if let NodeValue::Text { text } = &only.value => Ok(text),
        _ => Err(refuse(
            node,
            "html_markdown_code",
            "use literal text inside code",
        )),
    }
}
fn layout(parent: &str, child: &DomNode) -> bool {
    matches!(
        parent,
        "html" | "body" | "blockquote" | "ul" | "ol" | "table" | "thead" | "tbody" | "tr"
    ) && matches!(&child.value, NodeValue::Text {text} if text.bytes().all(|b| b.is_ascii_whitespace()))
}
fn children(node: &DomNode) -> impl Iterator<Item = (&DomNode, Option<&str>)> {
    let mut after_break = false;
    node.children.iter().filter_map(move |child| {
        let previous_break = std::mem::replace(&mut after_break, local(child) == "br");
        if layout(local(node), child) {
            return None;
        }
        if let NodeValue::Text { text } = &child.value {
            let text = if previous_break {
                text.strip_prefix('\n').unwrap_or(text)
            } else {
                text
            };
            return (!text.is_empty()).then_some((child, Some(text)));
        }
        Some((child, None))
    })
}
fn mismatch(left: &DomNode, right: &DomNode, parent: usize) -> Option<usize> {
    let at = left.source.as_ref().map_or(parent, |span| span.start);
    let equal = match (&left.value, &right.value) {
        (
            NodeValue::Element {
                namespace: left_ns,
                local: left_name,
                attributes: left_attrs,
            },
            NodeValue::Element {
                namespace: right_ns,
                local: right_name,
                attributes: right_attrs,
            },
        ) => {
            left_ns == right_ns
                && left_name == right_name
                && left_attrs.len() == right_attrs.len()
                && left_attrs.iter().all(|attr| right_attrs.contains(attr))
        }
        (a, b) => a == b,
    };
    if !equal || left.template.is_some() || right.template.is_some() {
        return Some(at);
    }
    let mut right = children(right);
    for (child, text) in children(left) {
        let Some((peer, other)) = right.next() else {
            return Some(child.source.as_ref().map_or(at, |s| s.start));
        };
        if text.is_some() || other.is_some() {
            if text != other {
                return Some(child.source.as_ref().map_or(at, |s| s.start));
            }
            continue;
        }
        if let Some(difference) = mismatch(child, peer, at) {
            return Some(difference);
        }
    }
    right.next().map(|_| at)
}
pub(super) fn allowed_attribute(local: &str, key: &str) -> bool {
    matches!(
        (local, key),
        ("a", "href" | "title") | ("img", "src" | "alt" | "title") | ("ol", "start")
    )
}
struct Events<'a, 'b, 'c> {
    sequence: Vec<Occurrence<'a>>,
    bad_attribute: Option<(usize, usize)>,
    budget: &'b mut Budget<'c>,
}
impl<'a> Events<'a, '_, '_> {
    fn attribute_error(&self, node: &DomNode) -> Error {
        let at = self
            .bad_attribute
            .filter(|(start, _)| node.source.as_ref().is_some_and(|s| s.start == *start))
            .map(|(_, at)| at);
        let mut error = refuse(
            node,
            "html_markdown_attribute",
            "remove attributes without a CommonMark counterpart",
        );
        error.offset = at.map(|at| at as u64).or(error.offset);
        error
    }
    fn contents(&mut self, node: &'a DomNode) -> Result<()> {
        children(node).try_for_each(|(child, text)| match text {
            Some(text) => self.push(child, Event::Text(text.into())),
            None => self.walk(child),
        })
    }
    fn push(&mut self, node: &DomNode, event: Event<'a>) -> Result<()> {
        let capacity = self.sequence.capacity();
        self.budget.push(
            &mut self.sequence,
            Occurrence {
                event,
                span: node.source.as_ref().map_or(0..0, |s| s.start..s.end),
            },
        )?;
        if self.sequence.capacity() != capacity {
            self.budget.release(capacity * size_of::<Occurrence<'_>>());
        }
        Ok(())
    }
    fn code_block(&mut self, node: &'a DomNode) -> Result<()> {
        let [code] = node.children.as_slice() else {
            return Err(refuse(
                node,
                "html_markdown_code",
                "use one code element inside pre",
            ));
        };
        let NodeValue::Element {
            namespace,
            local,
            attributes,
        } = &code.value
        else {
            return Err(refuse(
                node,
                "html_markdown_code",
                "use a code element inside pre",
            ));
        };
        if namespace != HTML || local != "code" {
            return Err(refuse(
                node,
                "html_markdown_code",
                "use HTML code inside pre",
            ));
        }
        let info = match attributes.as_slice() {
            [] => "",
            [(ns, key, v)] if ns.is_empty() && key == "class" && v.starts_with("language-") => {
                v.strip_prefix("language-").unwrap_or("")
            }
            _ => {
                return Err(refuse(
                    code,
                    "html_markdown_attribute",
                    "use a single language class on fenced code",
                ));
            }
        };
        let tag = Tag::CodeBlock(CodeBlockKind::Fenced(info.into()));
        let end = tag.to_end();
        self.push(node, Event::Start(tag))?;
        self.push(code, Event::Text(content(code)?.into()))?;
        self.push(node, Event::End(end))
    }
    fn admitted_element(
        &self,
        node: &DomNode,
        namespace: &str,
        local: &str,
        attributes: &[(String, String, String)],
    ) -> Result<()> {
        if namespace != HTML {
            return Err(refuse(
                node,
                "html_markdown_foreign",
                "supply HTML without foreign content",
            ));
        }
        for (ns, key, _) in attributes {
            if !ns.is_empty() || !allowed_attribute(local, key) {
                return Err(self.attribute_error(node));
            }
        }
        Ok(())
    }
    fn walk(&mut self, node: &'a DomNode) -> Result<()> {
        self.element(node).map_err(|mut error| {
            if error.code.starts_with("html_markdown_") && error.offset.is_none() {
                error.offset = node.source.as_ref().map(|span| span.start as u64);
            }
            error
        })
    }
    fn element(&mut self, node: &'a DomNode) -> Result<()> {
        let NodeValue::Element {
            namespace,
            local,
            attributes,
        } = &node.value
        else {
            return match &node.value {
                NodeValue::Document => node.children.iter().try_for_each(|c| self.walk(c)),
                NodeValue::Text { text } => self.push(node, Event::Text(text.as_str().into())),
                _ => Err(refuse(
                    node,
                    "html_markdown_node",
                    "remove comments, declarations and processing instructions",
                )),
            };
        };
        self.admitted_element(node, namespace, local, attributes)?;
        let attr = |key: &str| {
            attributes
                .iter()
                .find(|(_, k, _)| k == key)
                .map(|(_, _, v)| v.as_str())
        };
        let tag = match local.as_str() {
            "html" if node.source.is_none() => {
                return self.contents(node);
            }
            "table"
                if children(node)
                    .next()
                    .is_some_and(|(section, _)| self::local(section) == "thead") =>
            {
                Tag::Table(Vec::new())
            }
            "thead" | "tbody" => return self.contents(node),
            "tr" => {
                let mut cells = children(node);
                let kind = cells.next().map(|(child, _)| self::local(child));
                if !matches!(kind, Some("th" | "td"))
                    || cells.any(|(child, _)| Some(self::local(child)) != kind)
                {
                    return Err(refuse(
                        node,
                        "html_markdown_element",
                        "use uniform th or td rows",
                    ));
                }
                if kind == Some("th") {
                    Tag::TableHead
                } else {
                    Tag::TableRow
                }
            }
            "th" | "td" => Tag::TableCell,
            "p" => Tag::Paragraph,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Tag::Heading {
                level: match local.as_str() {
                    "h1" => HeadingLevel::H1,
                    "h2" => HeadingLevel::H2,
                    "h3" => HeadingLevel::H3,
                    "h4" => HeadingLevel::H4,
                    "h5" => HeadingLevel::H5,
                    _ => HeadingLevel::H6,
                },
                id: None,
                classes: Vec::new(),
                attrs: Vec::new(),
            },
            "em" => Tag::Emphasis,
            "strong" => Tag::Strong,
            "blockquote" => Tag::BlockQuote(None),
            "ul" => Tag::List(None),
            "ol" => Tag::List(Some(attr("start").unwrap_or("1").parse().map_err(
                |err| {
                    refuse(
                        node,
                        "html_markdown_list",
                        &format!("use a nonnegative CommonMark list start: {err}"),
                    )
                },
            )?)),
            "li" => Tag::Item,
            "a" => Tag::Link {
                link_type: LinkType::Inline,
                dest_url: attr("href").unwrap_or("").into(),
                title: attr("title").unwrap_or("").into(),
                id: "".into(),
            },
            "img" => Tag::Image {
                link_type: LinkType::Inline,
                dest_url: attr("src").unwrap_or("").into(),
                title: attr("title").unwrap_or("").into(),
                id: "".into(),
            },
            "hr" => return self.push(node, Event::Rule),
            "br" => return self.push(node, Event::HardBreak),
            "code" => return self.push(node, Event::Code(content(node)?.into())),
            "pre" => return self.code_block(node),
            _ => {
                return Err(refuse(
                    node,
                    "html_markdown_element",
                    "use a CommonMark element or a single plain pipe table",
                ));
            }
        };
        let end = tag.to_end();
        self.push(node, Event::Start(tag))?;
        if local == "img" {
            self.push(node, Event::Text(attr("alt").unwrap_or("").into()))?;
        } else {
            self.contents(node)?;
        }
        self.push(node, Event::End(end))
    }
}
fn element_kind(name: &str) -> &'static str {
    match name {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => "heading",
        "ul" | "ol" => "list",
        "p" => "p",
        "a" => "a",
        "img" => "img",
        "pre" => "pre",
        "code" => "code",
        "br" => "br",
        "hr" => "hr",
        "em" => "em",
        "strong" => "strong",
        "li" => "li",
        "blockquote" => "blockquote",
        "html" => "html",
        "script" => "script",
        "style" => "style",
        "table" => "table",
        "div" => "div",
        "span" => "span",
        _ => "other",
    }
}
fn node(n: &DomNode, address: &str, result: &mut Marks, budget: &mut Budget<'_>) -> Result<()> {
    let (kind, value) = match &n.value {
        NodeValue::Document => ("document", ""),
        NodeValue::Element {
            namespace, local, ..
        } => (
            if namespace == HTML {
                element_kind(local)
            } else {
                "foreign"
            },
            local.as_str(),
        ),
        NodeValue::Text { text } => ("decoded-text", text.as_str()),
        NodeValue::Comment { text } => ("comment", text.as_str()),
        NodeValue::Doctype { name, .. } => ("doctype", name.as_str()),
        NodeValue::ProcessingInstruction { target, .. } => ("instruction", target.as_str()),
    };
    budget.unit()?;
    budget.charge(value.len().saturating_add(address.len()))?;
    budget.push(
        &mut result.values,
        Mark {
            kind,
            value: value.to_owned(),
            address: address.to_owned(),
            span: n.source.as_ref().map(|s| s.start..s.end),
        },
    )?;
    let mut ordinal = 0;
    for (i, c) in n.children.iter().chain(n.template.as_deref()).enumerate() {
        budget.charge(address.len().saturating_add(48))?;
        let key = if layout(local(n), c) {
            format!("{address}.layout{i}")
        } else {
            let key = format!("{address}.{ordinal}");
            ordinal += 1;
            key
        };
        node(c, &key, result, budget)?;
    }
    Ok(())
}
fn text_paths(
    doc: &HtmlDocument<'_>,
    marks: &Marks,
    end: usize,
    budget: &mut Budget<'_>,
) -> Result<std::collections::BTreeMap<usize, usize>> {
    let mut paths = std::collections::BTreeMap::new();
    if !doc.diagnostics.is_empty() {
        return Ok(paths);
    }
    let mut ordered = marks
        .values
        .iter()
        .enumerate()
        .filter(|(_, mark)| mark.kind == "decoded-text" || mark.span.is_some());
    let mut cursor = 0;
    for token in doc.tokens.iter().map(Some).chain(std::iter::once(None)) {
        let start = token.map_or(end, |token| token.span.start);
        if cursor < start {
            let Some((index, _)) = ordered
                .next()
                .filter(|(_, mark)| mark.kind == "decoded-text")
            else {
                return Ok(std::collections::BTreeMap::new());
            };
            budget.charge(96)?;
            paths.insert(cursor, index);
        }
        if let Some(token) = token {
            if token.kind != "end_tag"
                && ordered
                    .next()
                    .and_then(|(_, mark)| mark.span.as_ref())
                    .is_none_or(|span| span.start != start)
            {
                return Ok(std::collections::BTreeMap::new());
            }
            cursor = token.span.end;
        }
    }
    if ordered.next().is_some() {
        paths.clear();
    }
    Ok(paths)
}
fn text_mark(
    bytes: &[u8],
    range: std::ops::Range<usize>,
    text_paths: &std::collections::BTreeMap<usize, usize>,
    result: &mut Marks,
    budget: &mut Budget<'_>,
) -> Result<()> {
    let (start, end) = (range.start, range.end);
    if start < end {
        let text = bytes
            .get(start..end)
            .and_then(|b| std::str::from_utf8(b).ok())
            .ok_or_else(|| Error::invalid("html_position", "invalid native UTF-8 interval"))?;
        let path = text_paths
            .get(&start)
            .and_then(|index| result.values.get(*index))
            .map(|mark| mark.address.as_str());
        budget.unit()?;
        budget.charge(
            text.len()
                .saturating_add(48)
                .saturating_add(path.map_or(0, str::len)),
        )?;
        let address =
            path.map_or_else(|| format!("text-{start}"), |path| format!("{path}@literal"));
        budget.push(
            &mut result.values,
            Mark {
                kind: "text",
                value: text.to_owned(),
                address,
                span: Some(start..end),
            },
        )?;
    }
    Ok(())
}
impl Body for DomNode {
    fn child(&self, index: usize) -> Result<Option<BodyChild<'_>>> {
        let Some(child) = self.children.get(index) else {
            return Ok(None);
        };
        Ok(Some(match &child.value {
            NodeValue::Text { text } => BodyChild::Text {
                text,
                layout: layout(local(self), child),
            },
            NodeValue::Element {
                namespace,
                local,
                attributes,
            } if namespace == HTML && child.template.is_none() => BodyChild::Element {
                name: local,
                kind: element_kind(local),
                attributes,
                children: child,
                at: child.source.as_ref().map_or(0, |span| span.start),
            },
            _ => {
                return Err(refuse(
                    child,
                    "html_xhtml_node",
                    "use HTML elements and text without foreign content, templates or comments",
                ));
            }
        }))
    }
}

// A diagnostic-free HTML parse can still add a tbody, close a p or li,
// or reconstruct a formatting element. Match the tree against the actual
// tokenizer ledger, including end tags, before admitting the fragment.
fn explicit(
    parent: &DomNode,
    tokens: &mut std::slice::Iter<'_, super::LexicalToken>,
    cancel: &dyn Cancellation,
) -> Result<()> {
    for node in &parent.children {
        regen_formats::source::check_cancel(cancel)?;
        if matches!(node.value, NodeValue::Text { .. }) {
            continue;
        }
        let Some(start) = tokens.next() else {
            return Err(structure(node));
        };
        if start.kind != "start_tag"
            || node.source.as_ref().map(|s| s.start) != Some(start.span.start)
        {
            // An implied node owns no interval. Locate the token that
            // diverged from the authored structure, not the implied node.
            return Err(structure(node).at(start.span.start));
        }
        explicit(node, tokens, cancel)?;
        if !matches!(local(node), "br" | "hr" | "img")
            && !tokens.next().is_some_and(|end| {
                end.kind == "end_tag" && end.name.as_deref() == Some(local(node))
            })
        {
            return Err(structure(node));
        }
    }
    Ok(())
}

fn structure(node: &DomNode) -> Error {
    refuse(
        node,
        "html_xhtml_structure",
        "use explicitly nested body elements with matching end tags except for br, hr and img",
    )
}

impl Reader for BodyFragment {
    fn body(
        &self,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        visit: &mut dyn FnMut(&dyn Body, u64) -> Result<()>,
    ) -> Result<()> {
        let doc = super::observed(bytes, "fragment", &policy(), limits, cancel, false, false)?;
        if let Some(error) = doc.diagnostics.first() {
            return Err(unsupported(
                "html_xhtml_structure",
                "correct the HTML parse error before converting the body fragment",
                error.observed_interval.start,
            ));
        }
        let [root] = doc.tree().children.as_slice() else {
            return Err(structure(doc.tree()));
        };
        let mut tokens = doc.tokens.iter();
        explicit(root, &mut tokens, cancel)?;
        if let Some(extra) = tokens.next() {
            return Err(unsupported(
                "html_xhtml_structure",
                "remove document wrappers and ignored markup from the fragment",
                extra.span.start,
            ));
        }
        visit(root, doc.accounted_bytes())
    }
    fn validate(&self, bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
        super::validate(bytes, "fragment", &policy(), limits, cancel).map(|_| ())
    }
    fn marks(&self, bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Marks> {
        let doc = super::parse(bytes, "fragment", &policy(), limits, cancel)?;
        let mut budget = Budget::new(limits, cancel, doc.accounted_bytes())?;
        let mut result = Marks::default();
        node(doc.tree(), "node", &mut result, &mut budget)?;
        // Lexical spans have tree addresses only where the tree and the token ledger agree in order.
        let mut owners = std::collections::BTreeMap::new();
        for (index, mark) in result.values.iter().enumerate() {
            if let Some(span) = &mark.span {
                budget.charge(96)?;
                owners.insert(span.start, (span.end, index));
            }
        }
        let text_paths = text_paths(&doc, &result, bytes.len(), &mut budget)?;
        let mut before = 0;
        for token in &doc.tokens {
            let range = token.span.start..token.span.end;
            let spelling = bytes
                .get(range.clone())
                .and_then(|b| std::str::from_utf8(b).ok())
                .ok_or_else(|| Error::invalid("html_position", "invalid native token interval"))?;
            budget.unit()?;
            budget.charge(spelling.len().saturating_add(48))?;
            budget.push(
                &mut result.values,
                Mark {
                    kind: "token",
                    value: spelling.to_owned(),
                    address: format!("token-{}", range.start),
                    span: Some(range),
                },
            )?;
            text_mark(
                bytes,
                before..token.span.start,
                &text_paths,
                &mut result,
                &mut budget,
            )?;
            before = token.span.end;
            budget.push(
                &mut result.syntax,
                (token.kind, token.span.start..token.span.end),
            )?;
        }
        text_mark(
            bytes,
            before..bytes.len(),
            &text_paths,
            &mut result,
            &mut budget,
        )?;
        for attribute in &doc.attributes {
            budget.unit()?;
            let size = attribute.span.end.saturating_sub(attribute.span.start);
            let owner = owners
                .range(..=attribute.span.start)
                .next_back()
                .map(|(_, owner)| owner)
                .filter(|(end, _)| attribute.span.end <= *end && !attribute.duplicate)
                .and_then(|(_, index)| result.values.get(*index))
                .map(|mark| mark.address.as_str());
            budget.charge(
                size.saturating_add(48)
                    .saturating_add(owner.map_or(0, str::len)),
            )?;
            let text = attribute.value.as_deref().unwrap_or("");
            let address = owner.map_or_else(
                || format!("attribute-{}", attribute.span.start),
                |path| format!("{path}@{}", attribute.normalized_name),
            );
            budget.push(
                &mut result.values,
                Mark {
                    kind: "attribute",
                    address,
                    span: Some(attribute.span.start..attribute.span.end),
                    value: text.to_owned(),
                },
            )?;
        }
        Ok(result)
    }
    fn compare(
        &self,
        a: &[u8],
        b: &[u8],
        relation: &EquivalencePolicy<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        regen_formats::json_support::validate_policy(relation)?;
        let mut sub = *limits;
        sub.memory_bytes /= 2;
        let a = super::parse(a, "left", &policy(), &sub, cancel)?;
        let b = super::parse(b, "right", &policy(), &sub, cancel)?;
        Ok((relation.trivia != EquivalencePolicyTrivia::Significant
            || a.serialize() == b.serialize())
            && super::compare(
                &a,
                &b,
                &super::Comparison {
                    comments: true,
                    whitespace: true,
                    attribute_order: false,
                },
            ))
    }
    fn markdown(
        &self,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        plain::parse(
            bytes,
            limits,
            cancel,
            bytes.len() as u64,
            Purpose::Source,
            |batch| {
                convert_batch(batch, &mut output)?;
                Ok(output.capacity())
            },
        )?;
        Ok(output)
    }
}

fn convert_batch(mut batch: Batch<'_>, output: &mut Vec<u8>) -> Result<()> {
    let candidate = candidate(&batch.tree, batch.bad_attribute, &mut batch.budget)?;
    let budget = &mut batch.budget;
    let limits = budget.limits;
    budget.charge_named(candidate.capacity(), "CommonMark candidate")?;
    let rendered = render_html_in(
        &candidate,
        Frontmatter::None,
        budget.charged(),
        limits,
        budget.cancel,
    )?;
    budget.charge_named(rendered.capacity(), "rendered HTML")?;
    // Identical bytes under the same fragment grammar already have the
    // source tree. Only a different spelling needs a second native parse.
    if rendered != batch.original {
        plain::parse(
            &rendered,
            limits,
            budget.cancel,
            budget.charged(),
            Purpose::Rendered,
            |actual| {
                if let Some(offset) = mismatch(&batch.tree, &actual.tree, 0) {
                    return Err(unsupported(
                        "html_markdown_relation",
                        "supply content whose rendered CommonMark restores the HTML fragment tree",
                        offset,
                    ));
                }
                Ok(0)
            },
        )?;
    }
    budget.release(rendered.capacity());
    drop(rendered);
    if batch.last && output.is_empty() {
        *output = candidate;
        return Ok(());
    }
    // A verified top-level block ends with a structural blank line.
    // The writer trims one newline only at the end of the document.
    let separator = !output.is_empty() && !candidate.is_empty();
    let len = output
        .len()
        .saturating_add(candidate.len())
        .saturating_add(usize::from(separator));
    if len as u64 > limits.output_bytes {
        return Err(Refusal {
            limit: "output_bytes",
            what: "CommonMark candidate",
            observed: len as u64,
            allowed: limits.output_bytes,
            quantity: Quantity::Bytes,
            exact: false,
        }
        .record());
    }
    if len > output.capacity() {
        let maximum = limits
            .output_bytes
            .min(limits.memory_bytes.saturating_sub(budget.charged()));
        let capacity = output
            .capacity()
            .saturating_mul(2)
            .min(usize::try_from(maximum).unwrap_or(usize::MAX))
            .max(len);
        budget.charge_named(capacity, "CommonMark candidate")?;
        output
            .try_reserve_exact(capacity - output.len())
            .map_err(|e| Error::limit(format!("CommonMark candidate allocation: {e}")))?;
    }
    if separator {
        output.push(b'\n');
    }
    output.extend_from_slice(&candidate);
    Ok(())
}

fn candidate(
    doc: &DomNode,
    bad_attribute: Option<(usize, usize)>,
    budget: &mut Budget<'_>,
) -> Result<Vec<u8>> {
    let mut events = Events {
        bad_attribute,
        sequence: Vec::new(),
        budget,
    };
    events.walk(doc)?;
    let bytes = events.sequence.capacity() * size_of::<Occurrence<'_>>();
    let result = write_events_in(
        &events.sequence,
        events.budget.limits,
        events.budget.cancel,
        events.budget.charged(),
    );
    drop(events);
    budget.release(bytes);
    result.map_err(|error| {
        if matches!(
            error.code,
            "markdown_list" | "markdown_heading" | "markdown_code"
        ) {
            let mut refusal = unsupported("html_markdown_relation", error.message, 0);
            refusal.offset = error.offset.or(Some(0));
            refusal
        } else {
            error
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_attributes_refuse_without_converting_the_recovered_tree() {
        let result = READER.markdown(
            b"<p title=x title=y>x</p>",
            &Limits::bounded(),
            &regen_core::NeverCancel,
        );
        assert!(
            matches!(result, Err(e) if e.code == "html_markdown_recovery" && e.offset.is_some())
        );
    }
}
