// SPDX-License-Identifier: Apache-2.0
//! Message order, lifelines and inclusive, one-based combined fragments.
use super::{
    Family, Input, Layout, NodeData, Notation, Result, Token, View, emit::Output, fixed,
    identifier, invalid, literal, located, unsupported,
};
use crate::diagram::{FragmentOperator, FragmentRegion, MessageKind, SequenceFragment};

fn participant_id(id: &str) -> Result<()> {
    identifier(id, Family::Graph)?;
    if [
        "participant",
        "actor",
        "activate",
        "deactivate",
        "opt",
        "alt",
        "else",
        "loop",
        "par",
        "and",
        "break",
        "critical",
        "rect",
        "autonumber",
        "box",
        "create",
        "destroy",
        "sequenceDiagram",
    ]
    .iter()
    .any(|name| id.eq_ignore_ascii_case(name))
    {
        return Err(unsupported("rename the reserved sequence participant ID"));
    }
    Ok(())
}

fn declare(input: &mut Input<'_>, row: Token<'_>, actor: bool, body: &str) -> Result<()> {
    let (id, label) = match input.notation {
        Notation::Mermaid => body.split_once(" as ").unwrap_or((body, body)),
        Notation::PlantUml => {
            if let Some(quoted) = body.strip_prefix('"') {
                let (label, id) = quoted
                    .split_once("\" as ")
                    .ok_or_else(|| invalid("follow the quoted participant name with as ID"))?;
                (id, label)
            } else {
                (body, body)
            }
        }
    };
    participant_id(id)?;
    literal(label, 80)?;
    fixed("participants", input.view.nodes.len() + 1, 6)?;
    input.node(row, id, label, NodeData::Participant { actor })
}

fn message(input: &mut Input<'_>, row: Token<'_>) -> Result<()> {
    let (ends, label) = row
        .text
        .split_once(':')
        .ok_or_else(|| unsupported("use one message per line with a colon and a label"))?;
    let label = label.trim_start_matches([' ', '\t']);
    literal(label, 14)?;
    let (sender, rest) = ends.split_at(
        ends.find('-')
            .ok_or_else(|| unsupported("missing sequence arrow"))?,
    );
    let from = sender.trim_end_matches([' ', '\t']);
    let arrows: &[(&str, MessageKind)] = match input.notation {
        Notation::Mermaid => &[
            ("-->>", MessageKind::Return),
            ("-->", MessageKind::Return),
            ("->>", MessageKind::Sync),
            ("->", MessageKind::Sync),
            ("--)", MessageKind::Async),
            ("-)", MessageKind::Async),
        ],
        Notation::PlantUml => &[
            ("-->", MessageKind::Return),
            ("->>", MessageKind::Async),
            ("->", MessageKind::Sync),
        ],
    };
    let (kind, receiver) = arrows
        .iter()
        .find_map(|(arrow, kind)| rest.strip_prefix(*arrow).map(|s| (*kind, s)))
        .ok_or_else(|| unsupported("unsupported sequence arrow"))?;
    let (to, activate, deactivate) = match input.notation {
        Notation::Mermaid => (
            receiver.strip_prefix(['+', '-']).unwrap_or(receiver),
            receiver.starts_with('+'),
            receiver.starts_with('-'),
        ),
        Notation::PlantUml => {
            let receiver = receiver.trim_end_matches([' ', '\t']);
            (
                receiver
                    .strip_suffix("++")
                    .or_else(|| receiver.strip_suffix("--"))
                    .unwrap_or(receiver),
                receiver.ends_with("++"),
                receiver.ends_with("--"),
            )
        }
    };
    let to = to.trim_matches([' ', '\t']);
    let target = ends.rfind(to).ok_or_else(|| invalid("missing receiver"))?;
    for (id, start) in [(from, row.start), (to, row.start + target)] {
        participant_id(id)?;
        if !input.view.nodes.iter().any(|n| n.id == id) {
            fixed("participants", input.view.nodes.len() + 1, 6)?;
            let token = Token { text: id, start };
            input.node(token, id, id, NodeData::Participant { actor: false })?;
        }
    }
    let edge = input.edge(row, from, to, label)?;
    edge.message_kind = Some(kind);
    edge.activate = activate;
    edge.deactivate = deactivate;
    Ok(())
}

fn activity(input: &mut Input<'_>, row: Token<'_>, activate: bool, id: &str) -> Result<()> {
    let edge = input
        .view
        .edges
        .last_mut()
        .ok_or_else(|| invalid("activation must follow a message"))?;
    let (expected, flag) = if activate {
        (&edge.to, &mut edge.activate)
    } else {
        (&edge.from, &mut edge.deactivate)
    };
    if *flag || expected != id {
        return Err(invalid(
            "activate the receiver or deactivate the sender of the preceding message once",
        ));
    }
    *flag = true;
    if let Some(origin) = input.origins.last_mut() {
        origin.end = row.start + row.text.len();
    }
    Ok(())
}

fn region(guard: &str, count: u32) -> Result<FragmentRegion> {
    literal(guard, 60)?;
    Ok(FragmentRegion {
        guard: guard.into(),
        start_message: count + 1,
        end_message: 0,
    })
}

fn end_region(fragment: &mut SequenceFragment, count: u32) -> Result<()> {
    let last = fragment
        .regions
        .last_mut()
        .ok_or_else(|| invalid("missing fragment region"))?;
    if last.start_message > count {
        return Err(invalid("each fragment region needs at least one message"));
    }
    last.end_message = count;
    Ok(())
}

pub(super) fn read<'a>(
    input: &mut Input<'_>,
    lines: impl Iterator<Item = Result<Token<'a>>>,
) -> Result<()> {
    let mut fragments = Vec::new();
    let mut open: Option<SequenceFragment> = None;
    let mut after_message = false;
    for row in lines {
        let row = row?;
        let (word, body) = row.text.split_once(' ').unwrap_or((row.text, ""));
        let Ok(count) = u32::try_from(input.view.edges.len()) else {
            return Err(invalid("too many messages"));
        };
        let mut statement = || -> Result<()> {
            let previous = after_message;
            after_message = false;
            match word {
                "participant" | "actor" => declare(input, row, word == "actor", body),
                "activate" | "deactivate" if previous => {
                    after_message = true;
                    activity(input, row, word == "activate", body)
                }
                "opt" | "loop" | "alt" => {
                    if open.is_some() {
                        return Err(unsupported(
                            "nested sequence fragments require a separate view",
                        ));
                    }
                    fixed("sequence fragments", fragments.len() + 1, 2)?;
                    open = Some(SequenceFragment {
                        id: format!("fragment-{}", fragments.len() + 1),
                        operator: match word {
                            "opt" => FragmentOperator::Opt,
                            "loop" => FragmentOperator::Loop,
                            _ => FragmentOperator::Alt,
                        },
                        regions: vec![region(body, count)?],
                    });
                    Ok(())
                }
                "else" => {
                    let fragment = open
                        .as_mut()
                        .filter(|f| f.operator == FragmentOperator::Alt && f.regions.len() == 1)
                        .ok_or_else(|| {
                            invalid("else requires an open alt and a single previous region")
                        })?;
                    end_region(fragment, count)?;
                    fragment.regions.push(region(body, count)?);
                    Ok(())
                }
                "end" if body.is_empty() => {
                    let mut fragment = open
                        .take()
                        .ok_or_else(|| invalid("unmatched fragment end"))?;
                    end_region(&mut fragment, count)?;
                    fragments.push(fragment);
                    Ok(())
                }
                _ => {
                    after_message = true;
                    message(input, row)
                }
            }
        };
        statement().map_err(|e| located(e, row.start))?;
    }
    if open.is_some() || input.view.nodes.len() < 2 || input.view.edges.is_empty() {
        return Err(invalid(
            "supply 2–6 participants and 1–12 messages and close every fragment with end",
        ));
    }
    input.view.layout = Layout::Sequence { fragments };
    Ok(())
}

pub(super) fn write(
    notation: Notation,
    view: &View,
    fragments: &[SequenceFragment],
    out: &mut Output,
) -> Result<()> {
    let mermaid = notation == Notation::Mermaid;
    out.line(&[if mermaid {
        "sequenceDiagram"
    } else {
        "@startuml"
    }])?;
    for node in &view.nodes {
        let NodeData::Participant { actor } = node.data else {
            return Err(unsupported("expected a sequence participant"));
        };
        participant_id(&node.id)?;
        literal(&node.label, 80)?;
        let word = if actor { "actor " } else { "participant " };
        let start = if node.label == node.id {
            out.line(&[word, &node.id])?
        } else if mermaid {
            out.line(&[word, &node.id, " as ", &node.label])?
        } else {
            out.line(&[word, "\"", &node.label, "\" as ", &node.id])?
        };
        out.mark("node", &node.id, start, out.position() - 1);
    }
    for (number, edge) in (1u32..).zip(&view.edges) {
        for fragment in fragments {
            for (i, region) in fragment.regions.iter().enumerate() {
                if region.start_message == number {
                    let keyword = match fragment.operator {
                        FragmentOperator::Opt => "opt ",
                        FragmentOperator::Loop => "loop ",
                        FragmentOperator::Alt if i == 0 => "alt ",
                        FragmentOperator::Alt => "else ",
                    };
                    literal(&region.guard, 60)?;
                    out.line(&[keyword, &region.guard])?;
                }
            }
        }
        literal(&edge.label, 14)?;
        let start = if mermaid {
            let arrow = match edge.message_kind.unwrap_or_default() {
                MessageKind::Sync => "->>",
                MessageKind::Return => "-->>",
                MessageKind::Async => "-)",
            };
            let suffix = if edge.activate {
                "+"
            } else if edge.deactivate {
                "-"
            } else {
                ""
            };
            out.line(&[&edge.from, arrow, suffix, &edge.to, ": ", &edge.label])?
        } else {
            let arrow = match edge.message_kind.unwrap_or_default() {
                MessageKind::Sync => " -> ",
                MessageKind::Return => " --> ",
                MessageKind::Async => " ->> ",
            };
            let suffix = if edge.activate {
                " ++"
            } else if edge.deactivate {
                " --"
            } else {
                ""
            };
            out.line(&[&edge.from, arrow, &edge.to, suffix, " : ", &edge.label])?
        };
        if edge.activate && edge.deactivate {
            out.line(&["deactivate ", &edge.from])?;
        }
        out.mark("edge", &edge.id, start, out.position() - 1);
        if fragments
            .iter()
            .any(|f| f.regions.last().is_some_and(|r| r.end_message == number))
        {
            out.line(&["end"])?;
        }
    }
    Ok(())
}
