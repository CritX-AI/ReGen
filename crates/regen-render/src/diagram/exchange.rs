// SPDX-License-Identifier: Apache-2.0
//! Exchange bounded Mermaid and `PlantUML` subsets through a validated diagram.
//!
//! The caller selects the notation. Neither path invokes a diagram engine.
//! [`write`] preserves supported roles and ordered edges. Sankey CSV uses
//! node labels for identity and omits stage names, units and child links.
//! Use [`write_topology`] to reduce a richer view to just its nodes and links.
//!
//! ```
//! use regen_core::{NeverCancel, contracts::Limits};
//! use regen_render::diagram::exchange::{Notation, read, write};
//!
//! let limits = Limits::bounded();
//! let source = b"flowchart LR\nA[Read] -->|valid| B[Write]\n";
//! let input = read(Notation::Mermaid, source, &limits, &NeverCancel)?;
//! let output = write(Notation::PlantUml, &input.book, None, &limits, &NeverCancel)?;
//! assert!(output.bytes.ends_with(b"A --> B : valid\n@enduml\n"));
//! # Ok::<(), regen_core::Error>(())
//! ```
mod emit;
mod er;
mod graph;
mod parse;
mod sankey;
mod sequence;
#[cfg(test)]
mod tests;
mod topology;
mod uml;

pub use topology::{Topology, write_topology};

use super::{
    Book, Direction, Edge, Layout, Node, NodeData, Relation, Role, Size, StateBand, View,
    palette::Metadata, validate,
};
use parse::Token;
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Disposition, Limits},
};

/// The supported text profiles target Mermaid 12.4.1 and `PlantUML` 1.2026.10.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notation {
    Mermaid,
    PlantUml,
}

/// One declaration, first implicit endpoint or edge statement in external text.
/// `start..end` is a half-open UTF-8 byte range, not a native JSON location.
#[derive(Debug, serde::Serialize)]
pub struct Origin {
    pub kind: &'static str,
    pub id: String,
    pub start: usize,
    pub end: usize,
}

/// One native view and the input ranges of its nodes and edges.
#[derive(Debug)]
pub struct Imported {
    pub book: Book,
    pub origins: Vec<Origin>,
}

/// Canonical UTF-8 text with one output range per selected native element.
#[derive(Debug)]
pub struct Written {
    pub bytes: Vec<u8>,
    pub origins: Vec<Origin>,
}

const MAX_BYTES: u64 = 1 << 20;
const MAX_NODES: u64 = 9;
const MAX_EDGES: u64 = 12;
const START: &str = "start";
const END: &str = "end";
const ABSENT: &str = "ε";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Graph,
    State,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("diagram_exchange", message)
}

fn unsupported(message: impl Into<String>) -> Error {
    Error::new(
        Disposition::Unsupported,
        "diagram_exchange_unsupported",
        message,
    )
}

fn fixed(quantity: &str, observed: usize, maximum: u64) -> Result<()> {
    if observed as u64 > maximum {
        return Err(Error::limit(format!(
            "diagram exchange: {observed} {quantity} exceeds the fixed limit of {maximum}; shorten the text or split the diagram"
        )));
    }
    Ok(())
}

fn adjustable(quantity: &str, observed: usize, maximum: u64, setting: &str) -> Result<()> {
    if observed as u64 > maximum {
        return Err(Error::limit(format!(
            "diagram exchange: {observed} {quantity} exceeds {maximum}; reduce the diagram or raise Limits.{setting}"
        )));
    }
    Ok(())
}

struct ByteLimit {
    maximum: u64,
    setting: &'static str,
}

impl ByteLimit {
    fn new(limits: &Limits, maximum: u64, setting: &'static str) -> Self {
        let memory = limits.memory_bytes / 32;
        if memory < maximum {
            Self {
                maximum: memory,
                setting: "memory_bytes (text budget: memory_bytes / 32)",
            }
        } else {
            Self { maximum, setting }
        }
    }

    fn check(&self, quantity: &str, size: usize) -> Result<()> {
        adjustable(quantity, size, self.maximum, self.setting)
    }
}

fn admit(limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    crate::check(cancel)?;
    limits.validate()?;
    // Reserve room for the bounded native records, their strings and origins,
    // plus validation scratch, even when a short input expands implicit nodes.
    if limits.memory_bytes < 65_536 {
        return Err(Error::limit(format!(
            "diagram exchange needs 65536 workspace bytes; raise Limits.memory_bytes from {} to at least 65536",
            limits.memory_bytes
        )));
    }
    Ok(())
}

fn population(nodes: usize, edges: usize, limits: &Limits) -> Result<()> {
    fixed("nodes including state boundaries", nodes, MAX_NODES)?;
    fixed("edges", edges, MAX_EDGES)?;
    adjustable("nodes", nodes, limits.dag_nodes, "dag_nodes")?;
    adjustable("edges", edges, limits.dag_edges, "dag_edges")?;
    adjustable(
        "elements",
        nodes.saturating_add(edges),
        limits.units,
        "units",
    )
}

// Both syntaxes must read an emitted ID as data. The state renderer also
// creates its own root and boundary names; none may alias an authored node.
const RESERVED: &[&str] = &[
    "graph",
    "flowchart",
    "subgraph",
    "end",
    "direction",
    "LR",
    "RL",
    "TD",
    "TB",
    "BT",
    "BR",
    "style",
    "linkStyle",
    "interpolate",
    "class",
    "classDef",
    "default",
    "click",
    "href",
    "accTitle",
    "accDescr",
    "stateDiagram",
    "state",
    "rectangle",
    "as",
    "scale",
    "note",
    "title",
    "caption",
    "mainframe",
    "hide",
    "remove",
    "restore",
    "skinparam",
    "legend",
    "header",
    "footer",
    "newpage",
    "namespace",
    "constructor",
    "prototype",
    "toString",
    "valueOf",
    "hasOwnProperty",
];

fn identifier(id: &str, family: Family) -> Result<()> {
    fixed("node ID bytes", id.len(), 64)?;
    if id.is_empty() {
        return Err(invalid(
            "missing diagram node ID; supply both endpoints of each arrow",
        ));
    }
    if !id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err(unsupported(
            "use a single node ID starting with an ASCII letter, then letters, digits or underscores",
        ));
    }
    if matches!(id, "v" | "call")
        || RESERVED.iter().any(|name| id.eq_ignore_ascii_case(name))
        || (family == Family::State
            && [START, "root", "root_start", "root_end"]
                .iter()
                .any(|name| id.eq_ignore_ascii_case(name)))
    {
        return Err(unsupported(
            "reserved diagram node ID; rename the node and its references",
        ));
    }
    Ok(())
}

fn literal(text: &str, maximum: u64) -> Result<()> {
    fixed("label characters", text.chars().count(), maximum)?;
    if text.is_empty() {
        return Err(invalid(
            "empty diagram label; supply literal text or omit the label syntax",
        ));
    }
    if text == ABSENT {
        return Err(unsupported(
            "the label ε is reserved for an absent transition label; omit the label or use another name",
        ));
    }
    // Mermaid recognizes direction commands even inside some labels. Doubled
    // punctuation and repeated spaces can become Creole markup or collapse.
    let direction = text.as_bytes().windows(b"direction LR".len()).any(|part| {
        [
            "direction TB",
            "direction TD",
            "direction BT",
            "direction LR",
            "direction RL",
        ]
        .iter()
        .any(|word| part.eq_ignore_ascii_case(word.as_bytes()))
    });
    if direction
        || text.starts_with(' ')
        || text.ends_with(' ')
        || ["  ", "--", "__", ".."].iter().any(|s| text.contains(s))
        || !text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | ',' | '?' | '-' | '_'))
    {
        return Err(unsupported(
            "use literal diagram labels with letters, numbers, single spaces and simple punctuation; remove markup, escapes and directions",
        ));
    }
    Ok(())
}

/// Read one diagram, including classes, sequences, entities and Mermaid Sankey flows.
/// An absent state event becomes `ε`.
/// A Mermaid stadium or diamond selects a flowchart. In `PlantUML`, use
/// `usecase "Start" as S <<terminator>>` and `hexagon "Ready?" as D <<decision>>`.
/// One terminator starts the flow; every other terminator ends a path.
///
/// # Errors
/// Refuses malformed or unsupported syntax at an input byte offset, including
/// unsafe text, ambiguous identities and invalid topology. Input is limited to
/// 1 MiB, 4096 lines of 4096 bytes, nine nodes and twelve edges. Selected
/// resource limits and cancellation apply before returning a diagram.
pub fn read(
    notation: Notation,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Imported> {
    admit(limits, cancel)?;
    // Raising a capacity cannot admit text larger than the format ceiling.
    fixed("input bytes", bytes.len(), MAX_BYTES)
        .map_err(|error| error.at(usize::try_from(MAX_BYTES).unwrap_or(0)))?;
    let limit = if limits.control_bytes <= limits.input_resource_bytes {
        ByteLimit::new(limits, limits.control_bytes, "control_bytes")
    } else {
        ByteLimit::new(limits, limits.input_resource_bytes, "input_resource_bytes")
    };
    limit
        .check("input bytes", bytes.len())
        .map_err(|error| error.at(usize::try_from(limit.maximum).unwrap_or(0)))?;
    if uml::recognizes(notation, bytes) {
        return uml::read(notation, bytes, limits, cancel);
    }
    if let Some(profile) = Profile::detect(notation, bytes) {
        return profile.read(notation, bytes, limits, cancel);
    }
    parse::book(notation, bytes, limits, cancel)
}

/// Write one explicitly selected view, or the only view in a diagram.
/// State boundaries must be `start` (Start) and `end` (End); the native event
/// marker `ε` emits no text. Each edge occurrence retains its own origin ID.
///
/// # Errors
/// Refuses invalid diagrams, ambiguous selections and unrepresentable fields
/// rather than dropping semantics. Output is bounded by 1 MiB and the selected
/// limits. Cancellation never returns partial text.
pub fn write(
    notation: Notation,
    book: &Book,
    view: Option<&str>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Written> {
    admit(limits, cancel)?;
    let (index, selected) = emit::selected(book, view)?;
    match selected.layout {
        Layout::UmlClass {} => uml::write(notation, book, index, selected, limits, cancel),
        Layout::Sequence { .. } | Layout::DatabaseSchema {} | Layout::Sankey { .. } => {
            write_typed(notation, book, selected, limits, cancel)
        }
        _ => emit::text(notation, book, index, selected, limits, cancel),
    }
}

#[derive(Clone, Copy)]
enum Profile {
    Sequence,
    Entities,
    Sankey,
}

impl Profile {
    // Look ahead only to select a grammar. The actual reader checks every
    // physical line including comments, headers and the PlantUML footer.
    fn detect(notation: Notation, bytes: &[u8]) -> Option<Self> {
        let comment = match notation {
            Notation::Mermaid => b"%%".as_slice(),
            Notation::PlantUml => b"'".as_slice(),
        };
        let mut lines = bytes
            .split(|&b| b == b'\n')
            .take(4096)
            .map(<[u8]>::trim_ascii)
            .filter(|s| !s.is_empty() && !s.starts_with(comment));
        match (notation, lines.next()?) {
            (Notation::Mermaid, b"sequenceDiagram") => Some(Self::Sequence),
            (Notation::Mermaid, b"erDiagram") => Some(Self::Entities),
            (Notation::Mermaid, b"sankey-beta" | b"sankey") => Some(Self::Sankey),
            (Notation::PlantUml, b"@startuml") => {
                let first = std::str::from_utf8(lines.next()?).ok()?;
                if first.contains("[*]") {
                    return None;
                }
                match first.split_ascii_whitespace().next()? {
                    "entity" => Some(Self::Entities),
                    "participant" | "actor" | "opt" | "loop" | "alt" => Some(Self::Sequence),
                    "rectangle" | "state" | "class" | "interface" | "usecase" | "hexagon" => None,
                    _ if first
                        .split_once(':')
                        .is_some_and(|(ends, _)| ends.contains("->")) =>
                    {
                        Some(Self::Sequence)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn view(self) -> View {
        let (title, layout) = match self {
            Self::Sequence => (
                "Message sequence",
                Layout::Sequence {
                    fragments: Vec::new(),
                },
            ),
            Self::Entities => ("Database schema", Layout::DatabaseSchema {}),
            Self::Sankey => (
                "Quantitative flows",
                Layout::Sankey {
                    stages: Vec::new(),
                    unit: String::new(),
                },
            ),
        };
        View {
            id: "diagram".into(),
            title: title.into(),
            description: format!("{title} from the supplied diagram."),
            size: Size::Fit,
            layout,
            nodes: Vec::new(),
            edges: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn read(
        self,
        notation: Notation,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Imported> {
        let source = std::str::from_utf8(bytes)
            .map_err(|e| invalid("encode the diagram as UTF-8").at(e.valid_up_to()))?;
        let mut offset = 0;
        let mut end = None;
        let mut header = false;
        let mut lines = bytes
            .split_inclusive(|&b| b == b'\n')
            .enumerate()
            .filter_map(|(i, raw)| {
                let start = offset;
                offset += raw.len();
                crate::check(cancel)
                    .and_then(|()| parse::line(notation, raw, start, i + 1))
                    .and_then(|line| {
                        let Some(row) = line else {
                            if raw.iter().any(|b| matches!(b, b'!' | b'<' | b'>')) {
                                return Err(unsupported(
                                    "remove directives and markup from comments",
                                )
                                .at(start));
                            }
                            return Ok(None);
                        };
                        if !header {
                            header = true;
                            return Ok(None);
                        }
                        if end.is_some() {
                            return Err(unsupported("unexpected text after @enduml").at(row.start));
                        }
                        if notation == Notation::PlantUml && row.text == "@enduml" {
                            end = Some(row.start);
                            return Ok(None);
                        }
                        Ok(Some(row))
                    })
                    .transpose()
            });
        let mut input = Input {
            notation,
            limits,
            origins: Vec::new(),
            view: self.view(),
        };
        let parsed = match self {
            Self::Sequence => sequence::read(&mut input, &mut lines),
            Self::Entities => er::read(&mut input, &mut lines),
            Self::Sankey => sankey::read(&mut input, &mut lines, source),
        };
        let eof = end.unwrap_or(bytes.len());
        parsed.map_err(|e| located(e, eof))?;
        if notation == Notation::PlantUml && end.is_none() {
            return Err(invalid("close the PlantUML diagram with @enduml").at(eof));
        }
        let book = Book {
            interactive: None,
            format: "regen.diagram/1".into(),
            id: "exchange".into(),
            title: input.view.title.clone(),
            description: input.view.description.clone(),
            root: input.view.id.clone(),
            palette: None,
            views: vec![input.view],
        };
        validate(&book, limits, cancel).map_err(|e| {
            if e.disposition == Disposition::InvalidInput {
                invalid(e.message).at(eof)
            } else {
                e
            }
        })?;
        crate::check(cancel)?;
        Ok(Imported {
            book,
            origins: input.origins,
        })
    }
}

fn located(error: Error, start: usize) -> Error {
    if error.offset.is_none() && error.disposition != Disposition::Cancelled {
        error.at(start)
    } else {
        error
    }
}

struct Input<'a> {
    notation: Notation,
    limits: &'a Limits,
    view: View,
    origins: Vec<Origin>,
}

impl Input<'_> {
    fn node(&mut self, token: Token<'_>, id: &str, label: &str, data: NodeData) -> Result<()> {
        population(
            self.view.nodes.len() + 1,
            self.view.edges.len(),
            self.limits,
        )?;
        if self.view.nodes.iter().any(|n| n.id == id) {
            return Err(invalid("duplicate node declaration"));
        }
        self.origins.push(token.origin("node", id));
        self.view.nodes.push(Node {
            id: id.into(),
            label: label.into(),
            data,
            description: String::new(),
            technical: String::new(),
            group: None,
            stage: None,
            weight: None,
            focal: false,
            child: None,
            notes: Vec::new(),
            metadata: Metadata::default(),
        });
        Ok(())
    }

    fn edge(&mut self, token: Token<'_>, from: &str, to: &str, label: &str) -> Result<&mut Edge> {
        let number = self.view.edges.len() + 1;
        population(self.view.nodes.len(), number, self.limits)?;
        let id = format!("edge-{number}");
        self.origins.push(token.origin("edge", &id));
        self.view.edges.push(plain_edge(id, from, to, label));
        self.view
            .edges
            .last_mut()
            .ok_or_else(|| invalid("missing diagram edge"))
    }
}

fn plain_edge(id: String, from: &str, to: &str, label: &str) -> Edge {
    Edge {
        id,
        from: from.into(),
        to: to.into(),
        label: label.into(),
        relation: Relation::Flow,
        description: String::new(),
        optional: false,
        defeated: false,
        claim_point: None,
        from_field: None,
        to_field: None,
        multiplicity: None,
        on_delete: None,
        before: None,
        after: None,
        notes: Vec::new(),
        metadata: Metadata::default(),
        message_kind: None,
        activate: false,
        deactivate: false,
        quantity: None,
    }
}

fn write_typed(
    notation: Notation,
    book: &Book,
    view: &View,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Written> {
    let flow = matches!(view.layout, Layout::Sankey { .. });
    let sequence = matches!(view.layout, Layout::Sequence { .. });
    let tables = matches!(view.layout, Layout::DatabaseSchema {});
    if flow && notation == Notation::PlantUml {
        return Err(unsupported(
            "PlantUML has no native Sankey notation; use --to mermaid or --projection topology",
        ));
    }
    population(view.nodes.len(), view.edges.len(), limits)?;
    if !view.notes.is_empty()
        || view.nodes.iter().any(|n| {
            n.focal
                || n.weight.is_some()
                || n.group.is_some()
                || (!flow && (n.stage.is_some() || n.child.is_some()))
                || !n.description.is_empty()
                || !n.notes.is_empty()
                || !n.technical.is_empty()
                || n.metadata != Metadata::default()
        })
    {
        return Err(unsupported(
            "keep notes, node details, groups, focus and metadata in the native format",
        ));
    }
    for edge in &view.edges {
        if edge.before.is_some()
            || edge.after.is_some()
            || edge.defeated
            || edge.optional
            || edge.claim_point.is_some()
            || !edge.notes.is_empty()
            || edge.metadata != Metadata::default()
            || edge.multiplicity.is_some()
            || (!sequence && (edge.message_kind.is_some() || edge.activate || edge.deactivate))
            || (!flow && edge.quantity.is_some())
            || (!tables
                && (edge.relation != Relation::Flow
                    || edge.from_field.is_some()
                    || edge.to_field.is_some()
                    || edge.on_delete.is_some()
                    || !edge.description.is_empty()))
            || view.nodes.iter().any(|node| node.id == edge.id)
        {
            return Err(unsupported(
                "relationship details cannot be represented in this text subset",
            ));
        }
    }
    validate(book, limits, cancel)?;
    let mut out = emit::Output::empty(
        notation,
        Family::Graph,
        view.nodes.len() + view.edges.len(),
        limits,
    );
    match &view.layout {
        Layout::Sequence { fragments } => sequence::write(notation, view, fragments, &mut out)?,
        Layout::DatabaseSchema {} => er::write(notation, view, limits, &mut out)?,
        Layout::Sankey { .. } => sankey::write(view, &mut out)?,
        _ => return Err(unsupported("unknown text projection")),
    }
    out.finish(cancel)
}
