// SPDX-License-Identifier: Apache-2.0
//! Bind native source-start-tag DOM paths to their own emitted bytes. Never
//! search text, climb a DOM ancestor, or assign an anchor's label to its image.
use super::{Element, GenerationMode, Origin, Resource, ResourceKind};
use crate::html::{self, DomNode, NodeValue};
use crate::template::Observation;
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::ops::Range;

#[derive(Debug, Serialize)]
pub struct Target {
    pub path: Vec<usize>,
    pub tag: String,
    /// Byte offset of this native start tag inside a verbatim, trusted string
    /// emission in a preview. Only meaningful with a single content owner.
    /// The private adapter join is not part of the site report.
    #[serde(skip)]
    pub fragment_start: Option<usize>,
    pub content: Vec<String>,
    /// Direct text emits only; start-tag attributes are never copy authority.
    pub text: Vec<String>,
    pub template: Vec<String>,
}

#[derive(Clone, Copy)]
pub(super) enum Projection<'a> {
    Compacted {
        original: &'a [u8],
        offsets: &'a super::page_stage::OffsetMap,
    },
    Preview(&'a [Observation]),
}

pub(super) fn project(
    document: &html::HtmlDocument<'_>,
    elements: &mut Vec<Element>,
    resources: &[Resource<'_>],
    page: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    projection: Option<Projection<'_>>,
) -> Result<Vec<Target>> {
    #[cfg(test)]
    super::collection_tests::COUNTS.with_borrow_mut(|n| n.projections += 1);
    let mut starts = BTreeMap::new();
    let mut targets = Vec::new();
    walk(
        document.tree(),
        &mut Vec::new(),
        &mut starts,
        &mut targets,
        limits,
    )?;
    let owned = owned_ranges(document, &starts, &targets, cancel)?;
    let mut edges = 0u64;
    // Only native DOM selectors become editor navigation entries. Ancestor
    // emissions remain in the complete rendering trace, not duplicated here
    // and once again for every locale.
    if elements.len() as u64 > limits.memory_bytes {
        return Err(Error::limit("site navigation selection storage"));
    }
    let mut selected = Vec::new();
    selected
        .try_reserve_exact(elements.len())
        .map_err(|_| Error::limit("site navigation selection storage"))?;
    selected.resize(elements.len(), false);
    let (original, offsets) = match projection {
        Some(Projection::Compacted { original, offsets }) => (original, Some(offsets)),
        _ => (document.serialize(), None),
    };
    let templates = TemplateOrigins {
        elements,
        resources,
        page,
        limits,
        cancel,
        original,
        offsets,
    };
    if let Some(Projection::Preview(events)) = projection {
        templates.fragments(
            events,
            &starts,
            &owned,
            &mut targets,
            &mut selected,
            &mut edges,
        )?;
    }
    let mut precise = Vec::new();
    for (target, ranges) in targets.iter_mut().zip(&owned) {
        crate::check(cancel)?;
        if let Some(tag) = ranges.first() {
            templates.add_tag(target, tag, &mut precise)?;
        }
        select_content(
            target,
            ranges,
            elements,
            &mut selected,
            &mut edges,
            limits,
            templates.offsets,
        )?;
    }
    let mut index = 0;
    elements.retain_mut(|element| {
        let keep = selected[index];
        index += 1;
        if keep && let Some(offsets) = offsets {
            element.output_start = offsets.output(element.output_start);
            element.output_end = offsets.output(element.output_end);
        }
        keep
    });
    regen_core::site_accounting::admit_count(
        "site precise template entries",
        (elements.len() + precise.len()) as u64,
        limits,
        |l| l.units,
    )?;
    elements.extend(precise);
    Ok(targets)
}

fn walk(
    node: &DomNode,
    path: &mut Vec<usize>,
    starts: &mut BTreeMap<usize, usize>,
    targets: &mut Vec<Target>,
    limits: &Limits,
) -> Result<()> {
    regen_core::site_accounting::admit_count(
        "site DOM navigation path depth",
        path.len() as u64,
        limits,
        |l| l.depth,
    )?;
    if let NodeValue::Element { local, .. } = &node.value
        && node.origin == "source_start_tag"
        && let Some(span) = &node.source
    {
        regen_core::site_accounting::admit_count(
            "site DOM navigation targets",
            targets.len() as u64 + 1,
            limits,
            |l| l.units,
        )?;
        starts.insert(span.start, targets.len());
        targets.push(Target {
            path: path.clone(),
            tag: local.clone(),
            fragment_start: None,
            content: Vec::new(),
            text: Vec::new(),
            template: Vec::new(),
        });
    }
    // Template contents are inert, not live document children.
    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        walk(child, path, starts, targets, limits)?;
        path.pop();
    }
    Ok(())
}

fn owned_ranges(
    document: &html::HtmlDocument<'_>,
    starts: &BTreeMap<usize, usize>,
    targets: &[Target],
    cancel: &dyn Cancellation,
) -> Result<Vec<Vec<Range<usize>>>> {
    let bytes = document.serialize();
    let mut ranges_by_target: Vec<Vec<Range<usize>>> =
        (0..targets.len()).map(|_| Vec::new()).collect();
    let mut stack: Vec<(&str, Option<usize>)> = Vec::new();
    let mut previous = 0;
    for token in &document.tokens {
        crate::check(cancel)?;
        if let Some((_, Some(owner))) = stack.last()
            && !document.recovered_input
            && previous < token.span.start
            && let Some(ranges) = ranges_by_target.get_mut(*owner)
        {
            ranges.push(previous..token.span.start);
        }
        match token.kind {
            "start_tag" => {
                let name = token.name.as_deref().unwrap_or("");
                let owner = starts.get(&token.span.start).copied();
                // HTML may implicitly close/reparent nodes. Do not resume a
                // lexical ancestor which is not this native DOM parent.
                if let (Some(owner), Some((_, Some(parent)))) = (owner, stack.last())
                    && let Some(target) = targets.get(owner)
                    && let Some(parent) = targets.get(*parent)
                    && target.path.get(..target.path.len().saturating_sub(1))
                        != Some(parent.path.as_slice())
                {
                    stack.clear();
                }
                if let Some(ranges) = owner.and_then(|owner| ranges_by_target.get_mut(owner)) {
                    ranges.push(token.span.start..token.span.end);
                }
                let void = matches!(
                    name,
                    "area"
                        | "base"
                        | "br"
                        | "col"
                        | "embed"
                        | "hr"
                        | "img"
                        | "input"
                        | "link"
                        | "meta"
                        | "param"
                        | "source"
                        | "track"
                        | "wbr"
                );
                let self_closed =
                    bytes.get(token.span.end.saturating_sub(2)..token.span.end) == Some(b"/>");
                if !void && !self_closed {
                    stack.push((name, owner));
                }
            }
            "end_tag" => {
                if stack
                    .last()
                    .is_some_and(|(name, _)| Some(*name) == token.name.as_deref())
                {
                    stack.pop();
                } else {
                    stack.clear();
                }
            }
            _ => (),
        }
        previous = token.span.end;
    }
    Ok(ranges_by_target)
}

struct TemplateOrigins<'a, 'r> {
    elements: &'a [Element],
    resources: &'a [Resource<'r>],
    page: &'a str,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    original: &'a [u8],
    offsets: Option<&'a super::page_stage::OffsetMap>,
}

type SpanKey<'a> = (&'a str, &'a str, usize, usize);

fn span_key(span: &crate::SourceSpan) -> SpanKey<'_> {
    (&span.artifact_id, &span.sha256, span.start, span.end)
}

impl TemplateOrigins<'_, '_> {
    // A guide inserts a normalized HTML string as a single trusted emission.
    // Bind only complete native start tags inside that verbatim emission. Its
    // scalar and interpolation own the markup, not an exact text-copy span.
    fn fragments(
        &self,
        events: &[Observation],
        starts: &BTreeMap<usize, usize>,
        owned: &[Vec<Range<usize>>],
        targets: &mut [Target],
        selected: &mut [bool],
        edges: &mut u64,
    ) -> Result<()> {
        let mut trusted = HashSet::new();
        for event in events {
            crate::check(self.cancel)?;
            if let Observation::Safe {
                trusted: true,
                consumer: Some(index),
            } = event
                && let Some(Observation::Enter {
                    kind: "interpolation",
                    span,
                    ..
                }) = events.get(*index)
            {
                trusted.insert(span_key(span));
            }
        }
        if trusted.is_empty() {
            return Ok(());
        }
        let mut base = 0;
        for group in self
            .elements
            .chunk_by(|a, b| (a.output_start, a.output_end) == (b.output_start, b.output_end))
        {
            crate::check(self.cancel)?;
            let at = base;
            base += group.len();
            let Some((value, template)) = self.fragment(group, &trusted) else {
                continue;
            };
            let mut used = false;
            for (start, index) in starts.range(value.output_start..value.output_end) {
                crate::check(self.cancel)?;
                let Some(tag) = owned.get(*index).and_then(|ranges| ranges.first()) else {
                    continue;
                };
                if tag.start != *start || tag.end > value.output_end {
                    continue;
                }
                *edges += 2;
                regen_core::site_accounting::admit_count(
                    "site DOM navigation edges",
                    *edges,
                    self.limits,
                    |l| l.units.min(l.memory_bytes / 512),
                )?;
                let target = targets
                    .get_mut(*index)
                    .ok_or_else(|| super::invalid("missing DOM target"))?;
                target.fragment_start = Some(tag.start - value.output_start);
                // A single tag covering the entire emit is already a direct
                // content contributor in select_content.
                if (tag.start, tag.end) != (value.output_start, value.output_end) {
                    target.content.push(value.id.clone());
                }
                target.template.push(template.id.clone());
                used = true;
            }
            if used {
                for (element, keep) in group.iter().zip(selected.iter_mut().skip(at)) {
                    *keep = element.id == value.id || element.id == template.id;
                }
            }
        }
        Ok(())
    }

    fn fragment<'a>(
        &self,
        group: &'a [Element],
        trusted: &HashSet<SpanKey<'_>>,
    ) -> Option<(&'a Element, &'a Element)> {
        let mut values = group.iter().filter(|e| e.origin.value_kind != "template");
        let value = values.next()?;
        let emitted = self.original.get(value.output_start..value.output_end)?;
        if values.next().is_some()
            || value.origin.basis != "native_json"
            || value.origin.value_kind != "string"
            || !emitted.contains(&b'<')
        {
            return None;
        }
        let mut owners = group.iter().filter(|element| {
            element.origin.value_kind == "template"
                && trusted.contains(&span_key(&element.origin.span))
        });
        let owner = owners.next()?;
        if owners.next().is_some() {
            return None;
        }
        let span = &value.origin.span;
        let source = self
            .resources
            .iter()
            .find(|r| r.kind == ResourceKind::Data && r.artifact.id() == span.artifact_id)?;
        let scalar =
            serde_json::from_slice::<String>(source.bytes.get(span.start..span.end)?).ok()?;
        (scalar.as_bytes() == emitted).then_some((value, owner))
    }

    fn add_tag(
        &self,
        target: &mut Target,
        tag: &Range<usize>,
        precise: &mut Vec<Element>,
    ) -> Result<()> {
        // A literal emitted byte-for-byte has an affine original mapping. Cut
        // only the source start tag out of it; do not present a whole macro or
        // root-template span as exact element navigation.
        let token = self
            .offsets
            .map_or_else(|| tag.clone(), |offsets| offsets.token_input(tag));
        for element in self.elements {
            if element.origin.value_kind != "template"
                || element.output_start > token.start
                || element.output_end < token.start + 1 + target.tag.len()
            {
                continue;
            }
            let span = &element.origin.span;
            let Some(source) = self
                .resources
                .iter()
                .find(|r| r.kind == ResourceKind::Template && r.artifact.id() == span.artifact_id)
            else {
                continue;
            };
            if source.bytes.get(span.start..span.end)
                != self.original.get(element.output_start..element.output_end)
            {
                continue;
            }
            let start = span.start + token.start - element.output_start;
            let end = start + token.end.min(element.output_end) - token.start;
            let structure = format!(
                "template-tag:{}:{start}:{end}:dom:{:?}",
                source.name, target.path
            );
            let id = format!(
                "element-{}",
                regen_core::sha256(format!("{}\0{structure}", self.page).as_bytes())
            );
            if !target.template.contains(&id) {
                regen_core::site_accounting::admit_count(
                    "site precise template entries",
                    (self.elements.len() + precise.len() + 1) as u64,
                    self.limits,
                    |l| l.units,
                )?;
                regen_core::site_accounting::admit_count(
                    "site precise native template entries",
                    precise.len() as u64 + 1,
                    self.limits,
                    |l| l.memory_bytes / 4096,
                )?;
                target.template.push(id.clone());
                precise.push(Element {
                    id,
                    structure,
                    output_start: tag.start,
                    output_end: self.offsets.map_or_else(
                        || tag.end.min(element.output_end),
                        |offsets| offsets.output(token.end.min(element.output_end)),
                    ),
                    origin: Origin {
                        span: crate::SourceSpan {
                            artifact_id: span.artifact_id.clone(),
                            sha256: span.sha256.clone(),
                            start,
                            end,
                        },
                        ..element.origin.clone()
                    },
                    counterparts: Vec::new(),
                });
            }
        }
        Ok(())
    }
}

#[test]
fn preview_can_cancel_during_one_trusted_fragment() -> Result<()> {
    use crate::SourceSpan;
    use regen_core::{ArtifactStorage, NeverCancel, contracts::Disposition};
    use std::cell::Cell;

    struct Countdown(Cell<usize>);
    impl Cancellation for Countdown {
        fn is_cancelled(&self) -> bool {
            let left = self.0.get();
            self.0.set(left.saturating_sub(1));
            left == 0
        }
    }

    let html = "<p>text</p>".repeat(32);
    let bytes = serde_json::to_vec(&html).map_err(|e| super::invalid(e.to_string()))?;
    let profile = super::json_profile()?;
    let artifact = ArtifactStorage::capture(
        "data",
        "source",
        "application/json",
        profile.clone(),
        &bytes,
    )?;
    let template = b"{{ body | safe }}";
    let span = SourceSpan::bind("page", template, 0..template.len())?;
    let events = [
        Observation::Enter {
            span: span.clone(),
            kind: "interpolation",
            parent: None,
        },
        Observation::Safe {
            trusted: true,
            consumer: Some(0),
        },
    ];
    let element = |kind: &'static str, span| Element {
        id: kind.into(),
        structure: kind.into(),
        output_start: 0,
        output_end: html.len(),
        origin: Origin {
            span,
            profile: profile.clone(),
            pointer: None,
            basis: "native_json",
            adapter: None,
            value_kind: kind,
        },
        counterparts: Vec::new(),
    };
    let origins = TemplateOrigins {
        elements: &[
            element("template", span),
            element("string", SourceSpan::bind("data", &bytes, 0..bytes.len())?),
        ],
        resources: &[Resource {
            name: "body.json",
            kind: ResourceKind::Data,
            artifact: &artifact,
            bytes: &bytes,
        }],
        page: "page",
        limits: &Limits::bounded(),
        cancel: &Countdown(Cell::new(12)),
        original: html.as_bytes(),
        offsets: None,
    };
    let document = html::parse(
        html.as_bytes(),
        "page",
        &html::ParsePolicy::document_recovery(),
        origins.limits,
        &NeverCancel,
    )?;
    let mut starts = BTreeMap::new();
    let mut targets = Vec::new();
    walk(
        document.tree(),
        &mut Vec::new(),
        &mut starts,
        &mut targets,
        origins.limits,
    )?;
    let owned = owned_ranges(&document, &starts, &targets, &NeverCancel)?;
    let mut edges = 0;
    let result = origins.fragments(
        &events,
        &starts,
        &owned,
        &mut targets,
        &mut [false; 2],
        &mut edges,
    );
    assert_eq!(
        result.err().map(|e| e.disposition),
        Some(Disposition::Cancelled)
    );
    assert!(edges > 0 && edges < 2 * targets.len() as u64);
    Ok(())
}

fn select_content(
    target: &mut Target,
    ranges: &[Range<usize>],
    elements: &[Element],
    selected: &mut [bool],
    edges: &mut u64,
    limits: &Limits,
    offsets: Option<&super::page_stage::OffsetMap>,
) -> Result<()> {
    let mut exact_text = None;
    let mut ambiguous_text = false;
    for (element, selected) in elements.iter().zip(selected) {
        let (start, end) = offsets.map_or((element.output_start, element.output_end), |offsets| {
            (
                offsets.output(element.output_start),
                offsets.output(element.output_end),
            )
        });
        if start == end {
            continue;
        }
        // A content emit must be wholly owned by this element: containing
        // macro/root output does not establish an exact child contribution.
        let content = element.origin.value_kind != "template";
        let owns = content && ranges.iter().any(|r| r.start <= start && end <= r.end);
        if owns {
            *selected = true;
            let direct_text = ranges
                .iter()
                .skip(1)
                .any(|r| r.start <= start && end <= r.end);
            *edges += 1;
            regen_core::site_accounting::admit_count(
                "site DOM navigation edges",
                *edges,
                limits,
                |l| l.units.min(l.memory_bytes / 512),
            )?;
            target.content.push(element.id.clone());
            if direct_text {
                if matches!(
                    element.origin.value_kind,
                    "string" | "number" | "boolean" | "null"
                ) {
                    if exact_text.replace(element.id.as_str()).is_some() {
                        ambiguous_text = true;
                    }
                } else {
                    ambiguous_text = true;
                }
            }
        }
    }
    if !ambiguous_text && let Some(id) = exact_text {
        *edges += 1;
        regen_core::site_accounting::admit_count(
            "site DOM navigation edges",
            *edges,
            limits,
            |l| l.units.min(l.memory_bytes / 512),
        )?;
        target.text.push(id.to_owned());
    }
    Ok(())
}

struct Digest {
    hash: regen_core::StreamHasher,
    bytes: u64,
    maximum: u64,
}
impl Write for Digest {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes = self.bytes.saturating_add(bytes.len() as u64);
        if self.bytes > self.maximum {
            return Err(std::io::Error::other(
                "site identity projection exceeds selected bound",
            ));
        }
        self.hash.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Commit the exact source custody closure before producing per-page markers.
pub fn source_generation(
    configuration: &regen_core::ArtifactStorage,
    resources: &BTreeMap<&str, &Resource<'_>>,
    limits: &Limits,
) -> Result<[u8; 32]> {
    let mut writer = Digest {
        hash: regen_core::StreamHasher::new(),
        bytes: 0,
        maximum: limits.memory_bytes,
    };
    serde_json::to_writer(
        &mut writer,
        &("regen.site-source-generation/1", configuration),
    )
    .map_err(|e| Error::limit(e.to_string()))?;
    for (name, source) in resources {
        serde_json::to_writer(&mut writer, &(name, source.kind, source.artifact))
            .map_err(|e| Error::limit(e.to_string()))?;
    }
    Ok(writer.hash.finish_bytes())
}

/// Insert the tailored build statement as the last element of the body: before
/// the last body end tag, else before the last html end tag, else at the end of
/// a document which leaves both open. No existing DOM child path changes. An
/// emission before the statement keeps its exact output range, one after it
/// moves by its length, and an exact template literal around it keeps only the
/// part before it, which holds every start tag it emitted.
pub fn mark(
    bytes: &mut Vec<u8>,
    elements: &mut [Element],
    resources: &[Resource<'_>],
    mode: GenerationMode,
    limits: &Limits,
) -> Result<usize> {
    let statement = super::tailored_banner(mode);
    if bytes.len().saturating_add(statement.len()) as u64 > limits.stream_bytes {
        return Err(Error::limit("tailored page bytes"));
    }
    let last = |tag: &[u8]| {
        bytes
            .windows(tag.len())
            .rposition(|window| window.eq_ignore_ascii_case(tag))
    };
    let at = last(b"</body")
        .or_else(|| last(b"</html"))
        .unwrap_or(bytes.len());
    for element in elements.iter_mut() {
        if element.output_start >= at {
            element.output_start += statement.len();
            element.output_end += statement.len();
            continue;
        }
        if element.output_end <= at {
            continue;
        }
        if element.origin.value_kind != "template" {
            return Err(Error::invalid(
                "site_tailored_statement",
                "the body end lies inside an emitted value; use --mode full",
            ));
        }
        let span = &mut element.origin.span;
        let literal = resources
            .iter()
            .find(|r| r.kind == ResourceKind::Template && r.artifact.id() == span.artifact_id)
            .is_some_and(|source| {
                source.bytes.get(span.start..span.end)
                    == bytes.get(element.output_start..element.output_end)
            });
        if literal {
            span.end = span.start + (at - element.output_start);
            element.output_end = at;
        } else {
            element.output_end += statement.len();
        }
    }
    bytes
        .try_reserve_exact(statement.len())
        .map_err(|_| Error::limit("tailored page storage"))?;
    bytes.splice(at..at, statement);
    Ok(at)
}

/// The inserted statement must be a real element child of the body: never
/// text inside a comment, script, raw text or inert template content.
pub fn marked(document: &html::HtmlDocument<'_>, at: usize) -> bool {
    fn walk(node: &DomNode, at: usize) -> bool {
        let body = matches!(&node.value,NodeValue::Element{local,..} if local=="body");
        node.children.iter().any(|child|(body&&child.origin=="source_start_tag"&&child.source.as_ref().is_some_and(|span|span.start==at)
            &&matches!(&child.value,NodeValue::Element{local,attributes,..} if local=="div"&&attributes.iter().any(|attribute|attribute.1==super::TAILORED_ATTRIBUTE)))||walk(child,at))
    }
    walk(document.tree(), at)
}

/// Append a generation marker *before* native HTML validation and final payload
/// capture. A suffix changes no original output span and has no private locator.
pub fn annotate(
    rendering: &mut crate::template::Rendered,
    generation: &[u8; 32],
    page: &str,
    destination: &str,
    limits: &Limits,
) -> Result<()> {
    const PREFIX: &[u8] = b"<!--regen-source-binding/1 ";
    const HEX: &[u8; 16] = b"0123456789abcdef";
    const REPORT: &[u8] = b"regen-site.json";
    let parents = destination.bytes().filter(|byte| *byte == b'/').count();
    let length = PREFIX.len() + 64 + 1 + parents * 3 + REPORT.len() + 3;
    if rendering.bytes.len().saturating_add(length) as u64 > limits.stream_bytes {
        return Err(Error::limit("annotated page bytes"));
    }
    let mut hash = regen_core::StreamHasher::new();
    hash.update(b"regen.source-binding/1\0");
    hash.update(generation);
    hash.update(page.as_bytes());
    hash.update(b"\0");
    hash.update(&rendering.bytes);
    let digest = hash.finish_bytes();
    rendering
        .bytes
        .try_reserve_exact(length)
        .map_err(|_| Error::limit("annotated page storage"))?;
    rendering.bytes.extend_from_slice(PREFIX);
    for byte in digest {
        rendering.bytes.push(HEX[(byte >> 4) as usize]);
        rendering.bytes.push(HEX[(byte & 15) as usize]);
    }
    rendering.bytes.push(b' ');
    for _ in 0..parents {
        rendering.bytes.extend_from_slice(b"../");
    }
    rendering.bytes.extend_from_slice(REPORT);
    rendering.bytes.extend_from_slice(b"-->");
    Ok(())
}

/// Bind browser-native paths to the complete native DOM shape, not merely a
/// matching tag at a coincidentally equal path. Hash serialization is streaming:
/// no second normalized HTML buffer or copied text tree is retained.
pub fn fingerprint(document: &html::HtmlDocument<'_>, limits: &Limits) -> Result<String> {
    struct Shape<'a>(&'a DomNode);
    struct Children<'a>(&'a [DomNode]);
    impl Serialize for Children<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            use serde::ser::SerializeSeq;
            let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
            for child in self.0 {
                sequence.serialize_element(&Shape(child))?;
            }
            sequence.end()
        }
    }
    impl Serialize for Shape<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            use serde::ser::SerializeSeq;
            let node = self.0;
            let mut sequence = serializer.serialize_seq(None)?;
            match &node.value {
                NodeValue::Document => {
                    sequence.serialize_element("document")?;
                    sequence.serialize_element(&Children(&node.children))?;
                }
                NodeValue::Doctype {
                    name,
                    public_id,
                    system_id,
                } => {
                    sequence.serialize_element("doctype")?;
                    sequence.serialize_element(name)?;
                    sequence.serialize_element(public_id)?;
                    sequence.serialize_element(system_id)?;
                }
                NodeValue::Element {
                    namespace,
                    local,
                    attributes,
                } => {
                    sequence.serialize_element("element")?;
                    sequence.serialize_element(namespace)?;
                    sequence.serialize_element(local)?;
                    sequence.serialize_element(attributes)?;
                    sequence.serialize_element(&Children(&node.children))?;
                    sequence.serialize_element(&node.template.as_deref().map(Shape))?;
                }
                NodeValue::Text { text } => {
                    sequence.serialize_element("text")?;
                    sequence.serialize_element(text)?;
                }
                NodeValue::Comment { text } => {
                    sequence.serialize_element("comment")?;
                    sequence.serialize_element(text)?;
                }
                NodeValue::ProcessingInstruction { target, text } => {
                    sequence.serialize_element("pi")?;
                    sequence.serialize_element(target)?;
                    sequence.serialize_element(text)?;
                }
            }
            sequence.end()
        }
    }
    let mut writer = Digest {
        hash: regen_core::StreamHasher::new(),
        bytes: 0,
        maximum: limits.memory_bytes,
    };
    serde_json::to_writer(&mut writer, &Shape(document.tree()))
        .map_err(|e| Error::limit(e.to_string()))?;
    Ok(writer.hash.finish())
}
