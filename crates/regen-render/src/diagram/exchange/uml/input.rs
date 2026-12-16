// SPDX-License-Identifier: Apache-2.0
use super::{ARROWS, Member, budget, class_id, count, label};
use crate::diagram::{
    Book, Edge, Layout, Multiplicity, Node, NodeData, Relation, Size, View,
    exchange::{Imported, Notation, Origin, fixed, invalid, unsupported},
    palette::Metadata,
    structured_layout, validate,
};
use regen_core::{
    Cancellation, Result,
    contracts::{Disposition, Limits},
};
use std::collections::BTreeSet;

fn comment(notation: Notation) -> &'static str {
    match notation {
        Notation::Mermaid => "%%",
        Notation::PlantUml => "'",
    }
}

fn has_arrow(text: &[u8]) -> bool {
    text.windows(2).any(|pair| matches!(pair, b"--" | b".."))
}

// Look only at the header and first PlantUML statement. In particular, a
// bare arrow must not choose classes over sequence, state or graph syntax.
pub(in super::super) fn recognizes(notation: Notation, bytes: &[u8]) -> bool {
    let mut significant = bytes
        .split(|&b| b == b'\n')
        .take(4096)
        .map(<[u8]>::trim_ascii)
        .filter(|s| !s.is_empty() && !s.starts_with(comment(notation).as_bytes()));
    match (notation, significant.next()) {
        (Notation::Mermaid, Some(b"classDiagram")) => true,
        (Notation::PlantUml, Some(b"@startuml")) => significant.next().is_some_and(|s| {
            (s.starts_with(b"class ")
                || s.starts_with(b"interface ")
                || s.starts_with(b"abstract class "))
                && !has_arrow(s)
        }),
        _ => false,
    }
}

struct Line<'a> {
    start: usize,
    text: &'a str,
}

fn line(raw: &str, start: usize, number: usize) -> Result<Option<Line<'_>>> {
    fixed("lines", number, 4096).map_err(|e| e.at(start))?;
    let raw = raw
        .strip_suffix('\n')
        .map_or(raw, |s| s.strip_suffix('\r').unwrap_or(s));
    fixed("line bytes", raw.len(), 4096).map_err(|e| e.at(start))?;
    if let Some(i) = raw.find(|c: char| {
        (c.is_control() && c != '\t')
            || matches!(
                c,
                '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{feff}'
            )
    }) {
        return Err(invalid(
            "remove control and directional characters; use LF or CRLF between statements",
        )
        .at(start + i));
    }
    let text = raw.trim_start_matches([' ', '\t']);
    Ok((!text.is_empty()).then_some(Line {
        start: start + (raw.len() - text.len()),
        text: text.trim_end_matches([' ', '\t']),
    }))
}

fn name(notation: Notation, body: &str) -> Result<(&str, &str)> {
    let (id, title) = match notation {
        Notation::Mermaid => match body.split_once("[\"") {
            Some((id, rest)) => (
                id,
                rest.strip_suffix("\"]")
                    .ok_or_else(|| invalid("close the class label with \"]"))?,
            ),
            None => (body, body),
        },
        Notation::PlantUml => match body.strip_prefix('"') {
            Some(rest) => {
                let (title, id) = rest
                    .split_once("\" as ")
                    .ok_or_else(|| invalid("follow a quoted class label with as ID"))?;
                (id, title)
            }
            None => (body, body),
        },
    };
    class_id(id)?;
    label(title, 80)?;
    Ok((id, title))
}

struct Classes<'a> {
    notation: Notation,
    limits: &'a Limits,
    view: View,
    members: usize,
}

impl Classes<'_> {
    fn declaration<'a>(
        &mut self,
        line: &Line<'a>,
        lines: &mut impl Iterator<Item = Result<Line<'a>>>,
    ) -> Result<Origin> {
        let block = line.text.strip_suffix('{');
        let header = block.map_or(line.text, |s| s.trim_end_matches([' ', '\t']));
        let (mut interface, mut is_abstract, body) =
            if let Some(body) = header.strip_prefix("class ") {
                (false, false, body)
            } else if let Some(body) = header.strip_prefix("interface ") {
                (true, false, body)
            } else if let Some(body) = header.strip_prefix("abstract class ") {
                (false, true, body)
            } else {
                return Err(unsupported(
                    "declare each class with class ID or use one typed relationship per line",
                ));
            };
        if self.notation == Notation::Mermaid && (interface || is_abstract) {
            return Err(unsupported(
                "use <<interface>> or <<abstract>> inside a Mermaid class block",
            ));
        }
        let (id, title) = name(self.notation, body)?;
        if self.view.nodes.iter().any(|node| node.id == id) {
            return Err(invalid(
                "duplicate class ID; declare each class and its role once",
            ));
        }
        let nodes = self.view.nodes.len() + 1;
        budget(nodes, self.view.edges.len(), self.members, self.limits)?;
        let mut attributes = Vec::new();
        let mut operations = Vec::new();
        let mut end = line.start + line.text.len();
        if block.is_some() {
            let mut names = BTreeSet::new();
            loop {
                let row = lines
                    .next()
                    .transpose()?
                    .ok_or_else(|| invalid("close the class block with } on its own line"))?;
                if row.text == "}" {
                    end = row.start + 1;
                    break;
                }
                if self.notation == Notation::Mermaid
                    && names.is_empty()
                    && !interface
                    && !is_abstract
                {
                    match row.text {
                        "<<interface>>" | "<<Interface>>" => {
                            interface = true;
                            continue;
                        }
                        "<<abstract>>" | "<<Abstract>>" => {
                            is_abstract = true;
                            continue;
                        }
                        _ => {}
                    }
                }
                let member = Member::parse(row.text, self.notation, &mut names)
                    .map_err(|e| e.at(row.start))?;
                let compartment = if member.parameters.is_some() {
                    &mut operations
                } else {
                    &mut attributes
                };
                fixed("members per UML compartment", compartment.len() + 1, 16)
                    .map_err(|e| e.at(row.start))?;
                self.members += 1;
                budget(nodes, self.view.edges.len(), self.members, self.limits)
                    .map_err(|e| e.at(row.start))?;
                compartment.push(member.parts(Notation::PlantUml).concat());
            }
        }
        self.view.nodes.push(Node {
            id: id.into(),
            label: title.into(),
            description: String::new(),
            technical: String::new(),
            focal: false,
            child: None,
            group: None,
            stage: None,
            metadata: Metadata::default(),
            data: NodeData::Class {
                interface,
                is_abstract,
                attributes,
                operations,
            },
        });
        Ok(Origin {
            kind: "node",
            id: id.into(),
            start: line.start,
            end,
        })
    }

    fn relationship(&mut self, line: &Line<'_>) -> Result<Origin> {
        let (ends, title) = if let Some((ends, title)) = line.text.split_once(':') {
            let title = title.trim_start_matches([' ', '\t']);
            label(title, 14)?;
            (ends, title)
        } else {
            (line.text, "")
        };
        let mut words = ends.split_ascii_whitespace();
        let syntax = || {
            unsupported(
                "use ID arrow ID with spaces and optional quoted counts at both ends; declare classes before relationships",
            )
        };
        let (Some(left), Some(second), Some(third)) = (words.next(), words.next(), words.next())
        else {
            return Err(syntax());
        };
        let (arrow, right, counts) = match (words.next(), words.next(), words.next()) {
            (None, None, None) => (second, third, None),
            (Some(fourth), Some(right), None) => {
                (third, right, Some((quoted(second)?, quoted(fourth)?)))
            }
            _ => return Err(syntax()),
        };
        let &(relation, forward, _) = ARROWS.iter().find(|(_, f, r)| arrow == *f || arrow == *r)
            .ok_or_else(|| unsupported("use -->, ..>, --|>, ..|>, --o, --* or their left-pointing forms; keep other arrows in the original notation"))?;
        let counted = matches!(
            relation,
            Relation::Association | Relation::Aggregation | Relation::Composition
        );
        if counted != counts.is_some() {
            return Err(unsupported(
                "supply both multiplicities for associations, aggregations and compositions, and neither for other relationships",
            ));
        }
        let (from, to, counts) = if arrow == forward {
            (left, right, counts)
        } else {
            (right, left, counts.map(|(l, r)| (r, l)))
        };
        for id in [from, to] {
            class_id(id)?;
            if !self.view.nodes.iter().any(|node| node.id == id) {
                return Err(invalid(
                    "undeclared class endpoint; declare both classes before using their IDs",
                ));
            }
        }
        if from == to {
            return Err(unsupported(
                "use distinct class endpoints; self-loops require the native format",
            ));
        }
        let number = self.view.edges.len() + 1;
        budget(self.view.nodes.len(), number, self.members, self.limits)?;
        let id = format!("edge-{number}");
        self.view.edges.push(Edge {
            id: id.clone(),
            from: from.into(),
            to: to.into(),
            relation,
            label: title.into(),
            multiplicity: counts.map(|(from, to)| Multiplicity {
                from: from.into(),
                to: to.into(),
            }),
            description: String::new(),
            optional: false,
            defeated: false,
            claim_point: None,
            from_field: None,
            to_field: None,
            on_delete: None,
            before: None,
            after: None,
            metadata: Metadata::default(),
        });
        Ok(Origin {
            kind: "edge",
            id,
            start: line.start,
            end: line.start + line.text.len(),
        })
    }
}

fn quoted(text: &str) -> Result<&str> {
    let value = text
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or_else(|| invalid("enclose each multiplicity in double quotes"))?;
    count(value)?;
    Ok(value)
}

pub(in super::super) fn read(
    notation: Notation,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Imported> {
    let source = std::str::from_utf8(bytes)
        .map_err(|e| invalid("encode the class diagram as UTF-8").at(e.valid_up_to()))?;
    let mut offset = 0;
    let mut lines = source
        .split_inclusive('\n')
        .enumerate()
        .filter_map(|(i, raw)| {
            let start = offset;
            offset += raw.len();
            crate::check(cancel)
                .and_then(|()| line(raw, start, i + 1))
                .transpose()
        });
    let title = "UML classes";
    let description = "Classes and typed relationships from the supplied diagram.";
    let mut classes = Classes {
        notation,
        limits,
        members: 0,
        view: View {
            id: "diagram".into(),
            title: title.into(),
            description: description.into(),
            size: Size::Fit,
            layout: Layout::UmlClass {},
            nodes: Vec::new(),
            edges: Vec::new(),
            notes: Vec::new(),
        },
    };
    let mut origins = Vec::new();
    let mut header = false;
    let mut end = None;
    while let Some(row) = lines.next() {
        let row = row?;
        if let Some(text) = row.text.strip_prefix(comment(notation)) {
            if !text.chars().all(|c| {
                c.is_alphanumeric() || matches!(c, ' ' | '\t' | '.' | ',' | '?' | '-' | '_' | ':')
            }) {
                return Err(unsupported("use plain whole-line comments outside class blocks; remove directives and markup").at(row.start));
            }
            continue;
        }
        if !header {
            // recognizes selected this exact first significant line.
            header = true;
            continue;
        }
        if end.is_some() {
            return Err(
                unsupported("unexpected data after @enduml; supply just one diagram").at(row.start),
            );
        }
        if notation == Notation::PlantUml && row.text == "@enduml" {
            end = Some(row.start);
            continue;
        }
        let item = if has_arrow(row.text.as_bytes()) {
            classes.relationship(&row)
        } else {
            classes.declaration(&row, &mut lines)
        };
        origins.push(item.map_err(|e| {
            if e.offset.is_none() && e.disposition != Disposition::Cancelled {
                e.at(row.start)
            } else {
                e
            }
        })?);
    }
    if notation == Notation::PlantUml && end.is_none() {
        return Err(
            invalid("close one PlantUML diagram with @enduml on its own line").at(bytes.len()),
        );
    }
    let end = end.unwrap_or(bytes.len());
    if classes.view.nodes.is_empty() {
        return Err(invalid("empty class diagram; declare a class with class ID").at(end));
    }
    let book = Book {
        format: "regen.diagram/1".into(),
        id: "exchange".into(),
        title: title.into(),
        description: description.into(),
        root: "diagram".into(),
        palette: None,
        views: vec![classes.view],
    };
    finish(book, origins, end, limits, cancel)
}

fn finish(
    mut book: Book,
    origins: Vec<Origin>,
    end: usize,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Imported> {
    if let Err(error) = validate(&book, limits, cancel) {
        if error.disposition != Disposition::InvalidInput {
            return Err(error);
        }
        // Only on failure, locate the first edge breaking native UML rules
        // (including hierarchy cycles) without implementing those rules here.
        let mut message = error.message;
        if let Some(view) = book.views.first_mut() {
            for origin in origins.iter().rev().filter(|o| o.kind == "edge") {
                view.edges.pop();
                match structured_layout::validate(view) {
                    Ok(()) => return Err(invalid(message).at(origin.start)),
                    Err(next) => message = next.message,
                }
            }
        }
        return Err(invalid(message).at(end));
    }
    crate::check(cancel)?;
    Ok(Imported { book, origins })
}
