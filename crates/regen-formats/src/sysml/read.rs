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
use super::skim::{self, Class, Ctx, Head, Literal, Tokens};
use crate::requirements::view::*;
use crate::source::{Budget, check_cancel};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::BTreeMap;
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
/// The body of a documentation comment as paragraphs. The comment text is processed as KerML 8.2.3.3.2,
/// note 1, prescribes; a paragraph is a run of lines that are not blank, each trimmed and joined by one
/// space, so line wrapping is spelling.
pub(crate) fn doc_text(source: &str, token: Range<usize>) -> Text {
    let (bytes, start, end) = (source.as_bytes(), token.start + 2, token.end - 2);
    let space = |byte: u8| matches!(byte, b' ' | b'\t' | b'\x0c');
    let (mut text, mut paragraph): (Text, Option<(String, Range<usize>)>) = (Vec::new(), None);
    let flush = |paragraph: &mut Option<(String, Range<usize>)>, text: &mut Text| {
        if let Some((run, span)) = paragraph.take() {
            text.push(TextNode::Element {
                tag: Spanned::derived("p".to_owned()),
                attributes: Vec::new(),
                children: vec![TextNode::Run(Spanned::new(run, span.clone()))],
                span: Some(span),
            });
        }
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
            flush(&mut paragraph, &mut text);
        } else if let Some((run, span)) = &mut paragraph {
            run.push(' ');
            run.push_str(&source[from..to]);
            span.end = to;
        } else {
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
    flush(&mut paragraph, &mut text);
    text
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
struct Draft {
    rank: u8,
    kind: Spanned<String>,
    source: Spanned<String>,
    target: Spanned<String>,
    same: bool,
}

fn reference(lexed: &Lexed<'_>, (from, to): Tokens) -> Reference {
    Reference {
        segments: (from..to)
            .step_by(2)
            .map(|index| lexed.name_value(index))
            .collect(),
        span: lexed.span(from, to),
    }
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
    let mut budget = Budget::new(limits, cancel, lexed.source.len() as u64)?;
    let (mut scope, mut arena, mut root, mut root_imports): (
        Scope,
        Vec<Entry>,
        Vec<usize>,
        Vec<Spanned<String>>,
    ) = (Scope::default(), Vec::new(), Vec::new(), Vec::new());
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
    let head_residue = |head: &Head| {
        let mut residue = Vec::new();
        if let Some(index) = head.visibility {
            residue.push(member(
                "visibility",
                Residue::String(spanned(lexed.text(index), lexed.span(index, index + 1))),
            ));
        }
        if let Some(index) = head.is_abstract {
            residue.push(member(
                "abstract",
                Residue::Boolean(Spanned::new(true, lexed.span(index, index + 1))),
            ));
        }
        residue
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
        budget.charge(192)?;
        let from = frame.at;
        let (end, class) = skim::member(lexed, from, frame.limit, frame.ctx)?;
        frame.at = end;
        let (owner, ctx, space, qualified) =
            (frame.owner, frame.ctx, frame.space, frame.qualified.clone());
        let span = lexed.span(from, end);
        let qualify = |name: Option<&str>| match (&qualified, name.and_then(escaped)) {
            (Some(owner), Some(name)) if owner.is_empty() => Some(name),
            (Some(owner), Some(name)) => Some(format!("{owner}::{name}")),
            _ => None,
        };
        let mut pushed = None;
        let at = span.clone();
        let mut note = |role: &'static str, entry: usize| {
            if let Some(list) = members.as_deref_mut() {
                list.push((at.clone(), role, entry));
            }
        };
        let entry = match class {
            Class::Import if matches!(ctx, Ctx::Item(_)) => {
                scope.spaces[space].blocked = true;
                Entry::Opaque(span)
            }
            Class::Import => {
                scope.spaces[space].blocked = true;
                let text = spanned(pretty(lexed, from, end), span);
                match owner {
                    Some(owner) => {
                        if let Entry::Package(package) = &mut arena[owner] {
                            package.imports.push(Residue::String(text));
                        }
                    }
                    None => root_imports.push(text),
                }
                note("import", usize::MAX);
                continue;
            }
            Class::Package { head, body } if ctx == Ctx::Root || head.name.is_some() => {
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
                let own = qualify(
                    name.as_ref()
                        .or(short.as_ref())
                        .map(|name| name.value.as_str()),
                );
                if let Some((start, close)) = body {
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
                    residue.push(member("short_name", Residue::String(short.clone())));
                }
                residue.extend(head_residue(&head));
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
                match owner.map(|owner| &mut arena[owner]) {
                    Some(Entry::Item(entry)) if entry.item.text.is_none() => {
                        entry.item.text = Some(doc_text(lexed.source, token));
                        note("documentation", usize::MAX);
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
                            residue.push(member(
                                "key",
                                Residue::String(Spanned::derived("qualified-name".to_owned())),
                            ));
                        }
                        residue.extend(head_residue(&head));
                        if let Some((start, stop)) = tail {
                            residue.push(member(
                                "specialization",
                                Residue::String(spanned(
                                    pretty(lexed, start, stop),
                                    lexed.span(start, stop),
                                )),
                            ));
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
                let text = lexed.name_value(name);
                match owner.map(|owner| &mut arena[owner]) {
                    Some(Entry::Item(entry))
                        if entry
                            .item
                            .attributes
                            .iter()
                            .all(|attribute| attribute.name.value != text) =>
                    {
                        let at = lexed.span(value.0, value.1);
                        let value = match literal {
                            Literal::String(value) => Value::String(Spanned::new(value, at)),
                            Literal::Integer(value) => Value::Integer(Spanned::new(value, at)),
                            Literal::Real(value) => Value::Real(Spanned::new(value, at)),
                            Literal::Boolean(value) => Value::Boolean(Spanned::new(value, at)),
                        };
                        if let Some((start, stop)) = declared {
                            entry.types.push(member(
                                &text,
                                Residue::String(spanned(
                                    pretty(lexed, start, stop),
                                    lexed.span(start, stop),
                                )),
                            ));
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
                        entry.item.attributes.push(Attribute {
                            name: spanned(text, lexed.span(name, name + 1)),
                            value,
                        });
                        note("attribute", usize::MAX);
                        continue;
                    }
                    _ => {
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
                        target: reference(lexed, target),
                        by: by.map(|by| reference(lexed, by)),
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
                    let inner = scope.open(Some(space), true);
                    let relation = Relation::Objective {
                        verifies: verifies
                            .into_iter()
                            .map(|(keyword, tokens)| {
                                (lexed.span(keyword, keyword + 1), reference(lexed, tokens))
                            })
                            .collect(),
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
                    original: reference(lexed, original),
                    derived: derived
                        .into_iter()
                        .map(|(keyword, tokens)| {
                            (lexed.span(keyword, keyword + 1), reference(lexed, tokens))
                        })
                        .collect(),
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
                    client: reference(lexed, client),
                    supplier: reference(lexed, supplier),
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
        );
        budget.push(&mut arena, entry)?;
        match owner.map(|owner| &mut arena[owner]) {
            Some(Entry::Package(package)) => package.children.push(index),
            Some(Entry::Item(item)) => item.children.push(index),
            _ => root.push(index),
        }
        if let Some(mut frame) = pushed {
            frame.owner = Some(index);
            frames.push(frame);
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
        let Some(qualified) = entry.qualified.clone() else {
            return Err(Error::invalid("sysml_item_key", format!("the short name {} names two items and this one has no qualified name to tell it apart: an owner has no name", short.value)).at(entry.offset));
        };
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
        Entry::Item(entry) => entry.item.id.value.clone(),
        _ => String::new(),
    };
    // Item keys, in document order.
    let mut ordinal: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &arena {
        if let Entry::Item(entry) = entry {
            let next = ordinal.len();
            if ordinal.insert(entry.item.id.value.clone(), next).is_some() {
                return Err(Error::invalid(
                    "sysml_item_key",
                    format!("two items have the key {}", entry.item.id.value),
                )
                .at(entry.offset));
            }
        }
    }
    // Second pass: every relation statement resolves completely or stays an opaque unit.
    let resolve = |space: usize, reference: &Reference, feature: bool| {
        scope
            .resolve(space, &reference.segments, feature)
            .filter(|decl| decl.item.is_some())
    };
    let item = |space: usize, reference: &Reference| resolve(space, reference, true);
    let key = |decl: &Decl, reference: &Reference| {
        spanned(
            decl.item.map(key_at).unwrap_or_default(),
            reference.span.clone(),
        )
    };
    let word = |rank: usize, span: &Range<usize>| spanned(LINK_TYPES[rank], span.clone());
    let mut drafts: Vec<Option<Vec<Draft>>> = Vec::with_capacity(arena.len());
    let mut count: BTreeMap<(u8, String, String), usize> = BTreeMap::new();
    for entry in &arena {
        check_cancel(cancel)?;
        let Entry::Statement(statement) = entry else {
            drafts.push(None);
            continue;
        };
        let host = || statement.host.map(|index| Spanned::derived(key_at(index)));
        let found = (|| {
            Some(match &statement.relation {
                Relation::Satisfy {
                    keyword,
                    target,
                    by,
                } => {
                    let requirement = item(statement.space, target)?;
                    let source = match by {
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
                            key(item(statement.space, by)?, by)
                        }
                    };
                    vec![Draft {
                        rank: 0,
                        kind: word(0, keyword),
                        source,
                        target: key(requirement, target),
                        same: false,
                    }]
                }
                Relation::Objective { verifies } => {
                    let mut links = Vec::new();
                    for (keyword, target) in verifies {
                        links.push(Draft {
                            rank: 1,
                            kind: word(1, keyword),
                            source: host()?,
                            target: key(item(statement.space, target)?, target),
                            same: false,
                        });
                    }
                    links
                }
                Relation::Derivation { original, derived } => {
                    let origin = item(statement.space, original)?;
                    let mut links = Vec::new();
                    for (index, (keyword, source)) in derived.iter().enumerate() {
                        let target = if index == 0 {
                            key(origin, original)
                        } else {
                            Spanned::derived(origin.item.map(key_at).unwrap_or_default())
                        };
                        links.push(Draft {
                            rank: 2,
                            kind: word(2, keyword),
                            source: key(item(statement.space, source)?, source),
                            target,
                            same: index > 0,
                        });
                    }
                    links
                }
                Relation::Dependency {
                    refinement,
                    keyword,
                    client,
                    supplier,
                } => {
                    let rank = if *refinement { 3 } else { 4 };
                    // The ends of a dependency are elements of any kind: a qualified name may go into a definition or usage.
                    vec![Draft {
                        rank: rank as u8,
                        kind: word(rank, keyword),
                        source: key(resolve(statement.space, client, false)?, client),
                        target: key(resolve(statement.space, supplier, false)?, supplier),
                        same: false,
                    }]
                }
            })
        })();
        for draft in found.iter().flatten() {
            *count
                .entry((
                    draft.rank,
                    draft.source.value.clone(),
                    draft.target.value.clone(),
                ))
                .or_default() += 1;
        }
        drafts.push(found);
    }
    // The view names a link by type, source and target: statements that state one triple twice all stay opaque.
    for found in &mut drafts {
        if found.iter().flatten().any(|draft| {
            count[&(
                draft.rank,
                draft.source.value.clone(),
                draft.target.value.clone(),
            )] > 1
        }) {
            *found = None;
        }
    }
    let (mut links, mut carriers) = (Vec::<(u8, usize, usize, Draft)>::new(), [false; 2]);
    for index in 0..drafts.len() {
        let Some(found) = drafts[index].take() else {
            continue;
        };
        if let Entry::Statement(statement) = &arena[index] {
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
        for draft in found {
            let place = if draft.rank < 2 {
                ordinal[&draft.source.value]
            } else {
                0
            };
            links.push((draft.rank, place, links.len(), draft));
        }
        drafts[index] = Some(Vec::new());
    }
    // Link order is independent of where a statement stands: by type, then for satisfy and verify by the
    // source item, then as written. The canonical spelling moves statements, so their place is spelling.
    links.sort_by_key(|(rank, place, sequence, _)| (*rank, *place, *sequence));
    for (_, role, entry) in members.iter_mut().flat_map(|list| list.iter_mut()) {
        if *role == "relation" && drafts[*entry].is_none() {
            *role = "opaque";
        }
    }
    let mut view = View::default();
    for (_, _, _, draft) in links {
        let residue = if draft.same {
            vec![member(
                "same_connection",
                Residue::Boolean(Spanned::derived(true)),
            )]
        } else {
            Vec::new()
        };
        view.links.push(Link {
            kind: draft.kind,
            source: draft.source,
            target: draft.target,
            condition: None,
            residue,
        });
    }
    // Outline nodes bottom-up: a child always has a higher index than its owner.
    let mut built: Vec<Option<Vec<Node>>> = (0..arena.len()).map(|_| None).collect();
    let mut nodes: Vec<Option<Node>> = (0..arena.len()).map(|_| None).collect();
    let opaque = |span: &Range<usize>| Node {
        content: Content::Opaque(spanned(&lexed.source[span.clone()], span.clone())),
        outline: Vec::new(),
        residue: Vec::new(),
    };
    for index in (0..arena.len()).rev() {
        check_cancel(cancel)?;
        let children = |list: &[usize], nodes: &mut Vec<Option<Node>>| {
            list.iter()
                .filter_map(|child| nodes[*child].take())
                .collect::<Vec<Node>>()
        };
        match &mut arena[index] {
            Entry::Opaque(span) => nodes[index] = Some(opaque(span)),
            Entry::Statement(statement) => {
                if drafts[index].is_none() {
                    nodes[index] = Some(opaque(&statement.span));
                }
            }
            Entry::Item(entry) => {
                let outline = children(&entry.children, &mut nodes);
                nodes[index] = Some(Node {
                    content: Content::Item(Spanned::derived(entry.item.id.value.clone())),
                    outline,
                    residue: Vec::new(),
                });
            }
            Entry::Package(package) => {
                let outline = children(&package.children, &mut nodes);
                if !package.imports.is_empty() {
                    package.residue.push(member(
                        "imports",
                        Residue::List(std::mem::take(&mut package.imports)),
                    ));
                }
                if package.top {
                    built[index] = Some(outline);
                } else {
                    let text = package
                        .title
                        .take()
                        .unwrap_or_else(|| Spanned::derived(String::new()));
                    nodes[index] = Some(Node {
                        content: Content::Heading { text, label: None },
                        outline,
                        residue: std::mem::take(&mut package.residue),
                    });
                }
            }
        }
    }
    // Documents: each top-level package; members that stand outside every package form a document marked `root`.
    let mut loose: Vec<Node> = Vec::new();
    let flush = |loose: &mut Vec<Node>, view: &mut View| {
        if !loose.is_empty() {
            view.documents.push(Document {
                outline: std::mem::take(loose),
                residue: vec![member("root", Residue::Boolean(Spanned::derived(true)))],
                ..Document::default()
            });
        }
    };
    for index in root {
        if let (Entry::Package(package), Some(outline)) = (&mut arena[index], built[index].take()) {
            flush(&mut loose, &mut view);
            view.documents.push(Document {
                id: package.id.take(),
                title: package.title.take(),
                kind: None,
                outline,
                residue: std::mem::take(&mut package.residue),
            });
        } else if let Some(node) = nodes[index].take() {
            loose.push(node);
        }
    }
    flush(&mut loose, &mut view);
    for entry in arena {
        if let Entry::Item(entry) = entry {
            let mut item = entry.item;
            if !entry.types.is_empty() {
                item.residue
                    .push(member("attribute_types", Residue::Map(entry.types)));
            }
            view.items.push(item);
        }
    }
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
        view.residue.push(member(
            "imports",
            Residue::List(root_imports.into_iter().map(Residue::String).collect()),
        ));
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
