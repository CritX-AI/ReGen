// SPDX-License-Identifier: Apache-2.0
//! Bind native source-start-tag DOM paths to their own emitted bytes. Never
//! search text, climb a DOM ancestor, or assign an anchor's label to its image.
use super::{Element, GenerationMode, Origin, Resource, ResourceKind};
use crate::html::{self, DomNode, NodeValue};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Write;

#[derive(Serialize)]
pub struct Target {
    pub path: Vec<usize>,
    pub tag: String,
    pub content: Vec<String>,
    /// Direct text emits only; start-tag attributes are never copy authority.
    pub text: Vec<String>,
    pub template: Vec<String>,
}

pub fn project(
    document: &html::HtmlDocument<'_>,
    elements: &mut Vec<Element>,
    resources: &[Resource<'_>],
    page: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<Target>> {
    let bytes = document.serialize();
    let mut starts = BTreeMap::new();
    let mut targets = Vec::new();
    fn walk(
        node: &DomNode,
        path: &mut Vec<usize>,
        starts: &mut BTreeMap<usize, usize>,
        targets: &mut Vec<Target>,
        limits: &Limits,
    ) -> Result<()> {
        if path.len() as u64 > limits.depth || targets.len() as u64 >= limits.units {
            return Err(Error::limit("site DOM navigation population"));
        }
        if let NodeValue::Element { local, .. } = &node.value
            && node.origin == "source_start_tag"
            && let Some(span) = &node.source
        {
            starts.insert(span.start, targets.len());
            targets.push(Target {
                path: path.clone(),
                tag: local.clone(),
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
    walk(
        document.tree(),
        &mut Vec::new(),
        &mut starts,
        &mut targets,
        limits,
    )?;
    let mut owned: Vec<Vec<std::ops::Range<usize>>> =
        (0..targets.len()).map(|_| Vec::new()).collect();
    let mut stack: Vec<(&str, Option<usize>)> = Vec::new();
    let mut previous = 0;
    for token in &document.tokens {
        crate::check(cancel)?;
        if let Some((_, Some(owner))) = stack.last()
            && !document.recovered_input
            && previous < token.span.start
        {
            owned[*owner].push(previous..token.span.start);
        }
        match token.kind {
            "start_tag" => {
                let name = token.name.as_deref().unwrap_or("");
                let owner = starts.get(&token.span.start).copied();
                // HTML may implicitly close/reparent nodes. Do not resume a
                // lexical ancestor which is not this native DOM parent.
                if let (Some(owner), Some((_, Some(parent)))) = (owner, stack.last()) {
                    let path = &targets[owner].path;
                    if path.get(..path.len().saturating_sub(1))
                        != Some(targets[*parent].path.as_slice())
                    {
                        stack.clear();
                    }
                }
                if let Some(owner) = owner {
                    owned[owner].push(token.span.start..token.span.end);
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
    let mut edges = 0u64;
    let original_elements = elements.len();
    // Only native DOM selectors become editor navigation entries. Ancestor
    // emissions remain in the complete rendering trace, not duplicated here
    // and once again for every locale.
    if original_elements as u64 > limits.memory_bytes {
        return Err(Error::limit("site navigation selection storage"));
    }
    let mut selected = Vec::new();
    selected
        .try_reserve_exact(original_elements)
        .map_err(|_| Error::limit("site navigation selection storage"))?;
    selected.resize(original_elements, false);
    let mut precise = Vec::new();
    for (target, ranges) in targets.iter_mut().zip(&owned) {
        crate::check(cancel)?;
        // A literal emitted byte-for-byte has an affine original mapping. Cut
        // only the source start tag out of it; do not present a whole macro or
        // root-template span as exact element navigation.
        if let Some(tag) = ranges.first() {
            for element in &elements[..original_elements] {
                if element.origin.value_kind != "template"
                    || element.output_start > tag.start
                    || element.output_end < tag.start + 1 + target.tag.len()
                {
                    continue;
                }
                let Some(source) = resources.iter().find(|r| {
                    r.kind == ResourceKind::Template
                        && r.artifact.id() == element.origin.span.artifact_id
                }) else {
                    continue;
                };
                let span = &element.origin.span;
                if source.bytes.get(span.start..span.end)
                    != bytes.get(element.output_start..element.output_end)
                {
                    continue;
                }
                let start = span.start + tag.start - element.output_start;
                let end = start + tag.end.min(element.output_end) - tag.start;
                let structure = format!(
                    "template-tag:{}:{start}:{end}:dom:{:?}",
                    source.name, target.path
                );
                let id = format!(
                    "element-{}",
                    regen_core::sha256(format!("{page}\0{structure}").as_bytes())
                );
                if !target.template.contains(&id) {
                    if original_elements.saturating_add(precise.len() + 1) as u64 > limits.units
                        || precise.len() as u64 > limits.memory_bytes / 4096
                    {
                        return Err(Error::limit("site precise template population"));
                    }
                    target.template.push(id.clone());
                    precise.push(Element {
                        id,
                        structure,
                        output_start: tag.start,
                        output_end: tag.end.min(element.output_end),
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
        }
        let mut exact_text = None;
        let mut ambiguous_text = false;
        for (index, element) in elements[..original_elements].iter().enumerate() {
            if element.output_start == element.output_end {
                continue;
            }
            // A content emit must be wholly owned by this element: containing
            // macro/root output does not establish an exact child contribution.
            let content = element.origin.value_kind != "template";
            let owns = content
                && ranges
                    .iter()
                    .any(|r| r.start <= element.output_start && element.output_end <= r.end);
            if owns {
                selected[index] = true;
                let direct_text = ranges
                    .iter()
                    .skip(1)
                    .any(|r| r.start <= element.output_start && element.output_end <= r.end);
                edges += 1;
                if edges > limits.units || edges > limits.memory_bytes / 512 {
                    return Err(Error::limit("site DOM navigation edges"));
                }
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
            edges += 1;
            if edges > limits.units || edges > limits.memory_bytes / 512 {
                return Err(Error::limit("site DOM text navigation edges"));
            }
            target.text.push(id.to_owned());
        }
    }
    let mut index = 0;
    elements.retain(|_| {
        let keep = selected[index];
        index += 1;
        keep
    });
    if elements.len().saturating_add(precise.len()) as u64 > limits.units {
        return Err(Error::limit("site precise template population"));
    }
    elements.extend(precise);
    Ok(targets)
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
