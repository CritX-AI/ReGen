// SPDX-License-Identifier: Apache-2.0
//! Snapshot comparison, circular write-back loops, and physical dimetric parts.
//! These layouts describe authored presentation data, never observed execution.
use super::canvas::*;
use super::model::*;
use regen_core::{Cancellation, Result, contracts::Limits};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

pub(super) fn supports(layout: &Layout) -> bool {
    matches!(
        layout,
        Layout::ArchitectureDelta { .. } | Layout::Loop { .. } | Layout::ExplodedAxonometric { .. }
    )
}

pub(super) fn validate(view: &View) -> Result<()> {
    match &view.layout {
        Layout::ArchitectureDelta { before, after } => {
            if before.trim().is_empty() || after.trim().is_empty() || before == after {
                return Err(invalid("Delta snapshots need two distinct, nonempty names"));
            }
            delta(view)?;
        }
        Layout::Loop { hub, stations } => validate_loop(view, hub, stations)?,
        Layout::ExplodedAxonometric { gap } => {
            exploded(view, *gap)?;
        }
        _ => return Err(invalid("Unsupported spatial diagram layout")),
    }
    Ok(())
}

pub(super) fn draw(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    match &view.layout {
        Layout::ArchitectureDelta { before, after } => {
            if before.trim().is_empty() || after.trim().is_empty() || before == after {
                return Err(invalid("Delta snapshots need two distinct, nonempty names"));
            }
            draw_delta(view, prefix, before, after, limits, cancel, mode)
        }
        Layout::Loop { hub, stations } => {
            validate_loop(view, hub, stations)?;
            draw_loop(view, prefix, hub, stations, limits, cancel, mode)
        }
        Layout::ExplodedAxonometric { gap } => {
            draw_exploded(view, prefix, *gap, limits, cancel, mode)
        }
        _ => Err(invalid("Unsupported spatial diagram layout")),
    }
}

fn grid(value: f64) -> f64 {
    (value / 4.0).ceil() * 4.0
}

fn dimensions(view: &View, width: f64, height: f64) -> Result<(u32, u32)> {
    let required = (grid(width) as u32, grid(height) as u32);
    if width > 8192.0 || height > 8192.0 {
        return Err(invalid(
            "Spatial geometry exceeds 8192px; split into a child view",
        ));
    }
    let preset = view.size.dimensions();
    if view.size == Size::Fit {
        Ok((preset.0.max(required.0), preset.1.max(required.1)))
    } else if required.0 <= preset.0 && required.1 <= preset.1 {
        Ok(preset)
    } else {
        Err(invalid(format!(
            "{} needs at least {}×{}px at readable type sizes; choose size fit or split into a child view",
            view.layout.kind(),
            required.0,
            required.1
        )))
    }
}

fn attributes(canvas: &mut Canvas<'_>, values: &[(&str, &str)]) -> Result<()> {
    for (key, value) in values {
        canvas.raw(" ")?;
        canvas.raw(key)?;
        canvas.raw("=\"")?;
        canvas.escaped(value)?;
        canvas.raw("\"")?;
    }
    Ok(())
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Backend => "backend",
        Role::Input => "input",
        Role::Store => "store",
        Role::External => "external",
        Role::Optional => "optional",
        Role::Boundary => "boundary",
    }
}

fn component_semantics(state: &ComponentState) -> Value {
    let properties: BTreeMap<&str, &str> = state
        .properties
        .iter()
        .map(|p| (p.name.as_str(), p.value.as_str()))
        .collect();
    json!({"label":state.label,"role":state.role,"version":state.version,"properties":properties})
}
fn edge_semantics(state: &EdgeState) -> Value {
    json!({"label":state.label,"relation":state.relation})
}

struct Delta {
    changes: Vec<Value>,
    before_slots: BTreeMap<String, Position>,
    after_slots: BTreeMap<String, Position>,
    node_status: BTreeMap<String, String>,
    edge_status: BTreeMap<String, String>,
}
pub(super) fn palette_states(
    view: &View,
) -> Result<(BTreeMap<String, String>, BTreeMap<String, String>)> {
    if matches!(view.layout, Layout::ArchitectureDelta { .. }) {
        let delta = delta(view)?;
        Ok((delta.node_status, delta.edge_status))
    } else {
        Ok((BTreeMap::new(), BTreeMap::new()))
    }
}

fn change(
    target: &str,
    kind: &str,
    action: &str,
    before: Value,
    after: Value,
    summary: String,
) -> Value {
    json!({"target":target,"object_kind":kind,"change":action,"before":before,"after":after,"summary":summary})
}

fn delta(view: &View) -> Result<Delta> {
    if view.nodes.is_empty()
        || view.nodes.len() > 8
        || view.edges.is_empty()
        || view.edges.len() > 10
    {
        return Err(invalid(
            "Delta requires 1–8 unique components and 1–10 relationships; split larger comparisons into child views",
        ));
    }
    let mut before_slots = BTreeMap::new();
    let mut after_slots = BTreeMap::new();
    let mut reserved = BTreeSet::new();
    let mut node_ids = BTreeSet::new();
    for node in &view.nodes {
        if !node_ids.insert(node.id.as_str()) {
            return Err(invalid("Duplicate delta component identity"));
        }
        let NodeData::Delta { before, after } = &node.data else {
            return Err(invalid(
                "Delta components require typed before/after snapshots",
            ));
        };
        if before.is_none() && after.is_none() {
            return Err(invalid("Delta component is absent from both snapshots"));
        }
        for state in [before, after].into_iter().flatten() {
            if state.label.trim().is_empty() {
                return Err(invalid("Delta snapshot labels must not be empty"));
            }
            let mut properties = BTreeSet::new();
            for p in &state.properties {
                if p.name.trim().is_empty() || !properties.insert(p.name.as_str()) {
                    return Err(invalid(
                        "Delta property names must be nonempty and unique within each snapshot",
                    ));
                }
            }
            if let Some(p) = state.position {
                if p.column > 7 || p.row > 7 {
                    return Err(invalid(
                        "Delta union slots must use rows/columns 0–7; split larger geometry",
                    ));
                }
                reserved.insert((p.row, p.column));
            }
        }
    }
    // Reserve every explicitly named location before assigning the stable union grid.
    // Missing positions inherit the other snapshot's slot, never an independent layout.
    let mut defaults = BTreeMap::new();
    let mut sorted: Vec<_> = view.nodes.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    for node in sorted {
        let NodeData::Delta { before, after } = &node.data else {
            unreachable!()
        };
        let explicit = before
            .as_ref()
            .and_then(|s| s.position)
            .or_else(|| after.as_ref().and_then(|s| s.position));
        let p = if let Some(p) = explicit {
            p
        } else {
            let (row, column) = (0..8)
                .flat_map(|r| (0..2).map(move |c| (r, c)))
                .find(|p| !reserved.contains(p))
                .ok_or_else(|| {
                    invalid("No free stable delta slot; specify slots or split the comparison")
                })?;
            reserved.insert((row, column));
            Position { column, row }
        };
        defaults.insert(node.id.as_str(), p);
    }
    let mut changes = Vec::new();
    let mut node_status = BTreeMap::new();
    for node in &view.nodes {
        let NodeData::Delta { before, after } = &node.data else {
            unreachable!()
        };
        let fallback = defaults[node.id.as_str()];
        if let Some(s) = before {
            before_slots.insert(node.id.clone(), s.position.unwrap_or(fallback));
        }
        if let Some(s) = after {
            after_slots.insert(node.id.clone(), s.position.unwrap_or(fallback));
        }
        let mut status = Vec::new();
        match (before, after) {
            (None, Some(s)) => {
                status.push("added");
                changes.push(change(
                    &node.id,
                    "component",
                    "ADDED",
                    Value::Null,
                    json!(s),
                    format!("{} appears in the after snapshot", s.label),
                ));
            }
            (Some(s), None) => {
                status.push("removed");
                changes.push(change(
                    &node.id,
                    "component",
                    "REMOVED",
                    json!(s),
                    Value::Null,
                    format!("{} is absent from the after snapshot", s.label),
                ));
            }
            (Some(a), Some(b)) => {
                if component_semantics(a) != component_semantics(b) {
                    status.push("changed");
                    let mut fields = Vec::new();
                    if a.label != b.label {
                        fields.push(format!("name {} → {}", a.label, b.label));
                    }
                    if a.role != b.role {
                        fields.push(format!(
                            "role {} → {}",
                            role_name(a.role),
                            role_name(b.role)
                        ));
                    }
                    if a.version != b.version {
                        fields.push(format!("version {} → {}", a.version, b.version));
                    }
                    if component_semantics(a)["properties"] != component_semantics(b)["properties"]
                    {
                        fields.push(format!(
                            "properties {} → {}",
                            component_semantics(a)["properties"],
                            component_semantics(b)["properties"]
                        ));
                    }
                    changes.push(change(
                        &node.id,
                        "component",
                        "CHANGED",
                        component_semantics(a),
                        component_semantics(b),
                        fields.join("; "),
                    ));
                }
                let pa = before_slots[&node.id];
                let pb = after_slots[&node.id];
                if pa != pb {
                    status.push("moved");
                    changes.push(change(
                        &node.id,
                        "component",
                        "MOVED",
                        json!(pa),
                        json!(pb),
                        format!(
                            "slot ({},{}) → ({},{})",
                            pa.column, pa.row, pb.column, pb.row
                        ),
                    ));
                }
            }
            _ => unreachable!(),
        }
        node_status.insert(
            node.id.clone(),
            if status.is_empty() {
                "unchanged".into()
            } else {
                status.join(" ")
            },
        );
    }
    for slots in [&before_slots, &after_slots] {
        if slots.is_empty() {
            return Err(invalid(
                "Delta requires at least one component in each snapshot",
            ));
        }
        let mut used = BTreeSet::new();
        for p in slots.values() {
            if !used.insert((p.column, p.row)) {
                return Err(invalid(
                    "Two delta components occupy the same snapshot slot",
                ));
            }
        }
    }
    let mut edge_status = BTreeMap::new();
    for edge in &view.edges {
        if node_ids.contains(edge.id.as_str()) || edge_status.contains_key(&edge.id) {
            return Err(invalid(
                "Delta component and relationship identities must be disjoint and unique",
            ));
        }
        if edge.before.is_none() && edge.after.is_none() {
            return Err(invalid(
                "Delta relationships require typed before/after endpoints",
            ));
        }
        if !edge.from.is_empty()
            || !edge.to.is_empty()
            || !edge.label.is_empty()
            || edge.optional
            || edge.relation != Relation::Flow
            || edge.from_field.is_some()
            || edge.to_field.is_some()
            || edge.multiplicity.is_some()
            || edge.on_delete.is_some()
        {
            return Err(invalid(
                "Delta relationships use before/after semantics, not ordinary endpoints or visual overrides",
            ));
        }
        for (state, slots) in [(&edge.before, &before_slots), (&edge.after, &after_slots)] {
            if let Some(s) = state {
                if !slots.contains_key(&s.from) || !slots.contains_key(&s.to) {
                    return Err(invalid(
                        "Delta relationship endpoint must exist in the same snapshot",
                    ));
                }
                if s.from == s.to {
                    return Err(invalid(
                        "Delta self-relationships need a separate detail view",
                    ));
                }
            }
        }
        let mut status = Vec::new();
        match (&edge.before, &edge.after) {
            (None, Some(s)) => {
                status.push("added");
                changes.push(change(
                    &edge.id,
                    "relationship",
                    "ADDED",
                    Value::Null,
                    json!(s),
                    format!("{} → {} ({}) appears", s.from, s.to, s.label),
                ));
            }
            (Some(s), None) => {
                status.push("removed");
                changes.push(change(
                    &edge.id,
                    "relationship",
                    "REMOVED",
                    json!(s),
                    Value::Null,
                    format!("{} → {} ({}) disappears", s.from, s.to, s.label),
                ));
            }
            (Some(a), Some(b)) => {
                if edge_semantics(a) != edge_semantics(b) {
                    status.push("changed");
                    changes.push(change(
                        &edge.id,
                        "relationship",
                        "CHANGED",
                        edge_semantics(a),
                        edge_semantics(b),
                        format!(
                            "relationship semantics {} → {}",
                            edge_semantics(a),
                            edge_semantics(b)
                        ),
                    ));
                }
                if a.from != b.from || a.to != b.to {
                    status.push("rewired");
                    changes.push(change(
                        &edge.id,
                        "relationship",
                        "REWIRED",
                        json!({"from":a.from,"to":a.to}),
                        json!({"from":b.from,"to":b.to}),
                        format!("{} → {} becomes {} → {}", a.from, a.to, b.from, b.to),
                    ));
                }
            }
            _ => unreachable!(),
        }
        edge_status.insert(
            edge.id.clone(),
            if status.is_empty() {
                "unchanged".into()
            } else {
                status.join(" ")
            },
        );
    }
    if changes.is_empty() || changes.len() > 8 {
        return Err(invalid(
            "Delta needs 1–8 exact computed changes; split larger comparisons into child views",
        ));
    }
    Ok(Delta {
        changes,
        before_slots,
        after_slots,
        node_status,
        edge_status,
    })
}

// Deterministic conservative text measure; Canvas performs final role-aware wrapping.
fn lines(text: &str, max: usize) -> Vec<String> {
    let mut output = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        let mut width = 0;
        for word in paragraph.split_whitespace() {
            let word_width: usize = word
                .chars()
                .map(|ch| if ch.is_ascii() { 1 } else { 2 })
                .sum();
            if !current.is_empty() && width + 1 + word_width > max {
                output.push(std::mem::take(&mut current));
                width = 0;
            }
            if !current.is_empty() {
                current.push(' ');
                width += 1;
            }
            // Only unbreakable identifiers need a hard break. Ordinary prose
            // wraps at word boundaries, while full values remain in the ledger.
            for ch in word.chars() {
                let advance = if ch.is_ascii() { 1 } else { 2 };
                if width + advance > max {
                    output.push(std::mem::take(&mut current));
                    width = 0;
                }
                current.push(ch);
                width += advance;
            }
        }
        if !current.is_empty() {
            output.push(current);
        }
    }
    output
}

fn draw_delta(
    view: &View,
    prefix: &str,
    before: &str,
    after: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    let d = delta(view)?;
    let mut node_w: f64 = 224.0;
    let mut node_h: f64 = 128.0;
    for node in &view.nodes {
        let NodeData::Delta { before, after } = &node.data else {
            unreachable!()
        };
        for s in [before, after].into_iter().flatten() {
            // The ledger can break long tokens. A snapshot title and its
            // version must keep every identifier on an intact line.
            let (name, _) = super::text::fit(&s.label, 224., 12.);
            node_w = node_w.max(grid(name + 40.));
            node_w = node_w.max(grid(super::text::width(&s.version, 9.) + 32.));
            node_h = node_h.max(
                80.0 + lines(&s.label, 24).len() as f64 * 24.0
                    + lines(&s.version, 24).len() as f64 * 20.0,
            );
        }
        node_w = node_w.max(grid(super::text::width(&node.id, 9.) + 32.));
    }
    node_h = grid(node_h);
    let slots = d.before_slots.values().chain(d.after_slots.values());
    let columns = slots.clone().map(|p| p.column).max().unwrap_or(0) + 1;
    let rows = slots.map(|p| p.row).max().unwrap_or(0) + 1;
    let panel_w = 96.0 + columns as f64 * (node_w + 80.0) - 80.0;
    let panel_h = 96.0 + rows as f64 * (node_h + 96.0) - 96.0;
    let ledger_w = 384.0;
    let ledger_lines: Vec<_> = d
        .changes
        .iter()
        .map(|c| {
            lines(
                &format!(
                    "{} {}: {}",
                    c["change"].as_str().unwrap_or(""),
                    c["target"].as_str().unwrap_or(""),
                    c["summary"].as_str().unwrap_or("")
                ),
                30,
            )
        })
        .collect();
    let ledger_h: f64 = ledger_lines
        .iter()
        .map(|l| l.len() as f64 * 24.0 + 24.0)
        .sum();
    let (width, height) = dimensions(
        view,
        96.0 + panel_w * 2.0 + ledger_w,
        160.0 + panel_h.max(ledger_h),
    )?;
    let mut canvas = Canvas::new_draw(view, prefix, width, height, limits, cancel, mode)?;
    let origins = [48.0, 48.0 + panel_w + ledger_w];
    let top = 88.0;
    for (index, label) in [before, after].iter().enumerate() {
        let origin = origins[index];
        canvas.label_lines(
            Rect {
                x: origin,
                y: 24.0,
                width: panel_w,
                height: 40.0,
            },
            &format!("{}: {}", if index == 0 { "Before" } else { "After" }, label),
            "group",
            2,
        )?;
        canvas.raw("<g")?;
        attributes(
            &mut canvas,
            &[("data-snapshot", if index == 0 { "before" } else { "after" })],
        )?;
        canvas.raw(&format!(
            " data-grid=\"{panel_w} {panel_h} 4\" transform=\"translate({origin} {top})\">"
        ))?;
        let slots = if index == 0 {
            &d.before_slots
        } else {
            &d.after_slots
        };
        let placements: Vec<_> = view
            .nodes
            .iter()
            .filter_map(|n| {
                slots.get(&n.id).map(|p| Placed {
                    id: &n.id,
                    bounds: Rect {
                        x: 48.0 + p.column as f64 * (node_w + 80.0),
                        y: 48.0 + p.row as f64 * (node_h + 96.0),
                        width: node_w,
                        height: node_h,
                    },
                    shape: Shape::Box,
                })
            })
            .collect();
        let mut signatures = Vec::new();
        let mut routes = Vec::new();
        for e in &view.edges {
            let state = if index == 0 {
                e.before.as_ref()
            } else {
                e.after.as_ref()
            };
            if let Some(s) = state {
                signatures.push((e, s, edge_semantics(s).to_string()));
            }
        }
        let metadata: Vec<_> = signatures
            .iter()
            .map(|(e, s, signature)| DeltaPath {
                id: &e.id,
                status: &d.edge_status[&e.id],
                signature,
                from: &s.from,
                to: &s.to,
            })
            .collect();
        for (e, s, _) in &signatures {
            routes.push(Route {
                id: &e.id,
                from: &s.from,
                to: &s.to,
                label: &s.label,
                tone: LineTone::Muted,
                dashed: d.edge_status[&e.id].contains("removed")
                    || d.edge_status[&e.id].contains("rewired"),
                start_marker: Marker::None,
                end_marker: Marker::Arrow,
                source: None,
                target: None,
                from_note: None,
                to_note: None,
                defeated: false,
                claim_point: None,
            });
        }
        canvas.connect_delta(&placements, &routes, &metadata)?;
        for placed in &placements {
            let node = view
                .nodes
                .iter()
                .find(|n| n.id == placed.id)
                .ok_or_else(|| invalid("Missing delta node"))?;
            let NodeData::Delta { before, after } = &node.data else {
                unreachable!()
            };
            let s = if index == 0 {
                before.as_ref()
            } else {
                after.as_ref()
            }
            .ok_or_else(|| invalid("Missing delta snapshot"))?;
            let signature = component_semantics(s).to_string();
            let status = &d.node_status[&node.id];
            canvas.node_open(node, if index == 0 { "before" } else { "after" })?;
            canvas.raw("<g")?;
            attributes(
                &mut canvas,
                &[
                    ("data-kind", "component"),
                    ("data-object-id", &node.id),
                    ("data-status", status),
                    ("data-signature", &signature),
                ],
            )?;
            canvas.raw(">")?;
            canvas.bounds(
                placed.bounds,
                if node.focal {
                    "rgd-box rgd-focal"
                } else if status == "removed" {
                    "rgd-box rgd-optional"
                } else {
                    "rgd-box"
                },
                6.0,
            )?;
            canvas.text(
                placed.bounds.x + 16.0,
                placed.bounds.y + 24.0,
                &node.id,
                "technical",
                "start",
            )?;
            canvas.label_lines(
                Rect {
                    x: placed.bounds.x + 16.0,
                    y: placed.bounds.y + 36.0,
                    width: node_w - 32.0,
                    height: node_h - 76.0,
                },
                &s.label,
                "name",
                16,
            )?;
            let badge = match status.as_str() {
                "added" => "+ ADDED",
                "removed" => "− REMOVED",
                "changed moved" => "Δ CHANGED, MOVED",
                "changed" => "Δ CHANGED",
                "moved" => "MOVED",
                _ => "",
            };
            canvas.text(
                placed.bounds.x + 16.0,
                placed.bounds.bottom() - 32.0,
                &s.version,
                "technical",
                "start",
            )?;
            canvas.text(
                placed.bounds.x + 16.0,
                placed.bounds.bottom() - 12.0,
                badge,
                "label",
                "start",
            )?;
            canvas.raw("</g>")?;
            canvas.node_close()?;
            let mut absolute = placed.bounds;
            absolute.x += origin;
            absolute.y += top;
            canvas.record_node(
                &node.id,
                absolute,
                Some(if index == 0 { "before" } else { "after" }),
            )?;
        }
        canvas.raw("</g>")?;
    }
    let lx = 48.0 + panel_w + 32.0;
    canvas.text(lx, 48.0, "Computed changes", "group", "start")?;
    let mut y = top + 24.0;
    for (entry, text) in d.changes.iter().zip(&ledger_lines) {
        canvas.raw("<text class=\"rgd-prose\"")?;
        attributes(
            &mut canvas,
            &[
                ("data-change", entry["change"].as_str().unwrap_or("")),
                ("data-target", entry["target"].as_str().unwrap_or("")),
            ],
        )?;
        canvas.raw(">")?;
        for line in text {
            canvas.raw(&format!("<tspan x=\"{lx}\" y=\"{y}\">"))?;
            canvas.escaped(line)?;
            canvas.raw("</tspan>")?;
            y += 24.0;
        }
        canvas.raw("</text>")?;
        y += 24.0;
    }
    let slot_json: Vec<_> = view.nodes.iter().map(|n| json!({"id":n.id,"before":d.before_slots.get(&n.id),"after":d.after_slots.get(&n.id)})).collect();
    canvas.record_path("delta","delta",json!({"before":before,"after":after,"changes":d.changes,"slots":slot_json,"panels":[{"snapshot":"before","x":origins[0],"y":top,"width":panel_w,"height":panel_h},{"snapshot":"after","x":origins[1],"y":top,"width":panel_w,"height":panel_h}],"qualification":"Authored snapshot comparison; not observed execution or migration authorization."}))?;
    canvas.text(
        48.0,
        height as f64 - 32.0,
        "Authored snapshots: not an execution record or migration plan",
        "prose",
        "start",
    )?;
    canvas.finish()
}

fn validate_loop(view: &View, hub: &str, stations: &[String]) -> Result<()> {
    if !(5..=6).contains(&stations.len()) || view.nodes.len() != stations.len() + 1 {
        return Err(invalid(
            "Loop needs 5–6 ordered stations plus exactly one hub; split larger loops",
        ));
    }
    let mut ids = BTreeSet::new();
    ids.insert(hub);
    for station in stations {
        if !ids.insert(station.as_str()) {
            return Err(invalid(
                "Loop hub and ordered station identities must be unique",
            ));
        }
    }
    if view.nodes.iter().any(|n| {
        !ids.contains(n.id.as_str())
            || !matches!(n.data, NodeData::Component { .. } | NodeData::Step {})
    }) {
        return Err(invalid(
            "Loop nodes must be components or steps and occur exactly once in the hub/stations declaration",
        ));
    }
    if !view.nodes.iter().any(|n| n.id == hub)
        || stations
            .iter()
            .any(|id| !view.nodes.iter().any(|n| n.id == *id))
    {
        return Err(invalid("Loop references an unknown hub or station"));
    }
    if view.nodes.iter().filter(|n| n.id != hub && n.focal).count() > 1 {
        return Err(invalid("Loop permits at most one focal station"));
    }
    if view.edges.len() != stations.len() * 2 {
        return Err(invalid(
            "Loop requires an explicit ring edge and inward write-back for every station",
        ));
    }
    let mut expected = BTreeSet::new();
    for (i, id) in stations.iter().enumerate() {
        expected.insert((id.as_str(), stations[(i + 1) % stations.len()].as_str()));
        expected.insert((id.as_str(), hub));
    }
    for edge in &view.edges {
        if !expected.remove(&(edge.from.as_str(), edge.to.as_str())) {
            return Err(invalid(
                "Loop relationships must be one clockwise adjacent edge and one write-back per station",
            ));
        }
        if edge.label.chars().count() > 14 || edge.label.contains('\n') {
            return Err(invalid(
                "Loop connector labels must be at most 14 characters on one line; retain longer explanation in details",
            ));
        }
        if edge.optional
            || edge.before.is_some()
            || edge.after.is_some()
            || edge.from_field.is_some()
            || edge.to_field.is_some()
            || edge.multiplicity.is_some()
            || edge.on_delete.is_some()
        {
            return Err(invalid(
                "Loop uses solid ring flow and dashed inward write-backs, not optional or snapshot relationships",
            ));
        }
    }
    Ok(())
}

fn point(center: Point, radius: f64, angle: f64) -> Point {
    Point {
        x: center.x + radius * angle.cos(),
        y: center.y + radius * angle.sin(),
    }
}
fn circle_intersections(
    center: Point,
    radius: f64,
    rect: Rect,
    angle: f64,
) -> Result<(Point, Point)> {
    let mut candidates = Vec::new();
    for x in [rect.x, rect.right()] {
        let square = radius * radius - (x - center.x).powi(2);
        if square >= 0.0 {
            for y in [center.y - square.sqrt(), center.y + square.sqrt()] {
                if y >= rect.y - 0.001 && y <= rect.bottom() + 0.001 {
                    candidates.push(Point { x, y });
                }
            }
        }
    }
    for y in [rect.y, rect.bottom()] {
        let square = radius * radius - (y - center.y).powi(2);
        if square >= 0.0 {
            for x in [center.x - square.sqrt(), center.x + square.sqrt()] {
                if x >= rect.x - 0.001 && x <= rect.right() + 0.001 {
                    candidates.push(Point { x, y });
                }
            }
        }
    }
    let relative =
        |p: &Point| ((p.y - center.y).atan2(p.x - center.x) - angle + PI).rem_euclid(TAU) - PI;
    candidates.sort_by(|a, b| relative(a).total_cmp(&relative(b)));
    let entry = candidates.iter().find(|p| relative(p) < 0.0).copied();
    let exit = candidates.iter().rev().find(|p| relative(p) > 0.0).copied();
    match (entry, exit) {
        (Some(a), Some(b)) => Ok((a, b)),
        _ => Err(invalid(
            "Loop station does not intersect its ring twice; split the view",
        )),
    }
}
fn ray_distance(dx: f64, dy: f64, half_w: f64, half_h: f64) -> f64 {
    (if dx.abs() < 1e-9 {
        f64::INFINITY
    } else {
        half_w / dx.abs()
    })
    .min(if dy.abs() < 1e-9 {
        f64::INFINITY
    } else {
        half_h / dy.abs()
    })
}
fn line_label(canvas: &mut Canvas<'_>, center: Point, label: &str) -> Result<()> {
    if label.is_empty() {
        return Ok(());
    }
    let width = grid(label.chars().count() as f64 * 10.0 + 16.0);
    canvas.rect(
        Rect {
            x: center.x - width / 2.0,
            y: center.y - 14.0,
            width,
            height: 28.0,
        },
        "rgd-surface",
        2.0,
    )?;
    canvas.text(center.x, center.y + 5.0, label, "label", "middle")
}
fn draw_loop(
    view: &View,
    prefix: &str,
    hub: &str,
    stations: &[String],
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    let mut sw: f64 = 224.0;
    let mut sh: f64 = 112.0;
    for node in &view.nodes {
        let (w, h) = basic_size(node, 2);
        sw = sw.max(w);
        sh = sh.max(h);
    }
    sw = (sw / 8.0).ceil() * 8.0;
    sh = (sh / 8.0).ceil() * 8.0;
    let radius = grid((sw * 1.6).max(sh * 2.4).max(288.0));
    let (width, height) = dimensions(view, radius * 2.0 + sw + 160.0, radius * 2.0 + sh + 192.0)?;
    let center = Point {
        x: grid(width as f64 / 2.0),
        y: grid(height as f64 / 2.0 - 16.0),
    };
    let hub_rect = Rect {
        x: center.x - sw / 2.0,
        y: center.y - sh / 2.0,
        width: sw,
        height: sh,
    };
    let mut placements = Vec::new();
    let mut intersections = Vec::new();
    for (i, id) in stations.iter().enumerate() {
        let angle = -PI / 2.0 + i as f64 * TAU / stations.len() as f64;
        let p = point(center, radius, angle);
        let bounds = Rect {
            x: (p.x - sw / 2.0) / 4.0,
            y: (p.y - sh / 2.0) / 4.0,
            width: sw,
            height: sh,
        };
        let bounds = Rect {
            x: bounds.x.round() * 4.0,
            y: bounds.y.round() * 4.0,
            ..bounds
        };
        intersections.push(circle_intersections(center, radius, bounds, angle)?);
        placements.push(Placed {
            id,
            bounds,
            shape: Shape::Box,
        });
    }
    let mut canvas = Canvas::new_draw(view, prefix, width, height, limits, cancel, mode)?;
    // Explicit exceptions: one common circle for ring flow, true radial write-backs.
    for (i, id) in stations.iter().enumerate() {
        let next = &stations[(i + 1) % stations.len()];
        let edge = view
            .edges
            .iter()
            .find(|e| e.from == *id && e.to == *next)
            .ok_or_else(|| invalid("Missing loop ring edge"))?;
        let start = intersections[i].1;
        let entry = intersections[(i + 1) % stations.len()].0;
        // Shared Canvas markers have refX at the tip, so no overhang correction.
        let end = entry;
        canvas.edge_group_open(&edge.id)?;
        canvas.raw(&format!("<path fill=\"none\" stroke=\"var(--rgd-muted)\" stroke-width=\"1.2\" d=\"M {:.3} {:.3} A {radius} {radius} 0 0 1 {:.3} {:.3}\" marker-end=\"url(#",start.x,start.y,end.x,end.y))?;
        canvas.escaped(prefix)?;
        canvas.raw("-arrow)\"/>")?;
        canvas.edge_group_close()?;
        canvas.record_path(&edge.id,"circular_arc",json!({"exception":"loop circular ring flow","center":center,"radius":radius,"sweep":1,"start":start,"end":end,"entry":entry,"from":id,"to":next}))?;
    }
    for (i, id) in stations.iter().enumerate() {
        let edge = view
            .edges
            .iter()
            .find(|e| e.from == *id && e.to == hub)
            .ok_or_else(|| invalid("Missing loop write-back"))?;
        let angle = -PI / 2.0 + i as f64 * TAU / stations.len() as f64;
        let dx = angle.cos();
        let dy = angle.sin();
        // Intersect the true radial ray against the rounded-to-grid station bounds.
        let b = placements[i].bounds;
        let mut distances = Vec::new();
        if dx.abs() > 1e-9 {
            for x in [b.x, b.right()] {
                let t = (x - center.x) / dx;
                let y = center.y + t * dy;
                if t > 0.0 && y >= b.y - 0.001 && y <= b.bottom() + 0.001 {
                    distances.push(t);
                }
            }
        }
        if dy.abs() > 1e-9 {
            for y in [b.y, b.bottom()] {
                let t = (y - center.y) / dy;
                let x = center.x + t * dx;
                if t > 0.0 && x >= b.x - 0.001 && x <= b.right() + 0.001 {
                    distances.push(t);
                }
            }
        }
        let distance = distances
            .into_iter()
            .min_by(f64::total_cmp)
            .ok_or_else(|| invalid("Loop radial intersection is missing"))?;
        let start = point(center, distance, angle);
        let hd = ray_distance(dx, dy, sw / 2.0, sh / 2.0);
        let end = point(center, hd + 6.0, angle);
        canvas.edge_group_open(&edge.id)?;
        canvas.raw(&format!("<path fill=\"none\" stroke=\"var(--rgd-soft)\" stroke-width=\"1.2\" stroke-dasharray=\"5 4\" d=\"M {:.3} {:.3} L {:.3} {:.3}\" marker-end=\"url(#",start.x,start.y,end.x,end.y))?;
        canvas.escaped(prefix)?;
        canvas.raw("-open)\"/>")?;
        canvas.edge_group_close()?;
        canvas.record_path(&edge.id,"radial_spoke",json!({"exception":"loop inward write-back","center":center,"angle":angle,"start":start,"end":end,"hub_gap":6,"from":id,"to":hub}))?;
    }
    for (i, id) in stations.iter().enumerate() {
        let angle = -PI / 2.0 + (i as f64 + 0.5) * TAU / stations.len() as f64;
        let edge = view
            .edges
            .iter()
            .find(|e| e.from == *id && e.to == stations[(i + 1) % stations.len()])
            .ok_or_else(|| invalid("Missing loop edge"))?;
        let half_width = grid(edge.label.chars().count() as f64 * 10.0 + 16.0) / 2.0;
        // Place the opaque label mask outside the ring's supporting tangent.
        let outside = angle.cos().abs() * half_width + angle.sin().abs() * 14.0 + 8.0;
        canvas.edge_label_open(&edge.id)?;
        line_label(
            &mut canvas,
            point(center, radius + outside, angle),
            &edge.label,
        )?;
        canvas.raw("</g>")?;
        let spoke = view
            .edges
            .iter()
            .find(|e| e.from == *id && e.to == hub)
            .ok_or_else(|| invalid("Missing write-back"))?;
        let a = -PI / 2.0 + i as f64 * TAU / stations.len() as f64;
        let mid = point(center, radius * 0.6, a);
        let half_width = grid(spoke.label.chars().count() as f64 * 10.0 + 16.0) / 2.0;
        let half = a.sin().abs() * half_width + a.cos().abs() * 14.0 + 8.0;
        canvas.edge_label_open(&spoke.id)?;
        line_label(
            &mut canvas,
            Point {
                x: mid.x - a.sin() * half,
                y: mid.y + a.cos() * half,
            },
            &spoke.label,
        )?;
        canvas.raw("</g>")?;
    }
    for p in &placements {
        let node = view
            .nodes
            .iter()
            .find(|n| n.id == p.id)
            .ok_or_else(|| invalid("Missing loop station"))?;
        canvas.basic_node(node, p.bounds, Shape::Box, "station", None)?;
    }
    let node = view
        .nodes
        .iter()
        .find(|n| n.id == hub)
        .ok_or_else(|| invalid("Missing loop hub"))?;
    canvas.node_open(node, "hub")?;
    canvas.raw(&format!("<rect data-role=\"bounds\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"6\" fill=\"var(--rgd-ink)\" stroke=\"var(--rgd-ink)\"/>",hub_rect.x,hub_rect.y,hub_rect.width,hub_rect.height))?;
    canvas.raw("<g style=\"--rgd-ink:var(--rgd-paper);--rgd-muted:var(--rgd-paper);--rgd-soft:var(--rgd-paper)\">")?;
    canvas.label_lines(
        Rect {
            x: hub_rect.x + 16.0,
            y: hub_rect.y + 16.0,
            width: sw - 32.0,
            height: sh - 48.0,
        },
        &node.label,
        "name",
        8,
    )?;
    canvas.text(
        hub_rect.cx(),
        hub_rect.bottom() - 20.0,
        &node.technical,
        "technical",
        "middle",
    )?;
    canvas.raw("</g>")?;
    canvas.node_close()?;
    canvas.record_node(hub, hub_rect, Some("hub"))?;
    canvas.legend(&[
        ("Clockwise operating flow", "rgd-muted"),
        ("Dashed inward write-back", "rgd-soft"),
    ])?;
    canvas.finish()
}

struct Part<'a> {
    node: &'a Node,
    footprint: Footprint,
    thickness: f64,
    level: u32,
    z: f64,
}
struct Explosion<'a> {
    parts: Vec<Part<'a>>,
    gap: f64,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}
fn iso(x: f64, y: f64, z: f64, origin: Point) -> Point {
    Point {
        x: origin.x + x - y,
        y: origin.y + (x + y) / 2.0 - z,
    }
}
fn part_bounds(p: &Part<'_>, origin: Point) -> Rect {
    let f = p.footprint;
    let x = f.x as f64;
    let y = f.y as f64;
    let w = f.width as f64;
    let d = f.depth as f64;
    let left = iso(x, y + d, p.z, origin).x;
    let right = iso(x + w, y, p.z, origin).x;
    let top = iso(x, y, p.z + p.thickness, origin).y;
    let bottom = iso(x + w, y + d, p.z, origin).y;
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}
fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}
fn exploded(view: &View, requested: Option<u32>) -> Result<Explosion<'_>> {
    if !(2..=5).contains(&view.nodes.len()) || !view.edges.is_empty() {
        return Err(invalid(
            "Exploded axonometric needs 2–5 physical parts and no relationship arrows",
        ));
    }
    if view.nodes.iter().filter(|n| n.focal).count() > 1 {
        return Err(invalid("Exploded axonometric permits one focal part"));
    }
    let mut parts = Vec::new();
    let mut levels = BTreeMap::<u32, f64>::new();
    let mut face_height: f64 = 0.0;
    let mut thick: f64 = 0.0;
    for node in &view.nodes {
        let NodeData::Part {
            footprint,
            thickness,
            level,
        } = &node.data
        else {
            return Err(invalid(
                "Exploded nodes require physical footprint, thickness and level",
            ));
        };
        let f = *footprint;
        if *level > 4
            || f.width == 0
            || f.depth == 0
            || *thickness == 0
            || f.x > 2048
            || f.y > 2048
            || f.width > 1024
            || f.depth > 1024
            || *thickness > 512
            || f.radius > f.width.min(f.depth) / 2
        {
            return Err(invalid(
                "Invalid physical part dimensions; use positive bounded dimensions, radius no larger than half the smaller side, and levels 0–4",
            ));
        }
        if [f.x, f.y, f.width, f.depth, f.radius, *thickness]
            .iter()
            .any(|n| n % 4 != 0)
        {
            return Err(invalid(
                "Physical part dimensions and plan coordinates must use the 4-unit structural grid",
            ));
        }
        face_height = face_height.max((f.width + f.depth) as f64 / 2.0);
        thick = thick.max(*thickness as f64);
        levels
            .entry(*level)
            .and_modify(|t| *t = (*t).max(*thickness as f64))
            .or_insert(*thickness as f64);
        parts.push(Part {
            node,
            footprint: f,
            thickness: *thickness as f64,
            level: *level,
            z: 0.0,
        });
    }
    if levels.len() < 2 || levels.keys().copied().ne(0..levels.len() as u32) {
        return Err(invalid(
            "Exploded parts need 2–5 consecutive levels starting at zero; side-by-side parts may share a level",
        ));
    }
    let minimum = grid((face_height * 0.75).max(thick * 3.0));
    let mut gap = requested.map(f64::from).unwrap_or(minimum);
    if gap < minimum || gap > 2048.0 || gap % 4.0 != 0.0 {
        return Err(invalid(format!(
            "Exploded gap must be a multiple of four between {minimum} and 2048; never compress geometry to fit"
        )));
    }
    // Separate projected levels completely, including 36px label clearance.
    let zero = Point { x: 0.0, y: 0.0 };
    loop {
        let mut assembled = 0.0;
        for (level, t) in &levels {
            for p in parts.iter_mut().filter(|p| p.level == *level) {
                p.z = assembled + *level as f64 * gap;
            }
            assembled += t;
        }
        let mut conflict = false;
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let a = part_bounds(&parts[i], zero);
                let b = part_bounds(&parts[j], zero);
                let ay = leader_anchor(&parts[i], zero).y;
                let by = leader_anchor(&parts[j], zero).y;
                let row_collision = (ay - by).abs() < 60.0;
                let leaders_hit =
                    (ay > b.y - 12.0 && ay < b.bottom() + 12.0 && b.right() > a.right())
                        || (by > a.y - 12.0 && by < a.bottom() + 12.0 && a.right() > b.right());
                if overlaps(a, b) || row_collision || leaders_hit {
                    if parts[i].level == parts[j].level {
                        return Err(invalid(
                            "Side-by-side exploded parts or their horizontal labels overlap in projection; change their plan positions or split the view",
                        ));
                    }
                    conflict = true;
                }
            }
        }
        if !conflict {
            break;
        }
        gap += 4.0;
        if gap > 2048.0 {
            return Err(invalid(
                "Exploded parts cannot clear each other within bounded geometry; split into a child view",
            ));
        }
    }
    parts.sort_by_key(|p| (p.level, p.footprint.x + p.footprint.y));
    let left = parts
        .iter()
        .map(|p| part_bounds(p, zero).x)
        .fold(f64::INFINITY, f64::min);
    let right = parts
        .iter()
        .map(|p| part_bounds(p, zero).right())
        .fold(f64::NEG_INFINITY, f64::max);
    let top = parts
        .iter()
        .map(|p| part_bounds(p, zero).y)
        .fold(f64::INFINITY, f64::min);
    let bottom = parts
        .iter()
        .map(|p| part_bounds(p, zero).bottom())
        .fold(f64::NEG_INFINITY, f64::max);
    Ok(Explosion {
        parts,
        gap,
        left,
        right,
        top,
        bottom,
    })
}

// Rounded-rectangle ellipse corners are projected exactly, never hand-placed.
struct Prism {
    silhouette: String,
    top: String,
    left: String,
    right: String,
}
fn prism(p: &Part<'_>, origin: Point) -> Prism {
    let f = p.footprint;
    let x = f.x as f64;
    let y = f.y as f64;
    let w = f.width as f64;
    let d = f.depth as f64;
    let r = f.radius as f64;
    let z = p.z + p.thickness;
    let s = r / 2.0_f64.sqrt();
    let a0 = (x + r, y);
    let a1 = (x + w - r, y);
    let b0 = (x + w, y + r);
    let b1 = (x + w, y + d - r);
    let c0 = (x + w - r, y + d);
    let c1 = (x + r, y + d);
    let d0 = (x, y + d - r);
    let d1 = (x, y + r);
    let right = (x + w - r + s, y + r - s);
    let front = (x + w - r + s, y + d - r + s);
    let left = (x + r - s, y + d - r + s);
    let project = |v: (f64, f64), height: f64| iso(v.0, v.1, height, origin);
    let m = |v: (f64, f64), height: f64| {
        let q = project(v, height);
        format!("M {:.3} {:.3}", q.x, q.y)
    };
    let l = |v: (f64, f64), height: f64| {
        let q = project(v, height);
        format!(" L {:.3} {:.3}", q.x, q.y)
    };
    let arc = |v: (f64, f64), height: f64, sweep: u8| {
        let q = project(v, height);
        if r == 0.0 {
            format!(" L {:.3} {:.3}", q.x, q.y)
        } else {
            format!(
                " A {:.3} {:.3} 0 0 {sweep} {:.3} {:.3}",
                r * 2.0_f64.sqrt(),
                r / 2.0_f64.sqrt(),
                q.x,
                q.y
            )
        }
    };
    let top = format!(
        "{}{}{}{}{}{}{}{}{} Z",
        m(a0, z),
        l(a1, z),
        arc(b0, z, 1),
        l(b1, z),
        arc(c0, z, 1),
        l(c1, z),
        arc(d0, z, 1),
        l(d1, z),
        arc(a0, z, 1)
    );
    let right_face = format!(
        "{}{}{}{}{}{}{}{}{} Z",
        m(right, z),
        arc(b0, z, 1),
        l(b1, z),
        arc(front, z, 1),
        l(front, p.z),
        arc(b1, p.z, 0),
        l(b0, p.z),
        arc(right, p.z, 0),
        l(right, z)
    );
    let left_face = format!(
        "{}{}{}{}{}{}{}{}{} Z",
        m(front, z),
        arc(c0, z, 1),
        l(c1, z),
        arc(left, z, 1),
        l(left, p.z),
        arc(c1, p.z, 0),
        l(c0, p.z),
        arc(front, p.z, 0),
        l(front, z)
    );
    let silhouette = format!(
        "{}{}{}{}{}{}{}{}{}{}{}{}{}{} Z",
        m(left, z),
        arc(d0, z, 1),
        l(d1, z),
        arc(a0, z, 1),
        l(a1, z),
        arc(right, z, 1),
        l(right, p.z),
        arc(b0, p.z, 1),
        l(b1, p.z),
        arc(c0, p.z, 1),
        l(c1, p.z),
        arc(left, p.z, 1),
        l(left, z),
        ""
    );
    Prism {
        silhouette,
        top,
        left: left_face,
        right: right_face,
    }
}
fn leader_anchor(p: &Part<'_>, origin: Point) -> Point {
    let f = p.footprint;
    let r = f.radius as f64;
    let s = r / 2.0_f64.sqrt();
    iso(
        (f.x + f.width) as f64 - r + s,
        f.y as f64 + r - s,
        p.z + p.thickness / 2.0,
        origin,
    )
}
fn face(canvas: &mut Canvas<'_>, path: &str, mix: u32, focal: bool) -> Result<()> {
    let tint = if focal { "accent" } else { "ink" };
    canvas.raw("<path d=\"")?;
    canvas.raw(path)?;
    canvas.raw(&format!("\" fill=\"color-mix(in srgb, var(--rgd-{tint}) {mix}%, var(--rgd-surface, var(--rgd-paper)))\" stroke=\"var(--rgd-ink)\" stroke-width=\"1.2\"/>"))
}
fn draw_exploded(
    view: &View,
    prefix: &str,
    requested: Option<u32>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    let e = exploded(view, requested)?;
    let label_width = grid(
        e.parts
            .iter()
            .map(|p| {
                (p.node.label.chars().count() as f64 * 12.0 + 32.0)
                    .max(p.node.technical.chars().count() as f64 * 10.0 + 32.0)
            })
            .fold(240.0, f64::max),
    );
    let content_width = e.right - e.left + 80.0 + label_width;
    let (width, height) = dimensions(
        view,
        (content_width + 128.0).max(1000.0),
        (e.bottom - e.top) + 128.0,
    )?;
    let origin = Point {
        x: (width as f64 - content_width) / 2.0 - e.left,
        y: (height as f64 - (e.bottom - e.top)) / 2.0 - e.top,
    };
    let label_x = origin.x + e.right + 80.0;
    let mut canvas = Canvas::new_draw(view, prefix, width, height, limits, cancel, mode)?;
    canvas.raw(&format!(
        "<g data-exploded=\"true\" data-origin=\"{} {}\" data-gap=\"{}\">",
        origin.x, origin.y, e.gap
    ))?;
    let bottom = e
        .parts
        .iter()
        .find(|p| p.level == 0)
        .ok_or_else(|| invalid("Missing bottom physical part"))?;
    let top = e
        .parts
        .last()
        .ok_or_else(|| invalid("Missing top physical part"))?;
    let f = bottom.footprint;
    let r = f.radius as f64;
    let s = r / 2.0_f64.sqrt();
    for (i, (x, y)) in [
        (f.x as f64 + r - s, (f.y + f.depth) as f64 - r + s),
        ((f.x + f.width) as f64 - r + s, f.y as f64 + r - s),
    ]
    .into_iter()
    .enumerate()
    {
        let start = iso(x, y, bottom.z, origin);
        let end = iso(x, y, top.z, origin);
        canvas.raw(&format!("<path data-role=\"trace\" fill=\"none\" stroke=\"var(--rgd-rule)\" stroke-dasharray=\"4 3\" d=\"M {:.3} {:.3} L {:.3} {:.3}\"/>",start.x,start.y,end.x,end.y))?;
        canvas.record_path(
            if i == 0 { "trace-left" } else { "trace-right" },
            "exploded_trace",
            json!({"start":start,"end":end,"exception":"vertical physical alignment trace"}),
        )?;
    }
    for p in &e.parts {
        let f = p.footprint;
        let paths = prism(p, origin);
        let anchor = leader_anchor(p, origin);
        canvas.node_open(p.node, "part")?;
        canvas.raw("<g")?;
        attributes(
            &mut canvas,
            &[("data-part", &p.node.id), ("data-name", &p.node.label)],
        )?;
        canvas.raw(&format!(
            " data-rect=\"{} {} {} {} {}\" data-z=\"{}\" data-t=\"{}\" data-level=\"{}\"{}>",
            f.x,
            f.y,
            f.x + f.width,
            f.y + f.depth,
            f.radius,
            p.z,
            p.thickness,
            p.level,
            if p.node.focal {
                " data-focal=\"true\""
            } else {
                ""
            }
        ))?;
        canvas.raw("<path data-role=\"silhouette\" fill=\"var(--rgd-surface, var(--rgd-paper))\" stroke=\"var(--rgd-ink)\" stroke-width=\"1.2\" d=\"")?;
        canvas.raw(&paths.silhouette)?;
        canvas.raw("\"/>")?;
        face(
            &mut canvas,
            &paths.left,
            if p.node.focal { 20 } else { 7 },
            p.node.focal,
        )?;
        face(
            &mut canvas,
            &paths.right,
            if p.node.focal { 32 } else { 15 },
            p.node.focal,
        )?;
        face(
            &mut canvas,
            &paths.top,
            if p.node.focal { 10 } else { 0 },
            p.node.focal,
        )?;
        let tone = if p.node.focal { "accent" } else { "muted" };
        canvas.raw(&format!("<g data-role=\"label\"><circle cx=\"{:.3}\" cy=\"{:.3}\" r=\"2\" fill=\"var(--rgd-{tone})\"/><line data-role=\"leader\" x1=\"{:.3}\" y1=\"{:.3}\" x2=\"{}\" y2=\"{:.3}\" stroke=\"var(--rgd-{tone})\" stroke-width=\"0.8\"/>",anchor.x,anchor.y,anchor.x+6.0,anchor.y,label_x-12.0,anchor.y))?;
        canvas.raw("<text data-role=\"name\" class=\"rgd-name\"")?;
        canvas.raw(&format!(" x=\"{label_x}\" y=\"{:.3}\">", anchor.y - 8.0))?;
        canvas.escaped(&p.node.label)?;
        canvas.raw("</text>")?;
        canvas.text(
            label_x,
            anchor.y + 20.0,
            &p.node.technical,
            "technical",
            "start",
        )?;
        canvas.raw("</g></g>")?;
        canvas.node_close()?;
        canvas.record_node(&p.node.id, part_bounds(p, origin), Some("physical_part"))?;
        canvas.record_path(&p.node.id,"dimetric_part",json!({"exception":"physical 2:1 dimetric projection; horizontal leader without arrow","projection":{"x":"ox+x-y","y":"oy+(x+y)/2-z"},"origin":origin,"footprint":f,"z":p.z,"thickness":p.thickness,"level":p.level,"gap":e.gap,"leader":{"start":Point{x:anchor.x+6.0,y:anchor.y},"end":Point{x:label_x-12.0,y:anchor.y}}}))?;
    }
    canvas.raw("</g>")?;
    canvas.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example(text: &str) -> View {
        serde_json::from_str::<Book>(text)
            .expect("teaching book")
            .views
            .remove(0)
    }
    #[test]
    fn delta_computes_all_five_changes_without_authored_statuses() {
        let view = example(include_str!(
            "../../../../examples/diagrams/spatial/architecture-delta.json"
        ));
        let result = delta(&view).expect("typed comparison");
        let actions: BTreeSet<_> = result
            .changes
            .iter()
            .map(|c| c["change"].as_str().expect("action"))
            .collect();
        assert_eq!(
            actions,
            BTreeSet::from(["ADDED", "REMOVED", "CHANGED", "MOVED", "REWIRED"])
        );
        assert_eq!(
            result.before_slots["worker"],
            Position { column: 1, row: 1 }
        );
        assert_eq!(result.after_slots["worker"], Position { column: 1, row: 2 });
    }
    #[test]
    fn property_order_is_not_a_semantic_change() {
        let mut view = example(include_str!(
            "../../../../examples/diagrams/spatial/architecture-delta.json"
        ));
        if let NodeData::Delta {
            before: Some(a),
            after: Some(b),
        } = &mut view.nodes[0].data
        {
            a.properties = vec![
                Property {
                    name: "b".into(),
                    value: "2".into(),
                },
                Property {
                    name: "a".into(),
                    value: "1".into(),
                },
            ];
            b.properties = vec![
                Property {
                    name: "a".into(),
                    value: "1".into(),
                },
                Property {
                    name: "b".into(),
                    value: "2".into(),
                },
            ];
            assert_eq!(component_semantics(a), component_semantics(b));
        } else {
            panic!("retained snapshot");
        }
        let d = delta(&view).expect("reordered properties");
        assert!(!d.changes.iter().any(|c| c["target"] == "storefront"));
    }
    #[test]
    fn loops_require_the_closing_edge_and_every_writeback() {
        let mut view = example(include_str!(
            "../../../../examples/diagrams/spatial/loop.json"
        ));
        validate(&view).expect("complete loop");
        view.edges.pop();
        assert!(validate(&view).is_err());
    }
    #[test]
    fn exploded_faces_use_one_projection_and_clear_levels() {
        let view = example(include_str!(
            "../../../../examples/diagrams/spatial/exploded-axonometric.json"
        ));
        let e = exploded(&view, None).expect("physical parts");
        assert!(
            e.gap
                >= e.parts
                    .iter()
                    .map(|p| p.thickness * 3.0)
                    .fold(0.0, f64::max)
        );
        let o = Point { x: 100.0, y: 200.0 };
        let q = iso(40.0, 20.0, 12.0, o);
        assert_eq!((q.x, q.y), (120.0, 218.0));
        for a in &e.parts {
            for b in &e.parts {
                if a.level != b.level {
                    assert!(!overlaps(part_bounds(a, o), part_bounds(b, o)));
                }
            }
        }
    }
    #[test]
    fn delta_endpoints_are_checked_per_snapshot() {
        let mut view = example(include_str!(
            "../../../../examples/diagrams/spatial/architecture-delta.json"
        ));
        view.edges[0].after.as_mut().expect("after relationship").to = "dispatcher".into();
        assert!(delta(&view).is_err());
    }
    #[test]
    fn default_union_slots_survive_author_order_changes() {
        let mut view = example(include_str!(
            "../../../../examples/diagrams/spatial/architecture-delta.json"
        ));
        for n in &mut view.nodes {
            if let NodeData::Delta { before, after } = &mut n.data {
                for s in [before, after].into_iter().flatten() {
                    s.position = None;
                }
            }
        }
        let first = delta(&view).expect("derived union slots");
        view.nodes.reverse();
        let second = delta(&view).expect("reordered nodes");
        assert_eq!(first.before_slots, second.before_slots);
        assert_eq!(first.after_slots, second.after_slots);
        assert!(!first.changes.iter().any(|c| c["change"] == "MOVED"));
    }
    #[test]
    fn fixed_bounds_refuse_geometry_instead_of_shrinking_text() {
        let mut view = example(include_str!(
            "../../../../examples/diagrams/spatial/loop.json"
        ));
        view.size = Size::DocInline;
        assert!(dimensions(&view, 1000.0, 1000.0).is_err());
        view.size = Size::Fit;
        assert_eq!(
            dimensions(&view, 1400.0, 1200.0).expect("derived fit"),
            (1400, 1200)
        );
    }
}
