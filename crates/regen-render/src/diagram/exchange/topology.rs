// SPDX-License-Identifier: Apache-2.0
//! Explicit reduction to a directed graph. Never a fallback for strict exchange.
use super::{
    ABSENT, Book, Cancellation, Direction, Edge, Family, Layout, Limits, NodeData, Notation,
    Result, Role, View, Written, admit, emit,
    graph::{Shape, edge_label},
    identifier, literal, population, unsupported, validate,
};
use crate::diagram::{Relation, palette::Metadata};

/// The selected graph and the information needed to relate it to the native view.
#[derive(Debug)]
pub struct Topology {
    /// Origins use native IDs, even when the text uses aliases. Each occurrence
    /// of a snapshot edge has its own range under the same native edge ID.
    pub written: Written,
    /// Changed node IDs only, in native order: (native ID, emitted ID).
    pub aliases: Vec<(String, String)>,
    /// Native information absent from the editable graph.
    pub omitted: Vec<&'static str>,
}

// Check the complete native namespace before assigning the first alias. A
// later portable ID must never be displaced by an earlier nonportable one.
fn aliases(view: &View) -> Vec<(String, String)> {
    let mut aliases = Vec::new();
    let mut next = 1;
    for node in &view.nodes {
        if identifier(&node.id, Family::Graph).is_ok() {
            continue;
        }
        loop {
            let name = format!("node{next}");
            next += 1;
            if !view.nodes.iter().any(|n| n.id == name) && !view.edges.iter().any(|e| e.id == name)
            {
                aliases.push((node.id.clone(), name));
                break;
            }
        }
    }
    aliases
}

fn emitted<'a>(id: &'a str, aliases: &'a [(String, String)]) -> &'a str {
    aliases
        .iter()
        .find(|(native, _)| native == id)
        .map_or(id, |(_, name)| name)
}

// Native validation makes ordinary endpoints and snapshot endpoints mutually
// exclusive. Never coalesce parallel links, including unchanged snapshots.
fn links(edge: &Edge) -> impl Iterator<Item = (&str, &str, &str, Relation)> {
    let ordinary = (edge.before.is_none() && edge.after.is_none()).then_some((
        edge.from.as_str(),
        edge.to.as_str(),
        edge.label.as_str(),
        edge.relation,
    ));
    ordinary.into_iter().chain(
        edge.before
            .iter()
            .chain(&edge.after)
            .map(|s| (s.from.as_str(), s.to.as_str(), s.label.as_str(), s.relation)),
    )
}

fn omissions(book: &Book, view: &View) -> Vec<&'static str> {
    let mut omitted = vec![
        "diagram and view identifiers, titles, descriptions, size and layout",
        "edge identifiers",
    ];
    if book.views.len() > 1 {
        omitted.push("other views and links to child views");
    }
    if !view.notes.is_empty() {
        omitted.push("view notes");
    }
    if view
        .nodes
        .iter()
        .any(|n| n.group.is_some() || n.stage.is_some())
    {
        omitted.push("groups, lanes and stages");
    }
    if view.nodes.iter().any(|n| {
        !matches!(
            n.data,
            NodeData::Component {
                role: Role::Backend
            }
        )
    }) {
        omitted.push("node types, roles, shapes and type-specific details");
    }
    if view.nodes.iter().any(|n| {
        n.focal
            || !n.description.is_empty()
            || !n.technical.is_empty()
            || n.metadata != Metadata::default()
    }) || view
        .edges
        .iter()
        .any(|e| !e.description.is_empty() || e.metadata != Metadata::default())
    {
        omitted.push("element descriptions, technical details, focus and metadata");
    }
    if matches!(view.layout, Layout::BubbleGraph { .. })
        || view.nodes.iter().any(|n| n.weight.is_some())
    {
        omitted.push("bubble metric and node weights");
    }
    if view.nodes.iter().any(|n| !n.notes.is_empty())
        || view.edges.iter().any(|e| !e.notes.is_empty())
    {
        omitted.push("element notes");
    }
    if view
        .edges
        .iter()
        .flat_map(links)
        .any(|(_, _, _, relation)| relation != Relation::Flow)
    {
        omitted.push("relationship types and markers");
    }
    if view.edges.iter().any(|e| e.optional) {
        omitted.push("edge optionality");
    }
    if view.edges.iter().any(|e| e.multiplicity.is_some()) {
        omitted.push("relationship multiplicities");
    }
    match view.layout {
        Layout::Sankey { .. } => omitted.push("flow quantities, throughput and units"),
        Layout::Sequence { .. } => omitted.push("message kinds, activations and fragments"),
        Layout::ScheduleNetwork { .. } => omitted.push("durations, total float and critical paths"),
        Layout::FaultTree { .. } => omitted.push("fault gates and event kinds"),
        Layout::Steps { .. } => omitted.push("step numbers and blocked relationships"),
        _ => {}
    }
    if matches!(view.layout, Layout::DatabaseSchema {}) {
        omitted.push("columns, column endpoints, indexes, constraints and delete actions");
    }
    if matches!(view.layout, Layout::ArchitectureDelta { .. }) {
        omitted.push("snapshot membership and changes; each edge emits its before and then its after occurrence when present");
    }
    if matches!(view.layout, Layout::StateMachine { .. })
        && view.edges.iter().any(|e| e.label == ABSENT)
    {
        omitted.push("absent state events (ε) appear as unlabeled edges");
    }
    omitted
}

/// Write the nodes and directed links of one view as labeled rectangles and arrows.
/// This discards native roles and layout. An architecture delta includes both
/// snapshots in edge order, before then after; it is not a single system state.
///
/// # Errors
/// Refuses invalid or ambiguous views, assurance cases, views without links,
/// palettes, self-loops and unsafe labels. The same limits as [`super::write`]
/// apply, counting each snapshot occurrence separately. Cancellation returns no text.
pub fn write_topology(
    notation: Notation,
    book: &Book,
    view: Option<&str>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Topology> {
    admit(limits, cancel)?;
    let (index, view) = emit::selected(book, view)?;
    let direction = match view.layout {
        Layout::AssuranceCase {} => {
            return Err(unsupported(
                "assurance claims cannot be projected as graph links; keep the native argument",
            ));
        }
        Layout::Kanban { .. } | Layout::ExplodedAxonometric { .. } => {
            return Err(unsupported(
                "boards and physical assemblies have no directed links; keep the native view",
            ));
        }
        Layout::LayerStack { .. }
        | Layout::PacketStructure { .. }
        | Layout::RequirementTraceability {}
        | Layout::TimingDiagram { .. } => {
            return Err(unsupported(format!(
                "{} has no directed links; keep the native view or select a linked view",
                view.layout.kind()
            )));
        }
        Layout::Steps { direction }
        | Layout::Architecture { direction, .. }
        | Layout::Flowchart { direction }
        | Layout::StateMachine { direction }
        | Layout::Tree { direction, .. } => direction,
        _ => Direction::Down,
    };
    if view.edges.is_empty() {
        return Err(unsupported(
            "topology requires a directed link; select a linked view or keep the native diagram",
        ));
    }
    population(view.nodes.len(), view.edges.len(), limits)?;
    validate(book, limits, cancel)?;
    let count = view.edges.iter().flat_map(links).count();
    population(view.nodes.len(), count, limits)?;
    let aliases = aliases(view);
    let mut out = emit::Output::new(
        notation,
        Family::Graph,
        direction,
        view.nodes.len() + count,
        limits,
    )?;
    for (i, node) in view.nodes.iter().enumerate() {
        crate::check(cancel)?;
        let here = |e| emit::at_element(e, index, "nodes", i);
        literal(&node.label, 80).map_err(here)?;
        out.node(node, emitted(&node.id, &aliases), Shape::Plain)
            .map_err(here)?;
    }
    for (i, edge) in view.edges.iter().enumerate() {
        let here = |e| emit::at_element(e, index, "edges", i);
        for (from, to, label, relation) in links(edge) {
            crate::check(cancel)?;
            if matches!(
                relation,
                Relation::SupportedBy | Relation::InContextOf | Relation::Challenges
            ) {
                return Err(here(unsupported(
                    "GSN relationships cannot be projected as graph links; keep the native argument",
                )));
            }
            emit::endpoints(&view.nodes, &edge.id, from, to).map_err(here)?;
            let label = if matches!(view.layout, Layout::StateMachine { .. }) && label == ABSENT {
                ""
            } else {
                label
            };
            if !label.is_empty() {
                edge_label(label, Family::Graph).map_err(here)?;
            }
            out.edge(
                &edge.id,
                emitted(from, &aliases),
                emitted(to, &aliases),
                label,
            )
            .map_err(here)?;
        }
    }
    Ok(Topology {
        written: out.finish(cancel)?,
        aliases,
        omitted: omissions(book, view),
    })
}
