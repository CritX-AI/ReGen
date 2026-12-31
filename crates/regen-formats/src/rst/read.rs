// SPDX-License-Identifier: Apache-2.0
//! From blocks to the requirements view: sections become documents and headings, a need directive of a
//! configured type becomes an item with its links, everything else is body text or a carried unit.
//!
//! A need directive is read as Sphinx-Needs 9.2.0 reads it (`directives/need.py`, `NeedDirective.run`;
//! `needs_schema.py`, `FieldSchema.convert_directive_option`, `LinkSchema.convert_directive_option`,
//! `_split_list`, `_split_link_list`; `need_item.py`, `NeedLink.from_string_with_warnings`), with two
//! differences that are both stricter: nothing is computed, and whatever Sphinx-Needs reports with a warning
//! and then drops is a refusal here.
use super::block::{self, At, Block, Class, NeedSource, Place, Reader, element};
use super::lines::{self, drop_string, drop_vec, push};
use crate::id_pattern::Admission;
use crate::needs_config::{Configuration, ContentModel, Declared, Field, Kind, LinkType, NeedType};
use crate::requirements::view::{
    Attribute, Content, Document, Item, Link, Node, Spanned, Text, TextNode, Title, Value, View,
};
use crate::source::Budget;
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::{collections::BTreeSet, ops::Range};
/// One link target as written, with the label it states.
type LinkTarget = (Spanned<String>, Option<Spanned<String>>);
const VIEW_STORAGE: &str = "reStructuredText view storage";
const LINK_STORAGE: &str = "reStructuredText link storage";
const LIST_STORAGE: &str = "reStructuredText list storage";

fn view_push<T>(budget: &mut Budget<'_>, values: &mut Vec<T>, value: T) -> Result<()> {
    push(budget, values, value, VIEW_STORAGE)
}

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
impl std::fmt::Debug for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reading")
            .field("computed", &self.computed.len())
            .field("syntax", &self.syntax.len())
            .finish_non_exhaustive()
    }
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
fn parts(whole: &Spanned<String>) -> impl Fn(usize, usize) -> Range<usize> + use<> {
    let exact = whole
        .span
        .as_ref()
        .is_some_and(|s| s.len() == whole.value.len())
        && !whole.value.contains('\n');
    let span = whole.span.clone();
    move |from, to| match &span {
        Some(span) if exact => span.start + from..span.start + to,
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
fn list_members(text: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut start = 0;
    text.split([';', '|', ',']).filter_map(move |raw| {
        let from = start + (raw.len() - raw.trim_start().len());
        let to = start + raw.trim_end().len();
        start += raw.len() + 1;
        (to > from).then_some((from, to))
    })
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
    let mut brackets = 0;
    let Some(close) = inner.bytes().enumerate().find_map(|(index, byte)| {
        brackets = if byte == b']' { brackets + 1 } else { 0 };
        (brackets == depth).then(|| index + 1 - depth)
    }) else {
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
    fn flag(
        &mut self,
        budget: &mut Budget<'_>,
        code: &'static str,
        offset: usize,
        description: &[&str],
    ) -> Result<()> {
        let length = description.iter().map(|text| text.len()).sum();
        budget.charge_named(length, VIEW_STORAGE)?;
        let mut what = String::with_capacity(length);
        for text in description {
            what.push_str(text);
        }
        view_push(budget, &mut self.computed, Computed { code, offset, what })
    }
    /// Record what a build would compute from inside a text: the `ndf` role and the directives that change needs.
    fn scan(&mut self, text: &[TextNode], budget: &mut Budget<'_>) -> Result<()> {
        for node in text {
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
                .map(|(_, value)| value.value.as_str());
            let offset = span.as_ref().map_or(0, |span| span.start);
            match tag.value.as_str() {
                "role" if name.is_some_and(|name| name.eq_ignore_ascii_case("ndf")) => {
                    self.flag(budget, "rst_needs_dynamic_value", offset, &["the ndf role"])?;
                }
                "directive" => self.flag_directive(name, offset, budget)?,
                _ => {}
            }
            self.scan(children, budget)?;
        }
        Ok(())
    }
    fn flag_directive(
        &mut self,
        name: Option<&str>,
        offset: usize,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        if let Some(name) = name.and_then(|name| {
            COMPUTING_DIRECTIVES
                .iter()
                .copied()
                .find(|known| known.eq_ignore_ascii_case(name))
        }) {
            self.flag(
                budget,
                "rst_needs_computed_directive",
                offset,
                &["the directive ", name],
            )?;
        }
        Ok(())
    }
    fn value(
        &mut self,
        field: &Field,
        raw: Spanned<String>,
        budget: &mut Budget<'_>,
    ) -> Result<Value> {
        let bad = |what: &str| {
            refuse(
                "sphinx_needs_value",
                format!("the option {} holds {:?}: {what}", field.name, raw.value),
                at_of(&raw),
            )
        };
        if computes(
            field.kind,
            &raw.value,
            self.configuration.dynamic(field.dynamic),
            field.variants,
        ) {
            self.flag(
                budget,
                "rst_needs_dynamic_value",
                at_of(&raw),
                &["the option ", &field.name],
            )?;
            return Ok(Value::String(raw));
        }
        Ok(match field.kind {
            Kind::String => Value::String(raw),
            Kind::Date => {
                if !date_lexeme(&raw.value, field.format.as_deref().unwrap_or("date")) {
                    return Err(bad("not a date of the field's format"));
                }
                Value::Date(raw)
            }
            // Sphinx-Needs converts with Python's `int` and `float` and reads an empty option as 0. The view keeps the lexeme, so the
            // profile reads the lexemes JSON can spell and states no number the file does not.
            Kind::Integer => {
                if !integer_lexeme(&raw.value) {
                    return Err(bad("not an integer written without sign or leading zero"));
                }
                Value::Integer(raw)
            }
            Kind::Number => {
                if !number_lexeme(&raw.value) {
                    return Err(bad("not a finite decimal number"));
                }
                Value::Real(raw)
            }
            Kind::Boolean => {
                let value = boolean_word(&raw.value).ok_or_else(|| bad("not a boolean word"))?;
                drop_string(budget, raw.value);
                Value::Boolean(Spanned {
                    value,
                    span: raw.span,
                })
            }
            Kind::List => {
                let mut values = Vec::new();
                let part = parts(&raw);
                for (from, to) in list_members(&raw.value) {
                    budget.charge_named(to - from, LIST_STORAGE)?;
                    push(
                        budget,
                        &mut values,
                        Spanned::new(raw.value[from..to].to_owned(), part(from, to)),
                        LIST_STORAGE,
                    )?;
                }
                drop_string(budget, raw.value);
                Value::List(values)
            }
        })
    }
    /// The links of one option, or the option as written where it holds a function (`_split_link_list`).
    fn links(
        &mut self,
        link: &LinkType,
        raw: Spanned<String>,
        budget: &mut Budget<'_>,
    ) -> Result<std::result::Result<Vec<LinkTarget>, Value>> {
        let (dynamic, text) = (self.configuration.dynamic(link.dynamic), raw.value.as_str());
        let (mut found, mut start, mut computed) = (Vec::new(), 0, false);
        let part = parts(&raw);
        for (at, c) in text
            .char_indices()
            .chain(std::iter::once((text.len(), ';')))
        {
            let slot = &text[start..at];
            if (dynamic && text[at..].starts_with("[[")
                || link.variants && (text[at..].starts_with("<<") || text[at..].starts_with("<{")))
                && slot.trim().is_empty()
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
                        at_of(&raw),
                    )
                })?;
                budget.charge_named(target.len() + condition.map_or(0, str::len), LINK_STORAGE)?;
                let condition = condition.map(|condition| {
                    let begin = from + item.find(condition).unwrap_or(0);
                    Spanned::new(condition.to_owned(), part(begin, begin + condition.len()))
                });
                push(
                    budget,
                    &mut found,
                    (
                        Spanned::new(target.to_owned(), part(from, from + target.len())),
                        condition,
                    ),
                    LINK_STORAGE,
                )?;
            }
            start = at + 1;
        }
        if computed {
            for (target, condition) in found.drain(..) {
                drop_string(budget, target.value);
                if let Some(condition) = condition {
                    drop_string(budget, condition.value);
                }
            }
            drop_vec(budget, found);
            self.flag(
                budget,
                "rst_needs_dynamic_value",
                at_of(&raw),
                &["the link option ", &link.name],
            )?;
            return Ok(Err(Value::String(raw)));
        }
        drop_string(budget, raw.value);
        Ok(Ok(found))
    }
    fn need(&mut self, source: NeedSource, budget: &mut Budget<'_>) -> Result<Node> {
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
        let option_slots =
            source.options.capacity() * size_of::<(Spanned<String>, Spanned<String>)>();
        for (name, raw) in source.options {
            match configuration.option(kind, &name.value) {
                None => {
                    return Err(refuse(
                        "sphinx_needs_option",
                        format!(
                            "the option {} is no field or link type of the need type {}",
                            name.value, kind.directive
                        ),
                        at_of(&name),
                    ));
                }
                Some(Declared::Id) => identifier = Some(raw),
                Some(Declared::Field(field)) => {
                    let value_offset = at_of(&raw);
                    let value = self.value(field, raw, budget)?;
                    match (field.name.as_str(), &value) {
                        ("jinja_content", Value::Boolean(Spanned { value: true, .. })) => {
                            self.flag(
                                budget,
                                "rst_needs_template",
                                at_of(&name),
                                &["jinja_content"],
                            )?;
                        }
                        ("template" | "pre_template" | "post_template", Value::String(text))
                            if !text.value.is_empty() =>
                        {
                            self.flag(budget, "rst_needs_template", at_of(&name), &[&field.name])?;
                        }
                        ("title_from_content", Value::Boolean(flag)) => {
                            derive = Some((flag.value, at_of(&name)));
                        }
                        ("delete", Value::Boolean(Spanned { value: true, .. })) => self.flag(
                            budget,
                            "rst_needs_computed_directive",
                            at_of(&name),
                            &["the option delete"],
                        )?,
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
                                value_offset,
                            ));
                        }
                        _ => {}
                    }
                    budget.charge_named(field.name.len(), VIEW_STORAGE)?;
                    view_push(
                        budget,
                        &mut attributes,
                        Attribute {
                            name: Spanned {
                                value: field.name.clone(),
                                span: name.span.clone(),
                            },
                            value,
                        },
                    )?;
                }
                Some(Declared::Link(link)) => match self.links(link, raw, budget)? {
                    Ok(found) => {
                        // The block reader admits each option name once, and
                        // configuration matches it by name, ignoring case.
                        let index_bytes = found.len().max(2) * 4 * size_of::<&str>();
                        budget.charge_named(index_bytes, "reStructuredText link index")?;
                        let mut seen = std::collections::HashSet::with_capacity(found.len());
                        for (target, _) in &found {
                            if !seen.insert(target.value.as_str()) {
                                // Sphinx-Needs drops a repeated link and keeps two conditions on one target; the view holds one link for a type, source and target.
                                return Err(refuse(
                                    "sphinx_needs_value",
                                    format!(
                                        "the link to {} is stated twice in the option {}",
                                        target.value, link.name
                                    ),
                                    at_of(target),
                                ));
                            }
                        }
                        drop(seen);
                        budget.release(index_bytes);
                        let found_slots = found.capacity() * size_of::<LinkTarget>();
                        for (target, condition) in found {
                            budget.charge_named(link.name.len(), LINK_STORAGE)?;
                            push(
                                budget,
                                &mut links,
                                (
                                    Spanned {
                                        value: link.name.clone(),
                                        span: name.span.clone(),
                                    },
                                    target,
                                    condition,
                                ),
                                LINK_STORAGE,
                            )?;
                        }
                        budget.release(found_slots);
                    }
                    Err(value) => {
                        budget.charge_named(link.name.len(), VIEW_STORAGE)?;
                        view_push(
                            budget,
                            &mut attributes,
                            Attribute {
                                name: Spanned {
                                    value: link.name.clone(),
                                    span: name.span.clone(),
                                },
                                value,
                            },
                        )?;
                    }
                },
            }
            drop_string(budget, name.value);
        }
        budget.release(option_slots);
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
        budget.charge_named(
            identifier.value.len() * 2 + 512,
            "reStructuredText identifier storage",
        )?;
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
                    self.flag(
                        budget,
                        "rst_needs_dynamic_value",
                        at_of(title),
                        &["the title"],
                    )?;
                }
            }
            // No title is derived from content; where a build would derive one, the conversion out of RST refuses.
            None => match derive {
                Some((true, offset)) => {
                    self.flag(
                        budget,
                        "rst_needs_template",
                        offset,
                        &["title_from_content"],
                    )?;
                }
                None if configuration.title_from_content => self.flag(
                    budget,
                    "rst_needs_config_computed",
                    start,
                    &["needs.title_from_content"],
                )?,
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
        let link_slots = links.capacity()
            * size_of::<(Spanned<String>, Spanned<String>, Option<Spanned<String>>)>();
        for (kind, target, condition) in links {
            budget.charge_named(identifier.value.len(), LINK_STORAGE)?;
            view_push(
                budget,
                &mut self.view.links,
                Link {
                    kind,
                    source: Spanned {
                        value: identifier.value.clone(),
                        span: identifier.span.clone(),
                    },
                    target,
                    condition,
                    residue: Vec::new(),
                },
            )?;
        }
        budget.release(link_slots);
        drop_string(budget, source.directive.value);
        budget.charge_named(kind.directive.len(), VIEW_STORAGE)?;
        view_push(
            budget,
            &mut self.view.items,
            Item {
                id: identifier.clone(),
                kind: Some(Spanned {
                    value: kind.directive.clone(),
                    span: source.directive.span.clone(),
                }),
                title: source.title.map(Title::Plain),
                text: None,
                attributes,
                residue: Vec::new(),
            },
        )?;
        let (mut text, mut children) = (Vec::new(), Vec::new());
        let content_slots = source.content.capacity() * size_of::<Block>();
        for block in source.content {
            match block {
                // A nested need is an item of its own and a child in the outline; a marker keeps its place in the parent's text.
                Block::Need(nested) => {
                    // The marker is the explicit markup start of the nested directive: the bytes of the need itself belong to its item.
                    let span = nested.span.start..nested.span.start + 2;
                    let nested = {
                        let owned = nested;
                        *owned
                    };
                    budget.release(size_of::<NeedSource>());
                    let node = self.need(nested, budget)?;
                    if let Content::Item(nested) = &node.content {
                        budget.charge_named(nested.value.len(), VIEW_STORAGE)?;
                        let marker = element(
                            budget,
                            "need",
                            [("id", Some(Spanned::derived(nested.value.clone())))],
                            Vec::new(),
                            span,
                        )?;
                        view_push(budget, &mut text, marker)?;
                    }
                    view_push(budget, &mut children, node)?;
                }
                other => {
                    let node = other.into_node(budget)?;
                    view_push(budget, &mut text, node)?;
                }
            }
        }
        budget.release(content_slots);
        self.scan(&text, budget)?;
        self.view.items[index].text = (!text.is_empty()).then_some(text);
        Ok(Node {
            content: Content::Item(identifier),
            outline: children,
            residue: Vec::new(),
        })
    }
}
fn flush(frame: &mut Frame, budget: &mut Budget<'_>) -> Result<()> {
    if !frame.pending.is_empty() {
        view_push(
            budget,
            &mut frame.nodes,
            Node {
                content: Content::Body(std::mem::take(&mut frame.pending)),
                outline: Vec::new(),
                residue: Vec::new(),
            },
        )?;
    }
    Ok(())
}
/// Read one RST artifact under a configuration.
pub fn read(
    bytes: &[u8],
    configuration: &Configuration,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Reading> {
    // Keep source, lines, and blocks charged together until projection no longer needs the lines.
    let source = crate::source::admit(bytes, limits, 1, cancel)?;
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
    let base = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let lines = lines::split(&source[base..], base, &mut budget)?;
    budget.charge_named(
        lines.len() * size_of::<At>(),
        "reStructuredText line storage",
    )?;
    let line_storage = budget.charged() - bytes.len() as u64;
    let classify = |name: &str| classify(configuration, name);
    let mut syntax = Vec::new();
    let mut reader = Reader {
        lines: &lines,
        classify: &classify,
        need_types: &configuration.types,
        budget,
        units: 0,
        syntax: Some(&mut syntax),
    };
    let region: Vec<At> = (0..lines.len() as u32)
        .map(|line| At { line, column: 0 })
        .collect();
    let blocks = reader.body(&region, Place::Top, 0)?;
    // Both phases limit live bytes only. Carry the block and syntax charges into
    // projection after freeing the line buffers; no unit or expansion counters are used here.
    let retained = reader.budget.charged() - line_storage;
    drop((region, lines));
    let mut budget = Budget::new(limits, cancel, retained)?;
    let mut builder = Builder {
        configuration,
        view: View::default(),
        computed: Vec::new(),
        identifiers: BTreeSet::new(),
    };
    let mut styles: Vec<(char, bool)> = Vec::new();
    budget.charge_named(size_of::<Frame>(), "reStructuredText view storage")?;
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
    let close = |frames: &mut Vec<Frame>,
                 documents: &mut Vec<Document>,
                 level: usize,
                 budget: &mut Budget<'_>|
     -> Result<()> {
        while frames
            .last()
            .is_some_and(|frame| frame.level >= level && frame.level > 0)
        {
            let mut frame = frames.pop().expect("a frame");
            flush(&mut frame, budget)?;
            let title = frame.title.expect("a section has a title");
            if frame.level == 1 {
                view_push(
                    budget,
                    documents,
                    Document {
                        id: frame.label,
                        title: Some(title),
                        kind: None,
                        outline: frame.nodes,
                        residue: Vec::new(),
                    },
                )?;
            } else {
                let parent = frames
                    .last_mut()
                    .ok_or_else(|| Error::missing("parent section"))?;
                view_push(
                    budget,
                    &mut parent.nodes,
                    Node {
                        content: Content::Heading {
                            text: title,
                            label: frame.label,
                        },
                        outline: frame.nodes,
                        residue: Vec::new(),
                    },
                )?;
            }
        }
        Ok(())
    };
    let mut label: Option<Spanned<String>> = None;
    let block_slots = blocks.capacity() * size_of::<Block>();
    let mut blocks = blocks.into_iter().peekable();
    while let Some(block) = blocks.next() {
        crate::source::check_cancel(cancel)?;
        let current = frames.last().expect("a frame").level;
        match block {
            // `.. _label:` directly before a title labels the section.
            Block::Target {
                label: Some(found),
                raw,
            } if matches!(blocks.peek(), Some(Block::Title { .. })) => {
                drop_string(&mut budget, raw.value);
                label = Some(found);
            }
            Block::Title { text, style, span } => {
                // Section levels by the order of first use (`states.py`, `RSTState.check_subsection`).
                let level = match styles.iter().position(|known| *known == style) {
                    Some(index) if index < current + 1 => index + 1,
                    None if styles.len() == current => {
                        view_push(&mut budget, &mut styles, style)?;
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
                close(&mut frames, &mut documents, level, &mut budget)?;
                let parent = frames.last_mut().expect("a parent");
                flush(parent, &mut budget)?;
                // What stands before the first section is a document of its own, without a title.
                if level == 1 && !parent.nodes.is_empty() {
                    view_push(
                        &mut budget,
                        &mut documents,
                        Document {
                            id: None,
                            title: None,
                            kind: None,
                            outline: std::mem::take(&mut parent.nodes),
                            residue: Vec::new(),
                        },
                    )?;
                }
                view_push(
                    &mut budget,
                    &mut frames,
                    Frame {
                        level,
                        title: Some(text),
                        label: label.take(),
                        nodes: Vec::new(),
                        pending: Vec::new(),
                        transition: false,
                    },
                )?;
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
                let node = element(&mut budget, "hr", [], Vec::new(), span)?;
                view_push(&mut budget, &mut frame.pending, node)?;
                frame.transition = true;
            }
            Block::Need(need) => {
                let need = {
                    let owned = need;
                    *owned
                };
                budget.release(size_of::<NeedSource>());
                let node = builder.need(need, &mut budget)?;
                let frame = frames.last_mut().expect("a frame");
                flush(frame, &mut budget)?;
                view_push(&mut budget, &mut frame.nodes, node)?;
                frame.transition = false;
            }
            Block::Target { label, raw } => {
                if let Some(label) = label {
                    drop_string(&mut budget, label.value);
                }
                let frame = frames.last_mut().expect("a frame");
                flush(frame, &mut budget)?;
                view_push(
                    &mut budget,
                    &mut frame.nodes,
                    Node {
                        content: Content::Opaque(raw),
                        outline: Vec::new(),
                        residue: Vec::new(),
                    },
                )?;
                frame.transition = false;
            }
            Block::Opaque {
                construct,
                name,
                raw,
            } => {
                if let Some(name) = name {
                    if construct == "directive" {
                        builder.flag_directive(Some(&name.value), at_of(&raw), &mut budget)?;
                    }
                    drop_string(&mut budget, name.value);
                }
                let frame = frames.last_mut().expect("a frame");
                flush(frame, &mut budget)?;
                view_push(
                    &mut budget,
                    &mut frame.nodes,
                    Node {
                        content: Content::Opaque(raw),
                        outline: Vec::new(),
                        residue: Vec::new(),
                    },
                )?;
                frame.transition = false;
            }
            Block::Text(node) => {
                builder.scan(std::slice::from_ref(&node), &mut budget)?;
                let frame = frames.last_mut().expect("a frame");
                view_push(&mut budget, &mut frame.pending, node)?;
                frame.transition = false;
            }
        }
    }
    drop(blocks);
    budget.release(block_slots);
    drop_vec(&mut budget, styles);
    // A transition that ends a section stands between sections for Docutils; one that ends the document is reported.
    if frames.last().is_some_and(|frame| frame.transition) {
        return Err(lines::unsupported(
            "a document ends with a transition",
            bytes.len(),
        ));
    }
    close(&mut frames, &mut documents, 1, &mut budget)?;
    let mut root = frames.pop().expect("the root frame");
    drop_vec(&mut budget, frames);
    flush(&mut root, &mut budget)?;
    // Only where the file has no section at all: with sections, the root was emptied at the first title.
    if !root.nodes.is_empty() {
        view_push(
            &mut budget,
            &mut documents,
            Document {
                id: None,
                title: None,
                kind: None,
                outline: root.nodes,
                residue: Vec::new(),
            },
        )?;
    }
    builder.view.documents = documents;
    budget.charge_named(builder.computed.len() * size_of::<Computed>(), VIEW_STORAGE)?;
    builder.computed.sort_by_key(|computed| computed.offset);
    Ok(Reading {
        view: builder.view,
        computed: builder.computed,
        syntax,
    })
}

fn clear_spans(nodes: &mut [TextNode]) {
    for node in nodes {
        match node {
            TextNode::Run(run) => run.span = None,
            TextNode::Element { children, span, .. } => {
                *span = None;
                clear_spans(children);
            }
        }
    }
}

/// Read text that is not a document: the `content` of a need in a needs exchange file. No section title and no
/// need is read there, and the nodes carry no span: the text was decoded from a JSON string.
pub(crate) fn content(
    source: &str,
    configuration: &Configuration,
    held_including_source: u64,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Text> {
    crate::source::admit(source.as_bytes(), limits, 1, cancel)?;
    let mut budget = Budget::new(limits, cancel, held_including_source)?;
    let lines = lines::split(source, 0, &mut budget)?;
    budget.charge_named(
        lines.len() * size_of::<At>(),
        "reStructuredText line storage",
    )?;
    let line_storage = budget.charged() - held_including_source;
    let classify = |name: &str| match classify(configuration, name) {
        Class::Need => Class::Opaque,
        class => class,
    };
    let mut reader = Reader {
        lines: &lines,
        classify: &classify,
        need_types: &[],
        budget,
        units: 0,
        syntax: None,
    };
    let region: Vec<At> = (0..lines.len() as u32)
        .map(|line| At { line, column: 0 })
        .collect();
    let blocks = reader.body(&region, Place::Inner, 0)?;
    // As in the artifact reader, only live storage passes to projection.
    let retained = reader.budget.charged() - line_storage;
    drop((region, lines));
    let mut budget = Budget::new(limits, cancel, retained)?;
    let mut text = block::nodes(blocks, &mut budget)?;
    clear_spans(&mut text);
    Ok(text)
}
