// SPDX-License-Identifier: Apache-2.0
//! Local identity and ownership. The JSON reader supplies source spans and rejects duplicate keys.
use crate::json::{Kind, Node};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn member(node: &Node<'_>, message: &str) -> Error {
    Error::invalid("sysml_json_member", message).at(node.span.start)
}

pub(super) fn string<'a>(node: &'a Node<'_>, key: &str) -> Result<Option<&'a Node<'a>>> {
    match node.get(key) {
        None
        | Some(Node {
            kind: Kind::Null, ..
        }) => Ok(None),
        Some(value) if matches!(value.kind, Kind::String(_)) => Ok(Some(value)),
        Some(value) => Err(member(value, &format!("supply a string or null for {key}"))),
    }
}

fn required<'a>(node: &'a Node<'_>, key: &str) -> Result<&'a Node<'a>> {
    string(node, key)?
        .filter(|value| value.string().is_ok_and(|s| !s.is_empty()))
        .ok_or_else(|| member(node, &format!("supply a nonempty {key}")))
}

fn payload<'a>(row: &'a Node<'a>, records: bool) -> Result<&'a Node<'a>> {
    if !records {
        return Ok(row);
    }
    let (Some(identity), Some(element)) = (row.get("identity"), row.get("payload")) else {
        return Err(member(
            row,
            "supply identity and payload for every export record",
        ));
    };
    let id = required(identity, "@id")?;
    if identity.closed(&["@id"]).is_err() || id.string()? != required(element, "@id")?.string()? {
        return Err(member(id, "the record identity must match the payload @id"));
    }
    Ok(element)
}

pub(super) struct Graph<'a> {
    pub nodes: Vec<&'a Node<'a>>,
    ids: BTreeMap<&'a str, usize>,
    parents: Vec<Option<usize>>,
    via_relationship: Vec<bool>,
    pub order: Vec<usize>,
}

impl<'a> Graph<'a> {
    pub fn read(root: &'a Node<'a>, limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        let Kind::Array(rows) = &root.kind else {
            return Err(Error::invalid(
                "sysml_json_shape",
                "supply one array of elements, without an API page or project wrapper",
            )
            .at(root.span.start));
        };
        if rows.len() as u64 > limits.units {
            return Err(crate::source::exceeded(
                "units",
                "SysML JSON elements",
                rows.len() as u64,
                limits.units,
                regen_core::Quantity::Records,
            ));
        }
        let records = rows
            .first()
            .is_some_and(|r| r.get("@id").is_none() && r.get("identity").is_some());
        let mut nodes = Vec::with_capacity(rows.len());
        let mut ids = BTreeMap::new();
        for (i, row) in rows.iter().enumerate() {
            crate::source::check_cancel(cancel)?;
            let node = payload(row, records)?;
            nodes.push(node);
            let id = required(node, "@id")?;
            required(node, "@type")?;
            if ids.insert(id.string()?, i).is_some() {
                return Err(Error::invalid(
                    "sysml_json_duplicate_id",
                    "give each model element a distinct @id",
                )
                .at(id.span.start));
            }
        }
        let mut graph = Self {
            nodes,
            ids,
            parents: vec![None; rows.len()],
            via_relationship: vec![false; rows.len()],
            order: Vec::with_capacity(rows.len()),
        };
        let mut children = vec![Vec::new(); rows.len()];
        let mut listed = BTreeSet::new();
        for i in 0..rows.len() {
            let node = graph.node(i)?;
            if graph.external_library(node)? {
                continue;
            }
            crate::source::check_cancel(cancel)?;
            for (key, via) in [
                ("owningRelationship", true),
                ("owningRelatedElement", false),
            ] {
                if let Some(parent) = graph.owning_end(node, key)? {
                    graph.parent(i, parent, via, node.field(key)?)?;
                }
            }
            if node.get("ownedMemberElement").is_some()
                || super::schema::fields(graph.class(i)?)
                    .is_some_and(|f| f.contains_key("ownedMemberElement"))
            {
                if let Some(parent) = graph.one(node, "membershipOwningNamespace")? {
                    graph.parent(i, parent, false, node.field("membershipOwningNamespace")?)?;
                }
                if let Some(child) = graph.one(node, "ownedMemberElement")? {
                    graph.parent(child, i, true, node.field("ownedMemberElement")?)?;
                    if let Some(at) = node.get("memberElement")
                        && graph.one(node, "memberElement")? != Some(child)
                    {
                        return Err(member(
                            at,
                            "an owning membership must name its owned member",
                        ));
                    }
                }
            }
            for (key, via) in [("ownedRelationship", false), ("ownedRelatedElement", true)] {
                for (child, at) in graph.many(node, key)? {
                    graph.parent(child, i, via, at)?;
                    if !listed.insert(child) {
                        return Err(member(at, "list an owned element only once"));
                    }
                    if let Some(list) = children.get_mut(i) {
                        list.push(child);
                    }
                }
            }
        }
        for (i, parent) in graph.parents.iter().enumerate() {
            if let Some(p) = parent
                && !listed.contains(&i)
                && let Some(list) = children.get_mut(*p)
            {
                list.push(i);
            }
        }
        graph.visit_owned(&children, limits, cancel)?;
        Ok(graph)
    }
    fn visit_owned(
        &mut self,
        children: &[Vec<usize>],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        // One parent per element: a component not reached from a root contains an owning cycle.
        let mut stack: Vec<_> = (0..self.nodes.len())
            .rev()
            .filter(|&i| self.owner(i).is_none())
            .map(|i| (i, 1))
            .collect();
        while let Some((i, depth)) = stack.pop() {
            if depth > limits.depth {
                return Err(crate::source::exceeded(
                    "depth",
                    "SysML JSON ownership depth",
                    depth,
                    limits.depth,
                    regen_core::Quantity::Levels,
                ));
            }
            crate::source::check_cancel(cancel)?;
            self.order.push(i);
            let direct = children.get(i).map_or(&[][..], Vec::as_slice);
            stack.extend(direct.iter().rev().map(|&child| (child, depth + 1)));
            self.check_derived(i, direct, children)?;
        }
        if self.order.len() != self.nodes.len() {
            let reached: BTreeSet<_> = self.order.iter().copied().collect();
            if let Some((_, node)) = self
                .nodes
                .iter()
                .enumerate()
                .find(|(i, _)| !reached.contains(i))
            {
                return Err(Error::invalid(
                    "sysml_json_owning_cycle",
                    "remove the cycle of owning relationships",
                )
                .at(node.span.start));
            }
        }
        Ok(())
    }
    fn check_derived(&self, i: usize, direct: &[usize], children: &[Vec<usize>]) -> Result<()> {
        let node = self.node(i)?;
        if self.external_library(node)? {
            if self.owner(i).is_some() {
                return Err(member(
                    node,
                    "a library record has both external and local ownership",
                ));
            }
            return Ok(());
        }
        if self.named_root(node)? {
            if self.owner(i).is_some() {
                return Err(member(
                    node,
                    "a named root cannot also have a local owning end",
                ));
            }
            for (a, b) in [
                ("owningRelationship", "owningMembership"),
                ("owner", "owningNamespace"),
            ] {
                if let (Some(a), Some(b)) = (node.get(a), node.get(b))
                    && a.get("@id").map(Node::string).transpose()?
                        != b.get("@id").map(Node::string).transpose()?
                {
                    return Err(member(
                        b,
                        "the external owning ends of a named root must agree",
                    ));
                }
            }
        }
        let via = |j| self.via_relationship.get(j) == Some(&true);
        let rel = self.owner(i).filter(|_| via(i));
        let owner = rel.filter(|&r| !via(r)).and_then(|r| self.owner(r));
        let membership = rel.filter(|&r| {
            self.nodes
                .get(r)
                .is_some_and(|n| n.get("ownedMemberElement").is_some())
                || super::schema::fields(self.class(r).unwrap_or_default())
                    .is_some_and(|f| f.contains_key("ownedMemberElement"))
        });
        for (key, derived) in [
            ("owner", owner),
            ("owningMembership", membership),
            ("owningNamespace", membership.and(owner)),
        ] {
            if let Some(at) = node.get(key)
                && self.owning_end(node, key)? != derived
            {
                return Err(member(
                    at,
                    &format!("{key} must agree with the owning relationship"),
                ));
            }
        }
        if let Some(at) = node.get("ownedElement") {
            let derived = direct.iter().filter(|&&r| !via(r)).flat_map(|&r| {
                children
                    .get(r)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|&c| via(c))
            });
            if !derived.eq(self.many(node, "ownedElement")?.into_iter().map(|(c, _)| c)) {
                return Err(member(
                    at,
                    "ownedElement must list the elements owned through ownedRelationship",
                ));
            }
        }
        Ok(())
    }
    fn parent(&mut self, child: usize, owner: usize, via: bool, at: &Node<'_>) -> Result<()> {
        let Some((parent, old_via)) = self
            .parents
            .get_mut(child)
            .zip(self.via_relationship.get_mut(child))
        else {
            return Err(member(at, "owning end is outside the element array"));
        };
        if parent
            .replace(owner)
            .is_some_and(|p| p != owner || *old_via != via)
        {
            return Err(member(at, "supply one consistent owner for an element"));
        }
        *old_via = via;
        Ok(())
    }
    pub fn owner(&self, child: usize) -> Option<usize> {
        self.parents.get(child).copied().flatten()
    }
    pub fn node(&self, i: usize) -> Result<&'a Node<'a>> {
        self.nodes.get(i).copied().ok_or_else(|| {
            Error::invalid(
                "sysml_json_reference",
                "element is outside the supplied array",
            )
        })
    }
    pub fn class(&self, i: usize) -> Result<&'a str> {
        self.node(i)?.field("@type")?.string()
    }
    // Probe identity without requiring an external or unprojected target to resolve.
    pub fn local(&self, reference: &Node<'_>) -> Option<usize> {
        self.ids.get(reference.get("@id")?.string().ok()?).copied()
    }
    fn resolve(&self, value: &Node<'_>) -> Result<usize> {
        if value.closed(&["@id"]).is_err() {
            return Err(member(value, "a reference is an object holding only @id"));
        }
        let id = required(value, "@id")?;
        self.ids.get(id.string()?).copied().ok_or_else(|| {
            Error::invalid(
                "sysml_json_reference",
                "include the referenced element in the supplied array",
            )
            .at(id.span.start)
        })
    }
    pub fn external_library(&self, node: &Node<'_>) -> Result<bool> {
        if !super::read::flag(node, "isLibraryElement")? {
            return Ok(false);
        }
        // A named export can start at the user's own library package.
        if self.named_root(node)?
            && node
                .get("ownedRelationship")
                .and_then(|v| v.array().ok())
                .is_some_and(|rows| rows.iter().any(|r| self.local(r).is_some()))
        {
            return Ok(false);
        }
        for key in ["owningRelationship", "owningRelatedElement"] {
            if let Some(reference) = node.get(key)
                && !matches!(reference.kind, Kind::Null)
            {
                return match self.resolve(reference) {
                    Err(e) if e.code == "sysml_json_reference" => Ok(true),
                    other => other.map(|_| false),
                };
            }
        }
        Ok(false)
    }
    pub fn library_reference(&self, i: usize) -> Result<bool> {
        let node = self.node(i)?;
        // Imported classifiers have scalar fields but no containment in the Pilot's export.
        Ok(self.external_library(node)?
            || (super::read::flag(node, "isLibraryElement")?
                && self.owner(i).is_none()
                && node.get("ownedRelationship").is_none()
                && node.get("owningRelationship").is_none()
                && node.get("owningRelatedElement").is_none()
                && string(node, "qualifiedName")?
                    .is_some_and(|q| q.string().is_ok_and(|s| s.contains("::")))))
    }
    fn named_root(&self, node: &Node<'_>) -> Result<bool> {
        if !node
            .get("owningRelationship")
            .is_some_and(|r| r.get("@id").is_some() && self.local(r).is_none())
        {
            return Ok(false);
        }
        let class = node.field("@type")?.string()?;
        let independent_key = super::read::ITEMS.iter().any(|&(c, _)| c == class)
            && (string(node, "declaredShortName")?.is_some()
                || string(node, "reqId")?.is_some()
                || (string(node, "declaredName")?.is_some()
                    && string(node, "qualifiedName")?.is_some()));
        Ok(matches!(class, "Package" | "LibraryPackage") || independent_key)
    }
    pub fn owning_end(&self, node: &Node<'_>, key: &str) -> Result<Option<usize>> {
        match self.one(node, key) {
            Err(e) if e.code == "sysml_json_reference" && self.named_root(node)? => Ok(None),
            result => result,
        }
    }
    pub fn one(&self, node: &Node<'_>, key: &str) -> Result<Option<usize>> {
        node.get(key)
            .filter(|value| !matches!(value.kind, Kind::Null))
            .map(|value| self.resolve(value))
            .transpose()
    }
    pub fn many(&self, node: &'a Node<'a>, key: &str) -> Result<Vec<(usize, &'a Node<'a>)>> {
        let Some(value) = node.get(key) else {
            return Ok(Vec::new());
        };
        let Kind::Array(refs) = &value.kind else {
            return Err(member(
                value,
                &format!("supply an array of references for {key}"),
            ));
        };
        refs.iter().map(|v| Ok((self.resolve(v)?, v))).collect()
    }
}
