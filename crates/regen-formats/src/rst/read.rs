// SPDX-License-Identifier: Apache-2.0
//! From blocks to the requirements view: sections become documents and headings, a need directive of a
//! configured type becomes an item with its links, everything else is body text or a carried unit.
//!
//! A need directive is read as Sphinx-Needs 9.2.0 reads it (`directives/need.py`, `NeedDirective.run`;
//! `needs_schema.py`, `FieldSchema.convert_directive_option`, `LinkSchema.convert_directive_option`,
//! `_split_list`, `_split_link_list`; `need_item.py`, `NeedLink.from_string_with_warnings`), with two
//! differences that are both stricter: nothing is computed, and whatever Sphinx-Needs reports with a warning
//! and then drops is a refusal here.
use super::block::{self, At, Block, Class, NeedSource, Place, Reader};
use super::inline::element;
use super::lines;
use crate::id_pattern::Admission;
use crate::needs_config::{Configuration, ContentModel, Declared, Field, Kind, LinkType, NeedType};
use crate::requirements::view::{
    Attribute, Content, Document, Item, Link, Node, Spanned, Text, TextNode, Title, Value, View,
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::{collections::BTreeSet, ops::Range};
/// One link target as written, with the label it states.
type LinkTarget = (Spanned<String>, Option<Spanned<String>>);

/// A construct a Sphinx-Needs build would compute from: read, carried, and the reason a conversion out of RST refuses (design 4.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computed {
    /// `rst_needs_dynamic_value`, `rst_needs_template`, `rst_needs_computed_directive` or `rst_needs_config_computed`.
    pub code: &'static str,
    pub offset: usize,
    pub what: String,
}
/// One artifact as read.
pub struct Reading {
    pub view: View,
    /// In document order.
    pub computed: Vec<Computed>,
    /// Syntax units: a span and its kind.
    pub syntax: Vec<(Range<usize>, &'static str)>,
}
/// Directives that change or create needs when a build runs (design 4.2).
const COMPUTING_DIRECTIVES: [&str; 3] = ["needextend", "needimport", "list2need"];
/// The built-in directive table: name, takes arguments, takes options, content model. Docutils 0.23
/// (`docs/ref/rst/directives.rst`) and the directives of Sphinx itself. A directive outside it and outside
/// `[regen.rst.directives]` is carried uninterpreted.
const DIRECTIVES: &[(&str, bool, bool, ContentModel)] = &[
    ("attention", false, true, ContentModel::Body),
    ("caution", false, true, ContentModel::Body),
    ("danger", false, true, ContentModel::Body),
    ("error", false, true, ContentModel::Body),
    ("hint", false, true, ContentModel::Body),
    ("important", false, true, ContentModel::Body),
    ("note", false, true, ContentModel::Body),
    ("tip", false, true, ContentModel::Body),
    ("warning", false, true, ContentModel::Body),
    ("admonition", true, true, ContentModel::Body),
    ("topic", true, true, ContentModel::Body),
    ("sidebar", true, true, ContentModel::Body),
    ("rubric", true, true, ContentModel::None),
    ("epigraph", false, false, ContentModel::Body),
    ("highlights", false, false, ContentModel::Body),
    ("pull-quote", false, false, ContentModel::Body),
    ("compound", false, true, ContentModel::Body),
    ("container", true, true, ContentModel::Body),
    ("parsed-literal", false, true, ContentModel::Literal),
    ("code", true, true, ContentModel::Literal),
    ("math", true, true, ContentModel::Literal),
    ("line-block", false, true, ContentModel::Literal),
    ("table", true, true, ContentModel::Body),
    ("csv-table", true, true, ContentModel::Literal),
    ("list-table", true, true, ContentModel::Body),
    ("image", true, true, ContentModel::None),
    ("figure", true, true, ContentModel::Body),
    ("contents", true, true, ContentModel::None),
    ("sectnum", false, true, ContentModel::None),
    ("section-numbering", false, true, ContentModel::None),
    ("header", false, false, ContentModel::Body),
    ("footer", false, false, ContentModel::Body),
    ("target-notes", false, true, ContentModel::None),
    ("meta", false, false, ContentModel::Body),
    ("raw", true, true, ContentModel::Literal),
    ("class", true, true, ContentModel::Body),
    ("role", true, true, ContentModel::Literal),
    ("default-role", true, false, ContentModel::None),
    ("title", true, false, ContentModel::None),
    ("toctree", false, true, ContentModel::Literal),
    ("only", true, true, ContentModel::Body),
    ("seealso", false, true, ContentModel::Body),
    ("versionadded", true, true, ContentModel::Body),
    ("versionchanged", true, true, ContentModel::Body),
    ("versionremoved", true, true, ContentModel::Body),
    ("deprecated", true, true, ContentModel::Body),
    ("centered", true, false, ContentModel::None),
    ("hlist", false, true, ContentModel::Body),
    ("index", true, true, ContentModel::None),
    ("glossary", false, true, ContentModel::Body),
    ("productionlist", true, false, ContentModel::None),
    ("highlight", true, true, ContentModel::None),
    ("code-block", true, true, ContentModel::Literal),
    ("sourcecode", true, true, ContentModel::Literal),
    ("literalinclude", true, true, ContentModel::None),
    ("tabularcolumns", true, false, ContentModel::None),
    ("codeauthor", true, false, ContentModel::None),
    ("sectionauthor", true, false, ContentModel::None),
    ("moduleauthor", true, false, ContentModel::None),
    ("acks", false, false, ContentModel::Body),
    ("todo", false, true, ContentModel::Body),
    ("default-domain", true, false, ContentModel::None),
];
/// What the profile knows of a directive name (lower case).
pub(crate) fn classify(configuration: &Configuration, name: &str) -> Class {
    if name == "include" {
        return Class::Include;
    }
    if configuration.need_type(name).is_some() {
        return Class::Need;
    }
    if let Some((_, model)) = configuration
        .directives
        .iter()
        .find(|(declared, _)| declared == name)
    {
        return Class::Known {
            arguments: true,
            options: true,
            content: *model,
        };
    }
    match DIRECTIVES.iter().find(|(known, ..)| *known == name) {
        Some((_, arguments, options, content)) => Class::Known {
            arguments: *arguments,
            options: *options,
            content: *content,
        },
        None => Class::Opaque,
    }
}
fn refuse(code: &'static str, message: impl Into<String>, offset: usize) -> Error {
    Error::invalid(code, message).at(offset)
}
fn at_of<T>(value: &Spanned<T>) -> usize {
    value.span.as_ref().map_or(0, |span| span.start)
}
/// The span of a part of an option value, where the value is one line of the artifact.
fn part(whole: &Spanned<String>, from: usize, to: usize) -> Range<usize> {
    match &whole.span {
        Some(span) if !whole.value.contains('\n') && span.len() == whole.value.len() => {
            span.start + from..span.start + to
        }
        Some(span) => span.clone(),
        None => 0..0,
    }
}
/// `-?(0|[1-9][0-9]*)`: an integer JSON can spell.
pub(crate) fn integer_lexeme(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'))
}
/// A decimal number JSON can spell whose value is finite as binary64, which is how Sphinx-Needs holds it.
pub(crate) fn number_lexeme(text: &str) -> bool {
    crate::requirements::json::json_number(text) && text.parse::<f64>().is_ok_and(f64::is_finite)
}
/// `YYYY-MM-DD`, and for `date-time` the RFC 3339 form JSON Schema names.
pub(crate) fn date_lexeme(text: &str, format: &str) -> bool {
    let digits = |text: &str, count: usize| {
        text.len() == count && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let date = |text: &str| {
        text.len() == 10
            && digits(&text[..4], 4)
            && &text[4..5] == "-"
            && digits(&text[5..7], 2)
            && &text[7..8] == "-"
            && digits(&text[8..], 2)
    };
    if !text.is_ascii() {
        return false;
    }
    if format == "date" {
        return date(text);
    }
    let Some((day, time)) = text.split_once(['T', 't']) else {
        return false;
    };
    let zone = time.rfind(['Z', 'z', '+', '-']).filter(|at| *at >= 8);
    let Some(zone) = zone else { return false };
    let (clock, offset) = time.split_at(zone);
    let (whole, fraction) = clock
        .split_once('.')
        .map_or((clock, None), |(whole, fraction)| (whole, Some(fraction)));
    date(day)
        && whole.len() == 8
        && digits(&whole[..2], 2)
        && &whole[2..3] == ":"
        && digits(&whole[3..5], 2)
        && &whole[5..6] == ":"
        && digits(&whole[6..], 2)
        && fraction.is_none_or(|fraction| {
            !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
        && (offset.eq_ignore_ascii_case("z")
            || offset.len() == 6
                && digits(&offset[1..3], 2)
                && &offset[3..4] == ":"
                && digits(&offset[4..], 2))
}
/// `_from_string_item` for a boolean: the words Sphinx-Needs reads.
pub(crate) fn boolean_word(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "" | "true" | "yes" | "y" | "on" | "1" => Some(true),
        "false" | "no" | "n" | "off" | "0" => Some(false),
        _ => None,
    }
}
/// Whether an option value holds a dynamic function or a variant, as Sphinx-Needs would read it for a field of this type.
pub(crate) fn computes(kind: Kind, text: &str, dynamic: bool, variants: bool) -> bool {
    let trimmed = text.trim();
    match kind {
        Kind::Integer | Kind::Number | Kind::Boolean => {
            dynamic && trimmed.starts_with("[[") && trimmed.ends_with("]]")
                || variants
                    && (trimmed.starts_with("<<") && trimmed.ends_with(">>")
                        || trimmed.starts_with("<{") && trimmed.ends_with("}>"))
        }
        Kind::String | Kind::Date | Kind::List => {
            dynamic && text.contains("[[")
                || variants && (text.contains("<<") || text.contains("<{"))
        }
    }
}
/// The members of an array option: split at `;`, `|` and `,` (`_split_list` tests `text[0] in ";|,"`), each stripped, empty ones dropped.
pub(crate) fn list_members(text: &str) -> Vec<(usize, usize)> {
    let (mut members, mut start) = (Vec::new(), 0);
    for (at, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ';')))
    {
        if !matches!(c, ';' | '|' | ',') {
            continue;
        }
        let raw = &text[start..at];
        let from = start + (raw.len() - raw.trim_start().len());
        let to = start + raw.trim_end().len();
        if to > from {
            members.push((from, to));
        }
        start = at + 1;
    }
    members
}
/// One link of a link option: target and condition (`NeedLink.from_string_with_warnings`).
pub(crate) fn link_parts(
    item: &str,
    conditions: bool,
) -> std::result::Result<(&str, Option<&str>), &'static str> {
    let Some(open) = item.find('[').filter(|open| conditions && *open > 0) else {
        return Ok((item, None));
    };
    let rest = &item[open..];
    let depth = rest.bytes().take_while(|byte| *byte == b'[').count();
    let inner = &rest[depth..];
    let Some(close) = inner.find(&"]".repeat(depth)) else {
        return Err("unclosed condition brackets");
    };
    if !inner[close + depth..].is_empty() {
        return Err("text after the closing condition bracket");
    }
    Ok((&item[..open], (close > 0).then(|| &inner[..close])))
}
struct Frame {
    level: usize,
    title: Option<Spanned<String>>,
    label: Option<Spanned<String>>,
    nodes: Vec<Node>,
    pending: Text,
    /// The last element is a transition.
    transition: bool,
}
struct Builder<'c> {
    configuration: &'c Configuration,
    view: View,
    computed: Vec<Computed>,
    identifiers: BTreeSet<String>,
}
impl Builder<'_> {
    fn flag(&mut self, code: &'static str, offset: usize, what: impl Into<String>) {
        self.computed.push(Computed {
            code,
            offset,
            what: what.into(),
        });
    }
    /// Record what a build would compute from inside a text: the `ndf` role and the directives that change needs.
    fn scan(&mut self, text: &[TextNode]) {
        let mut stack: Vec<&TextNode> = text.iter().rev().collect();
        while let Some(node) = stack.pop() {
            let TextNode::Element {
                tag,
                attributes,
                children,
                span,
            } = node
            else {
                continue;
            };
            let name = attributes
                .iter()
                .find(|(name, _)| name.value == "name")
                .map(|(_, value)| value.value.to_ascii_lowercase());
            let offset = span.as_ref().map_or(0, |span| span.start);
            match (tag.value.as_str(), name.as_deref()) {
                ("role", Some("ndf")) => {
                    self.flag("rst_needs_dynamic_value", offset, "the ndf role")
                }
                ("directive", Some(name)) if COMPUTING_DIRECTIVES.contains(&name) => self.flag(
                    "rst_needs_computed_directive",
                    offset,
                    format!("the directive {name}"),
                ),
                _ => {}
            }
            stack.extend(children.iter().rev());
        }
    }
    fn value(&mut self, field: &Field, raw: &Spanned<String>) -> Result<Value> {
        let bad = |what: &str| {
            refuse(
                "sphinx_needs_value",
                format!("the option {} holds {:?}: {what}", field.name, raw.value),
                at_of(raw),
            )
        };
        if computes(
            field.kind,
            &raw.value,
            self.configuration.dynamic(field.dynamic),
            field.variants,
        ) {
            self.flag(
                "rst_needs_dynamic_value",
                at_of(raw),
                format!("the option {}", field.name),
            );
            return Ok(Value::String(raw.clone()));
        }
        Ok(match field.kind {
            Kind::String => Value::String(raw.clone()),
            Kind::Date => {
                if !date_lexeme(&raw.value, field.format.as_deref().unwrap_or("date")) {
                    return Err(bad("not a date of the field's format"));
                }
                Value::Date(raw.clone())
            }
            // Sphinx-Needs converts with Python's `int` and `float` and reads an empty option as 0. The view keeps the lexeme, so the
            // profile reads the lexemes JSON can spell and states no number the file does not.
            Kind::Integer => {
                if !integer_lexeme(&raw.value) {
                    return Err(bad("not an integer written without sign or leading zero"));
                }
                Value::Integer(raw.clone())
            }
            Kind::Number => {
                if !number_lexeme(&raw.value) {
                    return Err(bad("not a finite decimal number"));
                }
                Value::Real(raw.clone())
            }
            Kind::Boolean => Value::Boolean(Spanned {
                value: boolean_word(&raw.value).ok_or_else(|| bad("not a boolean word"))?,
                span: raw.span.clone(),
            }),
            Kind::List => Value::List(
                list_members(&raw.value)
                    .into_iter()
                    .map(|(from, to)| {
                        Spanned::new(raw.value[from..to].to_owned(), part(raw, from, to))
                    })
                    .collect(),
            ),
        })
    }
    /// The links of one option, or the option as written where it holds a function (`_split_link_list`).
    fn links(
        &mut self,
        link: &LinkType,
        raw: &Spanned<String>,
    ) -> Result<std::result::Result<Vec<LinkTarget>, Value>> {
        let (dynamic, text) = (self.configuration.dynamic(link.dynamic), raw.value.as_str());
        let (mut found, mut start, mut computed) = (Vec::new(), 0, false);
        for (at, c) in text
            .char_indices()
            .chain(std::iter::once((text.len(), ';')))
        {
            let slot = &text[start..at];
            if slot.trim().is_empty()
                && (dynamic && text[at..].starts_with("[[")
                    || link.variants
                        && (text[at..].starts_with("<<") || text[at..].starts_with("<{")))
            {
                computed = true;
                break;
            }
            if !matches!(c, ';' | '|' | ',') {
                continue;
            }
            let from = start + (slot.len() - slot.trim_start().len());
            let to = start + slot.trim_end().len();
            if to > from {
                let item = &text[from..to];
                let (target, condition) = link_parts(item, link.conditions).map_err(|what| {
                    refuse(
                        "sphinx_needs_value",
                        format!("the link {item:?} of the option {}: {what}", link.name),
                        at_of(raw),
                    )
                })?;
                let condition = condition.map(|condition| {
                    let begin = from + item.find(condition).unwrap_or(0);
                    Spanned::new(
                        condition.to_owned(),
                        part(raw, begin, begin + condition.len()),
                    )
                });
                found.push((
                    Spanned::new(target.to_owned(), part(raw, from, from + target.len())),
                    condition,
                ));
            }
            start = at + 1;
        }
        if computed {
            self.flag(
                "rst_needs_dynamic_value",
                at_of(raw),
                format!("the link option {}", link.name),
            );
            return Ok(Err(Value::String(raw.clone())));
        }
        Ok(Ok(found))
    }
    fn need(&mut self, source: NeedSource) -> Result<Node> {
        let configuration = self.configuration;
        let kind: &NeedType = configuration
            .need_type(&source.directive.value)
            .expect("the block reader classified the directive as a need");
        let start = source.span.start;
        // Docutils finds a directive by its lower-cased name, and Sphinx-Needs then takes the name as written for the need's type: a build of
        // 9.2.0 answers `.. SPEC::` with "Need could not be created: Unknown need type 'SPEC'" and drops the block (observed with the reference
        // engine). The profile refuses what a build would drop.
        if kind.directive != source.directive.value {
            return Err(lines::unsupported(
                format!(
                    "the directive {} is written in another case than the need type {}: Sphinx-Needs creates no need for it",
                    source.directive.value, kind.directive
                ),
                at_of(&source.directive),
            ));
        }
        let (mut identifier, mut attributes, mut links, mut derive) =
            (None, Vec::new(), Vec::new(), None);
        for (name, raw) in &source.options {
            match configuration.option(kind, &name.value) {
                None => {
                    return Err(refuse(
                        "sphinx_needs_option",
                        format!(
                            "the option {} is no field or link type of the need type {}",
                            name.value, kind.directive
                        ),
                        at_of(name),
                    ));
                }
                Some(Declared::Id) => identifier = Some(raw.clone()),
                Some(Declared::Field(field)) => {
                    let value = self.value(field, raw)?;
                    match (field.name.as_str(), &value) {
                        ("jinja_content", Value::Boolean(Spanned { value: true, .. })) => {
                            self.flag("rst_needs_template", at_of(name), "jinja_content")
                        }
                        ("template" | "pre_template" | "post_template", Value::String(text))
                            if !text.value.is_empty() =>
                        {
                            self.flag("rst_needs_template", at_of(name), field.name.clone())
                        }
                        ("title_from_content", Value::Boolean(flag)) => {
                            derive = Some((flag.value, at_of(name)))
                        }
                        ("delete", Value::Boolean(Spanned { value: true, .. })) => self.flag(
                            "rst_needs_computed_directive",
                            at_of(name),
                            "the option delete",
                        ),
                        // A build checks the constraints against `needs_constraints` and creates no need for one it does not know (9.2.0
                        // `api/need.py`, "invalid_constraints"); without that table every constraint is unknown. With it, the configuration computes.
                        ("constraints", Value::List(members))
                            if !members.is_empty()
                                && !configuration
                                    .computed
                                    .iter()
                                    .any(|key| key == "needs.constraints") =>
                        {
                            return Err(refuse(
                                "sphinx_needs_value",
                                format!(
                                    "the constraint {} is not in needs_constraints, which the configuration does not declare: Sphinx-Needs creates no need",
                                    members[0].value
                                ),
                                at_of(raw),
                            ));
                        }
                        _ => {}
                    }
                    attributes.push(Attribute {
                        name: Spanned {
                            value: field.name.clone(),
                            span: name.span.clone(),
                        },
                        value,
                    });
                }
                Some(Declared::Link(link)) => match self.links(link, raw)? {
                    Ok(found) => {
                        for (target, condition) in found {
                            if links.iter().any(
                                |(kind, other, _): &(
                                    Spanned<String>,
                                    Spanned<String>,
                                    Option<Spanned<String>>,
                                )| {
                                    kind.value == link.name && other.value == target.value
                                },
                            ) {
                                // Sphinx-Needs drops a repeated link and keeps two conditions on one target; the view holds one link for a type, source and target.
                                return Err(refuse(
                                    "sphinx_needs_value",
                                    format!(
                                        "the link to {} is stated twice in the option {}",
                                        target.value, link.name
                                    ),
                                    at_of(&target),
                                ));
                            }
                            links.push((
                                Spanned {
                                    value: link.name.clone(),
                                    span: name.span.clone(),
                                },
                                target,
                                condition,
                            ));
                        }
                    }
                    Err(value) => attributes.push(Attribute {
                        name: Spanned {
                            value: link.name.clone(),
                            span: name.span.clone(),
                        },
                        value,
                    }),
                },
            }
        }
        // A need without an identifier gets a generated one in a build (`needs_id_required` off): a value the file does not state.
        let Some(identifier) = identifier.filter(|identifier| !identifier.value.is_empty()) else {
            return Err(refuse(
                "sphinx_needs_id_missing",
                format!("a {} directive states no :id:", kind.directive),
                start,
            ));
        };
        if identifier.value.chars().any(char::is_control) {
            return Err(refuse(
                "sphinx_needs_id",
                "an identifier holds a control character",
                at_of(&identifier),
            ));
        }
        match configuration.admits(kind, &identifier.value) {
            (Admission::Admitted, _) => {}
            (Admission::Refused, pattern) => {
                return Err(refuse(
                    "sphinx_needs_id",
                    format!(
                        "the identifier {} is not admitted by the pattern {pattern}",
                        identifier.value
                    ),
                    at_of(&identifier),
                ));
            }
            (Admission::Undecided, pattern) => {
                return Err(refuse(
                    "sphinx_needs_id",
                    format!(
                        "whether the pattern {pattern} admits the identifier {} needs a Unicode property of a non-ASCII character",
                        identifier.value
                    ),
                    at_of(&identifier),
                ));
            }
        }
        if !self.identifiers.insert(identifier.value.clone()) {
            return Err(refuse(
                "sphinx_needs_id_duplicate",
                format!("the identifier {} is given to two needs", identifier.value),
                at_of(&identifier),
            ));
        }
        match &source.title {
            Some(title) => {
                if configuration.parse_dynamic_functions && title.value.contains("[[") {
                    self.flag("rst_needs_dynamic_value", at_of(title), "the title");
                }
            }
            // No title is derived from content; where a build would derive one, the conversion out of RST refuses.
            None => match derive {
                Some((true, offset)) => {
                    self.flag("rst_needs_template", offset, "title_from_content")
                }
                None if configuration.title_from_content => self.flag(
                    "rst_needs_config_computed",
                    start,
                    "needs.title_from_content",
                ),
                _ => {
                    if !configuration.title_optional {
                        return Err(refuse(
                            "sphinx_needs_title_missing",
                            format!(
                                "the need {} has no title and the configuration does not set title_optional",
                                identifier.value
                            ),
                            start,
                        ));
                    }
                }
            },
        }
        // The item and its links stand where the need starts: before the needs nested in its content.
        let index = self.view.items.len();
        for (kind, target, condition) in links {
            self.view.links.push(Link {
                kind,
                source: Spanned {
                    value: identifier.value.clone(),
                    span: identifier.span.clone(),
                },
                target,
                condition,
                residue: Vec::new(),
            });
        }
        self.view.items.push(Item {
            id: identifier.clone(),
            kind: Some(Spanned {
                value: kind.directive.clone(),
                span: source.directive.span.clone(),
            }),
            title: source.title.map(Title::Plain),
            text: None,
            attributes,
            residue: Vec::new(),
        });
        let (mut text, mut children) = (Vec::new(), Vec::new());
        for block in source.content {
            match block {
                // A nested need is an item of its own and a child in the outline; a marker keeps its place in the parent's text.
                Block::Need(nested) => {
                    // The marker is the explicit markup start of the nested directive: the bytes of the need itself belong to its item.
                    let span = nested.span.start..nested.span.start + 2;
                    let node = self.need(*nested)?;
                    if let Content::Item(nested) = &node.content {
                        text.push(element(
                            "need",
                            vec![("id", nested.value.clone())],
                            Vec::new(),
                            span,
                        ));
                    }
                    children.push(node);
                }
                other => text.extend(block::nodes(vec![other])?),
            }
        }
        self.scan(&text);
        self.view.items[index].text = (!text.is_empty()).then_some(text);
        Ok(Node {
            content: Content::Item(identifier),
            outline: children,
            residue: Vec::new(),
        })
    }
}
fn flush(frame: &mut Frame) {
    if !frame.pending.is_empty() {
        frame.nodes.push(Node {
            content: Content::Body(std::mem::take(&mut frame.pending)),
            outline: Vec::new(),
            residue: Vec::new(),
        });
    }
}
/// Read one RST artifact under a configuration.
pub fn read(
    bytes: &[u8],
    configuration: &Configuration,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Reading> {
    // Lines, the block tree and the view each hold the text once more, with their spans.
    let source = crate::source::admit(bytes, limits, 48, cancel)?;
    let base = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let lines = lines::split(&source[base..], base)?;
    let need_types: Vec<String> = configuration
        .types
        .iter()
        .map(|kind| kind.directive.to_ascii_lowercase())
        .collect();
    let classify = |name: &str| classify(configuration, name);
    let mut reader = Reader {
        lines: &lines,
        classify: &classify,
        need_types: &need_types,
        limits,
        cancel,
        units: 0,
        syntax: Vec::new(),
    };
    let region: Vec<At> = (0..lines.len() as u32)
        .map(|line| At { line, column: 0 })
        .collect();
    let blocks = reader.body(&region, Place::Top, 0)?;
    let mut builder = Builder {
        configuration,
        view: View::default(),
        computed: Vec::new(),
        identifiers: BTreeSet::new(),
    };
    let mut styles: Vec<(char, bool)> = Vec::new();
    let mut frames = vec![Frame {
        level: 0,
        title: None,
        label: None,
        nodes: Vec::new(),
        pending: Vec::new(),
        transition: false,
    }];
    let mut documents: Vec<Document> = Vec::new();
    // Close the sections at `level` and below: a top-level section is a document, a deeper one a heading node.
    let close = |frames: &mut Vec<Frame>, documents: &mut Vec<Document>, level: usize| {
        while frames
            .last()
            .is_some_and(|frame| frame.level >= level && frame.level > 0)
        {
            let mut frame = frames.pop().expect("a frame");
            flush(&mut frame);
            let title = frame.title.expect("a section has a title");
            if frame.level == 1 {
                documents.push(Document {
                    id: frame.label,
                    title: Some(title),
                    kind: None,
                    outline: frame.nodes,
                    residue: Vec::new(),
                });
            } else {
                frames.last_mut().expect("a parent").nodes.push(Node {
                    content: Content::Heading {
                        text: title,
                        label: frame.label,
                    },
                    outline: frame.nodes,
                    residue: Vec::new(),
                });
            }
        }
    };
    let mut label: Option<Spanned<String>> = None;
    let mut blocks = blocks.into_iter().peekable();
    while let Some(block) = blocks.next() {
        crate::source::check_cancel(cancel)?;
        let current = frames.last().expect("a frame").level;
        match block {
            // `.. _label:` directly before a title labels the section.
            Block::Target {
                label: Some(found), ..
            } if matches!(blocks.peek(), Some(Block::Title { .. })) => label = Some(found),
            Block::Title { text, style, span } => {
                // Section levels by the order of first use (`states.py`, `RSTState.check_subsection`).
                let level = match styles.iter().position(|known| *known == style) {
                    Some(index) if index < current + 1 => index + 1,
                    None if styles.len() == current => {
                        styles.push(style);
                        styles.len()
                    }
                    _ => {
                        return Err(refuse(
                            "rst_title_level",
                            "a title's adornment skips a section level",
                            span.start,
                        ));
                    }
                };
                close(&mut frames, &mut documents, level);
                let parent = frames.last_mut().expect("a parent");
                flush(parent);
                // What stands before the first section is a document of its own, without a title.
                if level == 1 && !parent.nodes.is_empty() {
                    documents.push(Document {
                        id: None,
                        title: None,
                        kind: None,
                        outline: std::mem::take(&mut parent.nodes),
                        residue: Vec::new(),
                    });
                }
                frames.push(Frame {
                    level,
                    title: Some(text),
                    label: label.take(),
                    nodes: Vec::new(),
                    pending: Vec::new(),
                    transition: false,
                });
            }
            Block::Transition(span) => {
                // Docutils reports a transition that starts a document or section or follows another (`transforms/misc.py`, `Transitions`).
                let frame = frames.last_mut().expect("a frame");
                if frame.nodes.is_empty() && frame.pending.is_empty() || frame.transition {
                    return Err(lines::unsupported(
                        "a transition at the start of a document or section, or directly after another",
                        span.start,
                    ));
                }
                frame
                    .pending
                    .push(element("hr", Vec::new(), Vec::new(), span));
                frame.transition = true;
            }
            Block::Need(need) => {
                let node = builder.need(*need)?;
                let frame = frames.last_mut().expect("a frame");
                flush(frame);
                frame.nodes.push(node);
                frame.transition = false;
            }
            Block::Target { raw, .. } => {
                let frame = frames.last_mut().expect("a frame");
                flush(frame);
                frame.nodes.push(Node {
                    content: Content::Opaque(raw),
                    outline: Vec::new(),
                    residue: Vec::new(),
                });
                frame.transition = false;
            }
            Block::Opaque {
                construct,
                name,
                raw,
            } => {
                if let Some(name) = name.as_ref().filter(|_| construct == "directive") {
                    let lower = name.value.to_ascii_lowercase();
                    if COMPUTING_DIRECTIVES.contains(&lower.as_str()) {
                        builder.flag(
                            "rst_needs_computed_directive",
                            at_of(&raw),
                            format!("the directive {lower}"),
                        );
                    }
                }
                let frame = frames.last_mut().expect("a frame");
                flush(frame);
                frame.nodes.push(Node {
                    content: Content::Opaque(raw),
                    outline: Vec::new(),
                    residue: Vec::new(),
                });
                frame.transition = false;
            }
            Block::Text(node) => {
                builder.scan(std::slice::from_ref(&node));
                let frame = frames.last_mut().expect("a frame");
                frame.pending.push(node);
                frame.transition = false;
            }
        }
    }
    // A transition that ends a section stands between sections for Docutils; one that ends the document is reported.
    if frames.last().is_some_and(|frame| frame.transition) {
        return Err(lines::unsupported(
            "a document ends with a transition",
            bytes.len(),
        ));
    }
    close(&mut frames, &mut documents, 1);
    let mut root = frames.pop().expect("the root frame");
    flush(&mut root);
    // Only where the file has no section at all: with sections, the root was emptied at the first title.
    if !root.nodes.is_empty() {
        documents.push(Document {
            id: None,
            title: None,
            kind: None,
            outline: root.nodes,
            residue: Vec::new(),
        });
    }
    builder.view.documents = documents;
    builder.computed.sort_by_key(|computed| computed.offset);
    Ok(Reading {
        view: builder.view,
        computed: builder.computed,
        syntax: reader.syntax,
    })
}
/// Read text that is not a document: the `content` of a need in a needs exchange file. No section title and no
/// need is read there, and the nodes carry no span: the text was decoded from a JSON string.
pub(crate) fn content(
    source: &str,
    configuration: &Configuration,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Text> {
    crate::source::admit(source.as_bytes(), limits, 48, cancel)?;
    let lines = lines::split(source, 0)?;
    let classify = |name: &str| match classify(configuration, name) {
        Class::Need => Class::Opaque,
        class => class,
    };
    let mut reader = Reader {
        lines: &lines,
        classify: &classify,
        need_types: &[],
        limits,
        cancel,
        units: 0,
        syntax: Vec::new(),
    };
    let region: Vec<At> = (0..lines.len() as u32)
        .map(|line| At { line, column: 0 })
        .collect();
    let blocks = reader.body(&region, Place::Inner, 0)?;
    let mut text = block::nodes(blocks)?;
    let mut stack: Vec<&mut TextNode> = text.iter_mut().collect();
    while let Some(node) = stack.pop() {
        match node {
            TextNode::Run(run) => run.span = None,
            TextNode::Element { children, span, .. } => {
                *span = None;
                stack.extend(children.iter_mut());
            }
        }
    }
    Ok(text)
}
