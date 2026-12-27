// SPDX-License-Identifier: Apache-2.0
//! Crow's-foot notation names tables. A native FK also needs visible, unique column endpoints.
use super::{
    Edge, Family, Input, Limits, Node, NodeData, Notation, Result, Token, View, adjustable,
    emit::Output, fixed, identifier, invalid, literal, located, population, unsupported,
};
use crate::diagram::{Column, Constraint, DeleteAction, Multiplicity, Relation};

const FEET: [(&str, &str, &str); 6] = [
    ("||--o{", "1", "0..*"),
    ("||--|{", "1", "1..*"),
    ("||--||", "1", "1"),
    ("}o--o{", "0..*", "0..*"),
    ("}o--||", "0..*", "1"),
    ("}|--||", "1..*", "1"),
];

fn name(text: &str) -> Result<()> {
    fixed("column name or type bytes", text.len(), 80)?;
    if !text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || text.contains("__")
    {
        return Err(unsupported(
            "use simple column names and types with letters, digits and underscores",
        ));
    }
    Ok(())
}

fn column(text: &str, notation: Notation) -> Result<Column> {
    let bad =
        || unsupported("use type name [PK, FK, UK] or PlantUML [*] name : type [<<FK>>] [<<UK>>]");
    let mut constraints = Vec::new();
    let (field, ty, keys) = match notation {
        Notation::Mermaid => {
            let (ty, rest) = text.split_once([' ', '\t']).ok_or_else(bad)?;
            let rest = rest.trim_ascii_start();
            let (field, keys) = rest.split_once([' ', '\t']).unwrap_or((rest, ""));
            (field, ty, keys.trim_ascii_start())
        }
        Notation::PlantUml => {
            let (field, rest) = text.split_once(':').ok_or_else(bad)?;
            let field = if let Some(pk) = field.strip_prefix('*') {
                constraints.push(Constraint::Pk);
                pk.trim_ascii()
            } else {
                field.trim_ascii()
            };
            let mut fields = rest.split_ascii_whitespace();
            let ty = fields.next().ok_or_else(bad)?;
            for key in fields {
                constraints.push(match key {
                    "<<PK>>" => Constraint::Pk,
                    "<<FK>>" => Constraint::Fk,
                    "<<UK>>" | "<<UQ>>" => Constraint::Uq,
                    _ => return Err(bad()),
                });
                fixed("column keys", constraints.len(), 3)?;
            }
            (field, ty, "")
        }
    };
    name(field)?;
    name(ty)?;
    if !keys.is_empty() {
        for key in keys.split(',') {
            constraints.push(match key.trim_ascii() {
                "PK" => Constraint::Pk,
                "FK" => Constraint::Fk,
                "UK" => Constraint::Uq,
                _ => return Err(bad()),
            });
            fixed("column keys", constraints.len(), 3)?;
        }
    }
    // PlantUML places the primary-key marker before the column.
    constraints.sort_by_key(|c| match c {
        Constraint::Pk => 0,
        Constraint::Fk => 1,
        Constraint::Uq => 2,
        Constraint::Nn => 3,
    });
    Ok(Column {
        name: field.into(),
        sql_type: ty.into(),
        constraints,
    })
}

fn entity_id(id: &str) -> Result<()> {
    identifier(id, Family::Graph)?;
    if ["entity", "erDiagram", "direction", "url"]
        .iter()
        .any(|key| id.eq_ignore_ascii_case(key))
    {
        return Err(unsupported("rename the reserved entity ID"));
    }
    Ok(())
}

fn entity(notation: Notation, header: &str) -> Result<(&str, &str)> {
    let syntax = || unsupported("use ID[\"Label\"] or PlantUML entity \"Label\" as ID");
    let (id, label) = match notation {
        Notation::Mermaid => {
            if let Some((id, rest)) = header.split_once("[\"") {
                (id, rest.strip_suffix("\"]").ok_or_else(syntax)?)
            } else {
                (header, header)
            }
        }
        Notation::PlantUml => {
            let rest = header.strip_prefix("entity ").ok_or_else(syntax)?;
            if let Some(quoted) = rest.strip_prefix('"') {
                let (label, id) = quoted.split_once("\" as ").ok_or_else(syntax)?;
                (id, label)
            } else {
                (rest, rest)
            }
        }
    };
    entity_id(id)?;
    literal(label, 80)?;
    Ok((id, label))
}

fn budget(nodes: usize, edges: usize, columns: usize, limits: &Limits) -> Result<()> {
    fixed("entities", nodes, 5)?;
    fixed("foreign keys", edges, 6)?;
    population(nodes, edges, limits)?;
    adjustable(
        "elements including columns",
        nodes + edges + columns,
        limits.units,
        "units",
    )
}

fn table<'a>(
    input: &mut Input<'_>,
    row: Token<'a>,
    lines: &mut impl Iterator<Item = Result<Token<'a>>>,
    total: &mut usize,
) -> Result<()> {
    let (header, rest) = row
        .text
        .split_once('{')
        .ok_or_else(|| unsupported("open an entity block with { after its ID"))?;
    let (id, label) = entity(input.notation, header.trim_ascii_end())?;
    let nodes = input.view.nodes.len() + 1;
    let edges = input.view.edges.len();
    budget(nodes, edges, *total, input.limits)?;
    let mut columns = Vec::new();
    let mut part = rest.trim_ascii_start();
    let mut start = row.start;
    let mut end = row.start + row.text.len();
    loop {
        let closing = part.strip_suffix('}');
        let text = closing.unwrap_or(part).trim_ascii_end();
        if !text.is_empty() {
            fixed("columns per entity", columns.len() + 1, 16).map_err(|e| e.at(start))?;
            *total += 1;
            budget(nodes, edges, *total, input.limits).map_err(|e| e.at(start))?;
            columns.push(column(text, input.notation).map_err(|e| e.at(start))?);
        }
        if closing.is_some() {
            break;
        }
        let next = lines
            .next()
            .transpose()?
            .ok_or_else(|| invalid("close the entity block with }"))?;
        part = next.text;
        start = next.start;
        end = next.start + part.len();
    }
    if columns.is_empty() {
        return Err(invalid("declare at least one column per entity"));
    }
    input.node(
        row,
        id,
        label,
        NodeData::Table {
            schema: "public".into(),
            columns,
            visible: Vec::new(),
            indexes: Vec::new(),
        },
    )?;
    if let Some(origin) = input.origins.last_mut() {
        origin.end = end;
    }
    Ok(())
}

fn columns(node: &Node) -> Result<&[Column]> {
    if let NodeData::Table { columns, .. } = &node.data {
        Ok(columns)
    } else {
        Err(unsupported("expected a database table"))
    }
}

struct Link<'a> {
    source: &'a Node,
    field: &'a Column,
    target: &'a Node,
    key: &'a Column,
}

fn resolve<'a>(
    nodes: &'a [Node],
    left: &str,
    right: &str,
    counts: &Multiplicity,
) -> Result<Link<'a>> {
    let lookup = |id: &str| {
        nodes
            .iter()
            .find(|n| n.id == id)
            .ok_or_else(|| invalid("declare both tables in each relationship"))
    };
    let (a, b) = (lookup(left)?, lookup(right)?);
    let mut candidates = Vec::new();
    for (source, target, one) in [(a, b, &counts.from), (b, a, &counts.to)] {
        if one == "1" && counts.from != counts.to {
            continue;
        }
        let keys = columns(target)?;
        let single = keys
            .iter()
            .filter(|c| c.constraints.contains(&Constraint::Pk))
            .count()
            == 1;
        for field in columns(source)?
            .iter()
            .filter(|c| c.constraints.contains(&Constraint::Fk))
        {
            for key in keys.iter().filter(|c| {
                c.constraints.contains(&Constraint::Uq)
                    || (single && c.constraints.contains(&Constraint::Pk))
            }) {
                candidates.push(Link {
                    source,
                    field,
                    target,
                    key,
                });
            }
        }
    }
    if candidates.len() > 1 {
        candidates.retain(|link| {
            let field = &link.field.name;
            let name = &link.key.name;
            field.eq_ignore_ascii_case(&format!("{}_{name}", link.target.id))
                || (name != "id" && field.eq_ignore_ascii_case(name))
        });
    }
    if candidates.len() != 1 {
        return Err(unsupported(
            "identify one FK column and a single PK or unique target per relationship; use the native schema for ambiguous endpoints",
        ));
    }
    candidates
        .pop()
        .ok_or_else(|| invalid("missing foreign key"))
}

// DatabaseSchema rejects UML multiplicity fields. Keep both counts and the
// direction of the verb in a reversible description, even when FK order flips.
fn description(counts: &Multiplicity, reverse: bool) -> String {
    let side = if reverse { "target" } else { "source" };
    format!(
        "Cardinality {} to {}, read from the FK {side}.",
        counts.from, counts.to
    )
}

fn relation(input: &mut Input<'_>, row: Token<'_>, total: usize) -> Result<()> {
    let bad = || unsupported("use two entity IDs, a crow's-foot relationship and a literal label");
    let (ends, label) = row.text.split_once(':').ok_or_else(bad)?;
    let label = label.trim_ascii_start();
    let label = if let Some(s) = label.strip_prefix('"') {
        s.strip_suffix('"').ok_or_else(bad)?
    } else {
        label
    };
    literal(label, 14)?;
    let mut words = ends.split_ascii_whitespace();
    let (Some(left), Some(arrow), Some(right), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return Err(bad());
    };
    entity_id(left)?;
    entity_id(right)?;
    if left == right || !FEET.iter().any(|(a, _, _)| *a == arrow) {
        return Err(bad());
    }
    budget(
        input.view.nodes.len(),
        input.view.edges.len() + 1,
        total,
        input.limits,
    )?;
    // Resolve only after all tables are known. Mermaid often lists links first.
    input.edge(row, left, right, label)?.description = arrow.into();
    Ok(())
}

fn bind(nodes: &[Node], edge: &mut Edge) -> Result<()> {
    let (_, l, r) = FEET
        .iter()
        .find(|(a, _, _)| *a == edge.description)
        .ok_or_else(|| invalid("unknown relationship"))?;
    let counts = Multiplicity {
        from: (*l).into(),
        to: (*r).into(),
    };
    let link = resolve(nodes, &edge.from, &edge.to, &counts)?;
    let reverse = link.source.id != edge.from;
    if reverse {
        std::mem::swap(&mut edge.from, &mut edge.to);
    }
    edge.description = description(&counts, reverse);
    edge.relation = Relation::ForeignKey;
    edge.on_delete = Some(DeleteAction::NoAction);
    edge.from_field = Some(link.field.name.clone());
    edge.to_field = Some(link.key.name.clone());
    Ok(())
}

fn visible_fields(id: &str, fields: &[Column], edges: &[Edge]) -> Result<Vec<String>> {
    if fields.len() <= 8 {
        return Ok(Vec::new());
    }
    let endpoint = |c: &Column| {
        edges.iter().any(|e| {
            (e.from == id && e.from_field.as_ref() == Some(&c.name))
                || (e.to == id && e.to_field.as_ref() == Some(&c.name))
        })
    };
    let required = fields.iter().filter(|c| endpoint(c)).count();
    fixed("visible key columns", required, 8)?;
    let mut spare = 8 - required;
    Ok(fields
        .iter()
        .filter(|c| {
            if endpoint(c) {
                true
            } else if spare > 0 {
                spare -= 1;
                true
            } else {
                false
            }
        })
        .map(|c| c.name.clone())
        .collect())
}

pub(super) fn read<'a>(
    input: &mut Input<'_>,
    lines: &mut impl Iterator<Item = Result<Token<'a>>>,
) -> Result<()> {
    let mut total = 0;
    while let Some(row) = lines.next() {
        let row = row?;
        if row.text.contains("--") {
            relation(input, row, total)
        } else {
            table(input, row, lines, &mut total)
        }
        .map_err(|e| located(e, row.start))?;
    }
    for edge in &mut input.view.edges {
        let start = input
            .origins
            .iter()
            .find(|o| o.kind == "edge" && o.id == edge.id)
            .map_or(0, |o| o.start);
        bind(&input.view.nodes, edge).map_err(|e| located(e, start))?;
    }
    for node in &mut input.view.nodes {
        if let NodeData::Table {
            columns, visible, ..
        } = &mut node.data
        {
            *visible = visible_fields(&node.id, columns, &input.view.edges)?;
        }
    }
    Ok(())
}

fn write_column(out: &mut Output, notation: Notation, c: &Column) -> Result<()> {
    name(&c.name)?;
    name(&c.sql_type)?;
    let mut keys = Vec::new();
    for key in &c.constraints {
        keys.push(match key {
            Constraint::Pk => "PK",
            Constraint::Fk => "FK",
            Constraint::Uq => "UK",
            Constraint::Nn => {
                return Err(unsupported(
                    "retain non-null constraints in the native schema",
                ));
            }
        });
    }
    match notation {
        Notation::Mermaid => {
            out.line(&[
                "  ",
                &c.sql_type,
                " ",
                &c.name,
                if keys.is_empty() { "" } else { " " },
                &keys.join(", "),
            ])?;
        }
        Notation::PlantUml => {
            let pk = if keys.contains(&"PK") { "* " } else { "" };
            let fk = if keys.contains(&"FK") { " <<FK>>" } else { "" };
            let uk = if keys.contains(&"UK") { " <<UK>>" } else { "" };
            out.line(&["  ", pk, &c.name, " : ", &c.sql_type, fk, uk])?;
        }
    }
    Ok(())
}

fn write_link(out: &mut Output, view: &View, edge: &Edge) -> Result<()> {
    if edge.relation != Relation::ForeignKey || edge.on_delete != Some(DeleteAction::NoAction) {
        return Err(unsupported(
            "keep delete actions other than NO ACTION in the native schema",
        ));
    }
    literal(&edge.label, 14)?;
    for (arrow, l, r) in FEET {
        let counts = Multiplicity {
            from: l.into(),
            to: r.into(),
        };
        for reverse in [false, true] {
            if description(&counts, reverse) != edge.description {
                continue;
            }
            let (a, b) = if reverse {
                (&edge.to, &edge.from)
            } else {
                (&edge.from, &edge.to)
            };
            let link = resolve(&view.nodes, a, b, &counts)?;
            if link.source.id != edge.from
                || edge.from_field.as_ref() != Some(&link.field.name)
                || edge.to_field.as_ref() != Some(&link.key.name)
            {
                return Err(unsupported(
                    "these column endpoints cannot be recovered from entity text",
                ));
            }
            let start = out.line(&[a, " ", arrow, " ", b, " : ", &edge.label])?;
            out.mark("edge", &edge.id, start, out.position() - 1);
            return Ok(());
        }
    }
    Err(unsupported(
        "keep native relationships without exchange cardinalities in the native schema or use --projection topology",
    ))
}

pub(super) fn write(
    notation: Notation,
    view: &View,
    limits: &Limits,
    out: &mut Output,
) -> Result<()> {
    let mermaid = notation == Notation::Mermaid;
    out.line(&[if mermaid { "erDiagram" } else { "@startuml" }])?;
    let mut total = 0;
    for node in &view.nodes {
        let NodeData::Table {
            schema,
            columns,
            visible,
            indexes,
        } = &node.data
        else {
            return Err(unsupported("expected an entity"));
        };
        fixed("columns per entity", columns.len(), 16)?;
        total += columns.len();
        budget(view.nodes.len(), view.edges.len(), total, limits)?;
        if schema != "public"
            || !indexes.is_empty()
            || *visible != visible_fields(&node.id, columns, &view.edges)?
        {
            return Err(unsupported(
                "keep custom schemas, indexes and column selections in the native format",
            ));
        }
        entity_id(&node.id)?;
        literal(&node.label, 80)?;
        let start = if !mermaid {
            out.line(&["entity \"", &node.label, "\" as ", &node.id, " {"])?
        } else if node.label == node.id {
            out.line(&[&node.id, " {"])?
        } else {
            out.line(&[&node.id, "[\"", &node.label, "\"] {"])?
        };
        for c in columns {
            write_column(out, notation, c)?;
        }
        out.line(&["}"])?;
        out.mark("node", &node.id, start, out.position() - 1);
    }
    for edge in &view.edges {
        write_link(out, view, edge)?;
    }
    Ok(())
}
