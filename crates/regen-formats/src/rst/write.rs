// SPDX-License-Identifier: Apache-2.0
//! The canonical writer (design 5.6, "RST"): a pure function of the view and the configuration.
//!
//! Sections are underlined with `= - ~ ^ " '` by depth, the underline as long as an ASCII title and twice the
//! characters of any other; a labelled section has `.. _label:` before it; a directive's content is indented
//! three spaces; a need has its title on the marker line, `:id:` first, then its options in view order and
//! its links by type, lists joined with `; `; one blank line stands before content and between blocks; a
//! paragraph is one line; emphasis is `*`, strong `**`, a literal double backquotes; the file ends with one
//! line feed. Carried units are written as they were read.
//!
//! The writer validates what it is about to spell and writes nothing on refusal. What it cannot validate
//! locally is caught by the caller, which reads the output back and compares the views
//! ([`super::from_view_checked`]): a view whose spelling would read as another view is refused, never written.
use super::block::{Class, Sequence, starts_construct, title_reads_otherwise};
use super::read::{classify, computes, date_lexeme, integer_lexeme, number_lexeme};
use crate::needs_config::{Configuration, ContentModel, Declared, Kind, NeedType};
use crate::requirements::view::{Content, Item, Link, Node, TextNode, Title, Value, View};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::BTreeMap;

/// The refusals of the writer by class. A conversion names each in its own table.
pub const SHAPE: &str = "rst_view_shape";
pub const TYPE: &str = "rst_view_type";
pub const FIELD: &str = "rst_view_field";
pub const LINK_TYPE: &str = "rst_view_link_type";
pub const ID: &str = "rst_view_id";
pub const TITLE_MISSING: &str = "req_needs_title_missing";
pub const LIST_ITEM: &str = "req_needs_list_item";
pub const TEXT: &str = "rst_view_text";
pub const NULL: &str = "rst_view_null";
pub const VALUE: &str = "rst_view_value";
pub const PLACEMENT: &str = "req_rst_item_placement";

const ADORNMENTS: [char; 6] = ['=', '-', '~', '^', '"', '\''];
fn fault(code: &'static str, message: impl Into<String>) -> Error {
    crate::source::unsupported(code, message, 0)
}
fn attribute<'n>(node: &'n TextNode, name: &str) -> Option<&'n str> {
    match node {
        TextNode::Element { attributes, .. } => attributes
            .iter()
            .find(|(key, _)| key.value == name)
            .map(|(_, value)| value.value.as_str()),
        TextNode::Run(_) => None,
    }
}
fn plain(text: &str) -> bool {
    !text.chars().any(char::is_control)
}
/// The text of an element that holds one run, or none.
fn content<'n>(children: &'n [TextNode], tag: &str) -> Result<&'n str> {
    match children {
        [] => Ok(""),
        [TextNode::Run(run)] if plain(&run.value) => Ok(&run.value),
        _ => Err(fault(
            TEXT,
            format!("the inline construct {tag} holds one run of text on one line"),
        )),
    }
}
/// A text run with every character escaped that could start or end markup (Markup Specification, "Escaping Mechanism").
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if crate::rst_markers::needs_escape(c, chars.peek().copied()) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
fn simple_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .split(['-', '.', '_', '+', ':'])
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
}
struct Writer<'a> {
    out: String,
    maximum: u64,
    configuration: &'a Configuration,
    cancel: &'a dyn Cancellation,
    items: BTreeMap<&'a str, (&'a Item, bool)>,
    links: BTreeMap<&'a str, Vec<&'a Link>>,
    /// The text that opens the next line instead of its indentation: a list marker, a field marker.
    lead: Option<String>,
    /// The next block follows without a blank line: a definition under its term.
    tight: bool,
    /// The section levels written with an overline: a level one of whose titles would read as another construct when only
    /// underlined (a field marker, a bullet, an explicit markup start). Docutils tells levels apart by style, so all of the level.
    overlined: [bool; 6],
}
impl<'a> Writer<'a> {
    fn push(&mut self, text: &str) -> Result<()> {
        let needed = (self.out.len() + text.len()) as u64;
        if needed > self.maximum {
            return Err(crate::source::output_exceeded(needed, self.maximum));
        }
        self.out
            .try_reserve(text.len())
            .map_err(|_| Error::limit("serializer allocation"))?;
        self.out.push_str(text);
        Ok(())
    }
    /// One line of output; text must hold no line break.
    fn line(&mut self, indent: usize, text: &str) -> Result<()> {
        match self.lead.take() {
            Some(lead) => {
                self.push(if text.is_empty() {
                    lead.trim_end()
                } else {
                    &lead
                })?;
            }
            None => {
                if !text.is_empty() {
                    self.push(&" ".repeat(indent))?;
                }
            }
        }
        self.push(text)?;
        self.push("\n")
    }
    /// Open a list item or a field: its marker leads the next line, after the marker of an item it opens itself.
    fn open(&mut self, indent: usize, marker: &str) -> Result<()> {
        self.begin()?;
        self.lead = Some(match self.lead.take() {
            Some(outer) => format!("{outer}{marker}"),
            None => format!("{}{marker}", " ".repeat(indent)),
        });
        Ok(())
    }
    /// Start a block: one blank line after whatever was written before it.
    fn begin(&mut self) -> Result<()> {
        crate::source::check_cancel(self.cancel)?;
        if std::mem::take(&mut self.tight) || self.lead.is_some() || self.out.is_empty() {
            return Ok(());
        }
        self.push("\n")
    }
    fn raw(&mut self, indent: usize, raw: &str) -> Result<()> {
        self.begin()?;
        for line in raw.split('\n') {
            if line.chars().any(|c| c.is_control()) {
                return Err(fault(TEXT, "a carried unit holds a control character"));
            }
            self.line(indent, line)?;
        }
        Ok(())
    }
    fn inline(&self, nodes: &[TextNode]) -> Result<String> {
        let mut out = String::new();
        // Whether the piece before was markup, whose end-string needs a character after it that rule 7 admits; and whether a role
        // or a reference suffix could follow its closing backquote.
        let (mut closed, mut suffixed) = (false, false);
        for (index, node) in nodes.iter().enumerate() {
            match node {
                TextNode::Run(run) => {
                    if !plain(&run.value) || run.value.is_empty() {
                        return Err(fault(
                            TEXT,
                            "a text run is not empty and holds no line break or control character",
                        ));
                    }
                    let first = run.value.chars().next().expect("a character");
                    // After markup: white space or a character of rule 7, but not a colon where it could open a role after interpreted text.
                    if closed
                        && !(first == ' '
                            || "'\")]}>-/.,;!?".contains(first)
                            || first == ':' && !suffixed)
                    {
                        out.push_str("\\ ");
                    }
                    let mut text = escape(&run.value);
                    // A role name right before a backquote would be read as its role.
                    if text.ends_with(':') && nodes.get(index + 1).is_some_and(|next| matches!(next, TextNode::Element { tag, .. } if matches!(tag.value.as_str(), "role" | "a" | "sub" | "sup"))) { text.push_str("\\ "); }
                    out.push_str(&text);
                    closed = false;
                }
                TextNode::Element { tag, children, .. } => {
                    let text = content(children, &tag.value)?;
                    let markup = match tag.value.as_str() {
                        "em" => format!("*{}*", escape(text)),
                        "strong" => format!("**{}**", escape(text)),
                        "code" => format!("``{text}``"),
                        "target" => format!("_`{}`", escape(text)),
                        "substitution-ref" => format!(
                            "|{}|{}",
                            escape(text),
                            match attribute(node, "ref") {
                                None => "",
                                Some("named") => "_",
                                Some("anonymous") => "__",
                                Some(_) =>
                                    return Err(fault(
                                        TEXT,
                                        "a substitution reference is plain, named or anonymous"
                                    )),
                            }
                        ),
                        "footnote-ref" | "citation-ref" => format!("[{text}]_"),
                        "sub" => format!(":sub:`{}`", escape(text)),
                        "sup" => format!(":sup:`{}`", escape(text)),
                        "role" => match attribute(node, "name") {
                            Some(name) if simple_name(name) => format!(":{name}:`{text}`"),
                            Some(_) => {
                                return Err(fault(
                                    TEXT,
                                    "a role name is ASCII letters and digits joined by single - . _ + or :",
                                ));
                            }
                            None => format!("`{text}`"),
                        },
                        "a" => {
                            let end = if attribute(node, "anonymous").is_some() {
                                "__"
                            } else {
                                "_"
                            };
                            match (attribute(node, "href"), attribute(node, "refname")) {
                                (Some(_), Some(_)) => {
                                    return Err(fault(
                                        TEXT,
                                        "a reference has a URI or a reference name, not both",
                                    ));
                                }
                                (Some(href), None) if href == text => format!("`<{href}>`{end}"),
                                (Some(href), None) => format!("`{} <{href}>`{end}", escape(text)),
                                (None, Some(name)) if name == text => format!("`<{name}_>`{end}"),
                                (None, Some(name)) => format!("`{} <{name}_>`{end}", escape(text)),
                                (None, None) if simple_name(text) => format!("{text}{end}"),
                                // A text that ends as an embedded URI or alias would (`text <x>`) keeps its closing bracket by an escape.
                                (None, None) => {
                                    let mut spelled = escape(text);
                                    if spelled.ends_with('>') {
                                        spelled.insert(spelled.len() - 1, '\\');
                                    }
                                    format!("`{spelled}`{end}")
                                }
                            }
                        }
                        other => {
                            return Err(fault(
                                TEXT,
                                format!("{other} is no inline construct of reStructuredText"),
                            ));
                        }
                    };
                    // Before markup: the start of the block, white space or a character of rule 6, and no matching quote around the start-string (rule 5).
                    let last = out.chars().next_back();
                    let opens = last.is_none_or(|last| last == ' ' || "'\"([{<-/:".contains(last));
                    let quoted = matches!(
                        (last, text.chars().next()),
                        (Some('"'), Some('"'))
                            | (Some('\''), Some('\''))
                            | (Some('('), Some(')'))
                            | (Some('<'), Some('>'))
                            | (Some('['), Some(']'))
                            | (Some('{'), Some('}'))
                    );
                    if closed || !opens || quoted {
                        out.push_str("\\ ");
                    }
                    out.push_str(&markup);
                    (closed, suffixed) = (
                        true,
                        matches!(tag.value.as_str(), "role" | "a" | "sub" | "sup"),
                    );
                }
            }
        }
        Ok(out)
    }
    fn paragraph(&mut self, indent: usize, children: &[TextNode]) -> Result<()> {
        let mut text = self.inline(children)?;
        if text.is_empty() {
            return Err(fault(TEXT, "a paragraph holds text"));
        }
        // A first line that reads as another construct, and a final `::`, are escaped.
        if matches!(children.first(), Some(TextNode::Run(_))) && starts_construct(&text) {
            text.insert(0, '\\');
        }
        if text.ends_with("::")
            && text[..text.len() - 2]
                .bytes()
                .rev()
                .take_while(|byte| *byte == b'\\')
                .count()
                % 2
                == 0
        {
            text.insert(text.len() - 2, '\\');
        }
        self.begin()?;
        self.line(indent, &text)
    }
    fn blocks(&mut self, nodes: &[TextNode], indent: usize, depth: u64) -> Result<()> {
        if depth > 64 {
            return Err(crate::source::exceeded(
                "depth",
                "reStructuredText nesting depth",
                depth,
                64,
                regen_core::Quantity::Levels,
            ));
        }
        // What the block before was: two bullet lists in a row take different bullets, and a quote after a list a smaller indentation, or each would read as part of the other.
        let (mut before, mut bullet) = ("", '-');
        for node in nodes {
            let TextNode::Element { tag, children, .. } = node else {
                return Err(fault(
                    TEXT,
                    "a bare string stands only inside an inline or literal construct",
                ));
            };
            let previous = std::mem::replace(&mut before, tag.value.as_str());
            if let Some(raw) = attribute(node, "raw") {
                if !children.is_empty() {
                    return Err(fault(TEXT, "a carried unit has no children"));
                }
                self.raw(indent, raw)?;
                continue;
            }
            match tag.value.as_str() {
                "p" => self.paragraph(indent, children)?,
                "hr" => {
                    self.begin()?;
                    self.line(indent, "----")?;
                }
                "pre" => {
                    let text = match children.as_slice() {
                        [TextNode::Run(run)] => &run.value,
                        _ => return Err(fault(TEXT, "a literal block holds one run")),
                    };
                    self.begin()?;
                    self.line(indent, "::")?;
                    self.push("\n")?;
                    for line in text.split('\n') {
                        if !plain(line) {
                            return Err(fault(TEXT, "a literal block holds a control character"));
                        }
                        self.line(indent + 3, line)?;
                    }
                }
                "ul" | "ol" => {
                    bullet = if tag.value == "ul" && previous == "ul" && bullet == '-' {
                        '*'
                    } else {
                        '-'
                    };
                    let mut number: u64 = match attribute(node, "start") {
                        Some(start) if tag.value == "ol" => start.parse().map_err(|_| {
                            fault(TEXT, "the start of an enumerated list is a number")
                        })?,
                        Some(_) => return Err(fault(TEXT, "a bullet list has no start")),
                        None => 1,
                    };
                    let format = attribute(node, "format");
                    // Arabic is the default and is not written; a sequence without an enumerator for an ordinal cannot be spelled.
                    let sequence = match attribute(node, "enumtype") {
                        None => Sequence::Arabic,
                        Some(name) if tag.value == "ol" => Sequence::named(name).filter(|sequence| *sequence != Sequence::Arabic).ok_or_else(|| fault(TEXT, "the enumtype of a list is loweralpha, upperalpha, lowerroman or upperroman"))?,
                        Some(_) => return Err(fault(TEXT, "a bullet list has no enumtype")),
                    };
                    for item in children {
                        let TextNode::Element {
                            tag: inner,
                            children: body,
                            ..
                        } = item
                        else {
                            return Err(fault(TEXT, "a list holds list items"));
                        };
                        if inner.value != "li" {
                            return Err(fault(TEXT, "a list holds list items"));
                        }
                        let enumerator = sequence.spell(number).ok_or_else(|| {
                            fault(
                                TEXT,
                                format!(
                                    "the {} sequence has no enumerator for {number}",
                                    sequence.name()
                                ),
                            )
                        })?;
                        let marker = if tag.value == "ul" {
                            format!("{bullet} ")
                        } else {
                            match format {
                                None => format!("{enumerator}. "),
                                Some("rparen") => format!("{enumerator}) "),
                                Some("parens") => format!("({enumerator}) "),
                                Some(_) => {
                                    return Err(fault(
                                        TEXT,
                                        "an enumerated list is formatted with a period, rparen or parens",
                                    ));
                                }
                            }
                        };
                        number = number
                            .checked_add(1)
                            .ok_or_else(|| fault(TEXT, "an enumerator beyond 64 bits"))?;
                        self.open(indent, &marker)?;
                        self.blocks(body, indent + marker.len(), depth + 1)?;
                        if self.lead.is_some() {
                            self.line(indent, "")?;
                        }
                    }
                }
                "dl" => {
                    let mut at = 0;
                    while at < children.len() {
                        let part = |node: &TextNode, expected: &str| -> Result<Vec<TextNode>> {
                            match node {
                                TextNode::Element { tag, children, .. }
                                    if tag.value == expected =>
                                {
                                    Ok(children.clone())
                                }
                                _ => Err(fault(
                                    TEXT,
                                    "a definition list holds terms, classifiers and definitions",
                                )),
                            }
                        };
                        let mut term = self.inline(&part(&children[at], "dt")?)?;
                        at += 1;
                        while at < children.len()
                            && matches!(&children[at], TextNode::Element { tag, .. } if tag.value == "classifier")
                        {
                            term.push_str(" : ");
                            term.push_str(&self.inline(&part(&children[at], "classifier")?)?);
                            at += 1;
                        }
                        let definition = part(
                            children
                                .get(at)
                                .ok_or_else(|| fault(TEXT, "a term has a definition"))?,
                            "dd",
                        )?;
                        at += 1;
                        if starts_construct(&term) {
                            term.insert(0, '\\');
                        }
                        self.begin()?;
                        self.line(indent, &term)?;
                        self.tight = true;
                        self.blocks(&definition, indent + 3, depth + 1)?;
                        if std::mem::take(&mut self.tight) {
                            return Err(fault(TEXT, "a definition holds at least one block"));
                        }
                    }
                }
                "fields" => {
                    for field in children {
                        let (
                            TextNode::Element {
                                tag: inner,
                                children: body,
                                ..
                            },
                            Some(name),
                        ) = (field, attribute(field, "name"))
                        else {
                            return Err(fault(TEXT, "a field list holds named fields"));
                        };
                        if inner.value != "field" || !plain(name) || name.is_empty() {
                            return Err(fault(TEXT, "a field list holds named fields"));
                        }
                        self.open(indent, &format!(":{name}: "))?;
                        self.blocks(body, indent + 3, depth + 1)?;
                        if self.lead.is_some() {
                            self.line(indent, "")?;
                        }
                    }
                }
                "blockquote" => {
                    let (body, attribution) = match children.split_last() {
                        Some((
                            TextNode::Element {
                                tag: last,
                                children: inner,
                                ..
                            },
                            body,
                        )) if last.value == "attribution" => (body, Some(inner)),
                        _ => (children.as_slice(), None),
                    };
                    if self.lead.is_some() || body.is_empty() {
                        return Err(fault(
                            TEXT,
                            "a block quote holds a block and cannot open a list item or a field",
                        ));
                    }
                    let inner = indent
                        + if matches!(previous, "ul" | "ol") {
                            1
                        } else {
                            3
                        };
                    self.blocks(body, inner, depth + 1)?;
                    if let Some(attribution) = attribution {
                        let text = self.inline(attribution)?;
                        self.begin()?;
                        self.line(inner, &format!("-- {text}"))?;
                    }
                }
                "directive" => {
                    let name = attribute(node, "name")
                        .filter(|name| simple_name(name))
                        .ok_or_else(|| fault(TEXT, "a directive has a name"))?;
                    let Class::Known {
                        arguments,
                        options,
                        content: model,
                    } = classify(self.configuration, &name.to_ascii_lowercase())
                    else {
                        return Err(fault(
                            TEXT,
                            format!(
                                "the directive {name} is carried as written or is a need: it has no parsed content"
                            ),
                        ));
                    };
                    let head: Vec<&str> = attribute(node, "arguments")
                        .map(|head| head.split('\n').collect())
                        .unwrap_or_default();
                    if head.iter().any(|line| !plain(line) || line.is_empty())
                        || !head.is_empty() && !arguments && !options
                    {
                        return Err(fault(
                            TEXT,
                            format!("the arguments of the directive {name} cannot be spelled"),
                        ));
                    }
                    self.begin()?;
                    // The first argument line stands on the marker line; options stand below it.
                    let beside = head
                        .first()
                        .filter(|first| arguments && super::block::field_marker(first).is_none());
                    self.line(
                        indent,
                        &match beside {
                            Some(first) => format!(".. {name}:: {first}"),
                            None => format!(".. {name}::"),
                        },
                    )?;
                    for line in &head[usize::from(beside.is_some())..] {
                        self.line(indent + 3, line)?;
                    }
                    match model {
                        // The content of a block quote directive may end in its attribution, as a block quote does.
                        ContentModel::Body => {
                            let (body, attribution) = match children.split_last() {
                                Some((
                                    TextNode::Element {
                                        tag: last,
                                        children: inner,
                                        ..
                                    },
                                    body,
                                )) if last.value == "attribution" => (body, Some(inner)),
                                _ => (children.as_slice(), None),
                            };
                            self.blocks(body, indent + 3, depth + 1)?;
                            if let Some(attribution) = attribution {
                                let text = self.inline(attribution)?;
                                self.begin()?;
                                self.line(indent + 3, &format!("-- {text}"))?;
                            }
                        }
                        ContentModel::Literal => {
                            if let [TextNode::Run(run)] = children.as_slice() {
                                self.push("\n")?;
                                for line in run.value.split('\n') {
                                    if !plain(line) {
                                        return Err(fault(
                                            TEXT,
                                            "literal content holds a control character",
                                        ));
                                    }
                                    self.line(indent + 3, line)?;
                                }
                            } else if !children.is_empty() {
                                return Err(fault(
                                    TEXT,
                                    format!(
                                        "the content of the directive {name} is one literal run"
                                    ),
                                ));
                            }
                        }
                        ContentModel::None => {
                            if !children.is_empty() {
                                return Err(fault(
                                    TEXT,
                                    format!("the directive {name} takes no content"),
                                ));
                            }
                        }
                    }
                }
                other => {
                    return Err(fault(
                        TEXT,
                        format!("{other} is no block construct of reStructuredText"),
                    ));
                }
            }
        }
        Ok(())
    }
    fn need(
        &mut self,
        identifier: &str,
        children: &[Node],
        indent: usize,
        depth: u64,
    ) -> Result<()> {
        let configuration = self.configuration;
        let Some((item, placed)) = self.items.get_mut(identifier) else {
            return Err(fault(
                PLACEMENT,
                format!("the outline places {identifier}, which is no item"),
            ));
        };
        if std::mem::replace(placed, true) {
            return Err(fault(
                PLACEMENT,
                format!("the outline places the item {identifier} twice"),
            ));
        }
        let item: &'a Item = item;
        let kind: &NeedType = item
            .kind
            .as_ref()
            .and_then(|kind| {
                configuration
                    .types
                    .iter()
                    .find(|declared| declared.directive == kind.value)
            })
            .ok_or_else(|| {
                fault(
                    TYPE,
                    format!(
                        "the type of the item {identifier} is no need type of the configuration"
                    ),
                )
            })?;
        if identifier.is_empty()
            || !plain(identifier)
            || identifier.trim() != identifier
            || configuration.admits(kind, identifier).0 != crate::id_pattern::Admission::Admitted
        {
            return Err(fault(
                ID,
                format!("the identifier {identifier} is not admitted by the configured pattern"),
            ));
        }
        let title = match &item.title {
            None => None,
            Some(Title::Plain(title))
                if !title.value.is_empty()
                    && title
                        .value
                        .split('\n')
                        .all(|line| plain(line) && !line.is_empty()) =>
            {
                Some(title.value.as_str())
            }
            Some(_) => {
                return Err(fault(
                    TEXT,
                    format!("the title of {identifier} is plain text without an empty line"),
                ));
            }
        };
        let mut options: Vec<String> = vec![format!(":id: {identifier}")];
        let mut derives = configuration.title_from_content;
        for attribute in &item.attributes {
            let name = attribute.name.value.as_str();
            let spell = |value: &str| -> Result<String> {
                // A value is written after the marker; its further lines are indented under it.
                if value
                    .split('\n')
                    .any(|line| !plain(line) || line.is_empty() && value.contains('\n'))
                    || value.trim() != value
                {
                    return Err(fault(
                        VALUE,
                        format!(
                            "the value of {name} on {identifier} has white space at its ends, an empty line or a control character"
                        ),
                    ));
                }
                Ok(if value.is_empty() {
                    format!(":{name}:")
                } else {
                    format!(":{name}: {}", value.replace('\n', "\n   "))
                })
            };
            let wrong = || {
                fault(
                    VALUE,
                    format!("the value of {name} on {identifier} is not of the field's type"),
                )
            };
            match configuration.option(kind, name) {
                Some(Declared::Field(field)) if field.name == name => {
                    let (dynamic, variants) =
                        (configuration.dynamic(field.dynamic), field.variants);
                    let function = |text: &str| computes(field.kind, text, dynamic, variants);
                    let text = match (&attribute.value, field.kind) {
                        (Value::Null(_), _) => {
                            return Err(fault(
                                NULL,
                                format!(
                                    "the attribute {name} of {identifier} is null: reStructuredText states a value or none"
                                ),
                            ));
                        }
                        (Value::String(text), declared)
                            if declared == Kind::String || function(&text.value) =>
                        {
                            text.value.clone()
                        }
                        (Value::Date(text) | Value::String(text), Kind::Date)
                            if date_lexeme(
                                &text.value,
                                field.format.as_deref().unwrap_or("date"),
                            ) =>
                        {
                            text.value.clone()
                        }
                        (Value::Integer(text), Kind::Integer) if integer_lexeme(&text.value) => {
                            text.value.clone()
                        }
                        (Value::Real(text) | Value::Integer(text), Kind::Number)
                            if number_lexeme(&text.value) =>
                        {
                            text.value.clone()
                        }
                        (Value::Boolean(flag), Kind::Boolean) => {
                            if name == "title_from_content" {
                                derives = flag.value;
                            }
                            (if flag.value { "true" } else { "false" }).to_owned()
                        }
                        (Value::List(members), Kind::List) => {
                            for member in members {
                                // Sphinx-Needs splits a list at `;`, `|` and `,` and strips each member.
                                if member.value.is_empty()
                                    || member.value.trim() != member.value
                                    || member.value.contains([';', '|', ',', '\n'])
                                {
                                    return Err(fault(
                                        LIST_ITEM,
                                        format!(
                                            "a member of the list {name} on {identifier} is empty, has white space at its ends or holds a list separator"
                                        ),
                                    ));
                                }
                            }
                            members
                                .iter()
                                .map(|member| member.value.as_str())
                                .collect::<Vec<_>>()
                                .join("; ")
                        }
                        _ => return Err(wrong()),
                    };
                    options.push(spell(&text)?);
                }
                // A link option that holds a function is carried as an attribute of the link type's name.
                Some(Declared::Link(link)) if link.name == name => match &attribute.value {
                    Value::String(text)
                        if !self.links.get(identifier).is_some_and(|links| {
                            links.iter().any(|other| other.kind.value == name)
                        }) =>
                    {
                        options.push(spell(&text.value)?)
                    }
                    _ => return Err(wrong()),
                },
                _ => {
                    return Err(fault(
                        FIELD,
                        format!(
                            "the attribute {name} of {identifier} is no field of the need type {}",
                            kind.directive
                        ),
                    ));
                }
            }
        }
        if title.is_none() && !derives && !configuration.title_optional {
            return Err(fault(
                TITLE_MISSING,
                format!(
                    "the need {identifier} has no title and the configuration does not set title_optional"
                ),
            ));
        }
        // Links by type, in the order each type first occurs on this need.
        let links = self.links.get(identifier).cloned().unwrap_or_default();
        let mut types: Vec<&str> = Vec::new();
        for link in &links {
            if !types.contains(&link.kind.value.as_str()) {
                types.push(&link.kind.value);
            }
        }
        for kind_name in types {
            if !matches!(configuration.option(kind, kind_name), Some(Declared::Link(link)) if link.name == kind_name)
            {
                return Err(fault(
                    LINK_TYPE,
                    format!(
                        "the link type {kind_name} is no link type of the need type {}",
                        kind.directive
                    ),
                ));
            }
            let mut targets = Vec::new();
            for link in links.iter().filter(|link| link.kind.value == kind_name) {
                let target = &link.target.value;
                if target.is_empty()
                    || target.trim() != target
                    || target.contains([';', '|', ',', '\n'])
                    || !plain(target)
                {
                    return Err(fault(
                        VALUE,
                        format!(
                            "the link target {target:?} of {identifier} is empty, has white space at its ends or holds a list separator"
                        ),
                    ));
                }
                targets.push(match &link.condition {
                    // `NeedLink.to_link_string`: one bracket more than the longest run of closing brackets in the condition.
                    Some(condition) => {
                        let depth = condition
                            .value
                            .split(|c| c != ']')
                            .map(str::len)
                            .max()
                            .unwrap_or(0)
                            + 1;
                        format!(
                            "{target}{}{}{}",
                            "[".repeat(depth),
                            condition.value,
                            "]".repeat(depth)
                        )
                    }
                    None => target.clone(),
                });
            }
            options.push(format!(":{kind_name}: {}", targets.join("; ")));
        }
        self.begin()?;
        let mut lines = title.map(|title| title.split('\n')).into_iter().flatten();
        self.line(
            indent,
            &match lines.next() {
                Some(first) => format!(".. {}:: {first}", kind.directive),
                None => format!(".. {}::", kind.directive),
            },
        )?;
        for line in lines {
            self.line(indent + 3, line)?;
        }
        for option in options {
            for line in option.split('\n') {
                self.line(indent + 3, line)?;
            }
        }
        // A nested need stands where its marker `{e: need, id}` stands in the text; one without a marker stands after the text.
        let mut marked = vec![false; children.len()];
        let mut positions = std::collections::HashMap::new();
        if let Some(text) = &item.text {
            if text.is_empty() {
                return Err(fault(
                    TEXT,
                    format!("the text of {identifier} holds a block, or is absent"),
                ));
            }
            let mut from = 0;
            for (index, node) in text.iter().enumerate() {
                if !matches!(node, TextNode::Element { tag, .. } if tag.value == "need") {
                    continue;
                }
                self.blocks(&text[from..index], indent + 3, depth + 1)?;
                from = index + 1;
                let wanted = attribute(node, "id").ok_or_else(|| {
                    fault(TEXT, "the marker of a nested need names its identifier")
                })?;
                if positions.is_empty() {
                    for (i, child) in children.iter().enumerate() {
                        if let Content::Item(id) = &child.content {
                            positions.entry(id.value.as_str()).or_insert(i);
                        }
                    }
                }
                let position = positions.get(wanted).copied().filter(|position| !marked[*position])
                    .ok_or_else(|| fault(SHAPE, format!("the text of {identifier} places the need {wanted}, which the outline does not hold as its child")))?;
                marked[position] = true;
                self.need(wanted, &children[position].outline, indent + 3, depth + 1)?;
            }
            self.blocks(&text[from..], indent + 3, depth + 1)?;
        }
        for (child, marked) in children.iter().zip(marked) {
            if marked {
                continue;
            }
            let Content::Item(nested) = &child.content else {
                return Err(fault(
                    SHAPE,
                    format!(
                        "under the item {identifier} the outline holds only items: its text is the item's own"
                    ),
                ));
            };
            self.need(&nested.value, &child.outline, indent + 3, depth + 1)?;
        }
        Ok(())
    }
    fn title(&mut self, text: &str, label: Option<&str>, level: usize) -> Result<()> {
        if level >= ADORNMENTS.len() {
            return Err(fault(SHAPE, "sections nest deeper than six levels"));
        }
        if text.is_empty() || !plain(text) || text.trim() != text {
            return Err(fault(
                TEXT,
                "a section title is one line of text without white space at its ends",
            ));
        }
        if let Some(label) = label {
            if label.is_empty() || !plain(label) {
                return Err(fault(TEXT, "a section label is one line of text"));
            }
            self.begin()?;
            self.line(0, &format!(".. _{label}:"))?;
        }
        self.begin()?;
        let length = if text.is_ascii() {
            text.len()
        } else {
            2 * text.chars().count()
        };
        // An overline of one `-` would open a bullet list (`Body.bullet` comes before `Body.line`): four at least, the underline the same.
        let adornment = ADORNMENTS[level]
            .to_string()
            .repeat(if self.overlined[level] {
                length.max(4)
            } else {
                length
            });
        if self.overlined[level] {
            self.line(0, &adornment)?;
        }
        self.line(0, text)?;
        self.line(0, &adornment)
    }
    fn outline(&mut self, nodes: &[Node], level: usize, depth: u64) -> Result<()> {
        if depth > 64 {
            return Err(crate::source::exceeded(
                "depth",
                "requirements outline depth",
                depth,
                64,
                regen_core::Quantity::Levels,
            ));
        }
        for node in nodes {
            if !node.residue.is_empty() {
                return Err(fault(
                    SHAPE,
                    "an outline node carries another format's members",
                ));
            }
            match &node.content {
                Content::Item(identifier) => {
                    self.need(&identifier.value, &node.outline, 0, depth + 1)?
                }
                Content::Heading { text, label } => {
                    self.title(
                        &text.value,
                        label.as_ref().map(|label| label.value.as_str()),
                        level,
                    )?;
                    self.outline(&node.outline, level + 1, depth + 1)?;
                }
                Content::Body(text) => {
                    if !node.outline.is_empty() || text.is_empty() {
                        return Err(fault(
                            SHAPE,
                            "body text holds a block and has no outline of its own",
                        ));
                    }
                    self.blocks(text, 0, depth + 1)?;
                }
                Content::Opaque(raw) => {
                    if !node.outline.is_empty() {
                        return Err(fault(SHAPE, "a carried unit has no outline of its own"));
                    }
                    self.raw(0, &raw.value)?;
                }
            }
        }
        Ok(())
    }
}
/// The levels whose titles are written with an overline ([`Writer::overlined`]): the document titles at level 0, headings below.
fn overlined(view: &View) -> [bool; 6] {
    fn walk(nodes: &[Node], level: usize, levels: &mut [bool; 6]) {
        for node in nodes {
            match &node.content {
                Content::Heading { text, .. } => {
                    if level < levels.len() && title_reads_otherwise(&text.value) {
                        levels[level] = true;
                    }
                    walk(&node.outline, level + 1, levels);
                }
                _ => walk(&node.outline, level, levels),
            }
        }
    }
    let mut levels = [false; 6];
    for document in &view.documents {
        if document
            .title
            .as_ref()
            .is_some_and(|title| title_reads_otherwise(&title.value))
        {
            levels[0] = true;
        }
        walk(&document.outline, 1, &mut levels);
    }
    levels
}
fn writer<'a>(
    view: &'a View,
    configuration: &'a Configuration,
    limits: &Limits,
    cancel: &'a dyn Cancellation,
) -> Result<Writer<'a>> {
    let mut writer = Writer {
        out: String::new(),
        maximum: limits.output_bytes,
        configuration,
        cancel,
        items: BTreeMap::new(),
        links: BTreeMap::new(),
        lead: None,
        tight: false,
        overlined: overlined(view),
    };
    for item in &view.items {
        if writer.items.insert(&item.id.value, (item, false)).is_some() {
            return Err(fault(
                SHAPE,
                format!("two items have the key {}", item.id.value),
            ));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for link in &view.links {
        if !writer.items.contains_key(link.source.value.as_str()) {
            return Err(fault(
                SHAPE,
                format!("the source {} of a link is no item", link.source.value),
            ));
        }
        if !seen.insert((&link.source.value, &link.kind.value, &link.target.value)) {
            return Err(fault(
                SHAPE,
                format!(
                    "two links read {} {} {}",
                    link.source.value, link.kind.value, link.target.value
                ),
            ));
        }
        writer
            .links
            .entry(&link.source.value)
            .or_default()
            .push(link);
    }
    Ok(writer)
}
/// The view in the profile's canonical spelling.
pub(crate) fn write(
    view: &View,
    configuration: &Configuration,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    limits.validate_parser_budget()?;
    if !view.residue.is_empty()
        || view.items.iter().any(|item| !item.residue.is_empty())
        || view.links.iter().any(|link| !link.residue.is_empty())
        || view
            .documents
            .iter()
            .any(|document| !document.residue.is_empty() || document.kind.is_some())
    {
        return Err(fault(
            SHAPE,
            "the view carries members of another format, or a document type: reStructuredText has no place for them",
        ));
    }
    let mut writer = writer(view, configuration, limits, cancel)?;
    for (index, document) in view.documents.iter().enumerate() {
        match &document.title {
            Some(title) => writer.title(
                &title.value,
                document.id.as_ref().map(|id| id.value.as_str()),
                0,
            )?,
            // What stands before the first section has no title and no label.
            None => {
                if index > 0 || document.id.is_some() {
                    return Err(fault(
                        SHAPE,
                        "only the first document may be without a title, and then it has no id",
                    ));
                }
            }
        }
        writer.outline(&document.outline, 1, 0)?;
    }
    if let Some((identifier, _)) = writer.items.iter().find(|(_, (_, placed))| !placed) {
        return Err(fault(
            PLACEMENT,
            format!("the item {identifier} is placed in no outline"),
        ));
    }
    Ok(writer.out.into_bytes())
}
/// Text in the canonical spelling, without a final line feed: the `content` of a need in a needs exchange file.
pub(crate) fn spell(
    text: &[TextNode],
    configuration: &Configuration,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<String> {
    let mut writer = Writer {
        out: String::new(),
        maximum: limits.output_bytes,
        configuration,
        cancel,
        items: BTreeMap::new(),
        links: BTreeMap::new(),
        lead: None,
        tight: false,
        overlined: [false; 6],
    };
    writer.blocks(text, 0, 0)?;
    while writer.out.ends_with('\n') {
        writer.out.pop();
    }
    Ok(writer.out)
}
