// SPDX-License-Identifier: Apache-2.0
//! The requirements view as JSON, member for member the tree of `tree.rs`: what every
//! `X-to-json-checked` writes and every `json-to-X-checked` reads, so the JSON of one format is input
//! to another. Schema: `contracts/requirements/requirements-view.schema.json`.
//!
//! Writing is total but for a number whose lexeme JSON cannot spell (`view_json_number`). A document that is not
//! the view is refused with the reading format's shape code, as unsupported: an empty text or an empty list of a
//! construct's children among them, since absent is absent. Reading
//! restores what JSON itself tells apart: a string is [`Value::String`], an array of strings a
//! [`Value::List`], any other array a text; a residue string is [`Residue::String`]. The kinds a format
//! keeps apart beyond that (dates, enumeration values, identifiers, timestamps) are restored by its
//! own `from_view` from its definitions.
use super::view::{
    Attribute, Content, Document, Item, Link, Member, Node as Outline, Residue, Spanned, Text,
    TextNode, Title, Value, View,
};
use crate::json::{Document as Json, Kind, Node, write_string};
use crate::source::{append, check_cancel};
use regen_core::{Cancellation, Result, contracts::Limits};

struct Out {
    bytes: Vec<u8>,
    maximum: u64,
}
impl Out {
    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        append(&mut self.bytes, bytes, self.maximum)
    }
    fn string(&mut self, text: &str) -> Result<()> {
        write_string(&mut self.bytes, text, self.maximum)
    }
    /// Open the next member of an object.
    fn key(&mut self, first: &mut bool, name: &str) -> Result<()> {
        if !std::mem::replace(first, false) {
            self.raw(b",")?;
        }
        self.string(name)?;
        self.raw(b":")
    }
    fn number(&mut self, value: &Spanned<String>) -> Result<()> {
        if !json_number(&value.value) {
            return Err(crate::source::unsupported(
                "view_json_number",
                format!("JSON cannot spell the number {:?}", value.value),
                value.span.as_ref().map_or(0, |span| span.start),
            ));
        }
        self.raw(value.value.as_bytes())
    }
    fn strings(&mut self, values: &[Spanned<String>]) -> Result<()> {
        self.raw(b"[")?;
        for (ordinal, value) in values.iter().enumerate() {
            if ordinal > 0 {
                self.raw(b",")?;
            }
            self.string(&value.value)?;
        }
        self.raw(b"]")
    }
    fn members(&mut self, members: &[Member], depth: u64) -> Result<()> {
        self.raw(b"{")?;
        let mut first = true;
        for member in members {
            self.key(&mut first, &member.name.value)?;
            self.residue(&member.value, depth + 1)?;
        }
        self.raw(b"}")
    }
    fn residue(&mut self, value: &Residue, depth: u64) -> Result<()> {
        if depth > 64 {
            return Err(crate::source::exceeded(
                "depth",
                "requirements residue depth",
                depth,
                64,
                regen_core::Quantity::Levels,
            ));
        }
        match value {
            Residue::Map(members) => self.members(members, depth),
            Residue::List(values) => {
                self.raw(b"[")?;
                for (ordinal, value) in values.iter().enumerate() {
                    if ordinal > 0 {
                        self.raw(b",")?;
                    }
                    self.residue(value, depth + 1)?;
                }
                self.raw(b"]")
            }
            Residue::String(value)
            | Residue::Identifier(value)
            | Residue::Time(value)
            | Residue::Opaque(value) => self.string(&value.value),
            Residue::Number(value) => self.number(value),
            Residue::Boolean(value) => self.raw(if value.value { b"true" } else { b"false" }),
            Residue::Null(_) => self.raw(b"null"),
        }
    }
    fn own(&mut self, first: &mut bool, name: &str, members: &[Member]) -> Result<()> {
        if members.is_empty() {
            return Ok(());
        }
        self.key(first, name)?;
        self.members(members, 0)
    }
    fn text(&mut self, nodes: &Text, depth: u64) -> Result<()> {
        if depth > 64 {
            return Err(crate::source::exceeded(
                "depth",
                "requirements text depth",
                depth,
                64,
                regen_core::Quantity::Levels,
            ));
        }
        self.raw(b"[")?;
        for (ordinal, node) in nodes.iter().enumerate() {
            if ordinal > 0 {
                self.raw(b",")?;
            }
            match node {
                TextNode::Run(run) => self.string(&run.value)?,
                TextNode::Element {
                    tag,
                    attributes,
                    children,
                    ..
                } => {
                    self.raw(b"{\"e\":")?;
                    self.string(&tag.value)?;
                    for (name, value) in attributes {
                        self.raw(b",")?;
                        self.string(&name.value)?;
                        self.raw(b":")?;
                        self.string(&value.value)?;
                    }
                    if !children.is_empty() {
                        self.raw(b",\"c\":")?;
                        self.text(children, depth + 1)?;
                    }
                    self.raw(b"}")?;
                }
            }
        }
        self.raw(b"]")
    }
    fn value(&mut self, value: &Value) -> Result<()> {
        match value {
            Value::String(value)
            | Value::Plain(value)
            | Value::Date(value)
            | Value::Enum(value) => self.string(&value.value),
            Value::Integer(value) | Value::Real(value) => self.number(value),
            Value::Boolean(value) => self.raw(if value.value { b"true" } else { b"false" }),
            Value::EnumSet(values) | Value::List(values) => self.strings(values),
            Value::Null(_) => self.raw(b"null"),
            Value::Text(text) => self.text(text, 0),
        }
    }
    fn outline(&mut self, nodes: &[Outline], name: &str, depth: u64) -> Result<()> {
        if depth > 64 {
            return Err(crate::source::exceeded(
                "depth",
                "requirements outline depth",
                depth,
                64,
                regen_core::Quantity::Levels,
            ));
        }
        self.raw(b"[")?;
        for (ordinal, node) in nodes.iter().enumerate() {
            if ordinal > 0 {
                self.raw(b",")?;
            }
            self.raw(b"{")?;
            let mut first = true;
            match &node.content {
                Content::Item(id) => {
                    self.key(&mut first, "item")?;
                    self.string(&id.value)?;
                }
                Content::Heading { text, label } => {
                    self.key(&mut first, "heading")?;
                    self.string(&text.value)?;
                    if let Some(label) = label {
                        self.key(&mut first, "label")?;
                        self.string(&label.value)?;
                    }
                }
                Content::Body(text) => {
                    self.key(&mut first, "body")?;
                    self.text(text, 0)?;
                }
                Content::Opaque(unit) => {
                    self.key(&mut first, "opaque")?;
                    self.string(&unit.value)?;
                }
            }
            if !node.outline.is_empty() {
                self.key(&mut first, "outline")?;
                self.outline(&node.outline, name, depth + 1)?;
            }
            self.own(&mut first, name, &node.residue)?;
            self.raw(b"}")?;
        }
        self.raw(b"]")
    }
}
/// Whether a lexeme is a JSON number.
pub fn json_number(lexeme: &str) -> bool {
    let bytes = lexeme.as_bytes();
    let mut at = usize::from(bytes.first() == Some(&b'-'));
    let digits = |at: &mut usize| {
        let start = *at;
        while bytes.get(*at).is_some_and(u8::is_ascii_digit) {
            *at += 1;
        }
        *at - start
    };
    let whole = at;
    if digits(&mut at) == 0 || (bytes[whole] == b'0' && at - whole > 1) {
        return false;
    }
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        if digits(&mut at) == 0 {
            return false;
        }
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        if digits(&mut at) == 0 {
            return false;
        }
    }
    at == bytes.len()
}
/// The view as JSON in the JSON profile's own spelling. `name` is the member that holds the format's
/// residue (`reqif`, `rst`, `needs`, `sysml`).
pub fn write(
    view: &View,
    name: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    crate::json_support::serialize(&spelled(view, name, limits, cancel)?, limits, cancel)
}
/// The view as this module spells it, before the JSON profile's writer reads and spells it again ([`write`]).
fn spelled(view: &View, name: &str, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
    spelled_links(
        view,
        name,
        limits,
        cancel,
        view.links.iter().map(|link| {
            (
                link.kind.value.as_str(),
                link.source.value.as_str(),
                link.target.value.as_str(),
                Some(link),
            )
        }),
    )
}
/// Whether two views have the same JSON: `write(left)? == write(right)?`, with the same refusals in the same order.
/// The JSON profile's writer spells what this module wrote as it stands, so equal spellings are equal JSON, and the
/// right view's JSON is read again only where the spellings differ.
/// Each view is made when it is spelled and dropped after, so only one of them is held at a time.
pub(crate) fn same<L: std::borrow::Borrow<View>, R: std::borrow::Borrow<View>>(
    left: impl FnOnce() -> L,
    right: impl FnOnce() -> R,
    name: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    let left_spelled = spelled(left().borrow(), name, limits, cancel)?;
    let left_json = crate::json_support::serialize(&left_spelled, limits, cancel)?;
    let right_spelled = spelled(right().borrow(), name, limits, cancel)?;
    if left_spelled == right_spelled {
        return Ok(true);
    }
    Ok(left_json == crate::json_support::serialize(&right_spelled, limits, cancel)?)
}

fn encounter_order<K, V>(
    groups: std::collections::BTreeMap<K, (usize, V)>,
) -> Vec<(K, (usize, V))> {
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_unstable_by_key(|(_, (ordinal, _))| *ordinal);
    groups
}

fn grouped_links<'a>(
    out: &mut Out,
    name: &str,
    cancel: &dyn Cancellation,
    links: impl Iterator<Item = (&'a str, &'a str, &'a str, Option<&'a Link>)>,
) -> Result<()> {
    let mut types = std::collections::BTreeMap::new();
    for (ordinal, (kind, source, target, link)) in links.enumerate() {
        check_cancel(cancel)?;
        let (_, sources) = types
            .entry(kind)
            .or_insert_with(|| (ordinal, std::collections::BTreeMap::new()));
        let (_, targets) = sources
            .entry(source)
            .or_insert_with(|| (ordinal, Vec::new()));
        targets.push((target, link));
    }
    out.raw(b"{")?;
    let mut first = true;
    for (kind, (_, sources)) in encounter_order(types) {
        out.key(&mut first, kind)?;
        out.raw(b"{")?;
        let mut first = true;
        for (source, (_, links)) in encounter_order(sources) {
            out.key(&mut first, source)?;
            out.raw(b"{")?;
            let mut first = true;
            for (target, link) in links {
                out.key(&mut first, target)?;
                out.raw(b"{")?;
                let mut first = true;
                if let Some(link) = link {
                    if let Some(condition) = &link.condition {
                        out.key(&mut first, "condition")?;
                        out.string(&condition.value)?;
                    }
                    out.own(&mut first, name, &link.residue)?;
                }
                out.raw(b"}")?;
            }
            out.raw(b"}")?;
        }
        out.raw(b"}")?;
    }
    out.raw(b"}")
}

pub(super) fn write_links<'a>(
    view: &View,
    name: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    links: impl ExactSizeIterator<Item = (&'a str, &'a str, &'a str, Option<&'a Link>)>,
) -> Result<Vec<u8>> {
    // The JSON profile's own writer spells the result, so the output is that profile's normal form.
    crate::json_support::serialize(
        &spelled_links(view, name, limits, cancel, links)?,
        limits,
        cancel,
    )
}
fn spelled_links<'a>(
    view: &View,
    name: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    links: impl ExactSizeIterator<Item = (&'a str, &'a str, &'a str, Option<&'a Link>)>,
) -> Result<Vec<u8>> {
    let mut out = Out {
        bytes: Vec::new(),
        maximum: limits.output_bytes.min(limits.memory_bytes / 4),
    };
    out.raw(b"{")?;
    let mut first = true;
    out.own(&mut first, name, &view.residue)?;
    if !view.items.is_empty() {
        out.key(&mut first, "items")?;
        out.raw(b"{")?;
        let mut first = true;
        for item in &view.items {
            check_cancel(cancel)?;
            out.key(&mut first, &item.id.value)?;
            out.raw(b"{")?;
            let mut first = true;
            if let Some(kind) = &item.kind {
                out.key(&mut first, "type")?;
                out.string(&kind.value)?;
            }
            match &item.title {
                Some(Title::Plain(title)) => {
                    out.key(&mut first, "title")?;
                    out.string(&title.value)?;
                }
                Some(Title::Marked(title)) => {
                    out.key(&mut first, "title")?;
                    out.text(title, 0)?;
                }
                None => (),
            }
            if let Some(text) = &item.text {
                out.key(&mut first, "text")?;
                out.text(text, 0)?;
            }
            if !item.attributes.is_empty() {
                out.key(&mut first, "attributes")?;
                out.raw(b"{")?;
                let mut first = true;
                for attribute in &item.attributes {
                    out.key(&mut first, &attribute.name.value)?;
                    out.value(&attribute.value)?;
                }
                out.raw(b"}")?;
            }
            out.own(&mut first, name, &item.residue)?;
            out.raw(b"}")?;
        }
        out.raw(b"}")?;
    }
    if links.len() != 0 {
        out.key(&mut first, "links")?;
        grouped_links(&mut out, name, cancel, links)?;
    }
    if !view.documents.is_empty() {
        out.key(&mut first, "documents")?;
        out.raw(b"[")?;
        for (ordinal, document) in view.documents.iter().enumerate() {
            if ordinal > 0 {
                out.raw(b",")?;
            }
            out.raw(b"{")?;
            let mut first = true;
            if let Some(id) = &document.id {
                out.key(&mut first, "id")?;
                out.string(&id.value)?;
            }
            if let Some(title) = &document.title {
                out.key(&mut first, "title")?;
                out.string(&title.value)?;
            }
            out.key(&mut first, "outline")?;
            out.outline(&document.outline, name, 0)?;
            if let Some(kind) = &document.kind {
                out.key(&mut first, "type")?;
                out.string(&kind.value)?;
            }
            out.own(&mut first, name, &document.residue)?;
            out.raw(b"}")?;
        }
        out.raw(b"]")?;
    }
    out.raw(b"}")?;
    Ok(out.bytes)
}

struct Reader {
    name: String,
    code: &'static str,
    foreign: bool,
}
/// The members that hold what only one format has.
pub const OWN_MEMBERS: [&str; 4] = ["reqif", "rst", "needs", "sysml"];
impl Reader {
    /// A member named after a format: the reading format's own (its members), another format's where
    /// the caller excludes those (`Some(None)`), or neither.
    fn own(&self, key: &str, node: &Node<'_>) -> Result<Option<Option<Vec<Member>>>> {
        if key == self.name {
            return Ok(Some(Some(self.members(node)?)));
        }
        Ok((self.foreign && OWN_MEMBERS.contains(&key)).then_some(None))
    }
    /// A JSON document that is not the view is a refusal of the conversion (unsupported), as the tables declare it, not a malformed input.
    fn bad<T>(&self, node: &Node<'_>, message: &str) -> Result<T> {
        Err(crate::source::unsupported(
            self.code,
            format!("not the requirements view: {message}"),
            node.span.start,
        ))
    }
    fn string(&self, node: &Node<'_>, what: &str) -> Result<Spanned<String>> {
        match &node.kind {
            Kind::String(text) => Ok(Spanned::new(text.to_string(), node.span.clone())),
            _ => self.bad(node, &format!("{what} is a string")),
        }
    }
    fn object<'n, 'a>(
        &self,
        node: &'n Node<'a>,
        what: &str,
    ) -> Result<&'n [crate::json::Member<'a>]> {
        match &node.kind {
            Kind::Object(members) => Ok(members),
            _ => self.bad(node, &format!("{what} is an object")),
        }
    }
    fn array<'n, 'a>(&self, node: &'n Node<'a>, what: &str) -> Result<&'n [Node<'a>]> {
        match &node.kind {
            Kind::Array(values) => Ok(values),
            _ => self.bad(node, &format!("{what} is an array")),
        }
    }
    fn name(&self, member: &crate::json::Member<'_>) -> Spanned<String> {
        Spanned::new(member.key.to_string(), member.key_span.clone())
    }
    fn residue(&self, node: &Node<'_>) -> Result<Residue> {
        Ok(match &node.kind {
            Kind::Object(_) => Residue::Map(self.members(node)?),
            Kind::Array(values) => Residue::List(
                values
                    .iter()
                    .map(|value| self.residue(value))
                    .collect::<Result<_>>()?,
            ),
            Kind::String(text) => {
                Residue::String(Spanned::new(text.to_string(), node.span.clone()))
            }
            Kind::Number(lexeme) => {
                Residue::Number(Spanned::new((*lexeme).to_owned(), node.span.clone()))
            }
            Kind::Bool(value) => Residue::Boolean(Spanned::new(*value, node.span.clone())),
            Kind::Null => Residue::Null(Some(node.span.clone())),
        })
    }
    fn members(&self, node: &Node<'_>) -> Result<Vec<Member>> {
        self.object(node, "a format's own member")?
            .iter()
            .map(|member| {
                Ok(Member {
                    name: self.name(member),
                    value: self.residue(&member.value)?,
                })
            })
            .collect()
    }
    fn text(&self, node: &Node<'_>) -> Result<Text> {
        let nodes = self.array(node, "a text")?;
        // A nonempty text states its blocks. SysML's distinct empty documentation is read at the item.
        if nodes.is_empty() {
            return self.bad(
                node,
                "a text holds at least one node; a text that is absent has no member",
            );
        }
        nodes
            .iter()
            .map(|node| {
                Ok(match &node.kind {
                    Kind::String(run) => {
                        TextNode::Run(Spanned::new(run.to_string(), node.span.clone()))
                    }
                    Kind::Object(members) => {
                        let (mut tag, mut attributes, mut children) =
                            (None, Vec::new(), Vec::new());
                        for member in members {
                            match member.key.as_ref() {
                                "e" => {
                                    tag =
                                        Some(self.string(&member.value, "a text construct's name")?)
                                }
                                "c" => children = self.text(&member.value)?,
                                _ => attributes.push((
                                    self.name(member),
                                    self.string(&member.value, "a text attribute")?,
                                )),
                            }
                        }
                        let Some(tag) = tag else {
                            return self.bad(node, "a text construct names itself in e");
                        };
                        TextNode::Element {
                            tag,
                            attributes,
                            children,
                            span: Some(node.span.clone()),
                        }
                    }
                    _ => return self.bad(node, "a text node is a string or an object"),
                })
            })
            .collect()
    }
    fn value(&self, node: &Node<'_>) -> Result<Value> {
        let at = |text: &str| Spanned::new(text.to_owned(), node.span.clone());
        Ok(match &node.kind {
            Kind::String(text) => Value::String(at(text)),
            Kind::Number(lexeme) => {
                if lexeme.contains(['.', 'e', 'E']) {
                    Value::Real(at(lexeme))
                } else {
                    Value::Integer(at(lexeme))
                }
            }
            Kind::Bool(value) => Value::Boolean(Spanned::new(*value, node.span.clone())),
            Kind::Null => Value::Null(Some(node.span.clone())),
            Kind::Array(values)
                if values
                    .iter()
                    .all(|value| matches!(value.kind, Kind::String(_))) =>
            {
                Value::List(
                    values
                        .iter()
                        .map(|value| self.string(value, "a list member"))
                        .collect::<Result<_>>()?,
                )
            }
            Kind::Array(_) => Value::Text(self.text(node)?),
            Kind::Object(_) => {
                return self.bad(node, "an attribute value is a scalar, a list or a text");
            }
        })
    }
    fn outline(&self, node: &Node<'_>) -> Result<Vec<Outline>> {
        self.array(node, "an outline")?.iter().map(|node| {
            let (mut content, mut label, mut outline, mut residue) = (None, None, Vec::new(), Vec::new());
            for member in self.object(node, "an outline node")? {
                let value = &member.value;
                let found = match member.key.as_ref() {
                    "item" => Some(Content::Item(self.string(value, "a placed item")?)),
                    "heading" => Some(Content::Heading { text: self.string(value, "a heading")?, label: None }),
                    "body" => Some(Content::Body(self.text(value)?)),
                    "opaque" => Some(Content::Opaque(self.string(value, "an opaque unit")?)),
                    "label" => { label = Some(self.string(value, "a label")?); None }
                    "outline" => { outline = self.outline(value)?; None }
                    key => match self.own(key, value)? {
                        Some(own) => { if let Some(own) = own { residue = own; } None }
                        None => return self.bad(value, "an outline node holds item, heading, label, body, opaque, outline or the format's own member"),
                    },
                };
                if found.is_some() && content.replace(found.expect("checked")).is_some() { return self.bad(node, "an outline node holds one of item, heading, body and opaque"); }
            }
            let content = match (content, label) {
                (Some(Content::Heading { text, .. }), label) => Content::Heading { text, label },
                (Some(content), None) => content,
                _ => return self.bad(node, "an outline node holds one of item, heading, body and opaque; a label belongs to a heading"),
            };
            Ok(Outline { content, outline, residue })
        }).collect()
    }
}
/// Read the view from its JSON. `name` is the format's residue member; `code` is the refusal the
/// reading format declares for a document that is not the view (`json_reqif_shape`, ...). A member
/// named after another format is dropped where `foreign` is set (the caller records the policy that
/// excludes it) and refused with `code` otherwise.
pub fn read(
    bytes: &[u8],
    name: &str,
    code: &'static str,
    foreign: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    let document = Json::parse_with_cancel(bytes, limits, cancel)?;
    let reader = Reader {
        name: name.to_owned(),
        code,
        foreign,
    };
    if matches!(code, "json_rst_shape" | "json_reqif_shape")
        && let Kind::Array(rows) = &document.root().kind
        && !rows.is_empty()
        && rows.iter().all(|row| matches!(row.kind, Kind::Object(_)))
    {
        return reader.bad(document.root(), "a table needs a column mapping: regen convert --from json --to json --conversion json-table-to-requirements --mapping FILE --input TABLE --output VIEW, then convert the resulting view");
    }
    let mut view = View::default();
    for member in reader.object(document.root(), "the view")? {
        check_cancel(cancel)?;
        let node = &member.value;
        match member.key.as_ref() {
            "items" => {
                for member in reader.object(node, "items")? {
                    let mut item = Item {
                        id: reader.name(member),
                        kind: None,
                        title: None,
                        text: None,
                        attributes: Vec::new(),
                        residue: Vec::new(),
                    };
                    for field in reader.object(&member.value, "an item")? {
                        let value = &field.value;
                        match field.key.as_ref() {
                        "type" => item.kind = Some(reader.string(value, "an item's type")?),
                        "title" => item.title = Some(if matches!(value.kind, Kind::Array(_)) { Title::Marked(reader.text(value)?) } else { Title::Plain(reader.string(value, "a title")?) }),
                        // An explicitly empty SysML documentation comment has a text member but no paragraphs.
                        "text" if name=="sysml" && value.array().is_ok_and(<[_]>::is_empty) => item.text=Some(Vec::new()),
                        "text" => item.text = Some(reader.text(value)?),
                        "attributes" => item.attributes = reader.object(value, "attributes")?.iter().map(|attribute| Ok(Attribute { name: reader.name(attribute), value: reader.value(&attribute.value)? })).collect::<Result<_>>()?,
                        key => match reader.own(key, value)? {
                            Some(own) => if let Some(own) = own { item.residue = own; },
                            None => return reader.bad(value, "an item holds type, title, text, attributes or the format's own member"),
                        },
                    }
                    }
                    view.items.push(item);
                }
            }
            "links" => {
                for kind in reader.object(node, "links")? {
                    for source in reader.object(&kind.value, "the links of a type")? {
                        for target in reader.object(&source.value, "the links of a source")? {
                            let mut link = Link {
                                kind: reader.name(kind),
                                source: reader.name(source),
                                target: reader.name(target),
                                condition: None,
                                residue: Vec::new(),
                            };
                            for field in reader.object(&target.value, "a link")? {
                                match field.key.as_ref() {
                                    "condition" => {
                                        link.condition =
                                            Some(reader.string(&field.value, "a link condition")?)
                                    }
                                    key => {
                                        match reader.own(key, &field.value)? {
                                            Some(own) => {
                                                if let Some(own) = own {
                                                    link.residue = own;
                                                }
                                            }
                                            None => return reader.bad(
                                                &field.value,
                                                "a link holds condition or the format's own member",
                                            ),
                                        }
                                    }
                                }
                            }
                            view.links.push(link);
                        }
                    }
                }
            }
            "documents" => {
                for node in reader.array(node, "documents")? {
                    let mut document = Document::default();
                    let fields = reader.object(node, "a document")?;
                    if !fields.iter().any(|field| field.key == "outline") {
                        return reader.bad(node, "a document states its outline");
                    }
                    for field in fields {
                        let value = &field.value;
                        match field.key.as_ref() {
                        "id" => document.id = Some(reader.string(value, "a document's id")?),
                        "title" => document.title = Some(reader.string(value, "a document's title")?),
                        "type" => document.kind = Some(reader.string(value, "a document's type")?),
                        "outline" => document.outline = reader.outline(value)?,
                        key => match reader.own(key, value)? {
                            Some(own) => if let Some(own) = own { document.residue = own; },
                            None => return reader.bad(value, "a document holds id, title, type, outline or the format's own member"),
                        },
                    }
                    }
                    view.documents.push(document);
                }
            }
            key => match reader.own(key, node)? {
                Some(own) => {
                    if let Some(own) = own {
                        view.residue = own;
                    }
                }
                None => return reader.bad(
                    node,
                    "the view holds items, links, documents and the reading format's own member",
                ),
            },
        }
    }
    Ok(view)
}
