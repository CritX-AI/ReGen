// SPDX-License-Identifier: Apache-2.0
//! The XHTML a ReqIF attribute value holds: the content of `THE-VALUE` is one `div` or `p` (the group
//! `xhtml.BlkStruct.class` of the driver), and below it stand the elements of the modules the ReqIF
//! XHTML driver includes.
//!
//! Grounds, read and not recalled: `driver.xsd` (OMG dtc/11-04-06), which names the element of every
//! content class, and the schema modules it includes from *XHTML Modularization 1.1*
//! (`xhtml-text-1.xsd`, `xhtml-hypertext-1.xsd`, `xhtml-list-1.xsd`, `xhtml-edit-1.xsd`,
//! `xhtml-pres-1.xsd`, `xhtml-inlstyle-1.xsd`, `xhtml-object-1.xsd`, `xhtml-table-1.xsd`), which give
//! each element its content model. ReqIF clause 10.8.20 names Basic Tables; the driver includes the full
//! tables module, and the profile follows the driver.
//!
//! Attributes are those the modules declare for the element: the core collection (`title`,
//! `xml:space`), with `xml:lang` and `style` in the common one (`br` has the core alone, `param` neither),
//! and what each element adds (`href` on `a`, `data` on `object`, `colspan` on a cell, ...). A value
//! the modules enumerate (`align`, `valign`, `scope`, `frame`, `rules`, `valuetype`, `declare`,
//! `xml:space`) is one of its values, and a value `xhtml-datatypes-1.xsd` types (a number, a length,
//! one character, a date and time, a language, link types) is of its type. Every other value is a
//! string, never interpreted: `href` and `data` are carried and nothing is opened. `class` is carried
//! although 10.8.20 says it MUST NOT be used: the schema declares it and tools write it. An `id` is an
//! identifier of the document (the reader holds it to that), and `headers` names such identifiers; that
//! each of its names has its element is not checked.
//!
//! This is wider than the ten attributes design 4.1 lists. Ground: 10.8.20, "all XML attributes of the
//! XHTML XML elements SHOULD be processed during import", and guide 2.8; the Implementor Forum's
//! reference case for formatting (TC1200) carries one of each attribute the modules declare.
use super::schema::XHTML_NAMESPACE;
use crate::requirements::view::{Spanned, TextNode};
use crate::xml::{Child, Document};
use regen_core::{Error, Result};
use std::ops::Range;

/// What an element holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Model {
    /// Text and `xhtml.Flow.mix`.
    Flow,
    /// Text, `param` and `xhtml.Flow.mix`: `object`.
    Object,
    /// Text and `xhtml.Inline.mix`.
    Inline,
    /// Text and `xhtml.InlinePre.mix`.
    Pre,
    /// Text and `xhtml.InlNoAnchor.mix`.
    NoAnchor,
    /// `xhtml.Block.mix`, no text.
    Block,
    /// `li`, at least one.
    Items,
    /// `dt` and `dd`, at least one.
    Terms,
    /// `caption`, columns, then row groups or rows.
    Table,
    /// `tr`, at least one.
    Rows,
    /// `th` and `td`, at least one.
    Cells,
    /// `col`.
    Columns,
    Empty,
}
impl Model {
    /// Whether character data is content; elsewhere white space between the elements is spelling.
    pub fn mixed(self) -> bool {
        matches!(
            self,
            Self::Flow | Self::Object | Self::Inline | Self::Pre | Self::NoAnchor
        )
    }
}
const STRUCTURE: [&str; 2] = ["br", "span"];
const PHRASE: [&str; 11] = [
    "em", "strong", "dfn", "code", "samp", "kbd", "var", "cite", "abbr", "acronym", "q",
];
const PRESENTATION: [&str; 7] = ["tt", "i", "b", "big", "small", "sub", "sup"];
const EDIT: [&str; 2] = ["ins", "del"];
const HEADING: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];
const LIST: [&str; 3] = ["ul", "ol", "dl"];
const BLOCK: [&str; 7] = ["p", "div", "pre", "blockquote", "address", "hr", "table"];
/// The content model of an element of the driver's modules.
pub(crate) fn model(tag: &str) -> Option<Model> {
    Some(match tag {
        "div" | "li" | "dd" | "td" | "th" | "ins" | "del" => Model::Flow,
        "object" => Model::Object,
        "p" | "address" | "span" | "dt" | "caption" => Model::Inline,
        "pre" => Model::Pre,
        "a" => Model::NoAnchor,
        "blockquote" => Model::Block,
        "ul" | "ol" => Model::Items,
        "dl" => Model::Terms,
        "table" => Model::Table,
        "thead" | "tfoot" | "tbody" => Model::Rows,
        "tr" => Model::Cells,
        "colgroup" => Model::Columns,
        "br" | "hr" | "col" | "param" => Model::Empty,
        tag if HEADING.contains(&tag) || PHRASE.contains(&tag) || PRESENTATION.contains(&tag) => {
            Model::Inline
        }
        _ => return None,
    })
}
/// Whether an element may stand directly in a parent of this model. A table's order is checked apart.
fn admits(parent: Model, tag: &str) -> bool {
    let inline = |anchor: bool, all: bool, object: bool| {
        STRUCTURE.contains(&tag)
            || PHRASE.contains(&tag)
            || (if all {
                PRESENTATION.contains(&tag)
            } else {
                matches!(tag, "tt" | "i" | "b")
            })
            || (anchor && tag == "a")
            || (object && tag == "object")
            || EDIT.contains(&tag)
    };
    let block = || HEADING.contains(&tag) || LIST.contains(&tag) || BLOCK.contains(&tag);
    match parent {
        Model::Flow => block() || inline(true, true, true),
        // xhtml-object-1.xsd: object holds param beside the flow mix.
        Model::Object => tag == "param" || block() || inline(true, true, true),
        Model::Inline => inline(true, true, true),
        Model::Pre => inline(true, false, false),
        Model::NoAnchor => inline(false, true, true),
        Model::Block => block() || EDIT.contains(&tag),
        Model::Items => tag == "li",
        Model::Terms => matches!(tag, "dt" | "dd"),
        Model::Table => matches!(
            tag,
            "caption" | "col" | "colgroup" | "thead" | "tfoot" | "tbody" | "tr"
        ),
        Model::Rows => tag == "tr",
        Model::Cells => matches!(tag, "th" | "td"),
        Model::Columns => tag == "col",
        Model::Empty => false,
    }
}
/// Whether the modules declare this attribute on this element and the profile carries it.
fn attribute(tag: &str, name: &str) -> bool {
    // xhtml-param-1.xsd: param has an id and its own four attributes, none of the collections.
    if tag == "param" {
        return matches!(name, "id" | "name" | "value" | "valuetype" | "type");
    }
    // xhtml-attribs-1.xsd: the core collection; with xml:lang and (driver.xsd) style it is the common one. xhtml-inlstruct-1.xsd: br has the core alone.
    if matches!(name, "title" | "xml:space" | "id" | "class") {
        return true;
    }
    if tag == "br" {
        return false;
    }
    if matches!(name, "style" | "xml:lang") {
        return true;
    }
    match tag {
        "a" => matches!(
            name,
            "href" | "charset" | "type" | "hreflang" | "rel" | "rev" | "accesskey" | "tabindex"
        ),
        "blockquote" | "q" => name == "cite",
        "ins" | "del" => matches!(name, "cite" | "datetime"),
        "object" => matches!(
            name,
            "declare"
                | "classid"
                | "codebase"
                | "data"
                | "type"
                | "codetype"
                | "archive"
                | "standby"
                | "height"
                | "width"
                | "name"
                | "tabindex"
        ),
        "table" => matches!(
            name,
            "summary" | "width" | "border" | "frame" | "rules" | "cellspacing" | "cellpadding"
        ),
        "td" | "th" => matches!(
            name,
            "abbr"
                | "axis"
                | "headers"
                | "scope"
                | "rowspan"
                | "colspan"
                | "align"
                | "char"
                | "charoff"
                | "valign"
        ),
        "tr" | "thead" | "tfoot" | "tbody" => {
            matches!(name, "align" | "char" | "charoff" | "valign")
        }
        "col" | "colgroup" => matches!(
            name,
            "span" | "width" | "align" | "char" | "charoff" | "valign"
        ),
        _ => false,
    }
}
/// The values the modules restrict an attribute to.
fn enumerated(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "xml:space" => &["preserve"],
        "declare" => &["declare"],
        "valuetype" => &["data", "ref", "object"],
        "frame" => &[
            "void", "above", "below", "hsides", "lhs", "rhs", "vsides", "box", "border",
        ],
        "rules" => &["none", "groups", "rows", "cols", "all"],
        "scope" => &["row", "col", "rowgroup", "colgroup"],
        "align" => &["left", "center", "right", "justify", "char"],
        "valign" => &["top", "middle", "bottom", "baseline"],
        _ => return None,
    })
}
/// Whether a value is of the type `xhtml-datatypes-1.xsd` gives the attribute: `Number` and `Pixels`
/// (`xs:nonNegativeInteger`), `Length` (that, or digits with `%`), `MultiLength` (a length, or digits with
/// `*`), `Character` (one character), `Datetime` (`xs:dateTime`), `LanguageCode` (`xs:language`; `xml:lang`
/// may also be empty), `LinkTypes` (name tokens). URIs, content types and text are strings.
fn typed(tag: &str, name: &str, value: &str) -> bool {
    use super::schema::lexical;
    let token = lexical::trim(value);
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let percent = |text: &str| {
        text.strip_suffix('%')
            .is_some_and(|number| match number.split_once('.') {
                Some((whole, fraction)) => {
                    digits(whole) && digits(fraction) && !fraction.is_empty()
                }
                None => digits(number) && !number.is_empty(),
            })
    };
    let length = |text: &str| lexical::non_negative(text) || percent(text);
    match name {
        "rowspan" | "colspan" | "span" | "tabindex" | "border" => lexical::non_negative(token),
        "width" if matches!(tag, "col" | "colgroup") => {
            length(token) || token.strip_suffix('*').is_some_and(digits)
        }
        "width" | "height" | "charoff" | "cellspacing" | "cellpadding" => length(token),
        "accesskey" | "char" => value.chars().count() == 1,
        "datetime" => lexical::date_time(value),
        "hreflang" => lexical::language(value),
        "xml:lang" => value.is_empty() || lexical::language(value),
        // xs:IDREFS: one name or more.
        "headers" => {
            !token.is_empty()
                && token
                    .split([' ', '\t', '\r', '\n'])
                    .filter(|part| !part.is_empty())
                    .all(crate::xml::is_ncname)
        }
        "rel" | "rev" => value
            .split([' ', '\t', '\r', '\n'])
            .filter(|part| !part.is_empty())
            .all(|part| part.chars().all(crate::xml::is_name_char)),
        _ => true,
    }
}
/// The order of a table's children: `caption?`, then `col*` or `colgroup*`, then `thead? tfoot? tbody+` or `tr+`.
fn table<'n>(children: impl Iterator<Item = &'n str>) -> bool {
    let (mut stage, mut columns, mut bodies, mut rows) = (0, "", 0, 0);
    for tag in children {
        let next = match tag {
            "caption" => 1,
            "col" | "colgroup" => {
                if !columns.is_empty() && columns != tag {
                    return false;
                }
                columns = tag;
                2
            }
            "thead" => 3,
            "tfoot" => 4,
            "tbody" => {
                bodies += 1;
                5
            }
            "tr" => {
                rows += 1;
                6
            }
            _ => return false,
        };
        let repeats = matches!(next, 2 | 5 | 6);
        if next < stage || (next == stage && !repeats) || (next == 6 && (3..=5).contains(&stage)) {
            return false;
        }
        stage = next;
    }
    (bodies > 0) != (rows > 0)
}
/// Hold one value to the profile: `fail` makes the refusal from a message and the place.
pub(crate) fn check(
    value: &[TextNode],
    fail: &dyn Fn(String, Option<&Range<usize>>) -> Error,
) -> Result<()> {
    match value {
        [TextNode::Element { tag, .. }] if matches!(tag.value.as_str(), "div" | "p") => {
            element(&value[0], fail, 0)
        }
        [TextNode::Element { tag, span, .. }] => Err(fail(
            format!("the value is one div or p, not {}", tag.value),
            span.as_ref(),
        )),
        [TextNode::Run(run)] => Err(fail(
            "the value is one div or p, not bare text".to_owned(),
            run.span.as_ref(),
        )),
        _ => Err(fail("the value is one div or p".to_owned(), None)),
    }
}
fn element(
    node: &TextNode,
    fail: &dyn Fn(String, Option<&Range<usize>>) -> Error,
    depth: u64,
) -> Result<()> {
    let TextNode::Element {
        tag,
        attributes,
        children,
        span,
    } = node
    else {
        return Ok(());
    };
    let (name, at) = (tag.value.as_str(), span.as_ref());
    if depth > crate::xml::MAX_DEPTH {
        return Err(crate::source::exceeded(
            "depth",
            "XHTML depth",
            depth,
            crate::xml::MAX_DEPTH,
            regen_core::Quantity::Levels,
        ));
    }
    let Some(content) = model(name) else {
        return Err(fail(
            format!("{name} is no element of the XHTML modules of the ReqIF driver"),
            at,
        ));
    };
    if name == "param" && !attributes.iter().any(|(key, _)| key.value == "name") {
        return Err(fail("param requires its name".to_owned(), at));
    }
    for (index, (key, value)) in attributes.iter().enumerate() {
        let place = key.span.as_ref().or(at);
        if !attribute(name, &key.value) {
            return Err(fail(
                format!("{name} does not carry the attribute {}", key.value),
                place,
            ));
        }
        if enumerated(&key.value).is_some_and(|allowed| !allowed.contains(&value.value.as_str()))
            || !typed(name, &key.value, &value.value)
        {
            return Err(fail(
                format!(
                    "{:?} is no value of the attribute {}",
                    value.value, key.value
                ),
                value.span.as_ref().or(place),
            ));
        }
        if attributes[..index]
            .iter()
            .any(|(other, _)| other.value == key.value)
        {
            return Err(fail(
                format!("{name} has the attribute {} twice", key.value),
                place,
            ));
        }
        if let Some(illegal) = crate::xml::first_illegal(&value.value) {
            return Err(fail(
                format!(
                    "the attribute {} holds a character XML cannot ({illegal} bytes in)",
                    key.value
                ),
                value.span.as_ref().or(at),
            ));
        }
    }
    let mut previous_run = false;
    for child in children {
        match child {
            TextNode::Run(run) => {
                if !content.mixed() {
                    return Err(fail(
                        format!("{name} holds elements only"),
                        run.span.as_ref().or(at),
                    ));
                }
                // A reader never yields these: character data between two elements is one run and has content.
                if run.value.is_empty() || previous_run {
                    return Err(fail(
                        format!("{name} holds an empty run or two runs side by side"),
                        run.span.as_ref().or(at),
                    ));
                }
                if let Some(illegal) = crate::xml::first_illegal(&run.value) {
                    return Err(fail(
                        format!("a run holds a character XML cannot ({illegal} bytes in)"),
                        run.span.as_ref().or(at),
                    ));
                }
                previous_run = true;
            }
            TextNode::Element {
                tag: child_tag,
                span: child_span,
                ..
            } => {
                if !admits(content, &child_tag.value) && model(&child_tag.value).is_some() {
                    return Err(fail(
                        format!("{name} does not hold {}", child_tag.value),
                        child_span.as_ref().or(at),
                    ));
                }
                element(child, fail, depth + 1)?;
                previous_run = false;
            }
        }
    }
    let tags = || {
        children.iter().filter_map(|child| match child {
            TextNode::Element { tag, .. } => Some(tag.value.as_str()),
            TextNode::Run(_) => None,
        })
    };
    let complete = match content {
        Model::Items | Model::Terms | Model::Rows | Model::Cells => tags().next().is_some(),
        Model::Table => table(tags()),
        _ => true,
    };
    if !complete {
        return Err(fail(
            format!("{name} lacks an element it requires, or holds its elements out of order"),
            at,
        ));
    }
    Ok(())
}
/// The value of `THE-VALUE` or `THE-ORIGINAL-VALUE` as text nodes, held to the profile (`reqif_xhtml`).
pub(crate) fn read(document: &Document<'_>, holder: usize) -> Result<Vec<TextNode>> {
    let refuse = |message: String, at: usize| Error::invalid("reqif_xhtml", message).at(at);
    let xhtml = document.namespace(XHTML_NAMESPACE);
    let element = document.element(holder);
    let mut value = Vec::new();
    for child in &element.children {
        match child {
            // `XHTML-CONTENT` is not mixed: white space beside the one element is spelling.
            Child::Text(text) => {
                let text = document.text(*text);
                if let Some(found) = text
                    .value
                    .bytes()
                    .position(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
                {
                    return Err(refuse(
                        format!("{} holds bare text", element.name),
                        text.span.start + found.min(text.span.len()),
                    ));
                }
            }
            Child::Element(child) => value.push(node(document, *child, xhtml, &refuse, 0)?),
        }
    }
    check(&value, &|message, at| {
        refuse(message, at.map_or(element.span.start, |span| span.start))
    })?;
    Ok(value)
}
fn node(
    document: &Document<'_>,
    index: usize,
    xhtml: Option<u32>,
    refuse: &dyn Fn(String, usize) -> Error,
    depth: u64,
) -> Result<TextNode> {
    let element = document.element(index);
    if depth > crate::xml::MAX_DEPTH {
        return Err(crate::source::exceeded(
            "depth",
            "XHTML depth",
            depth,
            crate::xml::MAX_DEPTH,
            regen_core::Quantity::Levels,
        ));
    }
    if Some(element.namespace) != xhtml {
        return Err(refuse(
            format!("{} is not in the XHTML namespace", element.name),
            element.span.start,
        ));
    }
    let Some(content) = model(element.local) else {
        return Err(refuse(
            format!(
                "{} is no element of the XHTML modules of the ReqIF driver",
                element.local
            ),
            element.span.start,
        ));
    };
    let mut attributes = Vec::new();
    for attribute in &element.attributes {
        // An attribute of the XHTML modules has no namespace; xml:lang is the one of the xml namespace.
        let name = if attribute.namespace == 0 {
            attribute.local.to_owned()
        } else if document.namespace_name(attribute.namespace) == crate::xml::XML_NAMESPACE {
            format!("xml:{}", attribute.local)
        } else {
            return Err(refuse(
                format!(
                    "{} does not carry the attribute {}",
                    element.local, attribute.name
                ),
                attribute.span.start,
            ));
        };
        attributes.push((
            Spanned::new(name, attribute.span.clone()),
            Spanned::new(attribute.value.to_string(), attribute.span.clone()),
        ));
    }
    // Attribute order is spelling: the view holds them by name.
    attributes.sort_by(|(left, _), (right, _)| left.value.cmp(&right.value));
    let mut children = Vec::new();
    for child in &element.children {
        match child {
            Child::Text(text) => {
                let text = document.text(*text);
                if content.mixed() {
                    if !text.value.is_empty() {
                        children.push(TextNode::Run(Spanned::new(
                            text.value.to_string(),
                            text.span.clone(),
                        )));
                    }
                } else if let Some(found) = text
                    .value
                    .bytes()
                    .position(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
                {
                    return Err(refuse(
                        format!("{} holds elements only", element.local),
                        text.span.start + found.min(text.span.len()),
                    ));
                }
            }
            Child::Element(child) => {
                children.push(node(document, *child, xhtml, refuse, depth + 1)?)
            }
        }
    }
    let name = element.tag.start + 1 + (element.name.len() - element.local.len());
    Ok(TextNode::Element {
        tag: Spanned::new(element.local.to_owned(), name..name + element.local.len()),
        attributes,
        children,
        span: Some(element.span.clone()),
    })
}
