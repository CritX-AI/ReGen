// SPDX-License-Identifier: Apache-2.0
//! Project only native fields with a reversible text interpretation.
use super::{
    ABSENT, Book, ByteLimit, Cancellation, Direction, END, Edge, Family, Layout, Limits, MAX_BYTES,
    Node, NodeData, Notation, Origin, Result, Role, START, StateBand, View, Written, fixed,
    graph::{Shape, edge_label},
    identifier, invalid, literal, population, unsupported, validate,
};
use crate::diagram::{Relation, palette::Metadata};
use regen_core::Error;

fn node_fields(node: &Node, layout: &Layout, family: Family) -> Result<()> {
    let Node {
        id,
        label,
        description,
        notes,
        technical,
        focal,
        weight,
        child,
        group,
        stage,
        data,
        metadata,
    } = node;
    if !description.is_empty()
        || !notes.is_empty()
        || !technical.is_empty()
        || *focal
        || weight.is_some()
        || child.is_some()
        || group.is_some()
        || stage.is_some()
        || *metadata != Metadata::default()
    {
        return Err(unsupported(
            "node details, focus, child links, groups, stages and metadata require the native diagram format",
        ));
    }
    match (layout, data) {
        (
            Layout::Architecture { .. },
            NodeData::Component {
                role: Role::Backend,
            },
        )
        | (
            Layout::Flowchart { .. },
            NodeData::Start {} | NodeData::End {} | NodeData::Step {} | NodeData::Decision {},
        )
        | (
            Layout::StateMachine { .. },
            NodeData::State {
                band: StateBand::Phase,
            },
        ) => {
            identifier(id, family)?;
            literal(label, 80)
        }
        (Layout::StateMachine { .. }, NodeData::Start {}) if id == START && label == "Start" => {
            Ok(())
        }
        (Layout::StateMachine { .. }, NodeData::End {}) if id == END && label == "End" => Ok(()),
        (Layout::StateMachine { .. }, NodeData::Start {} | NodeData::End {}) => Err(unsupported(
            "named boundaries cannot be written as [*]; use start (Start) and end (End) or keep the native format",
        )),
        _ => Err(unsupported(
            "use backend components, flowchart steps and decisions, or phase states with explicit boundaries; keep other node types in the native format",
        )),
    }
}

fn edge_fields(edge: &Edge, family: Family, nodes: &[Node]) -> Result<()> {
    let Edge {
        id,
        from,
        to,
        label,
        description,
        notes,
        relation,
        optional,
        defeated,
        claim_point,
        from_field,
        to_field,
        multiplicity,
        on_delete,
        message_kind,
        activate,
        deactivate,
        quantity,
        before,
        after,
        metadata,
    } = edge;
    if *relation != Relation::Flow
        || *optional
        || *defeated
        || !description.is_empty()
        || !notes.is_empty()
        || claim_point.is_some()
        || from_field.is_some()
        || to_field.is_some()
        || multiplicity.is_some()
        || on_delete.is_some()
        || message_kind.is_some()
        || *activate
        || *deactivate
        || quantity.is_some()
        || before.is_some()
        || after.is_some()
        || *metadata != Metadata::default()
    {
        return Err(unsupported(
            "only plain, required flow edges can be exchanged; keep typed relationships and edge details in the native format",
        ));
    }
    endpoints(nodes, id, from, to)?;
    if (family == Family::Graph && label.is_empty()) || (family == Family::State && label == ABSENT)
    {
        return Ok(());
    }
    edge_label(label, family)
}

pub(super) fn endpoints(nodes: &[Node], id: &str, from: &str, to: &str) -> Result<()> {
    if nodes.iter().any(|node| node.id == id) {
        return Err(invalid(
            "ambiguous diagram identity; use distinct node and edge IDs",
        ));
    }
    if from == to {
        return Err(unsupported(
            "self-loops are outside the exchange profile; use distinct endpoints",
        ));
    }
    Ok(())
}

pub(super) fn selected<'a>(book: &'a Book, requested: Option<&str>) -> Result<(usize, &'a View)> {
    let Book {
        format: _,
        id: _,
        title: _,
        description: _,
        root: _,
        interactive: _,
        views,
        palette,
    } = book;
    // Reject palettes before native validation: they can contain recursive
    // predicates and the text formats cannot represent them in any view.
    if palette.is_some() {
        return Err(unsupported(
            "a diagram palette cannot be exchanged; keep the native format",
        ));
    }
    if views.is_empty() {
        return Err(invalid("empty native diagram; supply a view"));
    }
    fixed("native views", views.len(), 32)?;
    if requested.is_none() && views.len() != 1 {
        return Err(invalid(
            "multiple diagram views; select one view by ID to write text",
        ));
    }
    views
        .iter()
        .enumerate()
        .find(|(_, v)| requested.is_none_or(|id| id == v.id))
        .ok_or_else(|| invalid("selected view does not exist; use an ID from the diagram"))
}

pub(super) fn at_element(mut error: Error, view: usize, field: &str, index: usize) -> Error {
    error.message = format!("views[{view}].{field}[{index}]: {}", error.message);
    error
}

fn strict(view: &View, index: usize, limits: &Limits) -> Result<(Family, Direction)> {
    let View {
        id: _,
        title: _,
        description: _,
        size: _,
        layout,
        nodes,
        edges,
        notes,
    } = view;
    if !notes.is_empty() {
        return Err(unsupported("view notes require the native diagram format"));
    }
    let (family, direction) = match layout {
        Layout::Architecture { groups, direction } if groups.is_empty() => {
            (Family::Graph, *direction)
        }
        Layout::Flowchart { direction } => (Family::Graph, *direction),
        Layout::StateMachine { direction } => (Family::State, *direction),
        _ => {
            return Err(unsupported(
                "select an ungrouped architecture, a flowchart or a flat state_machine view; keep richer layouts in the native format or explicitly project their topology",
            ));
        }
    };
    population(nodes.len(), edges.len(), limits)?;
    for (i, node) in nodes.iter().enumerate() {
        node_fields(node, layout, family).map_err(|e| at_element(e, index, "nodes", i))?;
    }
    for (i, edge) in edges.iter().enumerate() {
        edge_fields(edge, family, nodes).map_err(|e| at_element(e, index, "edges", i))?;
    }
    if family == Family::State
        && !nodes
            .iter()
            .any(|node| matches!(node.data, NodeData::State { .. }))
    {
        return Err(unsupported(
            "include at least one regular state between the [*] boundaries",
        ));
    }
    Ok((family, direction))
}

pub(super) struct Output {
    notation: Notation,
    family: Family,
    bytes: Vec<u8>,
    origins: Vec<Origin>,
    limit: ByteLimit,
}

impl Output {
    // All parts borrow already bounded IDs, labels or static syntax. Admit
    // the complete statement, including LF, before extending the byte buffer.
    pub(super) fn line(&mut self, parts: &[&str]) -> Result<usize> {
        let start = self.bytes.len();
        let size = parts
            .iter()
            .fold(start + 1, |n, s| n.saturating_add(s.len()));
        fixed("output bytes", size, MAX_BYTES)?;
        self.limit.check("output bytes", size)?;
        for part in parts {
            self.bytes.extend_from_slice(part.as_bytes());
        }
        self.bytes.push(b'\n');
        Ok(start)
    }

    pub(super) fn mark(&mut self, kind: &'static str, id: &str, start: usize, end: usize) {
        self.origins.push(Origin {
            kind,
            id: id.into(),
            start,
            end,
        });
    }

    pub(super) fn empty(notation: Notation, family: Family, count: usize, limits: &Limits) -> Self {
        Self {
            notation,
            family,
            bytes: Vec::new(),
            origins: Vec::with_capacity(count),
            limit: ByteLimit::new(limits, limits.output_bytes, "output_bytes"),
        }
    }

    pub(super) fn position(&self) -> usize {
        self.bytes.len()
    }

    pub(super) fn new(
        notation: Notation,
        family: Family,
        direction: Direction,
        count: usize,
        limits: &Limits,
    ) -> Result<Self> {
        let mut out = Self::empty(notation, family, count, limits);
        let right = direction == Direction::Right;
        match (notation, family) {
            (Notation::Mermaid, Family::Graph) => {
                out.line(&[if right {
                    "flowchart LR"
                } else {
                    "flowchart TB"
                }])?;
            }
            (Notation::Mermaid, Family::State) => {
                out.line(&["stateDiagram-v2"])?;
                out.line(&[if right {
                    "direction LR"
                } else {
                    "direction TB"
                }])?;
            }
            (Notation::PlantUml, _) => {
                out.line(&["@startuml"])?;
                out.line(&[if right {
                    "left to right direction"
                } else {
                    "top to bottom direction"
                }])?;
            }
        }
        Ok(out)
    }

    pub(super) fn node(&mut self, node: &Node, name: &str, shape: Shape) -> Result<()> {
        let start = match (self.notation, self.family) {
            (_, Family::State) if matches!(node.data, NodeData::Start {} | NodeData::End {}) => {
                return Ok(());
            }
            (_, Family::State) => self.line(&["state \"", &node.label, "\" as ", name])?,
            (Notation::Mermaid, Family::Graph) => {
                let (open, close) = shape.mermaid();
                self.line(&[name, open, "\"", &node.label, "\"", close])?
            }
            (Notation::PlantUml, Family::Graph) => {
                let (word, role) = shape.plantuml();
                self.line(&[word, " \"", &node.label, "\" as ", name, role])?
            }
        };
        self.mark("node", &node.id, start, self.bytes.len() - 1);
        Ok(())
    }

    pub(super) fn edge(&mut self, id: &str, from: &str, to: &str, label: &str) -> Result<()> {
        let state = self.family == Family::State;
        let from = if state && from == START { "[*]" } else { from };
        let to = if state && to == END { "[*]" } else { to };
        let start = if label.is_empty() || (state && label == ABSENT) {
            self.line(&[from, " --> ", to])?
        } else if self.notation == Notation::Mermaid && !state {
            self.line(&[from, " -->|", label, "| ", to])?
        } else {
            self.line(&[from, " --> ", to, " : ", label])?
        };
        if from == "[*]" {
            self.mark("node", START, start, start + from.len());
        }
        if to == "[*]" && !self.origins.iter().any(|origin| origin.id == END) {
            let target = start + from.len() + " --> ".len();
            self.mark("node", END, target, target + to.len());
        }
        self.mark("edge", id, start, self.bytes.len() - 1);
        Ok(())
    }

    pub(super) fn finish(mut self, cancel: &dyn Cancellation) -> Result<Written> {
        if self.notation == Notation::PlantUml {
            self.line(&["@enduml"])?;
        }
        crate::check(cancel)?;
        Ok(Written {
            bytes: self.bytes,
            origins: self.origins,
        })
    }
}

pub(super) fn text(
    notation: Notation,
    book: &Book,
    index: usize,
    view: &View,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Written> {
    let (family, direction) = strict(view, index, limits)?;
    validate(book, limits, cancel)?;
    let mut out = Output::new(
        notation,
        family,
        direction,
        view.nodes.len() + view.edges.len(),
        limits,
    )?;
    for node in &view.nodes {
        crate::check(cancel)?;
        let shape = match node.data {
            NodeData::Start {} | NodeData::End {} => Shape::Terminator,
            NodeData::Decision {} => Shape::Decision,
            _ => Shape::Plain,
        };
        out.node(node, &node.id, shape)?;
    }
    for edge in &view.edges {
        crate::check(cancel)?;
        out.edge(&edge.id, &edge.from, &edge.to, &edge.label)?;
    }
    out.finish(cancel)
}
