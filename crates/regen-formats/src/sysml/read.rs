// SPDX-License-Identifier: Apache-2.0
//! Reading: skimmed members into the requirements view, with the scope table that resolves references.
//!
//! Name resolution is lexical only. A segment resolves to an owned member of a namespace this reader
//! parsed; an owned member wins over an imported one (KerML 7.2.5.4: a conflicting imported membership
//! is hidden) and inherited names are distinct from owned ones (KerML 7.3.2.1). The walk outwards
//! (KerML 8.2.3.5.4, full resolution) stops unresolved at the first namespace that does not own the name
//! and imports, specializes or holds a member this profile did not read, since any of those may supply
//! it. A feature reference (the requirement and the feature of `satisfy`, `verify`, the ends of a
//! derivation) does not go through `::` into a definition or usage: the feature found there is nested in
//! another type and not accessible from outside it (KerML 8.3.3.3.10, validateSubsettingFeaturingTypes;
//! the notation writes a feature chain for it, which this profile does not read). Implied specializations of the model libraries are not modelled: a first segment that equals a
//! feature inherited from a library base type resolves here as written; the reference engine's full
//! resolution is the check for that.
//!
//! A relation statement whose every reference resolves is a link of the view. Any other one stays
//! where it stands, as an opaque unit: the canonical place of a statement differs from its written
//! place, and moving an unresolved reference would change the namespace it resolves in (KerML 8.2.3.5.2).
use super::lex::{self, Kind, Lexed, pretty};
use super::skim::{self, Class, Ctx, Head, Literal, References, Tokens};
use crate::requirements::view::*;
use crate::source::{Budget, check_cancel};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

pub(crate) const LINK_TYPES: [&str; 5] =
    ["satisfies", "verifies", "derives", "refines", "dependency"];
/// The two library imports the canonical spelling writes beside a derivation or a refinement.
pub(crate) const DERIVATION_IMPORT: &str = "private import RequirementDerivation::*;";
pub(crate) const REFINEMENT_IMPORT: &str = "private import ModelingMetadata::*;";

#[derive(Debug)]
pub(crate) struct Decl {
    pub short: Option<String>,
    pub name: Option<String>,
    pub private: bool,
    /// The item this member is, where it is one: the reader's entry, the writer's ordinal.
    pub item: Option<usize>,
    /// The namespace of the member's body, where this profile read it.
    pub space: Option<usize>,
}
#[derive(Debug, Default)]
pub(crate) struct Space {
    pub parent: Option<usize>,
    /// The namespace imports, specializes or holds a member that was not read.
    pub blocked: bool,
    /// The namespace of a definition or a usage, whose members are features nested in it; not a package.
    pub typed: bool,
    pub members: Vec<Decl>,
    /// Every short name and name of a member: the member's position, or `None` where two members share it.
    names: BTreeMap<String, Option<usize>>,
}
#[derive(Debug, Default)]
pub(crate) struct Scope {
    pub spaces: Vec<Space>,
}
impl Scope {
    pub fn open(&mut self, parent: Option<usize>, typed: bool) -> usize {
        self.spaces.push(Space {
            parent,
            typed,
            ..Space::default()
        });
        self.spaces.len() - 1
    }
    /// Add a member to a namespace.
    pub fn declare(&mut self, space: usize, decl: Decl) {
        let space = &mut self.spaces[space];
        let position = space.members.len();
        for name in [
            decl.short.as_ref(),
            decl.name
                .as_ref()
                .filter(|name| decl.short.as_ref() != Some(*name)),
        ]
        .into_iter()
        .flatten()
        {
            space
                .names
                .entry(name.clone())
                .and_modify(|found| *found = None)
                .or_insert(Some(position));
        }
        space.members.push(decl);
    }
    /// The one owned member with this short name or name; `Err` where two members share it.
    pub fn owned(&self, space: usize, name: &str) -> std::result::Result<Option<&Decl>, ()> {
        match self.spaces[space].names.get(name) {
            None => Ok(None),
            Some(Some(position)) => Ok(Some(&self.spaces[space].members[*position])),
            Some(None) => Err(()),
        }
    }
    /// A name two members of one namespace share, where there is one.
    pub fn repeated(&self) -> Option<&str> {
        self.spaces.iter().find_map(|space| {
            space
                .names
                .iter()
                .find(|(_, found)| found.is_none())
                .map(|(name, _)| name.as_str())
        })
    }
    /// The member a qualified name certainly denotes when written in namespace `from`. `feature`: the name
    /// stands where the notation refers to a feature, which must be accessible there.
    pub fn resolve(&self, from: usize, segments: &[String], feature: bool) -> Option<&Decl> {
        let (first, rest) = segments.split_first()?;
        let mut space = from;
        let mut decl = loop {
            match self.owned(space, first) {
                Ok(Some(decl)) => break decl,
                Ok(None) if !self.spaces[space].blocked => space = self.spaces[space].parent?,
                _ => return None,
            }
        };
        // Each further segment: the visible resolution in the namespace found so far (KerML 8.2.3.5.3).
        for segment in rest {
            let inner = decl.space?;
            if feature && self.spaces[inner].typed {
                return None;
            }
            decl = self.owned(inner, segment).ok()??;
            if decl.private {
                return None;
            }
        }
        Some(decl)
    }
}
/// A name as a segment of a qualified name: as it is where it is a basic name, else as an unrestricted
/// name (KerML 8.3.2.1.2, `escapedName`).
pub(crate) fn escaped(name: &str) -> Option<String> {
    let basic = name
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && lex::RESERVED.binary_search(&name).is_err();
    if basic {
        Some(name.to_owned())
    } else {
        lex::quote(name, '\'')
    }
}
fn spanned(value: impl Into<String>, span: Range<usize>) -> Spanned<String> {
    Spanned::new(value.into(), span)
}
fn member(name: &str, value: Residue) -> Member {
    Member {
        name: Spanned::derived(name.to_owned()),
        value,
    }
}

fn reserve<T>(
    budget: &mut Budget<'_>,
    values: &mut Vec<T>,
    capacity: usize,
    what: &'static str,
) -> Result<()> {
    let old = values.capacity();
    if capacity > old {
        let bytes = |slots: usize| slots.saturating_mul(size_of::<T>());
        budget.charge_named(bytes(capacity), what)?;
        values
            .try_reserve_exact(capacity - values.len())
            .map_err(|error| Error::limit(format!("{what}: {error}")))?;
        if values.capacity() > capacity {
            budget.charge_named(bytes(values.capacity() - capacity), what)?;
        }
        budget.release(bytes(old));
    }
    Ok(())
}
fn push<T>(
    budget: &mut Budget<'_>,
    values: &mut Vec<T>,
    value: T,
    what: &'static str,
) -> Result<()> {
    if values.len() == values.capacity() {
        let capacity = values.capacity().saturating_mul(2).max(4);
        reserve(budget, values, capacity, what)?;
    }
    values.push(value);
    Ok(())
}
/// The body of a documentation comment as paragraphs. The comment text is processed as KerML 8.2.3.3.2,
/// note 1, prescribes; a paragraph is a run of lines that are not blank, each trimmed and joined by one
/// space, so line wrapping is spelling.
fn doc_text(source: &str, token: Range<usize>, budget: &mut Budget<'_>) -> Result<Text> {
    let (bytes, start, end) = (source.as_bytes(), token.start + 2, token.end - 2);
    let space = |byte: u8| matches!(byte, b' ' | b'\t' | b'\x0c');
    let (mut text, mut paragraph): (Text, Option<(String, Range<usize>)>) = (Vec::new(), None);
    let what = "SysML documentation storage";
    let flush = |paragraph: &mut Option<(String, Range<usize>)>,
                 text: &mut Text,
                 budget: &mut Budget<'_>| {
        if let Some((run, span)) = paragraph.take() {
            budget.charge_named(1 + size_of::<TextNode>(), what)?;
            push(
                budget,
                text,
                TextNode::Element {
                    tag: Spanned::derived("p".to_owned()),
                    attributes: Vec::new(),
                    children: vec![TextNode::Run(Spanned::new(run, span.clone()))],
                    span: Some(span),
                },
                what,
            )?;
        }
        Ok::<_, Error>(())
    };
    let (mut at, mut first) = (start, true);
    loop {
        let mut stop = at;
        while stop < end && bytes[stop] != b'\n' && bytes[stop] != b'\r' {
            stop += 1;
        }
        let mut from = at;
        while from < stop && space(bytes[from]) {
            from += 1;
        }
        if !first && from < stop && bytes[from] == b'*' {
            from += 1;
            if from < stop && bytes[from] == b' ' {
                from += 1;
            }
        }
        while from < stop && space(bytes[from]) {
            from += 1;
        }
        let mut to = stop;
        while to > from && space(bytes[to - 1]) {
            to -= 1;
        }
        if from == to {
            flush(&mut paragraph, &mut text, budget)?;
        } else if let Some((run, span)) = &mut paragraph {
            let old = run.capacity();
            let needed = run.len() + 1 + to - from;
            if needed > old {
                let capacity = needed.max(old.saturating_mul(2));
                budget.charge_named(capacity, what)?;
                run.try_reserve_exact(capacity - run.len())
                    .map_err(|error| Error::limit(format!("{what}: {error}")))?;
                budget.release(old);
            }
            run.push(' ');
            run.push_str(&source[from..to]);
            span.end = to;
        } else {
            budget.charge_named(to - from, what)?;
            paragraph = Some((source[from..to].to_owned(), from..to));
        }
        if stop >= end {
            break;
        }
        at = stop
            + if bytes[stop] == b'\r' && bytes.get(stop + 1) == Some(&b'\n') && stop + 1 < end {
                2
            } else {
                1
            };
        first = false;
    }
    flush(&mut paragraph, &mut text, budget)?;
    Ok(text)
}

struct PackageEntry {
    top: bool,
    id: Option<Spanned<String>>,
    title: Option<Spanned<String>>,
    residue: Vec<Member>,
    imports: Vec<Residue>,
    children: Vec<usize>,
}
struct ItemEntry {
    item: Item,
    /// The declared short name and the qualified name: the key is the first where no other item of the file has it.
    short: Option<Spanned<String>>,
    qualified: Option<String>,
    types: Vec<Member>,
    children: Vec<usize>,
    objective: bool,
    offset: usize,
    /// The names of `item.attributes`, to find a second declaration of one without a search.
    names: std::collections::HashSet<String>,
}
struct Reference {
    segments: Vec<String>,
    span: Range<usize>,
}
enum Relation {
    Satisfy {
        keyword: Range<usize>,
        target: Reference,
        by: Option<Reference>,
    },
    Objective {
        verifies: Vec<(Range<usize>, Reference)>,
    },
    Derivation {
        original: Reference,
        derived: Vec<(Range<usize>, Reference)>,
    },
    Dependency {
        refinement: bool,
        keyword: Range<usize>,
        client: Reference,
        supplier: Reference,
    },
}
struct Statement {
    span: Range<usize>,
    /// The namespace its references are written in.
    space: usize,
    /// The item whose body holds it: the satisfying part, the verification case.
    host: Option<usize>,
    root: bool,
    relation: Relation,
}
enum Entry {
    Package(PackageEntry),
    Item(Box<ItemEntry>),
    Opaque(Range<usize>),
    Statement(Statement),
}
struct Frame {
    owner: Option<usize>,
    at: usize,
    limit: usize,
    ctx: Ctx,
    space: usize,
    /// The qualified name of the namespace; empty for the root, `None` where an owner has no name.
    qualified: Option<String>,
}
struct Draft<'a> {
    rank: u8,
    place: usize,
    kind: Spanned<&'static str>,
    source: Spanned<&'a str>,
    target: Spanned<&'a str>,
    same: bool,
}
impl<'a> Draft<'a> {
    fn triple(&self) -> (u8, &'a str, &'a str) {
        (self.rank, self.source.value, self.target.value)
    }
}

fn reference(lexed: &Lexed<'_>, (from, to): Tokens, budget: &mut Budget<'_>) -> Result<Reference> {
    let indices = (from..to).step_by(2);
    let mut segments = Vec::new();
    let what = "SysML reference storage";
    let names = indices.clone().map(|index| lexed.text(index).len()).sum();
    budget.charge_named(names, what)?;
    reserve(budget, &mut segments, indices.len(), what)?;
    segments.extend(indices.map(|index| lexed.name_value(index)));
    Ok(Reference {
        segments,
        span: lexed.span(from, to),
    })
}
fn references(
    lexed: &Lexed<'_>,
    list: &References,
    budget: &mut Budget<'_>,
) -> Result<Vec<(Range<usize>, Reference)>> {
    let mut references = Vec::new();
    reserve(
        budget,
        &mut references,
        list.len,
        "SysML reference list storage",
    )?;
    for (keyword, tokens) in list.iter(lexed) {
        references.push((
            lexed.span(keyword, keyword + 1),
            reference(lexed, tokens, budget)?,
        ));
    }
    Ok(references)
}
/// One delimited member: its bytes and what the reader took it for.
pub(crate) type Members = Vec<(Range<usize>, &'static str, usize)>;
/// Read tokenized notation into the view.
pub(crate) fn view(lexed: &Lexed<'_>, limits: &Limits, cancel: &dyn Cancellation) -> Result<View> {
    view_with(lexed, limits, cancel, None)
}
/// As [`view`]; `members` receives every delimited member of every body that was read, in document order:
/// `package`, `import`, `documentation`, `item`, `attribute`, `relation` or `opaque`.
pub(crate) fn view_with(
    lexed: &Lexed<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mut members: Option<&mut Members>,
) -> Result<View> {
    let held = lexed.source.len()
        + lexed.tokens.capacity() * size_of::<lex::Token>()
        + lexed.pair.capacity() * size_of::<u32>();
    let mut budget = Budget::new(limits, cancel, held as u64)?;
    let (mut scope, mut arena, mut root, mut root_imports): (
        Scope,
        Vec<Entry>,
        Vec<usize>,
        Vec<Spanned<String>>,
    ) = (Scope::default(), Vec::new(), Vec::new(), Vec::new());
    budget.charge_named(
        size_of::<Space>() * 4 + size_of::<Frame>(),
        "SysML scope storage",
    )?;
    let root_space = scope.open(None, false);
    let mut frames = vec![Frame {
        owner: None,
        at: 0,
        limit: lexed.tokens.len(),
        ctx: Ctx::Root,
        space: root_space,
        qualified: Some(String::new()),
    }];
    let name_of = |index: Option<usize>| {
        index.map(|index| spanned(lexed.name_value(index), lexed.span(index, index + 1)))
    };
    let head_residue = |head: &Head, residue: &mut Vec<Member>, budget: &mut Budget<'_>| {
        let what = "SysML declaration residue storage";
        if let Some(index) = head.visibility {
            budget.charge_named("visibility".len() + lexed.text(index).len(), what)?;
            push(
                budget,
                residue,
                member(
                    "visibility",
                    Residue::String(spanned(lexed.text(index), lexed.span(index, index + 1))),
                ),
                what,
            )?;
        }
        if let Some(index) = head.is_abstract {
            budget.charge_named("abstract".len(), what)?;
            push(
                budget,
                residue,
                member(
                    "abstract",
                    Residue::Boolean(Spanned::new(true, lexed.span(index, index + 1))),
                ),
                what,
            )?;
        }
        Ok::<_, Error>(())
    };
    let private = |head: &Head| {
        head.visibility
            .is_some_and(|index| lexed.text(index) != "public")
    };
    // First pass: delimit and classify every member of every body this profile reads, without recursion.
    while let Some(frame) = frames.last_mut() {
        if frame.at >= frame.limit {
            frames.pop();
            continue;
        }
        check_cancel(cancel)?;
        let from = frame.at;
        let (end, class) = skim::member(lexed, from, frame.limit, frame.ctx)?;
        frame.at = end;
        let (owner, ctx, space, qualified) = (
            frame.owner,
            frame.ctx,
            frame.space,
            frame.qualified.as_deref(),
        );
        let span = lexed.span(from, end);
        let qualify = |name: Option<&str>| {
            let owner = qualified?;
            let name = escaped(name?)?;
            if owner.is_empty() {
                Some(name)
            } else {
                let mut path = String::with_capacity(owner.len() + 2 + name.len());
                path.push_str(owner);
                path.push_str("::");
                path.push_str(&name);
                Some(path)
            }
        };
        let mut pushed = None;
        let at = span.clone();
        let mut note = |role: &'static str, entry: usize, budget: &mut Budget<'_>| {
            if let Some(list) = members.as_deref_mut() {
                push(
                    budget,
                    list,
                    (at.clone(), role, entry),
                    "SysML member storage",
                )?;
            }
            Ok::<_, Error>(())
        };
        let entry = match class {
            Class::Import if matches!(ctx, Ctx::Item(_)) => {
                scope.spaces[space].blocked = true;
                Entry::Opaque(span)
            }
            Class::Import => {
                scope.spaces[space].blocked = true;
                let what = "SysML import storage";
                budget.charge_named(span.len() + end - from, what)?;
                let text = spanned(pretty(lexed, from, end), span);
                match owner {
                    Some(owner) => {
                        if let Entry::Package(package) = &mut arena[owner] {
                            push(
                                &mut budget,
                                &mut package.imports,
                                Residue::String(text),
                                what,
                            )?;
                        }
                    }
                    None => push(&mut budget, &mut root_imports, text, what)?,
                }
                note("import", usize::MAX, &mut budget)?;
                continue;
            }
            Class::Package { head, body } if ctx == Ctx::Root || head.name.is_some() => {
                budget.charge_named(
                    4 * (size_of::<Space>() + size_of::<Decl>())
                        + [head.short, head.name]
                            .into_iter()
                            .flatten()
                            .map(|n| 8 * lexed.text(n).len() + 128)
                            .sum::<usize>(),
                    "SysML scope storage",
                )?;
                let (short, name) = (name_of(head.short), name_of(head.name));
                let inner = scope.open(Some(space), false);
                scope.declare(
                    space,
                    Decl {
                        short: short.as_ref().map(|name| name.value.clone()),
                        name: name.as_ref().map(|name| name.value.clone()),
                        private: private(&head),
                        item: None,
                        space: Some(inner),
                    },
                );
                if let Some((start, close)) = body {
                    budget.charge_named(
                        qualified.map_or(0, str::len),
                        "SysML qualified name storage",
                    )?;
                    let own = qualify(
                        name.as_ref()
                            .or(short.as_ref())
                            .map(|name| name.value.as_str()),
                    );
                    pushed = Some(Frame {
                        owner: None,
                        at: start,
                        limit: close,
                        ctx: Ctx::Package,
                        space: inner,
                        qualified: own,
                    });
                }
                let mut residue = Vec::new();
                let top = ctx == Ctx::Root;
                if !top && let Some(short) = &short {
                    let what = "SysML declaration residue storage";
                    budget.charge_named("short_name".len(), what)?;
                    push(
                        &mut budget,
                        &mut residue,
                        member("short_name", Residue::String(short.clone())),
                        what,
                    )?;
                }
                head_residue(&head, &mut residue, &mut budget)?;
                Entry::Package(PackageEntry {
                    top,
                    id: if top { short } else { None },
                    title: name,
                    residue,
                    imports: Vec::new(),
                    children: Vec::new(),
                })
            }
            Class::Doc { comment } => {
                let token = lexed.span(comment, comment + 1);
                match owner.and_then(|owner| arena.get_mut(owner)) {
                    Some(Entry::Item(entry)) if entry.item.text.is_none() => {
                        entry.item.text = Some(doc_text(lexed.source, token, &mut budget)?);
                        note("documentation", usize::MAX, &mut budget)?;
                        continue;
                    }
                    _ => Entry::Opaque(span),
                }
            }
            Class::Item {
                kind,
                keywords,
                head,
                tail,
                body,
            } => {
                budget.charge_named(
                    size_of::<ItemEntry>()
                        + 4 * (size_of::<Space>() + size_of::<Decl>())
                        + qualified.map_or(0, |q| 3 * q.len())
                        + kind.name().len()
                        + [head.short, head.name]
                            .into_iter()
                            .flatten()
                            .map(|n| 12 * lexed.text(n).len() + 128)
                            .sum::<usize>(),
                    "SysML view storage",
                )?;
                let (short, name) = (name_of(head.short), name_of(head.name));
                let own = qualify(
                    name.as_ref()
                        .or(short.as_ref())
                        .map(|name| name.value.as_str()),
                );
                let key = match &short {
                    Some(short) => Some(short.clone()),
                    None => own.clone().map(Spanned::derived),
                };
                match key.filter(|key| !key.value.is_empty()) {
                    None => {
                        scope.spaces[space].blocked = true;
                        Entry::Opaque(span)
                    }
                    Some(key) => {
                        let inner = scope.open(Some(space), true);
                        scope.spaces[inner].blocked = tail.is_some();
                        scope.declare(
                            space,
                            Decl {
                                short: short.as_ref().map(|name| name.value.clone()),
                                name: name.as_ref().map(|name| name.value.clone()),
                                private: private(&head),
                                item: Some(arena.len()),
                                space: Some(inner),
                            },
                        );
                        if let Some((start, close)) = body {
                            pushed = Some(Frame {
                                owner: None,
                                at: start,
                                limit: close,
                                ctx: Ctx::Item(kind),
                                space: inner,
                                qualified: own.clone(),
                            });
                        }
                        let mut residue = Vec::new();
                        if short.is_none() {
                            let what = "SysML declaration residue storage";
                            budget.charge_named("key".len() + "qualified-name".len(), what)?;
                            push(
                                &mut budget,
                                &mut residue,
                                member(
                                    "key",
                                    Residue::String(Spanned::derived("qualified-name".to_owned())),
                                ),
                                what,
                            )?;
                        }
                        head_residue(&head, &mut residue, &mut budget)?;
                        if let Some((start, stop)) = tail {
                            let what = "SysML specialization storage";
                            budget.charge_named(
                                "specialization".len()
                                    + lexed.span(start, stop).len()
                                    + (stop - start),
                                what,
                            )?;
                            push(
                                &mut budget,
                                &mut residue,
                                member(
                                    "specialization",
                                    Residue::String(spanned(
                                        pretty(lexed, start, stop),
                                        lexed.span(start, stop),
                                    )),
                                ),
                                what,
                            )?;
                        }
                        let item = Item {
                            id: key,
                            kind: Some(spanned(kind.name(), lexed.span(keywords.0, keywords.1))),
                            title: name.map(Title::Plain),
                            text: None,
                            attributes: Vec::new(),
                            residue,
                        };
                        Entry::Item(Box::new(ItemEntry {
                            names: std::collections::HashSet::new(),
                            item,
                            short,
                            qualified: own,
                            types: Vec::new(),
                            children: Vec::new(),
                            objective: false,
                            offset: span.start,
                        }))
                    }
                }
            }
            Class::Attribute {
                name,
                declared,
                value,
                literal,
            } => {
                let name_bytes = lexed.text(name).len();
                budget.charge_named(name_bytes, "SysML attribute storage")?;
                let text = lexed.name_value(name);
                match owner.and_then(|owner| arena.get_mut(owner)) {
                    Some(Entry::Item(entry)) if !entry.names.contains(&text) => {
                        let (start, stop) = value;
                        let at = lexed.span(start, stop);
                        let bytes = match literal {
                            Literal::String => at.len() - 2,
                            Literal::Integer | Literal::Real => {
                                (start..stop).map(|i| lexed.text(i).len()).sum()
                            }
                            Literal::Boolean(_) => 0,
                        };
                        budget.charge_named(
                            bytes + text.len() * 3 + size_of::<Decl>() + 128,
                            "SysML attribute storage",
                        )?;
                        let value = match literal {
                            Literal::String => {
                                let raw = lexed.text(start);
                                Value::String(spanned(lex::unescape(&raw[1..raw.len() - 1]), at))
                            }
                            Literal::Integer | Literal::Real => {
                                let mut number = String::with_capacity(bytes);
                                number.extend((start..stop).map(|i| lexed.text(i)));
                                let number = spanned(number, at);
                                if literal == Literal::Integer {
                                    Value::Integer(number)
                                } else {
                                    Value::Real(number)
                                }
                            }
                            Literal::Boolean(value) => Value::Boolean(Spanned::new(value, at)),
                        };
                        if let Some((start, stop)) = declared {
                            let what = "SysML attribute type storage";
                            budget.charge_named(
                                text.len() + lexed.span(start, stop).len() + stop - start,
                                what,
                            )?;
                            let spelling = pretty(lexed, start, stop);
                            push(
                                &mut budget,
                                &mut entry.types,
                                member(
                                    &text,
                                    Residue::String(spanned(spelling, lexed.span(start, stop))),
                                ),
                                what,
                            )?;
                        }
                        scope.declare(
                            space,
                            Decl {
                                short: None,
                                name: Some(text.clone()),
                                private: false,
                                item: None,
                                space: None,
                            },
                        );
                        entry.names.insert(text.clone());
                        push(
                            &mut budget,
                            &mut entry.item.attributes,
                            Attribute {
                                name: spanned(text, lexed.span(name, name + 1)),
                                value,
                            },
                            "SysML attribute storage",
                        )?;
                        note("attribute", usize::MAX, &mut budget)?;
                        continue;
                    }
                    _ => {
                        drop(text);
                        budget.release(name_bytes);
                        scope.spaces[space].blocked = true;
                        Entry::Opaque(span)
                    }
                }
            }
            Class::Satisfy {
                keyword,
                target,
                by,
            } => {
                let host = match (owner.map(|owner| &arena[owner]), ctx) {
                    (Some(Entry::Item(_)), Ctx::Item(kind)) if kind.part() => owner,
                    _ => None,
                };
                if by.is_none() && host.is_none() {
                    scope.spaces[space].blocked = true;
                    Entry::Opaque(span)
                } else {
                    let relation = Relation::Satisfy {
                        keyword: lexed.span(keyword, keyword + 1),
                        target: reference(lexed, target, &mut budget)?,
                        by: by
                            .map(|tokens| reference(lexed, tokens, &mut budget))
                            .transpose()?,
                    };
                    Entry::Statement(Statement {
                        span,
                        space,
                        host,
                        root: ctx == Ctx::Root,
                        relation,
                    })
                }
            }
            Class::Objective { verifies } => match owner.map(|owner| &mut arena[owner]) {
                Some(Entry::Item(entry)) if !entry.objective => {
                    entry.objective = true;
                    let host = owner;
                    // The objective is a requirement usage of its own: its references are written in its namespace (KerML 8.2.3.5.2).
                    budget.charge_named(4 * size_of::<Space>(), "SysML scope storage")?;
                    let inner = scope.open(Some(space), true);
                    let relation = Relation::Objective {
                        verifies: references(lexed, &verifies, &mut budget)?,
                    };
                    Entry::Statement(Statement {
                        span,
                        space: inner,
                        host,
                        root: false,
                        relation,
                    })
                }
                _ => {
                    scope.spaces[space].blocked = true;
                    Entry::Opaque(span)
                }
            },
            Class::Derivation { original, derived } => {
                let relation = Relation::Derivation {
                    original: reference(lexed, original, &mut budget)?,
                    derived: references(lexed, &derived, &mut budget)?,
                };
                Entry::Statement(Statement {
                    span,
                    space,
                    host: None,
                    root: ctx == Ctx::Root,
                    relation,
                })
            }
            Class::Dependency {
                refinement,
                keyword,
                client,
                supplier,
            } => {
                let relation = Relation::Dependency {
                    refinement,
                    keyword: lexed.span(keyword, keyword + 1),
                    client: reference(lexed, client, &mut budget)?,
                    supplier: reference(lexed, supplier, &mut budget)?,
                };
                Entry::Statement(Statement {
                    span,
                    space,
                    host: None,
                    root: ctx == Ctx::Root,
                    relation,
                })
            }
            Class::Package { .. } => {
                scope.spaces[space].blocked = true;
                Entry::Opaque(span)
            }
            Class::Opaque { blocking } => {
                scope.spaces[space].blocked |= blocking;
                Entry::Opaque(span)
            }
        };
        let index = arena.len();
        note(
            match &entry {
                Entry::Package(_) => "package",
                Entry::Item(_) => "item",
                Entry::Opaque(_) => "opaque",
                Entry::Statement(_) => "relation",
            },
            index,
            &mut budget,
        )?;
        push(&mut budget, &mut arena, entry, "SysML arena storage")?;
        let list = match owner.and_then(|owner| arena.get_mut(owner)) {
            Some(Entry::Package(package)) => &mut package.children,
            Some(Entry::Item(item)) => &mut item.children,
            _ => &mut root,
        };
        push(&mut budget, list, index, "SysML child storage")?;
        if let Some(mut frame) = pushed {
            frame.owner = Some(index);
            push(&mut budget, &mut frames, frame, "SysML scope storage")?;
        }
    }
    // A short name is unique in its namespace, not in a file (KerML 7.2.5.2): an item whose short name another item
    // of the file has is keyed by its qualified name and keeps the short name as residue. Two items with one key
    // remain, and only then: two members of one namespace with one name, or a short name that is another item's
    // qualified name.
    let mut shorts: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &arena {
        if let Entry::Item(entry) = entry
            && let Some(short) = &entry.short
        {
            *shorts.entry(short.value.clone()).or_default() += 1;
        }
    }
    for entry in &mut arena {
        let Entry::Item(entry) = entry else { continue };
        let Some(short) = entry.short.take().filter(|short| shorts[&short.value] > 1) else {
            continue;
        };
        let Some(qualified) = entry.qualified.take() else {
            return Err(Error::invalid("sysml_item_key", format!("the short name {} names two items and this one has no qualified name to tell it apart: an owner has no name", short.value)).at(entry.offset));
        };
        let what = "SysML declaration residue storage";
        budget.charge_named(
            "short_name".len() + "key".len() + "qualified-name".len(),
            what,
        )?;
        let capacity = entry.item.residue.len() + 2;
        reserve(&mut budget, &mut entry.item.residue, capacity, what)?;
        entry.item.id = Spanned::derived(qualified);
        entry.item.residue.splice(
            0..0,
            [
                member(
                    "key",
                    Residue::String(Spanned::derived("qualified-name".to_owned())),
                ),
                member("short_name", Residue::String(short)),
            ],
        );
    }
    let key_at = |index: usize| match &arena[index] {
        Entry::Item(entry) => entry.item.id.value.as_str(),
        _ => "",
    };
    let mut keys = BTreeSet::new();
    for entry in &arena {
        if let Entry::Item(entry) = entry
            && !keys.insert(entry.item.id.value.as_str())
        {
            return Err(Error::invalid(
                "sysml_item_key",
                format!("two items have the key {}", entry.item.id.value),
            )
            .at(entry.offset));
        }
    }
    drop(keys);
    // Second pass: every relation statement resolves completely or stays an opaque unit.
    let resolve = |space: usize, reference: &Reference, feature: bool| {
        scope
            .resolve(space, &reference.segments, feature)
            .and_then(|decl| decl.item.map(|index| (index, decl)))
    };
    let item = |space: usize, reference: &Reference| resolve(space, reference, true);
    let key =
        |index: usize, reference: &Reference| Spanned::new(key_at(index), reference.span.clone());
    let word = |kind, span: &Range<usize>| Spanned::new(kind, span.clone());
    let what = "SysML statement storage";
    let mut drafts: Vec<Option<Vec<Draft<'_>>>> = Vec::new();
    reserve(&mut budget, &mut drafts, arena.len(), what)?;
    for entry in &arena {
        check_cancel(cancel)?;
        let Entry::Statement(statement) = entry else {
            drafts.push(None);
            continue;
        };
        let host = || {
            statement
                .host
                .map(|index| (Spanned::derived(key_at(index)), index))
        };
        let mut found = Vec::new();
        let capacity = match &statement.relation {
            Relation::Objective { verifies } => verifies.len(),
            Relation::Derivation { derived, .. } => derived.len(),
            _ => 1,
        };
        reserve(&mut budget, &mut found, capacity, what)?;
        let resolved = (|| {
            match &statement.relation {
                Relation::Satisfy {
                    keyword,
                    target,
                    by,
                } => {
                    let (target_index, requirement) = item(statement.space, target)?;
                    let (source, place) = match by {
                        None => host()?,
                        Some(by) => {
                            // The satisfying feature is written inside the satisfy usage, which subsets the requirement and so
                            // inherits its members (SysML 8.2.2.21.2, KerML 8.2.3.5.2): certain only where the requirement's
                            // body was read whole and owns no member of that name.
                            let inherited = requirement.space?;
                            if scope.spaces[inherited].blocked
                                || !matches!(scope.owned(inherited, &by.segments[0]), Ok(None))
                            {
                                return None;
                            }
                            let (source_index, _) = item(statement.space, by)?;
                            (key(source_index, by), source_index)
                        }
                    };
                    found.push(Draft {
                        rank: 0,
                        place,
                        kind: word(LINK_TYPES[0], keyword),
                        source,
                        target: key(target_index, target),
                        same: false,
                    });
                }
                Relation::Objective { verifies } => {
                    let (source, place) = host()?;
                    for (keyword, target) in verifies {
                        found.push(Draft {
                            rank: 1,
                            place,
                            kind: word(LINK_TYPES[1], keyword),
                            source: source.clone(),
                            target: key(item(statement.space, target)?.0, target),
                            same: false,
                        });
                    }
                }
                Relation::Derivation { original, derived } => {
                    let (origin, _) = item(statement.space, original)?;
                    for (index, (keyword, source)) in derived.iter().enumerate() {
                        let target = if index == 0 {
                            key(origin, original)
                        } else {
                            Spanned::derived(key_at(origin))
                        };
                        found.push(Draft {
                            rank: 2,
                            place: 0,
                            kind: word(LINK_TYPES[2], keyword),
                            source: key(item(statement.space, source)?.0, source),
                            target,
                            same: index > 0,
                        });
                    }
                }
                Relation::Dependency {
                    refinement,
                    keyword,
                    client,
                    supplier,
                } => {
                    let (rank, kind) = if *refinement {
                        (3, LINK_TYPES[3])
                    } else {
                        (4, LINK_TYPES[4])
                    };
                    // The ends of a dependency are elements of any kind: a qualified name may go into a definition or usage.
                    found.push(Draft {
                        rank,
                        place: 0,
                        kind: word(kind, keyword),
                        source: key(resolve(statement.space, client, false)?.0, client),
                        target: key(resolve(statement.space, supplier, false)?.0, supplier),
                        same: false,
                    });
                }
            }
            Some(())
        })();
        if resolved.is_none() {
            let bytes = found.capacity() * size_of::<Draft<'_>>();
            drop(found);
            budget.release(bytes);
            drafts.push(None);
            continue;
        }
        drafts.push(Some(found));
    }
    // The view names a link by type, source and target: statements that state one triple twice all stay opaque.
    let mut triples = Vec::new();
    let total = drafts.iter().flatten().map(Vec::len).sum();
    reserve(&mut budget, &mut triples, total, what)?;
    for (index, found) in drafts.iter().enumerate() {
        triples.extend(found.iter().flatten().map(|draft| (draft.triple(), index)));
    }
    triples.sort_unstable();
    for (&(left, first), &(right, second)) in triples.iter().zip(triples.iter().skip(1)) {
        if left == right {
            for index in [first, second] {
                if let Some(discarded) = drafts.get_mut(index).and_then(Option::take) {
                    let bytes = discarded.capacity() * size_of::<Draft<'_>>();
                    drop(discarded);
                    budget.release(bytes);
                }
            }
        }
    }
    let bytes = triples.capacity() * size_of::<((u8, &str, &str), usize)>();
    drop(triples);
    budget.release(bytes);
    let (mut links, mut carriers) = (Vec::<(usize, Draft<'_>)>::new(), [false; 2]);
    let total = drafts.iter().flatten().map(Vec::len).sum();
    reserve(&mut budget, &mut links, total, what)?;
    let mut recognized = Vec::new();
    reserve(&mut budget, &mut recognized, drafts.len(), what)?;
    for (entry, found) in arena.iter().zip(&mut drafts) {
        let Some(resolved) = found.take() else {
            recognized.push(false);
            continue;
        };
        if let Entry::Statement(statement) = entry {
            if statement.root && matches!(statement.relation, Relation::Derivation { .. }) {
                carriers[0] = true;
            }
            if statement.root
                && matches!(
                    statement.relation,
                    Relation::Dependency {
                        refinement: true,
                        ..
                    }
                )
            {
                carriers[1] = true;
            }
        }
        let bytes = resolved.capacity() * size_of::<Draft<'_>>();
        for draft in resolved {
            links.push((links.len(), draft));
        }
        budget.release(bytes);
        recognized.push(true);
    }
    let bytes = drafts.capacity() * size_of::<Option<Vec<Draft<'_>>>>();
    drop(drafts);
    budget.release(bytes);
    // Link order is independent of where a statement stands: by type, then for satisfy and verify by the
    // source item, then as written. The canonical spelling moves statements, so their place is spelling.
    links.sort_unstable_by_key(|(sequence, draft)| (draft.rank, draft.place, *sequence));
    for (_, role, entry) in members.iter_mut().flat_map(|list| list.iter_mut()) {
        if *role == "relation" && recognized.get(*entry) == Some(&false) {
            *role = "opaque";
        }
    }
    let mut view = View::default();
    reserve(&mut budget, &mut view.links, total, what)?;
    let owned = |span: Spanned<&str>| Spanned {
        value: span.value.to_owned(),
        span: span.span,
    };
    let bytes = links.capacity() * size_of::<(usize, Draft<'_>)>();
    for (_, draft) in links {
        budget.charge_named(
            draft.kind.value.len() + draft.source.value.len() + draft.target.value.len(),
            "SysML link storage",
        )?;
        let residue = if draft.same {
            budget.charge_named(
                size_of::<Member>() + "same_connection".len(),
                "SysML link storage",
            )?;
            vec![member(
                "same_connection",
                Residue::Boolean(Spanned::derived(true)),
            )]
        } else {
            Vec::new()
        };
        view.links.push(Link {
            kind: owned(draft.kind),
            source: owned(draft.source),
            target: owned(draft.target),
            condition: None,
            residue,
        });
    }
    budget.release(bytes);
    // Outline nodes bottom-up: a child always has a higher index than its owner.
    let outline_bytes = arena.len() * (size_of::<Option<Vec<Node>>>() + size_of::<Option<Node>>());
    budget.charge_named(outline_bytes, "SysML outline scratch storage")?;
    let mut built: Vec<Option<Vec<Node>>> = (0..arena.len()).map(|_| None).collect();
    let mut nodes: Vec<Option<Node>> = (0..arena.len()).map(|_| None).collect();
    let opaque = |span: &Range<usize>, budget: &mut Budget<'_>| {
        budget.charge_named(span.len(), "SysML opaque storage")?;
        Ok::<_, Error>(Node {
            content: Content::Opaque(spanned(&lexed.source[span.clone()], span.clone())),
            outline: Vec::new(),
            residue: Vec::new(),
        })
    };
    let children = |list: &[usize], nodes: &mut [Option<Node>], budget: &mut Budget<'_>| {
        let count = list
            .iter()
            .filter(|&&child| nodes.get(child).is_some_and(Option::is_some))
            .count();
        let mut outline = Vec::new();
        reserve(budget, &mut outline, count, "SysML child outline storage")?;
        for &child in list {
            if let Some(node) = nodes.get_mut(child).and_then(Option::take) {
                outline.push(node);
            }
        }
        Ok::<_, Error>(outline)
    };
    for (index, ((entry, built), recognized)) in arena
        .iter_mut()
        .zip(&mut built)
        .zip(recognized)
        .enumerate()
        .rev()
    {
        check_cancel(cancel)?;
        let node = match entry {
            Entry::Opaque(span) => Some(opaque(span, &mut budget)?),
            Entry::Statement(statement) if !recognized => {
                Some(opaque(&statement.span, &mut budget)?)
            }
            Entry::Statement(_) => None,
            Entry::Item(entry) => {
                budget.charge_named(entry.item.id.value.len(), "SysML outline storage")?;
                let outline = children(&entry.children, &mut nodes, &mut budget)?;
                Some(Node {
                    content: Content::Item(Spanned::derived(entry.item.id.value.clone())),
                    outline,
                    residue: Vec::new(),
                })
            }
            Entry::Package(package) => {
                let outline = children(&package.children, &mut nodes, &mut budget)?;
                if !package.imports.is_empty() {
                    let what = "SysML declaration residue storage";
                    budget.charge_named("imports".len(), what)?;
                    push(
                        &mut budget,
                        &mut package.residue,
                        member(
                            "imports",
                            Residue::List(std::mem::take(&mut package.imports)),
                        ),
                        what,
                    )?;
                }
                if package.top {
                    *built = Some(outline);
                    None
                } else {
                    let text = package
                        .title
                        .take()
                        .unwrap_or_else(|| Spanned::derived(String::new()));
                    Some(Node {
                        content: Content::Heading { text, label: None },
                        outline,
                        residue: std::mem::take(&mut package.residue),
                    })
                }
            }
        };
        if let Some(slot) = nodes.get_mut(index) {
            *slot = node;
        }
    }
    // Documents: each top-level package; members that stand outside every package form a document marked `root`.
    let mut loose: Vec<Node> = Vec::new();
    let flush = |loose: &mut Vec<Node>, view: &mut View, budget: &mut Budget<'_>| {
        if !loose.is_empty() {
            let mut residue = Vec::new();
            reserve(
                budget,
                &mut residue,
                1,
                "SysML root document residue storage",
            )?;
            budget.charge_named("root".len(), "SysML root document residue name")?;
            residue.push(member("root", Residue::Boolean(Spanned::derived(true))));
            push(
                budget,
                &mut view.documents,
                Document {
                    outline: std::mem::take(loose),
                    residue,
                    ..Document::default()
                },
                "SysML root document storage",
            )?;
        }
        Ok::<_, Error>(())
    };
    let root_bytes = root.capacity() * size_of::<usize>();
    for index in root {
        if let (Entry::Package(package), Some(outline)) = (&mut arena[index], built[index].take()) {
            flush(&mut loose, &mut view, &mut budget)?;
            push(
                &mut budget,
                &mut view.documents,
                Document {
                    id: package.id.take(),
                    title: package.title.take(),
                    kind: None,
                    outline,
                    residue: std::mem::take(&mut package.residue),
                },
                "SysML package document storage",
            )?;
        } else if let Some(node) = nodes[index].take() {
            push(&mut budget, &mut loose, node, "SysML loose outline storage")?;
        }
    }
    drop((built, nodes));
    budget.release(root_bytes + outline_bytes);
    flush(&mut loose, &mut view, &mut budget)?;
    let items = arena
        .iter()
        .filter(|entry| matches!(entry, Entry::Item(_)))
        .count();
    reserve(&mut budget, &mut view.items, items, "SysML item storage")?;
    let arena_bytes = arena.capacity() * size_of::<Entry>();
    for entry in arena {
        if let Entry::Item(entry) = entry {
            let mut item = entry.item;
            if !entry.types.is_empty() {
                let what = "SysML declaration residue storage";
                budget.charge_named("attribute_types".len(), what)?;
                push(
                    &mut budget,
                    &mut item.residue,
                    member("attribute_types", Residue::Map(entry.types)),
                    what,
                )?;
            }
            view.items.push(item);
        }
    }
    budget.release(arena_bytes);
    // A library import the canonical spelling wrote beside its statements is their carrier, not residue.
    for (carrier, text) in carriers
        .into_iter()
        .zip([DERIVATION_IMPORT, REFINEMENT_IMPORT])
    {
        if let Some(found) = root_imports
            .iter()
            .rposition(|import| carrier && import.value == text)
        {
            root_imports.remove(found);
        }
    }
    if !root_imports.is_empty() {
        let mut imports = Vec::new();
        reserve(
            &mut budget,
            &mut imports,
            root_imports.len(),
            "SysML view residue import list storage",
        )?;
        budget.charge_named("imports".len(), "SysML view residue name")?;
        reserve(
            &mut budget,
            &mut view.residue,
            1,
            "SysML view residue storage",
        )?;
        let root_import_bytes = root_imports.capacity() * size_of::<Spanned<String>>();
        for import in root_imports {
            imports.push(Residue::String(import));
        }
        budget.release(root_import_bytes);
        view.residue.push(member("imports", Residue::List(imports)));
    }
    Ok(view)
}
/// Whether a token of an opaque unit names a construct that may own or relate requirements (design 4.4).
pub(crate) fn hides_requirement(text: &str) -> bool {
    let limits = Limits::bounded();
    lex::lex(
        text.as_bytes(),
        &limits,
        &regen_core::NeverCancel,
        |_, _| Ok(()),
    )
    .is_ok_and(|lexed| {
        (0..lexed.tokens.len()).any(|index| match lexed.tokens[index].kind {
            Kind::Keyword => matches!(
                lexed.text(index),
                "requirement" | "satisfy" | "verify" | "verification" | "concern"
            ),
            Kind::Name => {
                matches!(lexed.text(index), "derivation" | "original" | "derive")
                    && index > 0
                    && lexed.symbol(index - 1, "#")
            }
            _ => false,
        })
    })
}
