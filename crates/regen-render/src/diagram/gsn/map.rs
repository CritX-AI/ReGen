// SPDX-License-Identifier: Apache-2.0
//! One SVG over the admitted projection. A spanning tree allocates space only:
//! shared targets keep all their incoming routes, including nonroot away links.
use super::super::{
    Book, Edge, Node, Relation, View, assurance,
    canvas::{Canvas, Form, Point, Rect, Side},
    case_outline::Confidence,
    html, palette,
    text::{self, Text},
};
mod layout;
use super::bad;
use regen_core::{Cancellation, Result};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

struct Item<'a> {
    case: &'a str,
    node: &'a Node,
    view: &'a View,
    inspect: &'a str,
    colors: &'a palette::ViewColors,
    parent: Option<&'a str>,
    product: Option<&'a str>,
    area: Rect,
    branch: Rect,
    children: Vec<&'a str>,
    beside: Option<Side>,
    row: f64,
}

type Items<'a> = BTreeMap<&'a str, Item<'a>>;
fn missing() -> regen_core::Error {
    bad("unresolved case map reference")
}

struct Link<'a> {
    from: &'a str,
    to: &'a str,
    edge: Option<(&'a View, &'a Edge)>,
    kind: &'static str,
}

impl<'a> Link<'a> {
    fn challenge(&self) -> bool {
        self.kind == "challenges"
    }
    fn ends(&self) -> (&'a str, &'a str) {
        if self.challenge() {
            (self.to, self.from)
        } else {
            (self.from, self.to)
        }
    }
}

// View names and child references are produced by Book::draw, never supplied
// by a diagram author. Only the first view of a case introduces a product.
fn collect<'a>(
    book: &'a Book,
    colors: &'a palette::CompiledPalette,
    points: &'a Confidence,
) -> Result<(Items<'a>, Vec<Link<'a>>)> {
    let mut items = Items::new();
    let mut links = Vec::new();
    let mut heads = BTreeMap::new();
    let mut anchors = BTreeMap::new();
    for view in &book.views {
        let head = view.nodes.first().ok_or_else(missing)?.id.as_str();
        heads.insert(view.id.as_str(), head);
        anchors.entry(head).or_insert(view.id.as_str());
    }
    for (view, paints) in book.views.iter().zip(&colors.views) {
        let (case, part) = view.id.rsplit_once("-v").ok_or_else(missing)?;
        for (index, node) in view.nodes.iter().enumerate() {
            if items.contains_key(node.id.as_str()) {
                continue;
            }
            let (natural, mut height) = assurance::size(node, &node.id, 192.0);
            let width = natural.max(text::width(&node.id, 9.0) * 1.1 + 96.0);
            if assurance::outline(node).is_some_and(|o| o.form == Form::Circle) {
                // Keep the body square without consuming a claim point's foot strip.
                height += width - natural;
            }
            let area = Rect {
                x: 0.0,
                y: 0.0,
                width,
                height,
            };
            let product = (part == "1" && index == 0).then_some(case);
            items.insert(
                &node.id,
                Item {
                    case,
                    node,
                    view,
                    inspect: anchors.get(node.id.as_str()).copied().unwrap_or(&view.id),
                    colors: paints,
                    parent: None,
                    product,
                    area,
                    branch: area,
                    children: Vec::new(),
                    beside: None,
                    row: height,
                },
            );
            if let Some(child) = node.child.as_deref() {
                let to = *heads.get(child).ok_or_else(missing)?;
                if node.id != to {
                    let kind = if node.data.case().is_some_and(|c| c.claim_point.is_some()) {
                        "confidence"
                    } else {
                        "join"
                    };
                    links.push(Link {
                        from: &node.id,
                        to,
                        edge: None,
                        kind,
                    });
                }
            }
        }
        for edge in &view.edges {
            let kind = match edge.relation {
                Relation::SupportedBy => "supported_by",
                Relation::InContextOf => "in_context_of",
                Relation::Challenges => {
                    // A developed counterclaim may have its own view before
                    // the objection. Prefer open over defeated over answered.
                    let item = items.get_mut(edge.from.as_str()).ok_or_else(missing)?;
                    let defeated = item.node.data.case().is_some_and(|c| c.defeated);
                    let mark = |v| Canvas::challenge_mark(v, item.node, defeated);
                    if mark(item.view).is_none() || mark(view) == Some("Open challenge") {
                        item.view = view;
                        item.colors = paints;
                    }
                    "challenges"
                }
                _ => return Err(missing()),
            };
            links.push(Link {
                from: &edge.from,
                to: &edge.to,
                edge: Some((view, edge)),
                kind,
            });
            if let Some((_, goal)) = points.get(&edge.id) {
                links.push(Link {
                    from: &edge.id,
                    to: goal,
                    edge: None,
                    kind: "confidence",
                });
            }
        }
    }
    Ok((items, links))
}

const GAP: f64 = 48.0;
const BAND: f64 = 176.0;

// The same tracks serve the departure below one shelf and the entrance
// above the next. Keep even a long away link off a wrapped support bus.
struct Track {
    clearance: f64,
    rail: f64,
}
const SUPPORT: Track = Track {
    clearance: GAP / 2.0,
    rail: 12.0,
};
const QUALIFIER: Track = Track {
    clearance: 16.0,
    rail: 6.0,
};
const JOIN: Track = Track {
    clearance: 32.0,
    rail: 18.0,
};

impl Item<'_> {
    fn port(&self, side: Side) -> Result<Point> {
        self.offset_port(side, 0.0)
    }

    fn offset_port(&self, side: Side, offset: f64) -> Result<Point> {
        let r = self.area;
        let point = match side {
            Side::Bottom => Point {
                x: r.cx(),
                y: r.bottom(),
            },
            Side::Top => Point {
                x: r.cx() + offset,
                y: r.y,
            },
            Side::Left => Point {
                x: r.x,
                y: r.cy() + offset,
            },
            Side::Right => Point {
                x: r.right(),
                y: r.cy() + offset,
            },
        };
        Ok(assurance::project(
            assurance::outline(self.node).ok_or_else(missing)?,
            r,
            side,
            point,
        ))
    }
}

// Only a placement-tree edge can assume an unobstructed row or side rail.
fn direct(path: &mut Vec<Point>, owner: &Item<'_>, child: &Item<'_>, support: bool) -> Result<()> {
    if let Some(side) = child.beside {
        let reach = owner.area.height / 4.0;
        let a = owner.offset_port(
            side,
            (child.area.cy() - owner.area.cy()).clamp(-reach, reach),
        )?;
        let b = child.port(if side == Side::Left {
            Side::Right
        } else {
            Side::Left
        })?;
        // A projected port on a large circle can be well inside its box.
        let x = if side == Side::Left {
            owner.area.x - GAP / 2.0
        } else {
            owner.area.right() + GAP / 2.0
        };
        path.extend([a, Point { x, y: a.y }, Point { x, y: b.y }, b]);
    } else {
        // Only support shares the bottom stem. Overflow qualifiers leave
        // laterally and run on a separate channel, even across wrapped rows.
        let (x, track) = if support {
            let a = owner.port(Side::Bottom)?;
            path.push(a);
            (a.x, SUPPORT)
        } else {
            let (side, x) = if child.area.cx() < owner.area.cx() {
                (Side::Left, owner.area.x - 8.0)
            } else {
                (Side::Right, owner.area.right() + 8.0)
            };
            let a = owner.offset_port(side, owner.area.height / 3.0)?;
            path.extend([a, Point { x, y: a.y }]);
            (x, QUALIFIER)
        };
        let b = child.offset_port(Side::Top, if support { 0.0 } else { 16.0 })?;
        let y = owner.branch.y + owner.row + GAP - track.clearance;
        path.push(Point { x, y });
        let entry = child.branch.y - track.clearance;
        if entry > y + 0.01 {
            let x = owner.branch.x + track.rail;
            path.extend([Point { x, y }, Point { x, y: entry }]);
        }
        path.extend([Point { x: b.x, y: entry }, b]);
    }
    Ok(())
}

// Each branch has a clear horizontal channel just above it. Walk up the
// placement tree on the outside rails to a common channel. Flanks share
// their owner's row. Without a local destination, exit above the case.
fn lift<'a>(
    path: &mut Vec<Point>,
    items: &'a Items<'a>,
    mut item: &'a Item<'a>,
    other: Option<&Item<'_>>,
    start: Point,
) -> Result<()> {
    let track = if other.is_some() { QUALIFIER } else { JOIN };
    path.push(start);
    let mut x = start.x;
    loop {
        let y = item.branch.y - track.clearance;
        path.push(Point { x, y });
        if item.parent.is_none() || other.is_some_and(|o| item.branch.intersects(o.area)) {
            break;
        }
        let parent = items
            .get(item.parent.ok_or_else(missing)?)
            .ok_or_else(missing)?;
        x = parent.branch.x + track.rail;
        path.push(Point { x, y });
        if other.is_some_and(|o| parent.branch.intersects(o.area) && parent.node.id != o.node.id) {
            break;
        }
        item = parent;
    }
    Ok(())
}

fn row<'a>(items: &'a Items<'a>, mut item: &'a Item<'a>) -> Result<&'a Item<'a>> {
    while item.beside.is_some() {
        item = items
            .get(item.parent.ok_or_else(missing)?)
            .ok_or_else(missing)?;
    }
    Ok(item)
}

fn cross(
    path: &mut Vec<Point>,
    items: &Items<'_>,
    owner: &Item<'_>,
    child: &Item<'_>,
    anchor: Option<Point>,
) -> Result<()> {
    let (a, b) = (row(items, owner)?, row(items, child)?);
    let start = if let Some(point) = anchor {
        if point.y < owner.area.y {
            // Meet a vertical relation at right angles, not along its shaft.
            path.push(point);
            Point {
                x: point.x + 16.0,
                y: point.y,
            }
        } else {
            point
        }
    } else {
        owner.offset_port(Side::Top, 16.0)?
    };
    lift(path, items, a, Some(b), start)?;
    let turn = path.len();
    lift(path, items, b, Some(a), child.offset_port(Side::Top, 16.0)?)?;
    path.get_mut(turn..).ok_or_else(missing)?.reverse();
    Ok(())
}

// Leave below the source row. Each enclosing branch has an empty bottom
// margin and an outside gutter, even when siblings wrap onto another row.
fn descend<'a>(
    path: &mut Vec<Point>,
    items: &'a Items<'a>,
    mut item: &'a Item<'a>,
    until: Option<&str>,
) -> Result<()> {
    let track = if until.is_some() { SUPPORT } else { JOIN };
    let a = item.port(Side::Bottom)?;
    let mut y = item.branch.y + item.row + GAP - track.clearance;
    path.extend([a, Point { x: a.x, y }]);
    loop {
        let x = if a.x < item.branch.cx() {
            item.branch.x + track.rail
        } else {
            item.branch.right() - track.rail
        };
        let bottom = item.branch.bottom() - track.clearance;
        if bottom > y + 0.01 {
            path.extend([Point { x, y }, Point { x, y: bottom }]);
            y = bottom;
        }
        if item.parent == until {
            break;
        }
        let Some(parent) = item.parent else { break };
        item = items.get(parent).ok_or_else(missing)?;
    }
    Ok(())
}

fn shared_support(
    path: &mut Vec<Point>,
    items: &Items<'_>,
    source: &Item<'_>,
    target: &Item<'_>,
) -> Result<()> {
    descend(path, items, source, target.parent)?;
    let parent = items
        .get(target.parent.ok_or_else(missing)?)
        .ok_or_else(missing)?;
    let entry = target.branch.y - SUPPORT.clearance;
    let y = path.last().ok_or_else(missing)?.y;
    if (y - entry).abs() > 0.01 {
        let x = parent.branch.right() - SUPPORT.rail;
        path.extend([Point { x, y }, Point { x, y: entry }]);
    }
    let b = target.port(Side::Top)?;
    path.extend([Point { x: b.x, y: entry }, b]);
    Ok(())
}

// The horizontal channels between case bands meet at the outside of the
// drawing. Enter beside the heading, then follow the target's local gutters.
fn join(
    path: &mut Vec<Point>,
    items: &Items<'_>,
    map: &layout::Map<'_>,
    source: &Item<'_>,
    target: &Item<'_>,
    lane: f64,
) -> Result<()> {
    let source_frame = map.frames.get(source.case).ok_or_else(missing)?;
    let target_frame = map.frames.get(target.case).ok_or_else(missing)?;
    let (from, to) = (source_frame.zone, target_frame.zone);
    path.clear();
    descend(path, items, source, None)?;
    for p in path.iter_mut() {
        p.x += source_frame.dx;
        p.y += from.y + BAND;
    }
    let start = path.last().ok_or_else(missing)?.x;
    let y = from.bottom() + lane;
    path.push(Point { x: start, y });
    let entry = to.y - GAP + lane;
    let via = if entry > y + 0.01 {
        let x = if start.midpoint(to.cx()) < map.width / 2.0 {
            lane
        } else {
            map.width - lane
        };
        path.extend([Point { x, y }, Point { x, y: entry }]);
        x
    } else {
        start
    };
    let x = if via < to.cx() {
        to.x + 12.0
    } else {
        to.right() - 12.0
    };
    path.extend([
        Point { x, y: entry },
        Point {
            x,
            y: to.y + BAND + GAP - JOIN.clearance,
        },
    ]);
    let turn = path.len();
    lift(
        path,
        items,
        row(items, target)?,
        None,
        target.offset_port(Side::Top, -16.0)?,
    )?;
    let tail = path.get_mut(turn..).ok_or_else(missing)?;
    tail.reverse();
    for p in tail {
        p.x += target_frame.dx;
        p.y += to.y + BAND;
    }
    Ok(())
}

// Keep a relation's attachment in the clear strip next to its endpoint,
// even if the last leg spans several columns or passes through a product band.
fn attachment(path: &[Point], area: Rect) -> Result<Point> {
    let [.., bend, end] = path else {
        return Err(missing());
    };
    Ok(if (bend.x - end.x).abs() < 0.01 {
        Point {
            x: end.x,
            y: area.y - 12.0,
        }
    } else {
        Point {
            x: if bend.x < end.x {
                area.x - 12.0
            } else {
                area.right() + 12.0
            },
            y: end.y,
        }
    })
}

fn numbers(out: &mut Text, values: &[f64]) -> Result<()> {
    for (i, &v) in values.iter().enumerate() {
        if i != 0 {
            out.raw(" ")?;
        }
        out.number(v)?;
    }
    Ok(())
}

fn attributes(out: &mut Text, values: &[(&str, f64)]) -> Result<()> {
    for &(key, value) in values {
        out.raw(" ")?;
        out.raw(key)?;
        out.raw("=\"")?;
        out.number(value)?;
        out.raw("\"")?;
    }
    Ok(())
}

#[derive(Default)]
struct Route<'a> {
    anchors: BTreeMap<&'a str, (&'a Item<'a>, Point)>,
    path: Vec<Point>,
}

impl<'a> Route<'a> {
    fn draw(&mut self, items: &'a Items<'a>, link: &Link<'a>) -> Result<Point> {
        let (parent, child) = link.ends();
        let target = items.get(child).ok_or_else(missing)?;
        self.path.clear();
        if let Some(owner) = items.get(parent) {
            if target.parent == Some(parent) {
                direct(&mut self.path, owner, target, link.kind == "supported_by")?;
            } else if link.kind == "supported_by"
                && target
                    .parent
                    .and_then(|id| items.get(id))
                    .is_some_and(|p| p.product.is_some())
                && target.branch.y > owner.branch.bottom() - 0.01
            {
                shared_support(&mut self.path, items, owner, target)?;
            } else {
                cross(&mut self.path, items, owner, target, None)?;
            }
        } else {
            let &(owner, point) = self.anchors.get(parent).ok_or_else(missing)?;
            cross(&mut self.path, items, owner, target, Some(point))?;
        }
        let middle = attachment(&self.path, target.area)?;
        if let Some((_, edge)) = link.edge {
            self.anchors.insert(&edge.id, (target, middle));
        }
        if link.challenge() {
            self.path.reverse();
        }
        Ok(middle)
    }

    fn write(&self, out: &mut Text, dx: f64, dy: f64) -> Result<()> {
        for (i, point) in self.path.iter().enumerate() {
            out.raw(if i == 0 { "M" } else { " L" })?;
            numbers(out, &[point.x + dx, point.y + dy])?;
        }
        Ok(())
    }
}

fn paths(
    out: &mut Text,
    items: &Items<'_>,
    map: &layout::Map<'_>,
    links: &[Link<'_>],
    cancel: &dyn Cancellation,
) -> Result<()> {
    // Attach objections and confidence arguments to the last leg of the
    // named relation, even when it is itself a challenge. A pass without a
    // resolved route cannot make progress.
    let mut pending = VecDeque::from_iter(links);
    let channels = links
        .iter()
        .filter(|l| l.kind == "join")
        .fold(1.0, |n, _| n + 1.0);
    let pitch = (GAP - 8.0) / channels;
    let mut lane = 4.0;
    let mut whole = Route::default();
    let frames = &map.frames;
    let linked = frames.len() > 1;
    let mut deferred = 0;
    while let Some(link) = pending.pop_front() {
        crate::check(cancel)?;
        let (parent, child) = link.ends();
        if !items.contains_key(parent) && !whole.anchors.contains_key(parent) {
            pending.push_back(link);
            deferred += 1;
            if deferred >= pending.len() {
                return Err(missing());
            }
            continue;
        }
        deferred = 0;
        let (from, to, kind) = (link.from, link.to, link.kind);
        let target = items.get(child).ok_or_else(missing)?;
        let case = target.case;
        let frame = frames.get(case).ok_or_else(missing)?;
        let (dx, dy, middle) = if kind == "join" {
            let source = items.get(parent).ok_or_else(missing)?;
            lane += pitch;
            join(&mut whole.path, items, map, source, target, lane)?;
            (0.0, 0.0, None)
        } else {
            (
                frame.dx,
                frame.zone.y + BAND,
                Some(whole.draw(items, link)?),
            )
        };
        let (address, href, label) = if let Some((view, edge)) = link.edge {
            (
                format!("edge-{}", edge.id),
                format!("argument-view-{}-edge-{}", view.id, edge.id),
                html::relation_type(edge),
            )
        } else {
            (
                format!("{kind}-{from}"),
                format!("argument-map-node-{to}"),
                if kind == "join" {
                    "Developed in"
                } else {
                    "Confidence"
                },
            )
        };
        let marker = match kind {
            "in_context_of" => "hollow",
            "challenges" => "open",
            _ => "solid",
        };
        out.raw(&format!(r##"<a id="argument-map-{address}" data-map-link="{kind}" data-from="{from}" data-to="{to}" href="#{href}""##))?;
        if kind != "join" {
            out.raw(&format!(r#" data-map-owner="{case}""#))?;
        }
        out.raw(&format!(
            r#" aria-label="{from}: {label} {to}"><title>{from}: {label} {to}</title><path d=""#
        ))?;
        whole.write(out, dx, dy)?;
        if linked && middle.is_some() {
            out.raw("\" data-local-d=\"")?;
            whole.write(out, 0.0, 0.0)?;
        }
        out.raw(&format!(r#"" marker-end="url(#map-{marker})"/>"#))?;
        if let Some(p) = middle
            && link.edge.is_some_and(|(_, e)| e.defeated)
        {
            out.raw(r#"<path class="rgd-gsn-defeat" d="M"#)?;
            numbers(out, &[p.x + dx - 8.0, p.y + dy - 8.0])?;
            if linked {
                out.raw(" l16 16 m-16 0 l16 -16\" data-local-d=\"M")?;
                numbers(out, &[p.x - 8.0, p.y - 8.0])?;
            }
            out.raw(" l16 16 m-16 0 l16 -16\"/>")?;
        }
        out.raw("</a>")?;
    }
    Ok(())
}

fn heading(out: &mut Text, r: Rect, product: &str, linked: bool) -> Result<()> {
    let size = ((r.width - GAP * 2.0) * 36.0 / text::width(product, 36.0)).min(104.0);
    if linked {
        out.raw(&format!(r##"<a id="argument-map-case-{product}" data-map-heading="{product}" href="#argument-map-case-{product}" aria-label="Open case {product}"><title>Open case {product}</title><rect"##))?;
        attributes(
            out,
            &[
                ("x", r.x + 16.0),
                ("y", r.y + 16.0),
                ("width", r.width - 32.0),
                ("height", BAND - 32.0),
            ],
        )?;
        out.raw("/>")?;
    }
    out.raw(r#"<text class="rgd-map-product""#)?;
    attributes(
        out,
        &[
            ("x", r.cx()),
            ("y", r.y + BAND / 2.0 + size * 0.32),
            ("font-size", size),
        ],
    )?;
    out.raw(&format!(r#" text-anchor="middle">{product}</text>"#))?;
    if linked {
        out.raw("</a>")?;
    }
    Ok(())
}

fn zones(
    out: &mut Text,
    items: &Items<'_>,
    frames: &BTreeMap<&str, layout::Frame>,
    order: &[&str],
    links: &[Link<'_>],
) -> Result<()> {
    let mut children = BTreeMap::<_, BTreeSet<_>>::new();
    for join in links.iter().filter(|link| link.kind == "join") {
        let parent = items.get(join.from).ok_or_else(missing)?.case;
        children
            .entry(parent)
            .or_default()
            .insert(items.get(join.to).ok_or_else(missing)?.case);
    }
    for id in order {
        let item = items.get(id).ok_or_else(missing)?;
        let Some(product) = item.product else {
            continue;
        };
        let r = frames.get(product).ok_or_else(missing)?.zone;
        out.raw(&format!(
            r#"<rect class="rgd-map-zone" data-map-case="{product}" data-map-root="{id}""#
        ))?;
        if frames.len() > 1 {
            let frame = item.branch;
            out.raw(" data-map-world=\"0 0 ")?;
            numbers(out, &[frame.width, frame.bottom()])?;
            out.raw("\" data-map-children=\"")?;
            for (index, child) in children.get(product).into_iter().flatten().enumerate() {
                if index != 0 {
                    out.raw(" ")?;
                }
                out.raw(child)?;
            }
            out.raw("\"")?;
        }
        attributes(
            out,
            &[
                ("x", r.x + 8.0),
                ("y", r.y + 8.0),
                ("width", r.width - 16.0),
                ("height", r.height - 16.0),
            ],
        )?;
        out.raw("/>")?;
    }
    Ok(())
}

// The isolated overview already names the case. Show the local part of
// Book::identity, reserving room for slanted edges, tabs and foot marks.
fn overview_tag(out: &mut Text, item: &Item<'_>) -> Result<()> {
    let (_, tag) = item.node.id.split_once([':', '.']).ok_or_else(missing)?;
    let mut r = assurance::body(
        assurance::outline(item.node).ok_or_else(missing)?,
        item.area,
    );
    if item.node.data.case().is_some_and(|c| c.module.is_some()) {
        r.height -= assurance::BAND;
    }
    let size = (r.width * 0.68 * 36.0 / text::width(tag, 36.0))
        .min(r.height * 0.45)
        .min(52.0);
    out.raw(r#"<text class="rgd-map-id" aria-hidden="true" text-anchor="middle""#)?;
    attributes(
        out,
        &[
            ("x", r.width / 2.0),
            ("y", r.cy() - item.area.y + size * 0.32),
            ("font-size", size),
        ],
    )?;
    out.raw(&format!(">{tag}</text>"))
}

pub(in super::super) fn render(
    mut out: Text,
    book: &Book,
    colors: &palette::CompiledPalette,
    points: &Confidence,
    cancel: &dyn Cancellation,
) -> Result<Text> {
    let (mut items, links) = collect(book, colors, points)?;
    let root = book
        .views
        .first()
        .and_then(|v| v.nodes.first())
        .ok_or_else(missing)?
        .id
        .as_str();
    let map = layout::arrange(&mut items, &links, root)?;
    let frames = &map.frames;
    let (width, height) = (map.width, map.height);
    let linked = frames.len() > 1;
    out.raw(r#"<section class="rgd-map" id="argument-map" aria-label="Argument map"><div class="rgd-map-bar"><strong>"#)?;
    out.content(&book.title)?;
    out.raw(&format!(r#"</strong><span>{} nodes, {} relations</span></div><div class="rgd-map-scroll" role="region" tabindex="0" aria-label="Whole argument"><svg xmlns="http://www.w3.org/2000/svg" class="rgd-svg" role="group" aria-label="Argument map" viewBox="0 0 "#, items.len(), links.iter().filter(|l| l.edge.is_some()).count()))?;
    numbers(&mut out, &[width, height])?;
    out.raw("\"")?;
    attributes(&mut out, &[("width", width), ("height", height)])?;
    out.raw(">")?;
    out.raw(r#"<defs><marker id="map-solid" markerWidth="10" markerHeight="10" refX="8" refY="4" orient="auto" markerUnits="userSpaceOnUse"><path d="M0 0L8 4L0 8Z" fill="context-stroke"/></marker><marker id="map-hollow" markerWidth="10" markerHeight="10" refX="8" refY="4" orient="auto" markerUnits="userSpaceOnUse"><path d="M0 0L8 4L0 8Z" fill="var(--rgd-paper)" stroke="context-stroke"/></marker><marker id="map-open" markerWidth="10" markerHeight="10" refX="8" refY="4" orient="auto" markerUnits="userSpaceOnUse"><path d="M0 0L8 4L0 8" fill="none" stroke="context-stroke"/></marker></defs>"#)?;
    zones(&mut out, &items, frames, &map.order, &links)?;
    paths(&mut out, &items, &map, &links, cancel)?;
    for id in map.order {
        let item = items.get(id).ok_or_else(missing)?;
        let Rect {
            x,
            y,
            width,
            height,
        } = item.area;
        let frame = frames.get(item.case).ok_or_else(missing)?;
        if let Some(product) = item.product {
            heading(&mut out, frame.zone, product, linked)?;
        }
        out.raw(&format!(
            r#"<g id="argument-map-node-{id}" data-map-owner="{}""#,
            item.case
        ))?;
        if linked {
            out.raw(" data-local-box=\"")?;
            numbers(&mut out, &[x, y, width, height])?;
            out.raw("\"")?;
        }
        let (x, y) = (x + frame.dx, y + frame.zone.y + BAND);
        out.raw(" data-map-box=\"")?;
        numbers(&mut out, &[x, y, width, height])?;
        out.raw("\" transform=\"translate(")?;
        numbers(&mut out, &[x, y])?;
        out.raw(")\">")?;
        let prefix = format!("argument-view-{}", item.inspect);
        out = Canvas::case_symbol(
            out,
            item.view,
            &prefix,
            item.colors,
            item.node,
            Rect {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
            cancel,
        )?;
        if linked {
            overview_tag(&mut out, item)?;
        }
        out.raw("</g>")?;
    }
    out.raw("</svg></div></section>")?;
    Ok(out)
}
