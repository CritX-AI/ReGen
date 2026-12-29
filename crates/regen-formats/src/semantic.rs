// SPDX-License-Identifier: Apache-2.0
//! Private whole-document navigation index. Entries retain actual native nodes;
//! addresses come from typed traversal, never UnitRef path/ID interpretation.
use crate::{
    Profile,
    json::{self, Kind},
    source::{Inventory, check_cancel, unsupported},
};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::{borrow::Cow, collections::BTreeMap, ops::Range, rc::Rc};

#[derive(Clone, Copy)]
pub(crate) enum Native<'a> {
    Json(&'a json::Node<'a>),
    #[cfg(feature = "csv")]
    CsvRecord,
    #[cfg(feature = "csv")]
    CsvField(&'a str),
    Key(&'a str),
    #[cfg(feature = "markdown")]
    Mark(Option<&'a str>),
    #[cfg(feature = "xml")]
    XmlElement,
    #[cfg(feature = "xml")]
    XmlValue(&'a str),
    /// A measured XML value outside its parent's normal form: comment or PI data, or a redundant declaration.
    #[cfg(feature = "xml")]
    XmlPresentation(Option<&'a str>),
    #[cfg(feature = "yaml")]
    Yaml(&'a crate::yaml::Document<'a>, usize),
    #[cfg(feature = "toml")]
    Toml(&'a crate::toml::Document<'a>, &'a crate::toml::Node<'a>),
    #[cfg(feature = "jsonl")]
    Stream,
    /// One typed value of an addressed domain view (`addressed_tree`).
    Tree(&'a crate::addressed_tree::Node),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step<'a> {
    Document,
    ValueRoot,
    #[cfg(feature = "jsonl")]
    Stream,
    Key(&'a str),
    Value(&'a str),
    Ordinal(u64),
    #[cfg(feature = "jsonl")]
    Record(u64),
    #[cfg(feature = "yaml")]
    Alias,
}
impl Step<'_> {
    fn value(self) -> bool {
        match self {
            Self::Key(_) => false,
            #[cfg(feature = "yaml")]
            Self::Alias => false,
            _ => true,
        }
    }
    fn position(self) -> Self {
        #[cfg(feature = "jsonl")]
        match self {
            Self::Stream => return Self::ValueRoot,
            Self::Record(ordinal) => return Self::Ordinal(ordinal),
            _ => (),
        }
        self
    }
    fn hash(self, parent: u128) -> u128 {
        let (tag, bytes, ordinal): (u8, &[u8], u64) = match self.position() {
            Self::Document => (0, b"", 0),
            Self::ValueRoot => (1, b"", 0),
            #[cfg(feature = "jsonl")]
            Self::Stream => (2, b"", 0),
            Self::Key(k) => (3, k.as_bytes(), 0),
            Self::Value(k) => (4, k.as_bytes(), 0),
            Self::Ordinal(n) => (5, b"", n),
            #[cfg(feature = "jsonl")]
            Self::Record(n) => (6, b"", n),
            #[cfg(feature = "yaml")]
            Self::Alias => (7, b"", 0),
        };
        let mut hash = parent ^ 0x6c62272e07bb014262b821756295c58du128;
        for byte in [tag]
            .into_iter()
            .chain(ordinal.to_be_bytes())
            .chain((bytes.len() as u64).to_be_bytes())
            .chain(bytes.iter().copied())
        {
            hash = (hash ^ u128::from(byte)).wrapping_mul(0x0000000001000000000000000000013bu128);
        }
        hash
    }
}
/// Where a node sits under its parent, in the terms a measurement address needs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place<'a> {
    Document,
    Root,
    Name(&'a str),
    Member(&'a str),
    Item(u64),
    #[cfg_attr(
        not(feature = "yaml"),
        expect(
            dead_code,
            reason = "J-INTERFACE: readers match the full place vocabulary even without YAML aliases"
        )
    )]
    Reference,
}
pub(crate) trait Binder<'a> {
    fn bind(
        &mut self,
        unit: &UnitRef<'_>,
        native: Native<'a>,
        parent: Option<usize>,
        step: Step<'a>,
    ) -> Result<usize>;
}
pub(crate) struct Ignore;
impl<'a> Binder<'a> for Ignore {
    fn bind(
        &mut self,
        _: &UnitRef<'_>,
        _: Native<'a>,
        _: Option<usize>,
        _: Step<'a>,
    ) -> Result<usize> {
        Ok(0)
    }
}
struct Entry<'a> {
    native: Native<'a>,
    parent: Option<usize>,
    step: Step<'a>,
    hash: u128,
    collision: Option<usize>,
    first: Option<usize>,
    last: Option<usize>,
    next: Option<usize>,
    occurrence: u64,
    span: Option<Range<usize>>,
    /// The type path of the unit, in the path table of the index.
    path: u32,
}
/// What one entry is charged: itself and its place in the address map. A unit's identity is recomputed
/// where it is written and its type path is stated once in the path table, so an artifact's index costs a
/// quarter of a kilobyte a typed value and a million of them fit the share a run gives it.
const ENTRY_CHARGE: u64 = size_of::<Entry<'static>>() as u64 + 64;
pub(crate) struct Index<'a> {
    profile: Profile,
    entries: Vec<Entry<'a>>,
    addresses: BTreeMap<u128, usize>,
    /// Every distinct type path, once; `by_path` finds one by its parts, each followed by a NUL.
    paths: Vec<Vec<Rc<str>>>,
    by_path: BTreeMap<String, u32>,
    scratch: String,
    /// The artifact every unit belongs to: its id, its digest and the identity its unit ids are taken under.
    artifact: Option<(String, String, String)>,
    used: u64,
    maximum: u64,
}
impl<'a> Binder<'a> for Index<'a> {
    fn bind(
        &mut self,
        unit: &UnitRef<'_>,
        native: Native<'a>,
        parent: Option<usize>,
        step: Step<'a>,
    ) -> Result<usize> {
        if self
            .entries
            .last()
            .is_some_and(|last| last.occurrence >= unit.occurrence.0)
        {
            return Err(Error::invalid(
                "semantic_identity",
                "actual extraction emitted duplicate native unit identity",
            ));
        }
        if self.artifact.is_none() {
            let span = unit.span.ok_or_else(|| {
                Error::invalid(
                    "semantic_root",
                    "native index requires actual artifact-scoped document root",
                )
            })?;
            self.artifact = Some((
                span.artifact_id.0.to_owned(),
                span.sha256.0.to_owned(),
                regen_core::unit_identity::artifact_identity(
                    span.artifact_id.0,
                    span.sha256.0,
                    crate::source::UNIVERSE_VERSION,
                ),
            ));
        }
        self.scratch.clear();
        for part in unit.path {
            self.scratch.push_str(part.0);
            self.scratch.push('\0');
        }
        let known = self.by_path.get(self.scratch.as_str()).copied();
        let path_bytes = if known.is_some() {
            0
        } else {
            unit.path
                .iter()
                .try_fold(256u64, |sum, part| {
                    sum.checked_add(128 + part.0.len() as u64 * 3)
                })
                .ok_or_else(|| Error::limit("semantic path storage"))?
        };
        self.used = self
            .used
            .checked_add(ENTRY_CHARGE + path_bytes)
            .filter(|n| *n <= self.maximum)
            .ok_or_else(|| {
                crate::source::exceeded(
                    "memory_bytes",
                    "native semantic address index",
                    self.used.saturating_add(ENTRY_CHARGE + path_bytes),
                    self.maximum,
                    regen_core::Quantity::Bytes,
                )
            })?;
        let path = match known {
            Some(path) => path,
            None => {
                let path = u32::try_from(self.paths.len())
                    .map_err(|_| Error::limit("semantic type paths"))?;
                self.paths
                    .push(unit.path.iter().map(|part| Rc::from(part.0)).collect());
                self.by_path.insert(self.scratch.clone(), path);
                path
            }
        };
        let hash = step.hash(parent.map_or(0, |p| self.entries[p].hash));
        let index = self.entries.len();
        self.entries
            .try_reserve(1)
            .map_err(|_| Error::limit("semantic index allocation"))?;
        let collision = self.addresses.get(&hash).copied();
        self.entries.push(Entry {
            native,
            parent,
            step,
            hash,
            collision,
            first: None,
            last: None,
            next: None,
            occurrence: unit.occurrence.0,
            span: unit.span.map(|span| span.start as usize..span.end as usize),
            path,
        });
        // These units keep their addresses and are compared individually, not as children of the XML normal form.
        #[cfg(feature = "xml")]
        let parent = parent.filter(|_| !matches!(native, Native::XmlPresentation(_)));
        if let Some(parent) = parent.filter(|_| step.value()) {
            if let Some(last) = self.entries[parent].last {
                self.entries[last].next = Some(index);
            } else {
                self.entries[parent].first = Some(index);
            }
            self.entries[parent].last = Some(index);
        }
        self.addresses.insert(hash, index);
        Ok(index)
    }
}
impl<'a> Index<'a> {
    fn new(profile: Profile, maximum: u64) -> Result<Self> {
        if maximum < 4096 {
            return Err(crate::source::exceeded(
                "memory_bytes",
                "semantic index storage",
                4096,
                maximum,
                regen_core::Quantity::Bytes,
            ));
        }
        Ok(Self {
            profile,
            entries: Vec::new(),
            addresses: BTreeMap::new(),
            paths: Vec::new(),
            by_path: BTreeMap::new(),
            scratch: String::new(),
            artifact: None,
            used: 4096,
            maximum,
        })
    }
    /// Resolve a row emitted by this index's own model and grouping. An independent
    /// unit reference must instead be checked against the artifact by [`Self::unit`].
    pub(crate) fn row(&self, unit: &UnitRef<'_>) -> Option<usize> {
        if *unit.universe != Universe::TypedValues {
            return None;
        }
        self.entries
            .binary_search_by_key(&unit.occurrence.0, |entry| entry.occurrence)
            .ok()
    }
    pub(crate) fn unit(&self, unit: &UnitRef<'_>) -> Option<usize> {
        // Compare the same occurrence of the same artifact, with the same interval and type path.
        let index = self.row(unit)?;
        let entry = &self.entries[index];
        let (artifact, digest, identity) = self.artifact.as_ref()?;
        let path = &self.paths[entry.path as usize];
        let same = entry.span == unit.span.map(|s| s.start as usize..s.end as usize)
            && path.len() == unit.path.len()
            && path
                .iter()
                .zip(unit.path)
                .all(|(known, part)| **known == *part.0)
            && match unit.span {
                Some(span) => span.artifact_id.0 == artifact && span.sha256.0 == digest,
                // A unit that owns no interval names its artifact only in its identity.
                None => {
                    regen_core::unit_identity::unit_id(
                        identity,
                        Universe::TypedValues,
                        entry.occurrence,
                        None,
                        path.iter().map(|part| &**part),
                    )
                    .as_str()
                        == unit.id.0
                }
            };
        same.then_some(index)
    }
    /// The occurrence of a node's unit in its artifact.
    pub(crate) fn occurrence(&self, node: usize) -> u64 {
        self.entries[node].occurrence
    }
    pub(crate) fn profile(&self) -> Profile {
        self.profile
    }
    /// The decoded text of a string or a member name, as the profile's own reader decoded it.
    pub(crate) fn text(&self, node: usize) -> Option<&'a str> {
        self.entries[node].native.text()
    }
    /// The decoded value of a boolean.
    pub(crate) fn boolean(&self, node: usize) -> Option<bool> {
        self.entries[node].native.boolean()
    }
    /// The stated text of a leaf whose reader keeps it beside the bytes: a number's or a date's lexeme, an opaque unit.
    pub(crate) fn lexeme(&self, node: usize) -> Option<&'a str> {
        match self.entries[node].native {
            Native::Tree(node) => node.text.as_deref(),
            _ => None,
        }
    }
    fn body_pair(&self, other: &Index<'_>) -> bool {
        matches!(
            (self.profile, other.profile),
            (Profile::Html, Profile::Xhtml) | (Profile::Xhtml, Profile::Html)
        )
    }
    /// Whether [`Index::compare`] has a value relation between this profile and another's.
    pub(crate) fn comparable(&self, other: &Index<'_>) -> bool {
        self.profile == other.profile
            || crate::rst_markup_pair(self.profile, other.profile)
            || self.body_pair(other)
            || self.carries_to(other, true)
            || matches!(
                (self.profile, other.profile),
                (Profile::Html, Profile::CommonMark)
                    | (Profile::CommonMark, Profile::Html)
                    | (Profile::AsciiDoc, Profile::CommonMark | Profile::Html)
                    | (Profile::CommonMark | Profile::Html, Profile::AsciiDoc)
            )
            || matches!(
                (self.profile, other.profile),
                (
                    Profile::Json,
                    Profile::Yaml | Profile::Toml | Profile::Xml | Profile::Csv | Profile::Tsv
                ) | (Profile::Yaml | Profile::Toml, Profile::Json)
                    | (
                        Profile::Csv | Profile::Tsv,
                        Profile::Jsonl | Profile::Json | Profile::Csv | Profile::Tsv
                    )
                    | (Profile::Jsonl, Profile::Csv | Profile::Tsv)
                    | (Profile::Csv, Profile::Html)
                    | (Profile::Html, Profile::Csv)
                    | (Profile::Xml, Profile::Json | Profile::Xhtml)
                    | (Profile::Xhtml, Profile::Xml)
            )
    }
    /// Whether the nodes come from a view in document order, with no span for a container.
    pub(crate) fn ordered(&self) -> bool {
        crate::has_document_view(self.profile) || crate::is_workload(self.profile)
    }
    /// The JSON pointer of a node, as measurement and a requirements tree address it.
    pub(crate) fn pointer(&self, node: usize) -> String {
        let mut pointer = String::new();
        self.pointer_into(node, &mut pointer);
        pointer
    }
    /// Reuse a pointer's storage when walking the units of a record.
    pub(crate) fn pointer_into(&self, node: usize, pointer: &mut String) {
        use std::fmt::Write as _;
        // Walk from the root without allocating a separate escaped string for each part.
        #[expect(
            clippy::indexing_slicing,
            reason = "J-PERFORMANCE: node and parent offsets come from this index and find returns UTF-8 character boundaries"
        )]
        fn append(index: &Index<'_>, node: usize, pointer: &mut String) {
            let entry = &index.entries[node];
            if let Some(parent) = entry.parent {
                append(index, parent, pointer);
            }
            match entry.step.position() {
                Step::Key(key) | Step::Value(key) => {
                    pointer.push('/');
                    let mut rest = key;
                    while let Some(at) = rest.find(['~', '/']) {
                        pointer.push_str(&rest[..at]);
                        pointer.push_str(if rest.as_bytes()[at] == b'~' {
                            "~0"
                        } else {
                            "~1"
                        });
                        rest = &rest[at + 1..];
                    }
                    pointer.push_str(rest);
                }
                Step::Ordinal(ordinal) => {
                    let _ = write!(pointer, "/{ordinal}");
                }
                _ => (),
            }
        }
        pointer.clear();
        append(self, node, pointer);
    }
    /// What a conversion stated for a node, for the node itself or for the nearest value above it, with where it was
    /// stated: the node's pointer and the length of the stated address, which is the whole pointer where the
    /// statement is about the node itself and a prefix of it where it is inherited.
    pub(crate) fn stated_at<'p, T>(
        &self,
        node: usize,
        statements: &'p BTreeMap<String, T>,
    ) -> Option<(String, usize, &'p T)> {
        let pointer = self.pointer(node);
        let mut length = pointer.len();
        loop {
            if let Some(statement) = statements.get(&pointer[..length]) {
                return Some((pointer, length, statement));
            }
            length = pointer[..length].rfind('/')?;
        }
    }
    /// The node at a JSON pointer, found by walking from the root value one step a part; `name` asks for the
    /// member name at that address instead of its value. A part is a member, or an item where it is a number. No
    /// more than 64 parts are walked, the depth of a unit's path; nothing is held beyond the walk.
    pub(crate) fn resolve(&self, pointer: &str, name: bool) -> Option<usize> {
        self.resolve_parts(
            self.child(self.document().ok()?, Step::ValueRoot)?,
            Self::parts(pointer)?,
            name,
            64,
        )
    }

    fn parts(pointer: &str) -> Option<impl Iterator<Item = &str> + Clone> {
        (pointer.is_empty() || pointer.starts_with('/')).then(|| {
            pointer
                .strip_prefix('/')
                .into_iter()
                .flat_map(|path| path.split('/'))
        })
    }

    /// Cache shared segments by allocation identity for one ledger and one output index. All
    /// destinations borrowed by the resolver outlive its cache; no key hashes identifier text.
    pub(crate) fn move_resolver<'m>(
        &self,
    ) -> impl Fn(&'m crate::Destination, &str, bool) -> Option<usize> {
        let cache = std::cell::RefCell::new(BTreeMap::new());
        move |to, suffix, name| {
            let mut cache = cache.borrow_mut();
            let mut segment =
                |parent,
                 arc: &std::sync::Arc<String>,
                 key,
                 walk: &mut dyn FnMut() -> Option<usize>| {
                    if std::sync::Arc::strong_count(arc) == 1 {
                        walk()
                    } else {
                        *cache
                            .entry((parent, std::sync::Arc::as_ptr(arc), key))
                            .or_insert_with(walk)
                    }
                };
            let rest = to.tail.is_some() || !suffix.is_empty();
            let key = name && !rest && to.item.is_none();
            let mut at = segment(None, &to.prefix, key, &mut || self.resolve(&to.prefix, key))?;
            if let Some(item) = &to.item {
                let key = name && !rest;
                at = segment(Some(at), item, key, &mut || {
                    self.resolve_parts(
                        at,
                        std::iter::once(item.as_str()),
                        key,
                        64usize.checked_sub(self.depth(at))?,
                    )
                })?;
            }
            if !rest {
                return Some(at);
            }
            let parts = to.tail.as_deref().into_iter().chain(Self::parts(suffix)?);
            self.resolve_parts(at, parts, name, 64usize.checked_sub(self.depth(at))?)
        }
    }

    fn resolve_parts<'s>(
        &self,
        mut at: usize,
        parts: impl Iterator<Item = &'s str> + Clone,
        name: bool,
        remaining: usize,
    ) -> Option<usize> {
        let count = parts.clone().take(65).count();
        if count == 0 {
            return (!name).then_some(at);
        }
        if count > remaining {
            return None;
        }
        for (index, part) in parts.enumerate() {
            let part: Cow<'_, str> = if part.contains('~') {
                Cow::Owned(part.replace("~1", "/").replace("~0", "~"))
            } else {
                Cow::Borrowed(part)
            };
            at = if name && index + 1 == count {
                self.child(at, Step::Key(&part))?
            } else {
                let item = || {
                    let first = *part.as_bytes().first()?;
                    if !first.is_ascii_digit() || (first == b'0' && part.len() > 1) {
                        return None;
                    }
                    part.parse::<u64>()
                        .ok()
                        .and_then(|ordinal| self.child(at, Step::Ordinal(ordinal)))
                };
                self.child(at, Step::Value(&part)).or_else(item)?
            };
        }
        Some(at)
    }
    /// Whether a node is a member name rather than a value.
    pub(crate) fn is_name(&self, node: usize) -> bool {
        matches!(self.entries[node].step, Step::Key(_))
    }
    /// The type path of a node's unit.
    pub(crate) fn kind(&self, node: usize) -> Vec<&str> {
        self.paths[self.entries[node].path as usize]
            .iter()
            .map(|part| &**part)
            .collect()
    }
    /// Whether a unit of this type path is in the artifact.
    pub(crate) fn has_kind(&self, path: &[&str]) -> bool {
        let mut key = String::new();
        for part in path {
            key.push_str(part);
            key.push('\0');
        }
        self.by_path.contains_key(&key)
    }
    /// How many address parts a node has: 0 for the document and the root value, 1 for a member of the root and its name.
    pub(crate) fn depth(&self, node: usize) -> usize {
        let (mut depth, mut at) = (0, Some(node));
        while let Some(index) = at {
            let entry = &self.entries[index];
            depth += usize::from(matches!(
                entry.step.position(),
                Step::Value(_) | Step::Ordinal(_) | Step::Key(_)
            ));
            at = entry.parent;
        }
        depth
    }
    /// The number of bound native nodes; nodes are numbered in emission order.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
    /// What measurement reads of one node: its parent, where it sits under it,
    /// the occurrence of its unit and its format-neutral class.
    pub(crate) fn place(&self, node: usize) -> (Option<usize>, Place<'a>, u64, &'static str) {
        let entry = &self.entries[node];
        let place = match entry.step {
            Step::Document => Place::Document,
            Step::ValueRoot => Place::Root,
            #[cfg(feature = "jsonl")]
            Step::Stream => Place::Root,
            Step::Key(key) => Place::Name(key),
            Step::Value(key) => Place::Member(key),
            Step::Ordinal(ordinal) => Place::Item(ordinal),
            #[cfg(feature = "jsonl")]
            Step::Record(ordinal) => Place::Item(ordinal),
            #[cfg(feature = "yaml")]
            Step::Alias => Place::Reference,
        };
        let class = if entry.step == Step::Document {
            "document"
        } else {
            match entry.native.class() {
                Class::Null => "null",
                Class::Boolean => "boolean",
                Class::String => "string",
                Class::Key => "name",
                Class::Number => "number",
                Class::Mapping => "map",
                Class::Sequence => "sequence",
                #[cfg(feature = "jsonl")]
                Class::Stream => "sequence",
                #[cfg(feature = "toml")]
                Class::Datetime => "datetime",
                Class::Stamp => "datetime",
                Class::Markup => "markup",
                #[cfg(any(feature = "yaml", feature = "toml"))]
                Class::Reference => "other",
            }
        };
        (entry.parent, place, entry.occurrence, class)
    }
    pub(crate) fn document(&self) -> Result<usize> {
        self.entries
            .first()
            .filter(|entry| entry.parent.is_none() && entry.step == Step::Document)
            .map(|_| 0)
            .ok_or_else(|| {
                Error::invalid(
                    "semantic_document",
                    "actual emitted native document root is missing",
                )
            })
    }
    pub(crate) fn is_reference(&self, unit: &UnitRef<'_>) -> bool {
        #[cfg(any(feature = "yaml", feature = "toml"))]
        return self
            .unit(unit)
            .is_some_and(|node| self.is_reference_node(node));
        #[cfg(not(any(feature = "yaml", feature = "toml")))]
        {
            let _ = unit;
            false
        }
    }
    pub(crate) fn is_reference_node(&self, node: usize) -> bool {
        #[cfg(any(feature = "yaml", feature = "toml"))]
        return self
            .entries
            .get(node)
            .is_some_and(|entry| entry.native.class() == Class::Reference);
        #[cfg(not(any(feature = "yaml", feature = "toml")))]
        {
            let _ = node;
            false
        }
    }
    pub(crate) fn with_unit<T>(
        &self,
        node: usize,
        visitor: impl FnOnce(&UnitRef<'_>) -> Result<T>,
    ) -> Result<T> {
        let entry = &self.entries[node];
        let (artifact, digest, identity) = self
            .artifact
            .as_ref()
            .ok_or_else(|| Error::invalid("semantic_root", "missing native artifact owner"))?;
        let artifact = Id(artifact);
        let digest = Digest(digest);
        let span = entry.span.as_ref().map(|s| Span {
            artifact_id: &artifact,
            sha256: &digest,
            start: s.start as u64,
            end: s.end as u64,
        });
        let path = &self.paths[entry.path as usize];
        let mut texts = [const { Text("") }; 64];
        for (slot, value) in texts.iter_mut().zip(path) {
            *slot = Text(value)
        }
        let mut references = [&Text(""); 64];
        for (slot, value) in references.iter_mut().zip(&texts).take(path.len()) {
            *slot = value
        }
        // The identity the inventory gave the unit: recomputed from what it is taken over, not retained.
        crate::source::referenced();
        let id = regen_core::unit_identity::unit_id(
            identity,
            Universe::TypedValues,
            entry.occurrence,
            entry
                .span
                .as_ref()
                .map(|span| (span.start as u64, span.end as u64)),
            path.iter().map(|part| &**part),
        );
        visitor(&UnitRef {
            id: &Id(id.as_str()),
            universe: &Universe::TypedValues,
            universe_version: &Version(crate::source::UNIVERSE_VERSION),
            span: span.as_ref(),
            occurrence: &Count(entry.occurrence),
            path: &references[..path.len()],
        })
    }
    fn address_equal(&self, mut node: usize, other: &Index<'_>, mut target: usize) -> bool {
        loop {
            let a = &self.entries[node];
            let b = &other.entries[target];
            if a.step.position() != b.step.position() {
                return false;
            }
            match (a.parent, b.parent) {
                (Some(a), Some(b)) => {
                    node = a;
                    target = b;
                }
                (None, None) => return true,
                _ => return false,
            }
        }
    }
    pub(crate) fn corresponding(&self, node: usize, other: &Index<'_>) -> Option<usize> {
        // HTML addresses are fragment marks; XML addresses start at the
        // document element. Only explicit body moves connect these spaces.
        if self.body_pair(other) {
            return None;
        }
        if matches!(
            (self.profile, other.profile),
            (Profile::Html, Profile::Csv) | (Profile::Csv, Profile::Html)
        ) {
            return (self.entries[node].step == Step::Document)
                .then(|| other.document().ok())
                .flatten();
        }
        let mut candidate = other.addresses.get(&self.entries[node].hash).copied();
        while let Some(target) = candidate {
            if self.address_equal(node, other, target) {
                return Some(target);
            }
            candidate = other.entries[target].collision;
        }
        None
    }
    fn child(&self, parent: usize, step: Step<'_>) -> Option<usize> {
        let mut candidate = self
            .addresses
            .get(&step.hash(self.entries[parent].hash))
            .copied();
        while let Some(index) = candidate {
            let entry = &self.entries[index];
            if entry.parent == Some(parent) && entry.step.position() == step.position() {
                return Some(index);
            }
            candidate = entry.collision;
        }
        None
    }
    pub(crate) fn compare(
        &self,
        node: usize,
        other: &Index<'_>,
        target: usize,
        policy: &EquivalencePolicy<'_>,
        cross: bool,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        self.compare_as(node, other, target, policy, cross, true, cancel)
    }
    /// [`Index::compare`] by value alone, whatever the two addresses: a value a conversion states it moved, and a
    /// link of a measurement, which states separately whether the address is the same.
    pub(crate) fn compare_anywhere(
        &self,
        node: usize,
        other: &Index<'_>,
        target: usize,
        policy: &EquivalencePolicy<'_>,
        cross: bool,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        self.compare_as(node, other, target, policy, cross, false, cancel)
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: compare two borrowed nodes under the caller's address and value policies"
    )]
    fn compare_as(
        &self,
        node: usize,
        other: &Index<'_>,
        target: usize,
        policy: &EquivalencePolicy<'_>,
        cross: bool,
        addressed: bool,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        check_cancel(cancel)?;
        if self.carries_to(other, cross) {
            return Ok((!addressed || self.address_equal(node, other, target))
                && self.carried(node, other, target));
        }
        #[cfg(feature = "xml")]
        if cross
            && matches!(
                (self.profile, other.profile),
                (Profile::Xml, Profile::Json) | (Profile::Json, Profile::Xml)
            )
        {
            let a = self
                .entries
                .get(node)
                .ok_or_else(|| Error::invalid("semantic_document", "missing source node"))?;
            let b = other
                .entries
                .get(target)
                .ok_or_else(|| Error::invalid("semantic_document", "missing target node"))?;
            if a.step == Step::Document || b.step == Step::Document {
                return Ok(a.step == b.step);
            }
            if a.native.class() == Class::Mapping && b.native.class() == Class::Mapping {
                // An XML element corresponds to its stated JSON object, not the document wrapper.
                return Ok(!addressed);
            }
        }
        #[cfg(all(feature = "csv", feature = "html-convert"))]
        if cross
            && matches!(
                (self.profile, other.profile),
                (Profile::Csv, Profile::Html) | (Profile::Html, Profile::Csv)
            )
        {
            let a = self
                .entries
                .get(node)
                .ok_or_else(|| Error::invalid("semantic_document", "missing source node"))?;
            let b = other
                .entries
                .get(target)
                .ok_or_else(|| Error::invalid("semantic_document", "missing target node"))?;
            if a.step == Step::Document || b.step == Step::Document {
                return Ok(a.step == b.step);
            }
        }
        if !self.compares_with(other, cross)
            || (self.body_pair(other)
                && (addressed || self.text(node).is_none() || other.text(target).is_none()))
        {
            return Err(unsupported(
                "mapping_conversion_policy",
                "native cross-profile node comparison requires an independently bound supported checked conversion",
                0,
            ));
        }
        if addressed && !self.address_equal(node, other, target) {
            return Ok(false);
        }
        self.values(node, other, target, policy, cancel)
    }
    /// Whether a checked conversion with an addressed domain view (requirements or deployment specification)
    /// is compared by [`Index::carried`]: a domain format against another of its family, or against JSON, TOML or YAML.
    fn carries_to(&self, other: &Index<'_>, cross: bool) -> bool {
        let profiles = [self.profile, other.profile];
        let req_family = profiles.iter().any(|p| crate::has_document_view(*p))
            && profiles.iter().all(|p| {
                matches!(
                    p,
                    Profile::Json | Profile::Toml | Profile::Yaml | Profile::Csv | Profile::Tsv
                ) || crate::has_document_view(*p)
            });
        let wl_family = profiles.iter().any(|p| crate::is_workload(*p))
            && profiles.iter().all(|p| {
                matches!(
                    p,
                    Profile::Json
                        | Profile::Toml
                        | Profile::Yaml
                        | Profile::Csv
                        | Profile::Tsv
                        | Profile::Jsonl
                ) || crate::is_workload(*p)
            });
        self.profile != other.profile
            && cross
            && (req_family
                || wl_family
                || profiles
                    .into_iter()
                    .any(|p| crate::is_foundation(p) || crate::is_cert(p)))
    }
    /// [`Index::carried`] of two nodes, at the same address where `addressed`: the relation of a record conversion of the
    /// requirements formats, JSON on both sides, whose records and items are containers of members each compared on its
    /// own. Only the provider asks for it, by the conversion it ran; a comparison of two JSON documents never does, so a
    /// container is never shown equal by its shape alone where its members are compared under a policy.
    pub(crate) fn compare_shape(
        &self,
        node: usize,
        other: &Index<'_>,
        target: usize,
        addressed: bool,
    ) -> bool {
        (!addressed || self.address_equal(node, other, target)) && self.carried(node, other, target)
    }
    /// Whether [`Index::compare`] has a relation between the values of this profile and another's under a checked
    /// conversion (`cross`) or none; where it has none, every comparison is refused as unsupported.
    pub(crate) fn compares_with(&self, other: &Index<'_>, cross: bool) -> bool {
        if self.carries_to(other, cross) {
            return true;
        }
        self.profile == other.profile
            || (cross
                && crate::data_conversions()
                    .any(|(_, from, to)| *from == self.profile && *to == other.profile))
    }
    /// What a checked conversion of an addressed domain view carries from one node to the node at the same
    /// address of another profile: a container as a container of the same shape, each child being a unit of its
    /// own; a leaf by its text, where a string, a date and an opaque unit are text and a number is its lexeme.
    /// A class that changes on the way (a timestamp written as a JSON string) is carried, and measured as changed.
    fn carried(&self, node: usize, other: &Index<'_>, target: usize) -> bool {
        let (a, b) = (&self.entries[node], &other.entries[target]);
        if a.step == Step::Document || b.step == Step::Document {
            return a.step == b.step;
        }
        let group = |class: Class| match class {
            Class::Mapping => 0,
            Class::Sequence => 1,
            #[cfg(feature = "jsonl")]
            Class::Stream => 1,
            Class::Key => 2,
            Class::String | Class::Stamp | Class::Markup => 3,
            Class::Number => 4,
            Class::Boolean => 5,
            Class::Null => 6,
            #[cfg(feature = "toml")]
            Class::Datetime => 7,
            #[cfg(any(feature = "yaml", feature = "toml"))]
            Class::Reference => 7,
        };
        let (left, right) = (group(a.native.class()), group(b.native.class()));
        left == right
            && match left {
                0 | 1 | 6 => true,
                2 | 3 => a.native.text() == b.native.text(),
                4 => a.native.number_lexeme() == b.native.number_lexeme(),
                5 => a.native.boolean() == b.native.boolean(),
                _ => false,
            }
    }
    fn values(
        &self,
        node: usize,
        other: &Index<'_>,
        target: usize,
        policy: &EquivalencePolicy<'_>,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        check_cancel(cancel)?;
        let a = &self.entries[node];
        let b = &other.entries[target];
        if a.step == Step::Document || b.step == Step::Document {
            return match (a.first, b.first) {
                (Some(a), Some(b)) => self.values(a, other, b, policy, cancel),
                (None, None) => Ok(true),
                _ => Ok(false),
            };
        }
        let ac = a.native.class();
        let bc = b.native.class();
        #[cfg(feature = "jsonl")]
        if matches!(
            (ac, bc),
            (Class::Stream, Class::Sequence) | (Class::Sequence, Class::Stream)
        ) {
            return self.children(node, other, target, policy, cancel, false);
        }
        if ac != bc {
            return Ok(false);
        }
        match ac {
            Class::Mapping | Class::Sequence => {
                self.children(node, other, target, policy, cancel, ac == Class::Mapping)
            }
            #[cfg(feature = "jsonl")]
            Class::Stream => self.children(node, other, target, policy, cancel, false),
            Class::Null => Ok(true),
            Class::Boolean => Ok(a.native.boolean() == b.native.boolean()),
            Class::String | Class::Key => Ok(a.native.text() == b.native.text()),
            // The value relations of the addressed domain profiles: numbers and dates by exact lexeme, opaque units verbatim.
            Class::Stamp | Class::Markup => Ok(a.native.text() == b.native.text()),
            Class::Number
                if matches!(a.native, Native::Tree(_)) || matches!(b.native, Native::Tree(_)) =>
            {
                Ok(a.native.number_lexeme() == b.native.number_lexeme())
            }
            Class::Number => compare_numbers(
                a.native,
                b.native,
                policy,
                self.profile == other.profile,
                self.maximum.min(other.maximum) / 4,
                cancel,
            ),
            #[cfg(feature = "toml")]
            Class::Datetime => {
                let (ad, ar) = a.native.datetime()?;
                let (bd, br) = b.native.datetime()?;
                Ok(crate::toml::datetime_equal(ad, ar, bd, br, policy.datetime))
            }
            #[cfg(any(feature = "yaml", feature = "toml"))]
            Class::Reference => Err(unsupported(
                "mapping_alias_reference",
                "alias reference identity is not the expanded value; use its actual expanded native occurrences",
                a.span.as_ref().map_or(0, |s| s.start),
            )),
        }
    }
    fn children(
        &self,
        node: usize,
        other: &Index<'_>,
        target: usize,
        policy: &EquivalencePolicy<'_>,
        cancel: &dyn Cancellation,
        mapping: bool,
    ) -> Result<bool> {
        let mut left = self.entries[node].first;
        let mut right = other.entries[target].first;
        while let Some(index) = left {
            check_cancel(cancel)?;
            let entry = &self.entries[index];
            let target = if mapping
                && (policy.object_order == EquivalencePolicyObjectOrder::Insignificant
                    || matches!(self.profile, Profile::Xml | Profile::Xhtml))
            {
                other.child(target, entry.step)
            } else {
                right.filter(|r| {
                    other
                        .entries
                        .get(*r)
                        .is_some_and(|e| e.step.position() == entry.step.position())
                })
            };
            let Some(target) = target else {
                return Ok(false);
            };
            if !self.values(index, other, target, policy, cancel)? {
                return Ok(false);
            }
            left = entry.next;
            right = right.and_then(|r| other.entries[r].next);
        }
        Ok(right.is_none())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Null,
    Boolean,
    String,
    Key,
    Number,
    Mapping,
    Sequence,
    #[cfg(feature = "jsonl")]
    Stream,
    #[cfg(feature = "toml")]
    Datetime,
    /// A date or timestamp an addressed domain format keeps as its lexeme.
    Stamp,
    /// A unit an addressed domain format carries verbatim.
    Markup,
    #[cfg(any(feature = "yaml", feature = "toml"))]
    Reference,
}
impl<'a> Native<'a> {
    /// The lexeme of a number where its reader keeps one: JSON and the addressed domain trees.
    fn number_lexeme(self) -> Option<&'a str> {
        match self {
            Self::Json(node) => {
                if let Kind::Number(lexeme) = node.kind {
                    Some(lexeme)
                } else {
                    None
                }
            }
            Self::Tree(node) => node.text.as_deref(),
            // A number of TOML or YAML by its spelling as written: a bound written `0.0` is not the `0` it came from.
            #[cfg(feature = "toml")]
            Self::Toml(document, value)
                if matches!(
                    value.kind,
                    crate::toml::Kind::Integer(_) | crate::toml::Kind::Float(_)
                ) =>
            {
                document.lexeme(value).ok()
            }
            #[cfg(feature = "yaml")]
            Self::Yaml(document, index)
                if matches!(
                    document.nodes()[index].kind,
                    crate::yaml::Kind::Number { .. }
                ) =>
            {
                document.number_spelling(index).ok()
            }
            _ => None,
        }
    }
    fn class(self) -> Class {
        match self {
            #[cfg(feature = "xml")]
            Self::XmlElement | Self::XmlPresentation(None) => Class::Mapping,
            #[cfg(feature = "xml")]
            Self::XmlValue(_) | Self::XmlPresentation(Some(_)) => Class::String,
            Self::Tree(node) => match node.class {
                "map" => Class::Mapping,
                "sequence" => Class::Sequence,
                "name" => Class::Key,
                "number" => Class::Number,
                "boolean" => Class::Boolean,
                "null" => Class::Null,
                "datetime" => Class::Stamp,
                "markup" => Class::Markup,
                _ => Class::String,
            },
            Self::Key(_) => Class::Key,
            #[cfg(feature = "csv")]
            Self::CsvRecord => Class::Mapping,
            #[cfg(feature = "csv")]
            Self::CsvField(_) => Class::String,
            #[cfg(feature = "markdown")]
            Self::Mark(Some(_)) => Class::String,
            #[cfg(feature = "markdown")]
            Self::Mark(None) => Class::Mapping,
            Self::Json(node) => match node.kind {
                Kind::Null => Class::Null,
                Kind::Bool(_) => Class::Boolean,
                Kind::String(_) => Class::String,
                Kind::Number(_) => Class::Number,
                Kind::Array(_) => Class::Sequence,
                Kind::Object(_) => Class::Mapping,
            },
            #[cfg(feature = "yaml")]
            Self::Yaml(doc, index) => match doc.nodes()[index].kind {
                crate::yaml::Kind::Null => Class::Null,
                crate::yaml::Kind::Bool(_) => Class::Boolean,
                crate::yaml::Kind::String(_) => Class::String,
                crate::yaml::Kind::Number { .. } => Class::Number,
                crate::yaml::Kind::Sequence(_) => Class::Sequence,
                crate::yaml::Kind::Mapping(_) => Class::Mapping,
                crate::yaml::Kind::Alias(_) => Class::Reference,
            },
            #[cfg(feature = "toml")]
            Self::Toml(_, v) => match v.kind {
                crate::toml::Kind::String(_) => Class::String,
                crate::toml::Kind::Boolean(_) => Class::Boolean,
                crate::toml::Kind::Integer(_) | crate::toml::Kind::Float(_) => Class::Number,
                crate::toml::Kind::Datetime(_) => Class::Datetime,
                crate::toml::Kind::Array(_) | crate::toml::Kind::Tables(_) => Class::Sequence,
                crate::toml::Kind::Table(_) => Class::Mapping,
            },
            #[cfg(feature = "jsonl")]
            Self::Stream => Class::Stream,
        }
    }
    fn boolean(self) -> Option<bool> {
        match self {
            Self::Tree(node) => node.boolean,
            Self::Json(n) => {
                if let Kind::Bool(v) = n.kind {
                    Some(v)
                } else {
                    None
                }
            }
            #[cfg(feature = "yaml")]
            Self::Yaml(d, i) => {
                if let crate::yaml::Kind::Bool(v) = d.nodes()[i].kind {
                    Some(v)
                } else {
                    None
                }
            }
            #[cfg(feature = "toml")]
            Self::Toml(_, v) => v.as_bool(),
            _ => None,
        }
    }
    fn text(self) -> Option<&'a str> {
        match self {
            #[cfg(feature = "xml")]
            Self::XmlElement => None,
            #[cfg(feature = "xml")]
            Self::XmlValue(v) => Some(v),
            #[cfg(feature = "xml")]
            Self::XmlPresentation(text) => text,
            Self::Tree(node) => node.text.as_deref(),
            Self::Key(v) => Some(v),
            #[cfg(feature = "csv")]
            Self::CsvRecord => None,
            #[cfg(feature = "csv")]
            Self::CsvField(v) => Some(v),
            #[cfg(feature = "markdown")]
            Self::Mark(text) => text,
            Self::Json(n) => {
                if let Kind::String(v) = &n.kind {
                    Some(v)
                } else {
                    None
                }
            }
            #[cfg(feature = "yaml")]
            Self::Yaml(d, i) => {
                if let crate::yaml::Kind::String(v) = &d.nodes()[i].kind {
                    Some(v)
                } else {
                    None
                }
            }
            #[cfg(feature = "toml")]
            Self::Toml(_, v) => v.as_str(),
            #[cfg(feature = "jsonl")]
            Self::Stream => None,
        }
    }
    #[cfg(feature = "toml")]
    fn datetime(self) -> Result<(&'a toml_edit::Datetime, &'a str)> {
        match self {
            Self::Toml(d, v) if let crate::toml::Kind::Datetime(dt) = &v.kind => {
                Ok((dt, d.lexeme(v)?))
            }
            _ => Err(Error::invalid("mapping_datetime", "not a native datetime")),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum NumericKind {
    Json,
    #[cfg(any(feature = "yaml", feature = "toml"))]
    Integer,
    #[cfg(any(feature = "yaml", feature = "toml"))]
    Float,
    #[cfg(any(feature = "yaml", feature = "toml"))]
    PositiveInfinity,
    #[cfg(any(feature = "yaml", feature = "toml"))]
    NegativeInfinity,
    #[cfg(any(feature = "yaml", feature = "toml"))]
    Nan,
}
struct Numeric<'a> {
    kind: NumericKind,
    raw: &'a str,
    decimal: Cow<'a, str>,
    integer: Option<i64>,
    #[cfg(any(feature = "yaml", feature = "toml"))]
    bits: Option<u64>,
}
impl<'a> Native<'a> {
    fn numeric(
        self,
        normalize: bool,
        maximum: u64,
        cancel: &dyn Cancellation,
    ) -> Result<Numeric<'a>> {
        #[cfg(not(feature = "yaml"))]
        let _ = (maximum, cancel);
        #[cfg(not(any(feature = "yaml", feature = "toml")))]
        let _ = normalize;
        match self {
            Self::Json(n) => match &n.kind {
                Kind::Number(v) => Ok(Numeric {
                    kind: NumericKind::Json,
                    raw: v,
                    decimal: Cow::Borrowed(v),
                    integer: None,
                    #[cfg(any(feature = "yaml", feature = "toml"))]
                    bits: None,
                }),
                _ => Err(Error::invalid("mapping_number", "not native number")),
            },
            #[cfg(feature = "yaml")]
            Self::Yaml(d, i) => {
                let n = &d.nodes()[i];
                match &n.kind {
                    crate::yaml::Kind::Number { kind, value } => Ok(Numeric {
                        kind: match kind {
                            crate::yaml::NumberKind::Integer => NumericKind::Integer,
                            crate::yaml::NumberKind::Float => NumericKind::Float,
                            crate::yaml::NumberKind::PositiveInfinity => {
                                NumericKind::PositiveInfinity
                            }
                            crate::yaml::NumberKind::NegativeInfinity => {
                                NumericKind::NegativeInfinity
                            }
                            crate::yaml::NumberKind::Nan => NumericKind::Nan,
                        },
                        raw: d.number_spelling(i)?,
                        decimal: if normalize {
                            match kind {
                                crate::yaml::NumberKind::Integer => {
                                    crate::yaml::integer_decimal(value, maximum, cancel)?
                                }
                                crate::yaml::NumberKind::Float => crate::yaml::json_decimal(value),
                                _ => Cow::Borrowed(value),
                            }
                        } else {
                            Cow::Borrowed(value)
                        },
                        integer: None,
                        bits: None,
                    }),
                    _ => Err(Error::invalid("mapping_number", "not native YAML number")),
                }
            }
            #[cfg(feature = "toml")]
            Self::Toml(d, v) => {
                let raw = d.lexeme(v)?;
                match &v.kind {
                    crate::toml::Kind::Integer(v) => Ok(Numeric {
                        kind: NumericKind::Integer,
                        raw,
                        decimal: Cow::Borrowed(raw),
                        integer: Some(*v),
                        bits: None,
                    }),
                    crate::toml::Kind::Float(v) => Ok(Numeric {
                        kind: if v.is_nan() {
                            NumericKind::Nan
                        } else if v.is_infinite() {
                            if v.is_sign_negative() {
                                NumericKind::NegativeInfinity
                            } else {
                                NumericKind::PositiveInfinity
                            }
                        } else {
                            NumericKind::Float
                        },
                        raw,
                        decimal: if normalize && v.is_finite() {
                            crate::toml::decimal(raw)
                        } else {
                            Cow::Borrowed(raw)
                        },
                        integer: None,
                        bits: Some(v.to_bits()),
                    }),
                    _ => Err(Error::invalid("mapping_number", "not native TOML number")),
                }
            }
            _ => Err(Error::invalid("mapping_number", "not native number")),
        }
    }
}
fn with_number<T>(number: &Numeric<'_>, use_token: impl FnOnce(&str) -> Result<T>) -> Result<T> {
    if let Some(integer) = number.integer {
        let mut bytes = [0u8; 21];
        let mut at = bytes.len();
        let mut value = integer.unsigned_abs();
        loop {
            at -= 1;
            bytes[at] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        // This native integer view is TOML's: lexical -0 has integer value 0.
        // Exact-spelling comparison uses `raw` before this numeric projection.
        if integer < 0 {
            at -= 1;
            bytes[at] = b'-'
        }
        let digits = bytes
            .get(at..)
            .ok_or_else(|| Error::missing("integer digits"))?;
        use_token(
            std::str::from_utf8(digits)
                .map_err(|_utf8| Error::invalid("integer", "non-ASCII digits"))?,
        )
    } else {
        use_token(&number.decimal)
    }
}
fn compare_numbers(
    a: Native<'_>,
    b: Native<'_>,
    p: &EquivalencePolicy<'_>,
    same_profile: bool,
    maximum: u64,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    let normalize = p.number != EquivalencePolicyNumber::ExactSpelling;
    let a = a.numeric(normalize, maximum, cancel)?;
    let b = b.numeric(normalize, maximum, cancel)?;
    if same_profile && a.kind != b.kind {
        return Ok(false);
    }
    #[cfg(any(feature = "yaml", feature = "toml"))]
    if a.kind == NumericKind::Nan || b.kind == NumericKind::Nan {
        return match p.nan {
            EquivalencePolicyNan::KindEqual => Ok(a.kind == b.kind
                && (p.number != EquivalencePolicyNumber::ExactSpelling || a.raw == b.raw)),
            EquivalencePolicyNan::BitsEqual => match (a.bits, b.bits) {
                (Some(abits), Some(bbits)) => Ok(abits == bbits
                    && (p.number != EquivalencePolicyNumber::ExactSpelling || a.raw == b.raw)),
                _ => Err(unsupported(
                    "mapping_nan_bits",
                    "native NaN has no specified IEEE payload",
                    0,
                )),
            },
            EquivalencePolicyNan::Unsupported => Err(unsupported(
                "mapping_nan_policy",
                "selected policy rejects native NaN",
                0,
            )),
        };
    }
    #[cfg(any(feature = "yaml", feature = "toml"))]
    if matches!(
        a.kind,
        NumericKind::PositiveInfinity | NumericKind::NegativeInfinity
    ) || matches!(
        b.kind,
        NumericKind::PositiveInfinity | NumericKind::NegativeInfinity
    ) {
        return Ok(a.kind == b.kind
            && (p.number != EquivalencePolicyNumber::ExactSpelling || a.raw == b.raw));
    }
    if p.number == EquivalencePolicyNumber::ExactSpelling {
        return Ok(a.raw == b.raw);
    }
    #[cfg(any(feature = "yaml", feature = "toml"))]
    let integer_policy;
    #[cfg(any(feature = "yaml", feature = "toml"))]
    let p = if same_profile && a.kind == NumericKind::Integer {
        integer_policy = EquivalencePolicy {
            number: EquivalencePolicyNumber::ExactValue,
            ..*p
        };
        &integer_policy
    } else {
        p
    };
    with_number(&a, |a| {
        with_number(&b, |b| crate::json_support::number(a, b, p))
    })
}

pub(crate) enum Model<'a> {
    Json(json::Document<'a>),
    #[cfg(feature = "markdown")]
    AsciiDoc(crate::asciidoc::AsciiDocMarks),
    #[cfg(feature = "html-convert")]
    Markup(crate::html_conversion::Marks),
    #[cfg(feature = "xml")]
    Xml(crate::xml::Document<'a>, crate::xml::Grammar),
    #[cfg(feature = "yaml")]
    Yaml(crate::yaml::Document<'a>),
    #[cfg(feature = "toml")]
    Toml(crate::toml::Document<'a>),
    #[cfg(feature = "jsonl")]
    Jsonl(crate::jsonl::Document<'a>),
    #[cfg(feature = "csv")]
    Csv(crate::csv::Document<'a>),
    /// The addressed typed-value tree of a domain view, with the resources the artifact was read under.
    #[cfg_attr(
        not(any(feature = "requirements", feature = "workload")),
        expect(
            dead_code,
            reason = "J-INTERFACE: only the requirements and workload readers construct this shared domain view"
        )
    )]
    Tree(crate::addressed_tree::Tree, crate::Context<'a>),
}
impl<'a> Model<'a> {
    pub(crate) fn parse(
        profile: Profile,
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Option<Self>> {
        Self::parse_in(profile, bytes, &crate::Context::default(), limits, cancel)
    }
    /// [`Model::parse`] under the resources of a run.
    pub(crate) fn parse_in(
        profile: Profile,
        bytes: &'a [u8],
        context: &crate::Context<'a>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Option<Self>> {
        let _ = context;
        Ok(Some(match profile {
            #[cfg(all(feature = "rst", feature = "markdown"))]
            Profile::Rst | Profile::CommonMark if context.rst_markup => Self::AsciiDoc(
                crate::asciidoc::rst_markup::marks(profile, bytes, limits, cancel)?,
            ),
            #[cfg(feature = "markdown")]
            Profile::AsciiDoc => Self::AsciiDoc(crate::asciidoc::marks(bytes, limits, cancel)?),
            #[cfg(feature = "html-convert")]
            Profile::Html => {
                Self::Markup(crate::html_conversion::reader(context)?.marks(bytes, limits, cancel)?)
            }
            #[cfg(feature = "html-convert")]
            Profile::CommonMark if context.html.is_some() => {
                Self::Markup(crate::html_conversion::markdown_marks(
                    crate::html_conversion::reader(context)?,
                    bytes,
                    limits,
                    cancel,
                )?)
            }
            #[cfg(feature = "xml")]
            p if let Some(grammar) = p.grammar() => Self::Xml(
                crate::xml::Document::read(bytes, limits, cancel, grammar, true)?,
                grammar,
            ),
            #[cfg(feature = "requirements")]
            profile if crate::has_document_view(profile) => {
                profile.require()?;
                Self::Tree(
                    crate::requirements::tree(profile, bytes, context, limits, cancel)?,
                    *context,
                )
            }
            #[cfg(feature = "workload")]
            profile if crate::is_workload(profile) => {
                profile.require()?;
                Self::Tree(
                    crate::workload_spec::profile::tree(profile, bytes, limits, cancel)?,
                    *context,
                )
            }
            #[cfg(feature = "csv")]
            Profile::Csv | Profile::Tsv => Self::Csv(crate::csv::Document::parse_as(
                profile, bytes, limits, cancel,
            )?),
            #[cfg(feature = "foundation")]
            p if crate::is_foundation(p) => {
                crate::foundation::read(p, bytes, limits, cancel)?;
                Self::Json(json::Document::parse_with_cancel(bytes, limits, cancel)?)
            }
            #[cfg(feature = "foundation")]
            p if crate::is_cert(p) => {
                crate::cert::read(p, bytes, limits, cancel)?;
                Self::Json(json::Document::parse_with_cancel(bytes, limits, cancel)?)
            }
            Profile::Json => Self::Json(json::Document::parse_with_cancel(bytes, limits, cancel)?),
            #[cfg(feature = "yaml")]
            Profile::Yaml => Self::Yaml(crate::yaml::Document::parse_with_cancel(
                bytes, limits, cancel,
            )?),
            #[cfg(feature = "toml")]
            Profile::Toml => Self::Toml(crate::toml::Document::parse_with_cancel(
                bytes, limits, cancel,
            )?),
            #[cfg(feature = "jsonl")]
            Profile::Jsonl => Self::Jsonl(crate::jsonl::Document::parse_with_cancel(
                bytes, limits, cancel,
            )?),
            _ => return Ok(None),
        }))
    }
    pub(crate) fn index<'d>(
        &'d self,
        profile: Profile,
        bytes: &[u8],
        owner: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
    ) -> Result<Index<'d>> {
        self.index_as(profile, bytes, false, owner, limits, cancel, visitor)
    }
    /// [`Model::index`], with lexical leaves and syntax units recorded as groups where `grouped`. A run records
    /// every artifact of one conversion the same way: units are identified by their occurrence.
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: the inventory visitor borrows the profile, artifact, owner and resource limits for one traversal"
    )]
    pub(crate) fn index_as<'d>(
        &'d self,
        profile: Profile,
        bytes: &[u8],
        grouped: bool,
        owner: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
    ) -> Result<Index<'d>> {
        let mut index = Index::new(profile, limits.memory_bytes)?;
        let mut inventory = Inventory::new(owner, bytes, limits, cancel, visitor)?;
        self.inventory(profile, bytes, grouped, &mut index, &mut inventory)?;
        Ok(index)
    }
    /// Index an artifact without computing unit identities. The visitor sees the
    /// other row fields; the index computes full identities on demand in [`Index::with_unit`].
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: the inventory visitor borrows the profile, artifact, owner and resource limits for one traversal"
    )]
    pub(crate) fn index_rows<'d>(
        &'d self,
        profile: Profile,
        bytes: &[u8],
        grouped: bool,
        owner: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
    ) -> Result<Index<'d>> {
        let mut index = Index::new(profile, limits.memory_bytes)?;
        let mut inventory = Inventory::rows(owner, bytes, limits, cancel, visitor)?;
        self.inventory(profile, bytes, grouped, &mut index, &mut inventory)?;
        Ok(index)
    }
    /// Every unit of the artifact as its ungrouped inventory emits it; read by the tests of this crate.
    #[cfg(test)]
    pub(crate) fn visit(
        &self,
        profile: Profile,
        bytes: &[u8],
        owner: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
    ) -> Result<()> {
        self.visit_as(profile, bytes, false, owner, limits, cancel, visitor)
    }
    /// Check the artifact's units as [`Model::visit_as`] emits them, against the unit limit and their spans,
    /// without building a unit reference.
    #[cfg(feature = "markdown")]
    pub(crate) fn check_as(
        &self,
        profile: Profile,
        bytes: &[u8],
        grouped: bool,
        owner: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        let mut inventory = Inventory::counting(owner, bytes, limits, cancel, |_| Ok(()))?;
        self.inventory(profile, bytes, grouped, &mut Ignore, &mut inventory)
    }
    /// Every unit of the artifact as its inventory emits it, grouped as [`Model::index_as`].
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: the inventory visitor borrows the profile, artifact, owner and resource limits for one traversal"
    )]
    pub(crate) fn visit_as(
        &self,
        profile: Profile,
        bytes: &[u8],
        grouped: bool,
        owner: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
    ) -> Result<()> {
        let mut inventory = Inventory::new(owner, bytes, limits, cancel, visitor)?;
        self.inventory(profile, bytes, grouped, &mut Ignore, &mut inventory)
    }
    /// Visit rows of a compact table; its wire form carries occurrences, not unit IDs.
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: the inventory visitor borrows the profile, artifact, owner and resource limits for one traversal"
    )]
    pub(crate) fn visit_rows(
        &self,
        profile: Profile,
        bytes: &[u8],
        grouped: bool,
        owner: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
        visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
    ) -> Result<()> {
        let mut inventory = Inventory::rows(owner, bytes, limits, cancel, visitor)?;
        self.inventory(profile, bytes, grouped, &mut Ignore, &mut inventory)
    }
    fn inventory<'d, B: Binder<'d>, F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &'d self,
        profile: Profile,
        bytes: &[u8],
        grouped: bool,
        bindings: &mut B,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        let native =
            match self {
                #[cfg(feature = "xml")]
                Self::Xml(..) => Native::XmlElement,
                Self::Json(d) => Native::Json(d.root()),
                #[cfg(feature = "markdown")]
                Self::AsciiDoc(_) => Native::Mark(None),
                #[cfg(feature = "html-convert")]
                Self::Markup(_) => Native::Mark(None),
                #[cfg(feature = "yaml")]
                Self::Yaml(d) => Native::Yaml(d, d.root_index()),
                #[cfg(feature = "toml")]
                Self::Toml(d) => Native::Toml(d, d.root_item()),
                #[cfg(feature = "jsonl")]
                Self::Jsonl(_) => Native::Stream,
                #[cfg(feature = "csv")]
                Self::Csv(_) => Native::Stream,
                Self::Tree(tree, _) => Native::Tree(tree.nodes.first().ok_or_else(|| {
                    Error::invalid("semantic_tree", "an addressed tree has a root")
                })?),
            };
        inventory.root(profile.id())?;
        inventory.emit(Universe::Syntax, Some(0..bytes.len()), &[])?;
        let mut parent = 0;
        inventory.emit_bound(Universe::TypedValues, Some(0..bytes.len()), &[], |unit| {
            parent = bindings.bind(unit, native, None, Step::Document)?;
            Ok(())
        })?;
        if grouped {
            inventory.begin_groups();
        }
        let emitted = self.body(profile, bytes, bindings, inventory, parent);
        // What was held back is recorded whether or not the artifact read to its end.
        let flushed = inventory.end_groups();
        emitted.and(flushed)
    }
    fn body<'d, B: Binder<'d>, F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &'d self,
        profile: Profile,
        bytes: &[u8],
        bindings: &mut B,
        inventory: &mut Inventory<'_, F>,
        parent: usize,
    ) -> Result<()> {
        let _ = profile;
        match self {
            #[cfg(feature = "yaml")]
            Self::Yaml(document) => document.lexical(0, inventory)?,
            // The format's own lexical leaves and syntax units; the same sequence `source_units` emits.
            Self::Tree(_, context) => {
                let _ = context;
                #[cfg(feature = "requirements")]
                if crate::has_document_view(profile) {
                    crate::requirements::source_inventory(profile, bytes, context, inventory)?;
                }
                #[cfg(feature = "workload")]
                if crate::is_workload(profile) {
                    crate::workload_spec::profile::source_inventory(profile, bytes, inventory)?;
                }
            }
            _ => crate::source::lexical(
                std::str::from_utf8(bytes).map_err(|e| {
                    Error::invalid("utf8", "invalid original UTF8").at(e.valid_up_to())
                })?,
                0,
                inventory,
            )?,
        }
        match self {
            #[cfg(feature = "markdown")]
            Self::AsciiDoc(marks) => marks.inventory(
                match profile {
                    Profile::Rst => "rst",
                    Profile::CommonMark => "commonmark",
                    _ => "asciidoc",
                },
                parent,
                bindings,
                inventory,
            )?,
            #[cfg(feature = "html-convert")]
            Self::Markup(marks) => marks.inventory(profile, parent, bindings, inventory)?,
            #[cfg(feature = "xml")]
            Self::Xml(doc, grammar) => {
                crate::xml::inventory::syntax(
                    bytes,
                    *grammar,
                    inventory.budget.limits,
                    inventory.budget.cancel,
                    inventory,
                )?;
                crate::xml::inventory::values(doc, bytes, inventory, bindings, Some(parent))?;
            }
            Self::Json(d) => crate::json_support::inventory_bound(
                d,
                0,
                inventory,
                bindings,
                Some(parent),
                Step::ValueRoot,
            )?,
            #[cfg(feature = "yaml")]
            Self::Yaml(d) => {
                d.inventory_bound(0, inventory, bindings, Some(parent), Step::ValueRoot)?
            }
            #[cfg(feature = "toml")]
            Self::Toml(d) => {
                d.inventory_bound(0, inventory, bindings, Some(parent), Step::ValueRoot)?
            }
            #[cfg(feature = "jsonl")]
            Self::Jsonl(d) => d.inventory_bound(inventory, bindings, Some(parent))?,
            #[cfg(feature = "csv")]
            Self::Csv(d) => d.inventory(inventory, bindings, Some(parent))?,
            Self::Tree(tree, _) => tree.inventory(inventory, bindings, Some(parent))?,
        }
        Ok(())
    }
}

/// One native typed semantic address component. String keys and ordinals never
/// share an identity; aliases/records retain their explicit native roles.
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(untagged)]
pub enum SourceAddressValue<'a> {
    Key(&'a str),
    Ordinal(u64),
    None,
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct SourceAddressPart<'a> {
    pub kind: &'static str,
    pub value: SourceAddressValue<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct SourceIndexNode<'a> {
    pub address: &'a [SourceAddressPart<'a>],
    pub kind: &'static str,
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub occurrence: u64,
}
impl Class {
    fn source_kind(self) -> Option<&'static str> {
        Some(match self {
            Self::Null => "null",
            Self::Boolean => "boolean",
            Self::String => "string",
            Self::Key => return None,
            Self::Number => "number",
            Self::Mapping => "mapping",
            Self::Sequence => "sequence",
            #[cfg(feature = "jsonl")]
            Self::Stream => "stream",
            #[cfg(feature = "toml")]
            Self::Datetime => "datetime",
            Self::Stamp => "datetime",
            Class::Markup => "markup",
            #[cfg(any(feature = "yaml", feature = "toml"))]
            Self::Reference => "reference",
        })
    }
}

/// Read-only original-source projection. This is not a data IR, adapter runner,
/// normalization operation or correspondence proof. All references expire at
/// the callback boundary. Root aggregates and mapping-key entries are excluded.
pub fn source_index(
    profile: Profile,
    bytes: &[u8],
    artifact: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mut visitor: impl FnMut(&SourceIndexNode<'_>) -> Result<()>,
) -> Result<()> {
    limits.validate()?;
    profile.require()?;
    check_cancel(cancel)?;
    // Parser, retained semantic index and inventory scratch have disjoint peak
    // reservations; the final quarter is left to caller-owned input/output.
    let mut bounded = *limits;
    bounded.memory_bytes = limits.memory_bytes / 4;
    bounded.validate()?;
    let Some(model) = Model::parse(profile, bytes, &bounded, cancel)? else {
        // CommonMark/frontmatter expose their real grammar inventories, not a
        // fabricated JSON/YAML semantic address. Changed-buffer navigation may
        // not reinterpret these occurrence addresses as value selectors.
        return crate::source_units(profile, bytes, artifact, &bounded, cancel, |unit| {
            if *unit.universe != Universe::Syntax || unit.path.is_empty() {
                return Ok(());
            }
            let address = [SourceAddressPart {
                kind: "record",
                value: SourceAddressValue::Ordinal(unit.occurrence.0),
            }];
            visitor(&SourceIndexNode {
                address: &address,
                kind: "syntax",
                start: unit.span.map(|span| span.start as usize),
                end: unit.span.map(|span| span.end as usize),
                occurrence: unit.occurrence.0,
            })
        });
    };
    let index = model.index(profile, bytes, artifact, &bounded, cancel, |_| Ok(()))?;
    let empty = SourceAddressPart {
        kind: "alias",
        value: SourceAddressValue::None,
    };
    for (ordinal, entry) in index.entries.iter().enumerate() {
        check_cancel(cancel)?;
        if matches!(entry.step, Step::Document | Step::ValueRoot | Step::Key(_)) {
            continue;
        }
        #[cfg(feature = "jsonl")]
        if entry.step == Step::Stream {
            continue;
        }
        let mut address = [empty; 64];
        let mut count = 0;
        let mut current = Some(ordinal);
        while let Some(at) = current {
            let node = &index.entries[at];
            let part = match node.step {
                Step::Value(key) => Some(SourceAddressPart {
                    kind: "value",
                    value: SourceAddressValue::Key(key),
                }),
                Step::Ordinal(value) => Some(SourceAddressPart {
                    kind: "ordinal",
                    value: SourceAddressValue::Ordinal(value),
                }),
                #[cfg(feature = "jsonl")]
                Step::Record(value) => Some(SourceAddressPart {
                    kind: "record",
                    value: SourceAddressValue::Ordinal(value),
                }),
                #[cfg(feature = "yaml")]
                Step::Alias => Some(empty),
                _ => None,
            };
            if let Some(part) = part {
                if count == address.len() {
                    return Err(crate::source::exceeded(
                        "depth",
                        "source index address depth",
                        count as u64 + 1,
                        address.len() as u64,
                        regen_core::Quantity::Levels,
                    ));
                }
                address[count] = part;
                count += 1;
            }
            current = node.parent;
        }
        address[..count].reverse();
        let Some(kind) = entry.native.class().source_kind() else {
            continue;
        };
        visitor(&SourceIndexNode {
            address: &address[..count],
            kind,
            start: entry.span.as_ref().map(|span| span.start),
            end: entry.span.as_ref().map(|span| span.end),
            occurrence: entry.occurrence,
        })?;
    }
    Ok(())
}
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod test_policy;
#[cfg(test)]
mod tests;
