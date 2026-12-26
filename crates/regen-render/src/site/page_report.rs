// SPDX-License-Identifier: Apache-2.0
//! Lossless page-report encoding. Tables share identities and source metadata;
//! they do not discard observations, invent origins or change native graph IDs.
//! `/3` states its generation mode and declared omissions, and writes an
//! element's counterpart in its own page and language as that language's table
//! index: the decoder restores it from the element itself.
use super::{Counterpart, Element, GenerationMode, Origin, PageRecord};
use crate::{SourceSpan, template};
use regen_core::{ArtifactStorage, BindingStorage, Error, Result, contracts::Limits};
use serde::{
    Serialize, Serializer,
    ser::{SerializeMap, SerializeSeq},
};
use serde_json::Value;
use std::collections::BTreeMap;

type BindingKey<'a> = (&'a str, &'a str, &'a str);
type SpanKey<'a> = (&'a str, &'a str, usize, usize);
type OriginKey<'a> = (
    usize,
    usize,
    Option<&'a str>,
    &'a str,
    Option<usize>,
    &'a str,
);
fn binding_key(value: &BindingStorage) -> BindingKey<'_> {
    (value.id(), value.version(), value.digest())
}
fn span_key(value: &SourceSpan) -> SpanKey<'_> {
    (&value.artifact_id, &value.sha256, value.start, value.end)
}

#[derive(Default)]
struct Tables<'a> {
    sources: Vec<(&'a str, &'a str)>,
    source_index: BTreeMap<(&'a str, &'a str), usize>,
    profiles: Vec<&'a BindingStorage>,
    profile_index: BTreeMap<BindingKey<'a>, usize>,
    spans: Vec<(usize, usize, usize)>,
    span_index: BTreeMap<SpanKey<'a>, usize>,
    origins: Vec<OriginKey<'a>>,
    origin_index: BTreeMap<OriginKey<'a>, usize>,
    strings: Vec<&'a str>,
    string_index: BTreeMap<&'a str, usize>,
    elements: BTreeMap<&'a str, usize>,
    maximum_entries: usize,
    entries: usize,
}
impl<'a> Tables<'a> {
    fn reserve(&mut self) -> Result<()> {
        if self.entries >= self.maximum_entries {
            let mut error = Error::limit(format!(
                "page report table entries: observed {}, allowed {}; simplify the page",
                self.entries + 1,
                self.maximum_entries,
            ));
            error.hint = Some(super::SUMMARY_HINT);
            return Err(error);
        }
        self.entries += 1;
        Ok(())
    }
    fn string(&mut self, value: &'a str) -> Result<usize> {
        if let Some(index) = self.string_index.get(value) {
            return Ok(*index);
        }
        self.reserve()?;
        let index = self.strings.len();
        self.strings.push(value);
        self.string_index.insert(value, index);
        Ok(index)
    }
    fn profile(&mut self, value: &'a BindingStorage) -> Result<usize> {
        let key = binding_key(value);
        if let Some(index) = self.profile_index.get(&key) {
            return Ok(*index);
        }
        self.reserve()?;
        let index = self.profiles.len();
        self.profiles.push(value);
        self.profile_index.insert(key, index);
        Ok(index)
    }
    fn span(&mut self, value: &'a SourceSpan) -> Result<usize> {
        let key = span_key(value);
        if let Some(index) = self.span_index.get(&key) {
            return Ok(*index);
        }
        let source = (&value.artifact_id[..], &value.sha256[..]);
        let source = if let Some(index) = self.source_index.get(&source) {
            *index
        } else {
            self.reserve()?;
            let index = self.sources.len();
            self.sources.push(source);
            self.source_index.insert(source, index);
            index
        };
        self.reserve()?;
        let index = self.spans.len();
        self.spans.push((source, value.start, value.end));
        self.span_index.insert(key, index);
        Ok(index)
    }
    fn origin(&mut self, value: &'a Origin) -> Result<()> {
        let span = self.span(&value.span)?;
        let profile = self.profile(&value.profile)?;
        let adapter = value
            .adapter
            .as_ref()
            .map(|value| self.profile(value))
            .transpose()?;
        let key = (
            span,
            profile,
            value.pointer.as_deref(),
            value.basis,
            adapter,
            value.value_kind,
        );
        if self.origin_index.contains_key(&key) {
            return Ok(());
        }
        self.reserve()?;
        let index = self.origins.len();
        self.origins.push(key);
        self.origin_index.insert(key, index);
        Ok(())
    }
    fn span_id(&self, value: &SourceSpan) -> usize {
        self.span_index[&span_key(value)]
    }
    fn origin_id(&self, value: &Origin) -> usize {
        self.origin_index[&(
            self.span_id(&value.span),
            self.profile_index[&binding_key(&value.profile)],
            value.pointer.as_deref(),
            value.basis,
            value
                .adapter
                .as_ref()
                .map(|value| self.profile_index[&binding_key(value)]),
            value.value_kind,
        )]
    }
    /// The counterpart is exactly this element on this page: fully derivable.
    fn own(&self, page: &PageRecord, element: &Element, counterpart: &Counterpart) -> bool {
        counterpart.available
            && counterpart.language == page.language
            && counterpart.page_id.as_deref() == Some(page.id.as_str())
            && counterpart.element_id.as_deref() == Some(element.id.as_str())
            && counterpart.destination.as_deref() == Some(page.destination.as_str())
            && counterpart.origins.len() == 1
            && self.origin_id(&counterpart.origins[0]) == self.origin_id(&element.origin)
    }
    fn collect(page: &'a PageRecord, limits: &Limits) -> Result<Self> {
        let maximum_entries = usize::try_from(limits.units.min(limits.memory_bytes / 4096))
            .map_err(|_| Error::limit("page report table population"))?;
        let mut tables = Self {
            maximum_entries,
            ..Self::default()
        };
        for origin in page.origins.values() {
            tables.origin(origin)?;
        }
        for dependency in &page.rendering.dependencies {
            tables.span(&dependency.from)?;
        }
        for observation in &page.rendering.observations {
            use template::Observation::*;
            match observation {
                Enter { span, .. } | Evaluate { span, .. } => {
                    tables.span(span)?;
                }
                Lookup { direct, .. } | Function { direct, .. } => {
                    if let Some(value) = direct {
                        tables.span(&value.span)?;
                    }
                }
                Assignment { declaration, .. } | Argument { declaration, .. } => {
                    if let Some(span) = declaration {
                        tables.span(span)?;
                    }
                }
                Exit { .. }
                | LoopBinding { .. }
                | Frame { .. }
                | Pop { .. }
                | Iteration { .. }
                | Safe { .. }
                | Emit { .. } => (),
            }
        }
        for (index, element) in page.elements.iter().enumerate() {
            tables.origin(&element.origin)?;
            tables.string(&element.id)?;
            tables.reserve()?;
            if tables.elements.insert(&element.id, index).is_some() {
                return Err(invalid("duplicate native element identity"));
            }
            for counterpart in &element.counterparts {
                tables.string(&counterpart.language)?;
                for origin in &counterpart.origins {
                    tables.origin(origin)?;
                }
                if tables.own(page, element, counterpart) {
                    continue;
                }
                for value in [
                    &counterpart.page_id,
                    &counterpart.element_id,
                    &counterpart.destination,
                ]
                .into_iter()
                .flatten()
                {
                    tables.string(value)?;
                }
            }
        }
        for target in &page.navigation {
            if target
                .content
                .iter()
                .chain(&target.text)
                .chain(&target.template)
                .any(|id| !tables.elements.contains_key(id.as_str()))
            {
                return Err(invalid("unknown native navigation element"));
            }
        }
        Ok(tables)
    }
}

/// Borrowed, complete native page graph with deterministic source tables.
/// Construction visits the complete graph before serialization; table lookups
/// cannot be influenced independently of that immutable borrowed graph.
pub struct PageReport<'a> {
    site_id: &'a str,
    configuration: &'a ArtifactStorage,
    page: &'a PageRecord,
    mode: GenerationMode,
    tables: Tables<'a>,
}
impl std::fmt::Debug for PageReport<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageReport")
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}
impl<'a> PageReport<'a> {
    /// A quick build writes no page report; a dev report omits, and declares
    /// as omitted, the complete rendering trace the native page no longer holds.
    pub fn new(
        site_id: &'a str,
        configuration: &'a ArtifactStorage,
        page: &'a PageRecord,
        mode: GenerationMode,
        limits: &Limits,
    ) -> Result<Self> {
        #[cfg(test)]
        super::collection_tests::COUNTS.with_borrow_mut(|n| n.encoders += 1);
        if mode == GenerationMode::Quick {
            return Err(invalid("a quick build has no page reports"));
        }
        if mode != GenerationMode::Full && !page.rendering.observations.is_empty() {
            return Err(invalid("tailored page still retains its rendering trace"));
        }
        Ok(Self {
            site_id,
            configuration,
            page,
            mode,
            tables: Tables::collect(page, limits)?,
        })
    }
}
#[derive(Serialize)]
struct WireGeneration {
    mode: GenerationMode,
    omitted: &'static [&'static str],
}
/// Omissions of one page report, relative to the page report of a full build.
fn omitted(mode: GenerationMode) -> &'static [&'static str] {
    if mode == GenerationMode::Full {
        &[]
    } else {
        &["page.rendering.observations"]
    }
}
#[derive(Serialize)]
struct WireBody<'a, 't> {
    format: &'static str,
    site_id: &'a str,
    configuration: &'a ArtifactStorage,
    generation: WireGeneration,
    sources: &'t [(&'a str, &'a str)],
    profiles: &'t [&'a BindingStorage],
    spans: &'t [(usize, usize, usize)],
    origins: &'t [OriginKey<'a>],
    strings: &'t [&'a str],
    page: WirePage<'a, 't>,
}
#[derive(Serialize)]
struct WirePage<'a, 't> {
    id: &'a str,
    translation_id: &'a str,
    language: &'a str,
    destination: &'a str,
    context_artifact: &'a ArtifactStorage,
    origins: OriginMap<'a, 't>,
    rendering: WireRendering<'a, 't>,
    elements: Elements<'a, 't>,
    navigation: Navigation<'a, 't>,
    dom_sha256: &'a str,
}
impl Serialize for PageReport<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let page = self.page;
        let tables = &self.tables;
        WireBody {
            format: FORMAT,
            site_id: self.site_id,
            configuration: self.configuration,
            generation: WireGeneration {
                mode: self.mode,
                omitted: omitted(self.mode),
            },
            sources: &tables.sources,
            profiles: &tables.profiles,
            spans: &tables.spans,
            origins: &tables.origins,
            strings: &tables.strings,
            page: WirePage {
                id: &page.id,
                translation_id: &page.translation_id,
                language: &page.language,
                destination: &page.destination,
                context_artifact: &page.context_artifact,
                origins: OriginMap(&page.origins, tables),
                rendering: WireRendering {
                    implementation: page.rendering.implementation,
                    dependencies: Dependencies(&page.rendering.dependencies, tables),
                    observations: (self.mode == GenerationMode::Full)
                        .then_some(Observations(&page.rendering.observations, tables)),
                    static_branches_are_runtime_coverage: page
                        .rendering
                        .static_branches_are_runtime_coverage,
                },
                elements: Elements(&page.elements, page, tables),
                navigation: Navigation(&page.navigation, tables),
                dom_sha256: &page.dom_sha256,
            },
        }
        .serialize(serializer)
    }
}
struct OriginMap<'a, 't>(&'a BTreeMap<String, Origin>, &'t Tables<'a>);
impl Serialize for OriginMap<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in self.0 {
            map.serialize_entry(key, &self.1.origin_id(value))?;
        }
        map.end()
    }
}
struct Navigation<'a, 't>(&'a [super::navigation::Target], &'t Tables<'a>);
impl Serialize for Navigation<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for value in self.0 {
            sequence.serialize_element(&(
                &value.path,
                &value.tag,
                ElementIds(&value.content, self.1),
                ElementIds(&value.text, self.1),
                ElementIds(&value.template, self.1),
            ))?;
        }
        sequence.end()
    }
}
struct ElementIds<'a, 't>(&'a [String], &'t Tables<'a>);
impl Serialize for ElementIds<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for value in self.0 {
            sequence.serialize_element(&self.1.elements[value.as_str()])?;
        }
        sequence.end()
    }
}
#[derive(Serialize)]
struct WireRendering<'a, 't> {
    implementation: &'a str,
    dependencies: Dependencies<'a, 't>,
    observations: Option<Observations<'a, 't>>,
    static_branches_are_runtime_coverage: bool,
}
struct Dependencies<'a, 't>(&'a [template::Dependency], &'t Tables<'a>);
impl Serialize for Dependencies<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Dependency<'a> {
            template: &'a str,
            from: usize,
            target: &'a str,
            present: bool,
            kind: &'a str,
            group: usize,
            candidate: usize,
            ignore_missing: bool,
        }
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for value in self.0 {
            sequence.serialize_element(&Dependency {
                template: &value.template,
                from: self.1.span_id(&value.from),
                target: &value.target,
                present: value.present,
                kind: value.kind,
                group: value.group,
                candidate: value.candidate,
                ignore_missing: value.ignore_missing,
            })?;
        }
        sequence.end()
    }
}
#[derive(Serialize)]
struct Direct<'a> {
    pointer: &'a Option<String>,
    span: usize,
}
struct Text<'a>(&'a str);
impl Serialize for Text<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        crate::serialize_text(self.0, serializer)
    }
}
struct Observations<'a, 't>(&'a [template::Observation], &'t Tables<'a>);
impl Serialize for Observations<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for event in self.0 {
            use template::Observation as Native;
            match event {
                Native::Enter { span, kind, parent } => {
                    sequence.serialize_element(&("enter", self.1.span_id(span), kind, parent))?
                }
                Native::Exit { enter } => sequence.serialize_element(&("exit", enter))?,
                Native::Lookup {
                    key,
                    frame,
                    kind,
                    iteration,
                    loop_key,
                    found,
                    direct,
                    binding,
                    consumer,
                } => sequence.serialize_element(&(
                    "lookup",
                    Text(key),
                    frame,
                    kind,
                    iteration,
                    loop_key.as_deref().map(Text),
                    found,
                    direct.as_ref().map(|value| Direct {
                        pointer: &value.pointer,
                        span: self.1.span_id(&value.span),
                    }),
                    binding,
                    consumer,
                ))?,
                Native::Assignment {
                    key,
                    global,
                    frame,
                    declaration,
                    contributor_events,
                } => sequence.serialize_element(&(
                    "assignment",
                    key,
                    global,
                    frame,
                    declaration.as_ref().map(|span| self.1.span_id(span)),
                    contributor_events,
                ))?,
                Native::Argument {
                    key,
                    defaulted,
                    declaration,
                    contributor_events,
                } => sequence.serialize_element(&(
                    "argument",
                    key,
                    defaulted,
                    declaration.as_ref().map(|span| self.1.span_id(span)),
                    contributor_events,
                ))?,
                Native::Evaluate {
                    span,
                    consumer,
                    executed,
                } => sequence.serialize_element(&(
                    "evaluate",
                    self.1.span_id(span),
                    consumer,
                    executed,
                ))?,
                Native::Function {
                    name,
                    direct,
                    origin_unknown,
                    consumer,
                } => sequence.serialize_element(&(
                    "function",
                    name,
                    direct.as_ref().map(|value| Direct {
                        pointer: &value.pointer,
                        span: self.1.span_id(&value.span),
                    }),
                    origin_unknown,
                    consumer,
                ))?,
                Native::LoopBinding {
                    frame,
                    value_name,
                    contributor_events,
                } => sequence.serialize_element(&(
                    "loop_binding",
                    frame,
                    value_name,
                    contributor_events,
                ))?,
                Native::Frame {
                    id,
                    kind,
                    name,
                    template,
                    parent,
                } => sequence.serialize_element(&("frame", id, kind, name, template, parent))?,
                Native::Pop { frame } => sequence.serialize_element(&("pop", frame))?,
                Native::Iteration { frame } => sequence.serialize_element(&("iteration", frame))?,
                Native::Safe { trusted, consumer } => {
                    sequence.serialize_element(&("safe", trusted, consumer))?
                }
                Native::Emit {
                    start,
                    end,
                    occurrences,
                    contributor_events,
                } => sequence.serialize_element(&(
                    "emit",
                    start,
                    end,
                    occurrences,
                    contributor_events,
                ))?,
            }
        }
        sequence.end()
    }
}
struct Elements<'a, 't>(&'a [Element], &'a PageRecord, &'t Tables<'a>);
impl Serialize for Elements<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Element<'a, 't> {
            id: usize,
            structure: &'a str,
            output_start: usize,
            output_end: usize,
            origin: usize,
            counterparts: Counterparts<'a, 't>,
        }
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for value in self.0 {
            sequence.serialize_element(&Element {
                id: self.2.string_index[value.id.as_str()],
                structure: &value.structure,
                output_start: value.output_start,
                output_end: value.output_end,
                origin: self.2.origin_id(&value.origin),
                counterparts: Counterparts(value, self.1, self.2),
            })?;
        }
        sequence.end()
    }
}
struct Counterparts<'a, 't>(&'a Element, &'a PageRecord, &'t Tables<'a>);
impl Serialize for Counterparts<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Counterpart<'a, 't> {
            language: usize,
            available: bool,
            page_id: Option<usize>,
            element_id: Option<usize>,
            destination: Option<usize>,
            origins: Origins<'a, 't>,
        }
        let (element, page, tables) = (self.0, self.1, self.2);
        let mut sequence = serializer.serialize_seq(Some(element.counterparts.len()))?;
        for value in &element.counterparts {
            let language = tables.string_index[value.language.as_str()];
            if tables.own(page, element, value) {
                sequence.serialize_element(&language)?;
                continue;
            }
            sequence.serialize_element(&Counterpart {
                language,
                available: value.available,
                page_id: value
                    .page_id
                    .as_deref()
                    .map(|value| tables.string_index[value]),
                element_id: value
                    .element_id
                    .as_deref()
                    .map(|value| tables.string_index[value]),
                destination: value
                    .destination
                    .as_deref()
                    .map(|value| tables.string_index[value]),
                origins: Origins(&value.origins, tables),
            })?;
        }
        sequence.end()
    }
}
struct Origins<'a, 't>(&'a [Origin], &'t Tables<'a>);
impl Serialize for Origins<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for value in self.0 {
            sequence.serialize_element(&self.1.origin_id(value))?;
        }
        sequence.end()
    }
}

/// Current typed page-report representation.
pub const FORMAT: &str = "regen.site-page-report/3";
fn invalid(message: &str) -> Error {
    Error::invalid("site_page_report", message)
}
fn rows(value: &Value) -> Result<&Vec<Value>> {
    value
        .as_array()
        .ok_or_else(|| invalid("expected bounded report array"))
}
fn index(value: &Value, length: usize) -> Result<usize> {
    value
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n < length)
        .ok_or_else(|| invalid("invalid report table reference"))
}
fn tuple(value: &Value, length: usize) -> Result<&[Value]> {
    let value = rows(value)?;
    if value.len() != length {
        return Err(invalid("invalid report table row"));
    }
    Ok(value)
}
fn field<'a>(value: &'a mut Value, name: &str) -> Result<&'a mut Value> {
    value
        .get_mut(name)
        .ok_or_else(|| invalid("missing required report field"))
}
struct Expansion {
    remaining: u64,
}
impl Expansion {
    fn copy(&mut self, value: &Value) -> Result<Value> {
        self.remaining -= super::json_size(value, self.remaining)?;
        Ok(value.clone())
    }
    fn replace(&mut self, value: &mut Value, table: &[Value]) -> Result<()> {
        *value = self.copy(&table[index(value, table.len())?])?;
        Ok(())
    }
}
/// Decode only the typed `/3` page-report representation. The returned value is
/// a derived logical projection, NOT the original artifact bytes or identity.
/// Callers must bind the original bytes and validate source/DOM/counterpart joins.
/// References are acyclic and expansion is charged before each owned copy.
pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Value> {
    if bytes.len() as u64 > limits.report_bytes {
        return Err(Error::limit(format!(
            "encoded page report report_bytes: observed {} bytes, allowed {} bytes; use a larger reading capacity",
            bytes.len(),
            limits.report_bytes,
        )));
    }
    let document = regen_formats::json::Document::parse(bytes, limits)?;
    document.root().closed(&[
        "format",
        "site_id",
        "configuration",
        "generation",
        "sources",
        "profiles",
        "spans",
        "origins",
        "strings",
        "page",
    ])?;
    let mut body: Value =
        serde_json::from_slice(bytes).map_err(|_| invalid("invalid page report JSON"))?;
    if body["format"] != FORMAT {
        return Err(invalid("unsupported page report representation"));
    }
    // A report states its mode and exactly that mode's omissions, or is refused.
    let mode = [GenerationMode::Full, GenerationMode::Dev]
        .into_iter()
        .find(|mode| body["generation"]["mode"] == mode.name())
        .ok_or_else(|| invalid("unknown page report generation mode"))?;
    if body["generation"]
        .as_object()
        .is_none_or(|fields| fields.len() != 2)
        || body["generation"]["omitted"] != serde_json::json!(omitted(mode))
    {
        return Err(invalid(
            "page report omissions differ from its generation mode",
        ));
    }
    let entries = ["sources", "profiles", "spans", "origins", "strings"]
        .into_iter()
        .try_fold(
            rows(&body["page"]["elements"])?.len() as u64,
            |count, key| -> Result<u64> {
                count
                    .checked_add(rows(&body[key])?.len() as u64)
                    .ok_or_else(|| Error::limit("page report table population"))
            },
        )?;
    regen_core::site_accounting::admit_count(
        "encoded page report table entries",
        entries,
        limits,
        |l| l.units.min(l.memory_bytes / 4096),
    )?;
    let mut expansion = Expansion {
        remaining: limits.memory_bytes / 4,
    };
    expansion.remaining -= super::json_size(&body, expansion.remaining)?;
    let mut spans = Vec::new();
    let sources = rows(&body["sources"])?;
    for source in sources {
        let source = tuple(source, 2)?;
        if source[0]
            .as_str()
            .is_none_or(|id| !regen_core::valid_id(id))
            || source[1]
                .as_str()
                .is_none_or(|digest| !regen_core::valid_digest(digest))
        {
            return Err(invalid("invalid report source identity"));
        }
    }
    for value in rows(&body["spans"])? {
        let value = tuple(value, 3)?;
        let source = tuple(&sources[index(&value[0], sources.len())?], 2)?;
        let start = value[1]
            .as_u64()
            .ok_or_else(|| invalid("invalid report span start"))?;
        let end = value[2]
            .as_u64()
            .filter(|end| *end >= start)
            .ok_or_else(|| invalid("invalid report span end"))?;
        spans.push(serde_json::json!({"artifact_id":expansion.copy(&source[0])?,"sha256":expansion.copy(&source[1])?,"start":start,"end":end}));
    }
    let profiles = rows(&body["profiles"])?;
    for profile in profiles {
        if profile.as_object().is_none_or(|fields| fields.len() != 3)
            || profile["id"]
                .as_str()
                .is_none_or(|id| !regen_core::valid_id(id))
            || profile["version"]
                .as_str()
                .is_none_or(|version| !regen_core::valid_version(version))
            || profile["sha256"]
                .as_str()
                .is_none_or(|digest| !regen_core::valid_digest(digest))
        {
            return Err(invalid("invalid report profile"));
        }
    }
    let mut origins = Vec::new();
    for value in rows(&body["origins"])? {
        let value = tuple(value, 6)?;
        if !(value[2].is_null() || value[2].is_string())
            || !matches!(
                value[3].as_str(),
                Some("native_json" | "native_converted" | "native_template" | "adapter_declared")
            )
            || !matches!(
                value[5].as_str(),
                Some("null" | "boolean" | "number" | "string" | "array" | "object" | "template")
            )
        {
            return Err(invalid("invalid report origin"));
        }
        origins.push(serde_json::json!({"span":expansion.copy(&spans[index(&value[0],spans.len())?])?,"profile":expansion.copy(&profiles[index(&value[1],profiles.len())?])?,
            "pointer":expansion.copy(&value[2])?,"basis":value[3],"adapter":if value[4].is_null(){Value::Null}else{expansion.copy(&profiles[index(&value[4],profiles.len())?])?},"value_kind":value[5]}));
    }
    let strings = field(&mut body, "strings")?.take();
    let strings = rows(&strings)?;
    if strings
        .iter()
        .any(|value| value.as_str().is_none_or(|text| text.len() > 4096))
    {
        return Err(invalid("invalid report identity string"));
    }
    let page = field(&mut body, "page")?;
    for value in field(page, "origins")?
        .as_object_mut()
        .ok_or_else(|| invalid("invalid origin map"))?
        .values_mut()
    {
        expansion.replace(value, &origins)?;
    }
    let rendering = field(page, "rendering")?;
    for dependency in field(rendering, "dependencies")?
        .as_array_mut()
        .ok_or_else(|| invalid("invalid dependency list"))?
    {
        expansion.replace(field(dependency, "from")?, &spans)?;
    }
    let observations = field(rendering, "observations")?;
    if (mode == GenerationMode::Full) == observations.is_null() {
        return Err(invalid(
            "rendering trace differs from the declared generation mode",
        ));
    }
    let mut none = Vec::new();
    let events = match observations {
        Value::Null => &mut none,
        Value::Array(events) => events,
        _ => return Err(invalid("invalid observation list")),
    };
    for event in events {
        let values = rows(event)?;
        let names: &[&str] = match values.first().and_then(Value::as_str) {
            Some("enter") => &["event", "span", "kind", "parent"],
            Some("exit") => &["event", "enter"],
            Some("lookup") => &[
                "event",
                "key",
                "frame",
                "kind",
                "iteration",
                "loop_key",
                "found",
                "direct",
                "binding",
                "consumer",
            ],
            Some("assignment") => &[
                "event",
                "key",
                "global",
                "frame",
                "declaration",
                "contributor_events",
            ],
            Some("argument") => &[
                "event",
                "key",
                "defaulted",
                "declaration",
                "contributor_events",
            ],
            Some("evaluate") => &["event", "span", "consumer", "executed"],
            Some("function") => &["event", "name", "direct", "origin_unknown", "consumer"],
            Some("loop_binding") => &["event", "frame", "value_name", "contributor_events"],
            Some("frame") => &["event", "id", "kind", "name", "template", "parent"],
            Some("pop" | "iteration") => &["event", "frame"],
            Some("safe") => &["event", "trusted", "consumer"],
            Some("emit") => &["event", "start", "end", "occurrences", "contributor_events"],
            _ => return Err(invalid("unknown observation event")),
        };
        if values.len() != names.len() {
            return Err(invalid("invalid observation tuple"));
        }
        // Charge newly materialized field names; move all existing values.
        expansion.remaining -= super::json_size(&names, expansion.remaining)?;
        let values = event
            .take()
            .as_array_mut()
            .map(std::mem::take)
            .ok_or_else(|| invalid("invalid observation tuple"))?;
        *event = Value::Object(
            names
                .iter()
                .zip(values)
                .map(|(name, value)| ((*name).to_owned(), value))
                .collect(),
        );
        match event["event"].as_str() {
            Some("enter" | "evaluate") => expansion.replace(field(event, "span")?, &spans)?,
            Some("lookup" | "function") => {
                let direct = field(event, "direct")?;
                if !direct.is_null() {
                    expansion.replace(field(direct, "span")?, &spans)?;
                }
            }
            Some("assignment" | "argument") => {
                let value = field(event, "declaration")?;
                if !value.is_null() {
                    expansion.replace(value, &spans)?;
                }
            }
            Some("exit" | "loop_binding" | "frame" | "pop" | "iteration" | "safe" | "emit") => (),
            _ => return Err(invalid("unknown observation event")),
        }
    }
    let (own_page, own_language, own_destination) = (
        page["id"].clone(),
        page["language"].clone(),
        page["destination"].clone(),
    );
    if !own_page.is_string() || !own_language.is_string() || !own_destination.is_string() {
        return Err(invalid("invalid page identity"));
    }
    for element in field(page, "elements")?
        .as_array_mut()
        .ok_or_else(|| invalid("invalid element list"))?
    {
        expansion.replace(field(element, "id")?, strings)?;
        expansion.replace(field(element, "origin")?, &origins)?;
        let (own_id, own_origin) = (element["id"].clone(), element["origin"].clone());
        for counterpart in field(element, "counterparts")?
            .as_array_mut()
            .ok_or_else(|| invalid("invalid counterpart list"))?
        {
            if counterpart.is_u64() {
                // The element's own page and language: restored from the element.
                expansion.replace(counterpart, strings)?;
                if *counterpart != own_language {
                    return Err(invalid("own counterpart names another language"));
                }
                let language = counterpart.take();
                *counterpart = serde_json::json!({"language":language,"available":true,"page_id":expansion.copy(&own_page)?,"element_id":expansion.copy(&own_id)?,
                    "destination":expansion.copy(&own_destination)?,"origins":[expansion.copy(&own_origin)?]});
                continue;
            }
            expansion.replace(field(counterpart, "language")?, strings)?;
            for key in ["page_id", "element_id", "destination"] {
                let value = field(counterpart, key)?;
                if !value.is_null() {
                    expansion.replace(value, strings)?;
                }
            }
            for value in field(counterpart, "origins")?
                .as_array_mut()
                .ok_or_else(|| invalid("invalid counterpart origins"))?
            {
                expansion.replace(value, &origins)?;
            }
        }
    }
    let navigation = field(page, "navigation")?.take();
    let elements = rows(&page["elements"])?;
    let mut decoded_navigation = Vec::new();
    for target in rows(&navigation)? {
        let target = tuple(target, 5)?;
        let path = rows(&target[0])?;
        if path.len() as u64 > limits.depth
            || path
                .iter()
                .any(|value| value.as_u64().is_none_or(|n| n > 1_073_741_824))
            || target[1].as_str().is_none_or(|tag| tag.len() > 256)
        {
            return Err(invalid("invalid native DOM navigation path"));
        }
        let mut selections = Vec::new();
        for selection in &target[2..] {
            let mut ids = Vec::new();
            for value in rows(selection)? {
                ids.push(expansion.copy(&elements[index(value, elements.len())?]["id"])?);
            }
            selections.push(Value::Array(ids));
        }
        let mut selections = selections.into_iter();
        decoded_navigation.push(
            serde_json::json!({"path":expansion.copy(&target[0])?,"tag":expansion.copy(&target[1])?,
            "content":selections.next().ok_or_else(|| invalid("missing content selection"))?,
            "text":selections.next().ok_or_else(|| invalid("missing text selection"))?,
            "template":selections.next().ok_or_else(|| invalid("missing template selection"))?}),
        );
    }
    *field(page, "navigation")? = Value::Array(decoded_navigation);
    let body = body
        .as_object_mut()
        .ok_or_else(|| invalid("invalid report body"))?;
    for key in ["sources", "profiles", "spans", "origins", "strings"] {
        body.remove(key);
    }
    Ok(Value::Object(std::mem::take(body)))
}
