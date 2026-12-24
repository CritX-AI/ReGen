// SPDX-License-Identifier: Apache-2.0
mod links;
use super::read::ITEMS;
use crate::requirements::view::{self, Content, Item, Node, Residue, TextNode, Title, View};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn shape(what: &str) -> Error {
    shape_at(what, 0)
}
pub(super) fn shape_at(what: &str, offset: usize) -> Error {
    crate::source::unsupported("json_sysml_json_shape", what, offset)
}
fn offset_of<T>(spanned: &view::Spanned<T>) -> usize {
    spanned.span.as_ref().map_or(0, |span| span.start)
}
fn text_offset(node: &TextNode) -> usize {
    match node {
        TextNode::Run(run) => offset_of(run),
        TextNode::Element { tag, span, .. } => {
            span.as_ref().map_or_else(|| offset_of(tag), |s| s.start)
        }
    }
}
fn value_offset(value: &view::Value) -> usize {
    match value {
        view::Value::String(s)
        | view::Value::Plain(s)
        | view::Value::Integer(s)
        | view::Value::Real(s)
        | view::Value::Date(s)
        | view::Value::Enum(s) => offset_of(s),
        view::Value::Boolean(b) => offset_of(b),
        view::Value::EnumSet(items) | view::Value::List(items) => {
            items.first().map_or(0, offset_of)
        }
        view::Value::Null(span) => span.as_ref().map_or(0, |s| s.start),
        view::Value::Text(nodes) => nodes.first().map_or(0, text_offset),
    }
}
fn uuid(name: &str) -> String {
    let digest = regen_core::sha256(name.as_bytes());
    let mut bytes = digest.bytes().take(32).collect::<Vec<_>>();
    if let Some(b) = bytes.get_mut(12) {
        *b = b'8';
    }
    if let Some(b) = bytes.get_mut(16) {
        *b = match (*b as char).to_digit(16).unwrap_or(0) & 3 {
            0 => b'8',
            1 => b'9',
            2 => b'a',
            _ => b'b',
        };
    }
    let mut out = String::new();
    for (i, b) in bytes.into_iter().enumerate() {
        if matches!(i, 8 | 12 | 16 | 20) {
            out.push('-');
        }
        out.push(char::from(b));
    }
    out
}
fn reference(id: &str) -> Value {
    json!({"@id":id})
}
fn addr(parent: &str, role: &str, name: &str) -> String {
    format!("{parent}/{role}:{}:{name}", name.len())
}
type Fields = Map<String, Value>;
struct Writer<'a> {
    data: Vec<Fields>,
    by_id: BTreeMap<String, usize>,
    items: BTreeMap<&'a str, &'a Item>,
    placed: BTreeMap<&'a str, String>,
    unnamed_packages: BTreeMap<String, usize>,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    fields: u64,
}
impl Writer<'_> {
    fn package_path(&mut self, parent: &str, name: Option<&str>) -> String {
        if let Some(name) = name.filter(|s| !s.is_empty()) {
            return addr(parent, "package", name);
        }
        let ordinal = self.unnamed_packages.entry(parent.to_owned()).or_default();
        let path = addr(parent, "unnamed-package", &ordinal.to_string());
        *ordinal += 1;
        path
    }
    fn element(&mut self, class: &str, path: &str) -> Result<String> {
        crate::source::check_cancel(self.cancel)?;
        let id = uuid(path);
        if self.by_id.insert(id.clone(), self.data.len()).is_some() {
            return Err(shape("two elements have the same qualified identity"));
        }
        let mut fields = Fields::new();
        for (&key, &ty) in
            super::schema::fields(class).ok_or_else(|| shape("unknown output metaclass"))?
        {
            fields.insert(
                key.to_owned(),
                if ty == "array" {
                    Value::Array(Vec::new())
                } else {
                    Value::Null
                },
            );
        }
        self.fields += fields.len() as u64;
        if self.fields > self.limits.units {
            return Err(crate::source::exceeded(
                "units",
                "SysML JSON output members",
                self.fields,
                self.limits.units,
                regen_core::Quantity::Records,
            ));
        }
        if self.fields.saturating_mul(192) > self.limits.memory_bytes {
            return Err(crate::source::exceeded(
                "memory_bytes",
                "SysML JSON output members",
                self.fields.saturating_mul(192),
                self.limits.memory_bytes,
                regen_core::Quantity::Bytes,
            ));
        }
        fields.insert("@id".into(), id.clone().into());
        fields.insert("@type".into(), class.into());
        fields.insert("elementId".into(), id.clone().into());
        if fields.contains_key("featureTarget") {
            fields.insert("featureTarget".into(), reference(&id));
        }
        self.data.push(fields);
        Ok(id)
    }
    fn fields(&mut self, id: &str) -> Result<&mut Fields> {
        self.by_id
            .get(id)
            .and_then(|&i| self.data.get_mut(i))
            .ok_or_else(|| shape("element has no writer identity"))
    }
    fn set(&mut self, id: &str, key: &str, v: Value) -> Result<()> {
        let fields = self.fields(id)?;
        let slot = fields
            .get_mut(key)
            .ok_or_else(|| shape("member is not declared for the metaclass"))?;
        *slot = v;
        Ok(())
    }
    fn push(&mut self, id: &str, key: &str, target: &str) -> Result<()> {
        if let Some(v) = self.fields(id)?.get_mut(key).and_then(Value::as_array_mut) {
            v.push(reference(target));
        }
        Ok(())
    }
    fn names(&mut self, id: &str, short: Option<&str>, name: Option<&str>) -> Result<()> {
        for (k, v) in [
            ("declaredShortName", short),
            ("shortName", short),
            ("declaredName", name),
            ("name", name),
        ] {
            self.set(id, k, json!(v))?;
        }
        Ok(())
    }
    fn own(&mut self, class: &str, parent: &str, child: &str, path: &str) -> Result<String> {
        let m = self.element(class, &addr(path, "membership", class))?;
        for (k, v) in [
            ("owningRelatedElement", parent),
            ("membershipOwningNamespace", parent),
            ("owningType", parent),
            ("ownedMemberElement", child),
            ("memberElement", child),
            ("ownedMemberFeature", child),
            ("ownedMemberParameter", child),
            ("ownedSubjectParameter", child),
            ("ownedObjectiveRequirement", child),
            ("ownedConstraint", child),
            ("ownedRequirement", child),
            ("value", child),
            ("featureWithValue", parent),
        ] {
            if self.fields(&m)?.contains_key(k) {
                self.set(&m, k, reference(v))?;
            }
        }
        for (k, v) in [
            ("ownedRelatedElement", child),
            ("source", parent),
            ("target", child),
            ("relatedElement", parent),
            ("relatedElement", child),
        ] {
            self.push(&m, k, v)?;
        }
        for k in ["owningMembership", "owningRelationship"] {
            self.set(child, k, reference(&m))?;
        }
        self.set(child, "owner", reference(parent))?;
        self.set(child, "owningNamespace", reference(parent))?;
        for (k, v) in [
            ("ownedRelationship", m.as_str()),
            ("ownedMembership", m.as_str()),
            ("membership", m.as_str()),
            ("ownedElement", child),
            ("ownedMember", child),
            ("member", child),
        ] {
            self.push(parent, k, v)?;
        }
        Ok(m)
    }
    fn header(&mut self, id: &str, membership: &str, residue: &[view::Member]) -> Result<()> {
        for member in residue {
            match (member.name.value.as_str(), &member.value) {
                ("visibility", Residue::String(s)) => {
                    self.set(membership, "visibility", json!(s.value))?;
                }
                ("abstract", Residue::Boolean(b)) => self.set(id, "isAbstract", json!(b.value))?,
                _ => {}
            }
        }
        Ok(())
    }
    fn implied(&mut self, id: &str, path: &str) -> Result<()> {
        for (k, rel) in [
            ("result", "ReturnParameterMembership"),
            ("subjectParameter", "SubjectMembership"),
        ] {
            if self.fields(id)?.contains_key(k) {
                let p = addr(path, "implicit", k);
                let feature = self.element("ReferenceUsage", &p)?;
                self.own(rel, id, &feature, &p)?;
                self.set(id, k, reference(&feature))?;
            }
        }
        Ok(())
    }
    fn attribute(&mut self, owner: &str, path: &str, a: &view::Attribute) -> Result<()> {
        let p = addr(path, "attribute", &a.name.value);
        let id = self.element("AttributeUsage", &p)?;
        self.names(&id, None, Some(&a.name.value))?;
        self.own("FeatureMembership", owner, &id, &p)?;
        let (class, v) = match &a.value {
            view::Value::String(s) => ("LiteralString", json!(s.value)),
            view::Value::Boolean(b) => ("LiteralBoolean", json!(b.value)),
            view::Value::Integer(n) | view::Value::Real(n) => {
                let value: Value = serde_json::from_str(&n.value).map_err(|error| {
                    shape_at(
                        &format!("use JSON number notation for a numeric literal: {error}"),
                        offset_of(n),
                    )
                })?;
                (
                    if matches!(a.value, view::Value::Integer(_)) {
                        "LiteralInteger"
                    } else {
                        "LiteralRational"
                    },
                    value,
                )
            }
            _ => {
                return Err(shape_at(
                    "attribute is not a SysML literal",
                    value_offset(&a.value),
                ));
            }
        };
        let p = addr(&p, "value", class);
        let lit = self.element(class, &p)?;
        self.set(&lit, "value", v)?;
        self.own("FeatureValue", &id, &lit, &p)?;
        self.implied(&lit, &p)
    }
    fn document_body(&mut self, id: &str, path: &str, i: usize, body: &str) -> Result<()> {
        let path = addr(path, "documentation", &i.to_string());
        let d = self.element("Documentation", &path)?;
        self.set(&d, "body", json!(body))?;
        self.set(&d, "documentedElement", reference(id))?;
        self.push(&d, "annotatedElement", id)?;
        self.annotation(id, &d, &path)?;
        self.push(id, "documentation", &d)?;
        Ok(())
    }
    fn documentation(&mut self, id: &str, path: &str, text: &[TextNode]) -> Result<()> {
        if text.is_empty() {
            self.document_body(id, path, 0, "")?;
        }
        for (i, para) in text.iter().enumerate() {
            let at = text_offset(para);
            let TextNode::Element {
                tag,
                children,
                attributes,
                ..
            } = para
            else {
                return Err(shape_at("use paragraphs for documentation", at));
            };
            let [TextNode::Run(run)] = children.as_slice() else {
                return Err(shape_at("use a single text run per paragraph", at));
            };
            if tag.value != "p" || !attributes.is_empty() {
                return Err(shape_at("use plain paragraphs for documentation", at));
            }
            self.document_body(id, path, i, &run.value)?;
        }
        Ok(())
    }
    fn node(&mut self, n: &Node, parent: Option<&str>, path: &str, depth: u64) -> Result<()> {
        if depth > self.limits.depth {
            return Err(crate::source::exceeded(
                "depth",
                "SysML JSON outline depth",
                depth,
                self.limits.depth,
                regen_core::Quantity::Levels,
            ));
        }
        let (id, p, residue) = match &n.content {
            Content::Item(key) => {
                let key_at = offset_of(key);
                let item = *self
                    .items
                    .get(key.value.as_str())
                    .ok_or_else(|| shape_at("outline item is not in items", key_at))?;
                let class = item
                    .kind
                    .as_ref()
                    .and_then(|k| ITEMS.iter().find_map(|&(c, s)| (s == k.value).then_some(c)))
                    .ok_or_else(|| {
                        shape_at(
                            "supply a requirement, part or verification kind",
                            item.kind
                                .as_ref()
                                .map_or_else(|| offset_of(&item.id), offset_of),
                        )
                    })?;
                let title = match &item.title {
                    Some(Title::Plain(s)) => Some(s.value.as_str()),
                    None => None,
                    Some(Title::Marked(nodes)) => {
                        return Err(shape_at(
                            "model names must be plain strings",
                            nodes
                                .first()
                                .map_or_else(|| offset_of(&item.id), text_offset),
                        ));
                    }
                };
                let mut short = Some(item.id.value.as_str());
                if item.residue.iter().any(|m| m.name.value == "key") {
                    short = item
                        .residue
                        .iter()
                        .find_map(|m| match (&*m.name.value, &m.value) {
                            ("short_name", Residue::String(s)) => Some(s.value.as_str()),
                            _ => None,
                        });
                }
                let p = addr(path, "item", &key.value);
                let id = self.element(class, &p)?;
                self.names(&id, short, title)?;
                if self.fields(&id)?.contains_key("reqId") {
                    self.set(&id, "reqId", json!(short))?;
                }
                if self.placed.insert(&item.id.value, id.clone()).is_some() {
                    return Err(shape_at("place each item exactly once", key_at));
                }
                self.implied(&id, &p)?;
                if let Some(text) = &item.text {
                    self.documentation(&id, &p, text)?;
                }
                for a in &item.attributes {
                    self.attribute(&id, &p, a)?;
                }
                (id, p, &item.residue)
            }
            Content::Heading { text, .. } => {
                let short = n
                    .residue
                    .iter()
                    .find_map(|m| match (&*m.name.value, &m.value) {
                        ("short_name", Residue::String(s)) => Some(s.value.as_str()),
                        _ => None,
                    });
                let p = self.package_path(
                    path,
                    (!text.value.is_empty())
                        .then_some(text.value.as_str())
                        .or(short),
                );
                let id = self.element("Package", &p)?;
                self.names(&id, short, (!text.value.is_empty()).then_some(&text.value))?;
                (id, p, &n.residue)
            }
            Content::Body(nodes) => {
                return Err(shape_at(
                    "opaque text or body cannot be interpreted as a model element",
                    nodes.first().map_or(0, text_offset),
                ));
            }
            Content::Opaque(s) => {
                return Err(shape_at(
                    "opaque text or body cannot be interpreted as a model element",
                    offset_of(s),
                ));
            }
        };
        if let Some(parent) = parent {
            let m = self.own("OwningMembership", parent, &id, &p)?;
            self.header(&id, &m, residue)?;
        }
        for child in &n.outline {
            self.node(child, Some(&id), &p, depth + 1)?;
        }
        Ok(())
    }
}
pub(super) fn generate(view: &View, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
    let mut w = Writer {
        data: Vec::new(),
        by_id: BTreeMap::new(),
        items: view
            .items
            .iter()
            .map(|i| (i.id.value.as_str(), i))
            .collect(),
        placed: BTreeMap::new(),
        unnamed_packages: BTreeMap::new(),
        limits,
        cancel,
        fields: 0,
    };
    let root = if view.documents.is_empty() {
        None
    } else {
        Some(w.element("Namespace", "/file")?)
    };
    for doc in &view.documents {
        let short = doc.id.as_ref().map(|s| s.value.as_str());
        let name = doc.title.as_ref().map(|s| s.value.as_str());
        let (id, p) = if doc.residue.iter().any(|m| m.name.value == "root") {
            (root.clone(), "/file".to_owned())
        } else {
            let p = w.package_path("/file", name.or(short));
            let id = w.element("Package", &p)?;
            w.names(&id, short, name)?;
            if let Some(root) = &root {
                let m = w.own("OwningMembership", root, &id, &p)?;
                w.header(&id, &m, &doc.residue)?;
            }
            (Some(id), p)
        };
        for n in &doc.outline {
            w.node(n, id.as_deref(), &p, 1)?;
        }
    }
    let mut seen = BTreeSet::new();
    let mut connection: Option<(String, String)> = None;
    for l in &view.links {
        let a = w
            .placed
            .get(l.source.value.as_str())
            .cloned()
            .ok_or_else(|| shape_at("link source is absent", offset_of(&l.source)))?;
        let b = w
            .placed
            .get(l.target.value.as_str())
            .cloned()
            .ok_or_else(|| shape_at("link target is absent", offset_of(&l.target)))?;
        let p = addr(&a, &l.kind.value, &b);
        if !seen.insert(p.clone()) {
            return Err(shape_at("supply distinct links", offset_of(&l.kind)));
        }
        if l.kind.value == "derives" && l.residue.iter().any(|m| m.name.value == "same_connection")
        {
            let Some((target, first)) = &connection else {
                return Err(shape_at(
                    "no preceding derivation connection",
                    offset_of(&l.kind),
                ));
            };
            if target != &b {
                return Err(shape_at(
                    "a grouped derivation must keep its original end",
                    offset_of(&l.target),
                ));
            }
            w.derivation_end(
                &uuid(first),
                first,
                &a,
                "DerivedRequirementMetadata",
                "derive",
            )?;
        } else {
            w.link(&l.kind.value, &a, &b, &p, offset_of(&l.kind))?;
            connection = (l.kind.value == "derives").then_some((b, p));
        }
    }
    let budget = limits.output_bytes.min(
        limits
            .memory_bytes
            .saturating_sub(w.fields.saturating_mul(192)),
    );
    let mut output = regen_core::BoundedBytes::new(budget);
    serde_json::to_writer(&mut output, &w.data).map_err(|_serialization| {
        output.write_error(
            if budget == limits.output_bytes {
                "output_bytes"
            } else {
                "memory_bytes"
            },
            "SysML JSON output bytes",
        )
    })?;
    Ok(output.into_bytes())
}
