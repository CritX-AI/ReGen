// SPDX-License-Identifier: Apache-2.0
//! Bounded authored diagrams, separate from evidence-bearing `regen.graph/1`.
//! Pure rendering consumes captured bytes. Exploration cannot edit or execute anything.
mod analysis_layout;
mod assurance;
mod bubble_layout;
mod canvas;
mod case_outline;
pub mod exchange;
mod graph_layout;
pub mod gsn;
mod html;
mod model;
pub mod outline;
pub mod palette;
pub use palette::{
    DEFAULT_PALETTE, METADATA_SCHEMA, PALETTE_NUMERIC, PALETTE_SCHEMA, PreviewContext,
    VIEW_CONTEXT_SCHEMA, compile, default_palette, validate_metadata, validate_palette,
};
pub mod provider;
pub mod publication;
mod routing;
mod spatial_layout;
mod structured_layout;
mod systems_layout;
#[cfg(test)]
mod tests;
mod text;
pub mod transformation;
use canvas::{Drawing, invalid};
pub use model::*;
use regen_core::{ArtifactStorage, BindingStorage, Cancellation, Error, Result, contracts::Limits};
use regen_formats::json::Document;
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
pub const DATA_ID: &str = "urn:regen:diagram:data:1";
pub const CONFIG_ID: &str = "urn:regen:diagram:config:1";
pub const RESULT_ID: &str = "urn:regen:diagram:results:1";
pub const DATA_SCHEMA: &[u8] = include_bytes!("../contracts/diagram.schema.json");
pub const CONFIG_SCHEMA: &[u8] = include_bytes!("../contracts/diagram-config.schema.json");
pub const RESULT_SCHEMA: &[u8] = include_bytes!("../contracts/diagram-results.schema.json");
pub const COMPONENT_CSS: &str = include_str!("diagram/component.css");
pub const COMPONENT_JS: &str = include_str!("diagram/component.js");
pub const PREVIEW_POLICY: &[u8] = include_bytes!("../contracts/diagram-preview.policy.json");
pub fn preview_profile() -> Result<BindingStorage> {
    BindingStorage::new(
        "regen.diagram-preview/1",
        "1.0.0",
        regen_core::sha256(PREVIEW_POLICY),
    )
}
const FONTS: [(&str, &str, &[u8]); 3] = [
    (
        "Space Grotesk",
        "normal",
        include_bytes!("fonts/space-grotesk-variable.woff2"),
    ),
    (
        "Exo 2",
        "normal",
        include_bytes!("fonts/exo-2-variable.woff2"),
    ),
    (
        "Exo 2",
        "italic",
        include_bytes!("fonts/exo-2-italic-variable.woff2"),
    ),
];
const FONT_NOTICES: [(&str, &str); 2] = [
    ("Space Grotesk", include_str!("fonts/space-grotesk-OFL.txt")),
    ("Exo 2", include_str!("fonts/exo-2-OFL.txt")),
];
pub fn data_profile() -> Result<BindingStorage> {
    BindingStorage::new(DATA_ID, "1.0.0", regen_core::sha256(DATA_SCHEMA))
}
pub fn profile() -> Result<BindingStorage> {
    BindingStorage::new(
        "regen-diagram-d01",
        "1.0.0",
        regen_core::sha256(CONFIG_SCHEMA),
    )
}
pub fn result_profile() -> Result<BindingStorage> {
    BindingStorage::new(RESULT_ID, "1.0.0", regen_core::sha256(RESULT_SCHEMA))
}
pub fn html_profile() -> Result<BindingStorage> {
    BindingStorage::new(
        "html-pinned-tree-construction",
        "1.0.0",
        regen_core::sha256(regen_core::PROFILES_BYTES),
    )
}

pub fn decode(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Book> {
    if bytes.len() as u64 > limits.control_bytes.min(1_048_576)
        || bytes.len() as u64 > limits.memory_bytes / 32
    {
        return Err(Error::limit("diagram source admission (maximum 1MiB)"));
    }
    Document::parse_with_cancel(bytes, limits, cancel)?;
    let book: Book = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
    validate(&book, limits, cancel)?;
    Ok(book)
}
fn id(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(invalid(
            "diagram identifiers must contain 1..64 ASCII letters, digits, '-' or '_'",
        ));
    }
    Ok(())
}
// View and element references use the book schema's ID alphabet. Keep accepting
// legacy leading '_' and '-' without widening embedding scopes or palette keys.
fn object_id(value: &str) -> Result<()> {
    if regen_core::valid_id(value) {
        Ok(())
    } else {
        id(value)
    }
}
fn label(value: &str, maximum: usize, required: bool) -> Result<()> {
    if (required && value.trim().is_empty())
        || value.chars().count() > maximum
        || value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(invalid(format!(
            "diagram text exceeds its {maximum}-character bound or contains forbidden controls"
        )));
    }
    Ok(())
}
fn strings(values: &[String], maximum: usize) -> Result<()> {
    if values.len() > maximum {
        return Err(Error::limit("diagram detail count"));
    }
    for v in values {
        label(v, 1024, true)?;
    }
    Ok(())
}
fn groups(values: &[Group]) -> Result<()> {
    if values.len() > 9 {
        return Err(invalid("diagram group budget exceeded"));
    }
    let mut ids = BTreeSet::new();
    for g in values {
        id(&g.id)?;
        label(&g.label, 60, true)?;
        label(&g.description, 4096, false)?;
        if !ids.insert(&g.id) {
            return Err(invalid("duplicate diagram group"));
        }
    }
    Ok(())
}
fn state(value: &ComponentState) -> Result<()> {
    label(&value.label, 80, true)?;
    label(&value.version, 160, false)?;
    if value.properties.len() > 32 {
        return Err(Error::limit("diagram snapshot property count"));
    }
    let mut names = BTreeSet::new();
    for p in &value.properties {
        label(&p.name, 80, true)?;
        label(&p.value, 1024, true)?;
        if !names.insert(&p.name) {
            return Err(invalid("duplicate component property"));
        }
    }
    if value.position.is_some_and(|p| p.column > 7 || p.row > 7) {
        return Err(invalid(
            "delta slot must be within an eight-by-eight union grid",
        ));
    }
    Ok(())
}
const CASE_VIEWS: usize = 256;

fn depth<'a>(
    name: &'a str,
    views: &BTreeMap<&'a str, &'a View>,
    path: &mut BTreeSet<&'a str>,
    memo: &mut BTreeMap<&'a str, usize>,
    bound: usize,
    cancel: &dyn Cancellation,
) -> Result<usize> {
    crate::check(cancel)?;
    if path.contains(name) {
        return Err(invalid(
            "nested diagram cycle; child links must form a directed acyclic graph",
        ));
    }
    if let Some(value) = memo.get(name) {
        return Ok(*value);
    }
    if path.len() >= bound {
        return Err(invalid(format!(
            "nested diagram depth exceeds {bound} views"
        )));
    }
    path.insert(name);
    let mut maximum = 1;
    for child in views[name].nodes.iter().filter_map(|n| n.child.as_deref()) {
        maximum = maximum.max(1 + depth(child, views, path, memo, bound, cancel)?);
    }
    path.remove(name);
    if maximum > bound {
        return Err(invalid(format!(
            "nested diagram depth exceeds {bound} views"
        )));
    }
    memo.insert(name, maximum);
    Ok(maximum)
}

pub fn validate(book: &Book, limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    limits.validate()?;
    crate::check(cancel)?;
    if book.format != "regen.diagram/1" {
        return Err(invalid(
            "expected regen.diagram/1 authored presentation data",
        ));
    }
    id(&book.id)?;
    object_id(&book.root)?;
    label(&book.title, 120, true)?;
    label(&book.description, 4096, true)?;
    if let Some(palette) = &book.palette {
        validate_palette(palette)?;
    }
    let deep_book = book
        .views
        .iter()
        .all(|v| matches!(v.layout, Layout::AssuranceCase {}))
        || book
            .views
            .iter()
            .all(|v| matches!(v.layout, Layout::BubbleGraph { .. }));
    let (max_views, max_depth) = if deep_book { (CASE_VIEWS, 32) } else { (32, 6) };
    if book.views.is_empty() || book.views.len() > max_views {
        return Err(invalid(format!("a diagram requires 1..{max_views} views")));
    }
    let mut views = BTreeMap::new();
    for view in &book.views {
        object_id(&view.id)?;
        if views.insert(view.id.as_str(), view).is_some() {
            return Err(invalid("duplicate diagram view ID"));
        }
    }
    if !views.contains_key(book.root.as_str()) {
        return Err(invalid("root view does not exist"));
    }
    for view in &book.views {
        crate::check(cancel)?;
        label(&view.title, 60, true)?;
        label(&view.description, 4096, true)?;
        strings(&view.notes, 8)?;
        let case = matches!(view.layout, Layout::AssuranceCase {});
        let (most_nodes, most_edges) = match view.layout {
            Layout::AssuranceCase {} => (assurance::MAX_NODES, assurance::MAX_EDGES),
            Layout::BubbleGraph { .. } => (bubble_layout::MAX_NODES, bubble_layout::MAX_EDGES),
            Layout::PacketStructure { .. } => (16, 0),
            Layout::FaultTree { .. } => (12, 12),
            _ => (9, 12),
        };
        let specialized =
            systems_layout::supports(&view.layout) || analysis_layout::supports(&view.layout);
        if view.nodes.is_empty() || view.nodes.len() > most_nodes || view.edges.len() > most_edges {
            return Err(invalid(format!(
                "each {} view requires 1..{most_nodes} nodes and at most {most_edges} relationships; split into linked child views",
                view.layout.kind()
            )));
        }
        if view.nodes.iter().filter(|n| n.focal).count() > 2 {
            return Err(invalid("a diagram permits at most two focal elements"));
        }
        let mut nodes = BTreeSet::new();
        for node in &view.nodes {
            object_id(&node.id)?;
            validate_metadata(&node.metadata)?;
            if let (Some(typed), Some(authored)) =
                (palette::node_state(node), node.metadata.state.as_ref())
                && typed != *authored
            {
                return Err(invalid(
                    "metadata.state contradicts owning typed node state",
                ));
            }
            if node
                .weight
                .is_some_and(|weight| !weight.is_finite() || weight <= 0.0)
            {
                return Err(invalid("node weight must be finite and positive"));
            }
            label(&node.label, 80, true)?;
            label(&node.description, 4096, false)?;
            strings(&node.notes, 8)?;
            label(&node.technical, 160, false)?;
            if !nodes.insert(node.id.as_str()) {
                return Err(invalid("duplicate node ID within view"));
            }
            for reference in [&node.group, &node.stage].into_iter().flatten() {
                id(reference)?;
            }
            if let Some(child) = &node.child
                && !views.contains_key(child.as_str())
            {
                return Err(invalid("nested child view does not exist"));
            }
            if specialized
                && (node.group.is_some()
                    || (node.stage.is_some() && !matches!(view.layout, Layout::Sankey { .. })))
            {
                return Err(invalid(
                    "unexpected group or stage reference for this layout",
                ));
            }
            if let Some(element) = node.data.case() {
                if !case {
                    return Err(invalid(
                        "GSN element kinds belong to the assurance_case layout",
                    ));
                }
                assurance::element(element)?;
                if let Some(goal) = element.goal {
                    id(goal)?;
                }
            }
            match &node.data {
                NodeData::Class {
                    attributes,
                    operations,
                    ..
                } => {
                    strings(attributes, 64)?;
                    strings(operations, 64)?;
                }
                NodeData::Table {
                    schema,
                    columns,
                    visible,
                    indexes,
                } => {
                    label(schema, 120, true)?;
                    strings(visible, 8)?;
                    strings(indexes, 32)?;
                    if columns.is_empty() || columns.len() > 64 {
                        return Err(invalid(
                            "table requires 1..64 complete columns and at most eight visible rows",
                        ));
                    }
                    let mut names = BTreeSet::new();
                    for c in columns {
                        label(&c.name, 80, true)?;
                        label(&c.sql_type, 80, true)?;
                        if !names.insert(&c.name) || c.constraints.len() > 4 {
                            return Err(invalid("duplicate column or excess constraints"));
                        }
                        let unique: BTreeSet<_> =
                            c.constraints.iter().map(|c| format!("{c:?}")).collect();
                        if unique.len() != c.constraints.len() {
                            return Err(invalid("duplicate column constraint"));
                        }
                    }
                }
                NodeData::Host {
                    artifacts,
                    replicas,
                    ..
                } => {
                    if *replicas == 0 || *replicas > 10000 || artifacts.len() > 9 {
                        return Err(invalid("host replicas/artifacts outside declared bounds"));
                    }
                    for a in artifacts {
                        label(&a.name, 120, true)?;
                        label(&a.version, 80, true)?;
                    }
                }
                NodeData::Card { ticket, owner, .. } => {
                    label(ticket, 80, true)?;
                    label(owner, 80, true)?;
                }
                NodeData::Part {
                    footprint,
                    thickness,
                    level,
                } => {
                    if footprint.width == 0
                        || footprint.depth == 0
                        || footprint.width > 1024
                        || footprint.depth > 1024
                        || footprint.x > 1024
                        || footprint.y > 1024
                        || footprint.radius > 128
                        || *thickness == 0
                        || *thickness > 128
                        || *level > 4
                    {
                        return Err(invalid(
                            "physical part dimensions exceed bounded dimetric geometry",
                        ));
                    }
                }
                NodeData::Delta { before, after } => {
                    if before.is_none() && after.is_none() {
                        return Err(invalid(
                            "delta component must exist in at least one snapshot",
                        ));
                    }
                    if let Some(s) = before {
                        state(s)?;
                    }
                    if let Some(s) = after {
                        state(s)?;
                    }
                }
                _ => {}
            }
        }
        let mut edges = BTreeSet::new();
        for edge in &view.edges {
            object_id(&edge.id)?;
            validate_metadata(&edge.metadata)?;
            label(&edge.label, 14, false)?;
            label(&edge.description, 4096, false)?;
            strings(&edge.notes, 8)?;
            if !edges.insert(edge.id.as_str()) {
                return Err(invalid("duplicate edge ID within view"));
            }
            if (edge.message_kind.is_some() || edge.activate || edge.deactivate)
                && !matches!(view.layout, Layout::Sequence { .. })
            {
                return Err(invalid(
                    "message kind and activation flags require a sequence",
                ));
            }
            if edge.quantity.is_some() && !matches!(view.layout, Layout::Sankey { .. }) {
                return Err(invalid("edge quantities require a Sankey layout"));
            }
            if specialized
                && (edge.optional
                    || edge.from_field.is_some()
                    || edge.to_field.is_some()
                    || edge.multiplicity.is_some()
                    || edge.on_delete.is_some()
                    || edge.before.is_some()
                    || edge.after.is_some())
            {
                return Err(invalid(
                    "expected required edges without field, multiplicity, deletion or snapshot metadata",
                ));
            }
            if edge.relation == Relation::Blocked
                && !matches!(
                    view.layout,
                    Layout::Architecture { .. } | Layout::DataFlow { .. }
                )
            {
                return Err(invalid("blocked routes require architecture or data_flow"));
            }
            if !case
                && (edge.defeated
                    || edge.claim_point.is_some()
                    || matches!(edge.relation, Relation::InContextOf | Relation::Challenges)
                    || (edge.relation == Relation::SupportedBy
                        && !matches!(view.layout, Layout::FaultTree { .. })))
            {
                return Err(invalid(
                    "GSN relations and decorations require assurance_case, except supported_by in fault_tree",
                ));
            }
            // A GSN challenge may target a relationship of the view (GSN 1:6.3.9).
            let edge_target = case
                && edge.relation == Relation::Challenges
                && view.edges.iter().any(|other| other.id == edge.to);
            if !matches!(view.layout, Layout::ArchitectureDelta { .. })
                && (!nodes.contains(edge.from.as_str())
                    || !(nodes.contains(edge.to.as_str()) || edge_target))
            {
                return Err(invalid("edge endpoint does not exist in this view"));
            }
            if case && nodes.contains(edge.id.as_str()) {
                return Err(invalid(
                    "an assurance-case relationship id must differ from every element id",
                ));
            }
            for field in [&edge.from_field, &edge.to_field].into_iter().flatten() {
                label(field, 80, true)?;
            }
            if let Some(m) = &edge.multiplicity {
                label(&m.from, 12, true)?;
                label(&m.to, 12, true)?;
            }
            for snapshot in [&edge.before, &edge.after].into_iter().flatten() {
                if !nodes.contains(snapshot.from.as_str()) || !nodes.contains(snapshot.to.as_str())
                {
                    return Err(invalid("delta endpoint does not exist in union view"));
                }
                if snapshot.relation == Relation::Blocked {
                    return Err(invalid("blocked routes require architecture or data_flow"));
                }
                label(&snapshot.label, 14, false)?;
            }
        }
        match &view.layout {
            Layout::Architecture { groups: g, .. } => groups(g)?,
            Layout::HighLevel {
                phases, boundary, ..
            } => {
                groups(phases)?;
                label(boundary, 80, true)?;
            }
            Layout::DataFlow { lanes, steps } => {
                groups(lanes)?;
                groups(steps)?;
            }
            Layout::Deployment { zones } => groups(zones)?,
            Layout::Kanban { columns } => {
                if columns.len() > 9 {
                    return Err(invalid("Kanban column budget exceeded"));
                }
                let mut ids = BTreeSet::new();
                for c in columns {
                    id(&c.id)?;
                    label(&c.label, 60, true)?;
                    if !ids.insert(&c.id) {
                        return Err(invalid("duplicate Kanban column"));
                    }
                }
            }
            Layout::ArchitectureDelta { before, after } => {
                label(before, 60, true)?;
                label(after, 60, true)?;
            }
            _ => {}
        }
        if let Layout::BubbleGraph { metric } = &view.layout {
            label(metric, 80, false)?;
            bubble_layout::validate(view)?;
        } else if graph_layout::supports(&view.layout) {
            graph_layout::validate(view)?;
        } else if structured_layout::supports(&view.layout) {
            structured_layout::validate(view)?;
        } else if spatial_layout::supports(&view.layout) {
            spatial_layout::validate(view)?;
        } else if systems_layout::supports(&view.layout) {
            systems_layout::validate(view)?;
        } else if analysis_layout::supports(&view.layout) {
            analysis_layout::validate(view)?;
        } else {
            return Err(invalid("unsupported diagram kind"));
        }
        if matches!(view.layout, Layout::ArchitectureDelta { .. })
            && (view.nodes.iter().any(|n| n.metadata.state.is_some())
                || view.edges.iter().any(|e| e.metadata.state.is_some()))
        {
            let (node_states, edge_states) = spatial_layout::palette_states(view)?;
            for (metadata, typed) in view
                .nodes
                .iter()
                .map(|n| (&n.metadata, node_states.get(&n.id)))
                .chain(
                    view.edges
                        .iter()
                        .map(|e| (&e.metadata, edge_states.get(&e.id))),
                )
            {
                if let Some(authored) = &metadata.state
                    && typed != Some(authored)
                {
                    return Err(invalid(
                        "metadata.state contradicts derived Delta semantics",
                    ));
                }
            }
        }
    }
    let mut memo = BTreeMap::new();
    for view in &book.views {
        depth(
            &view.id,
            &views,
            &mut BTreeSet::new(),
            &mut memo,
            max_depth,
            cancel,
        )?;
    }
    Ok(())
}
fn draw(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: canvas::DrawMode<'_>,
) -> Result<Drawing> {
    if matches!(view.layout, Layout::BubbleGraph { .. }) {
        bubble_layout::draw(view, prefix, limits, cancel, mode)
    } else if graph_layout::supports(&view.layout) {
        graph_layout::draw(view, prefix, limits, cancel, mode)
    } else if structured_layout::supports(&view.layout) {
        structured_layout::draw(view, prefix, limits, cancel, mode)
    } else if systems_layout::supports(&view.layout) {
        systems_layout::draw(view, prefix, limits, cancel, mode)
    } else if analysis_layout::supports(&view.layout) {
        analysis_layout::draw(view, prefix, limits, cancel, mode)
    } else {
        spatial_layout::draw(view, prefix, limits, cancel, mode)
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct PlannedOutput {
    pub id: &'static str,
    pub destination: &'static str,
    pub media_type: &'static str,
    pub profile: BindingStorage,
    pub report: bool,
}
pub fn plan_outputs() -> Result<Vec<PlannedOutput>> {
    Ok(vec![
        PlannedOutput {
            id: "diagram-html",
            destination: "index.html",
            media_type: "text/html",
            profile: html_profile()?,
            report: false,
        },
        PlannedOutput {
            id: "diagram-data",
            destination: "diagram-data.json",
            media_type: "application/json",
            profile: data_profile()?,
            report: false,
        },
        PlannedOutput {
            id: "diagram-report",
            destination: "regen-diagram.json",
            media_type: "application/json",
            profile: profile()?,
            report: true,
        },
    ])
}
pub struct Product {
    pub destination: &'static str,
    pub artifact: ArtifactStorage,
    pub bytes: Vec<u8>,
    pub report: bool,
}
impl std::fmt::Debug for Product {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Product")
            .field("destination", &self.destination)
            .field("bytes", &self.bytes.len())
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub struct Rendered {
    pub products: Vec<Product>,
}
impl PlannedOutput {
    fn capture(&self, bytes: Vec<u8>) -> Result<Product> {
        Ok(Product {
            destination: self.destination,
            artifact: ArtifactStorage::capture(
                self.id,
                self.id,
                self.media_type,
                self.profile.clone(),
                &bytes,
            )?,
            bytes,
            report: self.report,
        })
    }
}
/// Reusable fragment. Load viewport and diagram COMPONENT_CSS/JS once, then fonts.
pub fn render_fragment(
    source_bytes: &[u8],
    scope: &str,
    initial: Option<&str>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    render_fragment_with_context(
        source_bytes,
        scope,
        initial,
        &crate::viewport::Context::default(),
        limits,
        cancel,
    )
}
/// Explicit caller defaults/per-view options, separate from exact authored bytes.
pub fn render_fragment_with_context(
    source_bytes: &[u8],
    scope: &str,
    initial: Option<&str>,
    presentation: &crate::viewport::Context,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    render_fragment_at(
        source_bytes,
        scope,
        initial,
        presentation,
        2,
        limits,
        cancel,
    )
}
/// Embed under the host heading. HTML has no heading beyond h6.
pub fn render_fragment_at(
    source_bytes: &[u8],
    scope: &str,
    initial: Option<&str>,
    presentation: &crate::viewport::Context,
    parent_level: u8,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let book = decode(source_bytes, limits, cancel)?;
    render_book_fragment_at(
        &book,
        scope,
        initial,
        presentation,
        parent_level,
        limits,
        cancel,
    )
}

/// Embed an admitted book, including any palette selected by the host.
///
/// # Errors
/// Returns an error for an invalid book, scope, heading level, palette or reading
/// context, or if rendering is cancelled or exceeds the selected limits.
pub fn render_book_fragment_at(
    book: &Book,
    scope: &str,
    initial: Option<&str>,
    presentation: &crate::viewport::Context,
    parent_level: u8,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if !(1..=6).contains(&parent_level) {
        return Err(invalid("expected host heading level 1..6"));
    }
    id(scope)?;
    presentation.validate(book.views.iter().map(|view| view.id.as_str()))?;
    let palette = compile(
        book,
        book.palette.as_ref().unwrap_or(default_palette()),
        limits,
        cancel,
    )?;
    html::fragment(
        book,
        scope,
        initial.unwrap_or(&book.root),
        &palette,
        None,
        None,
        presentation,
        parent_level,
        limits,
        cancel,
    )
    .map(|(bytes, _, _)| bytes)
}
pub fn render(
    configuration: &ArtifactStorage,
    config_bytes: &[u8],
    source: &ArtifactStorage,
    source_bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Rendered> {
    render_document(
        configuration,
        config_bytes,
        source,
        source_bytes,
        limits,
        cancel,
        None,
    )
}

/// Inclusive byte ceiling for a diagram product or its reader palette table.
fn product_maximum(limits: &Limits) -> u64 {
    limits
        .output_bytes
        .min(limits.report_bytes)
        .min(limits.memory_bytes / 32)
}

fn render_document(
    configuration: &ArtifactStorage,
    config_bytes: &[u8],
    source: &ArtifactStorage,
    source_bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    confidence: Option<&case_outline::Confidence>,
) -> Result<Rendered> {
    let config = document_config(
        configuration,
        config_bytes,
        source,
        source_bytes,
        limits,
        cancel,
    )?;
    let book = decode(source_bytes, limits, cancel)?;
    let selected = config.view.as_deref().unwrap_or(&book.root);
    let maximum = product_maximum(limits);
    let palette_source = if config.palette.is_some() {
        "configuration"
    } else if book.palette.is_some() {
        "book"
    } else {
        "source-default"
    };
    let colors = compile(
        &book,
        config
            .palette
            .as_ref()
            .or(book.palette.as_ref())
            .unwrap_or(default_palette()),
        limits,
        cancel,
    )?;
    let (fragment, views, _) = html::fragment(
        &book,
        &book.id,
        selected,
        &colors,
        None,
        confidence,
        &crate::viewport::Context::default(),
        0,
        limits,
        cancel,
    )?;
    // Only the standalone renderer needs script bytes. Studio's script-free
    // preview shares the document writer but not the interactive bundle.
    let page = html::Page::Interactive {
        argument: confidence.is_some(),
        scripts: [crate::viewport::COMPONENT_JS, COMPONENT_JS],
    };
    let markup = html::document(&book, &config, &fragment, maximum, page)?;
    // The format validator checks this page with the lean validity parse:
    // refuse a page its admission cannot hold before producing anything.
    let fits = |limits: &Limits| {
        crate::html::validity_reservation(markup.len(), "diagram-html", limits)
            .is_ok_and(|reserved| reserved <= limits.memory_bytes)
    };
    if !fits(limits) {
        return Err(Error::limit(format!(
            "complete standalone HTML of {} bytes exceeds the native parser admission of memory_bytes {}; {}; or split the diagram into smaller diagrams or separate documentation pages",
            markup.len(),
            limits.memory_bytes,
            regen_core::capacity::admitting(limits, fits),
        )));
    }
    crate::check(cancel)?;
    let plans = plan_outputs()?;
    if plans.len() as u64 > limits.outputs {
        return Err(Error::limit("complete diagram output inventory"));
    }
    let mut products = Vec::with_capacity(3);
    let mut total = 0;
    for (planned, bytes) in plans.iter().zip([markup, source_bytes.to_vec()]) {
        total += bytes.len() as u64;
        if bytes.len() as u64 > maximum || total > limits.memory_bytes / 8 {
            return Err(Error::limit("diagram retained outputs"));
        }
        products.push(planned.capture(bytes)?);
    }
    let assets = document_assets();
    let report = json!({"format":"regen.diagram-results/1","configuration":configuration,"source":source,"selected_view":selected,"views":views,
        "palette":{"source":palette_source,"selection":null,"compiler":colors},
        "payloads":products.iter().zip(plans.iter()).map(|(p,plan)|json!({"id":plan.id,"destination":plan.destination,"artifact":p.artifact})).collect::<Vec<_>>(),
        "assets":assets,"evidence_status":"presentation-not-evidence"});
    let bytes = crate::json(&report, maximum)?;
    if total + bytes.len() as u64 > limits.memory_bytes / 8 {
        return Err(Error::limit("diagram report retention"));
    }
    let planned = plans
        .last()
        .ok_or_else(|| invalid("missing diagram report plan"))?;
    products.push(planned.capture(bytes)?);
    Ok(Rendered { products })
}

fn document_config(
    configuration: &ArtifactStorage,
    config_bytes: &[u8],
    source: &ArtifactStorage,
    source_bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Config> {
    limits.validate()?;
    crate::check(cancel)?;
    if config_bytes.len() as u64 > limits.control_bytes.min(1_048_576) {
        return Err(Error::limit("diagram configuration"));
    }
    configuration.verify(config_bytes)?;
    source.verify(source_bytes)?;
    if configuration.media_type() != "application/json"
        || configuration.profile()
            != &BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?
        || source.media_type() != "application/json"
        || source.profile() != &data_profile()?
    {
        return Err(invalid("exact diagram config/data profiles required"));
    }
    Document::parse_with_cancel(config_bytes, limits, cancel)?;
    let config: Config =
        serde_json::from_slice(config_bytes).map_err(|e| invalid(e.to_string()))?;
    if config.format != "regen.diagram-config/1" || config.theme != "critx-ai-2026" {
        return Err(invalid(
            "expected regen.diagram-config/1 and supported theme critx-ai-2026",
        ));
    }
    if let Some(palette) = &config.palette {
        validate_palette(palette)?;
    }
    Ok(config)
}

fn document_assets() -> Vec<serde_json::Value> {
    let asset = |id: &str, bytes: &[u8]| json!({"id":id,"sha256":regen_core::sha256(bytes),"byte_length":bytes.len()});
    let mut assets = vec![
        asset("component.css", COMPONENT_CSS.as_bytes()),
        asset("component.js", COMPONENT_JS.as_bytes()),
        asset("viewport.css", crate::viewport::COMPONENT_CSS.as_bytes()),
        asset("viewport.js", crate::viewport::COMPONENT_JS.as_bytes()),
        asset("viewport-context-schema", crate::viewport::CONTEXT_SCHEMA),
        asset("data-schema", DATA_SCHEMA),
        asset("config-schema", CONFIG_SCHEMA),
        asset("result-schema", RESULT_SCHEMA),
        asset("palette-schema", PALETTE_SCHEMA),
        asset("metadata-schema", METADATA_SCHEMA),
        asset("view-context-schema", VIEW_CONTEXT_SCHEMA),
        asset("palette-numeric", PALETTE_NUMERIC),
        asset("palette-default", DEFAULT_PALETTE),
        asset("preview-policy", PREVIEW_POLICY),
        asset("palette-compiler", include_bytes!("diagram/palette.rs")),
        asset(
            "palette-integer-policy",
            include_bytes!("diagram/palette_numeric.rs"),
        ),
        asset("colors-schema", palette::COLORS_SCHEMA),
    ];
    for (family, style, bytes) in FONTS {
        assets.push(asset(&format!("{family}-{style}"), bytes));
    }
    for (family, notice) in FONT_NOTICES {
        assets.push(asset(&format!("{family}-license"), notice.as_bytes()));
    }
    assets
}

fn preview_frame<'a>(
    colors: &'a palette::CompiledPalette,
    view_id: &str,
    selection: Option<&palette::Selection>,
) -> Result<(&'a palette::ViewColors, &'a palette::Frame)> {
    let view = colors
        .views
        .iter()
        .find(|v| v.id == view_id)
        .ok_or_else(|| invalid("preview view does not exist"))?;
    let frame = view
        .frames
        .iter()
        .find(|f| f.selection.as_ref() == selection)
        .ok_or_else(|| invalid("preview selection does not exist in selected view"))?;
    Ok((view, frame))
}

/// Embed the root drawing as a noninteractive SVG. The host supplies the
/// component styles, fonts and theme. The book ID scopes the inline palette.
///
/// # Errors
/// Returns an error for an invalid book or palette, cancellation or a limit violation.
pub fn render_inline_preview(
    book: &Book,
    palette: &palette::Palette,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let colors = compile(book, palette, limits, cancel)?;
    let view = book
        .views
        .iter()
        .find(|view| view.id == book.root)
        .ok_or_else(|| invalid("native preview view"))?;
    let mode = canvas::DrawMode {
        views: &book.views,
        preview: true,
        colors: Some(preview_frame(&colors, &book.root, None)?),
        arrangement: 0,
        fitted: false,
    };
    let prefix = format!("{}-view-{}", book.id, view.id);
    let drawing = draw(view, &prefix, limits, cancel, mode)?;
    html::preview_image(
        book,
        None,
        &colors,
        &drawing,
        &crate::viewport::Presentation::default(),
        limits,
    )
}

#[derive(Debug)]
pub struct Preview {
    pub html: Vec<u8>,
    pub mapping: serde_json::Value,
    /// Standalone SVG with native styles and fonts, transparent unless configured for paper.
    pub svg: Vec<u8>,
}
pub fn render_view_preview(
    book_bytes: &[u8],
    config: &Config,
    context: &PreviewContext,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Preview> {
    if config.format != "regen.diagram-config/1" || config.theme != "critx-ai-2026" {
        return Err(invalid("expected supported diagram configuration"));
    }
    if context.format != "regen.diagram-view/1" || context.appearance == Appearance::System {
        return Err(invalid(
            "static preview requires explicit light/dark diagram-view context",
        ));
    }
    let book = decode(book_bytes, limits, cancel)?;
    object_id(&context.view)?;
    let colors = compile(
        &book,
        config
            .palette
            .as_ref()
            .or(book.palette.as_ref())
            .unwrap_or(default_palette()),
        limits,
        cancel,
    )?;
    let (view, frame) = preview_frame(&colors, &context.view, context.selection.as_ref())?;
    let presentation = crate::viewport::Context {
        defaults: context.presentation.clone().unwrap_or_default(),
        views: BTreeMap::new(),
    };
    let options = presentation.resolve(&context.view);
    let (fragment, mut observations, image) = html::fragment(
        &book,
        &book.id,
        &context.view,
        &colors,
        Some((context, config.background)),
        None,
        &presentation,
        2,
        limits,
        cancel,
    )?;
    let observation = observations
        .pop()
        .ok_or_else(|| invalid("native preview geometry"))?;
    let authored = book
        .views
        .iter()
        .find(|view| view.id == context.view)
        .ok_or_else(|| invalid("native preview view"))?;
    let viewport = preview_geometry(
        authored,
        &observation["geometry"],
        context.selection.as_ref(),
        &options,
    )?;
    let mapping = json!({"format":"regen.diagram-preview/1","palette_id":colors.palette_id,"palette_title":colors.palette_title,
        "by":colors.by,"view":context.view,"selection":context.selection,"appearance":context.appearance,
        "swatches":colors.swatches,"elements":view.elements,"paints":frame.paints,"reasons":frame.reasons,
        "unmatched_manual":colors.unmatched_manual,"colors":colors,"viewport":viewport});
    let svg = image.ok_or_else(|| invalid("native preview image"))?;
    let mut preview_config = config.clone();
    preview_config.appearance = context.appearance;
    let html = html::document(
        &book,
        &preview_config,
        &fragment,
        limits.output_bytes.min(limits.memory_bytes / 32),
        html::Page::Preview,
    )?;
    Ok(Preview { html, mapping, svg })
}

fn preview_geometry(
    view: &View,
    geometry: &serde_json::Value,
    selection: Option<&palette::Selection>,
    options: &crate::viewport::Presentation,
) -> Result<serde_json::Value> {
    let width = geometry["width"]
        .as_u64()
        .ok_or_else(|| invalid("native preview width"))?;
    let height = geometry["height"]
        .as_u64()
        .ok_or_else(|| invalid("native preview height"))?;
    let records = geometry["nodes"]
        .as_array()
        .ok_or_else(|| invalid("native preview nodes"))?;
    let mut boxes = BTreeMap::<&str, Vec<[u64; 4]>>::new();
    for record in records {
        let id = record["id"]
            .as_str()
            .ok_or_else(|| invalid("native preview node ID"))?;
        let bounds = &record["bounds"];
        if bounds["unit"] != "hundredth_px" {
            return Err(invalid("native preview bounds unit"));
        }
        let number = |name: &str| {
            bounds[name]
                .as_u64()
                .ok_or_else(|| invalid("native preview bounds"))
        };
        boxes.entry(id).or_default().push([
            number("x")?,
            number("y")?,
            number("width")?,
            number("height")?,
        ]);
    }
    let targets = view
        .nodes
        .iter()
        .map(|node| {
            let bounds = boxes
                .get(node.id.as_str())
                .ok_or_else(|| invalid("native preview node geometry closure"))?;
            Ok(json!({"node":node.id,"boxes":bounds}))
        })
        .collect::<Result<Vec<_>>>()?;
    let selected: Vec<&str> = match selection {
        Some(palette::Selection::Node { id }) => vec![id],
        Some(palette::Selection::Edge { id }) => {
            let edge = view
                .edges
                .iter()
                .find(|edge| edge.id == *id)
                .ok_or_else(|| invalid("native preview edge closure"))?;
            vec![edge.from.as_str(), edge.to.as_str()]
        }
        None => Vec::new(),
    };
    let selection_boxes: Vec<_> = selected
        .into_iter()
        .flat_map(|id| boxes.get(id).into_iter().flatten())
        .collect();
    Ok(
        json!({"width":width,"height":height,"box_unit":"hundredth_px","targets":targets,"selection_boxes":selection_boxes,"options":options}),
    )
}
