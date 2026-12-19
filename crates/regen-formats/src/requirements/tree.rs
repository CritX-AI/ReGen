// SPDX-License-Identifier: Apache-2.0
//! The typed-value tree of a requirements view: the one place where a view becomes addressed typed
//! values. Every format's tree comes from here, so `/items/ID/text` is the same address in ReqIF, in
//! RST and in SysML v2, and a format model is held by construction: a value whose kind the model does
//! not declare is refused (`view_kind`), never emitted under another name.
//!
//! Shape, in the order written: the format's residue member, `items`, `links`, `documents`. A member
//! the view does not hold is absent. The JSON of `json.rs` is this tree, member for member.
use super::view::{
    Content, Document, Member, Node as Outline, Residue, Spanned, Text, TextNode, Title, Value,
    View,
};
use crate::semantic::{Binder, Native, Step};
use crate::source::Inventory;
use regen_core::{
    Error, Result,
    contracts::{UnitRef, Universe},
};
use std::{collections::BTreeMap, ops::Range};

/// Where a node sits under its parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    Root,
    /// The name of a member; the member's value follows under the same key.
    Name(String),
    Member(String),
    Item(u64),
}
/// One typed value: its kind and class from the format model, its bytes where the artifact states it,
/// and the decoded text of a leaf (a string, a name, the lexeme of a number or a date, an opaque unit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub parent: Option<usize>,
    pub at: At,
    pub kind: &'static str,
    pub class: &'static str,
    pub span: Option<Range<usize>>,
    pub text: Option<String>,
    pub boolean: Option<bool>,
}
/// The typed values of one artifact in document order; a parent precedes its children.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub nodes: Vec<Node>,
}
struct Builder {
    kinds: &'static [(&'static str, &'static str)],
    prefix: &'static str,
    nodes: Vec<Node>,
    maximum: u64,
}
type Span = Option<Range<usize>>;
impl Builder {
    fn push(
        &mut self,
        parent: Option<usize>,
        at: At,
        suffix: &str,
        span: Span,
        text: Option<String>,
        boolean: Option<bool>,
    ) -> Result<usize> {
        let Some((kind, class)) = self.kinds.iter().find(|(kind, _)| {
            kind.strip_prefix(self.prefix)
                .and_then(|rest| rest.strip_prefix('/'))
                == Some(suffix)
        }) else {
            return Err(Error::invalid(
                "view_kind",
                format!(
                    "the view holds a {suffix} value; the {} model declares no such kind",
                    self.prefix
                ),
            )
            .at(span.map_or(0, |span| span.start)));
        };
        if self.nodes.len() as u64 >= self.maximum {
            return Err(crate::source::exceeded(
                "units",
                "requirements typed-value population",
                self.nodes.len() as u64 + 1,
                self.maximum,
                regen_core::Quantity::Records,
            ));
        }
        self.nodes
            .try_reserve(1)
            .map_err(|_| Error::limit("requirements typed-value allocation"))?;
        self.nodes.push(Node {
            parent,
            at,
            kind,
            class,
            span,
            text,
            boolean,
        });
        Ok(self.nodes.len() - 1)
    }
    fn leaf(
        &mut self,
        parent: usize,
        at: At,
        suffix: &str,
        value: &Spanned<String>,
    ) -> Result<usize> {
        self.push(
            Some(parent),
            at,
            suffix,
            value.span.clone(),
            Some(value.value.clone()),
            None,
        )
    }
    /// A member with a fixed name: the name, then its value's place.
    fn member(&mut self, parent: usize, key: &str) -> Result<At> {
        self.push(
            Some(parent),
            At::Name(key.to_owned()),
            "member",
            None,
            Some(key.to_owned()),
            None,
        )?;
        Ok(At::Member(key.to_owned()))
    }
    /// A member whose name the artifact states.
    fn named(&mut self, parent: usize, suffix: &str, name: &Spanned<String>) -> Result<At> {
        self.push(
            Some(parent),
            At::Name(name.value.clone()),
            suffix,
            name.span.clone(),
            Some(name.value.clone()),
            None,
        )?;
        Ok(At::Member(name.value.clone()))
    }
    fn residue(&mut self, parent: usize, members: &[Member]) -> Result<()> {
        if members.is_empty() {
            return Ok(());
        }
        let at = self.member(parent, self.prefix)?;
        self.meta_map(parent, at, members, None, 0)
    }
    fn meta_map(
        &mut self,
        parent: usize,
        at: At,
        members: &[Member],
        span: Span,
        depth: u64,
    ) -> Result<()> {
        let map = self.push(Some(parent), at, "meta", span, None, None)?;
        for member in members {
            let at = self.named(map, "meta-key", &member.name)?;
            self.meta(map, at, &member.value, depth + 1)?;
        }
        Ok(())
    }
    fn meta(&mut self, parent: usize, at: At, value: &Residue, depth: u64) -> Result<()> {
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
            Residue::Map(members) => self.meta_map(parent, at, members, None, depth)?,
            Residue::List(values) => {
                let list = self.push(Some(parent), at, "meta-list", None, None, None)?;
                for (ordinal, value) in values.iter().enumerate() {
                    self.meta(list, At::Item(ordinal as u64), value, depth + 1)?;
                }
            }
            Residue::String(value) => {
                self.leaf(parent, at, "meta-string", value)?;
            }
            Residue::Identifier(value) => {
                self.leaf(parent, at, "id", value)?;
            }
            Residue::Time(value) => {
                self.leaf(parent, at, "time", value)?;
            }
            Residue::Number(value) => {
                self.leaf(parent, at, "meta-number", value)?;
            }
            Residue::Boolean(value) => {
                self.push(
                    Some(parent),
                    at,
                    "meta-boolean",
                    value.span.clone(),
                    None,
                    Some(value.value),
                )?;
            }
            Residue::Null(span) => {
                self.push(
                    Some(parent),
                    at,
                    "meta-null",
                    span.clone(),
                    Some("null".to_owned()),
                    None,
                )?;
            }
            Residue::Opaque(value) => {
                self.opaque(parent, at, value)?;
            }
        }
        Ok(())
    }
    fn opaque(&mut self, parent: usize, at: At, value: &Spanned<String>) -> Result<usize> {
        self.leaf(parent, at, "opaque", value)
    }
    fn text(
        &mut self,
        parent: usize,
        at: At,
        nodes: &Text,
        suffix: &str,
        span: Span,
        depth: u64,
    ) -> Result<()> {
        if depth > 64 {
            return Err(crate::source::exceeded(
                "depth",
                "requirements text depth",
                depth,
                64,
                regen_core::Quantity::Levels,
            ));
        }
        let list = self.push(Some(parent), at, suffix, span, None, None)?;
        for (ordinal, node) in nodes.iter().enumerate() {
            let at = At::Item(ordinal as u64);
            match node {
                TextNode::Run(run) => {
                    self.leaf(list, at, "text-run", run)?;
                }
                TextNode::Element {
                    tag,
                    attributes,
                    children,
                    span,
                } => {
                    let map = self.push(Some(list), at, "text-node", span.clone(), None, None)?;
                    let at = self.member(map, "e")?;
                    self.leaf(map, at, "text-tag", tag)?;
                    for (name, value) in attributes {
                        let at = self.named(map, "text-attr-name", name)?;
                        // A unit carried verbatim inside a text (`{e, name, raw}`: an uninterpreted directive or role)
                        // states its source in `raw`: that is an opaque unit where the format's model has the kind.
                        let opaque = name.value == "raw"
                            && self
                                .kinds
                                .iter()
                                .any(|(kind, _)| kind.strip_prefix(self.prefix) == Some("/opaque"));
                        self.leaf(map, at, if opaque { "opaque" } else { "text-attr" }, value)?;
                    }
                    if !children.is_empty() {
                        let at = self.member(map, "c")?;
                        self.text(map, at, children, "text-children", None, depth + 1)?;
                    }
                }
            }
        }
        Ok(())
    }
    fn value(&mut self, parent: usize, at: At, value: &Value) -> Result<()> {
        let list = |builder: &mut Self,
                    at: At,
                    suffix: &str,
                    member: &str,
                    values: &[Spanned<String>]|
         -> Result<()> {
            let list = builder.push(Some(parent), at, suffix, None, None, None)?;
            for (ordinal, value) in values.iter().enumerate() {
                builder.leaf(list, At::Item(ordinal as u64), member, value)?;
            }
            Ok(())
        };
        match value {
            Value::String(value) => {
                self.leaf(parent, at, "string", value)?;
            }
            Value::Plain(value) => {
                self.leaf(parent, at, "plain", value)?;
            }
            Value::Integer(value) => {
                self.leaf(parent, at, "integer", value)?;
            }
            Value::Real(value) => {
                self.leaf(parent, at, "real", value)?;
            }
            Value::Boolean(value) => {
                self.push(
                    Some(parent),
                    at,
                    "boolean",
                    value.span.clone(),
                    None,
                    Some(value.value),
                )?;
            }
            Value::Date(value) => {
                self.leaf(parent, at, "date", value)?;
            }
            Value::Enum(value) => {
                self.leaf(parent, at, "enum", value)?;
            }
            Value::EnumSet(values) => list(self, at, "enum-set", "enum", values)?,
            Value::List(values) => list(self, at, "list", "string", values)?,
            Value::Null(span) => {
                self.push(
                    Some(parent),
                    at,
                    "null",
                    span.clone(),
                    Some("null".to_owned()),
                    None,
                )?;
            }
            Value::Text(text) => self.text(parent, at, text, "text", None, 0)?,
        }
        Ok(())
    }
    fn outline(&mut self, parent: usize, at: At, nodes: &[Outline], depth: u64) -> Result<()> {
        if depth > 64 {
            return Err(crate::source::exceeded(
                "depth",
                "requirements outline depth",
                depth,
                64,
                regen_core::Quantity::Levels,
            ));
        }
        let list = self.push(Some(parent), at, "outline", None, None, None)?;
        for (ordinal, node) in nodes.iter().enumerate() {
            let map = self.push(
                Some(list),
                At::Item(ordinal as u64),
                "node",
                None,
                None,
                None,
            )?;
            match &node.content {
                Content::Item(id) => {
                    let at = self.member(map, "item")?;
                    self.leaf(map, at, "node-item", id)?;
                }
                Content::Heading { text, label } => {
                    let at = self.member(map, "heading")?;
                    self.leaf(map, at, "node-heading", text)?;
                    if let Some(label) = label {
                        let at = self.member(map, "label")?;
                        self.leaf(map, at, "node-label", label)?;
                    }
                }
                Content::Body(text) => {
                    let at = self.member(map, "body")?;
                    self.text(map, at, text, "text", None, 0)?;
                }
                Content::Opaque(unit) => {
                    let at = self.member(map, "opaque")?;
                    self.opaque(map, at, unit)?;
                }
            }
            if !node.outline.is_empty() {
                let at = self.member(map, "outline")?;
                self.outline(map, at, &node.outline, depth + 1)?;
            }
            self.residue(map, &node.residue)?;
        }
        Ok(())
    }
    fn document(&mut self, list: usize, ordinal: usize, document: &Document) -> Result<()> {
        let map = self.push(
            Some(list),
            At::Item(ordinal as u64),
            "doc",
            None,
            None,
            None,
        )?;
        for (key, suffix, value) in [
            ("id", "doc-id", &document.id),
            ("title", "title", &document.title),
        ] {
            if let Some(value) = value {
                let at = self.member(map, key)?;
                self.leaf(map, at, suffix, value)?;
            }
        }
        // A document always states its outline, as the view's schema requires.
        let at = self.member(map, "outline")?;
        self.outline(map, at, &document.outline, 0)?;
        if let Some(kind) = &document.kind {
            let at = self.member(map, "type")?;
            self.leaf(map, at, "type-ref", kind)?;
        }
        self.residue(map, &document.residue)
    }
}
impl Tree {
    /// The tree of a view under one format model. `kinds` is the model ([`super::kinds`]); the residue
    /// member is named after the kinds' prefix (`reqif`, `rst`, `needs`, `sysml`).
    pub fn of(
        view: &View,
        kinds: &'static [(&'static str, &'static str)],
        maximum: u64,
    ) -> Result<Self> {
        let prefix = kinds
            .iter()
            .find_map(|(kind, _)| kind.split_once('/'))
            .map(|(prefix, _)| prefix)
            .ok_or_else(|| {
                Error::invalid("view_kind", "a format model names its kinds with a prefix")
            })?;
        let mut builder = Builder {
            kinds,
            prefix,
            nodes: Vec::new(),
            maximum,
        };
        let root = builder.push(None, At::Root, "root", None, None, None)?;
        builder.residue(root, &view.residue)?;
        if !view.items.is_empty() {
            let at = builder.member(root, "items")?;
            let items = builder.push(Some(root), at, "items", None, None, None)?;
            let mut seen = BTreeMap::new();
            for item in &view.items {
                if seen.insert(item.id.value.as_str(), ()).is_some() {
                    return Err(Error::invalid(
                        "view_item_duplicate",
                        format!("two items have the key {}", item.id.value),
                    )
                    .at(item.id.span.as_ref().map_or(0, |span| span.start)));
                }
                let at = builder.named(items, "item-id", &item.id)?;
                let map = builder.push(Some(items), at, "item", None, None, None)?;
                if let Some(kind) = &item.kind {
                    let at = builder.member(map, "type")?;
                    builder.leaf(map, at, "type-ref", kind)?;
                }
                match &item.title {
                    Some(Title::Plain(title)) => {
                        let at = builder.member(map, "title")?;
                        builder.leaf(map, at, "title", title)?;
                    }
                    Some(Title::Marked(title)) => {
                        let at = builder.member(map, "title")?;
                        builder.text(map, at, title, "text", None, 0)?;
                    }
                    None => (),
                }
                if let Some(text) = &item.text {
                    let at = builder.member(map, "text")?;
                    builder.text(map, at, text, "text", None, 0)?;
                }
                if !item.attributes.is_empty() {
                    let at = builder.member(map, "attributes")?;
                    let attributes = builder.push(Some(map), at, "attributes", None, None, None)?;
                    for attribute in &item.attributes {
                        let at = builder.named(attributes, "attribute-name", &attribute.name)?;
                        builder.value(attributes, at, &attribute.value)?;
                    }
                }
                builder.residue(map, &item.residue)?;
            }
        }
        if !view.links.is_empty() {
            let at = builder.member(root, "links")?;
            let links = builder.push(Some(root), at, "link-map", None, None, None)?;
            // Links group by type, then source, in the order each first occurs.
            let (mut types, mut sources, mut targets) =
                (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
            for link in &view.links {
                let (kind, source, target) = (
                    link.kind.value.as_str(),
                    link.source.value.as_str(),
                    link.target.value.as_str(),
                );
                let by_type = match types.get(kind) {
                    Some(at) => *at,
                    None => {
                        let at = builder.named(links, "link-type", &link.kind)?;
                        let map = builder.push(Some(links), at, "link-map", None, None, None)?;
                        types.insert(kind, map);
                        map
                    }
                };
                let by_source = match sources.get(&(kind, source)) {
                    Some(at) => *at,
                    None => {
                        let at = builder.named(by_type, "link-source", &link.source)?;
                        let map = builder.push(Some(by_type), at, "link-map", None, None, None)?;
                        sources.insert((kind, source), map);
                        map
                    }
                };
                if targets.insert((kind, source, target), ()).is_some() {
                    return Err(Error::invalid(
                        "view_link_duplicate",
                        format!("two links read {source} {kind} {target}"),
                    )
                    .at(link.target.span.as_ref().map_or(0, |span| span.start)));
                }
                let at = builder.named(by_source, "link-target", &link.target)?;
                let map = builder.push(Some(by_source), at, "link", None, None, None)?;
                if let Some(condition) = &link.condition {
                    let at = builder.member(map, "condition")?;
                    builder.leaf(map, at, "link-condition", condition)?;
                }
                builder.residue(map, &link.residue)?;
            }
        }
        if !view.documents.is_empty() {
            let at = builder.member(root, "documents")?;
            let documents = builder.push(Some(root), at, "documents", None, None, None)?;
            for (ordinal, document) in view.documents.iter().enumerate() {
                builder.document(documents, ordinal, document)?;
            }
        }
        Ok(Self {
            nodes: builder.nodes,
        })
    }
    /// The JSON pointer of a node, as measurement addresses it.
    pub fn address(&self, node: usize) -> String {
        let mut parts = Vec::new();
        let mut at = Some(node);
        while let Some(index) = at {
            match &self.nodes[index].at {
                At::Root => (),
                At::Name(key) | At::Member(key) => {
                    parts.push(key.replace('~', "~0").replace('/', "~1"))
                }
                At::Item(ordinal) => parts.push(ordinal.to_string()),
            }
            at = self.nodes[index].parent;
        }
        parts.iter().rev().fold(String::new(), |mut address, part| {
            address.push('/');
            address.push_str(part);
            address
        })
    }
    /// Emit every typed value as a unit and bind it under `document`.
    pub(crate) fn inventory<'d, F: FnMut(&UnitRef<'_>) -> Result<()>, B: Binder<'d>>(
        &'d self,
        inventory: &mut Inventory<'_, F>,
        bindings: &mut B,
        document: Option<usize>,
    ) -> Result<()> {
        let mut bound: Vec<usize> = Vec::new();
        bound
            .try_reserve_exact(self.nodes.len())
            .map_err(|_| Error::limit("requirements binding allocation"))?;
        for node in &self.nodes {
            let parent = node.parent.map(|parent| bound[parent]).or(document);
            let step = match &node.at {
                At::Root => Step::ValueRoot,
                At::Name(key) => Step::Key(key),
                At::Member(key) => Step::Value(key),
                At::Item(ordinal) => Step::Ordinal(*ordinal),
            };
            let (prefix, suffix) = node.kind.split_once('/').unwrap_or(("", node.kind));
            let mut current = 0;
            inventory.emit_bound(
                Universe::TypedValues,
                node.span.clone(),
                &[prefix, suffix],
                |unit| {
                    current = bindings.bind(unit, Native::Tree(node), parent, step)?;
                    Ok(())
                },
            )?;
            bound.push(current);
        }
        Ok(())
    }
}
