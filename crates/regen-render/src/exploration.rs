// SPDX-License-Identifier: Apache-2.0
//! Read-only authored stories, passive illustrations and bounded cyclic teaching graphs.
//! Rendering establishes neither source authenticity nor acceptance or release authority.
mod html;
mod model;
mod scene;
#[cfg(test)]
mod tests;
mod xml;
pub use model::*;
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use regen_formats::json::{Document, Kind as JsonKind, Node as JsonNode};
#[cfg(any(feature = "site", test))]
pub(crate) use scene::image_uri;
use std::collections::{BTreeMap, BTreeSet};

pub const DATA_SCHEMA: &[u8] = include_bytes!("../contracts/exploration.schema.json");
pub const COMPONENT_CSS: &str = include_str!("exploration/component.css");
pub const COMPONENT_JS: &str = include_str!("exploration/component.js");
fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("exploration", message)
}
fn id(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(invalid(
            "IDs require 1–64 ASCII letters, digits, hyphens or underscores",
        ));
    }
    Ok(())
}
fn population(length: usize, maximum: usize) -> Result<()> {
    if length > maximum {
        Err(Error::limit("exploration population"))
    } else {
        Ok(())
    }
}
fn unique<'a>(values: impl IntoIterator<Item = &'a str>) -> Result<BTreeSet<&'a str>> {
    let mut ids = BTreeSet::new();
    for value in values {
        id(value)?;
        if !ids.insert(value) {
            return Err(invalid("duplicate ID within population"));
        }
    }
    Ok(ids)
}
fn strings(node: &JsonNode<'_>, svg: bool, cancel: &dyn Cancellation) -> Result<()> {
    crate::check(cancel)?;
    match &node.kind {
        JsonKind::Null => {
            return Err(invalid(
                "null is outside the closed exploration schema; omit optional fields",
            ));
        }
        JsonKind::String(value) => {
            if value.chars().count() > if svg { 524288 } else { 16384 }
                || value
                    .chars()
                    .any(|c| c == '\0' || (c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
            {
                return Err(invalid(
                    "text length or control character outside exploration contract",
                ));
            }
        }
        JsonKind::Array(values) => {
            for value in values {
                strings(value, false, cancel)?;
            }
        }
        JsonKind::Object(values) => {
            for value in values {
                strings(&value.value, value.key == "svg", cancel)?;
            }
        }
        _ => (),
    }
    Ok(())
}
fn link(value: Option<&Link>) -> Result<()> {
    let Some(value) = value else {
        return Ok(());
    };
    if value.href.is_empty()
        || value.href.len() > 2048
        || value
            .href
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        || value.href.starts_with("//")
    {
        return Err(invalid("unsafe technical link"));
    }
    let base =
        url::Url::parse("https://regen.invalid/guide/").map_err(|e| invalid(e.to_string()))?;
    let target = base
        .join(&value.href)
        .map_err(|_| invalid("invalid technical link"))?;
    let https = value.href.starts_with("https://")
        && target.scheme() == "https"
        && target.host_str().is_some()
        && target.username().is_empty()
        && target.password().is_none();
    let relative = !value
        .href
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .contains(':')
        && target.origin() == base.origin();
    if !https && !relative {
        return Err(invalid(
            "only same-site relative/fragment and https links are allowed",
        ));
    }
    Ok(())
}
fn refs(
    phase: Option<&str>,
    anchor: Option<&str>,
    phases: &BTreeSet<&str>,
    anchors: &BTreeSet<&str>,
) -> Result<()> {
    if phase.is_some_and(|v| !phases.contains(v)) || anchor.is_some_and(|v| !anchors.contains(v)) {
        return Err(invalid("unresolved scene phase or anchor"));
    }
    Ok(())
}
/// Admit duplicate-free closed JSON and validate all cross-references before producing output.
pub fn decode(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Book> {
    crate::check(cancel)?;
    if bytes.len() as u64
        > limits
            .control_bytes
            .min(1_048_576)
            .min(limits.memory_bytes / 32)
    {
        return Err(Error::limit("exploration source admission (maximum 1 MiB)"));
    }
    {
        let document = Document::parse_with_cancel(bytes, limits, cancel)?;
        strings(document.root(), false, cancel)?;
    }
    let book: Book = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
    if book.format != "regen.exploration/1"
        || book.title.trim().is_empty()
        || book.boundary.trim().is_empty()
    {
        return Err(invalid(
            "format, title and always-visible boundary are required",
        ));
    }
    id(&book.id)?;
    population(book.moments.len(), 64)?;
    population(book.exercises.len(), 64)?;
    population(book.comparisons.len(), 64)?;
    let mut count = book.moments.len() + book.exercises.len() + book.comparisons.len();
    unique(book.moments.iter().map(|v| v.id.as_str()))?;
    let exercises = unique(book.exercises.iter().map(|v| v.id.as_str()))?;
    unique(book.comparisons.iter().map(|v| v.id.as_str()))?;
    let (phases, anchors, layers) = if let Some(scene) = &book.scene {
        population(scene.phases.len(), 16)?;
        population(scene.anchors.len(), 64)?;
        population(scene.layers.len(), 16)?;
        let phases = unique(scene.phases.iter().map(|v| v.id.as_str()))?;
        let anchors = unique(scene.anchors.iter().map(|v| v.id.as_str()))?;
        let layers = unique(scene.layers.iter().map(|v| v.id.as_str()))?;
        if !scene.width.is_finite()
            || !scene.height.is_finite()
            || scene.width <= 0.0
            || scene.height <= 0.0
            || scene.width > 10000.0
            || scene.height > 10000.0
        {
            return Err(invalid("scene canvas dimensions"));
        }
        for anchor in &scene.anchors {
            crate::check(cancel)?;
            let [x, y, w, h] = anchor.crop;
            let [px, py] = anchor.point;
            if anchor
                .crop
                .iter()
                .chain(anchor.point.iter())
                .any(|v| !v.is_finite())
                || x < 0.0
                || y < 0.0
                || w <= 0.0
                || h <= 0.0
                || x + w > scene.width
                || y + h > scene.height
                || px < x
                || px > x + w
                || py < y
                || py > y + h
            {
                return Err(invalid("anchor point/crop outside scene canvas"));
            }
            population(anchor.states.len(), 16)?;
            if unique(anchor.states.iter().map(|v| v.phase.as_str()))? != phases {
                return Err(invalid(
                    "each anchor requires exactly one state for every scene phase",
                ));
            }
            for state in &anchor.states {
                refs(
                    Some(&state.phase),
                    state.next_anchor.as_deref(),
                    &phases,
                    &anchors,
                )?;
                link(state.technical.as_ref())?;
                if state.next_anchor.is_some() != state.next_label.is_some() {
                    return Err(invalid("inspector next anchor requires its label"));
                }
            }
            count += anchor.states.len();
        }
        scene::validate(scene, limits, cancel)?;
        count += scene.anchors.len() + scene.phases.len() + scene.layers.len();
        (phases, anchors, layers)
    } else {
        (BTreeSet::new(), BTreeSet::new(), BTreeSet::new())
    };
    for moment in &book.moments {
        crate::check(cancel)?;
        refs(
            moment.phase.as_deref(),
            moment.anchor.as_deref(),
            &phases,
            &anchors,
        )?;
        link(moment.technical.as_ref())?;
        if moment.layer.as_deref().is_some_and(|v| !layers.contains(v)) {
            return Err(invalid("unresolved moment illustration layer"));
        }
        if moment
            .exercise
            .as_deref()
            .is_some_and(|v| !exercises.contains(v))
        {
            return Err(invalid("unresolved moment exercise"));
        }
    }
    if let Some(graph) = &book.investigation {
        population(graph.nodes.len(), 64)?;
        if graph.nodes.is_empty() {
            return Err(invalid("investigation needs a start node"));
        }
        let ids = unique(graph.nodes.iter().map(|v| v.id.as_str()))?;
        if !ids.contains(graph.start.as_str()) {
            return Err(invalid("unresolved investigation start"));
        }
        let nodes: BTreeMap<_, _> = graph.nodes.iter().map(|v| (v.id.as_str(), v)).collect();
        let mut edges = 0;
        for node in &graph.nodes {
            crate::check(cancel)?;
            refs(
                node.phase.as_deref(),
                node.anchor.as_deref(),
                &phases,
                &anchors,
            )?;
            link(node.technical.as_ref())?;
            if node.layer.as_deref().is_some_and(|v| !layers.contains(v)) {
                return Err(invalid("unresolved investigation illustration layer"));
            }
            population(node.options.len(), 4)?;
            unique(node.options.iter().map(|v| v.id.as_str()))?;
            if node.options.is_empty() && node.kind != model::Kind::Debrief {
                return Err(invalid("only debrief nodes may have no choices"));
            }
            for choice in &node.options {
                id(&choice.kind)?;
                if !ids.contains(choice.next.as_str()) {
                    return Err(invalid("unresolved choice destination"));
                }
            }
            edges += node.options.len();
        }
        let mut reachable = BTreeSet::new();
        let mut stack = vec![graph.start.as_str()];
        while let Some(next) = stack.pop() {
            crate::check(cancel)?;
            if reachable.insert(next) {
                stack.extend(nodes[next].options.iter().map(|v| v.next.as_str()));
            }
        }
        if reachable != ids {
            return Err(invalid("unreachable investigation node"));
        }
        let mut debrief: BTreeSet<_> = graph
            .nodes
            .iter()
            .filter(|v| v.kind == model::Kind::Debrief)
            .map(|v| v.id.as_str())
            .collect();
        loop {
            crate::check(cancel)?;
            let before = debrief.len();
            for node in &graph.nodes {
                if node
                    .options
                    .iter()
                    .any(|v| debrief.contains(v.next.as_str()))
                {
                    debrief.insert(node.id.as_str());
                }
            }
            if debrief.len() == before {
                break;
            }
        }
        if debrief != ids {
            return Err(invalid(
                "every investigation node must have a path to a debrief",
            ));
        }
        if edges as u64 > limits.dag_edges {
            return Err(Error::limit("exploration choice edge budget"));
        }
        count += graph.nodes.len() + edges;
    }
    for exercise in &book.exercises {
        crate::check(cancel)?;
        population(exercise.choices.len(), 4)?;
        if exercise.choices.is_empty() {
            return Err(invalid("exercise needs choices and feedback"));
        }
        unique(exercise.choices.iter().map(|v| v.id.as_str()))?;
        count += exercise.choices.len();
    }
    for comparison in &book.comparisons {
        population(comparison.fields.len(), 32)?;
        count += comparison.fields.len();
    }
    if count as u64 > limits.units.min(limits.dag_nodes) {
        return Err(Error::limit("exploration population budget"));
    }
    crate::check(cancel)?;
    Ok(book)
}
/// Pure fragment; its shell registers viewport then exploration CSS/JS and fonts once.
/// Scope must be unique within the embedding document.
pub fn render_fragment(
    bytes: &[u8],
    scope: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    render_fragment_with_context(
        bytes,
        scope,
        &crate::viewport::Context::default(),
        3,
        limits,
        cancel,
    )
}
/// Caller framing and heading depth belong to the embedding document, not authored scene bytes.
/// `heading_level` is the component title's semantic level (1–4); child levels stay within H6.
pub fn render_fragment_with_context(
    bytes: &[u8],
    scope: &str,
    context: &crate::viewport::Context,
    heading_level: u8,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    id(scope)?;
    if !(1..=4).contains(&heading_level) {
        return Err(invalid("component heading level must be between 1 and 4"));
    }
    let book = decode(bytes, limits, cancel)?;
    context.validate(book.scene.iter().map(|_| "scene"))?;
    html::render(&book, scope, context, heading_level, limits, cancel)
}
