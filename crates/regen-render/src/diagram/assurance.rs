// SPDX-License-Identifier: Apache-2.0
//! Assurance cases in Goal Structuring Notation (GSN Community Standard v3):
//! the element and relation rules of the `assurance_case` layout, the ranks
//! and side attachments it is arranged by, and the eight element outlines.
//! An assurance case drawn here is authored presentation data; it neither
//! checks an argument nor reads the evidence a Solution cites.
use super::canvas::*;
use super::model::*;
use super::text;
use regen_core::Result;
use std::collections::BTreeSet;

mod fans;

/// Readable budget of one assurance-case view: elements, relations, levels of
/// support and elements per level (a level counts the Contexts, Assumptions
/// and Justifications that stand beside its elements). A larger argument
/// moves a branch into a Module or Away Goal whose `child` view develops it.
pub(super) const MAX_NODES: usize = 12;
pub(super) const MAX_EDGES: usize = 16;
pub(super) const MAX_RANKS: usize = 6;
pub(super) const MAX_RANK_WIDTH: usize = 6;

/// Horizontal run of a Strategy's slanted sides.
const SLANT: f64 = 16.0;
/// Height of the strip under an element that holds its undeveloped or
/// uninstantiated mark.
const FOOT: f64 = 18.0;
/// The tab of a Module.
const TAB_HEIGHT: f64 = 10.0;
const TAB_WIDTH: f64 = 44.0;
/// The band of an Away Goal that names its module.
pub(super) const BAND: f64 = 24.0;
/// Corner radius of a Context.
const ROUND: f64 = 14.0;

fn fail(view: &View, message: &str) -> regen_core::Error {
    invalid(format!("assurance_case view '{}': {message}", view.id))
}

fn bounded(value: &str, maximum: usize, what: &str) -> Result<()> {
    if value.trim().is_empty()
        || value.chars().count() > maximum
        || value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(invalid(format!(
            "assurance-case {what} must be 1..{maximum} characters without controls"
        )));
    }
    Ok(())
}

/// Field rules of one element, whatever view it stands in.
pub(super) fn element(element: CaseElement<'_>) -> Result<()> {
    bounded(element.statement, 4096, "statement")?;
    if let Some(module) = element.module {
        bounded(module, 80, "module name")?;
    }
    if let Some(identifier) = element.claim_point {
        bounded(identifier, 80, "claim point identifier")?;
    }
    if let Some(evidence) = element.evidence {
        if evidence.path.len() > 1024 || !regen_core::portable_path(&evidence.path) {
            return Err(invalid(
                "evidence path must be a portable relative path: 1..1024 of A-Z a-z 0-9 . _ @ + / -, no empty, '.' or '..' segment",
            ));
        }
        if evidence.sha256.len() != 64
            || !evidence
                .sha256
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(invalid(
                "evidence sha256 must be 64 lowercase hexadecimal digits",
            ));
        }
        bounded(&evidence.kind, 40, "evidence kind")?;
        if let Some(class) = &evidence.class {
            bounded(class, 40, "evidence class")?;
        }
    }
    Ok(())
}

fn kind(view: &View, node: usize) -> Result<CaseKind> {
    view.nodes[node]
        .data
        .case()
        .map(|element| element.kind)
        .ok_or_else(|| fail(view, "every element must be a GSN element kind"))
}

fn position(view: &View, id: &str) -> Result<usize> {
    view.nodes
        .iter()
        .position(|node| node.id == id)
        .ok_or_else(|| fail(view, &format!("unknown element '{id}'")))
}

/// What a relation's `to` names: an element or, for a challenge to a
/// relationship (GSN 1:6.3.9), another relation of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Node(usize),
    Edge(usize),
}

/// The target of relation `edge`.
pub(super) fn target(view: &View, edge: &Edge) -> Result<Target> {
    if edge.relation == Relation::Challenges
        && let Some(other) = view.edges.iter().position(|other| other.id == edge.to)
    {
        return Ok(Target::Edge(other));
    }
    position(view, &edge.to).map(Target::Node)
}

/// The element a relation ends at for layout and routing: its target
/// element, or for a challenge to a relationship the element that
/// relationship leaves, followed through challenges to challenges.
pub(super) fn end(view: &View, edge: &Edge) -> Result<usize> {
    let mut current = edge;
    for _ in 0..=view.edges.len() {
        match target(view, current)? {
            Target::Node(node) => return Ok(node),
            Target::Edge(other) => {
                let other = &view.edges[other];
                if other.relation != Relation::Challenges {
                    return position(view, &other.from);
                }
                current = other;
            }
        }
    }
    Err(fail(view, "challenges to relationships form a loop"))
}

/// Structural rules of the view: which elements each relation may join
/// (GSN Community Standard v3, Table 1:2-2, the modular connections of
/// 1:4.2 for Away Goals and Modules, and Table 1:6-2 for challenges), a
/// supported-by graph without cycles, and the readable budget.
pub(super) fn validate(view: &View) -> Result<()> {
    if view.nodes.is_empty() || view.nodes.len() > MAX_NODES || view.edges.len() > MAX_EDGES {
        return Err(fail(
            view,
            &format!(
                "requires 1..={MAX_NODES} elements and at most {MAX_EDGES} relations; develop a branch in a Module or Away Goal child view"
            ),
        ));
    }
    let kinds: Vec<CaseKind> = (0..view.nodes.len())
        .map(|node| kind(view, node))
        .collect::<Result<_>>()?;
    for node in &view.nodes {
        if node.group.is_some() || node.stage.is_some() {
            return Err(fail(
                view,
                "group and stage are not applicable to GSN elements",
            ));
        }
    }
    // Goals and Away Goals (and Modules) a supported-by relation leaves for, per source.
    let inference = |from: usize| {
        view.edges
            .iter()
            .filter(|edge| {
                edge.relation == Relation::SupportedBy && edge.from == view.nodes[from].id
            })
            .filter(|edge| {
                position(view, &edge.to).is_ok_and(|to| {
                    matches!(
                        kinds[to],
                        CaseKind::Goal | CaseKind::AwayGoal | CaseKind::Module
                    )
                })
            })
            .count()
    };
    let mut pairs = BTreeSet::new();
    let mut context = vec![false; view.nodes.len()];
    for (index, edge) in view.edges.iter().enumerate() {
        let from = position(view, &edge.from)?;
        let to = target(view, edge)?;
        if !edge.label.is_empty() || edge.optional {
            return Err(fail(
                view,
                "GSN relations carry no label and are not optional; describe a relation in its description",
            ));
        }
        if !pairs.insert((from, edge.to.as_str())) {
            return Err(fail(view, "two relations join the same pair of elements"));
        }
        if let Some(identifier) = &edge.claim_point {
            // GSN 1:5.2.1 and 1:5.3.3: a claim point decorates a supported_by or
            // in_context_of relation, never one leg below a Strategy.
            if !matches!(edge.relation, Relation::SupportedBy | Relation::InContextOf) {
                return Err(fail(
                    view,
                    "a claim point decorates a supported_by or in_context_of relation",
                ));
            }
            if edge.relation == Relation::SupportedBy && kinds[from] == CaseKind::Strategy {
                return Err(fail(
                    view,
                    "a claim point on one leg below a Strategy is ambiguous; place it on the relation from the Goal to the Strategy (GSN 1:5.3.3)",
                ));
            }
            bounded(identifier, 80, "claim point identifier")?;
        }
        let source = kinds[from];
        let node_target = |what: &str| match to {
            Target::Node(node) => Ok(node),
            Target::Edge(_) => Err(fail(
                view,
                &format!("{what} runs to an element, not to a relationship"),
            )),
        };
        match edge.relation {
            Relation::SupportedBy => {
                let to = node_target("supported_by")?;
                let target = kinds[to];
                // Table 1:2-2 and, for Away Goals and Modules, 1:4.2.
                let allowed = match source {
                    CaseKind::Goal => matches!(
                        target,
                        CaseKind::Goal
                            | CaseKind::Strategy
                            | CaseKind::Solution
                            | CaseKind::AwayGoal
                            | CaseKind::Module
                    ),
                    CaseKind::Strategy => matches!(target, CaseKind::Goal | CaseKind::AwayGoal),
                    _ => false,
                };
                if !allowed {
                    return Err(fail(
                        view,
                        &format!(
                            "supported_by runs from a Goal to a Goal, Strategy, Solution, Away Goal or Module, or from a Strategy to a Goal or Away Goal; not from {} to {}",
                            source.label(),
                            target.label()
                        ),
                    ));
                }
                if view.nodes[from]
                    .data
                    .case()
                    .is_some_and(|element| element.undeveloped)
                {
                    return Err(fail(
                        view,
                        "an undeveloped element has no supporting element",
                    ));
                }
            }
            Relation::InContextOf => {
                let to = node_target("in_context_of")?;
                let target = kinds[to];
                let allowed = matches!(source, CaseKind::Goal | CaseKind::Strategy)
                    && (target.contextual()
                        || matches!(target, CaseKind::AwayGoal | CaseKind::Module));
                if !allowed {
                    return Err(fail(
                        view,
                        &format!(
                            "in_context_of runs from a Goal or Strategy to a Context, Assumption, Justification, Away Goal or Module; not from {} to {}",
                            source.label(),
                            target.label()
                        ),
                    ));
                }
                context[to] = true;
            }
            Relation::Challenges => {
                // Table 1:6-2: a goal or a solution (in any of their forms, 1:6.2.6) challenges.
                if !matches!(
                    source,
                    CaseKind::Goal | CaseKind::AwayGoal | CaseKind::Solution
                ) {
                    return Err(fail(
                        view,
                        &format!(
                            "challenges runs from a Goal, Away Goal or Solution; not from {}",
                            source.label()
                        ),
                    ));
                }
                match to {
                    Target::Node(node) if node == from => {
                        return Err(fail(view, "an element does not challenge itself"));
                    }
                    Target::Edge(other) if other == index => {
                        return Err(fail(view, "a relationship does not challenge itself"));
                    }
                    Target::Edge(other) => {
                        // 1:6.3.12: the inference to several supporting goals is
                        // indivisible; it is challenged through its Strategy.
                        let challenged = &view.edges[other];
                        if challenged.relation == Relation::SupportedBy {
                            let parent = position(view, &challenged.from)?;
                            let child = position(view, &challenged.to)?;
                            if matches!(
                                kinds[child],
                                CaseKind::Goal | CaseKind::AwayGoal | CaseKind::Module
                            ) && inference(parent) > 1
                            {
                                return Err(fail(
                                    view,
                                    "a challenge to an inference with several supporting goals targets the Strategy that states it (GSN 1:6.3.12); insert a Strategy",
                                ));
                            }
                        }
                    }
                    Target::Node(_) => {}
                }
            }
            _ => {
                return Err(fail(
                    view,
                    "relations are supported_by, in_context_of or challenges",
                ));
            }
        }
    }
    for (node, kind) in kinds.iter().enumerate() {
        if kind.contextual() && !context[node] {
            return Err(fail(
                view,
                &format!(
                    "{} '{}' needs an in_context_of relation from the element it qualifies",
                    kind.label(),
                    view.nodes[node].id
                ),
            ));
        }
    }
    let (bands, _) = bands(view)?;
    if bands.len() > MAX_RANKS {
        return Err(fail(
            view,
            &format!(
                "at most {MAX_RANKS} levels of support; develop a branch in a Module or Away Goal child view"
            ),
        ));
    }
    if bands.iter().any(|band| band.len() > MAX_RANK_WIDTH) {
        return Err(fail(
            view,
            &format!(
                "at most {MAX_RANK_WIDTH} elements per level, counting the ones beside them; develop a branch in a child view"
            ),
        ));
    }
    Ok(())
}

/// For each element, the element it stands beside, if any.
pub(super) type Anchors = Vec<Option<usize>>;

/// Levels of support and side attachments. Every element that is not
/// contextual stands on the longest supported-by path from a top element; a
/// Context, Assumption or Justification (or an Away Goal or Module in context)
/// stands beside the first element that names it, and a challenging element
/// without support of its own beside what it challenges (for a relationship,
/// beside the element the relationship leaves). Members of a level keep
/// source order, each followed by the elements beside it.
pub(super) fn bands(view: &View) -> Result<(Vec<Vec<usize>>, Anchors)> {
    let count = view.nodes.len();
    let mut anchors: Anchors = vec![None; count];
    let mut supports: Vec<(usize, usize)> = Vec::new();
    let mut challenges: Vec<(usize, usize)> = Vec::new();
    for edge in &view.edges {
        let from = position(view, &edge.from)?;
        match edge.relation {
            Relation::SupportedBy => supports.push((from, position(view, &edge.to)?)),
            Relation::InContextOf => {
                let to = position(view, &edge.to)?;
                if anchors[to].is_none() {
                    anchors[to] = Some(from);
                }
            }
            Relation::Challenges => challenges.push((from, end(view, edge)?)),
            _ => {}
        }
    }
    // Anything with support of its own stands in its level.
    for &(_, to) in &supports {
        anchors[to] = None;
    }
    let supported: BTreeSet<usize> = supports.iter().map(|&(_, to)| to).collect();
    // The element a chain of anchors finally stands beside.
    let root = |anchors: &Anchors, mut node: usize| {
        for _ in 0..=count {
            match anchors[node] {
                Some(next) => node = next,
                None => return Some(node),
            }
        }
        None
    };
    for (from, to) in challenges {
        if anchors[from].is_none() && !supported.contains(&from) && root(&anchors, to) != Some(from)
        {
            anchors[from] = Some(to);
        }
    }
    let anchors: Anchors = (0..count)
        .map(|node| {
            anchors[node]
                .map(|_| {
                    root(&anchors, node)
                        .ok_or_else(|| fail(view, "elements stand beside each other in a loop"))
                })
                .transpose()
        })
        .collect::<Result<_>>()?;
    let mut incoming = vec![0usize; count];
    for &(_, to) in &supports {
        incoming[to] += 1;
    }
    let mut rank = vec![0usize; count];
    let mut ready: Vec<usize> = (0..count).filter(|&node| incoming[node] == 0).collect();
    let mut visited = 0;
    while let Some(node) = ready.pop() {
        visited += 1;
        for &(from, to) in &supports {
            if from == node {
                rank[to] = rank[to].max(rank[node] + 1);
                incoming[to] -= 1;
                if incoming[to] == 0 {
                    ready.push(to);
                }
            }
        }
    }
    if visited != count {
        return Err(fail(view, "supported_by relations form a cycle"));
    }
    // An element beside another takes its level; what it is supported by
    // then stands below it.
    let mut settled = false;
    for _ in 0..=count {
        let mut changed = false;
        for node in 0..count {
            if let Some(anchor) = anchors[node]
                && rank[node] != rank[anchor]
            {
                rank[node] = rank[anchor];
                changed = true;
            }
        }
        for &(from, to) in &supports {
            if rank[to] < rank[from] + 1 {
                rank[to] = rank[from] + 1;
                changed = true;
            }
        }
        if !changed {
            settled = true;
            break;
        }
    }
    if !settled {
        return Err(fail(
            view,
            "a challenging element is supported by what it challenges",
        ));
    }
    let levels = rank.iter().copied().max().unwrap_or(0) + 1;
    let mut bands: Vec<Vec<usize>> = vec![Vec::new(); levels];
    for node in (0..count).filter(|&node| anchors[node].is_none()) {
        bands[rank[node]].push(node);
        bands[rank[node]].extend((0..count).filter(|&other| anchors[other] == Some(node)));
    }
    bands.retain(|band| !band.is_empty());
    Ok((bands, anchors))
}

/// Route each challenge to a relationship onto that relationship (GSN
/// 1:6.3.9): from the challenging element, which stands beside the element
/// the relationship leaves, to the middle of the relationship's longest
/// segment, arriving square to it. Challenges to challenges follow the
/// routes they target.
pub(super) fn challenge_relationships(
    view: &View,
    bounds: &[Rect],
    routed: &mut [super::routing::Routed],
) -> Result<()> {
    fans::apply(view, bounds, routed)?;
    let mut pending: Vec<(usize, usize)> = Vec::new();
    for (index, edge) in view.edges.iter().enumerate() {
        if let Target::Edge(other) = target(view, edge)? {
            pending.push((index, other));
        }
    }
    for _ in 0..=view.edges.len() {
        if pending.is_empty() {
            return Ok(());
        }
        let waiting: BTreeSet<usize> = pending.iter().map(|&(index, _)| index).collect();
        let mut rest = Vec::new();
        for (index, other) in pending {
            if waiting.contains(&other) {
                rest.push((index, other));
                continue;
            }
            let (goal, horizontal) = middle(&routed[other].points);
            let source = position(view, &view.edges[index].from)?;
            let (node, area) = (&view.nodes[source], bounds[source]);
            let outline = outline(node).ok_or_else(|| invalid("assurance-case element closure"))?;
            let side = if goal.y > area.bottom() {
                Side::Bottom
            } else if goal.y < area.y {
                Side::Top
            } else if goal.x > area.right() {
                Side::Right
            } else {
                Side::Left
            };
            let start = match side {
                Side::Bottom => project(
                    outline,
                    area,
                    side,
                    Point {
                        x: area.cx(),
                        y: area.bottom(),
                    },
                ),
                Side::Top => project(
                    outline,
                    area,
                    side,
                    Point {
                        x: area.cx(),
                        y: area.y,
                    },
                ),
                Side::Right => project(
                    outline,
                    area,
                    side,
                    Point {
                        x: area.right(),
                        y: goal.y,
                    },
                ),
                Side::Left => project(
                    outline,
                    area,
                    side,
                    Point {
                        x: area.x,
                        y: goal.y,
                    },
                ),
            };
            let vertical_start = matches!(side, Side::Top | Side::Bottom);
            let candidates: Vec<Vec<Point>> = match (vertical_start, horizontal) {
                // Leave downward or upward, turn once, arrive across a vertical segment.
                (true, false) => vec![vec![
                    start,
                    Point {
                        x: start.x,
                        y: goal.y,
                    },
                    goal,
                ]],
                (true, true) if (start.x - goal.x).abs() < 0.5 => vec![vec![
                    start,
                    Point {
                        x: start.x,
                        y: goal.y,
                    },
                ]],
                // Turn twice, on the first level between them that no other line runs along.
                (true, true) => {
                    let middle = ((start.y + goal.y) / 2.0).round();
                    let (low, high) = (start.y.min(goal.y) + 6.0, start.y.max(goal.y) - 6.0);
                    (0..13)
                        .map(|step: i32| {
                            middle
                                + f64::from(if step % 2 == 0 {
                                    step / 2
                                } else {
                                    -(step + 1) / 2
                                }) * 6.0
                        })
                        .filter(|turn| (low..=high).contains(turn))
                        .map(|turn| {
                            vec![
                                start,
                                Point {
                                    x: start.x,
                                    y: turn,
                                },
                                Point { x: goal.x, y: turn },
                                goal,
                            ]
                        })
                        .collect()
                }
                (false, false) if (start.y - goal.y).abs() < 0.5 => vec![vec![
                    start,
                    Point {
                        x: goal.x,
                        y: start.y,
                    },
                ]],
                (false, _) => vec![vec![
                    start,
                    Point {
                        x: goal.x,
                        y: start.y,
                    },
                    goal,
                ]],
            };
            let others: Vec<&[Point]> = routed
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, route)| route.points.as_slice())
                .collect();
            let boxes: Vec<Rect> = bounds
                .iter()
                .enumerate()
                .filter(|(node, _)| *node != source)
                .map(|(_, rect)| *rect)
                .collect();
            let fallback = candidates
                .first()
                .cloned()
                .unwrap_or_else(|| vec![start, goal]);
            let chosen = candidates
                .into_iter()
                .find(|points| clear(points, &others, &boxes))
                .unwrap_or(fallback);
            routed[index].points = chosen;
        }
        pending = rest;
    }
    Err(fail(view, "challenges to relationships form a loop"))
}

/// Whether a challenge's line runs along no other line and through no element.
fn clear(points: &[Point], others: &[&[Point]], boxes: &[Rect]) -> bool {
    let overlap =
        |a: f64, b: f64, c: f64, d: f64| a.max(b).min(c.max(d)) - a.min(b).max(c.min(d)) > 1.0;
    points.windows(2).all(|leg| {
        let across = (leg[0].y - leg[1].y).abs() < 0.01;
        others.iter().all(|route| {
            route.windows(2).all(|other| {
                let other_across = (other[0].y - other[1].y).abs() < 0.01;
                match (across, other_across) {
                    (true, true) => {
                        (leg[0].y - other[0].y).abs() >= 4.0
                            || !overlap(leg[0].x, leg[1].x, other[0].x, other[1].x)
                    }
                    (false, false) => {
                        (leg[0].x - other[0].x).abs() >= 4.0
                            || !overlap(leg[0].y, leg[1].y, other[0].y, other[1].y)
                    }
                    _ => true,
                }
            })
        }) && boxes.iter().all(|area| {
            let (left, right) = (leg[0].x.min(leg[1].x), leg[0].x.max(leg[1].x));
            let (top, bottom) = (leg[0].y.min(leg[1].y), leg[0].y.max(leg[1].y));
            right <= area.x + 0.5
                || left >= area.right() - 0.5
                || bottom <= area.y + 0.5
                || top >= area.bottom() - 0.5
        })
    })
}

/// The middle of a route's longest segment, and whether that segment runs across.
fn middle(points: &[Point]) -> (Point, bool) {
    let point = super::routing::mark_point(points);
    let horizontal = points.windows(2).any(|pair| {
        (pair[0].y - pair[1].y).abs() < 0.01
            && (pair[0].y - point.y).abs() < 0.01
            && point.x >= pair[0].x.min(pair[1].x)
            && point.x <= pair[0].x.max(pair[1].x)
            && (pair[0].x - pair[1].x).abs() > 0.01
    });
    (point, horizontal)
}

/// The outline of an element kind, with the marks that take room under it.
pub(super) fn outline(node: &Node) -> Option<Outline> {
    let element = node.data.case()?;
    Some(Outline {
        form: match element.kind {
            CaseKind::Goal | CaseKind::AwayGoal | CaseKind::Module => Form::Rect,
            CaseKind::Strategy => Form::Slanted,
            CaseKind::Context => Form::Round,
            CaseKind::Solution => Form::Circle,
            CaseKind::Assumption | CaseKind::Justification => Form::Ellipse,
        },
        foot: element.undeveloped || element.uninstantiated || element.claim_point.is_some(),
        tab: element.kind == CaseKind::Module,
    })
}

/// The part of an element's box its outline occupies: the box less the
/// Module tab above and the mark strip below.
pub(super) fn body(outline: Outline, bounds: Rect) -> Rect {
    let top = if outline.tab { TAB_HEIGHT } else { 0.0 };
    let foot = if outline.foot { FOOT } else { 0.0 };
    Rect {
        x: bounds.x,
        y: bounds.y + top,
        width: bounds.width,
        height: (bounds.height - top - foot).max(1.0),
    }
}

/// Radii and centre of a round outline.
fn ellipse(form: Form, body: Rect) -> (f64, f64, f64, f64) {
    let (a, b) = if form == Form::Circle {
        let r = body.width.min(body.height) / 2.0;
        (r, r)
    } else {
        (body.width / 2.0, body.height / 2.0)
    };
    (body.cx(), body.cy(), a, b)
}

/// Move an attachment point from the element's box onto its outline, along
/// the line that leaves that side, so a relation stays orthogonal and meets
/// the drawn shape.
pub(super) fn project(outline: Outline, bounds: Rect, side: Side, mut point: Point) -> Point {
    let body = body(outline, bounds);
    let along = |value: f64, low: f64, high: f64| value.clamp(low, high.max(low));
    if matches!(side, Side::Left | Side::Right) {
        point.y = along(point.y, body.y + 4.0, body.bottom() - 4.0);
    }
    match outline.form {
        Form::Rect | Form::Round => match side {
            Side::Top => {
                point.y = if outline.tab && point.x <= bounds.x + TAB_WIDTH {
                    bounds.y
                } else {
                    body.y
                }
            }
            Side::Bottom => point.y = body.bottom(),
            Side::Left | Side::Right => {}
        },
        Form::Slanted => {
            let rise = body.height / SLANT;
            match side {
                Side::Top => {
                    point.y = body.y + ((body.x + SLANT - point.x).max(0.0) * rise).min(body.height)
                }
                Side::Bottom => {
                    point.y = body.bottom()
                        - ((point.x - (body.right() - SLANT)).max(0.0) * rise).min(body.height)
                }
                Side::Left => point.x = body.x + SLANT * (body.bottom() - point.y) / body.height,
                Side::Right => point.x = body.right() - SLANT * (point.y - body.y) / body.height,
            }
        }
        Form::Circle | Form::Ellipse => {
            let (cx, cy, a, b) = ellipse(outline.form, body);
            let reach = |offset: f64, radius: f64| {
                (1.0 - (offset / radius).clamp(-1.0, 1.0).powi(2)).sqrt()
            };
            match side {
                Side::Top => point.y = cy - b * reach(point.x - cx, a),
                Side::Bottom => point.y = cy + b * reach(point.x - cx, a),
                Side::Left => point.x = cx - a * reach(point.y - cy, b),
                Side::Right => point.x = cx + a * reach(point.y - cy, b),
            }
        }
    }
    point
}

struct Content {
    module: bool,
    width: f64,
    height: f64,
}

/// The text block of an element at a measure, widening it to fit its statement.
fn content(node: &Node, tag: &str, measure: f64) -> Content {
    let mut measure = measure;
    let (mut name_width, mut name_count) = text::fit(&node.label, measure, 12.0);
    while name_count > 3 && measure < 2048.0 {
        measure = (measure * 1.2).ceil();
        (name_width, name_count) = text::fit(&node.label, measure, 12.0);
    }
    let module = node.data.case().and_then(|element| element.module);
    let module_width = module.map_or(0.0, |name| text::width(name, 9.0) + 18.0);
    // A claim point's square and identifier sit at the right of the strip
    // under the element, clear of the marks centred there.
    let claim_width = node
        .data
        .case()
        .and_then(|element| element.claim_point)
        .map_or(0.0, |identifier| {
            2.0 * (text::width(identifier, 9.0) + CLAIM_SQUARE + 6.0) + 24.0
        });
    let width = name_width
        .max(tag_width(tag) + 24.0)
        .max(module_width)
        .max(claim_width)
        .max(24.0);
    let height = if tag.is_empty() { 0.0 } else { 20.0 }
        + f64::from(u32::try_from(name_count).unwrap_or(u32::MAX)) * 20.0;
    Content {
        module: module.is_some(),
        width,
        height,
    }
}

fn grid(value: f64) -> f64 {
    (value / 4.0).ceil() * 4.0
}

// GSN identifiers use the technical face at 12px rather than 11px.
fn tag_width(tag: &str) -> f64 {
    text::width(tag, 9.0) * (12.0 / 11.0)
}

/// The box of an element at a measure. Every box holds its outline, its
/// complete text and its marks.
pub(super) fn size(node: &Node, tag: &str, measure: f64) -> (f64, f64) {
    let Some(outline) = outline(node) else {
        return (96.0, 48.0);
    };
    let round = matches!(outline.form, Form::Circle | Form::Ellipse);
    let text = content(
        node,
        tag,
        if round {
            (measure * 0.8).max(96.0)
        } else {
            measure
        },
    );
    let band = if text.module { BAND } else { 0.0 };
    let (width, height) = match outline.form {
        Form::Rect => (
            grid(text.width + 32.0).max(96.0),
            grid(text.height + 24.0 + band).max(48.0),
        ),
        Form::Round => (
            grid(text.width + 32.0 + 8.0).max(96.0),
            grid(text.height + 24.0).max(48.0),
        ),
        Form::Slanted => (
            grid(text.width + 32.0 + 2.0 * SLANT).max(112.0),
            grid(text.height + 24.0).max(48.0),
        ),
        Form::Circle => {
            let diameter =
                grid((text.width * text.width + text.height * text.height).sqrt() + 16.0).max(64.0);
            (diameter, diameter)
        }
        Form::Ellipse => (
            grid((text.width + 20.0) * std::f64::consts::SQRT_2).max(96.0),
            grid((text.height + 8.0) * std::f64::consts::SQRT_2).max(48.0),
        ),
    };
    (
        width,
        height + if outline.tab { TAB_HEIGHT } else { 0.0 } + if outline.foot { FOOT } else { 0.0 },
    )
}

/// The accessible name of an element: kind, identifier, name, then the
/// status and marks a reader would otherwise only see as shape or colour.
fn title(node: &Node, challenge: Option<&str>) -> String {
    let Some(element) = node.data.case() else {
        return node.label.clone();
    };
    let mut title = format!(
        "{} {}: {}",
        element.kind.label(),
        identifier(node),
        node.label
    );
    if let Some(module) = element.module {
        title.push_str(&format!(". Module {module}"));
    }
    if let Some(status) = element.status {
        title.push_str(&format!(". Status: {}", status.label()));
    }
    if element.undeveloped {
        title.push_str(". Undeveloped");
    }
    if element.uninstantiated {
        title.push_str(". Uninstantiated");
    }
    if let Some(role) = challenge {
        title.push_str(". ");
        title.push_str(role);
    } else if element.defeated {
        title.push_str(". Defeated");
    }
    if let Some(identifier) = element.claim_point {
        title.push_str(&format!(". Claim point {identifier}"));
    }
    title
}

/// The identifier shown above an element's statement (GSN 1:2.1.2): the
/// element's own, or for an Away Goal the goal's identifier in its module (1:4.2).
pub(super) fn identifier(node: &Node) -> &str {
    node.data
        .case()
        .and_then(|element| element.goal)
        .unwrap_or(&node.id)
}

fn path(canvas: &mut Canvas<'_>, class: &str, role: Option<&str>, points: &[Point]) -> Result<()> {
    canvas.raw("<path")?;
    if let Some(role) = role {
        canvas.raw(" data-role=\"")?;
        canvas.raw(role)?;
        canvas.raw("\"")?;
    }
    canvas.raw(" class=\"")?;
    canvas.raw(class)?;
    canvas.raw("\" d=\"M")?;
    for (index, point) in points.iter().enumerate() {
        if index > 0 {
            canvas.raw(" L")?;
        }
        canvas.number(point.x)?;
        canvas.raw(" ")?;
        canvas.number(point.y)?;
    }
    canvas.raw(" Z\"/>")
}

/// Draw one element: its outline, text, marks and the anchor that selects it.
pub(super) fn draw(canvas: &mut Canvas<'_>, node: &Node, bounds: Rect, tag: &str) -> Result<()> {
    let (Some(outline), Some(element)) = (outline(node), node.data.case()) else {
        return Err(invalid("assurance-case element closure"));
    };
    let body = body(outline, bounds);
    let class = if node.focal {
        "rgd-box rgd-gsn rgd-focal"
    } else {
        "rgd-box rgd-gsn"
    };
    let challenge = canvas.node_challenge(node, element.defeated);
    canvas.node_open_titled(node, &title(node, challenge))?;
    let p = |x: f64, y: f64| Point { x, y };
    match outline.form {
        Form::Rect if outline.tab => {
            let tab = TAB_WIDTH.min(body.width / 2.0);
            path(
                canvas,
                class,
                Some("bounds"),
                &[
                    p(bounds.x, bounds.y),
                    p(bounds.x + tab, bounds.y),
                    p(bounds.x + tab, body.y),
                    p(body.right(), body.y),
                    p(body.right(), body.bottom()),
                    p(body.x, body.bottom()),
                ],
            )?;
        }
        Form::Rect => canvas.bounds(body, class, 2.0)?,
        Form::Round => canvas.bounds(body, class, ROUND.min(body.height / 2.0))?,
        Form::Slanted => path(
            canvas,
            class,
            Some("bounds"),
            &[
                p(body.x + SLANT, body.y),
                p(body.right(), body.y),
                p(body.right() - SLANT, body.bottom()),
                p(body.x, body.bottom()),
            ],
        )?,
        Form::Circle | Form::Ellipse => {
            let (cx, cy, a, b) = ellipse(outline.form, body);
            canvas.raw("<ellipse data-role=\"bounds\" class=\"")?;
            canvas.raw(class)?;
            canvas.raw("\" cx=\"")?;
            canvas.number(cx)?;
            canvas.raw("\" cy=\"")?;
            canvas.number(cy)?;
            canvas.raw("\" rx=\"")?;
            canvas.number(a)?;
            canvas.raw("\" ry=\"")?;
            canvas.number(b)?;
            canvas.raw("\"/>")?;
        }
    }
    let round = matches!(outline.form, Form::Circle | Form::Ellipse);
    // Text reads from the left edge of a box, and from the centre of a round outline.
    let inset = match outline.form {
        Form::Slanted => 16.0 + SLANT,
        Form::Round => 20.0,
        _ => 16.0,
    };
    let band = if element.module.is_some() { BAND } else { 0.0 };
    let area = Rect {
        x: body.x + inset,
        y: body.y,
        width: (body.width - 2.0 * inset).max(1.0),
        height: body.height - band,
    };
    let fixed = if tag.is_empty() { 0.0 } else { 20.0 };
    let block =
        |names: &[String]| fixed + f64::from(u32::try_from(names.len()).unwrap_or(u32::MAX)) * 20.0;
    let names = if round {
        // Inside a round outline the text takes the chord at the height of its
        // own block; a taller block has a shorter chord, so settle the two.
        let (_, _, a, b) = ellipse(outline.form, body);
        let chord = |height: f64| {
            (2.0 * a * (1.0 - (height / (2.0 * b)).min(1.0).powi(2)).sqrt() - 8.0).max(24.0)
        };
        let mut assumed = fixed + 20.0;
        let mut settled = None;
        for _ in 0..6 {
            let width = chord(assumed);
            let Ok(names) = text::lines(&node.label, width, 12.0, 3) else {
                break;
            };
            let height = block(&names);
            settled = Some(names);
            if height <= assumed + 0.1 {
                break;
            }
            assumed = height;
        }
        match settled {
            Some(found) => found,
            None => text::lines(&node.label, body.width - 8.0, 12.0, 3)?,
        }
    } else {
        text::lines(&node.label, area.width, 12.0, 3)?
    };
    let (origin, anchor) = if round {
        (body.cx(), "middle")
    } else {
        (area.x, "start")
    };
    let mut y = area.y + ((area.height - block(&names)) / 2.0).max(4.0);
    if !tag.is_empty() {
        let status = challenge.or_else(|| {
            if element.defeated {
                Some("Defeated")
            } else {
                element.status.map(CaseStatus::label)
            }
        });
        let tag_width = tag_width(tag);
        let start = if round {
            origin - tag_width.midpoint(24.0)
        } else {
            origin
        };
        canvas.text(start, y + 12.0, tag, "label", "start")?;
        if let Some(status) = status {
            canvas.raw(&format!(
                "<g class=\"rgd-status-mark\" data-rgd-state=\"{status}\" transform=\"translate("
            ))?;
            canvas.number(start + tag_width + 6.0)?;
            canvas.raw(" ")?;
            canvas.number(y - 2.0)?;
            canvas.raw(&format!(
                ")\" aria-hidden=\"true\"><path fill-rule=\"evenodd\" d=\"{}\"/></g>",
                super::case_outline::mark(status)
            ))?;
        }
        y += 20.0;
    }
    for line in &names {
        canvas.text(origin, y + 13.0, line, "name", anchor)?;
        y += 20.0;
    }
    if let Some(module) = element.module {
        // The band under an Away Goal names the module that develops it.
        let top = body.bottom() - BAND;
        canvas.rect(
            Rect {
                x: body.x,
                y: top,
                width: body.width,
                height: 0.0,
            },
            "rgd-gsn-band",
            0.0,
        )?;
        path(
            canvas,
            "rgd-gsn-module",
            None,
            &[
                p(body.x + 12.0, top + 8.0),
                p(body.x + 17.0, top + 8.0),
                p(body.x + 17.0, top + 10.0),
                p(body.x + 24.0, top + 10.0),
                p(body.x + 24.0, top + 17.0),
                p(body.x + 12.0, top + 17.0),
            ],
        )?;
        canvas.text(body.x + 30.0, top + 16.0, module, "technical", "start")?;
    }
    if let CaseKind::Assumption | CaseKind::Justification = element.kind {
        let letter = if element.kind == CaseKind::Assumption {
            "A"
        } else {
            "J"
        };
        canvas.text(
            body.right() - 4.0,
            body.bottom() - 2.0,
            letter,
            "name",
            "end",
        )?;
    }
    if outline.foot {
        let marks = usize::from(element.undeveloped) + usize::from(element.uninstantiated);
        let mut x = body.cx() - (marks as f64 - 1.0) * 9.0;
        let top = body.bottom() + 3.0;
        if element.undeveloped {
            path(
                canvas,
                "rgd-gsn-mark",
                None,
                &[
                    p(x, top),
                    p(x + 6.0, top + 6.0),
                    p(x, top + 12.0),
                    p(x - 6.0, top + 6.0),
                ],
            )?;
            x += 18.0;
        }
        if element.uninstantiated {
            path(
                canvas,
                "rgd-gsn-mark",
                None,
                &[p(x, top), p(x + 6.0, top + 11.0), p(x - 6.0, top + 11.0)],
            )?;
        }
        if let Some(identifier) = element.claim_point {
            // GSN 1:5.2.2: the claim point on the referenced artefact, at the
            // right of the strip, its identifier beside the square.
            let width = text::width(identifier, 9.0);
            let square = p(body.right() - width - CLAIM_SQUARE / 2.0 - 10.0, top + 6.0);
            claim_point(canvas, square, identifier, false)?;
        }
    }
    if element.defeated {
        // GSN 1:6.2.4: the Defeated decorator, a cross over the element.
        let inset = if round {
            body.width.min(body.height) * 0.15
        } else {
            6.0
        };
        let cross = Rect {
            x: body.x + inset,
            y: body.y + inset,
            width: (body.width - 2.0 * inset).max(1.0),
            height: (body.height - 2.0 * inset).max(1.0),
        };
        defeat(canvas, cross)?;
    }
    canvas.node_close()?;
    canvas.record_node(&node.id, bounds, None)
}

/// Side of a claim point's solid square.
pub(super) const CLAIM_SQUARE: f64 = 8.0;

/// A claim point (GSN 1:5.2): a solid square centred on `at`, its identifier
/// to the right of it, or above it on a line that runs across, with an
/// accessible name.
pub(super) fn claim_point(
    canvas: &mut Canvas<'_>,
    at: Point,
    identifier: &str,
    across: bool,
) -> Result<()> {
    canvas.raw("<g class=\"rgd-gsn-claim-point\" data-rgd-claim-point=\"")?;
    canvas.escaped(identifier)?;
    canvas.raw("\"><title>")?;
    canvas.escaped(&format!("Claim point {identifier}"))?;
    canvas.raw("</title>")?;
    canvas.rect(
        Rect {
            x: at.x - CLAIM_SQUARE / 2.0,
            y: at.y - CLAIM_SQUARE / 2.0,
            width: CLAIM_SQUARE,
            height: CLAIM_SQUARE,
        },
        "rgd-gsn-claim-square",
        0.0,
    )?;
    if across {
        canvas.text(
            at.x - CLAIM_SQUARE / 2.0,
            at.y - CLAIM_SQUARE / 2.0 - 4.0,
            identifier,
            "technical",
            "start",
        )?;
    } else {
        canvas.text(
            at.x + CLAIM_SQUARE / 2.0 + 3.0,
            at.y + 3.5,
            identifier,
            "technical",
            "start",
        )?;
    }
    canvas.raw("</g>")
}

/// The Defeated decorator: a cross from corner to corner of `area`.
pub(super) fn defeat(canvas: &mut Canvas<'_>, area: Rect) -> Result<()> {
    canvas.raw("<path data-rgd-defeated=\"\" class=\"rgd-gsn-defeat\" d=\"M")?;
    for (index, (x, y)) in [
        (area.x, area.y),
        (area.right(), area.bottom()),
        (area.right(), area.y),
        (area.x, area.bottom()),
    ]
    .into_iter()
    .enumerate()
    {
        canvas.raw(if index == 0 {
            ""
        } else if index == 2 {
            " M"
        } else {
            " L"
        })?;
        canvas.number(x)?;
        canvas.raw(" ")?;
        canvas.number(y)?;
    }
    canvas.raw("\"/>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_meet_attachment_lines_on_their_own_shape() {
        let bounds = Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 60.0,
        };
        let ellipse = Outline {
            form: Form::Ellipse,
            foot: false,
            tab: false,
        };
        let top = project(ellipse, bounds, Side::Top, Point { x: 50.0, y: 0.0 });
        assert_eq!((top.x, top.y), (50.0, 0.0));
        let side = project(ellipse, bounds, Side::Left, Point { x: 0.0, y: 30.0 });
        assert_eq!((side.x, side.y), (0.0, 30.0));
        let off = project(ellipse, bounds, Side::Top, Point { x: 80.0, y: 0.0 });
        assert!(off.y > 0.0 && off.y < 30.0 && off.x == 80.0);
        let slanted = Outline {
            form: Form::Slanted,
            foot: true,
            tab: false,
        };
        let corner = project(slanted, bounds, Side::Top, Point { x: 8.0, y: 0.0 });
        assert!(corner.y > 0.0 && corner.x == 8.0);
        let bottom = project(slanted, bounds, Side::Bottom, Point { x: 50.0, y: 60.0 });
        assert_eq!(bottom.y, 60.0 - FOOT);
        let module = Outline {
            form: Form::Rect,
            foot: false,
            tab: true,
        };
        assert_eq!(
            project(module, bounds, Side::Top, Point { x: 20.0, y: 0.0 }).y,
            0.0
        );
        assert_eq!(
            project(module, bounds, Side::Top, Point { x: 80.0, y: 0.0 }).y,
            TAB_HEIGHT
        );
    }
}
