// SPDX-License-Identifier: Apache-2.0
//! Tables keep insertion order. Only wide tables need an auxiliary lookup index.
use crate::source::Budget;
use ::toml::Spanned;
use regen_core::{Error, Result};
use std::{
    borrow::Cow,
    hash::{BuildHasher, RandomState},
    ops::Range,
};
use toml_parser::Span;

pub(super) const STORAGE: &str = "TOML tree storage";

pub(super) fn grow<T>(
    values: &mut Vec<T>,
    budget: &mut Budget<'_>,
    minimum: usize,
    what: &'static str,
) -> Result<()> {
    if values.len() < values.capacity() && minimum <= values.capacity() {
        return Ok(());
    }
    let old = values.capacity() * size_of::<T>();
    let capacity = values.len().saturating_mul(2).max(minimum);
    let bytes = capacity
        .checked_mul(size_of::<T>())
        .ok_or_else(|| Error::limit(what))?;
    budget.charge_named(bytes, what)?;
    values
        .try_reserve_exact(capacity - values.len())
        .map_err(|error| crate::json_support::allocation(&error, what))?;
    if values.capacity() > capacity {
        budget.charge_named((values.capacity() - capacity) * size_of::<T>(), what)?;
    }
    budget.release(old);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    Header,
    Implicit,
    Dotted,
    Inline,
    InlineDotted,
}

/// A value or collection in the source tree. Exact scalar spellings belong
/// to the original document, not to detached copies.
#[derive(Clone, Debug)]
pub struct Node<'s> {
    pub(crate) kind: Kind<'s>,
    pub(super) span: Range<u32>,
}

/// Borrowed elements of an array or array of tables.
#[derive(Clone, Copy, Debug)]
pub struct Array<'a>(&'a [Node<'a>]);

impl<'a> Array<'a> {
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&'a Node<'a>> {
        self.0.get(index)
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &'a Node<'a>> {
        self.0.iter()
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Kind<'s> {
    Table(Box<Table<'s>>),
    Tables(Vec<Node<'s>>),
    Array(Vec<Node<'s>>),
    String(Cow<'s, str>),
    Integer(i64),
    Float(f64),
    Boolean(bool),
    Datetime(toml_edit::Datetime),
}

#[derive(Clone, Debug)]
pub(super) struct Key<'s> {
    pub name: Cow<'s, str>,
    pub span: Range<u32>,
}

pub(super) fn range(span: Span) -> Result<Range<u32>> {
    let (Ok(start), Ok(end)) = (u32::try_from(span.start()), u32::try_from(span.end())) else {
        return Err(Error::limit("TOML source offset"));
    };
    Ok(start..end)
}

#[derive(Clone, Debug)]
pub struct Table<'s> {
    pub(super) form: Form,
    pub(super) entries: Vec<(Key<'s>, Node<'s>)>,
    // One-based indices; zero is a vacant bucket. Hashes are keyed per table.
    slots: Vec<u32>,
    hash: RandomState,
}

impl<'s> Node<'s> {
    pub(super) fn table(form: Form, span: Range<u32>, budget: &mut Budget<'_>) -> Result<Self> {
        budget.charge_named(size_of::<Table<'_>>(), STORAGE)?;
        Ok(Self {
            kind: Kind::Table(Box::new(Table {
                form,
                entries: Vec::new(),
                slots: Vec::new(),
                hash: RandomState::new(),
            })),
            span,
        })
    }
    pub(crate) fn range(&self) -> Range<usize> {
        self.span.start as usize..self.span.end as usize
    }
    #[must_use]
    pub fn as_table_like(&self) -> Option<&Table<'s>> {
        if let Kind::Table(t) = &self.kind {
            Some(t)
        } else {
            None
        }
    }
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Self> {
        self.as_table_like()?.get(name)
    }
    #[must_use]
    pub fn as_inline_table(&self) -> Option<&Table<'s>> {
        self.as_table_like()
            .filter(|t| matches!(t.form, Form::Inline | Form::InlineDotted))
    }
    /// Scalars, arrays and inline tables are values; headers are declarations.
    #[must_use]
    pub fn as_value(&self) -> Option<&Self> {
        match &self.kind {
            Kind::Tables(_) => None,
            Kind::Table(_) if self.as_inline_table().is_none() => None,
            _ => Some(self),
        }
    }
    #[must_use]
    pub fn as_array_of_tables(&self) -> Option<Array<'_>> {
        if let Kind::Tables(rows) = &self.kind {
            Some(Array(rows))
        } else {
            None
        }
    }
    #[must_use]
    pub fn sequence(&self) -> Option<&[Self]> {
        match &self.kind {
            Kind::Array(a) | Kind::Tables(a) => Some(a),
            _ => None,
        }
    }
    #[must_use]
    pub fn as_array(&self) -> Option<Array<'_>> {
        if let Kind::Array(a) = &self.kind {
            Some(Array(a))
        } else {
            None
        }
    }
    pub(crate) fn as_str(&self) -> Option<&str> {
        if let Kind::String(s) = &self.kind {
            Some(s)
        } else {
            None
        }
    }
    pub(crate) fn as_bool(&self) -> Option<bool> {
        if let Kind::Boolean(b) = self.kind {
            Some(b)
        } else {
            None
        }
    }
    #[must_use]
    pub fn as_integer(&self) -> Option<i64> {
        if let Kind::Integer(i) = self.kind {
            Some(i)
        } else {
            None
        }
    }
    #[cfg(any(feature = "rst", feature = "report-map"))]
    pub(crate) fn as_float(&self) -> Option<f64> {
        if let Kind::Float(f) = self.kind {
            Some(f)
        } else {
            None
        }
    }
}

impl std::ops::Index<&str> for Node<'_> {
    type Output = Self;

    #[expect(
        clippy::expect_used,
        reason = "J-INTERFACE: Index panics for a missing key; get provides fallible lookup"
    )]
    fn index(&self, name: &str) -> &Self {
        self.get(name).expect("missing TOML key")
    }
}

impl<'s> Table<'s> {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&str, &Node<'s>)> {
        self.entries
            .iter()
            .map(|(key, value)| (key.name.as_ref(), value))
    }
    /// Decoded names with the byte ranges of their original key tokens.
    pub fn iter_spanned(&self) -> impl ExactSizeIterator<Item = (Spanned<&str>, &Node<'s>)> {
        self.entries.iter().map(|(key, value)| {
            let span = key.span.start as usize..key.span.end as usize;
            (Spanned::new(span, key.name.as_ref()), value)
        })
    }
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Node<'s>> {
        self.entries.get(self.position(name)?).map(|(_, node)| node)
    }
    pub(super) fn position(&self, name: &str) -> Option<usize> {
        if self.slots.is_empty() {
            return self.entries.iter().position(|(key, _)| key.name == name);
        }
        let mut bucket = self.hash.hash_one(name);
        loop {
            let index = self.slots.get(self.bucket(bucket))?.checked_sub(1)? as usize;
            if self.entries.get(index)?.0.name == name {
                return Some(index);
            }
            bucket = bucket.wrapping_add(1);
        }
    }
    fn bucket(&self, hash: u64) -> usize {
        usize::try_from(hash & (self.slots.len() - 1) as u64).unwrap_or_default()
    }
    fn index(&mut self, index: usize) -> Result<()> {
        let (key, _) = self
            .entries
            .get(index)
            .ok_or_else(|| Error::limit(STORAGE))?;
        let mut hash = self.hash.hash_one(key.name.as_ref());
        loop {
            let slot = self.bucket(hash);
            let entry = self
                .slots
                .get_mut(slot)
                .ok_or_else(|| Error::limit(STORAGE))?;
            if *entry == 0 {
                let Ok(position) = u32::try_from(index + 1) else {
                    return Err(Error::limit(STORAGE));
                };
                *entry = position;
                return Ok(());
            }
            hash = hash.wrapping_add(1);
        }
    }
    fn reindex(&mut self) -> Result<()> {
        if !self.slots.is_empty() {
            self.slots.fill(0);
            for i in 0..self.entries.len() {
                self.index(i)?;
            }
        }
        Ok(())
    }
    pub(super) fn insert(
        &mut self,
        key: Key<'s>,
        node: Node<'s>,
        budget: &mut Budget<'_>,
    ) -> Result<usize> {
        let index = self.entries.len();
        grow(&mut self.entries, budget, 1, STORAGE)?;
        self.entries.push((key, node));
        if index >= 16 && index >= self.slots.len() / 2 {
            let target = self.slots.len().saturating_mul(2).max(64);
            grow(&mut self.slots, budget, target, STORAGE)?;
            self.slots.resize(target, 0);
            self.reindex()?;
        } else if !self.slots.is_empty() {
            self.index(index)?;
        }
        Ok(index)
    }
    // An explicit header takes its own position, even when children first
    // established the parent implicitly. Defer the move to avoid repeated shifts.
    pub(super) fn order(&mut self, budget: &Budget<'_>) -> Result<()> {
        budget.cancelled()?;
        if !self.entries.is_sorted_by_key(|(key, _)| key.span.start) {
            self.entries.sort_unstable_by_key(|(key, _)| key.span.start);
            self.reindex()?;
        }
        for (_, child) in &mut self.entries {
            match &mut child.kind {
                Kind::Table(t) if t.form != Form::Inline => t.order(budget)?,
                Kind::Tables(rows) => {
                    for row in rows {
                        if let Kind::Table(t) = &mut row.kind {
                            t.order(budget)?;
                        }
                    }
                }
                _ => (),
            }
        }
        Ok(())
    }
}
