// SPDX-License-Identifier: Apache-2.0
//! Validate compact page tables without materializing a second, expanded render trace.
use crate::editor::{position, positions, split, verified_text};
use crate::inputs::Inputs;
use crate::markdown::Markdown;
use crate::wire::{Wire, digest, identity};
use crate::{Catalog, Refusal, Result, require};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

// Charge repeated references even though the retained projection shares them.
struct Budget(usize);
impl Budget {
    fn charge(&mut self, size: usize) -> Result<()> {
        self.0 = self
            .0
            .checked_sub(size)
            .ok_or(Refusal("Page projection expansion exceeds limit"))?;
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
struct Origin {
    source: String,
    start: u64,
    end: u64,
    pointer: Option<String>,
    basis: String,
    adapter: Option<Value>,
    kind: String,
    cost: usize,
}

struct Tables<'a> {
    strings: &'a [Value],
    origins: Vec<Rc<Origin>>,
    budget: Budget,
}

fn pointer(value: &Value) -> Result<Option<&str>> {
    if value.is_null() {
        return Ok(None);
    }
    let text = value.text()?;
    require(
        text.len() <= 4096
            && (text.is_empty() || text.starts_with('/'))
            && text
                .split('~')
                .skip(1)
                .all(|tail| tail.starts_with(['0', '1'])),
        "Invalid original selector",
    )?;
    Ok(Some(text))
}

struct Span<'a> {
    source: &'a Value,
    resource: &'a str,
    start: u64,
    end: u64,
}

fn span_sources<'a>(root: &'a Value, body: &Value, budget: &mut Budget) -> Result<Vec<Span<'a>>> {
    let config = root.field("configuration")?;
    let mut artifacts = BTreeMap::from([(config.string("id")?, (config, "configuration"))]);
    for row in root.rows("resources")? {
        let source = row.field("artifact")?;
        artifacts.insert(source.string("id")?, (source, row.string("kind")?));
    }
    let mut sources = Vec::new();
    for row in body.field("sources")?.list()? {
        let [id, sha] = row.tuple()?;
        let (source, resource) = artifacts
            .remove(id.text()?)
            .ok_or(Refusal("Unknown or duplicate original source"))?;
        require(
            source.field("sha256")? == sha,
            "Unbound original source digest",
        )?;
        sources.push((source, resource));
    }
    let mut spans = Vec::new();
    for row in body.field("spans")?.list()? {
        let [index, start, end] = row.tuple()?;
        let &(source, resource) = index.at(&sources)?;
        let (start, end) = (start.number()?, end.number()?);
        require(
            start <= end && end <= source.field("bytes")?.number()?,
            "Unbound original source span",
        )?;
        budget.charge(288)?;
        spans.push(Span {
            source,
            resource,
            start,
            end,
        });
    }
    Ok(spans)
}

impl<'a> Tables<'a> {
    fn read(root: &Value, body: &'a Value, page: &Value, size: usize) -> Result<Self> {
        let mut count = page.field("elements")?.list()?.len();
        for name in ["sources", "profiles", "spans", "origins", "strings"] {
            count += body.field(name)?.list()?.len();
        }
        require(count <= 65536, "Page table population exceeds limit")?;
        let strings = body.field("strings")?.list()?;
        for value in strings {
            require(value.text()?.len() <= 4096, "Invalid page identity string")?;
        }
        let profiles = body.field("profiles")?.list()?;
        for profile in profiles {
            profile.profile()?;
        }
        let mut budget = Budget(64 * 1024 * 1024);
        budget.charge(size)?;
        let spans = span_sources(root, body, &mut budget)?;
        let mut origins = Vec::new();
        for row in body.field("origins")?.list()? {
            let [span, profile, selector, basis, adapter, kind] = row.tuple()?;
            let &Span {
                source,
                resource,
                start,
                end,
            } = span.at(&spans)?;
            require(
                profile.at(profiles)? == source.field("profile")?,
                "Mixed original source profile",
            )?;
            let pointer = pointer(selector)?;
            let basis = basis.text()?;
            let kind = kind.text()?;
            let template = resource == "template";
            require(
                matches!(
                    (basis, resource),
                    ("native_json", "configuration" | "data" | "generated_data")
                        | ("native_converted", "data")
                        | ("native_template", "template")
                        | ("adapter_declared", "original")
                ) && matches!(
                    kind,
                    "null" | "boolean" | "number" | "string" | "array" | "object" | "template"
                ) && (kind == "template") == template
                    && (!template || pointer.is_none())
                    && (basis == "adapter_declared") != adapter.is_null(),
                "Unknown original source basis",
            )?;
            let adapter = if adapter.is_null() {
                None
            } else {
                Some(adapter.at(profiles)?)
            };
            let cost = 800 + usize::from(adapter.is_some()) * 400 + pointer.map_or(0, str::len) * 2;
            budget.charge(cost)?;
            origins.push(Rc::new(Origin {
                source: source.string("id")?.to_owned(),
                start,
                end,
                pointer: pointer.map(str::to_owned),
                basis: basis.to_owned(),
                adapter: adapter.cloned(),
                kind: kind.to_owned(),
                cost,
            }));
        }
        rendering(
            page.field("rendering")?,
            body.field("generation")?.generation(false)?,
            spans.len(),
            &mut budget,
        )?;
        Ok(Self {
            strings,
            origins,
            budget,
        })
    }
    fn origin(&mut self, index: &Value) -> Result<&Rc<Origin>> {
        let origin = index.at(&self.origins)?;
        self.budget.charge(origin.cost)?;
        Ok(origin)
    }
    fn string(&mut self, index: &Value) -> Result<&'a str> {
        let text = index.at(self.strings)?.text()?;
        self.budget.charge(2 + 2 * text.len())?;
        Ok(text)
    }
}

fn optional_count(value: &Value) -> bool {
    value.is_null() || value.is_u64()
}

fn event_text(value: &Value) -> bool {
    value.is_string()
        || (value.closed("encoding bytes").is_ok()
            && value.get("encoding").is_some_and(|e| e == "utf8_hex")
            && value.get("bytes").and_then(Value::as_str).is_some_and(|s| {
                s.len().is_multiple_of(2) && s.bytes().all(|b| b.is_ascii_hexdigit())
            }))
}

fn direct(value: &Value) -> Result<Option<&Value>> {
    if value.is_null() {
        return Ok(None);
    }
    value.closed("pointer span")?;
    pointer(value.field("pointer")?)?;
    Ok(Some(value.field("span")?))
}

fn enter_kind(kind: &str) -> bool {
    matches!(
        kind,
        "text"
            | "interpolation"
            | "if"
            | "for"
            | "macro"
            | "include"
            | "import"
            | "extends"
            | "block"
            | "raw"
            | "set"
            | "super"
            | "filter"
            | "break"
            | "continue"
            | "comment"
    )
}

fn observation(row: &Value, count: usize) -> Result<Option<&Value>> {
    let (event, fields) = row
        .list()?
        .split_first()
        .ok_or(Refusal("Invalid page observation"))?;
    let edges = |v: &Value| {
        v.as_array().is_some_and(|refs| {
            refs.iter()
                .all(|r| r.as_u64().is_some_and(|n| n < count as u64))
        })
    };
    match (event.text()?, fields) {
        ("enter", [index, kind, parent]) if optional_count(parent) && enter_kind(kind.text()?) => {
            Ok(Some(index))
        }
        ("evaluate", [index, consumer, executed])
            if optional_count(consumer) && executed.is_boolean() =>
        {
            Ok(Some(index))
        }
        (
            "lookup",
            [
                key,
                frame,
                kind,
                iteration,
                loop_key,
                found,
                value,
                binding,
                consumer,
            ],
        ) if event_text(key)
            && optional_count(frame)
            && matches!(kind.text()?, "context" | "binding" | "loop")
            && optional_count(iteration)
            && (loop_key.is_null() || event_text(loop_key))
            && found.is_boolean()
            && optional_count(binding)
            && optional_count(consumer) =>
        {
            direct(value)
        }
        ("function", [name, value, unknown, consumer])
            if name.is_string() && unknown.is_boolean() && optional_count(consumer) =>
        {
            direct(value)
        }
        ("assignment", [key, global, frame, declaration, refs])
            if key.is_string() && global.is_boolean() && frame.is_u64() && edges(refs) =>
        {
            Ok((!declaration.is_null()).then_some(declaration))
        }
        ("argument", [key, defaulted, declaration, refs])
            if key.is_string() && defaulted.is_boolean() && edges(refs) =>
        {
            Ok((!declaration.is_null()).then_some(declaration))
        }
        ("exit" | "pop" | "iteration", [index]) if index.is_u64() => Ok(None),
        ("loop_binding", [frame, name, refs])
            if frame.is_u64() && name.is_string() && edges(refs) =>
        {
            Ok(None)
        }
        ("frame", [id, kind, name, template, parent])
            if id.is_u64()
                && matches!(kind.text()?, "macro" | "include" | "loop")
                && name.is_string()
                && template.is_string()
                && parent.is_u64() =>
        {
            Ok(None)
        }
        ("safe", [trusted, consumer]) if trusted.is_boolean() && optional_count(consumer) => {
            Ok(None)
        }
        ("emit", [start, end, occurrences, refs])
            if start.number()? <= end.number()? && edges(occurrences) && edges(refs) =>
        {
            Ok(None)
        }
        _ => Err(Refusal("Unknown or malformed page observation")),
    }
}

fn rendering(render: &Value, full: bool, spans: usize, budget: &mut Budget) -> Result<()> {
    render
        .closed("implementation dependencies observations static_branches_are_runtime_coverage")?;
    require(
        render.string("implementation")? == "tera/1.20.1-regen.2"
            && render.field("static_branches_are_runtime_coverage")? == false,
        "Invalid rendering record",
    )?;
    let mut span = |value: &Value| {
        require(
            value.number()? < spans as u64,
            "Invalid rendering span reference",
        )?;
        budget.charge(288)
    };
    let dependencies = render.field("dependencies")?.list()?;
    require(dependencies.len() <= 16384, "Rendering dependency limit")?;
    for dependency in dependencies {
        dependency.closed("template from target present kind group candidate ignore_missing")?;
        require(
            dependency.field("template")?.is_string()
                && dependency.field("target")?.is_string()
                && dependency.field("present")?.is_boolean()
                && matches!(dependency.string("kind")?, "include" | "extends" | "import")
                && dependency.field("group")?.is_u64()
                && dependency.field("candidate")?.is_u64()
                && dependency.field("ignore_missing")?.is_boolean(),
            "Invalid rendering dependency",
        )?;
        span(dependency.field("from")?)?;
    }
    let trace = render.field("observations")?;
    require(
        full != trace.is_null(),
        "Rendering trace differs from the declared generation mode",
    )?;
    if !full {
        return Ok(());
    }
    let trace = trace.list()?;
    for row in trace {
        if let Some(index) = observation(row, trace.len())? {
            span(index)?;
        }
    }
    budget.charge(trace.len() * 128)
}

#[derive(Debug, Clone)]
struct Occurrence {
    id: Rc<str>,
    origin: Rc<Origin>,
}

fn elements(
    root: &Value,
    entry: &Value,
    page: &Value,
    tables: &mut Tables<'_>,
    output_len: u64,
) -> Result<Vec<Occurrence>> {
    let mut elements = Vec::new();
    let mut ids = BTreeMap::new();
    let mut sources = BTreeSet::new();
    let rows = page.field("elements")?.list()?;
    for element in rows {
        element.closed("id structure output_start output_end origin counterparts")?;
        let id = identity(tables.string(element.field("id")?)?)?;
        let origin = tables.origin(element.field("origin")?)?.clone();
        let selectable = match origin.basis.as_str() {
            "native_template" => true,
            "adapter_declared" => {
                origin.pointer.as_deref() != Some("")
                    && (origin.pointer.is_some()
                        || !matches!(origin.kind.as_str(), "object" | "array"))
            }
            _ => origin.pointer.is_some(),
        };
        require(selectable, "Unbound original selector")?;
        let (start, end) = (
            element.field("output_start")?.number()?,
            element.field("output_end")?.number()?,
        );
        require(
            start < end
                && end <= output_len
                && ids
                    .insert(id, (element.string("structure")?, origin.clone()))
                    .is_none(),
            "Invalid source occurrence",
        )?;
        sources.insert(origin.source.clone());
        elements.push(Occurrence {
            id: id.into(),
            origin,
        });
    }
    let expected = entry.rows("source_ids")?;
    require(
        sources.len() == expected.len()
            && expected
                .iter()
                .all(|v| v.as_str().is_some_and(|s| sources.contains(s))),
        "Mixed source page locator",
    )?;
    check_counterparts(root, page, tables, &elements, &ids)?;
    Ok(elements)
}

fn check_counterparts(
    root: &Value,
    page: &Value,
    tables: &mut Tables<'_>,
    elements: &[Occurrence],
    ids: &BTreeMap<&str, (&str, Rc<Origin>)>,
) -> Result<()> {
    let rows = page.field("elements")?.list()?;
    let mut pages = BTreeMap::new();
    for row in root.rows("page_reports")? {
        pages.insert(row.string("id")?, row);
    }
    let mut languages = BTreeSet::new();
    for lang in root.rows("languages")? {
        languages.insert(lang.string("code")?);
    }
    for (row, element) in rows.iter().zip(elements) {
        let counterparts = row.field("counterparts")?.list()?;
        require(
            counterparts.len() == languages.len(),
            "Incomplete counterpart report",
        )?;
        let mut seen = BTreeSet::new();
        for other in counterparts {
            let language = if other.is_number() {
                let code = tables.string(other)?;
                require(
                    code == page.string("language")?,
                    "Mixed page report: own counterpart names another language",
                )?;
                tables.budget.charge(
                    element.origin.cost
                        + page.string("destination")?.len()
                        + page.string("id")?.len()
                        + element.id.len(),
                )?;
                code
            } else {
                other.closed("language available page_id element_id destination origins")?;
                let code = tables.string(other.field("language")?)?;
                let refs = other.field("origins")?.list()?;
                match (other.field("available")?.as_bool(), refs) {
                    (Some(false), []) if code != page.string("language")? => {
                        for key in ["page_id", "element_id", "destination"] {
                            require(
                                other.field(key)?.is_null(),
                                "Unavailable counterpart has a target",
                            )?;
                        }
                    }
                    (Some(true), [origin]) => {
                        let target = tables.string(other.field("page_id")?)?;
                        let target_page =
                            pages.get(target).ok_or(Refusal("Mixed counterpart page"))?;
                        let id = identity(tables.string(other.field("element_id")?)?)?;
                        let destination = tables.string(other.field("destination")?)?;
                        require(
                            target_page.string("language")? == code
                                && target_page.field("translation_id")?
                                    == page.field("translation_id")?
                                && target_page.string("destination")? == destination,
                            "Mixed counterpart page",
                        )?;
                        let source = tables.origin(origin)?;
                        require(
                            target_page
                                .rows("source_ids")?
                                .iter()
                                .any(|id| id == &source.source),
                            "Mixed counterpart source page locator",
                        )?;
                        if target == page.string("id")? {
                            let (structure, expected) =
                                ids.get(id).ok_or(Refusal("Unknown counterpart source"))?;
                            require(
                                id == &*element.id
                                    && *structure == row.string("structure")?
                                    && expected == source,
                                "Mixed counterpart source selector",
                            )?;
                        }
                    }
                    _ => return Err(Refusal("Mixed counterpart report")),
                }
                code
            };
            require(
                languages.contains(language) && seen.insert(language),
                "Mixed counterpart language",
            )?;
        }
    }
    Ok(())
}

#[derive(Debug)]
struct Target {
    tag: String,
    content: Vec<Occurrence>,
    text: Vec<Occurrence>,
    template: Vec<Occurrence>,
}

#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct Page {
    inputs: Inputs,
    markdown: Option<Rc<Markdown>>,
    pending: Vec<Selection>,
    document: Option<Document>,
    navigation: BTreeMap<Vec<u32>, Target>,
    stale: Option<&'static str>,
    id: String,
    destination: String,
}

impl Page {
    pub(crate) fn decode(
        root: &Value,
        entry: &Value,
        body: &Value,
        output_len: u64,
        (dom, same_marker): (&str, bool),
        size: usize,
        catalog: Option<&Catalog>,
    ) -> Result<Self> {
        let page = body.field("page")?;
        page.closed("id translation_id language destination context_artifact origins rendering elements navigation dom_sha256")?;
        for key in ["id", "translation_id", "language", "destination"] {
            require(
                page.field(key)? == entry.field(key)?,
                "Mixed page report identity",
            )?;
        }
        page.field("context_artifact")?.artifact()?;
        let expected = page.string("dom_sha256")?;
        require(digest(expected), "Invalid DOM SHA-256")?;
        let stale = if dom != expected {
            Some("Native/browser DOM differs — exact source unavailable")
        } else if !same_marker {
            Some("Page changed — reload the generated site")
        } else {
            None
        };
        let mut tables = Tables::read(root, body, page, size)?;
        for index in page
            .field("origins")?
            .as_object()
            .ok_or(Refusal("Invalid page origin map"))?
            .values()
        {
            tables.origin(index)?;
        }
        let elements = elements(root, entry, page, &mut tables, output_len)?;
        let destination = page.string("destination")?;
        let inputs = Inputs::read(root, page)?;
        let markdown = catalog.and_then(|c| c.markdown.get(destination)).cloned();
        let navigation = navigation(
            body,
            &elements,
            &mut tables.budget,
            markdown.as_deref(),
            inputs.normalized.as_deref(),
        )?;
        Ok(Self {
            inputs,
            markdown,
            pending: Vec::new(),
            document: None,
            navigation,
            stale,
            id: page.string("id")?.to_owned(),
            destination: destination.to_owned(),
        })
    }
}

const AMBIGUOUS_OWNER: &str = "Ambiguous native DOM occurrence ownership";

// A preview can emit several complete start tags from one trusted interpolation.
// Check each shared pair once against the trace, never against a tag or its text.
fn check_fragments(
    body: &Value,
    page: &Value,
    elements: &[Occurrence],
    pairs: BTreeMap<u64, (&Value, &Value)>,
) -> Result<()> {
    let rows = page.field("elements")?.list()?;
    let origins = body.field("origins")?.list()?;
    let mut pending = BTreeMap::new();
    for (value, template) in pairs.into_values() {
        let origin = &value.at(elements)?.origin;
        let value = value.at(rows)?;
        let template = template.at(rows)?;
        let [span, ..] = template.field("origin")?.at(origins)?.tuple::<6>()?;
        let start = value.field("output_start")?.number()?;
        let end = value.field("output_end")?.number()?;
        require(
            origin.basis == "native_json"
                && origin.kind == "string"
                && start == template.field("output_start")?.number()?
                && end == template.field("output_end")?.number()?
                && pending.insert((start, end), span).is_none(),
            AMBIGUOUS_OWNER,
        )?;
    }

    let trace = page.field("rendering")?.field("observations")?.list()?;
    let mut trusted = BTreeMap::new();
    for row in trace {
        match row.list()? {
            [event, flag, consumer] if event == "safe" && flag == true && !consumer.is_null() => {
                if let [enter, span, kind, _] = consumer.at(trace)?.list()?
                    && enter == "enter"
                    && kind == "interpolation"
                {
                    trusted.insert(consumer.number()?, span);
                }
            }
            [event, start, end, occurrences, _] if event == "emit" => {
                if let Some(span) = pending.remove(&(start.number()?, end.number()?)) {
                    let contributors = occurrences
                        .list()?
                        .iter()
                        .filter_map(|index| trusted.get(&index.as_u64()?));
                    require(contributors.eq([&span]), AMBIGUOUS_OWNER)?;
                }
            }
            _ => {}
        }
    }
    require(pending.is_empty(), AMBIGUOUS_OWNER)
}

fn navigation(
    body: &Value,
    elements: &[Occurrence],
    budget: &mut Budget,
    markdown: Option<&Markdown>,
    normalized: Option<&str>,
) -> Result<BTreeMap<Vec<u32>, Target>> {
    let page = body.field("page")?;
    let rows = page.field("navigation")?.list()?;
    require(rows.len() <= 100_000, "Invalid page report population")?;
    let mut navigation = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut shared = BTreeMap::new();
    let mut matched = 0;
    for row in rows {
        let [path, tag, content, text, template] = row.tuple()?;
        let tag = tag.text()?;
        require(
            (1..=64).contains(&path.list()?.len())
                && (1..=256).contains(&tag.len())
                && !tag.contains(char::is_whitespace),
            "Invalid native DOM path",
        )?;
        let path = path
            .list()?
            .iter()
            .map(|n| {
                u32::try_from(n.number()?).map_err(|_overflow| Refusal("Invalid native DOM path"))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut select = |values: &[Value], template: bool| -> Result<Vec<Occurrence>> {
            let mut ids = BTreeSet::new();
            let mut result = Vec::new();
            for index in values {
                let item = index.at(elements)?;
                require(
                    ids.insert(&item.id) && (item.origin.kind == "template") == template,
                    "Unknown or mixed DOM source occurrence",
                )?;
                budget.charge(item.id.len() + 2)?;
                result.push(item.clone());
            }
            Ok(result)
        };
        // Every other shape, including a direct-text claim, is exclusive.
        let (content, text, template) = (content.list()?, text.list()?, template.list()?);
        let pair = match (content, text, template) {
            ([value], [], [owner]) => Some((value, owner)),
            _ => None,
        };
        let content = select(content, false)?;
        let text = select(text, false)?;
        let template = select(template, true)?;
        if let Some(range) = markdown.and_then(|m| m.ranges.get(&path)) {
            let (value, owner) = pair.ok_or(Refusal(AMBIGUOUS_OWNER))?;
            let origin = &value.at(elements)?.origin;
            require(
                range.tag == tag
                    && normalized == Some(&origin.source)
                    && origin.pointer.as_deref() == Some(range.pointer),
                "Markdown range differs from the native DOM contributor",
            )?;
            // Even a single mapped tag must belong to a trusted interpolation.
            shared.insert(value.number()?, (value, owner));
            matched += 1;
        }
        for item in content.iter().chain(&template) {
            if let Some(first) = owners.insert(item.id.clone(), pair) {
                let (value, owner) = pair.ok_or(Refusal(AMBIGUOUS_OWNER))?;
                require(first == pair, AMBIGUOUS_OWNER)?;
                shared.insert(value.number()?, (value, owner));
            }
        }
        require(
            text.len() <= 1
                && text.iter().all(|t| {
                    matches!(
                        t.origin.kind.as_str(),
                        "null" | "boolean" | "number" | "string"
                    ) && content.iter().any(|e| t.id == e.id)
                }),
            "Direct text must be one exact native scalar content occurrence",
        )?;
        require(
            navigation
                .insert(
                    path,
                    Target {
                        tag: tag.to_owned(),
                        content,
                        text,
                        template,
                    },
                )
                .is_none(),
            "Ambiguous native DOM path",
        )?;
    }
    require(
        markdown.is_none_or(|m| matched == m.ranges.len()),
        "Markdown range has no native DOM target",
    )?;
    if !shared.is_empty() {
        check_fragments(body, page, elements, shared)?;
    }
    Ok(navigation)
}

#[derive(Debug)]
enum Document {
    Normalized(Vec<u32>),
    Original {
        id: String,
        span: Option<(usize, usize)>,
    },
}

#[derive(Debug)]
struct Selection {
    origin: Rc<Origin>,
    ids: Vec<Rc<str>>,
    role: &'static str,
}

impl Selection {
    // Keep every binding for verification. Only the displayed locations
    // collapse equal intervals, and only a shared pointer labels one.
    fn same_range(&self, other: &Self) -> bool {
        self.origin.source == other.origin.source
            && self.origin.start == other.origin.start
            && self.origin.end == other.origin.end
    }

    fn pointer(&self, others: &[Self]) -> Option<&str> {
        self.origin.pointer.as_deref().filter(|_| {
            others
                .iter()
                .all(|s| s.origin.pointer == self.origin.pointer)
        })
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Page {
    /// Return only paths for which the browser must retain DOM object identity.
    /// # Errors
    /// Returns a serialization error if the path list cannot be encoded.
    pub fn paths(&self) -> Result<String> {
        Ok(serde_json::to_string(
            &self.navigation.keys().collect::<Vec<_>>(),
        )?)
    }
    #[must_use]
    pub fn stale(&self) -> bool {
        self.stale.is_some()
    }
    #[must_use]
    pub fn id(&self) -> String {
        self.id.clone()
    }
    #[must_use]
    pub fn destination(&self) -> String {
        self.destination.clone()
    }

    /// A single logical label, or only the number and type of distinct contributors.
    /// # Errors
    /// Refuses stale, detached and non-native targets rather than guessing.
    pub fn select(
        &self,
        path: &[u32],
        tag: &str,
        mode: &str,
        attachment: &str,
        marker_changed: bool,
    ) -> Result<String> {
        require(!marker_changed, "Page changed — reload the generated site")?;
        let (basis, selections) = self.resolve(path, tag, mode, attachment)?;
        let count = selections.chunk_by(Selection::same_range).count();
        if let [one, others @ ..] = selections.as_slice()
            && count == 1
        {
            let source = &self.inputs.get(&one.origin.source)?.name;
            let mut ids: Vec<&str> = selections
                .iter()
                .flat_map(|s| s.ids.iter().map(AsRef::as_ref))
                .collect();
            ids.sort_unstable();
            Ok(
                json!({"ids":ids, "basis":basis, "source":source, "pointer":one.pointer(others),
                "start":one.origin.start, "end":one.origin.end})
                .to_string(),
            )
        } else {
            Ok(json!({"count":count, "basis":basis}).to_string())
        }
    }

    /// Return the distinct inputs needed for this selection. No host-supplied
    /// offset or occurrence ID participates in the choice.
    /// # Errors
    /// Refuses stale, changed, missing and unbound targets.
    pub fn locate(
        &mut self,
        path: &[u32],
        tag: &str,
        mode: &str,
        attachment: &str,
    ) -> Result<String> {
        self.pending.clear();
        self.document = None;
        let (basis, selections) = self.resolve(path, tag, mode, attachment)?;
        self.pending = selections;
        let mut inputs = Vec::new();
        let mut remaining = self.pending.as_slice();
        while let Some(first) = remaining.first() {
            let artifact = &first.origin.source;
            let (group, rest) =
                remaining.split_at(remaining.partition_point(|s| s.origin.source == *artifact));
            remaining = rest;
            let input = self.inputs.get(artifact)?;
            let normalized = basis == "native"
                && self.inputs.normalized.as_ref() == Some(artifact)
                && group.iter().all(|s| s.origin.basis == "native_json");
            if normalized {
                self.document = Some(Document::Normalized(path.to_vec()));
            }
            inputs.push(
                json!({"artifact":artifact, "source":input.name, "sha256":input.sha256,
                "bytes":input.bytes, "normalized":normalized}),
            );
        }
        Ok(serde_json::to_string(&inputs)?)
    }

    /// Resolve native content of this page through its authenticated normalized input.
    /// # Errors
    /// Refuses another page, an unproved origin, a copy or a mixed Markdown binding.
    pub fn document(&mut self, normalized_bytes: &[u8], artifact: &str) -> Result<String> {
        let Some(Document::Normalized(path)) = self.document.take() else {
            return Err(Refusal(
                "Select native guide content before requesting a document",
            ));
        };
        let group = self.pending.iter().filter(|s| s.origin.source == artifact);
        let document = self.inputs.document(
            normalized_bytes,
            artifact,
            &self.destination,
            group.map(|s| (s.origin.pointer.as_deref(), s.origin.start, s.origin.end)),
        )?;
        let id = document.string("artifact")?;
        require(
            self.markdown.as_ref().is_none_or(|m| m.artifact == id),
            "Markdown ranges belong to a different document",
        )?;
        // All indirect references to this original collapse to one document.
        // A missing span is distinct from a zero-length byte selection.
        let range = self.markdown.as_ref().and_then(|m| m.ranges.get(&path));
        self.pending.retain(|s| s.origin.source != artifact);
        self.document = Some(Document::Original {
            id: id.to_owned(),
            span: range.map(|r| (r.start, r.end)),
        });
        Ok(document.to_string())
    }

    /// Verify the registered original before offering any of its editor locations.
    /// # Errors
    /// Refuses unknown inputs, changed bytes and unrepresentable source ranges.
    pub fn choices(&self, artifact: &str, bytes: &[u8]) -> Result<String> {
        self.locations(artifact, bytes, false)
    }

    /// Return the verified source byte intervals alongside editor locations.
    /// # Errors
    /// Refuses the same invalid selections, bytes and offsets as `choices`.
    pub fn edit_choices(&self, artifact: &str, bytes: &[u8]) -> Result<String> {
        self.locations(artifact, bytes, true)
    }

    fn locations(&self, artifact: &str, bytes: &[u8], editing: bool) -> Result<String> {
        let input = self.inputs.get(artifact)?;
        require(
            bytes.len() as u64 == input.bytes,
            "Original source length differs",
        )?;
        let text = verified_text(bytes, &input.sha256)?;
        if let Some(Document::Original { id, span }) = &self.document
            && id == artifact
        {
            if let Some(page) = &self.markdown {
                for range in page.ranges.values() {
                    split(text, range.start)?;
                    split(text, range.end)?;
                }
            }
            return match span {
                Some((start, end)) if editing => Ok(json!([{
                    "role":"markdown", "range":position(text, *start, *end)?,
                    "byte_start":start, "byte_end":end, "value_kind":"markdown"
                }])
                .to_string()),
                Some((start, end)) => Ok(
                    json!([{"role":"markdown", "range":position(text, *start, *end)?}]).to_string(),
                ),
                None => Ok(json!([{"role":"document"}]).to_string()),
            };
        }
        let locations = self
            .pending
            .chunk_by(Selection::same_range)
            .filter_map(<[_]>::split_first)
            .filter(|(s, _)| s.origin.source == artifact);
        let offset = |n: u64| usize::try_from(n).map_err(|_large| Refusal("Invalid source offset"));
        let spans = locations
            .clone()
            .map(|(s, _)| Ok((offset(s.origin.start)?, offset(s.origin.end)?)))
            .collect::<Result<Vec<_>>>()?;
        require(!spans.is_empty(), "Not a selected source")?;
        let choices = locations
            .zip(positions(text, &spans)?)
            .map(|((s, others), range)| {
                let role = if others.iter().all(|other| other.role == s.role) {
                    s.role
                } else {
                    "content"
                };
                if editing {
                    json!({"role":role, "pointer":s.pointer(others), "range":range,
                        "byte_start":s.origin.start, "byte_end":s.origin.end,
                        "value_kind":s.origin.kind, "basis":s.origin.basis})
                } else {
                    json!({"role":role, "pointer":s.pointer(others), "range":range})
                }
            })
            .collect::<Value>();
        Ok(choices.to_string())
    }
}

impl Page {
    fn resolve(
        &self,
        path: &[u32],
        tag: &str,
        mode: &str,
        attachment: &str,
    ) -> Result<(&'static str, Vec<Selection>)> {
        if let Some(reason) = self.stale {
            return Err(Refusal(reason));
        }
        require(
            matches!(attachment, "exact" | "owner" | "copy"),
            "No exact attached DOM ownership",
        )?;
        let target = self
            .navigation
            .get(path)
            .filter(|t| t.tag == tag)
            .ok_or(Refusal("No exact native DOM ownership"))?;
        let copied = attachment != "exact";
        if copied {
            require(
                target.text.len() == 1,
                "No single exact native scalar text occurrence",
            )?;
        }
        let (items, basis, missing) = match (mode, attachment) {
            ("content", "exact") => (&target.content, "native", "No exact content contributor"),
            ("content", _) => (
                &target.text,
                "observed-copy",
                "No single exact native scalar text occurrence",
            ),
            ("template", "copy") => {
                return Err(Refusal("Observed text copy has no native template owner"));
            }
            ("template", _) => (
                &target.template,
                "native-owner",
                "No exact template contributor",
            ),
            _ => return Err(Refusal("Unknown selection mode")),
        };
        require(items.len() <= 256, "Ambiguous source contributions")?;
        require(!items.is_empty(), missing)?;
        // Equal ranges stay adjacent, but a different pointer or basis must
        // still participate in normalized input and document checks.
        let mut groups = BTreeMap::new();
        for item in items {
            let origin = &item.origin;
            let key = (
                &origin.source,
                origin.start,
                origin.end,
                &origin.pointer,
                &origin.basis,
            );
            let role = if mode == "template" {
                "template"
            } else if let Some(direct) = target.text.first() {
                if direct.id == item.id {
                    "text"
                } else {
                    "attribute"
                }
            } else {
                "content"
            };
            let selection = groups.entry(key).or_insert_with(|| Selection {
                origin: origin.clone(),
                ids: Vec::new(),
                role,
            });
            if selection.role != role {
                selection.role = "content";
            }
            selection.ids.push(item.id.clone());
        }
        Ok((basis, groups.into_values().collect()))
    }
}
