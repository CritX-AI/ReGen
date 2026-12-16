// SPDX-License-Identifier: Apache-2.0
//! Exchange directed graphs, flowcharts and flat state machines through a validated diagram.
//!
//! The caller selects the notation. Neither path invokes a diagram engine. Text
//! from [`write`] preserves node IDs, labels, direction, supported flow shapes,
//! state boundaries and ordered edges, not geometry, metadata or edge IDs.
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
mod graph;
mod parse;
#[cfg(test)]
mod tests;
mod topology;

pub use topology::{Topology, write_topology};

use super::{Book, Direction, Edge, Layout, Node, NodeData, Role, StateBand, View, validate};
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

/// Read one graph, flowchart or flat state machine. An absent state event becomes `ε`.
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
    if book.views.len() <= 32
        && (view.is_some() || book.views.len() == 1)
        && let Some((index, selected)) = book
            .views
            .iter()
            .enumerate()
            .find(|(_, v)| view.is_none_or(|id| id == v.id))
        && matches!(selected.layout, Layout::UmlClass {})
    {
        return uml::write(notation, book, index, selected, limits, cancel);
    }
    emit::text(notation, book, view, limits, cancel)
}

mod uml;
