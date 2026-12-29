// SPDX-License-Identifier: Apache-2.0
//! Bounded engineering views. Quantities remain exact until projection onto the pixel grid.
use super::{
    canvas::*,
    graph_layout::{index, ranks},
    groups, label,
    model::*,
    object_id, routing, text,
};
use regen_core::{Cancellation, Result, contracts::Limits};
use serde_json::json;
use std::collections::BTreeSet;

pub(super) fn supports(layout: &Layout) -> bool {
    matches!(
        layout,
        Layout::ScheduleNetwork { .. }
            | Layout::Sankey { .. }
            | Layout::TimingDiagram { .. }
            | Layout::FaultTree { .. }
    )
}

enum Plan {
    Schedule(Schedule),
    Sankey(Flows),
    Timing(Timing),
    Fault(Tree),
}

fn plan(view: &View) -> Result<(GridSize, Plan)> {
    match &view.layout {
        Layout::ScheduleNetwork { unit } => schedule(view, unit),
        Layout::Sankey { stages, unit } => flows(view, stages, unit),
        Layout::TimingDiagram {
            duration,
            unit,
            markers,
        } => timing(view, *duration, unit, markers),
        Layout::FaultTree { top_event } => fault(view, top_event),
        _ => Err(invalid("unsupported analysis layout")),
    }
}

pub(super) fn validate(view: &View) -> Result<()> {
    plan(view).map(|_| ())
}

pub(super) fn draw(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    let (sheet, plan) = plan(view)?;
    let mut c = sheet.canvas(view, prefix, limits, cancel, mode)?;
    match &plan {
        Plan::Schedule(s) => s.draw(&mut c, view, sheet)?,
        Plan::Sankey(s) => s.draw(&mut c, view, sheet)?,
        Plan::Timing(t) => t.draw(&mut c, view, sheet)?,
        Plan::Fault(t) => t.draw(&mut c, view, sheet)?,
    }
    let mut drawing = c.finish()?;
    drawing.readings = computed_details(view, plan)?;
    Ok(drawing)
}

// Graph references use the declaration order, even after sorting the layout.
fn at<T>(entries: &[T], index: usize) -> Result<&T> {
    entries
        .get(index)
        .ok_or_else(|| invalid("missing layout entry"))
}

fn at_mut<T>(entries: &mut [T], index: usize) -> Result<&mut T> {
    entries
        .get_mut(index)
        .ok_or_else(|| invalid("missing layout entry"))
}

struct Dag {
    rank: Vec<usize>,
    levels: Vec<Vec<usize>>,
    links: Vec<(usize, usize)>,
}

fn dag(view: &View, relation: Relation) -> Result<Dag> {
    if view.nodes.len() < 2 || view.edges.is_empty() || view.edges.len() > 12 {
        return Err(invalid(
            "expected a connected graph with at least two nodes and 1..12 edges",
        ));
    }
    let mut links = Vec::new();
    for e in &view.edges {
        let pair = (index(view, &e.from)?, index(view, &e.to)?);
        if (e.relation != relation && e.relation != Relation::Flow) || links.contains(&pair) {
            return Err(invalid(format!(
                "duplicate or unsupported {} relationship",
                view.layout.kind()
            )));
        }
        links.push(pair);
    }
    let rank = ranks(view, None)?.ok_or_else(|| invalid("cycle in directed acyclic graph"))?;
    let mut levels = vec![Vec::new(); 1 + rank.iter().copied().max().unwrap_or(0)];
    for (i, &r) in rank.iter().enumerate() {
        at_mut(&mut levels, r)?.push(i);
    }
    // A project may have several starts or finishes. Connectivity ignores direction.
    let mut seen = vec![false; rank.len()];
    *at_mut(&mut seen, 0)? = true;
    for _ in 1..rank.len() {
        for &(a, b) in &links {
            if *at(&seen, a)? || *at(&seen, b)? {
                *at_mut(&mut seen, a)? = true;
                *at_mut(&mut seen, b)? = true;
            }
        }
    }
    if seen.contains(&false) {
        return Err(invalid("all nodes must be in one connected graph"));
    }
    Ok(Dag {
        rank,
        levels,
        links,
    })
}

#[derive(Default, Clone, Copy)]
struct Task {
    duration: i128,
    es: i128,
    ef: i128,
    ls: i128,
    lf: i128,
}
impl Task {
    fn slack(self) -> i128 {
        self.ls - self.es
    }
    fn badge(self) -> &'static str {
        if self.slack() == 0 {
            "CRITICAL"
        } else {
            "FLOAT"
        }
    }
    fn rows(self) -> [[String; 2]; 2] {
        [
            [
                format!("ES {}", time(self.es)),
                format!("EF {}", time(self.ef)),
            ],
            [
                format!("LS {}", time(self.ls)),
                format!("LF {}", time(self.lf)),
            ],
        ]
    }
    fn summary(self) -> String {
        format!(
            "DUR {}, ES {}, EF {}, LS {}, LF {}, TF {}, {}",
            time(self.duration),
            time(self.es),
            time(self.ef),
            time(self.ls),
            time(self.lf),
            time(self.slack()),
            self.badge()
        )
    }
}

// At most nine tasks of less than 10^12 thousandths each.
fn duration(raw: &str) -> Result<i128> {
    let error = || {
        invalid("task duration must be positive with 1..9 integer and up to 3 fractional digits")
    };
    let (whole, part) = raw.split_once('.').unwrap_or((raw, ""));
    if !(1..=9).contains(&whole.len())
        || part.len() > 3
        || raw.ends_with('.')
        || !whole
            .bytes()
            .chain(part.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(error());
    }
    format!("{whole}{part:0<3}")
        .parse::<i128>()
        .ok()
        .filter(|&v| v > 0)
        .ok_or_else(error)
}

fn time(value: i128) -> String {
    format!("{}.{:03}", value / 1000, value % 1000)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

struct Schedule {
    graph: Dag,
    tasks: Vec<Task>,
    finish: String,
    width: f64,
    gap: f64,
}

fn schedule(view: &View, unit: &str) -> Result<(GridSize, Plan)> {
    label(unit, 12, true)?;
    let graph = dag(view, Relation::Dependency)?;
    if view.nodes.len() > 9 || graph.levels.len() > 6 {
        return Err(invalid(
            "schedule requires at most nine tasks in at most six precedence ranks",
        ));
    }
    let mut tasks = Vec::new();
    for node in &view.nodes {
        let NodeData::ScheduleTask { duration: raw } = &node.data else {
            return Err(invalid("schedule_network needs schedule_task nodes"));
        };
        tasks.push(Task {
            duration: duration(raw)?,
            ..Task::default()
        });
    }
    for &i in graph.levels.iter().flatten() {
        let mut start = 0;
        for &(from, to) in &graph.links {
            if to == i {
                start = start.max(at(&tasks, from)?.ef);
            }
        }
        let task = at_mut(&mut tasks, i)?;
        task.es = start;
        task.ef = start + task.duration;
    }
    let finish = tasks.iter().map(|t| t.ef).max().unwrap_or(0);
    for &i in graph.levels.iter().flatten().rev() {
        let mut latest = finish;
        for &(from, to) in &graph.links {
            if from == i {
                latest = latest.min(at(&tasks, to)?.ls);
            }
        }
        let task = at_mut(&mut tasks, i)?;
        task.lf = latest;
        task.ls = latest - task.duration;
    }
    let finish = format!("PROJECT FINISH {} {unit}", time(finish));
    let mut width = 192_f64;
    for (node, t) in view.nodes.iter().zip(&tasks) {
        width = width
            .max(text::width(&node.id, 9.) + 24.)
            .max(text::width(&node.label, 12.) + 24.);
        for line in t.rows().iter().flatten() {
            width = width.max(2. * text::width(line, 9.) + 48.);
        }
        width = width.max(text::width(&format!("TF {}", time(t.slack())), 9.) + 112.);
    }
    width = 2. * snap(width / 2.);
    let gap = view
        .edges
        .iter()
        .map(|e| text::width(&e.label, 9.) + 48.)
        .fold(48., f64::max);
    let gap = 2. * snap(gap.max(if view.size == Size::Fit { 64. } else { 48. }) / 2.);
    let cols = grid_count(graph.levels.len())?;
    let rows = grid_count(graph.levels.iter().map(Vec::len).max().unwrap_or(0))?;
    let sheet = GridSize::new(
        view,
        ((width + gap) * cols - gap).max(text::width(&finish, 14.)) + 48.,
        208. * rows - 56. + 120.,
    )?;
    Ok((
        sheet,
        Plan::Schedule(Schedule {
            graph,
            tasks,
            finish,
            width,
            gap,
        }),
    ))
}

impl Schedule {
    fn critical(&self, (from, to): (usize, usize)) -> Result<bool> {
        let source = at(&self.tasks, from)?;
        let target = at(&self.tasks, to)?;
        Ok(source.slack() == 0 && target.slack() == 0 && source.ef == target.es)
    }
    fn draw(&self, c: &mut Canvas<'_>, view: &View, sheet: GridSize) -> Result<()> {
        let left =
            sheet.left((self.width + self.gap) * grid_count(self.graph.levels.len())? - self.gap);
        let mut boxes = vec![box_at(0., 0., self.width, 152.); view.nodes.len()];
        for (col, level) in self.graph.levels.iter().enumerate() {
            let top = sheet.top(208. * grid_count(level.len())? - 56.) + 24.;
            for (row, &i) in level.iter().enumerate() {
                let bounds = at_mut(&mut boxes, i)?;
                bounds.x = left + grid_count(col)? * (self.width + self.gap);
                bounds.y = top + 208. * grid_count(row)?;
            }
        }
        let placed = view
            .nodes
            .iter()
            .zip(&boxes)
            .map(|(node, &bounds)| Placed {
                id: &node.id,
                bounds,
                shape: Shape::Box,
            })
            .collect::<Vec<_>>();
        let mut routes = Vec::new();
        for (e, &link) in view.edges.iter().zip(&self.graph.links) {
            let critical = self.critical(link)?;
            let mut r = Route::flow(e);
            r.tone = if critical {
                LineTone::Accent
            } else {
                LineTone::Muted
            };
            r.dashed = !critical;
            r.source = Some(Port {
                side: Side::Right,
                offset: None,
            });
            r.target = Some(Port {
                side: Side::Left,
                offset: None,
            });
            routes.push(r);
        }
        let scene = routing::Scene {
            placements: &placed,
            obstacles: &[box_at(0., 0., sheet.width, 48.)],
            walls: &[],
            width: sheet.width,
            height: sheet.height,
            style: routing::Style::GRAPH,
            relaxed: false,
        };
        let solution = routing::solve(c, &scene, &routes).map_err(|fault| fault.error)?;
        c.text(left, 32., &self.finish, "group", "start")?;
        c.connect_solved(&routes, &solution)?;
        for ((node, t), b) in view.nodes.iter().zip(&self.tasks).zip(boxes) {
            t.draw(c, node, b)?;
        }
        Ok(())
    }
}

impl Task {
    fn draw(self, c: &mut Canvas<'_>, node: &Node, b: Rect) -> Result<()> {
        c.node_open_titled(node, &format!("{}, {}", node.label, self.summary()))?;
        c.bounds(
            b,
            if self.slack() == 0 {
                "rgd-focal"
            } else {
                panel(node)
            },
            4.,
        )?;
        let x = b.x + 12.;
        c.text(x, b.y + 20., &node.id, "technical", "start")?;
        c.name(x, b.y + 40., &node.label, b.width - 24., "start")?;
        c.text(
            x,
            b.y + 60.,
            &format!("DUR {}", time(self.duration)),
            "technical",
            "start",
        )?;
        for y in [68., 116.] {
            c.rect(box_at(b.x, b.y + y, b.width, 0.), "rgd-rule", 0.)?;
        }
        c.rect(box_at(b.cx(), b.y + 68., 0., 48.), "rgd-rule", 0.)?;
        for (i, [start, finish]) in self.rows().iter().enumerate() {
            let y = b.y + 88. + grid_count(i)? * 20.;
            c.text(x, y, start, "technical", "start")?;
            c.text(b.cx() + 12., y, finish, "technical", "start")?;
        }
        c.text(
            x,
            b.y + 140.,
            &format!("TF {}", time(self.slack())),
            "technical",
            "start",
        )?;
        c.rect(
            box_at(b.right() - 80., b.y + 124., 68., 20.),
            if self.slack() == 0 {
                "rgd-focal"
            } else {
                "rgd-surface"
            },
            4.,
        )?;
        c.text(
            b.right() - 46.,
            b.y + 138.,
            self.badge(),
            "technical",
            "middle",
        )?;
        c.finish_node(node, b)
    }
}

// A decimal coefficient and a power of ten. Binary floating point only checks
// the finite input range. It never contributes to a sum or width.
fn quantity(raw: &str) -> Result<(u128, i32)> {
    let bad =
        || invalid("Sankey quantities require positive finite decimal or scientific notation");
    if raw.len() > 64 || !raw.parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.) {
        return Err(bad());
    }
    let raw = raw.strip_prefix('+').unwrap_or(raw);
    let (mantissa, exponent) = raw.split_once(['E', 'e']).unwrap_or((raw, "0"));
    let (whole, part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{part}");
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let trimmed = digits.trim_end_matches('0');
    let (Ok(exp), Ok(value), Ok(fraction), Ok(trailing)) = (
        exponent.parse::<i32>(),
        trimmed.parse::<u128>(),
        i32::try_from(part.len()),
        i32::try_from(digits.len() - trimmed.len()),
    ) else {
        return Err(bad());
    };
    if !(-400..=400).contains(&exp) {
        return Err(bad());
    }
    Ok((value, exp - fraction + trailing))
}

fn decimal(value: u128, exp: i32) -> Result<String> {
    if value == 0 {
        return Ok("0".into());
    }
    let digits = value.to_string();
    let point = i32::try_from(digits.len()).map_err(|err| invalid(err.to_string()))? + exp;
    let significant = digits.trim_end_matches('0');
    if !(-4..=16).contains(&point) {
        let (first, rest) = significant.split_at(1);
        let dot = if rest.is_empty() { "" } else { "." };
        return Ok(format!("{first}{dot}{rest}e{}", point - 1));
    }
    let offset = usize::try_from(point.unsigned_abs()).map_err(|err| invalid(err.to_string()))?;
    if point <= 0 {
        Ok(format!("0.{}{significant}", "0".repeat(offset)))
    } else if offset >= significant.len() {
        Ok(format!(
            "{significant}{}",
            "0".repeat(offset - significant.len())
        ))
    } else {
        let (a, b) = significant.split_at(offset);
        Ok(format!("{a}.{b}"))
    }
}

struct Flows {
    columns: Vec<Vec<usize>>,
    ribbons: Vec<Ribbon>,
    bars: Vec<Bar>,
}

struct Bar {
    column: usize,
    bounds: Rect,
    caption: String,
    totals: String,
    measure: f64,
}

struct Ribbon {
    from: usize,
    to: usize,
    thickness: f64,
    start: f64,
    end: f64,
}

fn order_columns(columns: &mut [Vec<usize>], links: &[(usize, usize)], count: usize) -> Result<()> {
    // Stable barycentric sweeps, retaining the best ordering including the
    // declaration order. Isolated sources and sinks keep their relative order.
    let mut pos = vec![0_usize; count];
    let mut best = columns.to_vec();
    let mut stage = vec![0; count];
    for (col, ids) in columns.iter().enumerate() {
        for &id in ids {
            *at_mut(&mut stage, id)? = col;
        }
    }
    let mut cost = usize::MAX;
    let mut scores = Vec::with_capacity(count);
    for pass in 0..=6 {
        for column in columns.iter() {
            for (row, &i) in column.iter().enumerate() {
                *at_mut(&mut pos, i)? = (2 * row + 1) * 2520 / column.len();
            }
        }
        let mut crossings = 0;
        for (i, &(a, b)) in links.iter().enumerate() {
            for &(u, v) in links.iter().take(i) {
                if at(&stage, a)? == at(&stage, u)? && at(&stage, b)? == at(&stage, v)? {
                    let before = at(&pos, a)?.cmp(at(&pos, u)?);
                    let after = at(&pos, b)?.cmp(at(&pos, v)?);
                    if !before.is_eq() && before == after.reverse() {
                        crossings += 1;
                    }
                }
            }
        }
        if crossings < cost {
            best.clone_from_slice(columns);
            cost = crossings;
        }
        if cost == 0 {
            break;
        }
        for column in columns.iter_mut() {
            scores.clear();
            for &id in column.iter() {
                let (mut sum, mut neighbors) = (0_usize, 0);
                for &(a, b) in links {
                    let (u, v) = if pass % 2 == 0 { (a, b) } else { (b, a) };
                    if id == v {
                        sum += at(&pos, u)?;
                        neighbors += 1;
                    }
                }
                scores.push((sum.checked_div(neighbors).unwrap_or(*at(&pos, id)?), id));
            }
            scores.sort_by_key(|&(score, _)| score);
            for (id, &(_, next)) in column.iter_mut().zip(&scores) {
                *id = next;
            }
        }
    }
    columns.clone_from_slice(&best);
    Ok(())
}

// Round a ribbon once for both ends. Try the two adjacent grid lines for
// each non-integral width (at most 2^12 choices). Conserve balanced bars and
// keep each side of every bar within one grid step of its exact sum.
fn ribbon_ticks(
    links: &[(usize, usize)],
    amounts: &[u128],
    totals: &[[u128; 2]],
    peak: u128,
    ticks: u128,
) -> Result<Vec<u128>> {
    let mut choices = Vec::new();
    let mut widths = Vec::new();
    for (i, &q) in amounts.iter().enumerate() {
        let scaled = q * ticks;
        widths.push(scaled / peak);
        if !scaled.is_multiple_of(peak) {
            choices.push((i, scaled / peak));
        }
    }
    let mut best = None;
    let mut cost = u128::MAX;
    let mut sides = vec![[0, 0]; totals.len()];
    for mask in 0..1_u128 << choices.len() {
        for (bit, &(i, floor)) in choices.iter().enumerate() {
            *at_mut(&mut widths, i)? = floor + ((mask >> bit) & 1);
        }
        sides.fill([0, 0]);
        let mut error = 0;
        for ((&(a, b), &width), &amount) in links.iter().zip(&widths).zip(amounts) {
            at_mut(&mut sides, a)?[1] += width;
            at_mut(&mut sides, b)?[0] += width;
            error += (width * peak).abs_diff(amount * ticks);
        }
        if error < cost
            && sides.iter().zip(totals).all(|(s, t)| {
                (t[0] != t[1] || s[0] == s[1])
                    && s.iter()
                        .zip(t)
                        .all(|(side, total)| (side * peak).abs_diff(total * ticks) < peak)
            })
        {
            cost = error;
            best = Some(widths.clone());
        }
    }
    best.ok_or_else(|| invalid("Sankey quantities cannot share a readable grid scale"))
}

fn flows(view: &View, stages: &[Group], unit: &str) -> Result<(GridSize, Plan)> {
    let n = view.nodes.len();
    if !(2..=4).contains(&stages.len())
        || !(2..=9).contains(&n)
        || !(1..=12).contains(&view.edges.len())
    {
        return Err(invalid(
            "Sankey requires 2..4 stages, 2..9 bars and 1..12 flows",
        ));
    }
    groups(stages)?;
    label(unit, 12, false)?;
    let mut stage = Vec::new();
    let mut columns = vec![Vec::new(); stages.len()];
    for (i, node) in view.nodes.iter().enumerate() {
        let NodeData::SankeyNode { value_text } = &node.data else {
            return Err(invalid("Sankey requires sankey_node bars"));
        };
        label(value_text, 80, false)?;
        let col = stages
            .iter()
            .position(|g| Some(&g.id) == node.stage.as_ref())
            .ok_or_else(|| invalid("Sankey bar needs a declared stage"))?;
        at_mut(&mut columns, col)?.push(i);
        stage.push(col);
    }
    if columns.iter().any(Vec::is_empty) {
        return Err(invalid("each Sankey stage needs a bar"));
    }
    let mut links = Vec::new();
    let mut quantities = Vec::new();
    for e in &view.edges {
        let (a, b) = (index(view, &e.from)?, index(view, &e.to)?);
        if at(&stage, a)? >= at(&stage, b)? || e.relation != Relation::Flow {
            return Err(invalid("Sankey flows must go to a later stage"));
        }
        links.push((a, b));
        quantities.push(quantity(
            e.quantity
                .as_deref()
                .ok_or_else(|| invalid("missing Sankey quantity"))?,
        )?);
    }
    let exp = quantities
        .iter()
        .map(|q| q.1)
        .min()
        .ok_or_else(|| invalid("missing flow"))?;
    let mut amounts = Vec::new();
    let mut sums = vec![[0_u128; 2]; n];
    // This leaves headroom for 12 terms and the 2048 available grid steps.
    for ((value, power), &(a, b)) in quantities.into_iter().zip(&links) {
        let q = 10_u128
            .checked_pow(power.abs_diff(exp))
            .and_then(|scale| value.checked_mul(scale))
            .filter(|&q| q > 0 && q < 10_u128.pow(30))
            .ok_or_else(|| invalid("Sankey values exceed 30 digits at a common decimal scale"))?;
        amounts.push(q);
        at_mut(&mut sums, a)?[1] += q;
        at_mut(&mut sums, b)?[0] += q;
    }
    order_columns(&mut columns, &links, n)?;
    let (mut bars, pitch, margin) = flow_bars(view, stages, unit, &stage, &sums, exp)?;
    let ribbons = flow_ribbons(&columns, &links, &amounts, &sums, &mut bars)?;
    let mut flows = Flows {
        columns,
        ribbons,
        bars,
    };
    let sheet = flows.place(view, pitch, margin)?;
    Ok((sheet, Plan::Sankey(flows)))
}

fn flow_bars(
    view: &View,
    stages: &[Group],
    unit: &str,
    stage: &[usize],
    sums: &[[u128; 2]],
    exp: i32,
) -> Result<(Vec<Bar>, f64, [f64; 2])> {
    let last = stages.len() - 1;
    let mut bars = Vec::with_capacity(view.nodes.len());
    let mut margin = [40_f64; 2];
    // Reserve a common span for the ribbons, then grow every interval
    // equally for its widest stage heading, caption or crossing.
    let mut pitch = (432. / grid_count(last)?).max(160.);
    let suffix = if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    };
    for ((node, &column), &[input, output]) in view.nodes.iter().zip(stage).zip(sums) {
        if input.max(output) == 0 {
            return Err(invalid("every Sankey bar needs an incident flow"));
        }
        let NodeData::SankeyNode { value_text } = &node.data else {
            return Err(invalid("missing Sankey bar"));
        };
        let both = format!(
            "in {}{suffix}, out {}{suffix}",
            decimal(input, exp)?,
            decimal(output, exp)?
        );
        let amount = if input > 0 && output > 0 && input != output {
            both.clone()
        } else {
            format!("{}{suffix}", decimal(input.max(output), exp)?)
        };
        let caption = if value_text.is_empty() || value_text == &amount {
            amount
        } else {
            format!("{amount} ({value_text})")
        };
        let w = 2.
            * snap(
                text::width(&node.label, 12.)
                    .max(text::width(&caption, 9.))
                    .midpoint(16.),
            );
        let header = text::width(&at(stages, column)?.label, 14.);
        pitch = pitch.max(header + 32.);
        if column == 0 || column == last {
            let side = if column == last {
                &mut margin[1]
            } else {
                &mut margin[0]
            };
            *side = side.max(snap(w.max(header / 2.) + 48.));
        } else {
            pitch = pitch.max(w + 32.);
        }
        bars.push(Bar {
            column,
            bounds: box_at(0., 0., 16., 0.),
            caption,
            totals: both,
            measure: w,
        });
    }
    Ok((bars, pitch, margin))
}

fn flow_ribbons(
    columns: &[Vec<usize>],
    links: &[(usize, usize)],
    amounts: &[u128],
    sums: &[[u128; 2]],
    bars: &mut [Bar],
) -> Result<Vec<Ribbon>> {
    let mut peak = 0_u128;
    for column in columns {
        let mut total = 0;
        for &id in column {
            let &[incoming, outgoing] = at(sums, id)?;
            total += incoming.max(outgoing);
        }
        peak = peak.max(total);
    }
    let smallest = amounts
        .iter()
        .copied()
        .min()
        .ok_or_else(|| invalid("missing Sankey quantity"))?;
    let ticks = peak.div_ceil(smallest).max(64);
    if ticks > 2048 {
        return Err(invalid(
            "Sankey flow ratio exceeds the canvas at 4px minimum thickness",
        ));
    }
    let ticks = ribbon_ticks(links, amounts, sums, peak, ticks)?;
    let mut sides = vec![[0_f64; 2]; bars.len()];
    let mut ribbons = Vec::with_capacity(links.len());
    for (&(from, to), width) in links.iter().zip(ticks) {
        let thickness = 4. * grid_count(width)?;
        at_mut(&mut sides, from)?[1] += thickness;
        at_mut(&mut sides, to)?[0] += thickness;
        ribbons.push(Ribbon {
            from,
            to,
            thickness,
            start: 0.,
            end: 0.,
        });
    }
    for (bar, [input, output]) in bars.iter_mut().zip(sides) {
        bar.bounds.height = input.max(output);
    }
    Ok(ribbons)
}

impl Flows {
    fn place_columns(&mut self, pitch: &mut f64) -> Result<f64> {
        let last = self.columns.len() - 1;
        let mut heights = Vec::new();
        for (col, ids) in self.columns.iter().enumerate() {
            let mut y = 0.;
            for &i in ids {
                let bounds = &mut at_mut(&mut self.bars, i)?.bounds;
                let h = bounds.height;
                if col == 0 || col == last {
                    y += snap((48. - h).max(0.) / 2.);
                } else {
                    y += 72.;
                }
                bounds.y = y;
                y += h + if col == 0 || col == last {
                    snap((48. - h).max(0.) / 2.) + 16.
                } else {
                    0.
                };
            }
            heights.push(y);
        }
        let h = heights.iter().copied().fold(0., f64::max);
        let mut offsets: Vec<_> = heights
            .iter()
            .map(|&height| snap((h - height) / 2.))
            .collect();
        // A ribbon that skips a stage passes above that column's first caption.
        // For a two-column jump, the middle half-pitch covers at most 80% of
        // the vertical change. Longer jumps have two fixed outside endpoints.
        for _ in 0..64 {
            let mut moved = false;
            for ribbon in &self.ribbons {
                let source = at(&self.bars, ribbon.from)?;
                let target = at(&self.bars, ribbon.to)?;
                let (lo, hi) = (source.column, target.column);
                if hi == lo + 1 {
                    continue;
                }
                let (u, v) = (
                    at(&offsets, lo)? + source.bounds.bottom(),
                    at(&offsets, hi)? + target.bounds.bottom(),
                );
                let clearance = if hi == lo + 2 {
                    u.max(v) * 0.8 + u.min(v) * 0.2
                } else {
                    u.max(v)
                };
                for (column, offset) in self.columns.iter().zip(&mut offsets).take(hi).skip(lo + 1)
                {
                    for &i in column {
                        *pitch = pitch.max(2. * at(&self.bars, i)?.measure);
                    }
                    if *offset < clearance {
                        *offset = snap(clearance);
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
        let h = heights
            .iter()
            .zip(&offsets)
            .map(|(h, y)| h + y)
            .fold(0., f64::max);
        for bar in &mut self.bars {
            bar.bounds.y += at(&offsets, bar.column)?;
        }
        Ok(h)
    }

    fn place_ribbons(&mut self) -> Result<()> {
        for (i, bar) in self.bars.iter().enumerate() {
            for outgoing in [true, false] {
                let mut adjacent = Vec::new();
                for ribbon in &mut self.ribbons {
                    let (here, there, endpoint) = if outgoing {
                        (ribbon.from, ribbon.to, &mut ribbon.start)
                    } else {
                        (ribbon.to, ribbon.from, &mut ribbon.end)
                    };
                    if i == here {
                        adjacent.push((
                            endpoint,
                            at(&self.bars, there)?.bounds.cy(),
                            ribbon.thickness,
                        ));
                    }
                }
                adjacent.sort_by(|a, b| a.1.total_cmp(&b.1));
                let mut y = bar.bounds.y;
                for (endpoint, _, thickness) in adjacent {
                    *endpoint = y;
                    y += thickness;
                }
            }
        }
        Ok(())
    }

    fn place(&mut self, view: &View, mut pitch: f64, margin: [f64; 2]) -> Result<GridSize> {
        let h = self.place_columns(&mut pitch)?;
        self.place_ribbons()?;
        let last = self.columns.len() - 1;
        // Reserve room beside the middle captions. With midpoint controls
        // the vertical displacement at a horizontal fraction x <= 1/2 is
        // bounded by 3*x*x times the full displacement.
        for ribbon in &self.ribbons {
            let drift = (ribbon.start - ribbon.end).abs();
            let from = at(&self.bars, ribbon.from)?.column;
            let to = at(&self.bars, ribbon.to)?.column;
            for col in [from, to] {
                if col == 0 || col == last {
                    continue;
                }
                let mut half = 0_f64;
                for &id in at(&self.columns, col)? {
                    half = half.max(at(&self.bars, id)?.measure / 2. - 8.);
                }
                let reach = 16. + half * (drift / 4.).sqrt().max(2.);
                pitch = pitch.max(reach / grid_count(to - from)?);
            }
        }
        let intervals = grid_count(last)?;
        let sheet = GridSize::new(
            view,
            margin[0] + 2. * snap(pitch / 2.) * intervals + margin[1],
            h + 96.,
        )?;
        let room = sheet.width - margin[0] - margin[1];
        let pitch = (room / intervals / 8.).floor() * 8.;
        let left = margin[0] + snap((room - pitch * intervals) / 2.);
        let top = sheet.top(h) + 20.;
        for bar in &mut self.bars {
            bar.bounds.x = left + grid_count(bar.column)? * pitch - 8.;
            bar.bounds.y += top;
        }
        for ribbon in &mut self.ribbons {
            ribbon.start += top;
            ribbon.end += top;
        }
        Ok(sheet)
    }

    fn draw(&self, c: &mut Canvas<'_>, view: &View, sheet: GridSize) -> Result<()> {
        let Layout::Sankey { stages, .. } = &view.layout else {
            return Err(invalid("missing stages"));
        };
        for (ribbon, edge) in self.ribbons.iter().zip(&view.edges) {
            let x = at(&self.bars, ribbon.from)?.bounds.right();
            let z = at(&self.bars, ribbon.to)?.bounds.x;
            let mid = x.midpoint(z);
            let (start, stop) = (ribbon.start, ribbon.end);
            let (bottom, end) = (start + ribbon.thickness, stop + ribbon.thickness);
            let path = format!(
                "M{x} {start} C{mid} {start} {mid} {stop} {z} {stop} L{z} {end} C{mid} {end} {mid} {bottom} {x} {bottom} Z"
            );
            c.edge_group_open(&edge.id)?;
            // Filled geometry inherits this edge's paint in the image projector.
            c.raw("<g data-part=\"ribbon\">")?;
            c.shape_path(&path, "rgd-ribbon", false, Marker::None)?;
            c.raw("</g>")?;
            c.edge_group_close()?;
            c.record_path(
                &edge.id,
                "ribbon",
                json!({"d":path,"quantity":edge.quantity,"thickness":ribbon.thickness}),
            )?;
        }
        for (col, ids) in self.columns.iter().enumerate() {
            let first = ids.first().ok_or_else(|| invalid("missing Sankey bar"))?;
            let cx = at(&self.bars, *first)?.bounds.cx();
            c.text(cx, 32., &at(stages, col)?.label, "group", "middle")?;
            for &i in ids {
                let bar = at(&self.bars, i)?;
                let bounds = bar.bounds;
                let node = at(&view.nodes, i)?;
                let (x, y, anchor) = if col == 0 {
                    (bounds.x - 12., snap(bounds.cy()) - 4., "end")
                } else if col + 1 == self.columns.len() {
                    (bounds.right() + 12., snap(bounds.cy()) - 4., "start")
                } else {
                    (cx, bounds.y - 40., "middle")
                };
                c.node_open_titled(node, &format!("{}, {}", node.label, bar.totals))?;
                c.bounds(bounds, panel(node), 0.)?;
                c.name(x, y, &node.label, bar.measure, anchor)?;
                let caption = &bar.caption;
                let width = 2. * snap(text::width(caption, 9.).midpoint(16.));
                let left = match anchor {
                    "end" => x - width,
                    "start" => x,
                    _ => x - width / 2.,
                };
                let badge = box_at(left, y + 6., width, 20.);
                c.rect(badge, "rgd-surface", 4.)?;
                c.text(badge.cx(), badge.cy() + 4., caption, "technical", "middle")?;
                c.finish_node(node, bounds)?;
            }
        }
        c.rect(box_at(24., 48., sheet.width - 48., 0.), "rgd-rule", 0.)
    }
}

struct Timing {
    left: f64,
    span: f64,
    top: f64,
    cursors: Vec<(Rect, String)>,
}

fn position(t: u64, duration: u64, span: f64) -> f64 {
    4. * ((t * (span as u64 / 4) + duration / 2) / duration) as f64
}

pub(super) fn marker_tag(marker: &TimingMarker, unit: &str) -> String {
    format!(
        "{}{}  {} {unit}",
        if marker.deadline { "DEADLINE  " } else { "" },
        marker.label,
        marker.at
    )
}

fn timing(
    view: &View,
    duration: u64,
    unit: &str,
    markers: &[TimingMarker],
) -> Result<(GridSize, Plan)> {
    if !(1..=1_000_000_000).contains(&duration)
        || !(1..=6).contains(&view.nodes.len())
        || markers.len() > 6
        || !view.edges.is_empty()
    {
        return Err(invalid(
            "timing_diagram needs duration 1..1000000000, 1..6 tracks, at most six markers and no edges",
        ));
    }
    label(unit, 12, true)?;
    let mut ids = BTreeSet::new();
    let mut times = Vec::new();
    let mut min_span = 480_f64;
    for marker in markers {
        object_id(&marker.id)?;
        label(&marker.label, 60, true)?;
        if marker.at > duration || !ids.insert(&marker.id) {
            return Err(invalid(
                "timing markers need distinct IDs and times within the horizon",
            ));
        }
        min_span = min_span.max(text::width(&marker_tag(marker, unit), 9.) + 24.);
        times.push(marker.at);
    }
    times.sort_unstable();
    times.dedup();
    for pair in times.windows(2) {
        min_span = min_span.max(4. * duration as f64 / (pair[1] - pair[0]) as f64);
    }
    let mut left = 120_f64;
    for node in &view.nodes {
        let NodeData::TimingTrack { segments } = &node.data else {
            return Err(invalid("timing_diagram requires timing_track nodes"));
        };
        left = left.max(snap(text::width(&node.label, 12.) + 56.));
        if !(1..=128).contains(&segments.len()) {
            return Err(invalid("a timing track needs 1..128 segments"));
        }
        let mut start = 0;
        for s in segments {
            label(&s.label, 80, false)?;
            if s.until <= start || s.until > duration {
                return Err(invalid(
                    "segment until values must increase strictly within the duration",
                ));
            }
            let edge = if s.state == WaveformState::Value {
                24.
            } else {
                4.
            };
            min_span = min_span.max(edge * duration as f64 / (s.until - start) as f64);
            if !s.label.is_empty() {
                let mut prev = start;
                let mut widest = 0;
                for stop in times
                    .iter()
                    .copied()
                    .filter(|&t| t > start && t < s.until)
                    .chain([s.until])
                {
                    widest = widest.max(stop - prev);
                    prev = stop;
                }
                min_span = min_span
                    .max((text::width(&s.label, 9.) + 32.) * duration as f64 / widest as f64);
            }
            start = s.until;
        }
        if start != duration {
            return Err(invalid(
                "the final segment must end at the diagram duration",
            ));
        }
    }
    let right = snap(text::width(&format!("{duration} {unit}"), 9.) / 2.) + 24.;
    let width = GridSize::new(view, left + min_span + right, 160.)?.width;
    let span = width - left - right;
    let mut cursors = Vec::<(Rect, String)>::new();
    let mut height = 0_f64;
    for marker in markers {
        let tag = marker_tag(marker, unit);
        let w = 2. * snap((text::width(&tag, 9.) + 20.) / 2.);
        let cx = left + position(marker.at, duration, span);
        let mut b = box_at((cx - w / 2.).clamp(left, left + span - w), 0., w, 24.);
        while cursors
            .iter()
            .any(|(r, _)| r.y == b.y && r.x < b.right() + 8. && b.x < r.right() + 8.)
        {
            b.y += 32.;
        }
        height = height.max(b.bottom() + 16.);
        cursors.push((b, tag));
    }
    let h = height + view.nodes.len() as f64 * 72. + 48.;
    let sheet = GridSize::new(view, width, h + 48.)?;
    let top = sheet.top(h) + height;
    for (b, _) in &mut cursors {
        b.y = top - b.bottom() - 16.;
    }
    Ok((
        sheet,
        Plan::Timing(Timing {
            left,
            span,
            top,
            cursors,
        }),
    ))
}

impl Timing {
    fn draw(&self, c: &mut Canvas<'_>, view: &View, _sheet: GridSize) -> Result<()> {
        let Layout::TimingDiagram {
            duration,
            unit,
            markers,
        } = &view.layout
        else {
            return Err(invalid("missing timing horizon"));
        };
        let duration = *duration;
        let x = |t| self.left + position(t, duration, self.span);
        let bottom = self.top + view.nodes.len() as f64 * 72.;
        let end = format!("{duration} {unit}");
        let clearance = text::width(&end, 9.) + 16.;
        let count = [10, 8, 5, 4, 2, 1]
            .into_iter()
            .find(|&n| duration % n == 0 && self.span / n as f64 >= clearance)
            .unwrap_or(1);
        c.rect(box_at(self.left, bottom, self.span, 0.), "rgd-rule", 0.)?;
        for i in 0..=count {
            let at = i * duration / count;
            c.rect(box_at(x(at), bottom, 0., 8.), "rgd-rule", 0.)?;
            let tick = if at == duration {
                end.clone()
            } else {
                at.to_string()
            };
            c.text(x(at), bottom + 28., &tick, "technical", "middle")?;
        }
        let mut cursor_x: Vec<_> = markers.iter().map(|m| x(m.at)).collect();
        cursor_x.sort_by(f64::total_cmp);
        for (i, node) in view.nodes.iter().enumerate() {
            let NodeData::TimingTrack { segments } = &node.data else {
                return Err(invalid("missing track"));
            };
            let y = self.top + i as f64 * 72.;
            let b = box_at(24., y, self.left + self.span - 24., 72.);
            c.node_open(node, "")?;
            c.bounds(box_at(24., y + 12., self.left - 40., 48.), panel(node), 4.)?;
            c.name(32., y + 40., &node.label, self.left - 56., "start")?;
            let (high, low) = (y + 20., y + 52.);
            let mut start = 0;
            let mut previous = None;
            for s in segments {
                let (a, z) = (x(start), x(s.until));
                let band = box_at(a, high, z - a, 32.);
                match s.state {
                    WaveformState::Low | WaveformState::High => {
                        let level = if s.state == WaveformState::High {
                            high
                        } else {
                            low
                        };
                        let before = previous.unwrap_or(level);
                        c.shape_path(
                            &format!("M{a} {before} V{level} H{z}"),
                            "rgd-connector rgd-link",
                            false,
                            Marker::None,
                        )?;
                        previous = Some(level);
                    }
                    WaveformState::Idle => c.rect(box_at(a, low, z - a, 0.), "rgd-rule", 0.)?,
                    WaveformState::Executing => c.bounds(band, "rgd-focal", 0.)?,
                    WaveformState::Blocked => c.bounds(band, "rgd-box rgd-boundary", 0.)?,
                    WaveformState::Value => {
                        let (u, v, mid) = (a + 8., z - 8., y + 36.);
                        c.shape_path(
                            &format!("M{a} {mid} L{u} {high} H{v} L{z} {mid} L{v} {low} H{u} Z"),
                            "rgd-box",
                            false,
                            Marker::None,
                        )?;
                    }
                }
                if !matches!(s.state, WaveformState::Low | WaveformState::High) {
                    previous = None;
                }
                if !s.label.is_empty() {
                    let mut left = a;
                    let mut free = (a, a);
                    for right in cursor_x
                        .iter()
                        .copied()
                        .filter(|&t| t > a && t < z)
                        .chain([z])
                    {
                        if right - left > free.1 - free.0 {
                            free = (left, right);
                        }
                        left = right;
                    }
                    c.text(
                        free.0.midpoint(free.1),
                        y + 40.,
                        &s.label,
                        "technical",
                        "middle",
                    )?;
                }
                start = s.until;
            }
            c.finish_node(node, b)?;
        }
        for (marker, (b, tag)) in markers.iter().zip(&self.cursors) {
            let class = if marker.deadline {
                "rgd-connector rgd-accent"
            } else {
                "rgd-connector rgd-muted"
            };
            c.shape_path(
                &format!("M{} {} V{bottom}", x(marker.at), self.top - 8.),
                class,
                true,
                Marker::None,
            )?;
            c.rect(
                *b,
                if marker.deadline {
                    "rgd-focal"
                } else {
                    "rgd-surface"
                },
                4.,
            )?;
            c.text(b.cx(), b.y + 16., tag, "technical", "middle")?;
        }
        Ok(())
    }
}

struct Tree {
    graph: Dag,
    boxes: Vec<Rect>,
    labels: Vec<Vec<String>>,
    skip: f64,
}

pub(super) fn gate_label(gate: FaultGate) -> String {
    match gate {
        FaultGate::And {} => "AND".into(),
        FaultGate::Or {} => "OR".into(),
        FaultGate::Voting { at_least, of } => format!("{at_least} of {of}"),
    }
}

fn fault(view: &View, root: &str) -> Result<(GridSize, Plan)> {
    let mut graph = dag(view, Relation::SupportedBy)?;
    let top = index(view, root)?;
    if view.nodes.len() > 12 || graph.levels[0] != [top] {
        return Err(invalid(
            "fault_tree needs 2..12 events and exactly one root named by top_event",
        ));
    }
    let mut width = 152_f64;
    for (i, node) in view.nodes.iter().enumerate() {
        let NodeData::FaultEvent { event_kind, gate } = node.data else {
            return Err(invalid("fault_tree requires fault_event nodes"));
        };
        let children = graph.links.iter().filter(|&&(a, _)| a == i).count();
        if (event_kind == FaultEventKind::Intermediate) != (children > 0)
            || gate.is_some() != (children > 0)
        {
            return Err(invalid(
                "only intermediate events have a gate and children. Leaf events must have neither",
            ));
        }
        if let Some(FaultGate::Voting { at_least, of }) = gate
            && (of as usize != children || at_least == 0 || at_least > of)
        {
            return Err(invalid(
                "voting needs 1 <= at_least <= of, with of equal to the number of children",
            ));
        }
        let mut measure = 128.;
        while text::lines(&node.label, measure, 12., 2).is_err() && measure < 1200. {
            measure += 8.;
        }
        width = width.max(measure + 24.);
    }
    order_columns(&mut graph.levels, &graph.links, view.nodes.len());
    let labels = view
        .nodes
        .iter()
        .map(|node| text::lines(&node.label, width - 24., 12., 2))
        .collect::<Result<_>>()?;
    let max = graph.levels.iter().map(Vec::len).max().unwrap_or(1);
    let extent = max as f64 * (width + 32.) - 32.;
    let skip = graph
        .links
        .iter()
        .filter(|&&(a, b)| graph.rank[b] > graph.rank[a] + 1)
        .count() as f64
        * 16.;
    let height = graph.levels.len() as f64 * 168. - 52.;
    let sheet = GridSize::new(view, extent + 64. + skip, height + 48.)?;
    let mut boxes = vec![box_at(0., 0., width, 112.); view.nodes.len()];
    for (rank, level) in graph.levels.iter().enumerate() {
        let row = (width + 32.) * level.len() as f64 - 32.;
        for (slot, &i) in level.iter().enumerate() {
            boxes[i].x = sheet.left(row + skip) + slot as f64 * (width + 32.);
            boxes[i].y = sheet.top(height) + 168. * rank as f64;
        }
    }
    Ok((
        sheet,
        Plan::Fault(Tree {
            graph,
            boxes,
            labels,
            skip,
        }),
    ))
}

impl Tree {
    fn draw(&self, c: &mut Canvas<'_>, view: &View, sheet: GridSize) -> Result<()> {
        let mut outside = sheet.width - self.skip - 12.;
        for (j, &(a, b)) in self.graph.links.iter().enumerate() {
            let (parent, child) = (self.boxes[a], self.boxes[b]);
            let (x, y) = (parent.cx(), parent.bottom());
            let mut parents: Vec<_> = self
                .graph
                .links
                .iter()
                .filter_map(|&(u, v)| (v == b).then_some(u))
                .collect();
            parents.sort_by(|&u, &v| self.boxes[u].x.total_cmp(&self.boxes[v].x));
            let slot = parents
                .iter()
                .position(|&i| i == a)
                .ok_or_else(|| invalid("missing parent"))?;
            let target = child.cx() + 8. * (2. * slot as f64 + 1. - parents.len() as f64);
            let level = &self.graph.levels[self.graph.rank[a]];
            // Only gates need a fan-out track. With twelve edges at most
            // six gates can share a non-root level (one edge in and one out).
            let offset = level
                .iter()
                .copied()
                .take_while(|&i| i != a)
                .filter(|&i| {
                    matches!(
                        view.nodes[i].data,
                        NodeData::FaultEvent { gate: Some(_), .. }
                    )
                })
                .count();
            let fork = y + 12. + 4. * offset as f64;
            let mut corners = vec![(x, y), (x, fork)];
            if self.graph.rank[b] > self.graph.rank[a] + 1 {
                corners.extend([
                    (outside, fork),
                    (outside, child.y - 16.),
                    (target, child.y - 16.),
                ]);
                outside += 16.;
            } else if x != target {
                corners.push((target, fork));
            }
            corners.push((target, child.y));
            c.polyline(Some(&view.edges[j]), &corners, false, Marker::None)?;
        }
        for (i, node) in view.nodes.iter().enumerate() {
            let NodeData::FaultEvent { event_kind, gate } = node.data else {
                return Err(invalid("missing fault event"));
            };
            let b = self.boxes[i];
            let x = b.cx();
            c.node_open(node, "")?;
            c.bounds(box_at(b.x, b.y, b.width, 56.), panel(node), 4.)?;
            let first = if self.labels[i].len() == 1 { 32. } else { 20. };
            for (j, line) in self.labels[i].iter().enumerate() {
                c.name(
                    x,
                    b.y + first + 20. * j as f64,
                    line,
                    b.width - 24.,
                    "middle",
                )?;
            }
            let top = b.y + 72.;
            let bottom = b.bottom();
            c.rect(box_at(x, b.y + 56., 0., 16.), "rgd-connector rgd-muted", 0.)?;
            if let Some(gate) = gate {
                let label = gate_label(gate);
                let half = snap(text::width(&label, 9.) / 2. + 12.).max(24.);
                let (l, r) = (x - half, x + half);
                let path = if matches!(gate, FaultGate::Or {}) {
                    let middle = top + 12.;
                    format!(
                        "M{x} {top} Q{l} {middle} {l} {bottom} Q{x} {} {r} {bottom} Q{r} {middle} {x} {top} Z",
                        bottom - 16.
                    )
                } else {
                    let y = top + 24.;
                    format!(
                        "M{l} {bottom} V{y} C{l} {} {r} {} {r} {y} V{bottom} Z",
                        top - 8.,
                        top - 8.
                    )
                };
                c.shape_path(&path, "rgd-box", false, Marker::None)?;
                c.text(x, top + 24., &label, "technical", "middle")?;
                if matches!(gate, FaultGate::Or {}) {
                    c.rect(
                        box_at(x, bottom - 8., 0., 8.),
                        "rgd-connector rgd-muted",
                        0.,
                    )?;
                }
            } else {
                let mid = top + 20.;
                match event_kind {
                    FaultEventKind::Basic => c.circle(x, mid, 20., "rgd-box")?,
                    FaultEventKind::Conditioning => c.ellipse(x, mid, 32., 20., "rgd-box")?,
                    FaultEventKind::Undeveloped => c.shape_path(
                        &format!(
                            "M{x} {top} L{} {mid} L{x} {bottom} L{} {mid} Z",
                            x + 20.,
                            x - 20.
                        ),
                        "rgd-box",
                        false,
                        Marker::None,
                    )?,
                    FaultEventKind::External => c.shape_path(
                        &format!(
                            "M{x} {top} L{} {mid} V{bottom} H{} V{mid} Z",
                            x + 20.,
                            x - 20.
                        ),
                        "rgd-box",
                        false,
                        Marker::None,
                    )?,
                    FaultEventKind::Intermediate => return Err(invalid("missing fault gate")),
                }
            }
            c.finish_node(node, b)?;
        }
        Ok(())
    }
}

// The inspector and the printed drawing share the same exact calculations.
pub(super) struct Readings {
    pub heading: String,
    pub nodes: Vec<String>,
    pub edges: Vec<String>,
}

fn computed_details(view: &View, plan: Plan) -> Result<Option<Readings>> {
    match plan {
        Plan::Schedule(s) => {
            let mut edges = Vec::with_capacity(view.edges.len());
            for &link in &s.graph.links {
                edges.push(if s.critical(link)? {
                    "Critical dependency".into()
                } else {
                    "Noncritical dependency".into()
                });
            }
            Ok(Some(Readings {
                heading: s.finish,
                nodes: s.tasks.iter().map(|t| t.summary()).collect(),
                edges,
            }))
        }
        Plan::Sankey(s) => {
            let Layout::Sankey { stages, unit } = &view.layout else {
                return Err(invalid("missing flow stages"));
            };
            let mut rows = Vec::with_capacity(s.bars.len());
            for bar in s.bars {
                let stage = at(stages, bar.column)?;
                rows.push(format!("{}, {}", stage.label, bar.totals));
            }
            let edges = view
                .edges
                .iter()
                .map(|e| {
                    format!("{} {}", e.quantity.as_deref().unwrap_or_default(), unit)
                        .trim_end()
                        .to_owned()
                })
                .collect();
            Ok(Some(Readings {
                heading: stages
                    .iter()
                    .map(|s| s.label.as_str())
                    .collect::<Vec<_>>()
                    .join(" to "),
                nodes: rows,
                edges,
            }))
        }
        _ => Ok(None),
    }
}
