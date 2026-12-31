//! Allocation admission for the sole native AST builder and its retained clones.
//! Counts requested payload layouts, not allocator metadata or process RSS.
use crate::{
    errors::{Error, Result},
    observation::{Location, StorageGuard},
    parser::ast::*,
};
use std::{cell::Cell, collections::HashMap, hash::Hash, mem::size_of};

pub(crate) struct Budget<'a> {
    bytes: Cell<usize>,
    guard: Option<&'a dyn StorageGuard>,
}
impl<'a> Budget<'a> {
    pub(crate) fn new(guard: Option<&'a dyn StorageGuard>) -> Self {
        Self {
            bytes: Cell::new(0),
            guard,
        }
    }
    pub(crate) fn reserve(&self, bytes: usize) -> Result<()> {
        let next = self
            .bytes
            .get()
            .checked_add(bytes)
            .ok_or_else(|| Error::resource_limit("native AST storage overflow"))?;
        if let Some(guard) = self.guard {
            guard.admit(next)?;
        }
        self.bytes.set(next);
        Ok(())
    }
    pub(crate) fn string(&self, value: &str) -> Result<String> {
        self.reserve(value.len())?;
        let mut result = String::new();
        result
            .try_reserve_exact(value.len())
            .map_err(|_| Error::resource_limit("native AST string allocation"))?;
        result.push_str(value);
        Ok(result)
    }
    pub(crate) fn append(&self, target: &mut String, value: &str) -> Result<()> {
        let next = target
            .len()
            .checked_add(value.len())
            .ok_or_else(|| Error::resource_limit("native AST string overflow"))?;
        if next > target.capacity() {
            let capacity = target
                .capacity()
                .checked_mul(2)
                .ok_or_else(|| Error::resource_limit("native AST string overflow"))?
                .max(next);
            self.reserve(capacity)?;
            target
                .try_reserve_exact(capacity - target.len())
                .map_err(|_| Error::resource_limit("native AST string allocation"))?;
        }
        target.push_str(value);
        Ok(())
    }
    pub(crate) fn vector<T>(&self, capacity: usize) -> Result<Vec<T>> {
        self.reserve(
            capacity
                .checked_mul(size_of::<T>())
                .ok_or_else(|| Error::resource_limit("native AST vector overflow"))?,
        )?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(capacity)
            .map_err(|_| Error::resource_limit("native AST vector allocation"))?;
        Ok(result)
    }
    pub(crate) fn push<T>(&self, target: &mut Vec<T>, value: T) -> Result<()> {
        if target.len() == target.capacity() {
            let capacity = target
                .capacity()
                .max(1)
                .checked_mul(2)
                .ok_or_else(|| Error::resource_limit("native AST vector overflow"))?;
            self.reserve(
                capacity
                    .checked_mul(size_of::<T>())
                    .ok_or_else(|| Error::resource_limit("native AST vector overflow"))?,
            )?;
            target
                .try_reserve_exact(capacity - target.len())
                .map_err(|_| Error::resource_limit("native AST vector allocation"))?;
        }
        target.push(value);
        Ok(())
    }
    pub(crate) fn extend<T>(&self, target: &mut Vec<T>, values: Vec<T>) -> Result<()> {
        if values.is_empty() {
            return Ok(());
        }
        if target.is_empty() {
            // Native bodies are usually one content vector. Transfer its
            // already-admitted allocation rather than allocating a second one.
            *target = values;
            return Ok(());
        }
        let next = target
            .len()
            .checked_add(values.len())
            .ok_or_else(|| Error::resource_limit("native AST vector overflow"))?;
        if next > target.capacity() {
            let capacity = target
                .capacity()
                .checked_mul(2)
                .ok_or_else(|| Error::resource_limit("native AST vector overflow"))?
                .max(next);
            self.reserve(
                capacity
                    .checked_mul(size_of::<T>())
                    .ok_or_else(|| Error::resource_limit("native AST vector overflow"))?,
            )?;
            target
                .try_reserve_exact(capacity - target.len())
                .map_err(|_| Error::resource_limit("native AST vector allocation"))?;
        }
        target.extend(values);
        Ok(())
    }
    pub(crate) fn insert<K: Eq + Hash, V>(
        &self,
        target: &mut HashMap<K, V>,
        key: K,
        value: V,
    ) -> Result<()> {
        if target.len() == target.capacity() && !target.contains_key(&key) {
            // Request the next usable capacity explicitly; charge both the old
            // and new layouts in this monotonic construction ledger.
            let capacity = target
                .capacity()
                .max(1)
                .checked_mul(2)
                .ok_or_else(|| Error::resource_limit("native AST map overflow"))?;
            self.reserve(map_layout::<K, V>(capacity)?)?;
            target
                .try_reserve(capacity - target.len())
                .map_err(|_| Error::resource_limit("native AST map allocation"))?;
        }
        target.insert(key, value);
        Ok(())
    }
    pub(crate) fn boxed<T>(&self, value: T) -> Result<Box<T>> {
        self.reserve(size_of::<T>())?;
        Ok(Box::new(value))
    }
    pub(crate) fn location(&self, start: usize, end: usize) -> Result<Location> {
        // Arc<str>'s two reference counters, including the empty source used
        // until Template::new_bounded binds the shared real source name.
        self.reserve(2 * size_of::<usize>())?;
        Ok(Location::new(start, end))
    }
    pub(crate) fn source(&self, name: &str) -> Result<std::sync::Arc<str>> {
        self.reserve(source_layout(name.len())?)?;
        Ok(name.into())
    }
    pub(crate) fn cloned<T: Clone + Owned>(&self, value: &T) -> Result<T> {
        self.reserve(value.owned()?)?;
        Ok(value.clone())
    }
}

pub(crate) fn source_layout(length: usize) -> Result<usize> {
    let alignment = std::mem::align_of::<usize>();
    length
        .checked_add(2 * size_of::<usize>())
        .and_then(|n| n.checked_add(alignment - 1))
        .map(|n| n & !(alignment - 1))
        .ok_or_else(|| Error::resource_limit("native source name overflow"))
}

// std's selected hashbrown table: power-of-two buckets, 7/8 load for
// tables >= 16 buckets (small tables leave one empty), one control byte
// per bucket plus the 16-byte control group and payload alignment.
// This is a layout bound for the selected native std table, not RSS.
fn map_layout<K, V>(capacity: usize) -> Result<usize> {
    if capacity == 0 {
        return Ok(0);
    }
    let buckets = capacity
        .checked_mul(8)
        .map(|n| n / 7)
        .and_then(|n| n.checked_next_power_of_two())
        .ok_or_else(|| Error::resource_limit("native AST map layout overflow"))?
        .max(4);
    buckets
        .checked_mul(
            size_of::<(K, V)>()
                .checked_add(1)
                .ok_or_else(|| Error::resource_limit("native AST map layout overflow"))?,
        )
        .and_then(|n| n.checked_add(16 + std::mem::align_of::<(K, V)>()))
        .ok_or_else(|| Error::resource_limit("native AST map layout overflow"))
}
fn sum(values: impl IntoIterator<Item = Result<usize>>) -> Result<usize> {
    values.into_iter().try_fold(0usize, |a, b| {
        a.checked_add(b?)
            .ok_or_else(|| Error::resource_limit("native AST ownership overflow"))
    })
}
pub(crate) trait Owned {
    fn owned(&self) -> Result<usize>;
}
impl Owned for String {
    fn owned(&self) -> Result<usize> {
        Ok(self.capacity())
    }
}
impl<T: Owned> Owned for Vec<T> {
    fn owned(&self) -> Result<usize> {
        sum(std::iter::once(
            self.capacity()
                .checked_mul(size_of::<T>())
                .ok_or_else(|| Error::resource_limit("native AST ownership overflow")),
        )
        .chain(self.iter().map(Owned::owned)))
    }
}
impl<T: Owned> Owned for Option<T> {
    fn owned(&self) -> Result<usize> {
        self.as_ref().map_or(Ok(0), Owned::owned)
    }
}
impl<T: Owned> Owned for Box<T> {
    fn owned(&self) -> Result<usize> {
        sum([Ok(size_of::<T>()), (**self).owned()])
    }
}
impl<K: Owned + Eq + Hash, V: Owned> Owned for HashMap<K, V> {
    fn owned(&self) -> Result<usize> {
        sum(std::iter::once(map_layout::<K, V>(self.capacity()))
            .chain(self.iter().map(|(k, v)| sum([k.owned(), v.owned()]))))
    }
}
impl<A: Owned, B: Owned> Owned for (A, B) {
    fn owned(&self) -> Result<usize> {
        sum([self.0.owned(), self.1.owned()])
    }
}
impl Owned for WS {
    fn owned(&self) -> Result<usize> {
        Ok(0)
    }
}
impl Owned for Location {
    fn owned(&self) -> Result<usize> {
        Ok(0)
    }
}
impl Owned for FunctionCall {
    fn owned(&self) -> Result<usize> {
        sum([self.name.owned(), self.args.owned()])
    }
}
impl Owned for MacroCall {
    fn owned(&self) -> Result<usize> {
        sum([self.name.owned(), self.namespace.owned(), self.args.owned()])
    }
}
impl Owned for Block {
    fn owned(&self) -> Result<usize> {
        sum([self.name.owned(), self.body.owned()])
    }
}
impl Owned for MacroDefinition {
    fn owned(&self) -> Result<usize> {
        sum([self.name.owned(), self.args.owned(), self.body.owned()])
    }
}
impl Owned for Expr {
    fn owned(&self) -> Result<usize> {
        sum([self.val.owned(), self.filters.owned()])
    }
}
impl Owned for ExprVal {
    fn owned(&self) -> Result<usize> {
        match self {
            Self::String(s) | Self::Ident(s) => s.owned(),
            Self::Math(e) => sum([e.lhs.owned(), e.rhs.owned()]),
            Self::Logic(e) => sum([e.lhs.owned(), e.rhs.owned()]),
            Self::In(e) => sum([e.lhs.owned(), e.rhs.owned()]),
            Self::Test(e) => sum([e.ident.owned(), e.name.owned(), e.args.owned()]),
            Self::MacroCall(e) => e.owned(),
            Self::FunctionCall(e) => e.owned(),
            Self::Array(e) => e.owned(),
            Self::StringConcat(e) => e.values.owned(),
            Self::Int(_) | Self::UInt(_) | Self::Float(_) | Self::Bool(_) => Ok(0),
        }
    }
}
impl Owned for Node {
    fn owned(&self) -> Result<usize> {
        match self {
            Self::Located(_, n) => n.owned(),
            Self::Text(s) | Self::Extends(_, s) | Self::Raw(_, s, _) | Self::Comment(_, s) => {
                s.owned()
            }
            Self::VariableBlock(_, e) => e.owned(),
            Self::MacroDefinition(_, m, _) => m.owned(),
            Self::Block(_, b, _) => b.owned(),
            Self::Include(_, names, _) => names.owned(),
            Self::ImportMacro(_, a, b) => sum([a.owned(), b.owned()]),
            Self::Set(_, s) => sum([s.key.owned(), s.value.owned()]),
            Self::FilterSection(_, f, _) => sum([f.filter.owned(), f.body.owned()]),
            Self::Forloop(_, f, _) => sum([
                f.key.owned(),
                f.value.owned(),
                f.container.owned(),
                f.body.owned(),
                f.empty_body.owned(),
            ]),
            Self::If(i, _) => {
                let header = i
                    .conditions
                    .capacity()
                    .checked_mul(size_of::<(WS, Expr, Vec<Node>)>())
                    .ok_or_else(|| Error::resource_limit("native AST ownership overflow"))?;
                sum(std::iter::once(Ok(header))
                    .chain(
                        i.conditions
                            .iter()
                            .map(|(_, e, b)| sum([e.owned(), b.owned()])),
                    )
                    .chain(std::iter::once(i.otherwise.owned())))
            }
            Self::Super | Self::Break(_) | Self::Continue(_) => Ok(0),
        }
    }
}
