// SPDX-License-Identifier: Apache-2.0
use super::{ARROWS, Member, budget, class_id, count, label};
use crate::diagram::{
    Book, Edge, Node, NodeData, View,
    exchange::{ByteLimit, MAX_BYTES, Notation, Origin, Written, fixed, invalid, unsupported},
    palette::Metadata,
    validate,
};
use regen_core::{Cancellation, Result, contracts::Limits};
use std::collections::BTreeSet;

struct Text {
    notation: Notation,
    bytes: Vec<u8>,
    limit: ByteLimit,
}

impl Text {
    fn push(&mut self, parts: &[&str]) -> Result<()> {
        let size = parts
            .iter()
            .fold(self.bytes.len(), |n, s| n.saturating_add(s.len()));
        fixed("output bytes", size, MAX_BYTES)?;
        self.limit.check("output bytes", size)?;
        for part in parts {
            self.bytes.extend_from_slice(part.as_bytes());
        }
        Ok(())
    }

    fn class(&mut self, node: &Node) -> Result<()> {
        let Node {
            id,
            label: title,
            data,
            description,
            notes,
            technical,
            focal,
            weight,
            child,
            group,
            stage,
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
                "class details, focus, child links, groups, stages and metadata require the native format",
            ));
        }
        let NodeData::Class {
            interface,
            is_abstract,
            attributes,
            operations,
        } = data
        else {
            return Err(unsupported("use only class nodes in a UML class view"));
        };
        if *interface && *is_abstract {
            return Err(unsupported(
                "choose one class role: interface, abstract or concrete",
            ));
        }
        class_id(id)?;
        label(title, 80)?;
        let mermaid = self.notation == Notation::Mermaid;
        let keyword = if !mermaid && *interface {
            "interface "
        } else if !mermaid && *is_abstract {
            "abstract class "
        } else {
            "class "
        };
        if title == id {
            self.push(&[keyword, id])?;
        } else if mermaid {
            self.push(&[keyword, id, "[\"", title, "\"]"])?;
        } else {
            self.push(&[keyword, "\"", title, "\" as ", id])?;
        }
        let annotated = mermaid && (*interface || *is_abstract);
        if !annotated && attributes.is_empty() && operations.is_empty() {
            return self.push(&["\n"]);
        }
        self.push(&[" {\n"])?;
        if annotated {
            self.push(&[if *interface {
                "  <<interface>>\n"
            } else {
                "  <<abstract>>\n"
            }])?;
        }
        let mut names = BTreeSet::new();
        for (members, operation) in [(attributes, false), (operations, true)] {
            for text in members {
                let member = Member::parse(text, Notation::PlantUml, &mut names)?;
                if member.parameters.is_some() != operation {
                    return Err(unsupported(
                        "put fields in attributes and signatures in operations",
                    ));
                }
                self.push(&["  "])?;
                self.push(&member.parts(self.notation))?;
                self.push(&["\n"])?;
            }
        }
        self.push(&["}\n"])
    }

    fn edge(&mut self, edge: &Edge, nodes: &[Node]) -> Result<()> {
        let Edge {
            id,
            from,
            to,
            label: title,
            multiplicity,
            relation,
            description,
            notes,
            optional,
            defeated,
            claim_point,
            from_field,
            to_field,
            on_delete,
            message_kind,
            activate,
            deactivate,
            quantity,
            before,
            after,
            metadata,
        } = edge;
        if !description.is_empty()
            || !notes.is_empty()
            || *optional
            || *defeated
            || claim_point.is_some()
            || from_field.is_some()
            || to_field.is_some()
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
                "keep relationship details and metadata in the native format",
            ));
        }
        if nodes.iter().any(|node| node.id == *id) {
            return Err(invalid(
                "ambiguous diagram identity; use distinct node and edge IDs",
            ));
        }
        if from == to {
            return Err(unsupported(
                "use distinct class endpoints; self-loops require the native format",
            ));
        }
        let (_, arrow, _) = ARROWS
            .iter()
            .find(|(r, _, _)| r == relation)
            .ok_or_else(|| unsupported("use a supported UML class relationship"))?;
        if let Some(m) = multiplicity {
            count(&m.from)?;
            count(&m.to)?;
            self.push(&[from, " \"", &m.from, "\" ", arrow, " \"", &m.to, "\" ", to])?;
        } else {
            self.push(&[from, " ", arrow, " ", to])?;
        }
        if !title.is_empty() {
            label(title, 14)?;
            self.push(&[" : ", title])?;
        }
        self.push(&["\n"])
    }
}

pub(in super::super) fn write(
    notation: Notation,
    book: &Book,
    index: usize,
    view: &View,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Written> {
    if book.palette.is_some() || !view.notes.is_empty() {
        return Err(unsupported(
            "diagram palettes and view notes require the native format",
        ));
    }
    let mut members = 0;
    budget(view.nodes.len(), view.edges.len(), members, limits)?;
    for node in &view.nodes {
        if let NodeData::Class {
            attributes,
            operations,
            ..
        } = &node.data
        {
            for compartment in [attributes, operations] {
                // 7 classes x 2 compartments x 16 members of 160 bytes leave
                // room for syntax and relations under Mermaid's 50k ceiling.
                fixed("members per UML compartment", compartment.len(), 16)?;
                members += compartment.len();
            }
        }
    }
    budget(view.nodes.len(), view.edges.len(), members, limits)?;
    validate(book, limits, cancel)?;
    let mut out = Text {
        notation,
        bytes: Vec::new(),
        limit: ByteLimit::new(limits, limits.output_bytes, "output_bytes"),
    };
    out.push(&[match notation {
        Notation::Mermaid => "classDiagram\n",
        Notation::PlantUml => "@startuml\n",
    }])?;
    let mut origins = Vec::with_capacity(view.nodes.len() + view.edges.len());
    for (i, node) in view.nodes.iter().enumerate() {
        crate::check(cancel)?;
        let start = out.bytes.len();
        out.class(node).map_err(|mut e| {
            e.message = format!("views[{index}].nodes[{i}]: {}", e.message);
            e
        })?;
        origins.push(Origin {
            kind: "node",
            id: node.id.clone(),
            start,
            end: out.bytes.len() - 1,
        });
    }
    for (i, edge) in view.edges.iter().enumerate() {
        crate::check(cancel)?;
        let start = out.bytes.len();
        out.edge(edge, &view.nodes).map_err(|mut e| {
            e.message = format!("views[{index}].edges[{i}]: {}", e.message);
            e
        })?;
        origins.push(Origin {
            kind: "edge",
            id: edge.id.clone(),
            start,
            end: out.bytes.len() - 1,
        });
    }
    if notation == Notation::PlantUml {
        out.push(&["@enduml\n"])?;
    }
    crate::check(cancel)?;
    Ok(Written {
        bytes: out.bytes,
        origins,
    })
}
