// SPDX-License-Identifier: Apache-2.0
mod links;
use super::graph::{Graph, member, string};
use crate::{
    json::{self, Kind},
    requirements::view::{
        Attribute, Content, Document, Footprint, Item, Link, Member, Node, Residue, Spanned,
        TextNode, Title, Value, View,
    },
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const ITEMS: [(&str, &str); 6] = [
    ("RequirementDefinition", "requirement def"),
    ("RequirementUsage", "requirement"),
    ("PartUsage", "part"),
    ("PartDefinition", "part def"),
    ("VerificationCaseDefinition", "verification def"),
    ("VerificationCaseUsage", "verification"),
];
fn kind(class: &str) -> Option<&'static str> {
    ITEMS
        .iter()
        .find_map(|&(api, kind)| (api == class).then_some(kind))
}
pub(super) fn meta(name: &str, value: Residue) -> Member {
    Member {
        name: Spanned::derived(name.to_owned()),
        value,
    }
}
fn text(node: &json::Node<'_>) -> Result<Spanned<String>> {
    Ok(Spanned::new(node.string()?.to_owned(), node.span.clone()))
}
fn name(node: &json::Node<'_>, key: &str) -> Result<Option<Spanned<String>>> {
    string(node, key)?.map(text).transpose()
}
fn literal(node: &json::Node<'_>) -> Result<Value> {
    let v = node
        .get("value")
        .ok_or_else(|| member(node, "supply a literal value"))?;
    match (node.field("@type")?.string()?, &v.kind) {
        ("LiteralString", Kind::String(_)) => Ok(Value::String(text(v)?)),
        ("LiteralBoolean", Kind::Bool(b)) => Ok(Value::Boolean(Spanned::new(*b, v.span.clone()))),
        ("LiteralInteger", Kind::Number(n)) if !n.contains(['.', 'e', 'E']) => Ok(Value::Integer(
            Spanned::new((*n).to_owned(), v.span.clone()),
        )),
        ("LiteralRational", Kind::Number(n)) => {
            Ok(Value::Real(Spanned::new((*n).to_owned(), v.span.clone())))
        }
        _ => Err(member(v, "supply a literal of the declared metaclass")),
    }
}
fn opaque(at: &json::Node<'_>, reason: &str) -> Error {
    Error::invalid("sysml_json_opaque_requirement", reason).at(at.span.start)
}
pub(super) fn flag(n: &json::Node<'_>, key: &str) -> Result<bool> {
    match n.get(key) {
        None
        | Some(json::Node {
            kind: Kind::Null, ..
        }) => Ok(false),
        Some(json::Node {
            kind: Kind::Bool(b),
            ..
        }) => Ok(*b),
        Some(v) => Err(member(v, &format!("supply a Boolean for {key}"))),
    }
}
fn attached(graph: &Graph<'_>, i: usize) -> Result<Option<usize>> {
    let Some(p) = enclosing(graph, i)? else {
        return Ok(None);
    };
    if kind(graph.class(p)?).is_none() {
        return Ok(None);
    }
    let owning = graph.owner(i);
    if owning.and_then(|r| graph.owner(r)) != Some(p)
        || !owning.is_some_and(|r| {
            matches!(
                graph.class(r),
                Ok("OwningMembership" | "FeatureMembership" | "Annotation")
            )
        })
    {
        return Ok(None);
    }
    Ok(Some(p))
}
fn enclosing(graph: &Graph<'_>, mut i: usize) -> Result<Option<usize>> {
    while let Some(p) = graph.owner(i) {
        let class = graph.class(p)?;
        if matches!(class, "Package" | "LibraryPackage") || kind(class).is_some() {
            return Ok(Some(p));
        }
        i = p;
    }
    Ok(None)
}
fn qualified(graph: &Graph<'_>, mut i: usize, limits: &Limits) -> Result<String> {
    let mut names = Vec::new();
    let mut len = 0u64;
    loop {
        let n = graph.node(i)?;
        if let Some(part) = string(n, "declaredName")?.or(string(n, "declaredShortName")?) {
            let name = crate::sysml::escaped(part.string()?)
                .ok_or_else(|| member(part, "use a name that can be spelled in SysML notation"))?;
            len = len.saturating_add(name.len() as u64 + 2);
            names.push(name);
        }
        if len > limits.output_bytes {
            return Err(crate::source::exceeded(
                "output_bytes",
                "qualified name",
                len,
                limits.output_bytes,
                regen_core::Quantity::Bytes,
            ));
        }
        if let Some(p) = enclosing(graph, i)? {
            i = p;
        } else {
            break;
        }
    }
    names.reverse();
    Ok(names.join("::"))
}
fn header(graph: &Graph<'_>, i: usize, residue: &mut Vec<Member>) -> Result<()> {
    let n = graph.node(i)?;
    if let Some(m) = graph.owning_end(n, "owningMembership")?
        && let Some(s) = name(graph.node(m)?, "visibility")?
    {
        if !matches!(s.value.as_str(), "public" | "private" | "protected") {
            return Err(member(
                graph.node(m)?.field("visibility")?,
                "use a membership visibility of public, private or protected",
            ));
        }
        residue.push(meta("visibility", Residue::String(s)));
    }
    if let Some(value) = n.get("isAbstract")
        && flag(n, "isAbstract")?
    {
        residue.push(meta(
            "abstract",
            Residue::Boolean(Spanned::new(true, value.span.clone())),
        ));
    }
    Ok(())
}
fn general_name(graph: &Graph<'_>, item: usize, general: usize) -> Result<Option<String>> {
    if graph.library_reference(general)? {
        let Some(name) = string(graph.node(general)?, "qualifiedName")? else {
            return Ok(None);
        };
        let path = name.string()?;
        // A sparse library target has no local parents. Use only a complete basic-name path.
        if path
            .split("::")
            .all(|s| !s.is_empty() && crate::sysml::escaped(s).as_deref() == Some(s))
        {
            return Ok(Some(path.to_owned()));
        }
        return Ok(None);
    }
    let mut parts = Vec::new();
    let mut at = general;
    loop {
        let node = graph.node(at)?;
        let Some(part) = string(node, "declaredName")?.or(string(node, "declaredShortName")?)
        else {
            return Ok(None);
        };
        let Some(part) = crate::sysml::escaped(part.string()?) else {
            return Ok(None);
        };
        parts.push(part);
        let Some(parent) = enclosing(graph, at)? else {
            break;
        };
        let mut scope = enclosing(graph, item)?;
        while let Some(p) = scope {
            if p == parent {
                break;
            }
            scope = enclosing(graph, p)?;
        }
        if scope.is_some() {
            break;
        }
        at = parent;
    }
    parts.reverse();
    Ok(Some(parts.join("::")))
}
fn bound<'a>(graph: &Graph<'a>, i: usize) -> Result<Option<&'a str>> {
    match graph.class(i)? {
        "LiteralInteger" => match &graph.node(i)?.field("value")?.kind {
            Kind::Number(n) if n.bytes().all(|b| b.is_ascii_digit()) => Ok(Some(n)),
            _ => Ok(None),
        },
        "LiteralInfinity" => Ok(Some("*")),
        _ => Ok(None),
    }
}
fn specialization(
    graph: &Graph<'_>,
    i: usize,
    charge: &mut impl FnMut(u64) -> Result<()>,
) -> Result<Option<Member>> {
    let n = graph.node(i)?;
    let mut groups: Vec<(&str, Vec<String>)> = Vec::new();
    for key in ["ownedFeatureChaining", "ownedTypeFeaturing"] {
        if n.get(key)
            .map(json::Node::array)
            .transpose()?
            .is_some_and(|a| !a.is_empty())
        {
            return Ok(None);
        }
    }
    if n.get("featureValue").and_then(|v| v.get("@id")).is_some() || flag(n, "isOrdered")? {
        return Ok(None);
    }
    for reference in n
        .get("ownedSpecialization")
        .map(json::Node::array)
        .transpose()?
        .unwrap_or_default()
    {
        let Some(r) = graph.local(reference) else {
            return Ok(None);
        };
        let relation = graph.node(r)?;
        let op = match graph.class(r)? {
            "FeatureTyping" => ":",
            "Subclassification" | "Subsetting" => ":>",
            "Redefinition" => ":>>",
            _ => return Ok(None),
        };
        if flag(relation, "isImplied")? {
            continue;
        }
        let Some(general) = relation.get("general").and_then(|v| graph.local(v)) else {
            return Ok(None);
        };
        let Some(key) = general_name(graph, i, general)? else {
            return Ok(None);
        };
        charge(key.len() as u64 + 4)?;
        if let Some((_, names)) = groups.iter_mut().find(|(kind, _)| *kind == op) {
            names.push(key);
        } else {
            groups.push((op, vec![key]));
        }
    }
    let mut tail = groups
        .into_iter()
        .map(|(op, names)| format!("{op} {}", names.join(", ")))
        .collect::<Vec<_>>()
        .join(" ");
    if let Some(reference) = n
        .get("multiplicity")
        .filter(|v| !matches!(v.kind, Kind::Null))
    {
        let Some(m) = graph.local(reference) else {
            return Ok(None);
        };
        if graph.class(m)? == "MultiplicityRange" {
            let range = graph.node(m)?;
            let Some(upper) = graph.one(range, "upperBound")? else {
                return Ok(None);
            };
            let Some(high) = bound(graph, upper)? else {
                return Ok(None);
            };
            if !tail.is_empty() {
                tail.push(' ');
            }
            tail.push('[');
            if let Some(lower) = graph.one(range, "lowerBound")? {
                let Some(low) = bound(graph, lower)? else {
                    return Ok(None);
                };
                tail.push_str(low);
                tail.push_str(" .. ");
            }
            if high == "*" && tail.ends_with('[') {
                tail.push(' ');
            }
            tail.push_str(high);
            tail.push(']');
        } else if graph.class(m)? != "Multiplicity" {
            return Ok(None);
        }
    }
    Ok((!tail.is_empty()).then(|| {
        meta(
            "specialization",
            Residue::String(Spanned::new(tail, n.span.clone())),
        )
    }))
}

fn paragraphs(
    v: &json::Node<'_>,
    body: &mut Vec<TextNode>,
    charge: &mut impl FnMut(u64) -> Result<()>,
) -> Result<()> {
    let mut run = String::new();
    for line in v
        .string()?
        .lines()
        .flat_map(|line| line.split('\r'))
        .chain(std::iter::once(""))
    {
        let line = line.trim_matches([' ', '\t', '\x0c']);
        if line.is_empty() {
            if !run.is_empty() {
                charge(256)?;
                body.push(TextNode::Element {
                    tag: Spanned::derived("p".into()),
                    attributes: Vec::new(),
                    children: vec![TextNode::Run(Spanned::new(
                        std::mem::take(&mut run),
                        v.span.clone(),
                    ))],
                    span: Some(v.span.clone()),
                });
            }
        } else {
            if !run.is_empty() {
                run.push(' ');
            }
            run.push_str(line);
        }
    }
    Ok(())
}

fn attribute_literal(graph: &Graph<'_>, i: usize) -> Result<Option<Value>> {
    let n = graph.node(i)?;
    match graph.class(i)? {
        "LiteralString" | "LiteralInteger" | "LiteralRational" | "LiteralBoolean" => {
            return literal(n).map(Some);
        }
        "OperatorExpression"
            if string(n, "operator")?.map(json::Node::string).transpose()? == Some("-") =>
        {
            if let [(arg, _)] = graph.many(n, "argument")?.as_slice()
                && matches!(graph.class(*arg)?, "LiteralInteger" | "LiteralRational")
            {
                let mut value = literal(graph.node(*arg)?)?;
                if let Value::Integer(s) | Value::Real(s) = &mut value {
                    if s.value.starts_with('-') {
                        s.value.remove(0);
                    } else {
                        s.value.insert(0, '-');
                    }
                    s.span = Some(n.span.clone());
                }
                return Ok(Some(value));
            }
        }
        _ => {}
    }
    Ok(None)
}

fn outline(
    graph: &Graph<'_>,
    children: &BTreeMap<Option<usize>, Vec<usize>>,
    items: &BTreeMap<usize, Spanned<String>>,
    i: usize,
    charge: &mut impl FnMut(u64) -> Result<()>,
) -> Result<Node> {
    let n = graph.node(i)?;
    let names = ["declaredName", "declaredShortName"]
        .into_iter()
        .filter_map(|field| n.get(field))
        .map(|field| field.span.len())
        .sum::<usize>();
    charge((4 * size_of::<Node>() + names + items.get(&i).map_or(0, |id| id.value.len())) as u64)?;
    let mut residue = Vec::new();
    let content = if let Some(id) = items.get(&i) {
        Content::Item(id.clone())
    } else {
        if let Some(s) = name(n, "declaredShortName")? {
            residue.push(meta("short_name", Residue::String(s)));
        }
        header(graph, i, &mut residue)?;
        Content::Heading {
            text: name(n, "declaredName")?.unwrap_or_else(|| Spanned::derived(String::new())),
            label: None,
        }
    };
    Ok(Node {
        content,
        outline: children
            .get(&Some(i))
            .into_iter()
            .flatten()
            .map(|&j| outline(graph, children, items, j, charge))
            .collect::<Result<_>>()?,
        residue,
    })
}

struct Index {
    ids: BTreeMap<usize, Spanned<String>>,
    children: BTreeMap<Option<usize>, Vec<usize>>,
    literal_values: BTreeMap<usize, usize>,
    attributes: BTreeMap<usize, Vec<usize>>,
    documentation: BTreeMap<usize, Vec<usize>>,
}
fn implicit_requirement(graph: &Graph<'_>, i: usize) -> bool {
    graph.owner(i).is_some_and(|owner| {
        matches!(
            graph.class(owner),
            Ok("RequirementVerificationMembership" | "ObjectiveMembership")
        )
    })
}
fn index(
    graph: &Graph<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    charge: &mut impl FnMut(u64) -> Result<()>,
) -> Result<Index> {
    let mut children: BTreeMap<Option<usize>, Vec<usize>> = BTreeMap::new();
    let mut ids = BTreeMap::new();
    let mut keys = BTreeSet::new();
    let mut literal_values = BTreeMap::new();
    let mut attributes: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut documentation: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &i in &graph.order {
        let n = graph.node(i)?;
        crate::source::check_cancel(cancel)?;
        let class = graph.class(i)?;
        if graph.library_reference(i)? || implicit_requirement(graph, i) {
            continue;
        }
        let package = class == "Package"
            || (class == "LibraryPackage"
                && flag(n, "isLibraryElement")?
                && (graph.owner(i).is_some() || n.get("ownedRelationship").is_some()));
        if package {
            children.entry(enclosing(graph, i)?).or_default().push(i);
        }
        if kind(class).is_some() {
            let short = name(n, "declaredShortName")?;
            if string(n, "declaredName")?.is_none() && short.is_none() {
                continue;
            }
            let req = name(n, "reqId")?;
            let id = match short.or(req) {
                Some(s) => s,
                None => match name(n, "qualifiedName")? {
                    Some(q) => q,
                    None => Spanned::new(qualified(graph, i, limits)?, n.span.clone()),
                },
            };
            charge((id.value.len() as u64).saturating_mul(5))?;
            if !keys.insert(id.value.clone()) {
                return Err(member(
                    n,
                    "two items have the same key; use distinct identifiers in the model or export their packages separately",
                ));
            }
            ids.insert(i, id);
            children.entry(enclosing(graph, i)?).or_default().push(i);
        }
        match class {
            "AttributeUsage" => {
                if let Some(owner) = attached(graph, i)? {
                    attributes.entry(owner).or_default().push(i);
                }
            }
            "FeatureValue" => {
                if let Some(a) = n.get("featureWithValue").and_then(|r| graph.local(r))
                    && graph.class(a)? == "AttributeUsage"
                    && attached(graph, a)?.is_some()
                    && literal_values.insert(a, i).is_some()
                {
                    return Err(member(n, "supply one literal per attribute"));
                }
            }
            "Documentation" => {
                let container = attached(graph, i)?;
                if let Some(owner) = container {
                    if graph
                        .one(n, "documentedElement")?
                        .is_some_and(|p| p != owner)
                    {
                        return Err(member(
                            n,
                            "documentedElement disagrees with its owning item",
                        ));
                    }
                    documentation.entry(owner).or_default().push(i);
                } else if enclosing(graph, i)?.is_none()
                    && let Some(target) = n.get("documentedElement").and_then(|r| graph.local(r))
                {
                    documentation.entry(target).or_default().push(i);
                }
            }
            _ => {}
        }
    }
    Ok(Index {
        ids,
        children,
        literal_values,
        attributes,
        documentation,
    })
}
fn items(
    graph: &Graph<'_>,
    index: &mut Index,
    cancel: &dyn Cancellation,
    charge: &mut impl FnMut(u64) -> Result<()>,
) -> Result<Vec<Item>> {
    charge((index.ids.len() * size_of::<Item>()) as u64)?;
    let mut items = Vec::with_capacity(index.ids.len());
    for &i in &graph.order {
        let Some(id) = index.ids.get(&i) else {
            continue;
        };
        crate::source::check_cancel(cancel)?;
        let n = graph.node(i)?;
        let class = graph.class(i)?;
        let mut residue = Vec::new();
        let short = name(n, "declaredShortName")?;
        if short.as_ref().is_none_or(|s| s.value != id.value)
            && name(n, "reqId")?.is_none_or(|s| s.value != id.value)
        {
            residue.push(meta(
                "key",
                Residue::String(Spanned::derived("qualified-name".into())),
            ));
            if let Some(s) = short {
                residue.push(meta("short_name", Residue::String(s)));
            }
        }
        header(graph, i, &mut residue)?;
        residue.extend(specialization(graph, i, charge)?);
        let mut body = Vec::new();
        let docs = graph.many(n, "documentation")?;
        let documents: Vec<usize> = if docs.is_empty() {
            index.documentation.remove(&i).unwrap_or_default()
        } else {
            docs.into_iter().map(|(j, _)| j).collect()
        };
        let mut has_documentation = false;
        for j in documents {
            let d = graph.node(j)?;
            if graph.class(j)? != "Documentation" {
                return Err(member(d, "documentation must reference Documentation"));
            }
            if graph.owner(j).is_some() && attached(graph, j)? != Some(i) {
                continue;
            }
            has_documentation = true;
            let v = d
                .get("body")
                .ok_or_else(|| member(d, "supply Documentation.body"))?;
            charge(v.span.len() as u64)?;
            paragraphs(v, &mut body, charge)?;
        }
        let mut attrs = Vec::new();
        let mut names = BTreeSet::new();
        for a in index.attributes.remove(&i).unwrap_or_default() {
            let Some(&assignment) = index.literal_values.get(&a) else {
                continue;
            };
            let a = graph.node(a)?;
            let Some(title) = name(a, "declaredName")? else {
                continue;
            };
            if graph
                .many(a, "ownedSpecialization")?
                .iter()
                .any(|(r, _)| matches!(graph.class(*r), Ok("Redefinition")))
            {
                continue;
            }
            let assignment = graph.node(assignment)?;
            let Some(v) = graph.one(assignment, "value")? else {
                continue;
            };
            charge(graph.node(v)?.span.len() as u64 + 128)?;
            let Some(value) = attribute_literal(graph, v)? else {
                continue;
            };
            if flag(assignment, "isDefault")? || flag(assignment, "isInitial")? {
                continue;
            }
            if !names.insert(title.value.clone()) {
                return Err(member(a, "supply distinct attribute names"));
            }
            attrs.push(Attribute { name: title, value });
        }
        let item = Item {
            id: id.clone(),
            kind: Some(Spanned::new(
                kind(class).unwrap_or_default().into(),
                n.field("@type")?.span.clone(),
            )),
            title: name(n, "declaredName")?.map(Title::Plain),
            text: has_documentation.then_some(body),
            attributes: attrs,
            residue,
        };
        charge(item.footprint() as u64)?;
        items.push(item);
    }
    Ok(items)
}

/// What the projection's graph keeps an element (`graph::Graph`): its node, identifier entry, parent and order.
const GRAPH_BYTES: u64 = 128;
pub(super) fn view(
    capture: bool,
    doc: &json::Document<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    let mut budget = crate::source::Budget::new(limits, cancel, doc.storage_bytes())?;
    let mut charge = |n: u64| {
        budget.charge_named(
            usize::try_from(n).unwrap_or(usize::MAX),
            "SysML JSON projection storage",
        )
    };
    // The graph keeps a reference, an identifier entry, a parent and a place an element; the view is charged as each
    // part of it is projected.
    charge((doc.root().array().map_or(0, <[_]>::len) as u64).saturating_mul(GRAPH_BYTES))?;
    let graph = Graph::read(doc.root(), limits, cancel)?;
    let mut view = View::default();
    let mut index = index(&graph, limits, cancel, &mut charge)?;
    view.items = items(&graph, &mut index, cancel, &mut charge)?;
    let Index { children, ids, .. } = index;
    let mut loose = Vec::new();
    let flush = |loose: &mut Vec<Node>, view: &mut View| {
        if !loose.is_empty() {
            view.documents.push(Document {
                outline: std::mem::take(loose),
                residue: vec![meta("root", Residue::Boolean(Spanned::derived(true)))],
                ..Document::default()
            });
        }
    };
    for &i in children.get(&None).into_iter().flatten() {
        let mut node = outline(&graph, &children, &ids, i, &mut charge)?;
        if matches!(graph.class(i)?, "Package" | "LibraryPackage") {
            charge(
                (4 * size_of::<Document>()
                    + graph
                        .node(i)?
                        .get("declaredName")
                        .map_or(0, |n| n.span.len())
                    + graph
                        .node(i)?
                        .get("declaredShortName")
                        .map_or(0, |n| n.span.len())) as u64,
            )?;
            flush(&mut loose, &mut view);
            let n = graph.node(i)?;
            view.documents.push(Document {
                id: name(n, "declaredShortName")?,
                title: name(n, "declaredName")?,
                outline: std::mem::take(&mut node.outline),
                residue: node
                    .residue
                    .into_iter()
                    .filter(|m| m.name.value != "short_name")
                    .collect(),
                ..Document::default()
            });
        } else {
            if loose.is_empty() {
                charge((4 * size_of::<Document>() + size_of::<Member>() + 4) as u64)?;
            }
            loose.push(node);
        }
    }
    flush(&mut loose, &mut view);
    view.links = links::read(&graph, &ids, &mut charge, cancel)?;
    if !capture {
        return Ok(view);
    }
    // Keep one ordered source object per element, including members the projection never interprets.
    let rows = doc.root().array()?;
    charge((rows.len() * size_of::<Residue>()) as u64)?;
    let mut elements = Vec::with_capacity(rows.len());
    for n in rows {
        // Compact JSON cannot exceed the source spelling of the value. Retain
        // that capacity while the ordered copy is part of the view.
        let capacity = n
            .span
            .len()
            .min(usize::try_from(limits.output_bytes).unwrap_or(usize::MAX));
        charge(capacity as u64)?;
        let mut bytes = Vec::with_capacity(capacity);
        json::Value::Source(n).write_json(&mut bytes, limits.output_bytes)?;
        let raw = String::from_utf8(bytes).map_err(|e| Error::invalid("utf8", e.to_string()))?;
        elements.push(Residue::String(Spanned::new(raw, n.span.clone())));
    }
    view.residue.push(meta("elements", Residue::List(elements)));
    Ok(view)
}
