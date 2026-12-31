// SPDX-License-Identifier: Apache-2.0
//! Bounded CSV flows. Node identity in Mermaid is the decoded field text.
use super::{
    Input, Layout, NodeData, Result, Token, View, emit::Output, fixed, invalid, located,
    unsupported,
};
use crate::diagram::Group;
use std::collections::{BTreeMap, BTreeSet};

fn label(text: &str) -> Result<()> {
    fixed("Sankey label characters", text.chars().count(), 80)?;
    if text.trim().is_empty()
        || !text.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, ' ' | '.' | ',' | '?' | '-' | '_' | '"' | '\n')
        })
    {
        return Err(unsupported(
            "use literal CSV labels without directives, markup or scripts",
        ));
    }
    Ok(())
}

fn quantity(token: &str) -> Result<f64> {
    fixed("Sankey quantity bytes", token.len(), 64)?;
    token
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| invalid("Sankey quantities must be positive finite numbers"))
}

fn field(text: &str, last: bool) -> Result<(String, &str)> {
    let bad = || invalid("use exactly three CSV fields and double quotes within quoted fields");
    let (value, tail) = if let Some(mut rest) = text.strip_prefix('"') {
        let mut decoded = String::new();
        loop {
            let (part, after) = rest.split_once('"').ok_or_else(bad)?;
            decoded.push_str(part);
            if let Some(next) = after.strip_prefix('"') {
                decoded.push('"');
                rest = next;
            } else {
                break (decoded.replace("\r\n", "\n"), after);
            }
        }
    } else {
        let end = text.find(',').unwrap_or(text.len());
        let (part, tail) = text.split_at(end);
        if part.contains(['"', '\r', '\n']) {
            return Err(bad());
        }
        (part.into(), tail)
    };
    if last {
        if !tail.is_empty() {
            return Err(bad());
        }
        Ok((value, tail))
    } else {
        Ok((value, tail.strip_prefix(',').ok_or_else(bad)?))
    }
}

fn endpoint(input: &mut Input<'_>, token: Token<'_>, text: &str) -> Result<String> {
    label(text)?;
    if let Some(node) = input.view.nodes.iter().find(|node| node.label == text) {
        return Ok(node.id.clone());
    }
    let id = format!("node-{}", input.view.nodes.len() + 1);
    input.node(
        token,
        &id,
        text,
        NodeData::SankeyNode {
            value_text: String::new(),
        },
    )?;
    Ok(id)
}

fn flow(input: &mut Input<'_>, row: Token<'_>) -> Result<()> {
    let mut rest = row.text;
    let mut next = || -> Result<String> {
        let start = row.start + (row.text.len() - rest.len());
        let (value, tail) = field(rest, false)?;
        let (raw, _) = rest.split_at(rest.len() - tail.len() - 1);
        rest = tail;
        endpoint(input, Token { start, text: raw }, &value)
    };
    let from = next()?;
    let to = next()?;
    if from == to {
        return Err(invalid("Sankey flows require distinct endpoints"));
    }
    let (amount, _) = field(rest, true)?;
    quantity(&amount)?;
    input.edge(row, &from, &to, "")?.quantity = Some(amount);
    Ok(())
}

#[derive(Default)]
struct Throughput {
    incoming: f64,
    outgoing: f64,
    rank: Option<usize>,
}

fn analyze(view: &View) -> Result<(BTreeMap<&str, Throughput>, usize)> {
    let mut nodes: BTreeMap<_, _> = view
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), Throughput::default()))
        .collect();
    let bad =
        || invalid("each Sankey node needs a distinct label and a positive finite throughput");
    for edge in &view.edges {
        let amount = quantity(edge.quantity.as_deref().ok_or_else(bad)?)?;
        nodes.get_mut(edge.from.as_str()).ok_or_else(bad)?.outgoing += amount;
        nodes.get_mut(edge.to.as_str()).ok_or_else(bad)?.incoming += amount;
    }
    let mut stages = 0;
    for _ in 0..nodes.len() {
        let mut progress = false;
        for node in &view.nodes {
            let id = node.id.as_str();
            if nodes.get(id).is_some_and(|n| n.rank.is_some()) {
                continue;
            }
            let rank = view
                .edges
                .iter()
                .filter(|e| e.to == id)
                .try_fold(0usize, |rank, edge| {
                    Some(rank.max(nodes.get(edge.from.as_str())?.rank? + 1))
                });
            if let Some(rank) = rank {
                let quantity = nodes.get_mut(id).ok_or_else(bad)?;
                quantity.rank = Some(rank);
                let value = quantity.incoming.max(quantity.outgoing);
                if !value.is_finite() || value <= 0.0 {
                    return Err(bad());
                }
                stages = stages.max(rank + 1);
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }
    if nodes.values().any(|n| n.rank.is_none()) {
        return Err(invalid("Sankey flows must form an acyclic directed graph"));
    }
    fixed("Sankey stages", stages, 4)?;
    if stages < 2 {
        return Err(invalid("supply at least one Sankey flow"));
    }
    Ok((nodes, stages))
}

pub(super) fn read<'a>(
    input: &mut Input<'_>,
    lines: &mut impl Iterator<Item = Result<Token<'a>>>,
    source: &'a str,
) -> Result<()> {
    while let Some(row) = lines.next() {
        let mut row = row?;
        // A logical CSV record may span physical lines. Borrow the original
        // range so commas, indentation, CRLF and doubled quotes retain offsets.
        let mut quoted = row.text.matches('"').count() % 2 == 1;
        while quoted {
            let next = lines
                .next()
                .transpose()?
                .ok_or_else(|| invalid("unterminated quoted CSV field").at(row.start))?;
            let end = next.start + next.text.len();
            fixed("Sankey record bytes", end - row.start, 4096).map_err(|e| e.at(row.start))?;
            row.text = source
                .get(row.start..end)
                .ok_or_else(|| invalid("invalid CSV span"))?;
            quoted ^= next.text.matches('"').count() % 2 == 1;
        }
        flow(input, row).map_err(|e| located(e, row.start))?;
    }
    let (totals, stages) = analyze(&input.view)?;
    let assigned = input
        .view
        .nodes
        .iter()
        .map(|node| {
            let q = totals
                .get(node.id.as_str())
                .ok_or_else(|| invalid("missing Sankey node"))?;
            let throughput = q.incoming.max(q.outgoing);
            let mut value = throughput.to_string();
            if value.len() > 32 {
                value = format!("{throughput:e}");
            }
            Ok((format!("stage-{}", q.rank.unwrap_or_default() + 1), value))
        })
        .collect::<Result<Vec<_>>>()?;
    for (node, (stage, value_text)) in input.view.nodes.iter_mut().zip(assigned) {
        node.stage = Some(stage);
        node.data = NodeData::SankeyNode { value_text };
    }
    input.view.layout = Layout::Sankey {
        stages: (1..=stages)
            .map(|i| Group {
                id: format!("stage-{i}"),
                label: format!("Stage {i}"),
                description: String::new(),
            })
            .collect(),
        unit: String::new(),
    };
    Ok(())
}

fn encode(text: &str) -> String {
    if text.contains([',', '"', '\n']) || text.trim() != text {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.into()
    }
}

pub(super) fn write(view: &View, out: &mut Output) -> Result<()> {
    let Layout::Sankey { stages, .. } = &view.layout else {
        return Err(invalid("expected a Sankey view"));
    };
    let (totals, count) = analyze(view)?;
    let mut names = BTreeSet::new();
    for node in &view.nodes {
        label(&node.label)?;
        let q = totals
            .get(node.id.as_str())
            .ok_or_else(|| invalid("missing Sankey node"))?;
        let stage = q.rank.and_then(|i| stages.get(i));
        let NodeData::SankeyNode { value_text } = &node.data else {
            return Err(invalid("expected a Sankey node"));
        };
        if !names.insert(&node.label)
            || count != stages.len()
            || stage.map(|g| &g.id) != node.stage.as_ref()
            || (!value_text.is_empty()
                && value_text.parse::<f64>().ok() != Some(q.incoming.max(q.outgoing)))
        {
            return Err(unsupported(
                "CSV requires distinct labels, longest-path stages and throughput derived from the flows",
            ));
        }
    }
    out.line(&["sankey-beta"])?;
    let mut seen = BTreeSet::new();
    for edge in &view.edges {
        if !edge.label.is_empty() {
            return Err(unsupported("Sankey CSV has no field for edge labels"));
        }
        let lookup = |id: &str| {
            view.nodes
                .iter()
                .find(|n| n.id == id)
                .map(|n| encode(&n.label))
                .ok_or_else(|| invalid("unknown Sankey endpoint"))
        };
        let a = lookup(&edge.from)?;
        let b = lookup(&edge.to)?;
        let amount = edge
            .quantity
            .as_deref()
            .ok_or_else(|| invalid("missing Sankey quantity"))?;
        let start = out.line(&[&a, ",", &b, ",", amount])?;
        if seen.insert(&edge.from) {
            out.mark("node", &edge.from, start, start + a.len());
        }
        if seen.insert(&edge.to) {
            let second = start + a.len() + 1;
            out.mark("node", &edge.to, second, second + b.len());
        }
        out.mark("edge", &edge.id, start, out.position() - 1);
    }
    Ok(())
}
