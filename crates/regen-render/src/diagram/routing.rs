// SPDX-License-Identifier: Apache-2.0
//! Deterministic visibility-grid routing. A route that cannot meet clearance is refused,
//! never drawn through a box or silently removed. Crossings are explicit bridge hops.
use super::{canvas::*, text};
use regen_core::Result;
use serde_json::json;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
};

/// Search weights. Lengths cost four units per pixel, so a turn of 480 is worth a
/// 120-pixel detour: a route bends only when staying straight is much longer.
#[derive(Clone, Copy)]
pub(super) struct Style {
    /// Straight run that leaves and enters every port.
    pub lead: f64,
    pub turn: u64,
    pub crossing: u64,
    /// Crossing the border of a group frame. Zero ignores frames.
    pub wall: u64,
    /// Route the shortest relations first, so long ones yield to them.
    pub shortest_first: bool,
    /// Count the bends at both leads and search toward the goal.
    pub guided: bool,
}
impl Style {
    /// Structured and spatial families keep their established routes.
    pub const ESTABLISHED: Self = Self {
        lead: 32.0,
        turn: 32,
        crossing: 120,
        wall: 0,
        shortest_first: false,
        guided: false,
    };
    pub const GRAPH: Self = Self {
        lead: 16.0,
        turn: 480,
        crossing: 720,
        wall: 200,
        shortest_first: true,
        guided: true,
    };
}
/// Everything a route may not enter (`placements`, `obstacles`) or should
/// cross as rarely as possible (`walls`, the frames of groups).
pub(super) struct Scene<'a> {
    pub placements: &'a [Placed<'a>],
    pub obstacles: &'a [Rect],
    pub walls: &'a [Rect],
    pub width: f64,
    pub height: f64,
    pub style: Style,
    /// Last resort for content that has no clean solution: a relation keeps
    /// its ends and is drawn even where it cannot keep every clearance, and a
    /// label takes its relation's middle. The view is drawn, never refused.
    pub relaxed: bool,
}
/// One routed relation: its corner points and the labels placed on it.
#[derive(Clone)]
pub(super) struct Routed {
    pub points: Vec<Point>,
    pub labels: Vec<(String, Rect)>,
}
#[derive(Clone)]
pub(super) struct Solution {
    pub routed: Vec<Routed>,
    /// Drawing order; later routes hop over earlier ones.
    order: Vec<usize>,
}
impl Solution {
    pub fn bends(&self) -> usize {
        self.routed
            .iter()
            .map(|route| route.points.len().saturating_sub(2))
            .sum()
    }
    pub fn crossings(&self) -> usize {
        let segments: Vec<Vec<Segment>> = self
            .routed
            .iter()
            .map(|route| {
                route
                    .points
                    .windows(2)
                    .map(|p| Segment { a: p[0], b: p[1] })
                    .collect()
            })
            .collect();
        let mut count = 0;
        for (index, own) in segments.iter().enumerate() {
            for other in &segments[index + 1..] {
                count += own
                    .iter()
                    .map(|a| other.iter().filter(|b| crossing(*a, **b).is_some()).count())
                    .sum::<usize>();
            }
        }
        count
    }
    /// Move every route and label by one offset.
    pub fn shift(&mut self, dx: f64, dy: f64) {
        for route in &mut self.routed {
            for point in &mut route.points {
                point.x += dx;
                point.y += dy;
            }
            for (_, bounds) in &mut route.labels {
                bounds.x += dx;
                bounds.y += dy;
            }
        }
    }
}
/// Why a scene could not be solved, and for which relation, so a planner can
/// make room and try again instead of refusing the view.
pub(super) struct Fault {
    /// The relation index and whether its label failed to fit.
    pub route: Option<(usize, bool)>,
    pub error: regen_core::Error,
}
impl From<regen_core::Error> for Fault {
    fn from(error: regen_core::Error) -> Self {
        Self { route: None, error }
    }
}

#[derive(Clone, Copy)]
struct Segment {
    a: Point,
    b: Point,
}
impl Segment {
    fn horizontal(self) -> bool {
        (self.a.y - self.b.y).abs() < 0.01
    }
    fn length(self) -> f64 {
        (self.a.x - self.b.x).abs() + (self.a.y - self.b.y).abs()
    }
}
fn expanded(b: Rect, p: f64) -> Rect {
    Rect {
        x: b.x - p,
        y: b.y - p,
        width: b.width + 2.0 * p,
        height: b.height + 2.0 * p,
    }
}
fn crosses_box(s: Segment, b: Rect) -> bool {
    if s.horizontal() {
        s.a.y > b.y + 0.01
            && s.a.y < b.bottom() - 0.01
            && s.a.x.max(s.b.x) > b.x + 0.01
            && s.a.x.min(s.b.x) < b.right() - 0.01
    } else {
        s.a.x > b.x + 0.01
            && s.a.x < b.right() - 0.01
            && s.a.y.max(s.b.y) > b.y + 0.01
            && s.a.y.min(s.b.y) < b.bottom() - 0.01
    }
}
fn crossing(a: Segment, b: Segment) -> Option<Point> {
    if a.horizontal() == b.horizontal() {
        return None;
    }
    let (h, v) = if a.horizontal() { (a, b) } else { (b, a) };
    let p = Point { x: v.a.x, y: h.a.y };
    if p.x > h.a.x.min(h.b.x) + 0.01
        && p.x < h.a.x.max(h.b.x) - 0.01
        && p.y > v.a.y.min(v.b.y) + 0.01
        && p.y < v.a.y.max(v.b.y) - 0.01
    {
        Some(p)
    } else {
        None
    }
}
fn intersection(a: Segment, b: Segment) -> Option<Point> {
    if a.horizontal() == b.horizontal() {
        return None;
    }
    let (h, v) = if a.horizontal() { (a, b) } else { (b, a) };
    let p = Point { x: v.a.x, y: h.a.y };
    (p.x >= h.a.x.min(h.b.x) - 0.01
        && p.x <= h.a.x.max(h.b.x) + 0.01
        && p.y >= v.a.y.min(v.b.y) - 0.01
        && p.y <= v.a.y.max(v.b.y) + 0.01)
        .then_some(p)
}
fn clearance(s: Segment, previous: &[Segment]) -> Option<u64> {
    let mut penalty = 0;
    for old in previous {
        if s.horizontal() == old.horizontal() {
            let distance = if s.horizontal() {
                (s.a.y - old.a.y).abs()
            } else {
                (s.a.x - old.a.x).abs()
            };
            let overlap = if s.horizontal() {
                s.a.x.min(s.b.x) < old.a.x.max(old.b.x) - 0.01
                    && s.a.x.max(s.b.x) > old.a.x.min(old.b.x) + 0.01
            } else {
                s.a.y.min(s.b.y) < old.a.y.max(old.b.y) - 0.01
                    && s.a.y.max(s.b.y) > old.a.y.min(old.b.y) + 0.01
            };
            if distance < 11.99 && overlap {
                return None;
            }
        } else if let Some(p) = intersection(s, *old) {
            // A crossing needs a complete bridge beyond both rounded corners;
            // touching an existing endpoint is never a crossing or shared port.
            for end in [s.a, s.b, old.a, old.b] {
                if (p.x - end.x).abs() + (p.y - end.y).abs() < 16.0 {
                    return None;
                }
            }
            penalty += 120;
        }
    }
    Some(penalty)
}
pub(super) fn sides(a: Placed<'_>, b: Placed<'_>, same: bool) -> (Side, Side) {
    if same {
        return (Side::Right, Side::Top);
    }
    let dx = b.bounds.cx() - a.bounds.cx();
    let dy = b.bounds.cy() - a.bounds.cy();
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            (Side::Right, Side::Left)
        } else {
            (Side::Left, Side::Right)
        }
    } else if dy >= 0.0 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}
fn port(p: Placed<'_>, side: Side, offset: f64) -> Point {
    let b = p.bounds;
    let mut result = match side {
        Side::Left => Point {
            x: b.x,
            y: b.y + offset,
        },
        Side::Right => Point {
            x: b.right(),
            y: b.y + offset,
        },
        Side::Top => Point {
            x: b.x + offset,
            y: b.y,
        },
        Side::Bottom => Point {
            x: b.x + offset,
            y: b.bottom(),
        },
    };
    if let Shape::Case(outline) = p.shape {
        return super::assurance::project(outline, b, side, result);
    }
    if matches!(p.shape, Shape::Diamond | Shape::Merge) {
        match side {
            Side::Left => result.x = b.x + (result.y - b.cy()).abs() * b.width / b.height,
            Side::Right => result.x = b.right() - (result.y - b.cy()).abs() * b.width / b.height,
            Side::Top => result.y = b.y + (result.x - b.cx()).abs() * b.height / b.width,
            Side::Bottom => result.y = b.bottom() - (result.x - b.cx()).abs() * b.height / b.width,
        }
    }
    result
}
/// The point where a lead starts: the port itself, or for a GSN outline
/// inside its box the matching point on the box edge.
fn edge(p: &Placed<'_>, point: Point, side: Side) -> Point {
    if !matches!(p.shape, Shape::Case(_)) {
        return point;
    }
    match side {
        Side::Left => Point {
            x: p.bounds.x,
            y: point.y,
        },
        Side::Right => Point {
            x: p.bounds.right(),
            y: point.y,
        },
        Side::Top => Point {
            x: point.x,
            y: p.bounds.y,
        },
        Side::Bottom => Point {
            x: point.x,
            y: p.bounds.bottom(),
        },
    }
}
fn lead(p: Placed<'_>, point: Point, side: Side, length: f64) -> Point {
    match side {
        Side::Left => Point {
            x: p.bounds.x - length,
            y: point.y,
        },
        Side::Right => Point {
            x: p.bounds.right() + length,
            y: point.y,
        },
        Side::Top => Point {
            x: point.x,
            y: p.bounds.y - length,
        },
        Side::Bottom => Point {
            x: point.x,
            y: p.bounds.bottom() + length,
        },
    }
}
fn borders(frame: Rect) -> [Segment; 4] {
    let (a, b, c, d) = (
        Point {
            x: frame.x,
            y: frame.y,
        },
        Point {
            x: frame.right(),
            y: frame.y,
        },
        Point {
            x: frame.right(),
            y: frame.bottom(),
        },
        Point {
            x: frame.x,
            y: frame.bottom(),
        },
    );
    [
        Segment { a, b },
        Segment { a: b, b: c },
        Segment { a: d, b: c },
        Segment { a, b: d },
    ]
}
/// A blocked crossing from outside a group ends before its first entry.
/// Trim the corners before the solver places labels or reserves any tracks.
fn stop_before_frame(points: &mut Vec<Point>, frame: Rect) {
    let frame = expanded(frame, 4.);
    for (index, &[a, b]) in points.array_windows().enumerate() {
        let leg = Segment { a, b };
        if !crosses_box(leg, frame) {
            continue;
        }
        let distance = |p: Point| Segment { a: leg.a, b: p }.length();
        let Some(hit) = borders(frame)
            .into_iter()
            .filter_map(|side| intersection(leg, side))
            .min_by(|&u, &v| distance(u).total_cmp(&distance(v)))
        else {
            continue;
        };
        let reach = distance(hit);
        // A turn directly at the boundary can be removed entirely.
        points.truncate(index + 1);
        if reach > 8. || index == 0 {
            points.push(along(hit, leg.a, 8_f64.min(reach / 2.)));
        }
        break;
    }
}

/// Whether a box can be crossed by any segment of a ray from `a` along its
/// row or column: the part of `crosses_box` that does not depend on the reach.
fn spans_ray(a: Point, row: bool, b: Rect) -> bool {
    if row {
        a.y > b.y + 0.01 && a.y < b.bottom() - 0.01
    } else {
        a.x > b.x + 0.01 && a.x < b.right() - 0.01
    }
}
/// What can stop or charge a ray along one row or column of the routing grid,
/// with every part of the tests that does not depend on the ray's reach
/// already decided. Positions are along the line: x on a row, y on a column.
/// The remaining comparisons are those of `clearance`, `intersection` and
/// `crossing` for a segment of this line, term by term.
struct Line {
    /// Cards and titles with clearance whose band the line passes through.
    boxes: Vec<Rect>,
    /// Other relations' leads: parallel ones within clearance, as the open
    /// interval an overlap must enter, and the positions of crossing ones.
    lead_tracks: Vec<(f64, f64)>,
    lead_crossings: Vec<f64>,
    /// Earlier legs: parallel ones within clearance, and crossing ones with
    /// whether one of their own ends lies within a hop of the crossing.
    tracks: Vec<(f64, f64)>,
    crossings: Vec<(f64, bool)>,
    /// Frame borders: parallel ones within their closer clearance, and the
    /// positions of the borders the line crosses strictly inside.
    wall_tracks: Vec<(f64, f64)>,
    wall_crossings: Vec<f64>,
}
impl Line {
    fn gather(
        from: Point,
        row: bool,
        boxes: &[Rect],
        leads: &[Segment],
        previous: &[Segment],
        frames: &[Segment],
    ) -> Self {
        let mut line = Self {
            boxes: boxes
                .iter()
                .copied()
                .filter(|b| spans_ray(from, row, *b))
                .collect(),
            lead_tracks: Vec::new(),
            lead_crossings: Vec::new(),
            tracks: Vec::new(),
            crossings: Vec::new(),
            wall_tracks: Vec::new(),
            wall_crossings: Vec::new(),
        };
        // `clearance`'s overlap of a parallel leg, as the interval it tests.
        let span = |old: Segment| {
            if row {
                (old.a.x.min(old.b.x) + 0.01, old.a.x.max(old.b.x) - 0.01)
            } else {
                (old.a.y.min(old.b.y) + 0.01, old.a.y.max(old.b.y) - 0.01)
            }
        };
        // Distance to a parallel leg, and for a perpendicular one the point
        // `intersection` would find and whether the line lies in its span.
        let across = |old: Segment| -> (f64, Point, bool) {
            if row {
                (
                    (from.y - old.a.y).abs(),
                    Point {
                        x: old.a.x,
                        y: from.y,
                    },
                    from.y >= old.a.y.min(old.b.y) - 0.01 && from.y <= old.a.y.max(old.b.y) + 0.01,
                )
            } else {
                (
                    (from.x - old.a.x).abs(),
                    Point {
                        x: from.x,
                        y: old.a.y,
                    },
                    from.x >= old.a.x.min(old.b.x) - 0.01 && from.x <= old.a.x.max(old.b.x) + 0.01,
                )
            }
        };
        let along = |p: Point| if row { p.x } else { p.y };
        for &old in leads {
            let (distance, p, spanned) = across(old);
            if old.horizontal() == row {
                if distance < 11.99 {
                    line.lead_tracks.push(span(old));
                }
            } else if spanned {
                line.lead_crossings.push(along(p));
            }
        }
        for &old in previous {
            let (distance, p, spanned) = across(old);
            if old.horizontal() == row {
                if distance < 11.99 {
                    line.tracks.push(span(old));
                }
            } else if spanned {
                let close = [old.a, old.b]
                    .iter()
                    .any(|end| (p.x - end.x).abs() + (p.y - end.y).abs() < 16.0);
                line.crossings.push((along(p), close));
            }
        }
        for &border in frames {
            if border.horizontal() == row {
                // `wall_cost` reads a border's ends as they were built, low end first.
                let (distance, span) = if row {
                    (
                        (from.y - border.a.y).abs(),
                        (border.a.x + 0.01, border.b.x - 0.01),
                    )
                } else {
                    (
                        (from.x - border.a.x).abs(),
                        (border.a.y + 0.01, border.b.y - 0.01),
                    )
                };
                if distance < 7.99 {
                    line.wall_tracks.push(span);
                }
            } else if row {
                if from.y > border.a.y.min(border.b.y) + 0.01
                    && from.y < border.a.y.max(border.b.y) - 0.01
                {
                    line.wall_crossings.push(border.a.x);
                }
            } else if from.x > border.a.x.min(border.b.x) + 0.01
                && from.x < border.a.x.max(border.b.x) - 0.01
            {
                line.wall_crossings.push(border.a.y);
            }
        }
        line
    }
    /// Whether a segment from `a` to `b` along this line runs along or
    /// through another relation's lead (`intersection` or no `clearance`).
    fn meets_lead(&self, a: f64, b: f64) -> bool {
        let (low, high) = (a.min(b), a.max(b));
        self.lead_tracks
            .iter()
            .any(|&(start, end)| low < end && high > start)
            || self
                .lead_crossings
                .iter()
                .any(|&p| p >= low - 0.01 && p <= high + 0.01)
    }
    /// `clearance` of a segment from `a` to `b` along this line against the
    /// earlier legs.
    fn clearance(&self, a: f64, b: f64) -> Option<u64> {
        let (low, high) = (a.min(b), a.max(b));
        if self
            .tracks
            .iter()
            .any(|&(start, end)| low < end && high > start)
        {
            return None;
        }
        let mut penalty = 0;
        for &(p, close) in &self.crossings {
            if p >= low - 0.01 && p <= high + 0.01 {
                if close || (p - a).abs() < 16.0 || (p - b).abs() < 16.0 {
                    return None;
                }
                penalty += 120;
            }
        }
        Some(penalty)
    }
    /// `wall_cost` of a segment from `a` to `b` along this line.
    fn wall_cost(&self, a: f64, b: f64, cost: u64) -> Option<u64> {
        if cost == 0 {
            return Some(0);
        }
        let (low, high) = (a.min(b), a.max(b));
        if self
            .wall_tracks
            .iter()
            .any(|&(start, end)| low < end && high > start)
        {
            return None;
        }
        Some(
            self.wall_crossings
                .iter()
                .filter(|&&p| p > low + 0.01 && p < high - 0.01)
                .count() as u64
                * cost,
        )
    }
}
/// `value.round() as u64` for `0 <= value < 2^53`: the fractional part is
/// exact, and a half rounds away from zero. The callers scale a grid segment
/// length by four or a Manhattan distance by six, both within the view bounds.
fn whole(value: f64) -> u64 {
    debug_assert!((0.0..9_007_199_254_740_992.0).contains(&value));
    // Signed conversions are single instructions on x86-64; the unsigned ones are not.
    let truncated = value as i64;
    let whole = if value - truncated as f64 >= 0.5 {
        truncated + 1
    } else {
        truncated
    };
    whole as u64
}
fn axes(values: &mut Vec<f64>, maximum: f64) {
    values.retain(|v| *v >= 16.0 && *v <= maximum - 16.0 && v.is_finite());
    values.sort_by(f64::total_cmp);
    values.dedup_by(|a, b| (*a - *b).abs() < 0.01);
}
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: one route search; the arguments are its independent inputs"
)]
fn route(
    out: &Canvas<'_>,
    start: Point,
    end: Point,
    scene: &Scene<'_>,
    previous: &[Segment],
    reserved: &[(usize, Segment)],
    owner: usize,
    left: f64,
    leads: Option<(bool, bool)>,
    strict: bool,
) -> Result<Vec<Point>> {
    let (placements, width, height, style) =
        (scene.placements, scene.width, scene.height, scene.style);
    // A tolerant pass still keeps out of cards; it may share a track or pass a lead.
    let (keep, shortest, shared) = if strict {
        (12.0, 16.0, None)
    } else {
        (6.0, 8.0, Some(3000u64))
    };
    out.checkpoint()?;
    let mut xs = vec![
        left,
        left + 12.0,
        left + 24.0,
        width - 16.0,
        width - 28.0,
        width - 40.0,
        start.x,
        end.x,
    ];
    let mut ys = vec![
        16.0,
        28.0,
        40.0,
        height - 16.0,
        height - 28.0,
        height - 40.0,
        start.y,
        end.y,
    ];
    for p in placements {
        for gap in [16.0, 28.0, 40.0, 52.0] {
            xs.extend([p.bounds.x - gap, p.bounds.right() + gap]);
            ys.extend([p.bounds.y - gap, p.bounds.bottom() + gap]);
        }
    }
    for p in previous {
        if !style.guided {
            xs.extend([p.a.x - 12.0, p.a.x + 12.0, p.b.x - 12.0, p.b.x + 12.0]);
            ys.extend([p.a.y - 12.0, p.a.y + 12.0, p.b.y - 12.0, p.b.y + 12.0]);
        } else if p.horizontal() {
            // A parallel track on each side of an earlier leg is all a new route needs of it.
            ys.extend([p.a.y - 12.0, p.a.y + 12.0]);
        } else {
            xs.extend([p.a.x - 12.0, p.a.x + 12.0]);
        }
    }
    for b in scene.obstacles {
        xs.extend([b.x - 16.0, b.right() + 16.0]);
        ys.extend([b.y - 16.0, b.bottom() + 16.0]);
    }
    if style.guided {
        // The middle of every channel between two cards, and a track on each
        // side of every frame border, so a jog can sit clear of both.
        for a in placements {
            let next_x = placements
                .iter()
                .map(|b| b.bounds.x)
                .filter(|x| x - a.bounds.right() >= 24.0)
                .fold(f64::INFINITY, f64::min);
            let next_y = placements
                .iter()
                .map(|b| b.bounds.y)
                .filter(|y| y - a.bounds.bottom() >= 24.0)
                .fold(f64::INFINITY, f64::min);
            if next_x.is_finite() {
                xs.push(((a.bounds.right() + next_x) / 2.0).round());
            }
            if next_y.is_finite() {
                ys.push(((a.bounds.bottom() + next_y) / 2.0).round());
            }
        }
        for wall in scene.walls {
            xs.extend([
                wall.x - 12.0,
                wall.x + 12.0,
                wall.right() - 12.0,
                wall.right() + 12.0,
            ]);
            ys.extend([
                wall.y - 12.0,
                wall.y + 12.0,
                wall.bottom() - 12.0,
                wall.bottom() + 12.0,
            ]);
        }
    }
    axes(&mut xs, width);
    axes(&mut ys, height);
    xs.retain(|x| *x >= left);
    let index = |p: Point| -> Result<usize> {
        let x = xs
            .iter()
            .position(|x| (*x - p.x).abs() < 0.01)
            .ok_or_else(|| invalid("connector port outside routing margin; use a larger view"))?;
        let y = ys
            .iter()
            .position(|y| (*y - p.y).abs() < 0.01)
            .ok_or_else(|| invalid("connector port outside routing margin; use a larger view"))?;
        Ok(y * xs.len() + x)
    };
    let point = |i: usize| Point {
        x: xs[i % xs.len()],
        y: ys[i / xs.len()],
    };
    let begin = index(start)?;
    let goal = index(end)?;
    let count = xs.len() * ys.len();
    if count > 65536 {
        return Err(invalid(
            "diagram routing grid budget exceeded; split linked views",
        ));
    }
    // A turn is charged for every leg after the first, for leaving the start
    // lead sideways and for entering the end lead sideways, so the cost counts
    // the bends of the finished connector. The estimate adds the legs and turns
    // any route still needs, which keeps the search on the few shortest shapes.
    let axis = |horizontal: bool| if horizontal { 1 } else { 2 };
    let (start_axis, end_axis) = match leads {
        Some((from, to)) => (axis(from), axis(to)),
        None => (0, 0),
    };
    let target = point(goal);
    let estimate = |position: usize, direction: usize| -> u64 {
        if position == goal || !style.guided {
            return 0;
        }
        let here = point(position);
        let (dx, dy) = ((here.x - target.x).abs(), (here.y - target.y).abs());
        // The remaining length counts half again: the search commits to the
        // direct shapes first and still weighs every bend and crossing in full.
        let distance = whole((dx + dy) * 6.0);
        // Legs still needed: one if the next leg can run straight into the goal.
        let turns = match direction {
            0 => u64::from(dx > 0.01 && dy > 0.01),
            1 => {
                if dx < 0.01 {
                    1
                } else {
                    2
                }
            }
            _ => {
                if dy < 0.01 {
                    1
                } else {
                    2
                }
            }
        };
        distance + turns * style.turn
    };
    let mut distance = vec![u64::MAX; count * 3];
    let mut parents = vec![usize::MAX; count * 3];
    let mut queue = BinaryHeap::new();
    distance[begin * 3] = 0;
    queue.push(Reverse((
        estimate(begin, 0),
        estimate(begin, 0),
        0u64,
        begin * 3,
    )));
    let mut result = None;
    // Cards and titles with their clearance, the other relations' leads and
    // the frame borders, computed once for the whole search. Along each ray
    // only those that can meet its line are tested (`spans_ray`, `meets_ray`).
    let boxes: Vec<Rect> = placements
        .iter()
        .map(|p| expanded(p.bounds, keep))
        .chain(scene.obstacles.iter().map(|b| expanded(*b, 4.0)))
        .collect();
    let leads: Vec<Segment> = reserved
        .iter()
        .filter(|(index, _)| *index != owner)
        .map(|(_, lead)| *lead)
        .collect();
    let frames: Vec<Segment> = if style.wall == 0 {
        Vec::new()
    } else {
        scene.walls.iter().flat_map(|wall| borders(*wall)).collect()
    };
    // What a ray meets depends only on its line, so each row and column of
    // the grid gathers its own lists once, when a ray first runs along it.
    let gather =
        |from: Point, row: bool| Line::gather(from, row, &boxes, &leads, previous, &frames);
    let mut rows: Vec<Option<Line>> = (0..ys.len()).map(|_| None).collect();
    let mut columns: Vec<Option<Line>> = (0..xs.len()).map(|_| None).collect();
    // A guided search reaches a clean route within a few hundred turn points;
    // beyond that the relation has none here, and the planner makes room instead.
    let mut budget = if style.guided { 1400 } else { usize::MAX };
    while let Some(Reverse((_, _, cost, state))) = queue.pop() {
        out.checkpoint()?;
        if distance[state] != cost {
            continue;
        }
        if budget == 0 {
            break;
        }
        budget -= 1;
        let pos = state / 3;
        let dir = state % 3;
        if pos == goal {
            result = Some(state);
            break;
        }
        let x = pos % xs.len();
        let y = pos / xs.len();
        // Visibility rays skip incidental nearby grid coordinates. Every real
        // leg between turns keeps room for two eight-pixel corner radii.
        for (step, available, direction) in [
            (-1isize, x, 1),
            (1, xs.len() - x - 1, 1),
            (-(xs.len() as isize), y, 2),
            (xs.len() as isize, ys.len() - y - 1, 2),
        ] {
            if dir == direction {
                continue;
            }
            let from = point(pos);
            let row = direction == 1;
            if available == 0 {
                continue;
            }
            let line = if row {
                rows[y].get_or_insert_with(|| gather(from, true))
            } else {
                columns[x].get_or_insert_with(|| gather(from, false))
            };
            for offset in 1..=available {
                if offset % 32 == 0 {
                    out.checkpoint()?;
                }
                let next = (pos as isize + step * offset as isize) as usize;
                // The same grid point as `point(next)`: a row keeps its y, a column its x.
                let segment = Segment {
                    a: from,
                    b: if row {
                        Point {
                            x: xs[next - y * xs.len()],
                            y: from.y,
                        }
                    } else {
                        Point {
                            x: from.x,
                            y: ys[next / xs.len()],
                        }
                    },
                };
                if line.boxes.iter().any(|b| crosses_box(segment, *b)) {
                    break;
                }
                if segment.length() < shortest
                    && !(dir == 0 && next == goal && segment.length() >= shortest - 4.0)
                {
                    continue;
                }
                let turned = if dir == 0 {
                    start_axis != 0 && direction != start_axis
                } else {
                    true
                };
                let entered = next == goal && end_axis != 0 && direction != end_axis;
                // Every further term is a cost of zero or more: a state this
                // step cannot improve needs none of the tests below.
                let least = cost
                    + whole(segment.length() * 4.0)
                    + if turned { style.turn } else { 0 }
                    + if entered { style.turn } else { 0 };
                let new_state = next * 3 + direction;
                if least >= distance[new_state] {
                    continue;
                }
                let mut tolerated = 0;
                let (a, b) = if row {
                    (from.x, segment.b.x)
                } else {
                    (from.y, segment.b.y)
                };
                if line.meets_lead(a, b) {
                    match shared {
                        Some(cost) => tolerated += cost,
                        None => continue,
                    }
                }
                let crossed = match (line.clearance(a, b), shared) {
                    (Some(crossed), _) => crossed,
                    (None, Some(cost)) => {
                        tolerated += cost;
                        0
                    }
                    (None, None) => continue,
                };
                let wall_cost = match (line.wall_cost(a, b, style.wall), shared) {
                    (Some(cost), _) => cost,
                    (None, Some(cost)) => cost / 4,
                    (None, None) => continue,
                } + tolerated;
                let candidate = least + crossed / 120 * style.crossing + wall_cost;
                if candidate < distance[new_state] {
                    distance[new_state] = candidate;
                    parents[new_state] = state;
                    // Among equal totals the state nearest the goal goes first.
                    let remaining = estimate(next, direction);
                    queue.push(Reverse((
                        candidate + remaining,
                        if style.guided { remaining } else { candidate },
                        candidate,
                        new_state,
                    )));
                }
            }
        }
    }
    let mut current = result.ok_or_else(|| {
        invalid("no clear orthogonal connector route; choose fit or split the view")
    })?;
    let mut points = Vec::new();
    loop {
        out.checkpoint()?;
        points.push(point(current / 3));
        if current == begin * 3 {
            break;
        }
        current = parents[current];
    }
    points.reverse();
    Ok(simplify(points))
}
fn simplify(points: Vec<Point>) -> Vec<Point> {
    let mut result: Vec<Point> = Vec::with_capacity(points.len());
    for p in points {
        if result.last() == Some(&p) {
            continue;
        }
        while result.len() > 1 {
            let a = result[result.len() - 2];
            let b = result[result.len() - 1];
            if ((a.x - b.x).abs() < 0.01 && (b.x - p.x).abs() < 0.01)
                || ((a.y - b.y).abs() < 0.01 && (b.y - p.y).abs() < 0.01)
            {
                result.pop();
            } else {
                break;
            }
        }
        result.push(p);
    }
    result
}
fn along(a: Point, b: Point, length: f64) -> Point {
    let distance = (a.x - b.x).abs() + (a.y - b.y).abs();
    if distance == 0.0 {
        return a;
    }
    Point {
        x: a.x + (b.x - a.x) * length / distance,
        y: a.y + (b.y - a.y) * length / distance,
    }
}
fn coordinate(out: &mut Canvas<'_>, p: Point) -> Result<()> {
    out.number(p.x)?;
    out.raw(" ")?;
    out.number(p.y)
}
fn line(out: &mut Canvas<'_>, from: Point, to: Point, previous: &[Segment]) -> Result<()> {
    let segment = Segment { a: from, b: to };
    let mut crossings: Vec<_> = previous
        .iter()
        .filter_map(|p| crossing(segment, *p))
        .collect();
    crossings.sort_by(|a, b| {
        ((a.x - from.x).abs() + (a.y - from.y).abs())
            .total_cmp(&((b.x - from.x).abs() + (b.y - from.y).abs()))
    });
    crossings.dedup_by(|a, b| *a == *b);
    for p in crossings {
        if (p.x - from.x).abs() + (p.y - from.y).abs() < 8.0
            || (p.x - to.x).abs() + (p.y - to.y).abs() < 8.0
        {
            // No room for a hop beside a corner: the lines simply cross.
            continue;
        }
        let pre = along(p, from, 6.0);
        let post = along(p, to, 6.0);
        let peak = if segment.horizontal() {
            Point {
                x: p.x,
                y: p.y - 8.0,
            }
        } else {
            Point {
                x: p.x + 8.0,
                y: p.y,
            }
        };
        out.raw(" L")?;
        coordinate(out, pre)?;
        out.raw(" Q")?;
        coordinate(out, peak)?;
        out.raw(" ")?;
        coordinate(out, post)?;
    }
    out.raw(" L")?;
    coordinate(out, to)
}
/// Whether every hop over an earlier route has room beside the rounded corners.
fn hops_clear(points: &[Point], previous: &[Segment]) -> bool {
    let clear = |from: Point, to: Point| {
        previous
            .iter()
            .filter_map(|old| crossing(Segment { a: from, b: to }, *old))
            .all(|p| {
                (p.x - from.x).abs() + (p.y - from.y).abs() >= 8.0
                    && (p.x - to.x).abs() + (p.y - to.y).abs() >= 8.0
            })
    };
    let mut current = points[0];
    for i in 1..points.len() - 1 {
        let (corner, next) = (points[i], points[i + 1]);
        let radius = 8.0f64
            .min(
                Segment {
                    a: points[i - 1],
                    b: corner,
                }
                .length()
                    / 2.0,
            )
            .min(Segment { a: corner, b: next }.length() / 2.0);
        if !clear(current, along(corner, current, radius)) {
            return false;
        }
        current = along(corner, next, radius);
    }
    clear(current, points[points.len() - 1])
}
fn path(out: &mut Canvas<'_>, points: &[Point], previous: &[Segment]) -> Result<()> {
    out.raw("M")?;
    coordinate(out, points[0])?;
    let mut current = points[0];
    for i in 1..points.len() - 1 {
        let corner = points[i];
        let next = points[i + 1];
        let radius = 8.0f64
            .min(
                Segment {
                    a: points[i - 1],
                    b: corner,
                }
                .length()
                    / 2.0,
            )
            .min(Segment { a: corner, b: next }.length() / 2.0);
        let before = along(corner, current, radius);
        let after = along(corner, next, radius);
        line(out, current, before, previous)?;
        out.raw(" Q")?;
        coordinate(out, corner)?;
        out.raw(" ")?;
        coordinate(out, after)?;
        current = after;
    }
    line(
        out,
        current,
        *points.last().ok_or_else(|| invalid("empty route"))?,
        previous,
    )
}
struct Label {
    text: String,
    bounds: Rect,
}
fn label(
    out: &Canvas<'_>,
    value: &str,
    segments: &[Segment],
    scene: &Scene<'_>,
    paths: &[Segment],
    bridges: &[Point],
    used: &[Label],
) -> Result<Label> {
    let (nodes, width, height) = (scene.placements, scene.width, scene.height);
    let single = ((text::width(value, 8.0) + 16.0).ceil(), 20.0);
    // Beside an upright leg a label of several words stands on two lines: it
    // then takes little more room than its longest word.
    let stacked: Option<(String, f64)> = if scene.style.guided {
        let words: Vec<&str> = value.split_whitespace().collect();
        (1..words.len())
            .map(|cut| (words[..cut].join(" "), words[cut..].join(" ")))
            .map(|(first, second)| {
                let wide = text::width(&first, 8.0).max(text::width(&second, 8.0));
                (format!("{first}\n{second}"), (wide + 16.0).ceil())
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, wide)| *wide + 16.0 <= single.0)
    } else {
        None
    };
    let form = |s: Segment| -> (String, f64, f64) {
        match &stacked {
            Some((text, wide)) if !s.horizontal() => (text.clone(), *wide, 36.0),
            _ => (value.to_owned(), single.0, single.1),
        }
    };
    let mut ranked = segments.to_vec();
    ranked.sort_by(|a, b| b.length().total_cmp(&a.length()));
    // A mask sits inside a frame or outside it; only when no such place is
    // left may it lie across a frame border. It never covers a title.
    let framed = |b: Rect| {
        scene.style.wall > 0
            && scene.walls.iter().any(|wall| {
                borders(*wall)
                    .iter()
                    .any(|border| crosses_box(*border, expanded(b, 2.0)))
            })
    };
    let clear = |b: Rect, across: bool| {
        b.x >= 12.0
            && b.y >= 12.0
            && b.right() <= width - 12.0
            && b.bottom() <= height - 12.0
            && !nodes.iter().any(|n| expanded(n.bounds, 4.0).intersects(b))
            && !scene
                .obstacles
                .iter()
                .any(|o| expanded(*o, 4.0).intersects(b))
            && (across || !framed(b))
            && !used.iter().any(|l| expanded(l.bounds, 4.0).intersects(b))
            && !paths.iter().any(|p| crosses_box(*p, expanded(b, 4.0)))
            && !bridges.iter().any(|p| {
                Rect {
                    x: p.x - 8.0,
                    y: p.y - 8.0,
                    width: 16.0,
                    height: 16.0,
                }
                .intersects(b)
            })
    };
    let at = |s: Segment, p: Point, sign: f64, w: f64, h: f64| {
        if s.horizontal() {
            Rect {
                x: p.x - w / 2.0,
                y: if sign < 0.0 { p.y - 8.0 - h } else { p.y + 8.0 },
                width: w,
                height: h,
            }
        } else {
            Rect {
                x: if sign < 0.0 { p.x - 8.0 - w } else { p.x + 8.0 },
                y: p.y - h / 2.0,
                width: w,
                height: h,
            }
        }
    };
    let passes: &[bool] = if scene.relaxed {
        &[false, true]
    } else {
        &[false]
    };
    for &across in passes {
        // Keep existing successful placements, including those on shorter legs.
        for &s in &ranked {
            out.checkpoint()?;
            let (text, w, h) = form(s);
            for fraction in [0.5, 0.7, 0.3, 0.85, 0.15] {
                let p = along(s.a, s.b, s.length() * fraction);
                for sign in [-1.0, 1.0] {
                    let bounds = at(s, p, sign, w, h);
                    if clear(bounds, across) {
                        return Ok(Label { text, bounds });
                    }
                }
            }
        }
        // Allocate scratch once, only when the preferred samples all fail.
        let mut intervals = Vec::<(f64, f64)>::with_capacity(
            nodes.len() + used.len() + paths.len() + bridges.len(),
        );
        for &s in &ranked {
            out.checkpoint()?;
            // Five samples are not a clearance proof. Project every obstacle onto
            // the label's sliding axis, then choose the nearest free interval.
            // This searches real gaps without reducing any existing clearance.
            let horizontal = s.horizontal();
            let (text, w, h) = form(s);
            let half = if horizontal { w } else { h } / 2.0;
            let (from, to, maximum) = if horizontal {
                (s.a.x, s.b.x, width)
            } else {
                (s.a.y, s.b.y, height)
            };
            let low = from.min(to).max(12.0 + half);
            let high = from.max(to).min(maximum - 12.0 - half);
            if low > high {
                continue;
            }
            for sign in [-1.0, 1.0] {
                out.checkpoint()?;
                let band = at(s, s.a, sign, w, h);
                if horizontal && (band.y < 12.0 || band.bottom() > height - 12.0)
                    || !horizontal && (band.x < 12.0 || band.right() > width - 12.0)
                {
                    continue;
                }
                intervals.clear();
                let obstacles = nodes
                    .iter()
                    .map(|n| expanded(n.bounds, 4.0))
                    .chain(scene.obstacles.iter().map(|o| expanded(*o, 4.0)))
                    .chain(used.iter().map(|l| expanded(l.bounds, 4.0)))
                    .chain(paths.iter().map(|p| {
                        expanded(
                            Rect {
                                x: p.a.x.min(p.b.x),
                                y: p.a.y.min(p.b.y),
                                width: (p.a.x - p.b.x).abs(),
                                height: (p.a.y - p.b.y).abs(),
                            },
                            4.0,
                        )
                    }))
                    .chain(bridges.iter().map(|p| Rect {
                        x: p.x - 8.0,
                        y: p.y - 8.0,
                        width: 16.0,
                        height: 16.0,
                    }))
                    .chain(
                        scene
                            .walls
                            .iter()
                            .filter(|_| scene.style.wall > 0 && !across)
                            .flat_map(|wall| borders(*wall))
                            .map(|border| {
                                expanded(
                                    Rect {
                                        x: border.a.x,
                                        y: border.a.y,
                                        width: border.b.x - border.a.x,
                                        height: border.b.y - border.a.y,
                                    },
                                    2.0,
                                )
                            }),
                    );
                for (index, obstacle) in obstacles.enumerate() {
                    if index % 64 == 0 {
                        out.checkpoint()?;
                    }
                    let (overlaps, begin, end) = if horizontal {
                        (
                            obstacle.y < band.bottom() && obstacle.bottom() > band.y,
                            obstacle.x - half,
                            obstacle.right() + half,
                        )
                    } else {
                        (
                            obstacle.x < band.right() && obstacle.right() > band.x,
                            obstacle.y - half,
                            obstacle.bottom() + half,
                        )
                    };
                    if overlaps && begin <= high && end >= low {
                        intervals.push((begin, end));
                    }
                }
                intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let preferred = (from + to) / 2.0;
                let mut best: Option<f64> = None;
                let mut consider = |begin: f64, end: f64| {
                    let candidate = preferred.clamp(begin, end);
                    if best
                        .is_none_or(|old| (candidate - preferred).abs() < (old - preferred).abs())
                    {
                        best = Some(candidate);
                    }
                };
                let mut cursor = low;
                for &(begin, end) in &intervals {
                    if begin >= cursor {
                        consider(cursor, begin.min(high));
                    }
                    cursor = cursor.max(end);
                    if cursor > high {
                        break;
                    }
                }
                if cursor <= high {
                    consider(cursor, high);
                }
                if let Some(position) = best {
                    let point = if horizontal {
                        Point {
                            x: position,
                            y: s.a.y,
                        }
                    } else {
                        Point {
                            x: s.a.x,
                            y: position,
                        }
                    };
                    let bounds = at(s, point, sign, w, h);
                    if clear(bounds, across) {
                        return Ok(Label {
                            text: text.clone(),
                            bounds,
                        });
                    }
                }
            }
        }
    }
    Err(invalid(format!(
        "connector label '{value}' has no clear mask position; choose a larger view or shorten/split the relation"
    )))
}
fn cycle_route(
    out: &Canvas<'_>,
    start: Point,
    end: Point,
    scene: &Scene<'_>,
    previous: &[Segment],
    reserved: &[(usize, Segment)],
    owner: usize,
) -> Result<Vec<Point>> {
    let placements = scene.placements;
    let left = placements
        .iter()
        .map(|p| p.bounds.x)
        .fold(f64::INFINITY, f64::min)
        - 48.0;
    if left < 16.0 {
        return Err(invalid(
            "cycle route needs a reserved exterior left corridor; choose fit or split the view",
        ));
    }
    // A clear return needs only the part of the exterior lane between its
    // ports. Going around the whole drawing adds a hairpin at each end.
    let bracket = [
        start,
        Point { x: left, ..start },
        Point { x: left, ..end },
        end,
    ];
    if scene.walls.is_empty()
        && (start.y - end.y).abs() >= 16.0
        && bracket.array_windows().all(|&[a, b]| {
            let leg = Segment { a, b };
            !placements
                .iter()
                .any(|p| crosses_box(leg, expanded(p.bounds, 12.0)))
                && !scene
                    .obstacles
                    .iter()
                    .any(|b| crosses_box(leg, expanded(*b, 4.0)))
                && reserved.iter().all(|(index, lead)| {
                    *index == owner || clearance(leg, std::slice::from_ref(lead)) == Some(0)
                })
                && clearance(leg, previous).is_some()
        })
    {
        return Ok(bracket.to_vec());
    }
    // A blocked arm or level ports need separate approaches to the lane.
    let entry_x = left + 16.0;
    let bottom = placements
        .iter()
        .map(|p| p.bounds.bottom())
        .fold(0.0, f64::max)
        + 16.0;
    let top = placements
        .iter()
        .map(|p| p.bounds.y)
        .fold(f64::INFINITY, f64::min)
        - 16.0;
    let mut points = route(
        out,
        start,
        Point {
            x: entry_x,
            y: bottom,
        },
        scene,
        previous,
        reserved,
        owner,
        entry_x,
        None,
        true,
    )?;
    points.extend([
        Point { x: left, y: bottom },
        Point { x: left, y: top },
        Point { x: entry_x, y: top },
    ]);
    let mut occupied = Vec::with_capacity(previous.len() + points.len());
    occupied.extend_from_slice(previous);
    occupied.extend(
        points
            .windows(2)
            .take(points.len().saturating_sub(2))
            .map(|p| Segment { a: p[0], b: p[1] }),
    );
    let tail = route(
        out,
        Point { x: entry_x, y: top },
        end,
        scene,
        &occupied,
        reserved,
        owner,
        entry_x,
        None,
        true,
    )?;
    points.extend(tail.into_iter().skip(1));
    Ok(simplify(points))
}
/// Established entry point: route and draw in one pass with the family's
/// long-standing weights and no frames.
pub(super) fn draw(
    out: &mut Canvas<'_>,
    placements: &[Placed<'_>],
    routes: &[Route<'_>],
    metadata: &[DeltaPath<'_>],
    width: f64,
    height: f64,
) -> Result<()> {
    let scene = Scene {
        placements,
        obstacles: &[],
        walls: &[],
        width,
        height,
        style: Style::ESTABLISHED,
        relaxed: false,
    };
    let solution = solve(out, &scene, routes).map_err(|fault| fault.error)?;
    emit(out, routes, metadata, &solution)
}
/// Ports, routes and label positions for one scene. Nothing is written.
pub(super) fn solve(
    out: &Canvas<'_>,
    scene: &Scene<'_>,
    routes: &[Route<'_>],
) -> std::result::Result<Solution, Fault> {
    let (placements, style) = (scene.placements, scene.style);
    if routes.is_empty() {
        return Ok(Solution {
            routed: Vec::new(),
            order: Vec::new(),
        });
    }
    let by_id: BTreeMap<_, _> = placements.iter().map(|p| (p.id, *p)).collect();
    let mut ends = Vec::with_capacity(routes.len());
    type Members = Vec<(usize, bool, Option<f64>)>;
    let mut groups: BTreeMap<(&str, Side), Members> = BTreeMap::new();
    for (i, r) in routes.iter().enumerate() {
        let a = *by_id
            .get(r.from)
            .ok_or_else(|| invalid("missing routed source"))?;
        let b = *by_id
            .get(r.to)
            .ok_or_else(|| invalid("missing routed target"))?;
        let (from, to) = sides(a, b, r.from == r.to);
        let from = r.source.map_or(from, |p| p.side);
        let to = r.target.map_or(to, |p| p.side);
        groups
            .entry((r.from, from))
            .or_default()
            .push((i, false, r.source.and_then(|p| p.offset)));
        groups
            .entry((r.to, to))
            .or_default()
            .push((i, true, r.target.and_then(|p| p.offset)));
        ends.push((
            a,
            b,
            from,
            to,
            Point { x: 0.0, y: 0.0 },
            Point { x: 0.0, y: 0.0 },
        ));
    }
    for ((id, side), mut ports) in groups {
        let p = by_id[id];
        let length = if matches!(side, Side::Left | Side::Right) {
            p.bounds.height
        } else {
            p.bounds.width
        };
        if ports.len() > 1 && ports.iter().any(|port| port.2.is_none()) {
            // Default attachment order follows geometry, not authored edge
            // order. Reversed fan attachments create avoidable crossings that
            // can consume every label mask interval in an otherwise clear gap.
            let coordinate = |(index, target, explicit): &(usize, bool, Option<f64>)| {
                if let Some(offset) = explicit {
                    return if matches!(side, Side::Left | Side::Right) {
                        p.bounds.y + offset
                    } else {
                        p.bounds.x + offset
                    };
                }
                let other = if *target {
                    ends[*index].0
                } else {
                    ends[*index].1
                };
                if matches!(side, Side::Left | Side::Right) {
                    other.bounds.cy()
                } else {
                    other.bounds.cx()
                }
            };
            ports.sort_unstable_by(|a, b| {
                coordinate(a)
                    .total_cmp(&coordinate(b))
                    .then_with(|| routes[a.0].id.cmp(routes[b.0].id))
                    .then_with(|| a.1.cmp(&b.1))
            });
        }
        let separation = if length < 48.0 { 8.0 } else { 12.0 };
        let mut used: Vec<f64> = Vec::with_capacity(ports.len());
        for (_, _, explicit) in &ports {
            if let Some(offset) = explicit {
                if !scene.relaxed
                    && (*offset < 8.0
                        || *offset > length - 8.0
                        || used
                            .iter()
                            .any(|v| (*v - *offset).abs() < separation - 0.01))
                {
                    return Err(invalid(
                        "explicit connector attach points need distinct corner-safe row/side anchors",
                    ).into());
                }
                used.push(*offset);
            }
        }
        for (slot, (index, target, explicit)) in ports.iter().enumerate() {
            let offset = if let Some(offset) = explicit {
                *offset
            } else {
                let ideal =
                    ((length * (slot + 1) as f64 / (ports.len() + 1) as f64) / 4.0).round() * 4.0;
                let free = (2..=((length - 8.0) / 4.0).floor() as usize)
                    .map(|step| step as f64 * 4.0)
                    .filter(|candidate| {
                        used.iter()
                            .all(|v| (*v - *candidate).abs() >= separation - 0.01)
                    })
                    .min_by(|a, b| (a - ideal).abs().total_cmp(&(b - ideal).abs()));
                let offset = match free {
                    Some(offset) => offset,
                    // A crowded side shares its points before the view is refused.
                    None if scene.relaxed => {
                        ideal.clamp(4.0_f64.min(length / 2.0), (length - 4.0).max(length / 2.0))
                    }
                    None => return Err(invalid(
                        "connector attach points need more fan space; choose fit or split the view",
                    )
                    .into()),
                };
                used.push(offset);
                offset
            };
            let point = port(p, side, offset);
            if *target {
                ends[*index].5 = point;
            } else {
                ends[*index].4 = point;
            }
        }
    }
    // Facing ports across a short gap share it: the two leads meet in its
    // middle, so no leg between them is too short to draw.
    let reach: Vec<(f64, f64)> = ends
        .iter()
        .map(|(a, b, from, to, start, end)| {
            // Leads are measured from the box; a GSN outline may sit inside
            // its box, so its side of the gap is the box edge, not the point.
            let (start, end) = (edge(a, *start, *from), edge(b, *end, *to));
            let gap = match (from, to) {
                (Side::Right, Side::Left) => end.x - start.x,
                (Side::Left, Side::Right) => start.x - end.x,
                (Side::Bottom, Side::Top) => end.y - start.y,
                (Side::Top, Side::Bottom) => start.y - end.y,
                _ => f64::INFINITY,
            };
            if style.guided && gap >= 12.0 && gap < 2.0 * style.lead + 16.0 {
                let first = (gap / 2.0).floor();
                (first, gap - first)
            } else {
                (style.lead, style.lead)
            }
        })
        .collect();
    let reserved: Vec<_> = ends
        .iter()
        .enumerate()
        .flat_map(|(index, (a, b, from, to, start, end))| {
            [
                (
                    index,
                    // Only the stub beside the port is kept clear for its own
                    // relation; farther out another route may cross with a hop.
                    Segment {
                        a: *start,
                        b: lead(*a, *start, *from, reach[index].0.min(style.lead)),
                    },
                ),
                (
                    index,
                    Segment {
                        a: lead(*b, *end, *to, reach[index].1.min(style.lead)),
                        b: *end,
                    },
                ),
            ]
        })
        .collect();
    let mut solved: Vec<Option<(Vec<Point>, Vec<Segment>)>> =
        (0..routes.len()).map(|_| None).collect();
    let mut previous = Vec::new();
    let mut bridges = Vec::new();
    // Reserve the highlighted return before ordinary routes can occupy its
    // exterior track. Identity and semantic records still use authored edge IDs.
    let mut order: Vec<usize> = (0..routes.len())
        .filter(|&i| routes[i].from_note == Some("CYCLE"))
        .chain((0..routes.len()).filter(|&i| routes[i].from_note != Some("CYCLE")))
        .collect();
    if style.shortest_first {
        let reach =
            |i: usize| (ends[i].4.x - ends[i].5.x).abs() + (ends[i].4.y - ends[i].5.y).abs();
        order.sort_by(|&a, &b| {
            (routes[b].from_note == Some("CYCLE"))
                .cmp(&(routes[a].from_note == Some("CYCLE")))
                .then(reach(a).total_cmp(&reach(b)))
                .then(a.cmp(&b))
        });
    }
    // A skipped band is not a cheaper way to reach a distant target. Use the
    // cards, not the leads (which can end outside their frames), for membership.
    let mut obstacles = scene.obstacles.to_vec();
    for &index in &order {
        out.checkpoint()?;
        let r = &routes[index];
        let (a, b, from, to, start, end) = ends[index];
        obstacles.truncate(scene.obstacles.len());
        obstacles.extend(
            scene
                .walls
                .iter()
                .filter(|wall| !wall.intersects(a.bounds) && !wall.intersects(b.bounds)),
        );
        let scene = &Scene {
            obstacles: &obstacles,
            ..*scene
        };
        let &(start_reach, end_reach) = reach
            .get(index)
            .ok_or_else(|| invalid("missing route reach"))?;
        let start_lead = lead(a, start, from, start_reach);
        let end_lead = lead(b, end, to, end_reach);
        // Keep the stop outside the target. Shorten before solving labels and
        // recording geometry so all outputs agree on the end of the line.
        let end = if matches!(r.end_marker, Marker::Blocked) {
            lead(b, end, to, if end_reach >= 16.0 { 8.0 } else { 4.0 })
        } else {
            end
        };
        let leads = [
            Segment {
                a: start,
                b: start_lead,
            },
            Segment {
                a: end_lead,
                b: end,
            },
        ];
        let cycle = r.from_note == Some("CYCLE");
        let assemble = |interior: Vec<Point>| {
            let mut points = Vec::with_capacity(interior.len() + 2);
            points.push(start);
            points.extend(interior);
            points.push(end);
            let mut points = simplify(points);
            if matches!(r.end_marker, Marker::Blocked)
                && let Some(wall) = scene
                    .walls
                    .iter()
                    .find(|frame| frame.intersects(b.bounds) && !frame.intersects(a.bounds))
            {
                stop_before_frame(&mut points, *wall);
            }
            let segments: Vec<_> = points
                .windows(2)
                .map(|p| Segment { a: p[0], b: p[1] })
                .collect();
            (points, segments)
        };
        let axes = style.guided.then_some((
            matches!(from, Side::Left | Side::Right),
            matches!(to, Side::Left | Side::Right),
        ));
        let clean = || -> std::result::Result<(Vec<Point>, Vec<Segment>), Fault> {
            let fault = |error| Fault {
                route: Some((index, false)),
                error,
            };
            if leads.iter().enumerate().any(|(i, s)| {
                placements.iter().any(|p| {
                    p.id != if i == 0 { a.id } else { b.id }
                        && crosses_box(*s, expanded(p.bounds, 8.0))
                })
            }) {
                return Err(fault(invalid(
                    "connector endpoint clearance collides with another node",
                )));
            }
            let interior = if cycle {
                if from != Side::Left || to != Side::Left {
                    return Err(invalid("cycle corridor requires two left-side ports").into());
                }
                cycle_route(
                    out, start_lead, end_lead, scene, &previous, &reserved, index,
                )
            } else {
                route(
                    out, start_lead, end_lead, scene, &previous, &reserved, index, 16.0, axes, true,
                )
            }
            .map_err(fault)?;
            let (points, segments) = assemble(interior);
            if segments.iter().any(|s| clearance(*s, &previous).is_none()) {
                return Err(fault(invalid(
                    "connector segments share a track; choose a larger view",
                )));
            }
            // A corner needs six pixels on each leg and a hop needs eight beside
            // it; refuse here rather than while drawing.
            for corner in points.windows(3) {
                let legs = Segment {
                    a: corner[0],
                    b: corner[1],
                }
                .length()
                .min(
                    Segment {
                        a: corner[1],
                        b: corner[2],
                    }
                    .length(),
                );
                if legs / 2.0 < 6.0 {
                    return Err(fault(invalid(
                        "orthogonal bend lacks six-pixel clearance; split the view",
                    )));
                }
            }
            if !hops_clear(&points, &previous) {
                return Err(fault(invalid(
                    "connector crossing too close to a corner; split the view",
                )));
            }
            Ok((points, segments))
        };
        let (points, segments) = match clean() {
            Ok(done) => done,
            Err(fault)
                if !scene.relaxed
                    || fault.error.disposition
                        != regen_core::contracts::Disposition::InvalidInput =>
            {
                return Err(fault);
            }
            // Keep the relation: first around the cards with shared tracks
            // allowed, then by the plainest elbow between its two leads.
            Err(_) => match route(
                out, start_lead, end_lead, scene, &previous, &reserved, index, 16.0, axes, false,
            ) {
                Ok(interior) => assemble(interior),
                Err(error)
                    if error.disposition != regen_core::contracts::Disposition::InvalidInput =>
                {
                    return Err(error.into());
                }
                Err(_) => {
                    let elbow = if matches!(from, Side::Left | Side::Right) {
                        Point {
                            x: end_lead.x,
                            y: start_lead.y,
                        }
                    } else {
                        Point {
                            x: start_lead.x,
                            y: end_lead.y,
                        }
                    };
                    assemble(vec![start_lead, elbow, end_lead])
                }
            },
        };
        for segment in &segments {
            bridges.extend(previous.iter().filter_map(|old| crossing(*segment, *old)));
        }
        previous.extend(segments.iter().copied());
        solved[index] = Some((points, segments));
    }
    let mut labels: Vec<Label> = Vec::new();
    let mut routed = Vec::with_capacity(routes.len());
    for (index, ((r, item), (a, b, ..))) in routes.iter().zip(solved).zip(ends).enumerate() {
        let (points, segments) = item.ok_or_else(|| invalid("unrouted relation"))?;
        // Cross-band labels belong in the channel between frames. Give the
        // sample search and the exact interval search the same exclusions.
        obstacles.truncate(scene.obstacles.len());
        obstacles.extend(
            scene
                .walls
                .iter()
                .filter(|wall| !wall.intersects(a.bounds) || !wall.intersects(b.bounds)),
        );
        let scene = &Scene {
            obstacles: &obstacles,
            ..*scene
        };
        let mut record = Vec::new();
        let source_scope = if r.from_note == Some("CYCLE") {
            segments.as_slice()
        } else {
            &segments[..1]
        };
        for (value, segment_scope) in [
            (r.label, segments.as_slice()),
            (r.from_note.unwrap_or(""), source_scope),
            (r.to_note.unwrap_or(""), &segments[segments.len() - 1..]),
        ] {
            if value.is_empty() {
                continue;
            }
            let item = match label(
                out,
                value,
                segment_scope,
                scene,
                &previous,
                &bridges,
                &labels,
            ) {
                Ok(item) => item,
                Err(error)
                    if scene.relaxed
                        && error.disposition
                            == regen_core::contracts::Disposition::InvalidInput =>
                {
                    // No clear position anywhere: the label keeps the middle of its longest leg.
                    let longest = segment_scope
                        .iter()
                        .copied()
                        .max_by(|a, b| a.length().total_cmp(&b.length()))
                        .unwrap_or(segments[0]);
                    let text = value.to_owned();
                    let width = (text::width(&text, 8.0) + 16.0).ceil();
                    let middle = along(longest.a, longest.b, longest.length() / 2.0);
                    let x =
                        (middle.x - width / 2.0).clamp(4.0, (scene.width - width - 4.0).max(4.0));
                    let y = (middle.y - if longest.horizontal() { 28.0 } else { 10.0 })
                        .clamp(4.0, (scene.height - 24.0).max(4.0));
                    Label {
                        text,
                        bounds: Rect {
                            x,
                            y,
                            width,
                            height: 20.0,
                        },
                    }
                }
                Err(error) => {
                    return Err(Fault {
                        route: Some((index, true)),
                        error,
                    });
                }
            };
            record.push((item.text.clone(), item.bounds));
            labels.push(item);
        }
        routed.push(Routed {
            points,
            labels: record,
        });
    }
    Ok(Solution { routed, order })
}
/// Select the first longest segment, including when the route doubles back.
fn longest_segment(points: &[Point]) -> (Point, Point, f64) {
    let first = points.first().copied().unwrap_or(Point { x: 0.0, y: 0.0 });
    let mut best = (first, first, 0.0);
    for &[a, b] in points.array_windows() {
        let length = (a.x - b.x).abs() + (a.y - b.y).abs();
        if length > best.2 {
            best = (a, b, length);
        }
    }
    best
}
/// Where a relation carries a mark or receives a challenge.
pub(super) fn mark_point(points: &[Point]) -> Point {
    let (a, b, _) = longest_segment(points);
    Point {
        x: f64::midpoint(a.x, b.x),
        y: f64::midpoint(a.y, b.y),
    }
}
/// Keep the cross clear of a challenge at the mark up to the segment's end.
pub(super) const CROSS_OFFSET: f64 = 14.0;
pub(super) fn cross_point(points: &[Point]) -> Point {
    let (a, b, length) = longest_segment(points);
    if length <= 2.0 * CROSS_OFFSET {
        return b;
    }
    let t = 0.5 + CROSS_OFFSET / length;
    Point {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}
/// Where a claim point's square stands on a relation: `CROSS_OFFSET` back
/// along the route from its mark (where a challenge arrives; a defeat's cross
/// stands beyond it), or forward when the route before the mark is shorter.
/// The point always lies on the route.
pub(super) fn claim_point_point(points: &[Point]) -> Point {
    let mark = mark_point(points);
    let length = |a: Point, b: Point| (a.x - b.x).abs() + (a.y - b.y).abs();
    let mut lengths = Vec::new();
    let mut at_mark = None;
    let mut walked = 0.0;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let within = mark.x >= a.x.min(b.x) - 0.01
            && mark.x <= a.x.max(b.x) + 0.01
            && mark.y >= a.y.min(b.y) - 0.01
            && mark.y <= a.y.max(b.y) + 0.01;
        if at_mark.is_none() && within && length(a, b) > 0.0 {
            at_mark = Some(walked + length(a, mark));
        }
        walked += length(a, b);
        lengths.push(length(a, b));
    }
    let Some(position) = at_mark else { return mark };
    let target = if position >= CROSS_OFFSET {
        position - CROSS_OFFSET
    } else {
        (position + CROSS_OFFSET).min(walked)
    };
    let mut start = 0.0;
    for (pair, segment) in points.windows(2).zip(&lengths) {
        if *segment > 0.0 && target <= start + segment + 0.01 {
            let t = ((target - start) / segment).clamp(0.0, 1.0);
            return Point {
                x: pair[0].x + (pair[1].x - pair[0].x) * t,
                y: pair[0].y + (pair[1].y - pair[0].y) * t,
            };
        }
        start += segment;
    }
    mark
}
/// The point `distance` along a route from its start, on the route.
fn point_along(points: &[Point], distance: f64) -> Point {
    let mut walked = 0.0;
    for pair in points.windows(2) {
        let length = (pair[0].x - pair[1].x).abs() + (pair[0].y - pair[1].y).abs();
        if length > 0.0 && distance <= walked + length {
            let t = ((distance - walked) / length).clamp(0.0, 1.0);
            return Point {
                x: pair[0].x + (pair[1].x - pair[0].x) * t,
                y: pair[0].y + (pair[1].y - pair[0].y) * t,
            };
        }
        walked += length;
    }
    points.last().copied().unwrap_or(Point { x: 0.0, y: 0.0 })
}
/// Where one claim point spanning several relations from one element stands
/// (GSN 1:5.3.5, Figure 1:5-3): the middle of the trunk the routes share from
/// their start, or, when they share none, `CROSS_OFFSET` along the first.
pub(super) fn shared_claim_point(routes: &[&[Point]]) -> Point {
    let Some(first) = routes.first() else {
        return Point { x: 0.0, y: 0.0 };
    };
    let total: f64 = first
        .windows(2)
        .map(|pair| (pair[0].x - pair[1].x).abs() + (pair[0].y - pair[1].y).abs())
        .sum();
    let same = |a: Point, b: Point| (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5;
    let mut shared = 0.0;
    while shared + 1.0 <= total
        && routes.iter().all(|route| {
            same(
                point_along(route, shared + 1.0),
                point_along(first, shared + 1.0),
            )
        })
    {
        shared += 1.0;
    }
    if routes.iter().all(|route| same(route[0], first[0]))
        && shared >= 2.0 * super::assurance::CLAIM_SQUARE
    {
        point_along(first, shared / 2.0)
    } else {
        point_along(first, CROSS_OFFSET.min(total / 2.0))
    }
}
pub(super) fn emit(
    out: &mut Canvas<'_>,
    routes: &[Route<'_>],
    metadata: &[DeltaPath<'_>],
    solution: &Solution,
) -> Result<()> {
    let mut previous: Vec<Segment> = Vec::new();
    // Relations from one element carrying one claim point: it spans them and is drawn once.
    let spanned = |index: usize| -> Vec<usize> {
        let route = &routes[index];
        route.claim_point.map_or_else(Vec::new, |identifier| {
            (0..routes.len())
                .filter(|other| {
                    routes[*other].from == route.from
                        && routes[*other].claim_point == Some(identifier)
                })
                .collect()
        })
    };
    let mut drawn_points: Vec<(&str, &str)> = Vec::new();
    for &index in &solution.order {
        out.checkpoint()?;
        let (r, points) = (&routes[index], &solution.routed[index].points);
        out.edge_open(r.id)?;
        // The fitted graph key recognizes ordinary dashed connectors as
        // cycles or optional paths. A stop has its own symbol and text key.
        out.raw(if matches!(r.end_marker, Marker::Blocked) {
            "<path class=\"rgd-stop "
        } else {
            "<path class=\"rgd-connector "
        })?;
        out.raw(r.tone.class())?;
        out.raw("\" data-edge=\"")?;
        out.escaped(r.id)?;
        out.raw("\"")?;
        out.paint_attribute(super::palette::Target::Edge, r.id)?;
        if let Some(m) = metadata.iter().find(|m| m.id == r.id) {
            for (key, value) in [
                ("data-object-id", m.id),
                ("data-status", m.status),
                ("data-signature", m.signature),
                ("data-from", m.from),
                ("data-to", m.to),
            ] {
                out.raw(" ")?;
                out.raw(key)?;
                out.raw("=\"")?;
                out.escaped(value)?;
                out.raw("\"")?;
            }
        }
        if r.dashed {
            out.raw(" stroke-dasharray=\"5 4\"")?;
        }
        for (position, marker) in [("start", r.start_marker), ("end", r.end_marker)] {
            if !matches!(marker, Marker::None) {
                out.raw(" marker-")?;
                out.raw(position)?;
                out.raw("=\"url(#")?;
                out.marker_reference(marker)?;
                out.raw(")\"")?;
            }
        }
        out.raw(" d=\"")?;
        path(out, points, &previous)?;
        out.raw("\"><title>")?;
        out.escaped(r.id)?;
        out.raw("</title></path>")?;
        if r.defeated {
            // GSN 1:6.2.4: the Defeated decorator, a cross over the relation.
            let mark = cross_point(points);
            super::assurance::defeat(
                out,
                Rect {
                    x: mark.x - 6.0,
                    y: mark.y - 6.0,
                    width: 12.0,
                    height: 12.0,
                },
            )?;
        }
        if let Some(identifier) = r.claim_point
            && !drawn_points.contains(&(r.from, identifier))
        {
            drawn_points.push((r.from, identifier));
            // GSN 1:5.2.1: a claim point, a solid square on the relation with its identifier; one
            // spanning several relations from one element stands once, on their shared trunk.
            let group = spanned(index);
            let at = if group.len() > 1 {
                shared_claim_point(
                    &group
                        .iter()
                        .map(|other| solution.routed[*other].points.as_slice())
                        .collect::<Vec<_>>(),
                )
            } else {
                claim_point_point(points)
            };
            // On a segment that runs across, the identifier stands above the line.
            let across = points.windows(2).any(|pair| {
                (pair[0].y - pair[1].y).abs() < 0.01
                    && (pair[0].y - at.y).abs() < 0.01
                    && at.x >= pair[0].x.min(pair[1].x) - 0.01
                    && at.x <= pair[0].x.max(pair[1].x) + 0.01
            });
            super::assurance::claim_point(out, at, identifier, across)?;
        }
        out.edge_close()?;
        previous.extend(points.windows(2).map(|p| Segment { a: p[0], b: p[1] }));
    }
    for (r, routed) in routes.iter().zip(&solution.routed) {
        let mut record = Vec::new();
        for (text, bounds) in &routed.labels {
            out.edge_label_open(r.id)?;
            out.rect(*bounds, "rgd-label-mask", 2.0)?;
            for (line, words) in text.split('\n').enumerate() {
                out.text(
                    bounds.cx(),
                    bounds.y + 14.0 + 16.0 * line as f64,
                    words,
                    "label",
                    "middle",
                )?;
            }
            out.raw("</g>")?;
            // The record keeps the label as authored, on one line.
            record.push(json!({"text":text.replace('\n', " "),"bounds":bounds}));
        }
        out.record_path(
            r.id,
            "orthogonal",
            json!({"points":routed.points,"labels":record,"bridges":true}),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::model::View;
    use super::*;
    use regen_core::{
        Cancellation, NeverCancel,
        contracts::{Disposition, Limits},
    };
    use std::cell::Cell;

    fn view() -> View {
        serde_json::from_value(
            json!({"id":"routing","title":"Routing","description":"Synthetic geometry fixture",
            "layout":{"kind":"architecture"},"nodes":[]}),
        )
        .unwrap()
    }

    #[test]
    fn visibility_rays_skip_tight_grid_points_without_crossing_nodes() {
        let view = view();
        let limits = Limits::bounded();
        let out = Canvas::new(&view, "routing", 800, 600, &limits, &NeverCancel).unwrap();
        let placements = [
            Placed {
                id: "a",
                bounds: Rect {
                    x: 64.0,
                    y: 96.0,
                    width: 160.0,
                    height: 112.0,
                },
                shape: Shape::Box,
            },
            Placed {
                id: "obstacle",
                bounds: Rect {
                    x: 264.0,
                    y: 200.0,
                    width: 80.0,
                    height: 96.0,
                },
                shape: Shape::Box,
            },
            Placed {
                id: "b",
                bounds: Rect {
                    x: 384.0,
                    y: 320.0,
                    width: 160.0,
                    height: 112.0,
                },
                shape: Shape::Box,
            },
        ];
        let scene = Scene {
            placements: &placements,
            obstacles: &[],
            walls: &[],
            width: 800.0,
            height: 536.0,
            style: Style::ESTABLISHED,
            relaxed: false,
        };
        let points = route(
            &out,
            Point { x: 256.0, y: 152.0 },
            Point { x: 352.0, y: 376.0 },
            &scene,
            &[],
            &[],
            0,
            16.0,
            None,
            true,
        )
        .unwrap();
        for pair in points.windows(2) {
            let segment = Segment {
                a: pair[0],
                b: pair[1],
            };
            assert!(segment.horizontal() || pair[0].x == pair[1].x);
            assert!(segment.length() >= 16.0);
            assert!(
                placements
                    .iter()
                    .all(|p| !crosses_box(segment, expanded(p.bounds, 12.0)))
            );
        }
    }

    #[test]
    fn highlighted_cycles_use_a_vertical_corridor_left_of_every_node()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let view = view();
        let limits = Limits::bounded();
        let out = Canvas::new(&view, "cycle", 800, 600, &limits, &NeverCancel)?;
        let placements = [
            Placed {
                id: "a",
                bounds: Rect {
                    x: 64.0,
                    y: 96.0,
                    width: 160.0,
                    height: 112.0,
                },
                shape: Shape::Box,
            },
            Placed {
                id: "b",
                bounds: Rect {
                    x: 384.0,
                    y: 320.0,
                    width: 160.0,
                    height: 112.0,
                },
                shape: Shape::Box,
            },
        ];
        let scene = Scene {
            placements: &placements,
            obstacles: &[],
            walls: &[],
            width: 800.0,
            height: 536.0,
            style: Style::ESTABLISHED,
            relaxed: false,
        };
        let points = cycle_route(
            &out,
            Point { x: 352.0, y: 376.0 },
            Point { x: 32.0, y: 152.0 },
            &scene,
            &[],
            &[],
            0,
        )?;
        let [start, first, second, end] = points.as_slice() else {
            return Err("expected two turns".into());
        };
        assert!(first.x < 64.0 && (first.x - second.x).abs() < 0.01);
        assert!((first.y - start.y).abs() < 0.01 && (second.y - end.y).abs() < 0.01);
        assert!(points.array_windows().all(|&[a, b]| {
            placements
                .iter()
                .all(|node| !crosses_box(Segment { a, b }, expanded(node.bounds, 12.0)))
        }));
        Ok(())
    }

    #[test]
    fn derived_delete_labels_keep_the_complete_action_and_eight_pixel_gap() {
        let view = view();
        let limits = Limits::bounded();
        let out = Canvas::new(&view, "labels", 600, 400, &limits, &NeverCancel).unwrap();
        let segment = Segment {
            a: Point { x: 64.0, y: 200.0 },
            b: Point { x: 480.0, y: 200.0 },
        };
        let scene = Scene {
            placements: &[],
            obstacles: &[],
            walls: &[],
            width: 600.0,
            height: 400.0,
            style: Style::ESTABLISHED,
            relaxed: false,
        };
        let item = label(
            &out,
            "ON DELETE SET DEFAULT",
            &[segment],
            &scene,
            &[segment],
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(item.text, "ON DELETE SET DEFAULT");
        assert!(
            (item.bounds.bottom() - 200.0).abs() == 8.0 || (item.bounds.y - 200.0).abs() == 8.0
        );
        assert!(!crosses_box(segment, item.bounds));
    }

    #[test]
    fn labels_use_clear_intervals_between_unsuccessful_percentage_samples() {
        let view = view();
        let limits = Limits::bounded();
        let out = Canvas::new(&view, "intervals", 600, 400, &limits, &NeverCancel).unwrap();
        let segment = Segment {
            a: Point { x: 100.0, y: 200.0 },
            b: Point { x: 500.0, y: 200.0 },
        };
        let mut paths = vec![segment];
        paths.extend([160.0, 220.0, 300.0, 380.0, 440.0].map(|x| Segment {
            a: Point { x, y: 144.0 },
            b: Point { x, y: 256.0 },
        }));
        let scene = Scene {
            placements: &[],
            obstacles: &[],
            walls: &[],
            width: 600.0,
            height: 400.0,
            style: Style::ESTABLISHED,
            relaxed: false,
        };
        let item = label(&out, "CANDIDATE", &[segment], &scene, &paths, &[], &[]).unwrap();
        assert_eq!(item.text, "CANDIDATE");
        assert!(
            (item.bounds.bottom() - 200.0).abs() == 8.0 || (item.bounds.y - 200.0).abs() == 8.0
        );
        assert!(
            paths
                .iter()
                .all(|path| !crosses_box(*path, expanded(item.bounds, 4.0)))
        );
        assert!(
            item.bounds.x >= 12.0
                && item.bounds.y >= 12.0
                && item.bounds.right() <= 588.0
                && item.bounds.bottom() <= 388.0
        );
        struct Switch(Cell<bool>);
        impl Cancellation for Switch {
            fn is_cancelled(&self) -> bool {
                self.0.get()
            }
        }
        let cancel = Switch(Cell::new(false));
        let cancellable =
            Canvas::new(&view, "interval-cancel", 600, 400, &limits, &cancel).unwrap();
        cancel.0.set(true);
        let error = label(
            &cancellable,
            "CANDIDATE",
            &[segment],
            &scene,
            &paths,
            &[],
            &[],
        )
        .err()
        .unwrap();
        assert_eq!(error.disposition, Disposition::Cancelled);
    }

    #[test]
    fn routing_observes_cancellation_after_admission() {
        struct CancelAfter(Cell<Option<usize>>);
        impl Cancellation for CancelAfter {
            fn is_cancelled(&self) -> bool {
                match self.0.get() {
                    None => false,
                    Some(0) => true,
                    Some(left) => {
                        self.0.set(Some(left - 1));
                        false
                    }
                }
            }
        }
        let cancel = CancelAfter(Cell::new(None));
        let view = view();
        let limits = Limits::bounded();
        let out = Canvas::new(&view, "cancel", 800, 600, &limits, &cancel).unwrap();
        cancel.0.set(Some(2));
        let scene = Scene {
            placements: &[],
            obstacles: &[],
            walls: &[],
            width: 800.0,
            height: 536.0,
            style: Style::ESTABLISHED,
            relaxed: false,
        };
        let error = route(
            &out,
            Point { x: 64.0, y: 96.0 },
            Point { x: 600.0, y: 400.0 },
            &scene,
            &[],
            &[],
            0,
            16.0,
            None,
            true,
        )
        .unwrap_err();
        assert_eq!(error.disposition, Disposition::Cancelled);
    }

    #[test]
    fn explicit_and_automatic_ports_never_share_an_attach_point() {
        let view = view();
        let limits = Limits::bounded();
        let mut out = Canvas::new(&view, "ports", 800, 600, &limits, &NeverCancel).unwrap();
        let placements = [
            Placed {
                id: "a",
                bounds: Rect {
                    x: 64.0,
                    y: 96.0,
                    width: 160.0,
                    height: 112.0,
                },
                shape: Shape::Box,
            },
            Placed {
                id: "b",
                bounds: Rect {
                    x: 480.0,
                    y: 80.0,
                    width: 160.0,
                    height: 112.0,
                },
                shape: Shape::Box,
            },
            Placed {
                id: "c",
                bounds: Rect {
                    x: 480.0,
                    y: 288.0,
                    width: 160.0,
                    height: 112.0,
                },
                shape: Shape::Box,
            },
        ];
        let routes = [
            Route {
                id: "first",
                from: "a",
                to: "b",
                label: "",
                tone: LineTone::Muted,
                dashed: false,
                start_marker: Marker::None,
                end_marker: Marker::Arrow,
                source: Some(Port {
                    side: Side::Right,
                    offset: Some(56.0),
                }),
                target: Some(Port {
                    side: Side::Left,
                    offset: None,
                }),
                from_note: None,
                to_note: None,
                defeated: false,
                claim_point: None,
            },
            Route {
                id: "second",
                from: "a",
                to: "c",
                label: "",
                tone: LineTone::Muted,
                dashed: false,
                start_marker: Marker::None,
                end_marker: Marker::Arrow,
                source: Some(Port {
                    side: Side::Right,
                    offset: None,
                }),
                target: Some(Port {
                    side: Side::Left,
                    offset: None,
                }),
                from_note: None,
                to_note: None,
                defeated: false,
                claim_point: None,
            },
        ];
        draw(&mut out, &placements, &routes, &[], 800.0, 536.0).unwrap();
        let geometry = out.finish().unwrap().geometry;
        let first = geometry["paths"][0]["data"]["points"][0]["y"]
            .as_f64()
            .unwrap();
        let second = geometry["paths"][1]["data"]["points"][0]["y"]
            .as_f64()
            .unwrap();
        assert_eq!(first, 152.0);
        assert!((first - second).abs() >= 12.0);
    }
}
