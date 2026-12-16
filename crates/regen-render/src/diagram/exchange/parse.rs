// SPDX-License-Identifier: Apache-2.0
//! Parse bounded statements, borrowing tokens until the whole population fits.
use super::{
    ABSENT, Book, Cancellation, Direction, Disposition, END, Edge, Family, Imported, Layout,
    Limits, Node, NodeData, Notation, Origin, Result, START, StateBand, View, fixed,
    graph::{Shape, edge_label},
    identifier, invalid, literal, population, unsupported, validate,
};
use crate::diagram::{Relation, Size, palette::Metadata};
use regen_core::Error;

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    start: usize,
}

impl Token<'_> {
    fn trim(self) -> Self {
        let text = self.text.trim_start_matches([' ', '\t']);
        Self {
            start: self.start + (self.text.len() - text.len()),
            text: text.trim_end_matches([' ', '\t']),
        }
    }

    fn split(self, delimiter: &str) -> Option<(Self, Self)> {
        let (left, right) = self.text.split_once(delimiter)?;
        Some((
            Self { text: left, ..self },
            Self {
                text: right,
                start: self.start + left.len() + delimiter.len(),
            },
        ))
    }

    fn origin(self, kind: &'static str, id: &str) -> Origin {
        Origin {
            kind,
            id: id.into(),
            start: self.start,
            end: self.start + self.text.len(),
        }
    }
}

fn line(notation: Notation, raw: &[u8], start: usize, number: usize) -> Result<Option<Token<'_>>> {
    fixed("lines", number, 4096).map_err(|e| e.at(start))?;
    let raw = raw
        .strip_suffix(b"\n")
        .map_or(raw, |s| s.strip_suffix(b"\r").unwrap_or(s));
    fixed("line bytes", raw.len(), 4096).map_err(|e| e.at(start))?;
    let text = std::str::from_utf8(raw).map_err(|e| {
        invalid("invalid diagram text; encode the source as UTF-8").at(start + e.valid_up_to())
    })?;
    if let Some(i) = text.find(|c: char| {
        (c.is_control() && c != '\t')
            || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' |
            '\u{2060}'..='\u{206f}' | '\u{feff}')
    }) {
        return Err(invalid(
            "remove control and directional characters; use LF or CRLF between statements",
        )
        .at(start + i));
    }
    let token = Token { text, start }.trim();
    let text = token.text;
    if text.is_empty() {
        return Ok(None);
    }
    let comment = match notation {
        Notation::Mermaid => text.starts_with("%%"),
        Notation::PlantUml => text.starts_with('\''),
    };
    if comment {
        if text.contains(['{', '}', '@', '\\'])
            || text.contains("'/")
            || text.contains("/'")
            || text.contains("'!")
            || text.contains(" !")
        {
            return Err(unsupported(
                "use plain whole-line comments without directives or block delimiters",
            )
            .at(token.start));
        }
        return Ok(None);
    }
    Ok(Some(token))
}

fn header(notation: Notation, token: Token<'_>) -> Result<(Option<Family>, Option<Direction>)> {
    match (notation, token.text) {
        (Notation::PlantUml, "@startuml") => Ok((None, None)),
        (Notation::PlantUml, _) => Err(unsupported("start one PlantUML diagram with @startuml alone on a line")),
        (Notation::Mermaid, "stateDiagram-v2") => Ok((Some(Family::State), None)),
        (Notation::Mermaid, text) => {
            let mut words = text.strip_suffix(';').unwrap_or(text).split_ascii_whitespace();
            match (words.next(), words.next(), words.next()) {
                (Some("graph" | "flowchart"), Some("TD" | "TB"), None) =>
                    Ok((Some(Family::Graph), Some(Direction::Down))),
                (Some("graph" | "flowchart"), Some("LR"), None) =>
                    Ok((Some(Family::Graph), Some(Direction::Right))),
                _ => Err(unsupported(
                    "start Mermaid with flowchart or graph and TD, TB or LR, or use stateDiagram-v2; remove frontmatter and directives",
                )),
            }
        }
    }.map_err(|e| e.at(token.start))
}

fn direction(notation: Notation, text: &str) -> Option<Direction> {
    let gap = [' ', '\t'];
    match notation {
        Notation::Mermaid => {
            let value = text.strip_prefix("direction")?.strip_prefix(gap)?;
            match value.trim_start_matches(gap) {
                "TB" => Some(Direction::Down),
                "LR" => Some(Direction::Right),
                _ => None,
            }
        }
        Notation::PlantUml => {
            // PlantUML 1.2026.10 accepts flexible spacing before "direction",
            // but requires single spaces inside the rank direction itself.
            let value = text.strip_suffix("direction")?.strip_suffix(gap)?;
            match value.trim_end_matches(gap) {
                "top to bottom" => Some(Direction::Down),
                "left to right" => Some(Direction::Right),
                _ => None,
            }
        }
    }
}

struct Vertex<'a> {
    id: &'a str,
    label: Option<&'a str>,
    shape: Shape,
    token: Token<'a>,
}

struct Arrow<'a> {
    from: &'a str,
    to: &'a str,
    label: &'a str,
    token: Token<'a>,
}

impl Vertex<'_> {
    fn native(&self, layout: &Layout, edges: &[Arrow<'_>]) -> Node {
        let data = match layout {
            Layout::StateMachine { .. } => match self.id {
                START => NodeData::Start {},
                END => NodeData::End {},
                _ => NodeData::State {
                    band: StateBand::Phase,
                },
            },
            Layout::Flowchart { .. } => match self.shape {
                Shape::Plain => NodeData::Step {},
                Shape::Decision => NodeData::Decision {},
                // Only an explicit terminator can be a boundary. Native
                // validation checks degrees, reachability and branch labels.
                Shape::Terminator if edges.iter().any(|e| e.to == self.id) => NodeData::End {},
                Shape::Terminator => NodeData::Start {},
            },
            _ => NodeData::default(),
        };
        Node {
            id: self.id.into(),
            label: self.label.unwrap_or(self.id).into(),
            data,
            description: String::new(),
            technical: String::new(),
            focal: false,
            child: None,
            group: None,
            stage: None,
            metadata: Metadata::default(),
        }
    }
}

impl Arrow<'_> {
    fn native(&self, id: String) -> Edge {
        Edge {
            id,
            from: self.from.into(),
            to: self.to.into(),
            label: self.label.into(),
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
            metadata: Metadata::default(),
        }
    }
}

struct Parser<'a> {
    notation: Notation,
    family: Option<Family>,
    direction: Option<Direction>,
    nodes: Vec<Vertex<'a>>,
    edges: Vec<Arrow<'a>>,
    limits: &'a Limits,
}

fn declaration_kind(word: &str) -> Option<(Family, Shape)> {
    if word == "state" {
        return Some((Family::State, Shape::Plain));
    }
    Shape::ALL
        .into_iter()
        .find(|shape| word == shape.plantuml().0)
        .map(|shape| (Family::Graph, shape))
}

fn declaration<'a>(
    token: Token<'a>,
    notation: Notation,
    family: Family,
    shape: Shape,
    body: &'a str,
) -> Result<Vertex<'a>> {
    let gap = [' ', '\t'];
    let role = shape.plantuml().1.trim_start();
    let body = if role.is_empty() {
        body
    } else {
        body.strip_suffix(role)
            .and_then(|s| s.strip_suffix(gap))
            .ok_or_else(|| {
                unsupported(
                    "separate the PlantUML ID from <<decision>> (hexagon) or <<terminator>> (usecase) with a space or tab",
                )
            })?
            .trim_end_matches(gap)
    };
    let (id, label) = if let Some(quoted) = body.strip_prefix('"') {
        let (label, rest) = quoted
            .split_once('"')
            .ok_or_else(|| invalid("close the quoted diagram label before as ID"))?;
        if rest.ends_with('{') {
            return Err(unsupported(
                "composite declarations cannot be exchanged; use flat nodes or states",
            ));
        }
        if notation == Notation::PlantUml && rest.is_empty() {
            return Err(unsupported(
                "quoted PlantUML declarations require an explicit ID for exchange; add as ID",
            ));
        }
        let id = rest
            .strip_prefix(gap)
            .and_then(|s| s.trim_start_matches(gap).strip_prefix("as"))
            .and_then(|s| s.strip_prefix(gap))
            .ok_or_else(|| invalid("follow the quoted diagram label with as ID"))?;
        (id.trim_start_matches(gap), label)
    } else if family == Family::Graph && shape == Shape::Plain {
        (body, body)
    } else if family == Family::Graph {
        return Err(unsupported(
            "use a quoted flowchart label followed by as ID and the shape's role",
        ));
    } else {
        return Err(unsupported(
            "declare a state with state \"Label\" as ID or use its ID in a transition",
        ));
    };
    Ok(Vertex {
        id,
        label: Some(label),
        shape,
        token,
    })
}

fn flow_node(token: Token<'_>, standalone: bool) -> Result<Vertex<'_>> {
    let Some(open) = token.text.find(['[', '{', '(']) else {
        return Ok(Vertex {
            id: token.text,
            label: standalone.then_some(token.text),
            shape: Shape::Plain,
            token,
        });
    };
    let (id, body) = token.text.split_at(open);
    let (shape, rest, close) = Shape::ALL
        .into_iter()
        .find_map(|shape| {
            let (prefix, close) = shape.mermaid();
            body.strip_prefix(prefix).map(|rest| (shape, rest, close))
        })
        .ok_or_else(|| {
            unsupported("use a rectangle [Step], a diamond {Decision} or a stadium ([Start])")
        })?;
    let (label, trailing) = rest.split_once(close).ok_or_else(|| {
        invalid(format!(
            "close the Mermaid shape with {close} and use one statement per line"
        ))
    })?;
    if !trailing.is_empty() {
        return Err(unsupported(
            "unexpected syntax after a Mermaid shape; remove styling and use one arrow per line",
        ));
    }
    let label = if let Some(quoted) = label.strip_prefix('"') {
        quoted.strip_suffix('"').ok_or_else(|| {
            invalid("close the quoted Mermaid node label before the shape delimiter")
        })?
    } else {
        label
    };
    Ok(Vertex {
        id,
        label: Some(label),
        shape,
        token,
    })
}

// Only the label delimiters are removed. A supplied empty label is not an
// absent event, and a quoted or bracketed label is never silently trimmed.
fn target(tail: Token<'_>, flow: bool, family: Family) -> Result<(Token<'_>, &str)> {
    let (node, label) = if flow {
        if let Some(rest) = tail.text.strip_prefix('|') {
            let rest = Token {
                text: rest,
                start: tail.start + 1,
            };
            let (label, node) = rest.split("|").ok_or_else(|| {
                invalid("close the Mermaid edge label with | before its target").at(tail.start)
            })?;
            (node, Some(label))
        } else {
            (tail, None)
        }
    } else if let Some((node, label)) = tail.split(":") {
        (node, Some(label.trim()))
    } else {
        (tail, None)
    };
    let label = if let Some(label) = label {
        edge_label(label.text, family).map_err(|e| e.at(label.start))?;
        label.text
    } else if family == Family::State {
        ABSENT
    } else {
        ""
    };
    Ok((node.trim(), label))
}

impl<'a> Parser<'a> {
    fn vertex(&mut self, vertex: Vertex<'a>, family: Family) -> Result<&'a str> {
        let Vertex {
            id, label, token, ..
        } = vertex;
        let marker = family == Family::State && token.text == "[*]";
        if !marker {
            identifier(id, family).map_err(|e| e.at(token.start))?;
        }
        if let Some(text) = label {
            literal(text, 80).map_err(|e| e.at(token.start))?;
        }
        if let Some(previous) = self.nodes.iter_mut().find(|node| node.id == id) {
            if label.is_some() && !marker {
                if previous.label.is_some() || family == Family::State {
                    return Err(invalid("duplicate diagram node declaration; declare each ID once, before state transitions").at(token.start));
                }
                // A later explicit Mermaid shape names an earlier implicit ID.
                *previous = vertex;
            }
            return Ok(id);
        }
        if self.notation == Notation::PlantUml && family == Family::Graph && label.is_none() {
            return Err(invalid(
                "undeclared PlantUML endpoint; declare each shape before using its ID",
            )
            .at(token.start));
        }
        if label.is_none() {
            literal(id, 80).map_err(|e| e.at(token.start))?;
        }
        population(self.nodes.len() + 1, self.edges.len(), self.limits)
            .map_err(|e| e.at(token.start))?;
        self.nodes.push(vertex);
        Ok(id)
    }

    fn endpoint(&mut self, token: Token<'a>, family: Family, source: bool) -> Result<&'a str> {
        let vertex = if family == Family::State && token.text == "[*]" {
            let (id, label) = if source {
                (START, "Start")
            } else {
                (END, "End")
            };
            Vertex {
                id,
                label: Some(label),
                shape: Shape::Plain,
                token,
            }
        } else if family == Family::Graph && self.notation == Notation::Mermaid {
            flow_node(token, false).map_err(|e| e.at(token.start))?
        } else {
            Vertex {
                id: token.text,
                label: None,
                shape: Shape::Plain,
                token,
            }
        };
        self.vertex(vertex, family)
    }

    fn arrow(&mut self, token: Token<'a>, head: Token<'a>, tail: Token<'a>) -> Result<()> {
        // Mermaid 12.4.1 lexes a lone o or x touching the arrow as a link
        // marker. Longer flowchart IDs and state IDs remain whole.
        let flow = self.notation == Notation::Mermaid && self.family == Some(Family::Graph);
        if flow && matches!(head.text, "o" | "x") {
            return Err(unsupported(
                "separate the node ID from --> with a space to avoid an arrow marker",
            )
            .at(head.start));
        }
        let head = head.trim();
        if tail.text.contains("-->") {
            return Err(
                unsupported("split chained arrows into separate directed edges").at(tail.start),
            );
        }
        if self.family.is_none() && head.text != "[*]" && !tail.trim().text.starts_with("[*]") {
            return Err(unsupported(
                "ambiguous PlantUML arrow; declare rectangles, a state or a [*] boundary first",
            )
            .at(token.start));
        }
        let family = *self.family.get_or_insert(Family::State);
        let state = family == Family::State;
        let (end, label) = target(tail, flow, family)?;
        let from = self.endpoint(head, family, true)?;
        let to = self.endpoint(end, family, false)?;
        if from == to {
            return Err(unsupported(
                "self-loops are outside the exchange profile; use distinct endpoints",
            )
            .at(end.start));
        }
        if state && from == START && (to == END || self.edges.iter().any(|e| e.from == START)) {
            return Err(
                invalid("use exactly one initial [*] arrow to a regular state").at(head.start),
            );
        }
        population(self.nodes.len(), self.edges.len() + 1, self.limits)
            .map_err(|e| e.at(token.start))?;
        self.edges.push(Arrow {
            from,
            to,
            label,
            token,
        });
        Ok(())
    }

    fn statement(&mut self, mut token: Token<'a>) -> Result<()> {
        if let Some(direction) = direction(self.notation, token.text) {
            if self.direction.is_some() || !self.nodes.is_empty() {
                return Err(
                    invalid("set the diagram direction only once, before nodes and edges")
                        .at(token.start),
                );
            }
            self.direction = Some(direction);
            return Ok(());
        }
        let flow = self.notation == Notation::Mermaid && self.family == Some(Family::Graph);
        if flow && let Some(text) = token.text.strip_suffix(';') {
            token.text = text.trim_end_matches([' ', '\t']);
        }
        if let Some((head, tail)) = token.split("-->") {
            self.arrow(token, head, tail)?;
        } else if let Some((word, rest)) = token.text.split_once([' ', '\t'])
            && let Some((family, shape)) = declaration_kind(word)
        {
            if self.family.is_some_and(|kind| kind != family) || flow {
                return Err(unsupported(
                    "do not mix graph and state declarations; use Mermaid shapes such as ID[Label]",
                )
                .at(token.start));
            }
            self.family = Some(family);
            let body = rest.trim_start_matches([' ', '\t']);
            let node = declaration(token, self.notation, family, shape, body)
                .map_err(|e| e.at(token.start))?;
            self.vertex(node, family)?;
        } else if flow {
            let node = flow_node(token, true).map_err(|e| e.at(token.start))?;
            self.vertex(node, Family::Graph)?;
        } else if self.notation == Notation::PlantUml && token.text.ends_with("direction") {
            return Err(unsupported(
                "use left to right direction or top to bottom direction with single spaces between the first three words",
            )
            .at(token.start));
        } else {
            return Err(unsupported("use a single state or shape declaration or a directed --> arrow per line; remove directives and descriptions").at(token.start));
        }
        Ok(())
    }

    // Native validation checks reachability. Only on failure, locate a state
    // outside the required start-to-end paths for the source diagnostic.
    fn disconnected(&self) -> Option<usize> {
        for (root, reverse) in [(START, false), (END, true)] {
            let mut seen = vec![root];
            let mut i = 0;
            while let Some(&next) = seen.get(i) {
                for edge in &self.edges {
                    let (from, to) = if reverse {
                        (edge.to, edge.from)
                    } else {
                        (edge.from, edge.to)
                    };
                    if from == next && !seen.contains(&to) {
                        seen.push(to);
                    }
                }
                i += 1;
            }
            if let Some(node) = self.nodes.iter().find(|node| !seen.contains(&node.id)) {
                return Some(node.token.start);
            }
        }
        None
    }

    fn finish(self, end: usize, cancel: &dyn Cancellation) -> Result<Imported> {
        crate::check(cancel)?;
        if self.nodes.is_empty() {
            return Err(invalid("empty diagram; add a node or state transitions").at(end));
        }
        let direction = self.direction.unwrap_or_default();
        let state = self.family == Some(Family::State);
        let (title, layout) = if state {
            if !self.edges.iter().any(|e| e.from == START)
                || !self.edges.iter().any(|e| e.to == END)
            {
                return Err(invalid("connect a regular state to both boundaries: one outgoing [*] arrow and at least one arrow to [*]").at(end));
            }
            let maximum = self.nodes.len() * 2;
            if let Some(edge) = self.edges.get(maximum) {
                return Err(Error::limit(format!("diagram has {} transitions; the fixed limit is twice the state count ({maximum} including boundaries). Split the machine", self.edges.len())).at(edge.token.start));
            }
            ("State machine", Layout::StateMachine { direction })
        } else if self.nodes.iter().any(|node| node.shape != Shape::Plain) {
            ("Flowchart", Layout::Flowchart { direction })
        } else {
            (
                "Directed graph",
                Layout::Architecture {
                    groups: Vec::new(),
                    direction,
                },
            )
        };
        let mut origins = Vec::with_capacity(self.nodes.len() + self.edges.len());
        let nodes = self
            .nodes
            .iter()
            .map(|node| {
                origins.push(node.token.origin("node", node.id));
                node.native(&layout, &self.edges)
            })
            .collect();
        let edges = self
            .edges
            .iter()
            .enumerate()
            .map(|(i, arrow)| {
                let id = format!("edge-{}", i + 1);
                origins.push(arrow.token.origin("edge", &id));
                arrow.native(id)
            })
            .collect();
        let description = "Nodes and directed edges from the supplied diagram.";
        let book = Book {
            format: "regen.diagram/1".into(),
            id: "exchange".into(),
            title: title.into(),
            description: description.into(),
            root: "diagram".into(),
            palette: None,
            views: vec![View {
                id: "diagram".into(),
                title: title.into(),
                description: description.into(),
                size: Size::Fit,
                layout,
                nodes,
                edges,
                notes: Vec::new(),
            }],
        };
        validate(&book, self.limits, cancel).map_err(|error| {
            if error.disposition == Disposition::InvalidInput {
                // Native flowchart errors describe the whole view, not a particular shape.
                let location = if state {
                    self.disconnected().unwrap_or(end)
                } else {
                    end
                };
                error.at(location)
            } else {
                error
            }
        })?;
        crate::check(cancel)?;
        Ok(Imported { book, origins })
    }
}

pub(super) fn book(
    notation: Notation,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Imported> {
    let mut offset = 0;
    let mut lines = bytes
        .split_inclusive(|&b| b == b'\n')
        .enumerate()
        .filter_map(|(i, raw)| {
            let start = offset;
            offset += raw.len();
            crate::check(cancel)
                .and_then(|()| line(notation, raw, start, i + 1))
                .transpose()
        });
    let first = lines.next().transpose()?.ok_or_else(|| {
        invalid("empty diagram; supply one diagram header and its statements").at(bytes.len())
    })?;
    let (family, direction) = header(notation, first)?;
    let mut parser = Parser {
        notation,
        family,
        direction,
        nodes: Vec::new(),
        edges: Vec::new(),
        limits,
    };
    let mut end = None;
    for result in lines {
        let token = result?;
        if end.is_some() {
            return Err(
                unsupported("unexpected data after @enduml; supply just one diagram")
                    .at(token.start),
            );
        }
        if notation == Notation::PlantUml && token.text == "@enduml" {
            end = Some(token.start);
        } else {
            parser.statement(token)?;
        }
    }
    if notation == Notation::PlantUml && end.is_none() {
        return Err(
            invalid("incomplete PlantUML diagram; close it with @enduml on its own line")
                .at(bytes.len()),
        );
    }
    parser.finish(end.unwrap_or(bytes.len()), cancel)
}
