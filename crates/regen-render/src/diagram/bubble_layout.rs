// SPDX-License-Identifier: Apache-2.0
//! Weighted disks. All placements, including the next level's silhouettes,
//! use the same order and tangencies, independent of input array order.
use super::{
    Edge, Node, NodeData, Relation, Size, View,
    canvas::{Canvas, DrawMode, Drawing, GridSize, Marker, Point, Rect, box_at, invalid, panel},
    text::proportional_width as width,
};
use regen_core::{Cancellation, Result, contracts::Limits};
use serde_json::json;
use std::collections::BTreeMap;

pub(super) const MAX_NODES: usize = 32;
pub(super) const MAX_EDGES: usize = 64;
const GAP: f64 = 32.0;
const MARGIN: f64 = 24.0;

pub(super) fn validate(view: &View) -> Result<()> {
    for node in &view.nodes {
        if !matches!(node.data, NodeData::Component { .. })
            || node.group.is_some()
            || node.stage.is_some()
        {
            return Err(invalid("bubble_graph requires ungrouped components"));
        }
    }
    for edge in &view.edges {
        if edge.from == edge.to
            || edge.before.is_some()
            || edge.after.is_some()
            || edge.from_field.is_some()
            || edge.to_field.is_some()
            || edge.multiplicity.is_some()
            || edge.on_delete.is_some()
        {
            return Err(invalid(
                "bubble_graph links must join distinct components in the current view",
            ));
        }
    }
    Ok(())
}

pub(super) fn weight(node: &Node) -> f64 {
    node.weight.unwrap_or(1.0).max(1.0)
}

#[derive(Clone, Copy, Debug)]
struct Disk {
    x: f64,
    y: f64,
    r: f64,
}

impl Disk {
    fn distance(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    fn bounds(self) -> Rect {
        box_at(self.x - self.r, self.y - self.r, self.r * 2.0, self.r * 2.0)
    }

    fn project(self, center: Point, scale: f64) -> Self {
        Self {
            x: center.x + self.x * scale,
            y: center.y + self.y * scale,
            r: self.r * scale,
        }
    }

    fn port(self, control: Point) -> Point {
        let (dx, dy) = (control.x - self.x, control.y - self.y);
        let fraction = (self.r + 2.0) / dx.hypot(dy);
        Point {
            x: self.x + dx * fraction,
            y: self.y + dy * fraction,
        }
    }
}

// Intersections of the two expanded circumferences give both tangent
// positions. Visiting pairs in placement order breaks equal-distance ties.
fn tangents(a: Disk, b: Disk, radius: f64) -> Option<[Disk; 2]> {
    let (u, v, distance) = (a.r + radius + GAP, b.r + radius + GAP, a.distance(b));
    if distance > u + v || distance <= (u - v).abs() {
        return None;
    }
    let along = (u * u - v * v + distance * distance) / (2.0 * distance);
    let offset = (u * u - along * along).max(0.0).sqrt();
    let (dx, dy) = ((b.x - a.x) / distance, (b.y - a.y) / distance);
    let side = |height: f64| Disk {
        x: a.x + along * dx - height * dy,
        y: a.y + along * dy + height * dx,
        r: radius,
    };
    Some([side(offset), side(-offset)])
}

fn place(placed: &[(&Node, Disk)], r: f64) -> Disk {
    let mut best = Disk { x: 0.0, y: 0.0, r };
    // A tangent beyond the rightmost extent is always available, including
    // for the second circle or when a much smaller disk fits no current gap.
    for &(_, outer) in placed {
        if outer.x + outer.r + GAP + r > best.x {
            best.x = outer.x + outer.r + GAP + r;
            best.y = outer.y;
        }
    }
    let distance = |disk: Disk| disk.x.hypot(disk.y * 1.15);
    for (i, &(_, a)) in placed.iter().enumerate() {
        for &(_, b) in placed.iter().skip(i + 1) {
            let Some(candidates) = tangents(a, b, r) else {
                continue;
            };
            for candidate in candidates {
                if distance(candidate) < distance(best)
                    && placed
                        .iter()
                        .all(|&(_, disk)| disk.distance(candidate) + 1e-6 >= disk.r + r + GAP)
                {
                    best = candidate;
                }
            }
        }
    }
    best
}

fn pack(nodes: &[Node]) -> (Vec<(&Node, Disk)>, Rect) {
    let mut order: Vec<_> = nodes.iter().collect();
    order.sort_by(|a, b| {
        weight(b)
            .total_cmp(&weight(a))
            .then_with(|| a.id.cmp(&b.id))
    });
    let largest = order.first().map_or(1.0, |node| weight(node));
    // Keep small overviews readable without making distinct weights share a radius.
    let ratio = |node: &Node| (weight(node) / largest).sqrt();
    let raise_minimum = (2..=8).contains(&order.len())
        && order.last().is_some_and(|node| 108.0 * ratio(node) < 54.0);
    let mut placed = Vec::with_capacity(nodes.len());
    let (mut left, mut top, mut right, mut bottom) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for node in order {
        let r = if raise_minimum {
            54.0 + 54.0 * ratio(node)
        } else {
            (108.0 * ratio(node)).max(32.0)
        };
        let disk = place(&placed, r);
        left = left.min(disk.x - r);
        top = top.min(disk.y - r);
        right = right.max(disk.x + r);
        bottom = bottom.max(disk.y + r);
        placed.push((node, disk));
    }
    let bounds = box_at(left, top, right - left, bottom - top);
    for (_, disk) in &mut placed {
        disk.x -= bounds.cx();
        disk.y -= bounds.cy();
    }
    (placed, bounds)
}

fn preview(canvas: &mut Canvas<'_>, parent: Disk, child: &View) -> Result<()> {
    let (disks, _) = pack(&child.nodes);
    let radius = disks
        .iter()
        .map(|(_, disk)| disk.x.hypot(disk.y) + disk.r)
        .fold(1.0, f64::max);
    let center = Point {
        x: parent.x,
        y: parent.y,
    };
    for (_, disk) in disks {
        let inner = disk.project(center, parent.r * 0.87 / radius);
        canvas.circle(inner.x, inner.y, inner.r, "rgd-bubble-preview")?;
    }
    Ok(())
}

fn name_size(r: f64) -> (f64, Option<&'static str>) {
    if r < 40.0 {
        (10.5, Some("10.5"))
    } else if r < 48.0 {
        (11.0, Some("11"))
    } else if r < 56.0 {
        (11.5, Some("11.5"))
    } else {
        (12.0, None)
    }
}

fn clipped(label: &str, room: f64, size: f64) -> String {
    if width(label, size) <= room {
        return label.to_owned();
    }
    let mut remaining = room - width("…", size);
    let mut result = String::new();
    for ch in label.chars() {
        remaining -= width(ch.encode_utf8(&mut [0; 4]), size);
        if remaining < 0.0 {
            break;
        }
        result.push(ch);
    }
    result.push('…');
    result
}

fn wrap_two_lines(label: &str, room: f64, size: f64) -> Option<(String, String)> {
    let mut best: Option<(&str, &str, f64, bool)> = None;
    for (i, ch) in label.char_indices() {
        let (left, right) = match ch {
            ' ' => (&label[..i], &label[i + 1..]),
            '.' if i > 0 => (&label[..i], &label[i..]),
            '-' | '_' | '/' => (&label[..i + ch.len_utf8()], &label[i + ch.len_utf8()..]),
            _ => continue,
        };
        if left.is_empty() || right.is_empty() {
            continue;
        }
        let max_w = width(left, size).max(width(right, size));
        let fits = max_w <= room;
        let better = match best {
            None => true,
            Some((_, _, best_w, best_fits)) => {
                (fits && !best_fits) || (fits == best_fits && max_w < best_w)
            }
        };
        if better {
            best = Some((left, right, max_w, fits));
        }
    }
    let (left, right, _, fits) = best?;
    if fits {
        return Some((left.to_owned(), right.to_owned()));
    }
    let first = clipped(left, room, size);
    let second = clipped(right, room, size);
    let single = clipped(label, room, size);
    let kept = |text: &str| text.chars().filter(|&ch| ch != '…').count();
    (kept(&first) + kept(&second) > kept(&single)).then_some((first, second))
}

fn bubble(canvas: &mut Canvas<'_>, node: &Node, disk: Disk, views: &[View]) -> Result<()> {
    let title = if node.technical.is_empty() {
        node.label.clone()
    } else {
        format!("{}, {}", node.label, node.technical)
    };
    canvas.node_open_titled(node, &title)?;
    let Disk { x, y, r } = disk;
    canvas.raw(&format!(
        r#"<circle data-role="bounds" cx="{x:.2}" cy="{y:.2}" r="{r:.2}" class="{}"/>"#,
        panel(node)
    ))?;
    if let Some(id) = &node.child
        && let Some(child) = views.iter().find(|view| view.id == *id)
    {
        preview(canvas, disk, child)?;
    }
    let (size, size_attr) = name_size(r);
    let badge = r >= 36.0 && !node.technical.is_empty() && width(&node.technical, 9.0) <= r * 1.76;
    let room = if badge { r * 1.76 } else { r * 1.84 };
    let lh = (size * 1.18).round();
    // With a subtitle the top line is farther from the center. Fit its
    // ascenders inside the narrower chord there.
    let extent = if badge {
        lh - 1.0 + 0.8 * size
    } else {
        lh * 0.9
    };
    let two_room = 2.0 * (r * r - extent * extent).max(0.0).sqrt() * 0.90;
    let wrap_radius = if badge { 46.0 } else { 32.0 };
    if r >= wrap_radius
        && width(&node.label, size) > room
        && let Some((top, bottom)) = wrap_two_lines(&node.label, two_room, size)
    {
        let y1 = if badge {
            y - lh + 1.0
        } else {
            y - (lh - 0.72 * size) * 0.5
        };
        canvas.name_sized(x, y1, &top, two_room, "middle", size_attr)?;
        canvas.name_sized(x, y1 + lh, &bottom, two_room, "middle", size_attr)?;
    } else {
        let name = clipped(&node.label, room, size);
        canvas.name_sized(
            x,
            y + if badge { -3.0 } else { size * 0.34 },
            &name,
            room,
            "middle",
            size_attr,
        )?;
    }
    if badge {
        canvas.text(x, y + 15.0, &node.technical, "technical", "middle")?;
    }
    canvas.finish_node(node, disk.bounds())
}

// Bend toward the first clear side. The two ports follow the curve tangents
// so arrowheads meet the circumference even when the radii differ.
fn arc(
    from: Disk,
    to: Disk,
    disks: &BTreeMap<&str, Disk>,
    sheet: GridSize,
    lane: usize,
) -> (Point, Point, Point) {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let fraction = 0.5 + (from.r - to.r) / (2.0 * dx.hypot(dy));
    let midpoint = Point {
        x: from.x + dx * fraction,
        y: from.y + dy * fraction,
    };
    let mut best = (from.port(midpoint), midpoint, to.port(midpoint));
    let mut fewest = usize::MAX;
    // An observed read and a declaration can share both endpoints.
    let mut bends = [0.17, -0.17, 0.36, -0.36, 0.65, -0.65, 1.0, -1.0];
    let start_lane = lane % bends.len();
    bends.rotate_left(start_lane);
    for bend in bends {
        let control = Point {
            x: (midpoint.x - dy * bend).clamp(4.0, sheet.width - 4.0),
            y: (midpoint.y + dx * bend).clamp(4.0, sheet.height - 4.0),
        };
        let (start, end) = (from.port(control), to.port(control));
        let crosses = disks
            .values()
            .filter(|&&other| {
                other.distance(from) > 0.0
                    && other.distance(to) > 0.0
                    && (1..24).any(|step| {
                        let t = f64::from(step) / 24.0;
                        let u = 1.0 - t;
                        let at = |a, b, c| u * u * a + 2.0 * u * t * b + t * t * c;
                        let x: f64 = at(start.x, control.x, end.x);
                        let y: f64 = at(start.y, control.y, end.y);
                        (x - other.x).hypot(y - other.y) < other.r + 5.0
                    })
            })
            .count();
        if crosses < fewest {
            best = (start, control, end);
            fewest = crosses;
            if crosses == 0 {
                break;
            }
        }
    }
    best
}

// Keep the textual key and the actual SVG stroke in one table.
const LINES: [(Relation, Option<&str>, &str); 4] = [
    (
        Relation::Dependency,
        None,
        "Solid arrows show observed reads, imports and dependencies.",
    ),
    (
        Relation::Reference,
        Some("8 5"),
        "Dashed arrows show declared links and inputs from the architectural overlay.",
    ),
    (
        Relation::Realization,
        Some("2 4"),
        "Dotted arrows show implementation, verification and GSN evidence.",
    ),
    (
        Relation::Association,
        Some("9 3 2 3"),
        "Dash-dot arrows show stale bindings.",
    ),
];

pub(super) fn line_styles(view: &View) -> Vec<&'static str> {
    LINES
        .into_iter()
        .filter_map(|(relation, _, label)| {
            view.edges
                .iter()
                .any(|e| e.relation == relation && !e.optional)
                .then_some(label)
        })
        .collect()
}

fn connector(
    canvas: &mut Canvas<'_>,
    edge: &Edge,
    disks: &BTreeMap<&str, Disk>,
    sheet: GridSize,
    lane: usize,
) -> Result<()> {
    let endpoint = |id: &str| {
        disks
            .get(id)
            .copied()
            .ok_or_else(|| invalid("missing bubble endpoint"))
    };
    let (start, control, end) = arc(
        endpoint(&edge.from)?,
        endpoint(&edge.to)?,
        disks,
        sheet,
        lane,
    );
    let d = format!(
        "M{:.2} {:.2} Q{:.2} {:.2} {:.2} {:.2}",
        start.x, start.y, control.x, control.y, end.x, end.y
    );
    canvas.edge_group_open(&edge.id)?;
    canvas.raw("<title>")?;
    canvas.escaped(if edge.description.is_empty() {
        &edge.label
    } else {
        &edge.description
    })?;
    canvas.raw("</title>")?;
    let pattern = LINES
        .iter()
        .find(|line| line.0 == edge.relation)
        .and_then(|line| line.1);
    canvas.patterned_path(
        &d,
        "rgd-connector rgd-muted",
        if edge.optional { Some("5 4") } else { pattern },
        Marker::Arrow,
    )?;
    canvas.edge_group_close()?;
    canvas.record_path(&edge.id, "bubble_arc", json!({"d": d}))
}

pub(super) fn draw(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    crate::check(cancel)?;
    let (placed, bounds) = pack(&view.nodes);
    let (w, h) = view.size.dimensions();
    let scale = if view.size == Size::Fit {
        1.0
    } else {
        ((f64::from(w) - 2.0 * MARGIN) / bounds.width)
            .min((f64::from(h) - 2.0 * MARGIN) / bounds.height)
            .min(1.5)
    };
    let sheet = if view.size == Size::Fit {
        GridSize::new(
            view,
            bounds.width + 2.0 * MARGIN,
            bounds.height + 2.0 * MARGIN,
        )?
    } else {
        GridSize::new(view, f64::from(w), f64::from(h))?
    };
    let center = Point {
        x: sheet.width * 0.5,
        y: sheet.height * 0.5,
    };
    let mut canvas = sheet.canvas(view, prefix, limits, cancel, mode)?;
    let disks: BTreeMap<_, _> = placed
        .iter()
        .map(|(node, disk)| (node.id.as_str(), disk.project(center, scale)))
        .collect();
    let mut lanes = BTreeMap::new();
    for edge in &view.edges {
        let lane = lanes.entry((&edge.from, &edge.to)).or_insert(0);
        connector(&mut canvas, edge, &disks, sheet, *lane)?;
        *lane += 1;
    }
    for (node, disk) in placed {
        bubble(&mut canvas, node, disk.project(center, scale), mode.views)?;
    }
    canvas.finish()
}

#[cfg(test)]
mod tests {
    use super::{DrawMode, GAP, Limits, Node, View, draw, name_size, pack, width, wrap_two_lines};
    use regen_core::NeverCancel;
    use serde_json::json;

    #[test]
    fn fitted_overview_keeps_six_distinct_radii_and_all_visible_names_and_badges()
    -> Result<(), Box<dyn std::error::Error>> {
        let repos = [
            ("ReGen", 55_040, "~53.8 MiB, 1086 modules"),
            ("critx-workflow", 33_178, "~32.4 MiB, 659 modules"),
            ("critx-foundation", 3200, "~3.1 MiB, 173 modules"),
            ("critx-cert", 2500, "~2.4 MiB, 85 modules"),
            ("critx-guidelines", 1400, "~1.4 MiB, 20 modules"),
            ("critx-integrations", 892, "892 KiB, 4 modules"),
        ];
        let view: View = serde_json::from_value(json!({
            "id":"overview", "title":"Repositories", "description":"Size by source bytes.",
            "size":"fit", "layout":{"kind":"bubble_graph","metric":"bytes"},
            "nodes":repos.map(|(name, kib, badge)| json!({
                "id":name,"label":name,"weight":kib * 1024,"technical":badge
            }))
        }))?;
        let (disks, _) = pack(&view.nodes);
        assert!(disks.iter().all(|(_, d)| (54.0..=108.0).contains(&d.r)));
        assert!(disks.iter().map(|(_, d)| d.r).is_sorted_by(|a, b| a > b));
        let drawing = draw(
            &view,
            "repos",
            &Limits::bounded(),
            &NeverCancel,
            DrawMode::INTERACTIVE,
        )?;
        let svg = std::str::from_utf8(&drawing.svg)?;
        // Inspect only the visible text. The tooltip also contains the full name and badge.
        let text =
            regex::Regex::new(r#"<text [^>]*class="rgd-(name|technical)"[^>]*>([^<]*)</text>"#)?;
        for (repo, _, badge) in repos {
            let (_, rest) = svg
                .split_once(&format!(r#"data-node="{repo}""#))
                .ok_or(repo)?;
            let (group, _) = rest.split_once("</a>").ok_or(repo)?;
            let mut name = String::new();
            let mut badges = Vec::new();
            for captures in text.captures_iter(group) {
                let (_, [role, content]) = captures.extract();
                if role == "name" {
                    name.push_str(content);
                } else {
                    badges.push(content);
                }
            }
            assert_eq!(name, repo);
            assert_eq!(badges, [badge], "{repo}");
        }
        Ok(())
    }

    #[test]
    fn medium_and_small_bubbles_keep_common_names_unclipped() {
        let (size, attr) = name_size(32.0);
        assert_eq!(attr, Some("10.5"));
        let room = 32.0 * 1.84;
        for label in ["regen-cli", "assurance", "examples", "contracts"] {
            assert!(
                width(label, size) <= room,
                "{label} should fit in r=32 bubble at {size}px"
            );
        }
        let lh = (size * 1.18).round();
        let two_room = 2.0 * (32.0_f64 * 32.0 - (lh * 0.9).powi(2)).sqrt() * 0.90;
        assert_eq!(
            wrap_two_lines("Cargo.toml", two_room, size),
            Some(("Cargo".to_owned(), ".toml".to_owned()))
        );
        assert_eq!(
            wrap_two_lines("critx-workflow", two_room, size),
            Some(("critx-".to_owned(), "workflow".to_owned()))
        );
    }

    #[test]
    fn area_tracks_weight_and_equal_disks_use_id_order() -> Result<(), serde_json::Error> {
        let mut nodes: Vec<Node> = serde_json::from_value(json!([
            {"id":"z","label":"Z","weight":1.0},
            {"id":"heavy","label":"Large","weight":4.0},
            {"id":"a","label":"A"},
            {"id":"tiny","label":"Tiny","weight":0.25}
        ]))?;
        let geometry = |nodes: &[Node]| {
            pack(nodes)
                .0
                .into_iter()
                .map(|(node, disk)| (node.id.clone(), disk.x, disk.y, disk.r))
                .collect::<Vec<_>>()
        };
        let first = geometry(&nodes);
        nodes.reverse();
        assert_eq!(first, geometry(&nodes));
        let (disks, _) = pack(&nodes);
        assert!(matches!(disks.as_slice(), [(big, a), (small, b), ..]
            if big.id == "heavy" && small.id == "a" && (a.r - b.r * 2.0).abs() < 1e-6));
        for (i, (_, a)) in disks.iter().enumerate() {
            for (_, b) in disks.iter().skip(i + 1) {
                assert!(a.distance(*b) + 1e-6 >= a.r + b.r + GAP);
            }
        }
        Ok(())
    }
}
