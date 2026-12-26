// SPDX-License-Identifier: Apache-2.0
//! Shared addressed typed-value tree (`At`, `Node`, `Tree`, `TreeBuilder`) for structured
//! domain views (requirements and deployment specifications) that project into `semantic::Index`.
use crate::semantic::{Binder, Native, Step};
use crate::source::Inventory;
use regen_core::{
    Error, Result,
    contracts::{UnitRef, Universe},
};
use std::ops::Range;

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

/// Bounded, model-checked builder for [`Tree`].
pub struct TreeBuilder {
    kinds: &'static [(&'static str, &'static str)],
    prefix: &'static str,
    what: &'static str,
    nodes: Vec<Node>,
    maximum: u64,
}
impl std::fmt::Debug for TreeBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TreeBuilder")
            .field("nodes", &self.nodes.len())
            .field("maximum", &self.maximum)
            .finish_non_exhaustive()
    }
}

impl TreeBuilder {
    #[must_use]
    pub const fn new(
        kinds: &'static [(&'static str, &'static str)],
        prefix: &'static str,
        what: &'static str,
        maximum: u64,
    ) -> Self {
        Self {
            kinds,
            prefix,
            what,
            nodes: Vec::new(),
            maximum,
        }
    }

    pub fn push(
        &mut self,
        parent: Option<usize>,
        at: At,
        suffix: &str,
        span: Option<Range<usize>>,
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
                self.what,
                self.nodes.len() as u64 + 1,
                self.maximum,
                regen_core::Quantity::Records,
            ));
        }
        self.nodes
            .try_reserve(1)
            .map_err(|_| Error::limit("addressed typed-value allocation"))?;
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

    /// A member with a fixed name: emits the key node, then returns its value's [`At`].
    pub fn member(&mut self, parent: usize, key: &str, suffix: &str) -> Result<At> {
        self.push(
            Some(parent),
            At::Name(key.to_owned()),
            suffix,
            None,
            Some(key.to_owned()),
            None,
        )?;
        Ok(At::Member(key.to_owned()))
    }

    /// A member whose name the artifact states with an optional byte span.
    pub fn named(
        &mut self,
        parent: usize,
        key: &str,
        suffix: &str,
        span: Option<Range<usize>>,
    ) -> Result<At> {
        self.push(
            Some(parent),
            At::Name(key.to_owned()),
            suffix,
            span,
            Some(key.to_owned()),
            None,
        )?;
        Ok(At::Member(key.to_owned()))
    }

    #[must_use]
    pub fn finish(self) -> Tree {
        Tree { nodes: self.nodes }
    }
}

impl Tree {
    /// The JSON pointer of a node, as measurement addresses it.
    #[must_use]
    pub fn address(&self, node: usize) -> String {
        let mut parts = Vec::new();
        let mut at = Some(node);
        while let Some(index) = at {
            if let Some(entry) = self.nodes.get(index) {
                match &entry.at {
                    At::Root => (),
                    At::Name(key) | At::Member(key) => {
                        parts.push(key.replace('~', "~0").replace('/', "~1"));
                    }
                    At::Item(ordinal) => parts.push(ordinal.to_string()),
                }
                at = entry.parent;
            } else {
                break;
            }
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
            .map_err(|_| Error::limit("addressed tree binding allocation"))?;
        for node in &self.nodes {
            let parent = node
                .parent
                .and_then(|parent| bound.get(parent).copied())
                .or(document);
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
