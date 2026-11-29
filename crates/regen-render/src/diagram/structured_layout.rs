// SPDX-License-Identifier: Apache-2.0
//! Structured snapshots. All semantics below validate authored presentation, not a live system.
use super::canvas::*;
use super::model::*;
use regen_core::{Cancellation, Result, contracts::Limits};
use std::collections::BTreeSet;

pub(super) fn supports(layout: &Layout) -> bool {
    matches!(
        layout,
        Layout::Kanban { .. }
            | Layout::Deployment { .. }
            | Layout::UmlClass {}
            | Layout::DatabaseSchema {}
    )
}

fn require(condition: bool, message: impl Into<String>) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(invalid(message))
    }
}

fn named(value: &str, what: &str) -> Result<()> {
    if value.trim().is_empty() {
        Err(invalid(format!("{what} must be nonempty")))
    } else {
        Ok(())
    }
}

fn unique<'a>(values: impl Iterator<Item = &'a str>, what: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for value in values {
        named(value, what)?;
        if !seen.insert(value) {
            return Err(invalid(format!("duplicate {what}: {value}")));
        }
    }
    Ok(())
}

fn ordinary_edge(edge: &Edge, fields: bool, multiplicities: bool, actions: bool) -> Result<()> {
    require(
        edge.before.is_none() && edge.after.is_none(),
        "before/after relationship metadata is only supported by architecture_delta",
    )?;
    require(
        fields || (edge.from_field.is_none() && edge.to_field.is_none()),
        "column endpoints are only supported by database_schema",
    )?;
    require(
        multiplicities || edge.multiplicity.is_none(),
        "multiplicity is unsupported for this relationship kind",
    )?;
    require(
        actions || edge.on_delete.is_none(),
        "referential actions are only supported by database_schema",
    )
}

pub(super) fn validate(view: &View) -> Result<()> {
    require(supports(&view.layout), "unsupported structured layout")?;
    require(
        !view.nodes.is_empty() && view.nodes.len() <= 9,
        "structured views require 1–9 nodes; split into child views",
    )?;
    unique(view.nodes.iter().map(|node| node.id.as_str()), "node id")?;
    unique(
        view.edges.iter().map(|edge| edge.id.as_str()),
        "relationship id",
    )?;
    for node in &view.nodes {
        named(&node.label, "node label")?;
        require(
            node.stage.is_none(),
            "stage metadata is unsupported by structured layouts",
        )?;
    }
    for edge in &view.edges {
        require(
            view.nodes.iter().any(|node| node.id == edge.from)
                && view.nodes.iter().any(|node| node.id == edge.to),
            "relationship endpoints must name nodes in this view",
        )?;
    }
    match &view.layout {
        Layout::Kanban { columns } => validate_board(view, columns),
        Layout::Deployment { zones } => validate_deployment(view, zones),
        Layout::UmlClass {} => validate_classes(view),
        Layout::DatabaseSchema {} => validate_tables(view),
        _ => unreachable!(),
    }
}

fn validate_board(view: &View, columns: &[BoardColumn]) -> Result<()> {
    require(
        view.edges.is_empty(),
        "kanban is a state snapshot and cannot contain connectors",
    )?;
    require(
        !columns.is_empty() && columns.len() <= 5,
        "kanban requires 1–5 columns; split into child views",
    )?;
    unique(
        columns.iter().map(|column| column.id.as_str()),
        "board column id",
    )?;
    unique(
        columns.iter().map(|column| column.label.as_str()),
        "board column label",
    )?;
    let mut focal = 0;
    for column in columns {
        let count = view
            .nodes
            .iter()
            .filter(|node| node.group.as_deref() == Some(column.id.as_str()))
            .count();
        require(
            count <= 4,
            "kanban supports at most four cards per column; split into child views",
        )?;
        match column.state {
            ColumnState::Active => {
                require(
                    column.limit.is_some_and(|limit| limit > 0),
                    "every active kanban column requires a positive WIP limit",
                )?;
                if count as u64 > u64::from(column.limit.unwrap_or(0)) {
                    focal += 1;
                }
            }
            _ => require(
                column.limit.is_none(),
                "queue and terminal columns show counts, not WIP limits",
            )?,
        }
    }
    let mut tickets = BTreeSet::new();
    for node in &view.nodes {
        let NodeData::Card {
            ticket,
            owner,
            state,
        } = &node.data
        else {
            return Err(invalid("kanban requires card nodes"));
        };
        named(ticket, "card ticket")?;
        named(owner, "card owner")?;
        require(
            tickets.insert(ticket),
            "kanban ticket identities must be unique",
        )?;
        let column = columns
            .iter()
            .find(|column| node.group.as_deref() == Some(column.id.as_str()))
            .ok_or_else(|| invalid("every card must name an authored board column in group"))?;
        require(
            (column.state == ColumnState::Terminal) == (*state == CardState::Done),
            "done cards belong only in terminal columns, and terminal columns contain only done cards",
        )?;
        if node.focal || *state == CardState::Blocked {
            focal += 1;
        }
    }
    require(
        focal <= 2,
        "blocked cards, explicit focal cards and WIP breaches exceed two focal elements; split the snapshot",
    )
}

fn validate_deployment(view: &View, zones: &[Group]) -> Result<()> {
    require(
        !zones.is_empty() && zones.len() <= 3,
        "deployment requires 1–3 environment/network zones",
    )?;
    require(
        view.nodes.len() <= 6 && view.edges.len() <= 8,
        "deployment supports six hosts and eight network paths; split by environment",
    )?;
    unique(zones.iter().map(|zone| zone.id.as_str()), "zone id")?;
    for zone in zones {
        named(&zone.label, "zone label")?;
        require(
            view.nodes
                .iter()
                .any(|node| node.group.as_deref() == Some(zone.id.as_str())),
            "deployment zones must contain a host",
        )?;
    }
    let mut artifacts = 0;
    for node in &view.nodes {
        let NodeData::Host {
            replicas,
            artifacts: deployed,
            ..
        } = &node.data
        else {
            return Err(invalid("deployment requires host nodes"));
        };
        require(
            zones
                .iter()
                .any(|zone| node.group.as_deref() == Some(zone.id.as_str())),
            "every deployment host must name an authored zone in group",
        )?;
        require(*replicas > 0, "deployment replicas must be positive")?;
        require(
            !deployed.is_empty(),
            "every deployment host must name its versioned artifacts",
        )?;
        unique(
            deployed.iter().map(|artifact| artifact.name.as_str()),
            "artifact name on host",
        )?;
        for artifact in deployed {
            named(&artifact.version, "deployed artifact version")?;
        }
        artifacts += deployed.len();
    }
    require(
        artifacts <= 9,
        "deployment supports at most nine versioned artifacts; split by environment",
    )?;
    require(
        view.nodes.iter().filter(|node| node.focal).count() <= 2,
        "deployment supports at most two focal hosts",
    )?;
    for edge in &view.edges {
        ordinary_edge(edge, false, false, false)?;
        require(
            matches!(edge.relation, Relation::Flow | Relation::Dependency),
            "deployment network paths support flow or dependency relations only",
        )?;
        // The model has no protocol/port fields. Require the authored path label to carry both.
        let (protocol, port) = edge.label.rsplit_once(':').ok_or_else(|| {
            invalid("deployment path labels must be PROTOCOL:PORT (for example HTTPS:443)")
        })?;
        named(protocol, "network protocol")?;
        require(
            port.parse::<u16>().is_ok_and(|port| port > 0),
            "deployment network ports must be in 1–65535",
        )?;
    }
    Ok(())
}

fn validate_members(members: &[String], operation: bool) -> Result<()> {
    unique(members.iter().map(String::as_str), "UML member")?;
    for member in members {
        let text = member.trim();
        require(
            text.starts_with(['+', '-', '#', '~']),
            "UML members require an explicit visibility marker (+, -, # or ~)",
        )?;
        if operation {
            let open = text.find('(');
            let close = text.rfind(')');
            require(
                matches!((open, close), (Some(a), Some(b)) if a > 1 && b > a),
                "UML operations require a named parameter list",
            )?;
        } else {
            let (name, kind) = text
                .split_once(':')
                .ok_or_else(|| invalid("UML attributes require name: Type"))?;
            require(
                name.trim().len() > 1 && !kind.trim().is_empty(),
                "UML attributes require a name and type",
            )?;
        }
    }
    Ok(())
}

fn multiplicity(value: &str) -> bool {
    if value == "*" {
        return true;
    }
    if let Ok(count) = value.parse::<u32>() {
        return count.to_string() == value;
    }
    let Some((lower, upper)) = value.split_once("..") else {
        return false;
    };
    let Ok(lower) = lower.parse::<u32>() else {
        return false;
    };
    upper == "*" || upper.parse::<u32>().is_ok_and(|upper| upper >= lower)
}

fn validate_classes(view: &View) -> Result<()> {
    require(
        view.nodes.len() <= 7 && view.edges.len() <= 8,
        "UML supports seven classes and eight relationships; split by package",
    )?;
    require(
        view.nodes.iter().filter(|node| node.focal).count() <= 2,
        "UML supports at most two focal classes",
    )?;
    for node in &view.nodes {
        require(
            node.group.is_none(),
            "UML package/group metadata is unsupported; use separate child views",
        )?;
        let NodeData::Class {
            attributes,
            operations,
            ..
        } = &node.data
        else {
            return Err(invalid("uml_class requires class nodes"));
        };
        validate_members(attributes, false)?;
        validate_members(operations, true)?;
    }
    for edge in &view.edges {
        let counted = matches!(
            edge.relation,
            Relation::Association | Relation::Composition | Relation::Aggregation
        );
        ordinary_edge(edge, false, counted, false)?;
        require(
            matches!(
                edge.relation,
                Relation::Association
                    | Relation::Inheritance
                    | Relation::Realization
                    | Relation::Composition
                    | Relation::Aggregation
                    | Relation::Dependency
            ),
            "unsupported UML relationship kind",
        )?;
        require(
            !edge.optional,
            "UML optional metadata is unsupported; express cardinality through multiplicity",
        )?;
        if counted {
            let value = edge.multiplicity.as_ref().ok_or_else(|| {
                invalid(
                    "UML association/ownership relationships require multiplicities at both ends",
                )
            })?;
            require(
                multiplicity(&value.from) && multiplicity(&value.to),
                "invalid UML multiplicity; use n, *, n..m or n..*",
            )?;
        }
        if matches!(edge.relation, Relation::Inheritance | Relation::Realization) {
            require(
                edge.from != edge.to,
                "a UML type cannot inherit or realize itself",
            )?;
            let target = view
                .nodes
                .iter()
                .find(|node| node.id == edge.to)
                .ok_or_else(|| invalid("missing UML target"))?;
            let NodeData::Class { interface, .. } = &target.data else {
                unreachable!()
            };
            require(
                edge.relation != Relation::Realization || *interface,
                "UML realization must target an interface",
            )?;
            let source = view
                .nodes
                .iter()
                .find(|node| node.id == edge.from)
                .ok_or_else(|| invalid("missing UML source"))?;
            let NodeData::Class {
                interface: source_interface,
                ..
            } = &source.data
            else {
                unreachable!()
            };
            require(
                edge.relation != Relation::Inheritance || source_interface == interface,
                "UML inheritance connects classes to classes or interfaces to interfaces; use realization for implements",
            )?;
            require(
                edge.relation != Relation::Realization || !source_interface,
                "UML realization must originate at a class",
            )?;
        }
    }
    // Inheritance and realization form a directed acyclic type hierarchy.
    for node in &view.nodes {
        let mut pending = vec![node.id.as_str()];
        let mut visited = BTreeSet::new();
        while let Some(current) = pending.pop() {
            if !visited.insert(current) {
                continue;
            }
            for edge in view.edges.iter().filter(|edge| {
                edge.from == current
                    && matches!(edge.relation, Relation::Inheritance | Relation::Realization)
            }) {
                require(
                    edge.to != node.id,
                    "UML inheritance/realization hierarchy contains a cycle",
                )?;
                pending.push(&edge.to);
            }
        }
    }
    Ok(())
}

fn shown_columns(node: &Node) -> impl Iterator<Item = &Column> {
    let (columns, visible): (&[Column], &[String]) = match &node.data {
        NodeData::Table {
            columns, visible, ..
        } => (columns, visible),
        _ => (&[], &[]),
    };
    let count = if visible.is_empty() {
        columns.len()
    } else {
        visible.len()
    };
    (0..count).filter_map(move |index| {
        if visible.is_empty() {
            columns.get(index)
        } else {
            columns.iter().find(|column| column.name == visible[index])
        }
    })
}

fn table_column<'a>(
    view: &'a View,
    node_id: &str,
    field: &Option<String>,
) -> Result<(&'a Node, &'a Column)> {
    let node = view
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .ok_or_else(|| invalid("missing FK table"))?;
    let NodeData::Table { columns, .. } = &node.data else {
        return Err(invalid("FK endpoint must be a table"));
    };
    let field = field
        .as_deref()
        .ok_or_else(|| invalid("every FK requires from_field and to_field column names"))?;
    let column = columns
        .iter()
        .find(|column| column.name == field)
        .ok_or_else(|| invalid("FK endpoint names an unknown column"))?;
    require(
        shown_columns(node).any(|shown| shown.name == field),
        "authored visible columns hide an FK endpoint; explicitly include every FK endpoint row",
    )?;
    Ok((node, column))
}

fn validate_tables(view: &View) -> Result<()> {
    require(
        view.nodes.len() <= 5 && view.edges.len() <= 6,
        "database_schema supports five tables and six FKs; split by subsystem",
    )?;
    let mut qualified = BTreeSet::new();
    for node in &view.nodes {
        require(
            node.group.is_none(),
            "database groups are derived from typed schema names, not group metadata",
        )?;
        require(
            !node.focal,
            "database focal treatment is derived from one authored CASCADE FK, not arbitrary focal flags",
        )?;
        let NodeData::Table {
            schema,
            columns,
            visible,
            indexes,
        } = &node.data
        else {
            return Err(invalid("database_schema requires table nodes"));
        };
        named(schema, "table schema")?;
        require(
            qualified.insert((schema.as_str(), node.label.as_str())),
            "duplicate qualified table name",
        )?;
        require(!columns.is_empty(), "tables must contain columns")?;
        unique(
            columns.iter().map(|column| column.name.as_str()),
            "table column",
        )?;
        unique(visible.iter().map(String::as_str), "visible column")?;
        unique(indexes.iter().map(String::as_str), "index")?;
        require(
            visible
                .iter()
                .all(|name| columns.iter().any(|column| column.name == *name)),
            "visible selection contains an unknown column",
        )?;
        require(
            shown_columns(node).count() <= 8,
            "show at most eight table columns; author an explicit visible selection or split into child views",
        )?;
        for column in columns {
            named(&column.sql_type, "SQL type")?;
            for (index, constraint) in column.constraints.iter().enumerate() {
                require(
                    !column.constraints[..index].contains(constraint),
                    "duplicate column constraint",
                )?;
            }
            if column.constraints.contains(&Constraint::Fk) {
                require(
                    view.edges.iter().any(|edge| {
                        edge.from == node.id
                            && edge.from_field.as_deref() == Some(column.name.as_str())
                    }),
                    "every FK-marked column requires an explicit column-level FK relationship",
                )?;
            }
        }
    }
    let cascades = view
        .edges
        .iter()
        .filter(|edge| edge.on_delete == Some(DeleteAction::Cascade))
        .count();
    require(
        cascades <= 1,
        "more than one destructive FK exceeds the two-element focal budget; split into child views",
    )?;
    let mut identities = BTreeSet::new();
    for edge in &view.edges {
        ordinary_edge(edge, true, false, true)?;
        require(
            edge.relation == Relation::ForeignKey,
            "database_schema accepts only foreign_key relationships",
        )?;
        require(
            !edge.optional,
            "database optional metadata is unsupported; nullable columns are represented by their constraints",
        )?;
        let (_, source) = table_column(view, &edge.from, &edge.from_field)?;
        let (target_node, target) = table_column(view, &edge.to, &edge.to_field)?;
        require(
            source.constraints.contains(&Constraint::Fk),
            "FK source column must carry the FK constraint",
        )?;
        let NodeData::Table { columns, .. } = &target_node.data else {
            unreachable!()
        };
        let single_pk = target.constraints.contains(&Constraint::Pk)
            && columns
                .iter()
                .filter(|column| column.constraints.contains(&Constraint::Pk))
                .count()
                == 1;
        require(
            single_pk || target.constraints.contains(&Constraint::Uq),
            "FK target must be individually PK or UQ; composite-key FKs are not represented by this model",
        )?;
        let action = edge
            .on_delete
            .ok_or_else(|| invalid("every FK requires an explicit authored on_delete action"))?;
        if action == DeleteAction::SetNull {
            require(
                !source.constraints.contains(&Constraint::Nn)
                    && !source.constraints.contains(&Constraint::Pk),
                "ON DELETE SET NULL contradicts a non-null/primary-key source column",
            )?;
        }
        require(
            identities.insert((&edge.from, &edge.from_field, &edge.to, &edge.to_field)),
            "duplicate column-level FK relationship",
        )?;
    }
    // Compute real row/side fans during validation, so impossible endpoint budgets refuse before drawing.
    let bounds = table_plan(view);
    let _ = foreign_key_routes(view, &bounds)?;
    Ok(())
}

fn grid(value: f64) -> f64 {
    (value / 4.0).ceil() * 4.0
}
fn text_width(text: &str, technical: bool) -> f64 {
    // Upper-bound advance at the 12px name / 14px group / 9px mono ramp.
    // Counting Unicode scalars overestimates combining sequences rather than cropping them.
    text.chars()
        .map(|character| {
            if technical && character.is_ascii() {
                7.0
            } else {
                14.0
            }
        })
        .sum()
}
fn canvas_size(view: &View, required_width: f64, required_height: f64) -> Result<(u32, u32)> {
    let (width, height) = view.size.dimensions();
    require(
        required_width <= 4096.0 && required_height <= 4096.0,
        "structured layout exceeds the bounded 4096px canvas; shorten visible labels or split into child views",
    )?;
    if view.size == Size::Fit {
        Ok((
            width.max(grid(required_width) as u32),
            height.max(grid(required_height) as u32),
        ))
    } else {
        require(
            required_width <= f64::from(width) && required_height <= f64::from(height),
            "structured content does not fit the requested size without cropping; use fit or split into child views",
        )?;
        Ok((width, height))
    }
}
fn divider(canvas: &mut Canvas<'_>, rect: Rect, y: f64) -> Result<()> {
    canvas.rect(
        Rect {
            x: rect.x,
            y,
            width: rect.width,
            height: 0.0,
        },
        "rgd-rule",
        0.0,
    )
}
fn surface(node: &Node) -> &'static str {
    if node.focal { "rgd-focal" } else { "rgd-box" }
}

pub(super) fn draw(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: super::canvas::DrawMode<'_>,
) -> Result<Drawing> {
    validate(view)?;
    match &view.layout {
        Layout::Kanban { columns } => draw_board(view, columns, prefix, limits, cancel, mode),
        Layout::Deployment { zones } => draw_deployment(view, zones, prefix, limits, cancel, mode),
        Layout::UmlClass {} => draw_classes(view, prefix, limits, cancel, mode),
        Layout::DatabaseSchema {} => draw_tables(view, prefix, limits, cancel, mode),
        _ => Err(invalid("unsupported structured layout")),
    }
}

fn draw_board(
    view: &View,
    columns: &[BoardColumn],
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: super::canvas::DrawMode<'_>,
) -> Result<Drawing> {
    let mut column_width: f64 = 256.0;
    for column in columns {
        column_width = column_width.max(text_width(&column.label, false) + 184.0);
    }
    for node in &view.nodes {
        let NodeData::Card { ticket, owner, .. } = &node.data else {
            unreachable!()
        };
        column_width = column_width
            .max(text_width(&node.label, false) + 64.0)
            .max(text_width(ticket, true) + text_width(owner, true) + 96.0)
            .max(text_width(&node.technical, true) + 64.0);
    }
    column_width = grid(column_width);
    let largest = columns
        .iter()
        .map(|column| {
            view.nodes
                .iter()
                .filter(|node| node.group.as_deref() == Some(column.id.as_str()))
                .count()
        })
        .max()
        .unwrap_or(0);
    let column_height = 80.0 + largest as f64 * 140.0;
    let (width, height) = canvas_size(
        view,
        64.0 + columns.len() as f64 * column_width + columns.len().saturating_sub(1) as f64 * 32.0,
        80.0 + column_height + 112.0,
    )?;
    let mut canvas = Canvas::new_draw(view, prefix, width, height, limits, cancel, mode)?;
    for (index, column) in columns.iter().enumerate() {
        let rect = Rect {
            x: 32.0 + index as f64 * (column_width + 32.0),
            y: 80.0,
            width: column_width,
            height: column_height,
        };
        canvas.rect(rect, "rgd-surface", 0.0)?;
        let count = view
            .nodes
            .iter()
            .filter(|node| node.group.as_deref() == Some(column.id.as_str()))
            .count();
        let breached = column
            .limit
            .is_some_and(|limit| count as u64 > u64::from(limit));
        canvas.text(rect.x + 16.0, rect.y + 28.0, &column.label, "name", "start")?;
        let chip = Rect {
            x: rect.right() - 144.0,
            y: rect.y + 12.0,
            width: 128.0,
            height: 28.0,
        };
        canvas.rect(chip, if breached { "rgd-focal" } else { "rgd-box" }, 2.0)?;
        let count_text = match column.limit {
            Some(limit) => format!("{count}/{limit}"),
            None => count.to_string(),
        };
        canvas.text(chip.cx(), chip.y + 18.0, &count_text, "technical", "middle")?;
        canvas.text(
            rect.x + 16.0,
            rect.y + 52.0,
            match column.state {
                ColumnState::Queue => "QUEUE",
                ColumnState::Active => "ACTIVE, WIP",
                ColumnState::Terminal => "TERMINAL",
            },
            "label",
            "start",
        )?;
        divider(&mut canvas, rect, rect.y + 64.0)?;
        for (row, node) in view
            .nodes
            .iter()
            .filter(|node| node.group.as_deref() == Some(column.id.as_str()))
            .enumerate()
        {
            let NodeData::Card {
                ticket,
                owner,
                state,
            } = &node.data
            else {
                unreachable!()
            };
            let bounds = Rect {
                x: rect.x + 16.0,
                y: rect.y + 80.0 + row as f64 * 140.0,
                width: column_width - 32.0,
                height: 128.0,
            };
            canvas.node_open(node, "")?;
            let class = match state {
                CardState::Blocked => "rgd-focal rgd-boundary",
                CardState::Waiting if node.focal => "rgd-focal rgd-optional",
                CardState::Waiting => "rgd-optional",
                CardState::Done if node.focal => "rgd-focal",
                CardState::Done => "rgd-muted",
                CardState::Normal => surface(node),
            };
            canvas.bounds(bounds, class, 6.0)?;
            canvas.text(
                bounds.x + 16.0,
                bounds.y + 28.0,
                &node.label,
                "name",
                "start",
            )?;
            canvas.text(
                bounds.x + 16.0,
                bounds.y + 52.0,
                &format!("{ticket}, {owner}"),
                "technical",
                "start",
            )?;
            canvas.text(
                bounds.x + 16.0,
                bounds.y + 76.0,
                match state {
                    CardState::Normal => "NORMAL",
                    CardState::Blocked => "BLOCKED",
                    CardState::Waiting => "WAITING / EXTERNAL",
                    CardState::Done => "DONE",
                },
                "label",
                "start",
            )?;
            if !node.technical.is_empty() {
                canvas.text(
                    bounds.x + 16.0,
                    bounds.y + 104.0,
                    &node.technical,
                    "technical",
                    "start",
                )?;
            }
            canvas.node_close()?;
            canvas.record_node(&node.id, bounds, Some("card"))?;
        }
    }
    canvas.legend(&[
        ("Snapshot only: no transitions", "muted"),
        ("Blocked / WIP breach", "accent"),
        ("Waiting / external", "dashed"),
    ])?;
    canvas.finish()
}

fn host_tag(kind: HostType) -> &'static str {
    match kind {
        HostType::Host => "HOST",
        HostType::Vm => "VM",
        HostType::Pod => "POD",
        HostType::Managed => "MANAGED",
        HostType::Edge => "EDGE",
    }
}
fn host_size(node: &Node) -> (f64, f64) {
    let NodeData::Host { artifacts, .. } = &node.data else {
        unreachable!()
    };
    let mut width = 288.0_f64
        .max(text_width(&node.label, false) + 32.0)
        .max(text_width(&node.technical, true) + 32.0);
    for artifact in artifacts {
        width = width
            .max(text_width(&artifact.name, false) + text_width(&artifact.version, true) + 64.0);
    }
    (
        grid(width),
        112.0 + artifacts.len() as f64 * 48.0 + if node.technical.is_empty() { 0.0 } else { 24.0 },
    )
}
fn draw_deployment(
    view: &View,
    zones: &[Group],
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: super::canvas::DrawMode<'_>,
) -> Result<Drawing> {
    let mut zone_bounds = Vec::with_capacity(zones.len());
    let mut placements = Vec::with_capacity(view.nodes.len());
    let mut x = 32.0;
    let mut bottom: f64 = 80.0;
    for zone in zones {
        let nodes: Vec<_> = view
            .nodes
            .iter()
            .filter(|node| node.group.as_deref() == Some(zone.id.as_str()))
            .collect();
        let width = grid(
            nodes
                .iter()
                .map(|node| host_size(node).0 + 32.0)
                .fold(text_width(&zone.label, false) + 48.0, f64::max),
        );
        let mut y = 144.0;
        for node in nodes {
            let (node_width, height) = host_size(node);
            placements.push(Placed {
                id: &node.id,
                bounds: Rect {
                    x: x + 16.0,
                    y,
                    width: node_width,
                    height,
                },
                shape: Shape::Box,
            });
            y += height + 48.0;
        }
        let rect = Rect {
            x,
            y: 80.0,
            width,
            height: y - 80.0 - 32.0,
        };
        bottom = bottom.max(rect.bottom());
        zone_bounds.push(rect);
        x += width + 96.0;
    }
    let (width, height) = canvas_size(view, x - 96.0 + 32.0, bottom + 112.0)?;
    let mut canvas = Canvas::new_draw(view, prefix, width, height, limits, cancel, mode)?;
    for (zone, bounds) in zones.iter().zip(zone_bounds) {
        canvas.zone(&zone.id, &zone.label, bounds, true)?;
    }
    let routes: Vec<_> = view
        .edges
        .iter()
        .map(|edge| {
            let mut route = Route::flow(edge);
            let from = view
                .nodes
                .iter()
                .find(|node| node.id == edge.from)
                .expect("validated host");
            let to = view
                .nodes
                .iter()
                .find(|node| node.id == edge.to)
                .expect("validated host");
            route.tone = if from.group == to.group {
                LineTone::Muted
            } else {
                LineTone::Link
            };
            route.dashed = edge.optional || edge.relation == Relation::Dependency;
            route
        })
        .collect();
    canvas.connect(&placements, &routes)?;
    for node in &view.nodes {
        let bounds = placements
            .iter()
            .find(|placed| placed.id == node.id)
            .expect("placed host")
            .bounds;
        let NodeData::Host {
            host_type,
            replicas,
            artifacts,
        } = &node.data
        else {
            unreachable!()
        };
        canvas.node_open(node, "")?;
        canvas.bounds(bounds, surface(node), 6.0)?;
        canvas.rect(
            Rect {
                x: bounds.x + 16.0,
                y: bounds.y + 12.0,
                width: 80.0,
                height: 24.0,
            },
            "rgd-surface",
            2.0,
        )?;
        canvas.text(
            bounds.x + 24.0,
            bounds.y + 28.0,
            host_tag(*host_type),
            "label",
            "start",
        )?;
        canvas.rect(
            Rect {
                x: bounds.right() - 128.0,
                y: bounds.y + 12.0,
                width: 112.0,
                height: 24.0,
            },
            "rgd-surface",
            2.0,
        )?;
        canvas.text(
            bounds.right() - 24.0,
            bounds.y + 28.0,
            &format!("×{replicas}"),
            "technical",
            "end",
        )?;
        canvas.text(
            bounds.x + 16.0,
            bounds.y + 60.0,
            &node.label,
            "name",
            "start",
        )?;
        let mut y = bounds.y + 80.0;
        if !node.technical.is_empty() {
            canvas.text(
                bounds.x + 16.0,
                y + 8.0,
                &node.technical,
                "technical",
                "start",
            )?;
            y += 24.0;
        }
        for artifact in artifacts {
            let chip = Rect {
                x: bounds.x + 16.0,
                y,
                width: bounds.width - 32.0,
                height: 40.0,
            };
            canvas.rect(chip, "rgd-muted", 4.0)?;
            canvas.text(
                chip.x + 12.0,
                chip.y + 24.0,
                &artifact.name,
                "name",
                "start",
            )?;
            canvas.text(
                chip.right() - 12.0,
                chip.y + 24.0,
                &artifact.version,
                "technical",
                "end",
            )?;
            y += 48.0;
        }
        canvas.node_close()?;
        canvas.record_node(&node.id, bounds, Some(host_tag(*host_type)))?;
    }
    canvas.legend(&[
        ("Environment / network boundary", "dashed"),
        ("Cross-zone protocol:port", "link"),
        ("Authored replica / version snapshot", "muted"),
    ])?;
    canvas.finish()
}

fn class_size(node: &Node) -> (f64, f64) {
    let NodeData::Class {
        interface,
        attributes,
        operations,
        ..
    } = &node.data
    else {
        unreachable!()
    };
    let mut width = 224.0_f64
        .max(text_width(&node.label, false) + 32.0)
        .max(text_width(&node.technical, true) + 32.0);
    let mut height = 48.0
        + if *interface { 24.0 } else { 0.0 }
        + if node.technical.is_empty() { 0.0 } else { 24.0 };
    for members in [attributes, operations] {
        if !members.is_empty() {
            height += 16.0
                + members.len().min(5) as f64 * 24.0
                + if members.len() > 5 { 24.0 } else { 0.0 };
            for member in members.iter().take(5) {
                width = width.max(text_width(member, true) + 32.0);
            }
            if members.len() > 5 {
                width = width.max(
                    text_width(&format!("+ {} more in details", members.len() - 5), true) + 32.0,
                );
            }
        }
    }
    (grid(width), grid(height))
}
// Content-sized shelves, rather than equal-height class boxes. The router owns all connectors.
fn shelves<'a>(
    view: &'a View,
    sizes: &[(f64, f64)],
    columns: usize,
) -> (Vec<Placed<'a>>, f64, f64) {
    let mut placements = Vec::with_capacity(view.nodes.len());
    let mut y = 80.0;
    let mut right = 32.0_f64;
    for (row, chunk) in view.nodes.chunks(columns).enumerate() {
        let mut x = 32.0;
        let mut row_height = 0.0_f64;
        for (column, node) in chunk.iter().enumerate() {
            let (width, height) = sizes[row * columns + column];
            placements.push(Placed {
                id: &node.id,
                bounds: Rect {
                    x,
                    y,
                    width,
                    height,
                },
                shape: Shape::Box,
            });
            x += width + 128.0;
            row_height = row_height.max(height);
        }
        right = right.max(x - 128.0);
        y += row_height + 128.0;
    }
    (placements, right + 32.0, y)
}
fn uml_routes(view: &View) -> Vec<Route<'_>> {
    view.edges
        .iter()
        .map(|edge| {
            let mut route = Route::flow(edge);
            route.tone = LineTone::Muted;
            route.start_marker = Marker::None;
            route.end_marker = match edge.relation {
                Relation::Inheritance | Relation::Realization => Marker::Triangle,
                Relation::Composition => Marker::FilledDiamond,
                Relation::Aggregation => Marker::Diamond,
                _ => Marker::Open,
            };
            route.dashed = matches!(edge.relation, Relation::Realization | Relation::Dependency);
            if let Some(value) = &edge.multiplicity {
                route.from_note = Some(&value.from);
                route.to_note = Some(&value.to);
            }
            route
        })
        .collect()
}
fn draw_classes(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: super::canvas::DrawMode<'_>,
) -> Result<Drawing> {
    let sizes: Vec<_> = view.nodes.iter().map(class_size).collect();
    let columns = if view.nodes.len() <= 4 { 2 } else { 3 };
    let (placements, needed_width, needed_height) = shelves(view, &sizes, columns);
    let (width, height) = canvas_size(view, needed_width, needed_height)?;
    let mut canvas = Canvas::new_draw(view, prefix, width, height, limits, cancel, mode)?;
    canvas.connect(&placements, &uml_routes(view))?;
    for node in &view.nodes {
        let bounds = placements
            .iter()
            .find(|placed| placed.id == node.id)
            .expect("placed class")
            .bounds;
        let NodeData::Class {
            interface,
            is_abstract,
            attributes,
            operations,
        } = &node.data
        else {
            unreachable!()
        };
        canvas.node_open(node, "")?;
        canvas.bounds(bounds, surface(node), 6.0)?;
        let mut y = bounds.y;
        if *interface {
            canvas.text(bounds.cx(), y + 20.0, "«interface»", "label", "middle")?;
            y += 24.0;
        }
        if *is_abstract {
            canvas.raw("<g font-style=\"italic\">")?;
        }
        canvas.text(bounds.cx(), y + 28.0, &node.label, "name", "middle")?;
        if *is_abstract {
            canvas.raw("</g>")?;
        }
        y += 48.0;
        if !node.technical.is_empty() {
            canvas.text(
                bounds.x + 16.0,
                y + 8.0,
                &node.technical,
                "technical",
                "start",
            )?;
            y += 24.0;
        }
        for members in [attributes, operations] {
            if members.is_empty() {
                continue;
            }
            divider(&mut canvas, bounds, y)?;
            y += 24.0;
            for member in members.iter().take(5) {
                canvas.text(bounds.x + 16.0, y, member, "technical", "start")?;
                y += 24.0;
            }
            if members.len() > 5 {
                canvas.text(
                    bounds.x + 16.0,
                    y,
                    &format!("+ {} more in details", members.len() - 5),
                    "technical",
                    "start",
                )?;
                y += 24.0;
            }
            y -= 8.0;
        }
        canvas.node_close()?;
        canvas.record_node(
            &node.id,
            bounds,
            Some(if *interface {
                "interface"
            } else if *is_abstract {
                "abstract class"
            } else {
                "class"
            }),
        )?;
    }
    // All six forms are a grammar reference, including unused relationship forms.
    canvas.legend(&[
        ("Inheritance", "inheritance"),
        ("Realization", "realization"),
        ("Composition: owner", "composition"),
        ("Aggregation: owner", "aggregation"),
        ("Association", "association"),
        ("Dependency", "dependency"),
    ])?;
    canvas.finish()
}

fn constraint_label(constraint: Constraint) -> &'static str {
    match constraint {
        Constraint::Pk => "PK",
        Constraint::Fk => "FK",
        Constraint::Uq => "UQ",
        Constraint::Nn => "NN",
    }
}
fn table_size(node: &Node) -> (f64, f64) {
    let NodeData::Table {
        schema,
        columns,
        indexes,
        ..
    } = &node.data
    else {
        unreachable!()
    };
    let shown_count = shown_columns(node).count();
    let mut width = 304.0_f64
        .max(text_width(schema, false) + text_width(&node.label, false) + 64.0)
        .max(text_width(&node.technical, true) + 32.0);
    for column in shown_columns(node) {
        width = width.max(
            text_width(&column.name, false)
                + text_width(&column.sql_type, true)
                + column.constraints.len() as f64 * 28.0
                + 64.0,
        );
    }
    for index in indexes {
        width = width.max(text_width(index, true) + 32.0);
    }
    let header = 64.0 + if node.technical.is_empty() { 0.0 } else { 24.0 };
    let overflow = if shown_count < columns.len() {
        24.0
    } else {
        0.0
    };
    let index_height = if indexes.is_empty() {
        0.0
    } else {
        32.0 + indexes.len() as f64 * 24.0
    };
    (
        grid(width),
        header + shown_count as f64 * 24.0 + overflow + index_height + 8.0,
    )
}
fn table_plan(view: &View) -> Vec<Placed<'_>> {
    // Group by schema without altering authored table order within each schema.
    let mut schemas = Vec::new();
    for node in &view.nodes {
        if let NodeData::Table { schema, .. } = &node.data
            && !schemas.contains(&schema.as_str())
        {
            schemas.push(schema.as_str());
        }
    }
    let mut placements = Vec::with_capacity(view.nodes.len());
    let mut x = 48.0;
    for schema in schemas {
        let mut y = 128.0;
        let mut width = 0.0_f64;
        for node in &view.nodes {
            let NodeData::Table {
                schema: current, ..
            } = &node.data
            else {
                continue;
            };
            if current != schema {
                continue;
            }
            let (node_width, height) = table_size(node);
            placements.push(Placed {
                id: &node.id,
                bounds: Rect {
                    x,
                    y,
                    width: node_width,
                    height,
                },
                shape: Shape::Box,
            });
            width = width.max(node_width);
            y += height + 96.0;
        }
        x += width + 192.0;
    }
    placements
}
fn row_offset(node: &Node, field: &str) -> Result<f64> {
    let index = shown_columns(node)
        .position(|column| column.name == field)
        .ok_or_else(|| invalid("hidden FK endpoint row"))?;
    Ok(64.0 + if node.technical.is_empty() { 0.0 } else { 24.0 } + index as f64 * 24.0 + 12.0)
}
fn delete_label(action: DeleteAction) -> &'static str {
    match action {
        DeleteAction::Cascade => "ON DELETE CASCADE",
        DeleteAction::Restrict => "ON DELETE RESTRICT",
        DeleteAction::SetNull => "ON DELETE SET NULL",
        DeleteAction::NoAction => "ON DELETE NO ACTION",
        DeleteAction::SetDefault => "ON DELETE SET DEFAULT",
    }
}
fn foreign_key_routes<'a>(view: &'a View, placements: &[Placed<'_>]) -> Result<Vec<Route<'a>>> {
    // Reserve each side/row separately; at most two 16px-spaced anchors fit a 24px row.
    let mut endpoints: Vec<(&str, &str, Side)> = Vec::with_capacity(view.edges.len() * 2);
    for edge in &view.edges {
        let from = placements
            .iter()
            .find(|placed| placed.id == edge.from)
            .ok_or_else(|| invalid("missing source placement"))?
            .bounds;
        let to = placements
            .iter()
            .find(|placed| placed.id == edge.to)
            .ok_or_else(|| invalid("missing target placement"))?
            .bounds;
        let (source_side, target_side) = if edge.from == edge.to {
            (Side::Right, Side::Right)
        } else if from.cx() < to.cx() {
            (Side::Right, Side::Left)
        } else if from.cx() > to.cx() {
            (Side::Left, Side::Right)
        } else {
            (Side::Right, Side::Right)
        };
        endpoints.push((
            &edge.from,
            edge.from_field
                .as_deref()
                .ok_or_else(|| invalid("missing FK source field"))?,
            source_side,
        ));
        endpoints.push((
            &edge.to,
            edge.to_field
                .as_deref()
                .ok_or_else(|| invalid("missing FK target field"))?,
            target_side,
        ));
    }
    let mut routes = Vec::with_capacity(view.edges.len());
    for (index, edge) in view.edges.iter().enumerate() {
        let mut ports = [Port {
            side: Side::Left,
            offset: None,
        }; 2];
        for position in [index * 2, index * 2 + 1] {
            let endpoint = endpoints[position];
            let count = endpoints.iter().filter(|value| **value == endpoint).count();
            require(
                count <= 2,
                "more than two FK endpoints share a column row/side; split the view to preserve distinct row anchors",
            )?;
            let earlier = endpoints[..position]
                .iter()
                .filter(|value| **value == endpoint)
                .count();
            let node = view
                .nodes
                .iter()
                .find(|node| node.id == endpoint.0)
                .ok_or_else(|| invalid("missing FK endpoint node"))?;
            let offset = row_offset(node, endpoint.1)?
                + if count == 2 {
                    if earlier == 0 { -8.0 } else { 8.0 }
                } else {
                    0.0
                };
            ports[position % 2] = Port {
                side: endpoint.2,
                offset: Some(offset),
            };
        }
        let mut route = Route::flow(edge);
        route.label = delete_label(edge.on_delete.ok_or_else(|| invalid("missing FK action"))?);
        route.tone = if edge.on_delete == Some(DeleteAction::Cascade) {
            LineTone::Accent
        } else {
            LineTone::Muted
        };
        route.source = Some(ports[0]);
        route.target = Some(ports[1]);
        route.start_marker = Marker::None;
        route.end_marker = Marker::Open;
        routes.push(route);
    }
    Ok(routes)
}
fn draw_tables(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: super::canvas::DrawMode<'_>,
) -> Result<Drawing> {
    let placements = table_plan(view);
    let right = placements
        .iter()
        .map(|placed| placed.bounds.right())
        .fold(0.0, f64::max);
    let bottom = placements
        .iter()
        .map(|placed| placed.bounds.bottom())
        .fold(0.0, f64::max);
    let (width, height) = canvas_size(view, right + 64.0, bottom + 144.0)?;
    let mut canvas = Canvas::new_draw(view, prefix, width, height, limits, cancel, mode)?;
    let mut schemas = BTreeSet::new();
    for node in &view.nodes {
        let NodeData::Table { schema, .. } = &node.data else {
            unreachable!()
        };
        if !schemas.insert(schema.as_str()) {
            continue;
        }
        let members: Vec<_> = view.nodes.iter().filter(|node| matches!(&node.data, NodeData::Table { schema: current, .. } if current == schema)).collect();
        let bounds: Vec<_> = placements
            .iter()
            .filter(|placed| members.iter().any(|node| node.id == placed.id))
            .map(|placed| placed.bounds)
            .collect();
        let left = bounds
            .iter()
            .map(|bounds| bounds.x)
            .fold(f64::INFINITY, f64::min);
        let right = bounds
            .iter()
            .map(|bounds| bounds.right())
            .fold(0.0, f64::max);
        let bottom = bounds
            .iter()
            .map(|bounds| bounds.bottom())
            .fold(0.0, f64::max);
        canvas.zone(
            &format!("schema-{}", node.id),
            schema,
            Rect {
                x: left - 16.0,
                y: 80.0,
                width: right - left + 32.0,
                height: bottom - 80.0 + 16.0,
            },
            true,
        )?;
    }
    canvas.connect(&placements, &foreign_key_routes(view, &placements)?)?;
    let destructive = view
        .edges
        .iter()
        .find(|edge| edge.on_delete == Some(DeleteAction::Cascade))
        .map(|edge| edge.from.as_str());
    for node in &view.nodes {
        let NodeData::Table {
            schema,
            columns,
            indexes,
            ..
        } = &node.data
        else {
            unreachable!()
        };
        let bounds = placements
            .iter()
            .find(|placed| placed.id == node.id)
            .expect("placed table")
            .bounds;
        let shown_count = shown_columns(node).count();
        let header = 64.0 + if node.technical.is_empty() { 0.0 } else { 24.0 };
        canvas.node_open(node, "")?;
        canvas.bounds(bounds, "rgd-box", 6.0)?;
        canvas.rect(
            Rect {
                height: header,
                ..bounds
            },
            if destructive == Some(node.id.as_str()) {
                "rgd-focal"
            } else {
                "rgd-surface"
            },
            6.0,
        )?;
        canvas.text(bounds.x + 16.0, bounds.y + 20.0, "TABLE", "label", "start")?;
        canvas.text(
            bounds.x + 16.0,
            bounds.y + 44.0,
            &format!("{schema}.{}", node.label),
            "name",
            "start",
        )?;
        if !node.technical.is_empty() {
            canvas.text(
                bounds.x + 16.0,
                bounds.y + 72.0,
                &node.technical,
                "technical",
                "start",
            )?;
        }
        divider(&mut canvas, bounds, bounds.y + header)?;
        let mut y = bounds.y + header;
        for (row, column) in shown_columns(node).enumerate() {
            if row % 2 == 0 {
                canvas.rect(
                    Rect {
                        x: bounds.x + 4.0,
                        y,
                        width: bounds.width - 8.0,
                        height: 24.0,
                    },
                    "rgd-surface",
                    0.0,
                )?;
            }
            canvas.text(bounds.x + 16.0, y + 16.0, &column.name, "name", "start")?;
            let mut chip_x = bounds.x + 24.0 + grid(text_width(&column.name, false));
            for constraint in &column.constraints {
                canvas.rect(
                    Rect {
                        x: chip_x,
                        y: y + 4.0,
                        width: 24.0,
                        height: 16.0,
                    },
                    "rgd-muted",
                    2.0,
                )?;
                canvas.text(
                    chip_x + 12.0,
                    y + 15.0,
                    constraint_label(*constraint),
                    "label",
                    "middle",
                )?;
                chip_x += 28.0;
            }
            canvas.text(
                bounds.right() - 16.0,
                y + 16.0,
                &column.sql_type,
                "technical",
                "end",
            )?;
            y += 24.0;
        }
        if shown_count < columns.len() {
            canvas.text(
                bounds.x + 16.0,
                y + 16.0,
                &format!("+ {} more columns in details", columns.len() - shown_count),
                "technical",
                "start",
            )?;
            y += 24.0;
        }
        if !indexes.is_empty() {
            divider(&mut canvas, bounds, y)?;
            canvas.text(bounds.x + 16.0, y + 20.0, "INDEXES", "label", "start")?;
            y += 32.0;
            for index in indexes {
                canvas.text(bounds.x + 16.0, y + 12.0, index, "technical", "start")?;
                y += 24.0;
            }
        }
        canvas.node_close()?;
        canvas.record_node(&node.id, bounds, Some("table"))?;
    }
    let mut legend = vec![
        ("PK primary, FK foreign, UQ unique, NN not null", "muted"),
        ("Column-row endpoints, authored ON DELETE", "muted"),
    ];
    if destructive.is_some() {
        legend.push(("CASCADE: dependent header + FK", "accent"));
    }
    canvas.legend(&legend)?;
    canvas.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(kind: &str) -> Book {
        let source = match kind {
            "kanban" => include_str!("../../../../examples/diagrams/structured/kanban.json"),
            "deployment" => {
                include_str!("../../../../examples/diagrams/structured/deployment.json")
            }
            "uml" => include_str!("../../../../examples/diagrams/structured/uml-class.json"),
            "database" => {
                include_str!("../../../../examples/diagrams/structured/database-schema.json")
            }
            _ => unreachable!(),
        };
        serde_json::from_str(source).expect("authored example")
    }

    #[test]
    fn authored_structured_examples_validate() {
        for kind in ["kanban", "deployment", "uml", "database"] {
            validate(&example(kind).views[0]).expect(kind);
        }
    }

    #[test]
    fn board_refuses_missing_wip_and_terminal_state_mismatch() {
        let mut book = example("kanban");
        let view = &mut book.views[0];
        if let Layout::Kanban { columns } = &mut view.layout {
            columns[1].limit = None;
        }
        assert!(validate(view).is_err());
        let mut book = example("kanban");
        let view = &mut book.views[0];
        if let NodeData::Card { state, .. } = &mut view.nodes[5].data {
            *state = CardState::Normal;
        }
        assert!(validate(view).is_err());
    }

    #[test]
    fn board_counts_derived_focal_breaches() {
        let mut book = example("kanban");
        book.views[0].nodes[0].focal = true;
        assert!(validate(&book.views[0]).is_err());
    }

    #[test]
    fn deployment_requires_version_and_protocol_port() {
        let mut book = example("deployment");
        if let NodeData::Host { artifacts, .. } = &mut book.views[0].nodes[0].data {
            artifacts[0].version.clear();
        }
        assert!(validate(&book.views[0]).is_err());
        let mut book = example("deployment");
        book.views[0].edges[0].label = "HTTPS".into();
        assert!(validate(&book.views[0]).is_err());
    }

    #[test]
    fn uml_refuses_inheritance_cycles_and_missing_cardinality() {
        let mut book = example("uml");
        book.views[0].edges[5].from = "document".into();
        book.views[0].edges[5].to = "publication".into();
        book.views[0].edges[5].relation = Relation::Inheritance;
        assert!(validate(&book.views[0]).is_err());
        let mut book = example("uml");
        book.views[0].edges[2].multiplicity = None;
        assert!(validate(&book.views[0]).is_err());
    }

    #[test]
    fn foreign_keys_refuse_hidden_or_nonunique_endpoint_rows() {
        let mut book = example("database");
        if let NodeData::Table { visible, .. } = &mut book.views[0].nodes[1].data {
            visible.retain(|name| name != "id");
        }
        assert!(validate(&book.views[0]).is_err());
        let mut book = example("database");
        if let NodeData::Table { columns, .. } = &mut book.views[0].nodes[0].data {
            columns[0].constraints = vec![Constraint::Nn];
        }
        assert!(validate(&book.views[0]).is_err());
    }

    #[test]
    fn foreign_keys_refuse_null_action_on_nonnullable_column() {
        let mut book = example("database");
        book.views[0].edges[0].on_delete = Some(DeleteAction::SetNull);
        assert!(validate(&book.views[0]).is_err());
    }

    #[test]
    fn foreign_key_ports_follow_authored_selected_row_order() {
        let mut book = example("database");
        if let NodeData::Table { visible, .. } = &mut book.views[0].nodes[1].data {
            visible.swap(0, 1);
        }
        let view = &book.views[0];
        validate(view).expect("valid reordered selection");
        let placements = table_plan(view);
        let routes = foreign_key_routes(view, &placements).expect("column routes");
        assert_eq!(routes[0].source.expect("source port").offset, Some(76.0));
        assert_eq!(routes[1].target.expect("target port").offset, Some(100.0));
    }

    #[test]
    fn foreign_key_shared_row_ports_are_distinct_and_bounded() {
        let mut book = example("database");
        let view = &mut book.views[0];
        if let NodeData::Table { columns, .. } = &mut view.nodes[2].data {
            columns[2].sql_type = "uuid".into();
            columns[2].constraints = vec![Constraint::Fk, Constraint::Nn];
        }
        let mut duplicate: Edge = serde_json::from_value(serde_json::json!({
            "id": "other-publication", "from": "sections", "from_field": "position",
            "to": "publications", "to_field": "id", "relation": "foreign_key", "on_delete": "restrict"
        })).expect("edge");
        view.edges.push(duplicate);
        validate(view).expect("two references fit one row");
        let placements = table_plan(view);
        let routes = foreign_key_routes(view, &placements).expect("fanned row routes");
        assert_eq!(routes[1].target.expect("first target").offset, Some(68.0));
        assert_eq!(routes[2].target.expect("second target").offset, Some(84.0));
        duplicate = serde_json::from_value(serde_json::json!({
            "id": "third-publication", "from": "sections", "from_field": "body",
            "to": "publications", "to_field": "id", "relation": "foreign_key", "on_delete": "restrict"
        })).expect("edge");
        if let NodeData::Table { columns, .. } = &mut view.nodes[2].data {
            columns[3].constraints = vec![Constraint::Fk];
        }
        view.edges.push(duplicate);
        assert!(validate(view).is_err());
    }

    #[test]
    fn impossible_fixed_canvas_refuses_instead_of_cropping() {
        let mut view = example("deployment").views.remove(0);
        view.size = Size::DocInline;
        assert!(canvas_size(&view, 1600.0, 600.0).is_err());
        view.size = Size::Fit;
        assert!(canvas_size(&view, 4100.0, 600.0).is_err());
    }

    #[test]
    fn uml_relationship_markers_preserve_the_six_distinct_forms() {
        let book = example("uml");
        let routes = uml_routes(&book.views[0]);
        assert!(matches!(routes[0].end_marker, Marker::Triangle) && routes[0].dashed);
        assert!(matches!(routes[1].end_marker, Marker::Triangle) && !routes[1].dashed);
        assert!(matches!(routes[2].end_marker, Marker::FilledDiamond) && !routes[2].dashed);
        assert!(matches!(routes[3].end_marker, Marker::Diamond) && !routes[3].dashed);
        assert!(matches!(routes[4].end_marker, Marker::Open) && !routes[4].dashed);
        assert!(matches!(routes[5].end_marker, Marker::Open) && routes[5].dashed);
        assert_eq!(routes[2].from_note, Some("1..*"));
        assert_eq!(routes[2].to_note, Some("1"));
    }

    #[test]
    fn structured_layouts_refuse_unrepresented_metadata() {
        let mut book = example("deployment");
        book.views[0].edges[0].from_field = Some("invented".into());
        assert!(validate(&book.views[0]).is_err());
        let mut book = example("database");
        book.views[0].edges[0].multiplicity = Some(Multiplicity {
            from: "1".into(),
            to: "*".into(),
        });
        assert!(validate(&book.views[0]).is_err());
        let mut book = example("uml");
        book.views[0].nodes[0].group = Some("unrepresented-package".into());
        assert!(validate(&book.views[0]).is_err());
    }

    #[test]
    fn wide_tables_require_authored_visibility_and_keep_endpoint_rows() {
        let mut book = example("database");
        if let NodeData::Table { visible, .. } = &mut book.views[0].nodes[1].data {
            visible.clear();
        }
        assert!(validate(&book.views[0]).is_err());
    }
}
