// SPDX-License-Identifier: Apache-2.0
//! An unobstructed row of support is routed as a unit, not as a sequence of
//! shortest paths. Other families keep their own port and channel policies.
use super::super::routing::Routed;
use super::{
    Form, Outline, Point, Rect, Relation, SLANT, Side, View, body, clear, invalid, outline,
    position, project,
};
use regen_core::Result;

const PITCH: f64 = 12.0;

fn route(form: Outline, source: Rect, slot: u32, count: u32, end: Point) -> Vec<Point> {
    // Restrict the symmetric span to the flat part of both strategy sides.
    let width = if form.form == Form::Circle {
        source.width.min(body(form, source).height)
    } else {
        source.width
    };
    let spacing = (width - 2.0 * SLANT) / f64::from(count);
    let x = source.cx() + (f64::from(slot) - f64::from(count - 1) / 2.0) * spacing;
    let start = project(
        form,
        source,
        Side::Bottom,
        Point {
            x,
            y: source.bottom(),
        },
    );
    if (end.x - x).abs() < 0.01 {
        return vec![start, end];
    }
    // Outermost first on each side; opposite runs can use the same height.
    let depth = if end.x < x { slot } else { count - 1 - slot };
    let y = source.bottom() + 16.0 + f64::from(depth) * PITCH;
    vec![start, Point { x, y }, Point { x: end.x, y }, end]
}

// The shared clearance check excludes parallel runs. A fan also needs its
// perpendicular tracks free, including the corners where two legs meet.
fn crosses(path: &[Point], other: &[Point]) -> bool {
    let between = |x: f64, a: f64, b: f64| x >= a.min(b) && x <= a.max(b);
    path.array_windows().any(|[a, b]| {
        other.array_windows().any(|[c, d]| {
            let (h, k, v, w) = if (a.y - b.y).abs() < 0.01 {
                (a, b, c, d)
            } else {
                (c, d, a, b)
            };
            (h.y - k.y).abs() < 0.01
                && (v.x - w.x).abs() < 0.01
                && between(h.y, v.y, w.y)
                && between(v.x, h.x, k.x)
        })
    })
}

pub(super) fn apply(view: &View, bounds: &[Rect], routed: &mut [Routed]) -> Result<()> {
    let missing = || invalid("incomplete assurance fan geometry");
    for (source, (node, &area)) in view.nodes.iter().zip(bounds).enumerate() {
        let mut group = Vec::new();
        for (i, e) in view
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.from == node.id && e.relation == Relation::SupportedBy)
        {
            let target = position(view, &e.to)?;
            let b = *bounds.get(target).ok_or_else(missing)?;
            group.push((i, target, b));
        }
        let [(.., first), _, ..] = group.as_slice() else {
            continue;
        };
        let row = first.y;
        if row <= area.bottom() || group.iter().any(|(_, _, b)| (b.y - row).abs() > 0.01) {
            continue;
        }
        group.sort_by(|a, b| a.2.cx().total_cmp(&b.2.cx()));
        let form = outline(node).ok_or_else(missing)?;
        let count = u32::try_from(group.len()).map_err(|error| invalid(error.to_string()))?;
        // Routes outside this fan stay in place, including previously admitted fans.
        let others: Vec<_> = routed
            .iter()
            .enumerate()
            .filter(|(i, _)| !group.iter().any(|(edge, _, _)| edge == i))
            .map(|(_, edge)| edge.points.as_slice())
            .collect();
        let mut paths = Vec::with_capacity(group.len());
        for (slot, &(i, target, b)) in (0..count).zip(&group) {
            let target_node = view.nodes.get(target).ok_or_else(missing)?;
            // A shared target keeps the port assigned to this particular parent.
            let x = if view.edges.iter().any(|e| {
                e.from != node.id && e.to == target_node.id && e.relation == Relation::SupportedBy
            }) {
                routed
                    .get(i)
                    .and_then(|r| r.points.last())
                    .ok_or_else(missing)?
                    .x
            } else {
                b.cx()
            };
            let end = project(
                outline(target_node).ok_or_else(missing)?,
                b,
                Side::Top,
                Point { x, y: row },
            );
            let points = route(form, area, slot, count, end);
            // Wrapped ranks can obstruct a corridor. Keep the obstacle router's
            // path in that case; never replace it with a line through a card.
            if matches!(points.as_slice(), [_,bend,_,_] if bend.y>row-PITCH)
                || !clear(&points, &others, &[])
                || others.iter().any(|other| crosses(&points, other))
                || bounds.iter().enumerate().any(|(n, b)| {
                    n != source
                        && n != target
                        && !clear(
                            &points,
                            &[],
                            &[Rect {
                                x: b.x - PITCH,
                                y: b.y - PITCH,
                                width: b.width + 2.0 * PITCH,
                                height: b.height + 2.0 * PITCH,
                            }],
                        )
                })
            {
                break;
            }
            paths.push(points);
        }
        if paths.len() == group.len() {
            for ((i, _, _), points) in group.into_iter().zip(paths) {
                routed.get_mut(i).ok_or_else(missing)?.points = points;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirrored_targets_get_mirrored_ports_and_bends() -> Result<()> {
        for form in [
            Form::Rect,
            Form::Round,
            Form::Slanted,
            Form::Circle,
            Form::Ellipse,
        ] {
            let b = Rect {
                x: 0.0,
                y: 0.0,
                width: 192.0,
                height: if form == Form::Circle { 192.0 } else { 96.0 },
            };
            let shape = Outline {
                form,
                foot: false,
                tab: false,
            };
            for n in 2..=9 {
                let end = |i| Point {
                    x: b.cx() + (f64::from(i) - f64::from(n - 1) / 2.0) * 200.0,
                    y: b.bottom() + 150.0,
                };
                let mut last: Option<f64> = None;
                for i in 0..n {
                    let p = route(shape, b, i, n, end(i));
                    let q = route(shape, b, n - 1 - i, n, end(n - 1 - i));
                    assert_eq!(
                        p.len(),
                        if (end(i).x - b.cx()).abs() < 0.01 {
                            2
                        } else {
                            4
                        }
                    );
                    let start = p.first().ok_or_else(|| invalid("missing fan port"))?;
                    for (a, m) in p.iter().zip(q) {
                        assert!((a.x + m.x - 2.0 * b.cx()).abs() < 0.5 && (a.y - m.y).abs() < 0.5);
                    }
                    if let Some(x) = last {
                        assert!((start.x - x - (b.width - 32.0) / f64::from(n)).abs() < 0.01);
                    }
                    last = Some(start.x);
                    if matches!(form, Form::Circle | Form::Ellipse) {
                        assert!(
                            (((start.x - b.cx()) / (b.width / 2.0)).powi(2)
                                + ((start.y - b.cy()) / (b.height / 2.0)).powi(2)
                                - 1.0)
                                .abs()
                                < 1e-6
                        );
                    } else {
                        assert!((start.y - b.bottom()).abs() < 0.01);
                    }
                }
            }
        }
        Ok(())
    }
    #[test]
    fn occupied_corridors_keep_the_whole_router_fan() -> Result<()> {
        use serde_json::json;
        let p = |x, y| Point { x, y };
        let rect = |cx: f64, y| Rect {
            x: cx - 32.0,
            y,
            width: 64.0,
            height: 32.0,
        };
        for scene in ["adjacent", "shared", "obstructed"] {
            let adjacent = scene == "adjacent";
            let left = if adjacent { 200.0 } else { -100.0 };
            let right = if adjacent { 300.0 } else { 196.0 };
            let mut boxes = vec![rect(32.0, 0.0), rect(left, 180.0), rect(right, 180.0)];
            let mut ends = vec![(0, 1), (0, 2)];
            let mut paths = vec![
                vec![p(24.0, 32.0), p(24.0, 90.0), p(left, 90.0), p(left, 180.0)],
                vec![
                    p(40.0, 32.0),
                    p(40.0, 80.0),
                    p(right, 80.0),
                    p(right, 180.0),
                ],
            ];
            if adjacent {
                boxes.extend([rect(132.0, 0.0), rect(400.0, 180.0), rect(500.0, 180.0)]);
                ends.extend([(3, 4), (3, 5)]);
                paths.extend([
                    vec![
                        p(140.0, 0.0),
                        p(140.0, -16.0),
                        p(400.0, -16.0),
                        p(400.0, 180.0),
                    ],
                    vec![
                        p(124.0, 0.0),
                        p(124.0, -32.0),
                        p(500.0, -32.0),
                        p(500.0, 180.0),
                    ],
                ]);
            } else if scene == "shared" {
                boxes.push(rect(132.0, 0.0));
                ends.push((3, 2));
                paths.push(vec![
                    p(140.0, 32.0),
                    p(140.0, 48.0),
                    p(204.0, 48.0),
                    p(204.0, 180.0),
                ]);
            } else {
                boxes.push(rect(132.0, 32.0));
            }
            let nodes: Vec<_> = (0..boxes.len()).map(|i| json!({"id":i.to_string(),"label":"Claim", "data":{"kind":"goal","statement":"Claim"}})).collect();
            let edges: Vec<_> = ends.iter().enumerate().map(|(i,(a,b))| json!({"id":format!("e{i}"),"from":a.to_string(),"to":b.to_string(),"relation":"supported_by"})).collect();
            let view = serde_json::from_value(json!({"id":"test","title":"Test","description":"Fan corridor","layout":{"kind":"assurance_case"},"nodes":nodes,"edges":edges})).map_err(|e| invalid(e.to_string()))?;
            let mut routed: Vec<_> = paths
                .iter()
                .map(|points| Routed {
                    points: points.clone(),
                    labels: vec![],
                })
                .collect();
            apply(&view, &boxes, &mut routed)?;
            for (i, (edge, original)) in routed.iter().zip(paths).enumerate() {
                if adjacent && i < 2 {
                    assert_ne!(edge.points, original);
                } else {
                    assert_eq!(edge.points, original, "{scene}: partial replacement");
                }
                for prior in routed.iter().take(i) {
                    assert!(
                        clear(&edge.points, &[&prior.points], &[])
                            && !crosses(&edge.points, &prior.points),
                        "{scene}: routes meet"
                    );
                }
            }
        }
        Ok(())
    }

    #[derive(serde::Deserialize)]
    struct Geometry {
        nodes: Vec<BoxRecord>,
        paths: Vec<PathRecord>,
    }
    #[derive(serde::Deserialize)]
    struct BoxRecord {
        id: String,
        bounds: Origin,
    }
    #[derive(serde::Deserialize, Copy, Clone)]
    struct Origin {
        x: f64,
        y: f64,
    }
    #[derive(serde::Deserialize)]
    struct PathRecord {
        id: String,
        data: Line,
    }
    #[derive(serde::Deserialize)]
    struct Line {
        points: Vec<Origin>,
    }

    fn check_view(view: &View, g: &Geometry) -> std::result::Result<(), String> {
        let mut fan = Vec::new();
        for node in &view.nodes {
            fan.clear();
            for edge in view
                .edges
                .iter()
                .filter(|e| e.from == node.id && e.relation == Relation::SupportedBy)
            {
                let target = g
                    .nodes
                    .iter()
                    .find(|n| n.id == edge.to)
                    .ok_or_else(|| edge.to.clone())?;
                let line = g
                    .paths
                    .iter()
                    .find(|p| p.id == edge.id)
                    .ok_or_else(|| edge.id.clone())?;
                fan.push((target.bounds, &line.data.points));
            }
            let [(first, _), _, ..] = fan.as_slice() else {
                continue;
            };
            if fan.iter().any(|(b, _)| (b.y - first.y).abs() > 0.01) {
                continue;
            }
            fan.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
            let mut ports = Vec::new();
            let mut runs: Vec<(Origin, Origin)> = Vec::new();
            for (_, points) in &fan {
                let Some(start) = points.first() else {
                    return Err(node.id.clone());
                };
                assert!(matches!(points.len(), 2 | 4), "{} {}", view.id, node.id);
                ports.push(start.x);
                let segments = || points.iter().copied().zip(points.iter().copied().skip(1));
                for (a, b) in segments() {
                    for &(c, d) in &runs {
                        let apart = |a: f64, b: f64, c: f64, d: f64| {
                            a.max(b) < c.min(d) || c.max(d) < a.min(b)
                        };
                        assert!(
                            apart(a.x, b.x, c.x, d.x) || apart(a.y, b.y, c.y, d.y),
                            "{} {}",
                            view.id,
                            node.id
                        );
                    }
                }
                runs.extend(segments());
            }
            assert!(
                ports.windows(2).all(|w| matches!(w,[a,b] if b-a>=11.99)),
                "{} {} {ports:?}",
                view.id,
                node.id
            );
            assert!(
                ports
                    .windows(3)
                    .all(|w| matches!(w,[a,b,c] if (c-2.0*b+a).abs()<=0.5)),
                "{} {} {ports:?}",
                view.id,
                node.id
            );
        }
        Ok(())
    }
    #[test]
    fn authored_case_fans_use_distinct_ordered_ports_and_nested_tracks()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        use crate::diagram::{Layout, canvas, decode, draw};
        use regen_core::{NeverCancel, contracts::Limits};
        fn fences(page: &str) -> impl Iterator<Item = &str> {
            page.split("```regen-diagram\n")
                .skip(1)
                .filter_map(|s| s.split_once("\n```").map(|(body, _)| body))
        }
        let limits = Limits::bounded();
        for source in fences(include_str!("../../../../../docs/qualification.md"))
            .chain(fences(include_str!(
                "../../../../../docs/assurance-cases.md"
            )))
            .chain([
                include_str!("../../../../../examples/diagrams/graph/assurance-case.json"),
                include_str!("../../../../../examples/diagrams/graph/assurance-case-complete.json"),
            ])
        {
            let book = decode(source.as_bytes(), &limits, &NeverCancel)?;
            for view in book
                .views
                .iter()
                .filter(|v| matches!(v.layout, Layout::AssuranceCase {}))
            {
                let drawing = draw(
                    view,
                    "fan",
                    &limits,
                    &NeverCancel,
                    canvas::DrawMode::INTERACTIVE,
                )?;
                check_view(view, &serde_json::from_value(drawing.geometry)?)?;
            }
        }
        Ok(())
    }
}
