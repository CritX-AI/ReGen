// SPDX-License-Identifier: Apache-2.0
//! One artifact read by the host: every unit the profile's extractor emits and
//! every typed value as an element with its address. The reader is the
//! profile's own parser, so a host check against it is correlated with the
//! adapter that shares that parser; records say so.
use super::trace::{Element, Group, Layer, LayerArtifact, Span, Totals};
use super::{Bound, clip};
use crate::semantic::{Index, Model, Place};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Limits, Universe},
};
use std::borrow::Cow;
use std::collections::BTreeMap;

pub(crate) fn universe_name(universe: Universe) -> &'static str {
    match universe {
        Universe::SourceBytes => "source_bytes",
        Universe::LexicalTrivia => "lexical_trivia",
        Universe::Syntax => "syntax",
        Universe::TypedValues => "typed_values",
        Universe::DomainObligations => "domain_obligations",
        Universe::ProgramBranches => "program_branches",
    }
}
/// One unit as the extractor emitted it.
pub(crate) struct Unit {
    pub kind: Universe,
    pub universe: &'static str,
    pub span: Option<(u64, u64)>,
    pub path: Vec<String>,
}
/// One artifact's elements: as the host read them, where element `n` is native node `n`, or as a caller
/// listed them for a format this build cannot read, where there is no index and no unit.
pub(crate) struct Side<'i> {
    pub bytes: &'i [u8],
    pub index: Option<Index<'i>>,
    /// Every unit of every universe, by occurrence.
    pub units: BTreeMap<u64, Unit>,
    /// The element of a typed-value unit, by occurrence.
    pub elements: BTreeMap<u64, usize>,
    /// The type path of each element.
    pub paths: Vec<Vec<String>>,
    pub layer: Layer,
    /// The stated canonical value of each element of a supplied list; empty for a host reading.
    pub canon: Vec<Option<String>>,
    /// Who supplied the elements, where no parser of this build read the artifact.
    pub supplied: Option<String>,
}
impl Side<'_> {
    /// A leaf's value in canonical text: the decoded text of a string or a name, `true`, `false`, `null`,
    /// and the lexeme of a number or a datetime. A supplied list states it; a host reading derives it.
    pub fn canonical(&self, element: usize) -> Option<Cow<'_, str>> {
        if !self.leaf(element) {
            return None;
        }
        let Some(index) = &self.index else {
            return self.canon.get(element)?.as_deref().map(Cow::Borrowed);
        };
        match self.class(element) {
            "string" | "name" => index.text(element).map(Cow::Borrowed),
            "boolean" => index
                .boolean(element)
                .map(|value| Cow::Borrowed(if value { "true" } else { "false" })),
            "null" => Some(Cow::Borrowed("null")),
            _ => index
                .lexeme(element)
                .map(Cow::Borrowed)
                .or_else(|| self.text(element).map(String::from_utf8_lossy)),
        }
    }
    /// Where the element stands among its siblings: its first byte in a host reading, its place in a supplied list.
    pub fn position(&self, element: usize) -> Option<u64> {
        // A requirements view is in document order and states no span for a container: its order is the position.
        if self.supplied.is_some() || self.index.as_ref().is_some_and(|index| index.ordered()) {
            Some(element as u64)
        } else {
            self.span(element).map(|span| span.0 as u64)
        }
    }
    /// The elements of this side by address and role, to link a side that has no index.
    pub fn located(&self) -> BTreeMap<(&str, &str), usize> {
        self.layer
            .elements
            .iter()
            .enumerate()
            .map(|(at, element)| ((element.address.as_str(), element.role.as_str()), at))
            .collect()
    }
    pub fn class(&self, element: usize) -> &str {
        if let Some(index) = &self.index {
            return index.place(element).3;
        }
        self.layer
            .elements
            .get(element)
            .and_then(|row| row.class.as_deref())
            .unwrap_or("other")
    }
    pub fn leaf(&self, element: usize) -> bool {
        !matches!(self.class(element), "document" | "map" | "sequence")
    }
    pub fn span(&self, element: usize) -> Option<(usize, usize)> {
        let (start, end) = if let Some(row) = self.layer.elements.get(element) {
            let span = row.span?;
            (span.start, span.end)
        } else {
            self.units
                .get(&self.index.as_ref()?.occurrence(element))?
                .span?
        };
        Some((usize::try_from(start).ok()?, usize::try_from(end).ok()?))
    }
    pub fn text(&self, element: usize) -> Option<&[u8]> {
        self.span(element)
            .and_then(|(start, end)| self.bytes.get(start..end))
    }
    /// Build only the current address, reusing its storage. Apply the same disambiguation
    /// as the trace listing, including aliases and stream record positions.
    pub(super) fn address(&self, element: usize, buffer: &mut String) -> Result<&'static str> {
        use std::fmt::Write as _;
        fn append(index: &Index<'_>, node: usize, address: &mut String) -> Result<&'static str> {
            let (parent, place, ..) = index.place(node);
            if let Some(parent) = parent {
                append(index, parent, address)?;
            }
            match place {
                Place::Document => return Ok("document"),
                Place::Root => (),
                Place::Member(key) | Place::Name(key) => {
                    address.push('/');
                    for ch in key.chars() {
                        match ch {
                            '~' => address.push_str("~0"),
                            '/' => address.push_str("~1"),
                            _ => address.push(ch),
                        }
                    }
                    if matches!(place, Place::Name(_)) {
                        return Ok("name");
                    }
                }
                Place::Item(n) => {
                    write!(address, "/{n}").map_err(|_error| Error::limit("element address"))?;
                }
                Place::Reference => address.push_str("/*"),
            }
            Ok("value")
        }
        buffer.clear();
        let role = append(
            self.index
                .as_ref()
                .ok_or_else(|| Error::missing("measured index"))?,
            element,
            buffer,
        )?;
        if buffer.len() > 256
            && buffer.chars().count() > 256
            && let Some((end, _)) = buffer.char_indices().nth(236)
        {
            buffer.truncate(end);
            write!(buffer, "…#{element}").map_err(|_error| Error::limit("element address"))?;
        }
        Ok(role)
    }
    pub fn kind(&self, element: usize) -> String {
        crate::model::kind_id(&self.paths[element])
    }
}
/// A kind in a reader's words.
pub(crate) fn word<S: AsRef<str>>(path: &[S]) -> String {
    let parts: Vec<&str> = crate::model::type_path(path)
        .iter()
        .map(AsRef::as_ref)
        .collect();
    match parts.as_slice() {
        [] => "document".to_owned(),
        ["json", "string-key"] => "member name".to_owned(),
        ["toml", "string-key"] => "key".to_owned(),
        ["toml", "finite-float"] => "float".to_owned(),
        [.., last] => clip(&last.replace('-', " "), 32),
    }
}
/// A JSON pointer as a short dotted name: `/service/routes/0/path` is `service.routes[0].path`.
pub(crate) fn shown(pointer: &str) -> String {
    let mut text = String::new();
    for part in pointer.split('/').skip(1) {
        if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) {
            text.push_str(&format!("[{part}]"));
        } else {
            if !text.is_empty() {
                text.push('.');
            }
            text.push_str(&part.replace("~1", "/").replace("~0", "~"));
        }
    }
    if text.is_empty() {
        "root".to_owned()
    } else {
        text
    }
}
pub(super) fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Read one artifact and hand the reading to `visit` while the parsed document is alive.
pub(crate) fn read<T>(
    bound: &Bound<'_>,
    context: &crate::Context<'_>,
    grouped: bool,
    listing: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visit: impl FnOnce(&Side<'_>) -> Result<T>,
) -> Result<T> {
    // The parser and the retained index each get a quarter; the rest stays with the caller's records and results.
    let mut bounded = *limits;
    bounded.memory_bytes = limits.memory_bytes / 4;
    bounded.validate()?;
    let model = Model::parse_in(bound.profile, bound.bytes, context, &bounded, cancel)?
        .ok_or_else(|| {
            crate::source::unsupported(
                "measure_profile",
                format!(
                    "{} has no typed-value address model; its elements cannot be measured",
                    bound.profile.id()
                ),
                0,
            )
        })?;
    let mut units = BTreeMap::new();
    // Units are matched to a run's records by occurrence, so the artifact is read as the run recorded it.
    let index = model.index_rows(
        bound.profile,
        bound.bytes,
        grouped,
        "measured",
        &bounded,
        cancel,
        |unit| {
            units.insert(
                unit.occurrence.0,
                Unit {
                    kind: *unit.universe,
                    universe: universe_name(*unit.universe),
                    span: unit.span.map(|span| (span.start, span.end)),
                    path: unit.path.iter().map(|part| part.0.to_owned()).collect(),
                },
            );
            Ok(())
        },
    )?;
    let count = index.len();
    let (mut elements, mut groups, mut paths, mut by_occurrence) = (
        Vec::with_capacity(if listing { count } else { 0 }),
        Vec::new(),
        Vec::with_capacity(count),
        BTreeMap::new(),
    );
    // The address of each node as a value, and the group each container opens.
    let listed_count = if listing { count } else { 0 };
    let (mut addresses, mut opened): (Vec<String>, Vec<Option<u64>>) = (
        Vec::with_capacity(listed_count),
        Vec::with_capacity(listed_count),
    );
    for node in 0..count {
        crate::source::check_cancel(cancel)?;
        let (parent, place, occurrence, class) = index.place(node);
        let unit = units
            .get(&occurrence)
            .ok_or_else(|| Error::invalid("measure_units", "a native node has no emitted unit"))?;
        by_occurrence.insert(occurrence, node);
        paths.push(unit.path.clone());
        if !listing {
            continue;
        }
        let base = parent.map_or("", |parent| addresses[parent].as_str());
        let (address, role) = match place {
            Place::Document => (String::new(), "document"),
            Place::Root => (base.to_owned(), "value"),
            Place::Name(key) => (format!("{base}/{}", escape(key)), "name"),
            Place::Member(key) => (format!("{base}/{}", escape(key)), "value"),
            Place::Item(ordinal) => (format!("{base}/{ordinal}"), "value"),
            Place::Reference => (format!("{base}/*"), "value"),
        };
        let group = parent.and_then(|parent| opened[parent]);
        let label = if role == "document" {
            "document".to_owned()
        } else {
            clip(&shown(&address), 48)
        };
        let span = unit.span.map(|(start, end)| Span { start, end });
        let leaf = !matches!(class, "document" | "map" | "sequence");
        let text = span
            .filter(|_| leaf)
            .and_then(|span| bound.bytes.get(span.start as usize..span.end as usize))
            .map(|bytes| clip(&String::from_utf8_lossy(bytes), 48));
        // An address is an identity; one too long for the contract is cut and told apart by its position.
        let listed = if address.chars().count() > 256 {
            format!("{}…#{node}", address.chars().take(236).collect::<String>())
        } else {
            address.clone()
        };
        opened.push((!leaf).then(|| {
            groups.push(Group {
                label: label.clone(),
                parent: group,
                address: Some(listed.clone()),
                kind: Some(word(&unit.path)),
                element: Some(node as u64),
                elements: 0,
                listed: 0,
                bytes: None,
            });
            groups.len() as u64 - 1
        }));
        elements.push(Element {
            address: listed,
            role: role.to_owned(),
            kind: word(&unit.path),
            class: Some(class.to_owned()),
            label,
            text,
            group,
            span,
        });
        addresses.push(address);
    }
    for element in &elements {
        let mut group = element.group;
        while let Some(at) = group {
            groups[at as usize].elements += 1;
            groups[at as usize].listed += 1;
            group = groups[at as usize].parent;
        }
    }
    let layer = Layer {
        id: bound.layer.to_owned(),
        label: clip(bound.label, 80),
        role: bound.role.to_owned(),
        rank: bound.rank,
        lane: bound.lane,
        artifact: LayerArtifact {
            id: bound.artifact.to_owned(),
            media_type: bound.media_type.to_owned(),
            profile: Some(bound.profile.id().to_owned()),
            bytes: bound.bytes.len() as u64,
            sha256: regen_core::sha256(bound.bytes),
        },
        universe: "typed_values".to_owned(),
        unit: "typed values".to_owned(),
        totals: Totals {
            elements: count as u64,
            listed: listed_count as u64,
        },
        groups,
        elements,
    };
    visit(&Side {
        bytes: bound.bytes,
        index: Some(index),
        units,
        elements: by_occurrence,
        paths,
        layer,
        canon: Vec::new(),
        supplied: None,
    })
}
