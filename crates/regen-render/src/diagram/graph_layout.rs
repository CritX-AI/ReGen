// SPDX-License-Identifier: Apache-2.0
//! Semantic graph layouts for authored presentation data, not execution findings.
use super::canvas::*;
use super::model::*;
use regen_core::{Cancellation, Result, contracts::Limits};
use std::collections::{BTreeSet, VecDeque};

mod arrange;

const MAX_GRAPH_NODES: usize = 9;
const MAX_GRAPH_EDGES: usize = 12;

pub(super) fn supports(layout: &Layout) -> bool {
    matches!(
        layout,
        Layout::Architecture { .. }
            | Layout::Flowchart { .. }
            | Layout::StateMachine { .. }
            | Layout::Tree { .. }
            | Layout::HighLevel { .. }
            | Layout::DataFlow { .. }
            | Layout::DependencyGraph {}
            | Layout::AssuranceCase {}
    )
}

fn fail(view: &View, message: &str) -> regen_core::Error {
    invalid(format!(
        "{} view '{}': {message}",
        view.layout.kind(),
        view.id
    ))
}

pub(super) fn index(view: &View, id: &str) -> Result<usize> {
    view.nodes
        .iter()
        .position(|node| node.id == id)
        .ok_or_else(|| fail(view, &format!("unknown node '{id}'")))
}

/// The element a relation ends at for arranging and routing. A GSN challenge
/// to a relationship ends, for layout, at the element that relationship leaves.
fn end_index(view: &View, edge: &Edge) -> Result<usize> {
    if matches!(view.layout, Layout::AssuranceCase {}) {
        return super::assurance::end(view, edge);
    }
    index(view, &edge.to)
}

fn degree(view: &View, node: usize, incoming: bool) -> usize {
    view.edges
        .iter()
        .filter(|edge| {
            if incoming {
                edge.to == view.nodes[node].id
            } else {
                edge.from == view.nodes[node].id
            }
        })
        .count()
}

fn terminal(node: &Node) -> bool {
    matches!(
        node.data,
        NodeData::End {}
            | NodeData::State {
                band: StateBand::Success | StateBand::Failure | StateBand::Cancelled
            }
    )
}

fn reachable(view: &View, start: usize, reverse: bool) -> Result<Vec<bool>> {
    let mut seen = vec![false; view.nodes.len()];
    let mut pending = VecDeque::from([start]);
    seen[start] = true;
    while let Some(current) = pending.pop_front() {
        for edge in &view.edges {
            let (from, to) = if reverse {
                (&edge.to, &edge.from)
            } else {
                (&edge.from, &edge.to)
            };
            if *from == view.nodes[current].id {
                let next = index(view, to)?;
                if !seen[next] {
                    seen[next] = true;
                    pending.push_back(next);
                }
            }
        }
    }
    Ok(seen)
}

/// Longest-path ranks in a DAG. The optional omitted edge is the single displayed cycle.
pub(super) fn ranks(view: &View, omitted: Option<usize>) -> Result<Option<Vec<usize>>> {
    let count = view.nodes.len();
    let mut incoming = vec![0; count];
    for (i, edge) in view.edges.iter().enumerate() {
        if Some(i) != omitted {
            incoming[index(view, &edge.to)?] += 1;
        }
    }
    let mut ready: VecDeque<_> = (0..count).filter(|&i| incoming[i] == 0).collect();
    let mut rank = vec![0; count];
    let mut visited = 0;
    while let Some(node) = ready.pop_front() {
        visited += 1;
        for (i, edge) in view.edges.iter().enumerate() {
            if Some(i) == omitted || edge.from != view.nodes[node].id {
                continue;
            }
            let target = index(view, &edge.to)?;
            rank[target] = rank[target].max(rank[node] + 1);
            incoming[target] -= 1;
            if incoming[target] == 0 {
                ready.push_back(target);
            }
        }
    }
    Ok((visited == count).then_some(rank))
}

fn dependency_ranks(view: &View) -> Result<(Vec<usize>, Option<usize>)> {
    if let Some(rank) = ranks(view, None)? {
        return Ok((rank, None));
    }
    // Source order is a deterministic tie-breaker when a cycle has several possible cuts.
    for i in (0..view.edges.len()).rev() {
        if let Some(rank) = ranks(view, Some(i))? {
            let edge = &view.edges[i];
            if rank[index(view, &edge.from)?] >= rank[index(view, &edge.to)?] {
                return Ok((rank, Some(i)));
            }
        }
    }
    Err(fail(
        view,
        "more than one independent cycle; split into child views",
    ))
}

fn groups(view: &View, definitions: &[Group], min: usize, max: usize) -> Result<()> {
    if !(min..=max).contains(&definitions.len()) {
        return Err(fail(
            view,
            &format!("requires {min}..={max} declared groups; split larger views"),
        ));
    }
    let mut ids = BTreeSet::new();
    for group in definitions {
        if group.id.trim().is_empty() || group.label.trim().is_empty() || !ids.insert(&group.id) {
            return Err(fail(
                view,
                "group IDs must be nonempty and unique, with nonempty labels",
            ));
        }
    }
    Ok(())
}

fn member(view: &View, definitions: &[Group], id: Option<&str>, field: &str) -> Result<usize> {
    definitions
        .iter()
        .position(|group| Some(group.id.as_str()) == id)
        .ok_or_else(|| fail(view, &format!("node {field} must name a declared group")))
}

fn validate_ends(view: &View, state: bool) -> Result<()> {
    let starts: Vec<_> = view
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| matches!(node.data, NodeData::Start {}))
        .map(|(i, _)| i)
        .collect();
    if starts.len() != 1 || !view.nodes.iter().any(terminal) {
        return Err(fail(
            view,
            "requires exactly one explicit start and at least one explicit terminal",
        ));
    }
    if reachable(view, starts[0], false)?.iter().any(|seen| !seen) {
        return Err(fail(view, "every node must be reachable from the start"));
    }
    let mut can_end = vec![false; view.nodes.len()];
    for (i, node) in view.nodes.iter().enumerate() {
        if terminal(node) {
            if degree(view, i, false) != 0 {
                return Err(fail(
                    view,
                    "terminal nodes cannot have outgoing transitions",
                ));
            }
            for (target, reaches) in reachable(view, i, true)?.into_iter().enumerate() {
                can_end[target] |= reaches;
            }
        }
    }
    if can_end.iter().any(|seen| !seen) {
        return Err(fail(
            view,
            "every node needs a path to an explicit terminal",
        ));
    }
    if degree(view, starts[0], true) != 0 || degree(view, starts[0], false) != 1 {
        return Err(fail(
            view,
            "start requires no incoming edge and exactly one outgoing edge",
        ));
    }
    for (i, node) in view.nodes.iter().enumerate() {
        if state {
            continue;
        }
        let out = degree(view, i, false);
        match node.data {
            NodeData::Decision {} => {
                let labels: BTreeSet<_> = view
                    .edges
                    .iter()
                    .filter(|edge| edge.from == node.id)
                    .map(|edge| edge.label.trim().to_lowercase())
                    .collect();
                if !(2..=3).contains(&out) || labels.len() != out || labels.contains("") {
                    return Err(fail(
                        view,
                        "a decision requires two or three distinctly labelled branches",
                    ));
                }
            }
            NodeData::Merge {} if degree(view, i, true) < 2 || out != 1 => {
                return Err(fail(
                    view,
                    "a merge requires at least two incoming edges and one outgoing edge",
                ));
            }
            NodeData::Step {} if out != 1 => {
                return Err(fail(
                    view,
                    "steps require one outgoing edge; use a decision to branch",
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn validate(view: &View) -> Result<()> {
    if !supports(&view.layout) {
        return Err(fail(view, "unsupported graph layout"));
    }
    if matches!(view.layout, Layout::AssuranceCase {}) {
        // Its own budget and grammar; the relation and element rules below are its own.
        for edge in &view.edges {
            if edge.from_field.is_some()
                || edge.to_field.is_some()
                || edge.multiplicity.is_some()
                || edge.on_delete.is_some()
                || edge.before.is_some()
                || edge.after.is_some()
            {
                return Err(fail(
                    view,
                    "column, multiplicity, referential-action and delta edge metadata are not applicable",
                ));
            }
        }
        return super::assurance::validate(view);
    }
    if view.nodes.is_empty()
        || view.nodes.len() > MAX_GRAPH_NODES
        || view.edges.len() > MAX_GRAPH_EDGES
    {
        return Err(fail(
            view,
            "requires 1..=9 nodes and at most 12 edges; split into child views",
        ));
    }
    for edge in &view.edges {
        index(view, &edge.from)?;
        index(view, &edge.to)?;
        if edge.from_field.is_some()
            || edge.to_field.is_some()
            || edge.multiplicity.is_some()
            || edge.on_delete.is_some()
            || edge.before.is_some()
            || edge.after.is_some()
        {
            return Err(fail(
                view,
                "column, multiplicity, referential-action and delta edge metadata are not applicable",
            ));
        }
        let accepted = match view.layout {
            Layout::Architecture { .. } | Layout::DataFlow { .. }
                if edge.relation == Relation::Blocked =>
            {
                edge.from != edge.to
            }
            Layout::Architecture { .. } | Layout::HighLevel { .. } => matches!(
                edge.relation,
                Relation::Flow
                    | Relation::Read
                    | Relation::Trigger
                    | Relation::Reference
                    | Relation::Dependency
            ),
            Layout::Flowchart { .. } | Layout::StateMachine { .. } | Layout::Tree { .. } => {
                edge.relation == Relation::Flow
            }
            Layout::DataFlow { .. } => matches!(
                edge.relation,
                Relation::Flow | Relation::Read | Relation::Trigger
            ),
            Layout::DependencyGraph {} => {
                matches!(edge.relation, Relation::Dependency | Relation::Reference)
            }
            _ => false,
        };
        if !accepted {
            return Err(fail(
                view,
                "edge relation is not meaningful for this layout",
            ));
        }
    }
    for node in &view.nodes {
        let accepted = match view.layout {
            Layout::Flowchart { .. } => matches!(
                node.data,
                NodeData::Start {}
                    | NodeData::End {}
                    | NodeData::Step {}
                    | NodeData::Decision {}
                    | NodeData::Merge {}
            ),
            Layout::StateMachine { .. } => matches!(
                node.data,
                NodeData::Start {} | NodeData::End {} | NodeData::State { .. }
            ),
            _ => matches!(node.data, NodeData::Component { .. }),
        };
        if !accepted {
            return Err(fail(
                view,
                "node data kind is not meaningful for this layout",
            ));
        }
        if !matches!(
            view.layout,
            Layout::Architecture { .. } | Layout::DataFlow { .. }
        ) && node.group.is_some()
        {
            return Err(fail(view, "node group metadata is not applicable"));
        }
        if !matches!(
            view.layout,
            Layout::HighLevel { .. } | Layout::DataFlow { .. }
        ) && node.stage.is_some()
        {
            return Err(fail(view, "node stage metadata is not applicable"));
        }
    }
    match &view.layout {
        Layout::Architecture { groups: zones, .. } => {
            groups(view, zones, 0, 3)?;
            for node in &view.nodes {
                if node.group.is_some() {
                    member(view, zones, node.group.as_deref(), "group")?;
                }
            }
            for zone in zones {
                if !view
                    .nodes
                    .iter()
                    .any(|node| node.group.as_deref() == Some(&zone.id))
                {
                    return Err(fail(
                        view,
                        "architecture groups must contain at least one node",
                    ));
                }
            }
        }
        Layout::Flowchart { .. } => validate_ends(view, false)?,
        Layout::StateMachine { .. } => {
            validate_ends(view, true)?;
            if view.edges.iter().any(|edge| edge.label.trim().is_empty()) {
                return Err(fail(
                    view,
                    "every state transition needs an event or guard label",
                ));
            }
            if view.edges.len() > view.nodes.len() * 2 {
                return Err(fail(view, "too many transitions; split the state machine"));
            }
        }
        Layout::Tree { root, .. } => {
            let root = index(view, root)?;
            if view.edges.iter().any(|edge| edge.optional) {
                return Err(fail(view, "tree parentage cannot be optional"));
            }
            for i in 0..view.nodes.len() {
                if degree(view, i, true) != usize::from(i != root) {
                    return Err(fail(
                        view,
                        "tree requires one root and exactly one parent per other node",
                    ));
                }
            }
            let rank =
                ranks(view, None)?.ok_or_else(|| fail(view, "tree cannot contain a cycle"))?;
            if reachable(view, root, false)?.iter().any(|seen| !seen)
                || rank.iter().any(|&rank| rank > 3)
                || (0..4).any(|level| rank.iter().filter(|&&rank| rank == level).count() > 5)
            {
                return Err(fail(
                    view,
                    "tree requires one connected root, at most four levels and five nodes per level",
                ));
            }
            if view.nodes.iter().filter(|node| node.focal).count() > 1 {
                return Err(fail(view, "tree permits one focal node"));
            }
        }
        Layout::DependencyGraph {} => {
            let (rank, back) = dependency_ranks(view)?;
            if rank.iter().any(|&rank| rank > 3) {
                return Err(fail(
                    view,
                    "dependency graph permits four ranks; split into child views",
                ));
            }
            if back.is_none() && !(0..view.nodes.len()).any(|i| degree(view, i, true) > 1) {
                return Err(fail(
                    view,
                    "single-parent acyclic data is a tree; use layout kind tree",
                ));
            }
            if view.nodes.iter().any(|node| node.focal) {
                return Err(fail(
                    view,
                    "dependency accents are reserved for the single cycle, not nodes",
                ));
            }
            for node in &view.nodes {
                if matches!(
                    node.data,
                    NodeData::Component {
                        role: Role::External
                    }
                ) && node.technical.trim().is_empty()
                {
                    return Err(fail(
                        view,
                        "external dependencies require a technical version or registry label",
                    ));
                }
            }
        }
        Layout::HighLevel {
            phases,
            boundary,
            orchestration,
            crosscuts,
        } => {
            groups(view, phases, 2, 9)?;
            if boundary.trim().is_empty() {
                return Err(fail(
                    view,
                    "high-level requires a named deployment boundary",
                ));
            }
            let mut bars = BTreeSet::new();
            for id in orchestration.iter().chain(crosscuts.iter()) {
                index(view, id)?;
                if !bars.insert(id) {
                    return Err(fail(
                        view,
                        "orchestration and crosscuts must name distinct nodes",
                    ));
                }
            }
            let mut populated = vec![false; phases.len()];
            for (i, node) in view.nodes.iter().enumerate() {
                if bars.contains(&node.id) {
                    if node.stage.is_some() {
                        return Err(fail(view, "spanning bars cannot also occupy a phase"));
                    }
                    if crosscuts.contains(&node.id)
                        && view
                            .edges
                            .iter()
                            .any(|edge| edge.from == node.id || edge.to == node.id)
                    {
                        return Err(fail(
                            view,
                            "cross-cutting bars are scope descriptions, not flow endpoints",
                        ));
                    }
                } else {
                    let phase = member(view, phases, node.stage.as_deref(), "stage")?;
                    populated[phase] = true;
                    let source = matches!(
                        node.data,
                        NodeData::Component {
                            role: Role::External | Role::Input
                        }
                    );
                    if source != (phase == 0) {
                        return Err(fail(
                            view,
                            "first phase contains external/input sources only; cluster nodes occupy later phases",
                        ));
                    }
                }
                if degree(view, i, false) > 3 {
                    return Err(fail(
                        view,
                        "high-level permits three outgoing paths per node",
                    ));
                }
            }
            if view
                .nodes
                .iter()
                .filter(|node| node.stage.as_deref() == Some(phases[0].id.as_str()))
                .count()
                > 4
            {
                return Err(fail(
                    view,
                    "at most four external sources; split into child views",
                ));
            }
            if populated.iter().any(|used| !used) {
                return Err(fail(view, "every phase must have an explicit component"));
            }
            for edge in &view.edges {
                let bar = orchestration.as_deref() == Some(edge.from.as_str());
                if bar != (edge.relation == Relation::Trigger) {
                    return Err(fail(
                        view,
                        "orchestration emits trigger relations only; other nodes cannot emit triggers",
                    ));
                }
                if orchestration.as_deref() == Some(edge.to.as_str()) {
                    return Err(fail(view, "orchestration bar cannot receive flow edges"));
                }
                if edge.relation == Relation::Flow && edge.label.trim().is_empty() {
                    return Err(fail(view, "high-level flow paths require a payload label"));
                }
            }
        }
        Layout::DataFlow { lanes, steps } => {
            groups(view, lanes, 1, 4)?;
            groups(view, steps, 1, 6)?;
            let mut cells = BTreeSet::new();
            for node in &view.nodes {
                let lane = member(view, lanes, node.group.as_deref(), "group/lane")?;
                let step = member(view, steps, node.stage.as_deref(), "stage/step")?;
                if !cells.insert((lane, step)) {
                    return Err(fail(
                        view,
                        "one node per role/step cell; split the step or use a child view",
                    ));
                }
            }
            if (0..lanes.len()).any(|lane| !cells.iter().any(|cell| cell.0 == lane))
                || (0..steps.len()).any(|step| !cells.iter().any(|cell| cell.1 == step))
            {
                return Err(fail(view, "every declared role and step must participate"));
            }
            for edge in &view.edges {
                let from = &view.nodes[index(view, &edge.from)?];
                let to = &view.nodes[index(view, &edge.to)?];
                let first = member(view, steps, from.stage.as_deref(), "stage")?;
                let last = member(view, steps, to.stage.as_deref(), "stage")?;
                if last < first || edge.from == edge.to {
                    return Err(fail(
                        view,
                        "data handoffs cannot travel backward in step order; use a state machine for retries",
                    ));
                }
                if !matches!(edge.relation, Relation::Trigger | Relation::Blocked)
                    && edge.label.trim().is_empty()
                {
                    return Err(fail(
                        view,
                        "data handoffs require an explicit payload label",
                    ));
                }
            }
        }
        _ => return Err(fail(view, "unsupported layout")),
    }
    Ok(())
}

struct Zone<'a> {
    id: &'a str,
    label: &'a str,
    bounds: Rect,
    dashed: bool,
}
struct Header<'a> {
    label: &'a str,
    bounds: Rect,
}
struct Plan<'a> {
    bounds: Vec<Rect>,
    zones: Vec<Zone<'a>>,
    headers: Vec<Header<'a>>,
    width: f64,
    height: f64,
}

fn rounded(value: f64) -> f64 {
    (value / 4.0).ceil() * 4.0
}

fn node_size(view: &View) -> (f64, f64) {
    view.nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            sized(
                node,
                degree(view, i, true).max(degree(view, i, false)),
                matches!(view.layout, Layout::DependencyGraph {}),
            )
        })
        // Chips take the widest label and the tallest content of their view.
        .fold((96.0_f64, 48.0_f64), |(w, h), (nw, nh)| {
            (w.max(nw), h.max(nh))
        })
}

fn empty_plan(view: &View) -> Plan<'_> {
    Plan {
        bounds: vec![
            Rect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0
            };
            view.nodes.len()
        ],
        zones: Vec::new(),
        headers: Vec::new(),
        width: 0.0,
        height: 0.0,
    }
}

fn extent(plan: &mut Plan<'_>) {
    for bounds in plan
        .bounds
        .iter()
        .chain(plan.zones.iter().map(|zone| &zone.bounds))
        .chain(plan.headers.iter().map(|header| &header.bounds))
    {
        plan.width = plan.width.max(bounds.right() + 64.0);
        plan.height = plan.height.max(bounds.bottom() + 96.0);
    }
}

fn breadth_ranks(view: &View) -> Result<Vec<usize>> {
    let start = view
        .nodes
        .iter()
        .position(|node| matches!(node.data, NodeData::Start {}))
        .unwrap_or(0);
    let mut rank = vec![usize::MAX; view.nodes.len()];
    rank[start] = 0;
    let mut pending = VecDeque::from([start]);
    while let Some(current) = pending.pop_front() {
        for edge in &view.edges {
            if edge.from != view.nodes[current].id {
                continue;
            }
            let next = index(view, &edge.to)?;
            if rank[next] == usize::MAX {
                rank[next] = rank[current] + 1;
                pending.push_back(next);
            }
        }
    }
    Ok(rank)
}

/// Ranks of an ungrouped architecture. Strongly connected components share a
/// rank, so feedback stays visible instead of being cut.
fn architecture_ranks(view: &View) -> Result<Vec<usize>> {
    let reach: Vec<_> = (0..view.nodes.len())
        .map(|i| reachable(view, i, false))
        .collect::<Result<_>>()?;
    let component: Vec<_> = (0..view.nodes.len())
        .map(|i| (0..=i).find(|&j| reach[i][j] && reach[j][i]).unwrap_or(i))
        .collect();
    let mut rank = vec![0; view.nodes.len()];
    for _ in 0..view.nodes.len() {
        for edge in &view.edges {
            let from = component[index(view, &edge.from)?];
            let to = component[index(view, &edge.to)?];
            if from != to {
                rank[to] = rank[to].max(rank[from] + 1);
            }
        }
    }
    Ok(component.iter().map(|&i| rank[i]).collect())
}

fn rank_bands<'a>(rank: &[usize]) -> Vec<arrange::Band<'a>> {
    let levels = rank.iter().copied().max().unwrap_or(0) + 1;
    (0..levels)
        .map(|level| arrange::Band {
            members: (0..rank.len()).filter(|&i| rank[i] == level).collect(),
            frame: None,
        })
        .filter(|band| !band.members.is_empty())
        .collect()
}

/// The banded model of a view, and the single displayed return of a dependency
/// graph. Tree, high-level and data-flow views keep their own planners.
fn model(view: &View) -> Result<Option<(arrange::Model<'_>, Option<usize>)>> {
    Ok(Some(match &view.layout {
        Layout::Architecture { groups, direction } if groups.is_empty() => (
            arrange::Model {
                bands: rank_bands(&architecture_ranks(view)?),
                down: *direction == Direction::Down,
                ranked: true,
                turn: true,
                anchors: Vec::new(),
                balanced: false,
            },
            None,
        ),
        Layout::Architecture { groups, direction } => {
            // Ungrouped nodes remain explicit, outside all declared boundaries.
            let mut bands: Vec<_> = groups
                .iter()
                .map(|zone| arrange::Band {
                    members: (0..view.nodes.len())
                        .filter(|&i| view.nodes[i].group.as_deref() == Some(zone.id.as_str()))
                        .collect(),
                    frame: Some((zone.id.as_str(), zone.label.as_str(), true)),
                })
                .collect();
            let loose: Vec<_> = (0..view.nodes.len())
                .filter(|&i| view.nodes[i].group.is_none())
                .collect();
            if !loose.is_empty() {
                bands.push(arrange::Band {
                    members: loose,
                    frame: None,
                });
            }
            (
                arrange::Model {
                    bands,
                    down: *direction == Direction::Down,
                    ranked: false,
                    turn: true,
                    anchors: Vec::new(),
                    balanced: false,
                },
                None,
            )
        }
        Layout::Flowchart { direction } => (
            arrange::Model {
                bands: rank_bands(&breadth_ranks(view)?),
                down: *direction == Direction::Down,
                ranked: true,
                turn: true,
                anchors: Vec::new(),
                balanced: false,
            },
            None,
        ),
        Layout::DependencyGraph {} => {
            let (rank, back) = dependency_ranks(view)?;
            (
                arrange::Model {
                    bands: rank_bands(&rank),
                    down: true,
                    ranked: true,
                    turn: true,
                    anchors: Vec::new(),
                    balanced: false,
                },
                back,
            )
        }
        Layout::AssuranceCase {} => {
            // Support reads downward; elements in context stand beside theirs.
            let (bands, anchors) = super::assurance::bands(view)?;
            let bands = bands
                .into_iter()
                .map(|members| arrange::Band {
                    members,
                    frame: None,
                })
                .collect();
            (
                arrange::Model {
                    bands,
                    down: true,
                    ranked: true,
                    turn: false,
                    anchors,
                    balanced: true,
                },
                None,
            )
        }
        Layout::StateMachine { direction } => {
            // Three bands in reading order; inside a band states follow the
            // order in which the start reaches them.
            let reached = breadth_ranks(view)?;
            let mut bands = Vec::new();
            for (band, (id, label, dashed)) in [
                ("progress", "Progress", false),
                ("recovery", "Wait / recovery", true),
                ("outcomes", "Terminal outcomes", false),
            ]
            .into_iter()
            .enumerate()
            {
                let mut members: Vec<_> = (0..view.nodes.len())
                    .filter(|&i| {
                        let node = &view.nodes[i];
                        let own = if terminal(node) {
                            2
                        } else if matches!(
                            node.data,
                            NodeData::State {
                                band: StateBand::Wait
                            }
                        ) {
                            1
                        } else {
                            0
                        };
                        own == band
                    })
                    .collect();
                members.sort_by_key(|&i| (reached[i], i));
                if !members.is_empty() {
                    bands.push(arrange::Band {
                        members,
                        frame: Some((id, label, dashed)),
                    });
                }
            }
            // A rightward flow stacks its bands downward.
            (
                arrange::Model {
                    bands,
                    down: *direction == Direction::Right,
                    ranked: false,
                    turn: true,
                    anchors: Vec::new(),
                    balanced: false,
                },
                None,
            )
        }
        Layout::Tree { direction, .. } => {
            let rank =
                ranks(view, None)?.ok_or_else(|| fail(view, "tree cannot contain a cycle"))?;
            (
                arrange::Model {
                    bands: rank_bands(&rank),
                    down: *direction == Direction::Down,
                    ranked: true,
                    turn: true,
                    anchors: Vec::new(),
                    balanced: false,
                },
                None,
            )
        }
        Layout::DataFlow { lanes, steps } => {
            // A role is a band; inside it nodes follow the step order, and each
            // card names its step.
            let mut bands = Vec::new();
            for lane in lanes {
                let mut members: Vec<(usize, usize)> = Vec::new();
                for (i, node) in view.nodes.iter().enumerate() {
                    if node.group.as_deref() == Some(lane.id.as_str()) {
                        members
                            .push((member(view, steps, node.stage.as_deref(), "stage/step")?, i));
                    }
                }
                members.sort_unstable();
                bands.push(arrange::Band {
                    members: members.into_iter().map(|(_, i)| i).collect(),
                    frame: Some((lane.id.as_str(), lane.label.as_str(), false)),
                });
            }
            (
                arrange::Model {
                    bands,
                    down: true,
                    ranked: false,
                    turn: true,
                    anchors: Vec::new(),
                    balanced: false,
                },
                None,
            )
        }
        _ => return Ok(None),
    }))
}

/// Corner badge and heading line of a card: incoming count in a dependency
/// graph, numbered step in a data flow.
fn face(view: &View, node: usize) -> (Option<String>, Option<String>) {
    match &view.layout {
        Layout::DependencyGraph {} => (Some(format!("{} in", degree(view, node, true))), None),
        Layout::DataFlow { steps, .. } => {
            let stage = view.nodes.get(node).and_then(|node| node.stage.as_deref());
            let label = steps.iter().enumerate().find_map(|(i, step)| {
                (Some(step.id.as_str()) == stage).then(|| format!("{}: {}", i + 1, step.label))
            });
            (None, label)
        }
        _ => (None, None),
    }
}

// Symmetric insets keep the heading centered and clear of the chevron's 12px point.
const PHASE_INSET: f64 = 24.0;
const PHASE_GAP: f64 = 32.0;

fn high_plan<'a>(
    view: &'a View,
    phases: &'a [Group],
    boundary: &'a str,
    orchestration: Option<&str>,
    crosscuts: &[String],
) -> Plan<'a> {
    let (w, h) = node_size(view);
    let heading = phases
        .iter()
        .flat_map(|phase| phase.label.lines())
        .map(|line| super::text::width(line, 14.0))
        .fold(0.0, f64::max);
    let slot_w = (w + 112.0).max(rounded(heading + 2.0 * PHASE_INSET + PHASE_GAP));
    let column = slot_w - PHASE_GAP;
    let mut plan = empty_plan(view);
    let body_y = 176.0;
    let bar_h = if orchestration.is_some() {
        h + 64.0
    } else {
        0.0
    };
    let mut tallest = 0.0_f64;
    let mut x = 64.0;
    // Each phase owns one column. Its header and nodes share the same center.
    for (i, phase) in phases.iter().enumerate() {
        let bounds = Rect {
            x,
            y: 96.0,
            width: column,
            height: 48.0,
        };
        let top = body_y + 48.0 + if i == 0 { 0.0 } else { bar_h };
        let mut offset = 0.0;
        for (slot, node) in plan.bounds.iter_mut().zip(&view.nodes) {
            if node.stage.as_deref() == Some(phase.id.as_str()) {
                *slot = Rect {
                    x: bounds.cx() - w / 2.0,
                    y: top + offset,
                    width: w,
                    height: h,
                };
                offset += h + 80.0;
            }
        }
        plan.headers.push(Header {
            label: &phase.label,
            bounds,
        });
        tallest = tallest.max(offset);
        x += slot_w;
    }
    let body_h = tallest + 80.0 + bar_h;
    let source = Rect {
        x: 64.0,
        y: body_y,
        width: column,
        height: body_h,
    };
    let span = x - source.x - PHASE_GAP;
    let cluster = Rect {
        x: source.x + slot_w,
        width: span - slot_w,
        ..source
    };
    plan.zones.push(Zone {
        id: "sources",
        label: "External sources",
        bounds: source,
        dashed: true,
    });
    plan.zones.push(Zone {
        id: "deployment",
        label: boundary,
        bounds: cluster,
        dashed: false,
    });
    for (place, node) in plan.bounds.iter_mut().zip(&view.nodes) {
        if orchestration == Some(node.id.as_str()) {
            *place = Rect {
                x: cluster.x + 32.0,
                y: cluster.y + 48.0,
                width: cluster.width - 64.0,
                height: h,
            };
        } else if let Some(row) = crosscuts.iter().position(|id| *id == node.id) {
            *place = Rect {
                x: source.x,
                y: body_y + body_h + 64.0 + row as f64 * (h + 32.0),
                width: span,
                height: h,
            };
        }
    }
    extent(&mut plan);
    plan
}

fn shape(node: &Node) -> Shape {
    if let Some(outline) = super::assurance::outline(node) {
        return Shape::Case(outline);
    }
    match node.data {
        NodeData::Start {} => Shape::Start,
        NodeData::End {} => Shape::End,
        NodeData::Decision {} => Shape::Diamond,
        NodeData::Merge {} => Shape::Merge,
        NodeData::State { .. } | NodeData::Component { role: Role::Store } => Shape::Round,
        _ => Shape::Box,
    }
}

/// The kind named beside a node. Start, end, step, decision and merge are told
/// by their outline, and phase and wait states by the band they stand in.
fn tag(node: &Node) -> &'static str {
    match node.data {
        NodeData::State { band } => match band {
            StateBand::Phase | StateBand::Wait => "",
            StateBand::Success => "Success",
            StateBand::Failure => "Failure",
            StateBand::Cancelled => "Cancelled",
        },
        NodeData::Component { role } => match role {
            Role::Backend => "COMPONENT",
            Role::Input => "INPUT",
            Role::Store => "STORE",
            Role::External => "EXTERNAL",
            Role::Optional => "OPTIONAL",
            Role::Boundary => "BOUNDARY",
        },
        _ => "",
    }
}

fn header(canvas: &mut Canvas<'_>, header: &Header<'_>) -> Result<()> {
    let bounds = header.bounds;
    canvas.raw("<path class=\"rgd-box\" d=\"M ")?;
    canvas.number(bounds.x)?;
    canvas.raw(" ")?;
    canvas.number(bounds.y)?;
    canvas.raw(" H ")?;
    canvas.number(bounds.right() - 12.0)?;
    canvas.raw(" L ")?;
    canvas.number(bounds.right())?;
    canvas.raw(" ")?;
    canvas.number(bounds.cy())?;
    canvas.raw(" L ")?;
    canvas.number(bounds.right() - 12.0)?;
    canvas.raw(" ")?;
    canvas.number(bounds.bottom())?;
    canvas.raw(" H ")?;
    canvas.number(bounds.x)?;
    canvas.raw(" Z\"/>")?;
    let lines = super::text::lines(header.label, bounds.width - 2.0 * PHASE_INSET, 14.0, 2)?;
    // Center the block of 20px lines, with the group baseline 14px into each.
    let mut baseline = bounds.cy() + if lines.len() == 2 { -6.0 } else { 4.0 };
    for line in lines {
        canvas.text(bounds.cx(), baseline, &line, "group", "middle")?;
        baseline += 20.0;
    }
    Ok(())
}

/// A monotone native-coordinate expansion. Only requested bands grow; outer
/// margins and unrelated gaps keep their original lengths. Overlapping requests
/// use the strongest scale, preserving containment and relative ordering.
struct AxisBudget {
    capacity: usize,
    requests: Vec<(f64, f64, f64)>,
    knots: Vec<(f64, f64)>,
}
impl AxisBudget {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            requests: Vec::new(),
            knots: Vec::new(),
        }
    }
    fn clear(&mut self) {
        self.requests.clear();
        self.knots.clear();
    }
    fn request(&mut self, from: f64, to: f64, minimum: f64) {
        let length = to - from;
        if length > 0.0 && minimum > length + 0.01 {
            if self.requests.capacity() == 0 {
                self.requests.reserve_exact(self.capacity);
            }
            self.requests.push((from, to, minimum / length));
        }
    }
    fn prepare(&mut self) {
        if self.requests.is_empty() {
            return;
        }
        if self.knots.capacity() == 0 {
            self.knots.reserve_exact(self.capacity * 2);
        }
        for &(from, to, _) in &self.requests {
            self.knots.extend([(from, from), (to, to)]);
        }
        self.knots.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        self.knots.dedup_by(|a, b| a.0 == b.0);
        let mut extra = 0.0;
        for i in 0..self.knots.len() - 1 {
            let from = self.knots[i].0;
            let to = self.knots[i + 1].0;
            let scale = self
                .requests
                .iter()
                .filter(|&&(a, b, _)| a <= from && b >= to)
                .map(|&(_, _, scale)| scale)
                .fold(1.0_f64, f64::max);
            self.knots[i].1 = from + extra;
            extra += (to - from) * (scale - 1.0);
        }
        let last = self.knots.last_mut().unwrap();
        last.1 = last.0 + extra;
    }
    fn map(&self, value: f64) -> f64 {
        let next = self.knots.partition_point(|&(source, _)| source <= value);
        if next == 0 {
            return value;
        }
        let (from, mapped) = self.knots[next - 1];
        if next == self.knots.len() {
            return mapped + value - from;
        }
        let (to, end) = self.knots[next];
        mapped + (value - from) * (end - mapped) / (to - from)
    }
}
fn expand_bounds(bounds: &mut Rect, x: &AxisBudget, y: &AxisBudget) {
    let right = x.map(bounds.right());
    let bottom = y.map(bounds.bottom());
    bounds.x = x.map(bounds.x);
    bounds.y = y.map(bounds.y);
    bounds.width = right - bounds.x;
    bounds.height = bottom - bounds.y;
}

fn label_clearance(
    view: &View,
    plan: &mut Plan<'_>,
    placements: &mut [Placed<'_>],
    routes: &[Route<'_>],
    cancel: &dyn Cancellation,
) -> Result<()> {
    let mut widths = [0.0_f64; MAX_GRAPH_EDGES];
    for (i, route) in routes.iter().enumerate() {
        widths[i] = [Some(route.label), route.from_note, route.to_note]
            .into_iter()
            .flatten()
            .filter(|value| !value.is_empty())
            .map(|value| (super::text::width(value, 8.0) + 16.0).ceil())
            .fold(0.0_f64, f64::max);
    }
    let capacity = placements.len() + routes.len();
    let mut x = AxisBudget::new(capacity);
    let mut y = AxisBudget::new(capacity);
    loop {
        crate::check(cancel)?;
        x.clear();
        y.clear();
        let mut fans = [[(0_u32, 0.0_f64); 4]; MAX_GRAPH_NODES];
        for (i, route) in routes.iter().enumerate() {
            let from = index(view, route.from)?;
            let to = index(view, route.to)?;
            let a = placements[from];
            let b = placements[to];
            let (source, target) = super::routing::sides(a, b, from == to);
            for (node, side) in [
                (from, route.source.map_or(source, |p| p.side)),
                (to, route.target.map_or(target, |p| p.side)),
            ] {
                let side = match side {
                    Side::Left => 0,
                    Side::Right => 1,
                    Side::Top => 2,
                    Side::Bottom => 3,
                };
                fans[node][side].0 += 1;
                fans[node][side].1 = fans[node][side].1.max(widths[i]);
            }
            if widths[i] > 0.0 {
                // Full text plus both four-pixel node clearances must fit an
                // inter-node channel. Do not enlarge the boxes to create it.
                x.request(
                    a.bounds.right().min(b.bounds.right()),
                    a.bounds.x.max(b.bounds.x),
                    widths[i] + 8.0,
                );
                y.request(
                    a.bounds.bottom().min(b.bounds.bottom()),
                    a.bounds.y.max(b.bounds.y),
                    28.0,
                );
            }
        }
        for (node, fan) in fans[..placements.len()].iter().enumerate() {
            let bounds = placements[node].bounds;
            let mut width = bounds.width;
            let mut height = bounds.height;
            for (side, &(count, mask_width)) in fan.iter().enumerate() {
                if mask_width == 0.0 {
                    continue;
                }
                if side < 2 {
                    // 20px mask + 8px route gap + 4px neighboring-path gap. One
                    // port sits at the middle of a chip and needs no extra height.
                    if count > 1 {
                        height = height.max(f64::from(count + 1) * 32.0);
                    }
                } else {
                    width = width.max(f64::from(count + 1) * rounded(mask_width + 12.0));
                }
            }
            x.request(bounds.x, bounds.right(), width);
            y.request(bounds.y, bounds.bottom(), height);
        }
        if x.requests.is_empty() && y.requests.is_empty() {
            break;
        }
        x.prepare();
        y.prepare();
        for (bounds, placed) in plan.bounds.iter_mut().zip(placements.iter_mut()) {
            expand_bounds(bounds, &x, &y);
            placed.bounds = *bounds;
        }
        for zone in &mut plan.zones {
            expand_bounds(&mut zone.bounds, &x, &y);
        }
        for header in &mut plan.headers {
            expand_bounds(&mut header.bounds, &x, &y);
        }
        plan.width = x.map(plan.width);
        plan.height = y.map(plan.height);
        // Recheck actual sides after expansion. Dimensions and channels only
        // grow; each request crosses a finite port-count/text-width threshold.
    }
    Ok(())
}

/// Line style, tone and reserved ports that carry a relation's meaning.
fn styled<'a>(view: &'a View, back: Option<usize>) -> Result<Vec<Route<'a>>> {
    view.edges
        .iter()
        .enumerate()
        .map(|(i, edge)| {
            let mut route = Route::flow(edge);
            route.dashed |= matches!(
                edge.relation,
                Relation::Trigger | Relation::Read | Relation::Reference
            );
            if matches!(edge.relation, Relation::Read | Relation::Reference) {
                route.tone = LineTone::Soft;
            }
            match edge.relation {
                // GSN: supported-by ends in a filled arrowhead, in-context-of in a
                // hollow one (Table 1:2-2), challenges is a dashed line with an
                // open arrowhead (Table 1:6-2).
                Relation::SupportedBy => route.end_marker = Marker::Arrow,
                Relation::InContextOf => route.end_marker = Marker::Triangle,
                Relation::Challenges => {
                    route.end_marker = Marker::Open;
                    route.dashed = true;
                    // A challenge to a relationship is routed beside the element
                    // the relationship leaves, then ends on the relationship.
                    route.to = &view.nodes[end_index(view, edge)?].id;
                }
                _ => {}
            }
            route.defeated = edge.defeated;
            route.claim_point = edge.claim_point.as_deref();
            if Some(i) == back {
                route.tone = LineTone::Accent;
                route.dashed = true;
                route.source = Some(Port {
                    side: Side::Left,
                    offset: None,
                });
                route.target = Some(Port {
                    side: Side::Left,
                    offset: None,
                });
                route.from_note = Some("CYCLE");
            } else if let Layout::HighLevel { orchestration, .. } = &view.layout {
                if orchestration.as_deref() == Some(edge.from.as_str()) {
                    route.source = Some(Port {
                        side: Side::Bottom,
                        offset: None,
                    });
                    route.target = Some(Port {
                        side: Side::Top,
                        offset: None,
                    });
                }
            } else if matches!(view.layout, Layout::DataFlow { .. }) {
                let from = &view.nodes[index(view, &edge.from)?];
                let to = &view.nodes[index(view, &edge.to)?];
                if from.group != to.group {
                    route.tone = LineTone::Link;
                }
            }
            if edge.relation == Relation::Blocked {
                route.tone = LineTone::Accent;
                route.dashed = true;
                route.end_marker = Marker::Blocked;
            }
            Ok(route)
        })
        .collect()
}

/// The key drawn on a high-level canvas, the one planner with a fixed strip for it.
fn legend() -> &'static [(&'static str, &'static str)] {
    &[
        ("Payload flow", "muted"),
        ("Read / trigger (dashed)", "soft"),
    ]
}
/// What each line style other than the plain arrow means, for the styles this
/// view draws. A fitted drawing carries no key: the plain arrow needs none, and
/// these sentences sit once beside the diagram's other detail.
pub(super) fn line_styles(view: &View) -> Result<Vec<&'static str>> {
    if matches!(view.layout, Layout::BubbleGraph { .. }) {
        return Ok(super::bubble_layout::line_styles(view));
    }
    if !supports(&view.layout) || matches!(view.layout, Layout::HighLevel { .. }) {
        return Ok(Vec::new());
    }
    let back = model(view)?.and_then(|(_, back)| back);
    let drawn = |relations: &[Relation]| {
        view.edges
            .iter()
            .enumerate()
            .any(|(i, edge)| Some(i) != back && relations.contains(&edge.relation))
    };
    let mut notes = Vec::new();
    if drawn(&[Relation::Read, Relation::Reference]) {
        notes.push("A lighter dashed line reads or refers to its target; nothing is handed over.");
    }
    if drawn(&[Relation::Blocked]) {
        notes.push("A dashed line ending in a bar stops before the target. The route is blocked.");
    }
    if drawn(&[Relation::Trigger]) {
        notes.push("A dashed line triggers its target.");
    }
    if back.is_some() {
        notes.push("The dashed line marked CYCLE closes a cycle.");
    }
    if matches!(view.layout, Layout::DataFlow { .. }) {
        for edge in &view.edges {
            if edge.relation != Relation::Blocked
                && view.nodes[index(view, &edge.from)?].group
                    != view.nodes[index(view, &edge.to)?].group
            {
                notes.push("A line in the link colour hands over between roles.");
                break;
            }
        }
    }
    if matches!(view.layout, Layout::AssuranceCase {}) {
        if drawn(&[Relation::SupportedBy]) {
            notes.push("A line with a filled arrowhead is supported by: the element it points to supports the one it leaves.");
        }
        if drawn(&[Relation::InContextOf]) {
            notes.push("A line with a hollow arrowhead is in context of: the element it points to qualifies the one it leaves.");
        }
        if drawn(&[Relation::Challenges]) {
            notes.push("A dashed line with an open arrowhead challenges the element or relationship it points to.");
        }
        if view.edges.iter().any(|edge| edge.defeated)
            || view
                .nodes
                .iter()
                .any(|node| node.data.case().is_some_and(|element| element.defeated))
        {
            notes.push("A cross over an element or a relationship marks it defeated.");
        }
        if view.edges.iter().any(|edge| edge.claim_point.is_some())
            || view.nodes.iter().any(|node| {
                node.data
                    .case()
                    .is_some_and(|element| element.claim_point.is_some())
            })
        {
            notes.push("A solid square on a relationship or under an element is a claim point; the identifier beside it names its confidence argument.");
        }
        let marks = |pick: fn(&CaseElement<'_>) -> bool| {
            view.nodes
                .iter()
                .any(|node| node.data.case().is_some_and(|element| pick(&element)))
        };
        if marks(|element| element.undeveloped) {
            notes.push("A hollow diamond under an element marks it undeveloped.");
        }
        if marks(|element| element.uninstantiated) {
            notes.push("A hollow triangle under an element marks it uninstantiated.");
        }
    }
    if matches!(view.layout, Layout::DependencyGraph {}) && !view.edges.is_empty() {
        notes.push("The badge on a card counts the relations that arrive at it.");
    }
    Ok(notes)
}

fn node_tag<'a>(view: &'a View, node: &'a Node) -> &'a str {
    match &view.layout {
        Layout::HighLevel { orchestration, .. }
            if orchestration.as_deref() == Some(node.id.as_str()) =>
        {
            "ORCHESTRATION"
        }
        Layout::HighLevel { crosscuts, .. } if crosscuts.contains(&node.id) => "CROSS-CUTTING",
        Layout::Tree { .. } => node.id.as_str(),
        Layout::AssuranceCase {} => super::assurance::identifier(node),
        _ => tag(node),
    }
}

/// Whether a drawing carries a line-style key.
#[derive(Clone, Copy)]
enum Key {
    /// The fixed strip at the foot of a planner canvas.
    Strip,
    /// A fitted drawing: its line styles are explained beside it, in words.
    Absent,
}
/// One complete drawing of a view, ready to be written.
struct Sheet<'a> {
    bounds: Vec<Rect>,
    frames: Vec<arrange::Framed<'a>>,
    zones: Vec<Zone<'a>>,
    headers: Vec<Header<'a>>,
    routes: Vec<Route<'a>>,
    solution: super::routing::Solution,
    width: u32,
    height: u32,
    legend: Key,
    /// The world hugs the drawing; a fixed preset or a planner margin does not.
    fitted: bool,
}

fn scratch<'a>(
    view: &'a View,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
) -> Result<Canvas<'a>> {
    // Solving reads cancellation through a canvas; nothing written here is kept.
    Canvas::new_draw(
        view,
        "",
        8192,
        8192,
        limits,
        cancel,
        DrawMode {
            views: &[],
            preview: true,
            colors: None,
            arrangement: 0,
            fitted: false,
        },
    )
}

/// The fitted arrangements of a banded view, widest first.
fn fitted<'a>(
    view: &'a View,
    model: &arrange::Model<'a>,
    back: Option<usize>,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    primary: bool,
) -> Result<Vec<Sheet<'a>>> {
    let scratch = scratch(view, limits, cancel)?;
    let tags = |node: usize| -> (&'a str, Option<String>, Option<String>) {
        let (badge, heading) = face(view, node);
        (node_tag(view, &view.nodes[node]), badge, heading)
    };
    let template = styled(view, back)?;
    let (preset_w, preset_h) = view.size.dimensions();
    // World of a fitted arrangement: its content and one margin. No key is drawn under it.
    let world =
        |width: f64, content: f64| (width.max(160.0), (content + arrange::MARGIN).max(160.0));
    let preset = view.size != Size::Fit;
    let holds = |arrangement: &arrange::Arrangement<'a>| {
        let (width, height) = world(arrangement.width, arrangement.content);
        width <= f64::from(preset_w) && height <= f64::from(preset_h)
    };
    // A fixed preset asks for its canvas and then for every reading width:
    // the shapes both ask for are solved once.
    let kept = arrange::Passes::default();
    let mut found = Vec::new();
    if preset {
        // A fixed preset is the canvas of the widest arrangement; narrower
        // pages still get the fitted ones.
        let selection = arrange::Selection::Preset(&holds);
        let fixed =
            arrange::arrangements(view, model, &scratch, &tags, &template, selection, &kept);
        let message = "readable layout does not fit the requested preset; choose fit or split into child views";
        found.extend(fixed.map_err(|error| match error.disposition {
            regen_core::contracts::Disposition::InvalidInput => fail(view, message),
            _ => error,
        })?);
    }
    if !(preset && primary) {
        let selection = if primary {
            arrange::Selection::Primary
        } else {
            arrange::Selection::Responsive
        };
        found.extend(arrange::arrangements(
            view, model, &scratch, &tags, &template, selection, &kept,
        )?);
    }
    let mut sheets = Vec::new();
    for (position, arrangement) in found.into_iter().enumerate() {
        let arrange::Arrangement {
            mut bounds,
            mut frames,
            routes,
            mut solution,
            width,
            content,
        } = arrangement;
        if matches!(view.layout, Layout::AssuranceCase {}) {
            super::assurance::challenge_relationships(view, &bounds, &mut solution.routed)?;
        }
        let (mut width, mut height) = world(width, content);
        if width > 8192.0 || height > 8192.0 {
            return Err(fail(
                view,
                "readable fit geometry exceeds 8192 pixels; split into child views",
            ));
        }
        if preset && position == 0 {
            let (dx, dy) = (
                ((f64::from(preset_w) - width) / 2.0).round(),
                ((f64::from(preset_h) - height) / 2.0).round(),
            );
            for item in &mut bounds {
                item.x += dx;
                item.y += dy;
            }
            for frame in &mut frames {
                frame.bounds.x += dx;
                frame.bounds.y += dy;
                frame.title.x += dx;
                frame.title.y += dy;
            }
            solution.shift(dx, dy);
            width = f64::from(preset_w);
            height = f64::from(preset_h);
        }
        sheets.push(Sheet {
            bounds,
            frames,
            zones: Vec::new(),
            headers: Vec::new(),
            routes,
            solution,
            width: width.ceil() as u32,
            height: height.ceil() as u32,
            legend: Key::Absent,
            fitted: !(preset && position == 0),
        });
    }
    Ok(sheets)
}

/// Tree, high-level and data-flow views: their own planners on a fixed margin.
fn planned<'a>(
    view: &'a View,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
) -> Result<Sheet<'a>> {
    let mut plan = match &view.layout {
        Layout::HighLevel {
            phases,
            boundary,
            orchestration,
            crosscuts,
        } => high_plan(view, phases, boundary, orchestration.as_deref(), crosscuts),
        _ => return Err(fail(view, "unsupported graph layout")),
    };
    let mut placements: Vec<_> = view
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| Placed {
            id: &node.id,
            bounds: plan.bounds[i],
            shape: shape(node),
        })
        .collect();
    let routes = styled(view, None)?;
    label_clearance(view, &mut plan, &mut placements, &routes, cancel)?;
    plan.width = rounded(plan.width);
    plan.height = rounded(plan.height);
    let (preset_w, preset_h) = view.size.dimensions();
    let (width, height) = if view.size == Size::Fit {
        if plan.width > 8192.0 || plan.height > 8192.0 {
            return Err(fail(
                view,
                "readable fit geometry exceeds 8192 pixels; split into child views",
            ));
        }
        (
            (plan.width as u32).max(preset_w),
            (plan.height as u32).max(preset_h),
        )
    } else {
        if plan.width > f64::from(preset_w) || plan.height > f64::from(preset_h) {
            return Err(fail(
                view,
                "readable layout does not fit the requested preset; choose fit or split into child views",
            ));
        }
        (preset_w, preset_h)
    };
    let scratch = scratch(view, limits, cancel)?;
    let scene = super::routing::Scene {
        placements: &placements,
        obstacles: &[],
        walls: &[],
        width: f64::from(width),
        height: f64::from(height) - 64.0,
        style: super::routing::Style::ESTABLISHED,
        relaxed: false,
    };
    let solution = super::routing::solve(&scratch, &scene, &routes).map_err(|fault| fault.error)?;
    Ok(Sheet {
        bounds: plan.bounds,
        frames: Vec::new(),
        zones: plan.zones,
        headers: plan.headers,
        routes,
        solution,
        width,
        height,
        legend: Key::Strip,
        fitted: false,
    })
}

fn write(
    view: &View,
    prefix: &str,
    sheet: &Sheet<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    let mode = DrawMode {
        fitted: sheet.fitted,
        ..mode
    };
    let mut canvas = Canvas::new_draw(
        view,
        prefix,
        sheet.width,
        sheet.height,
        limits,
        cancel,
        mode,
    )?;
    for frame in &sheet.frames {
        canvas.frame(
            frame.id,
            frame.label,
            frame.bounds,
            frame.title,
            frame.dashed,
        )?;
    }
    for zone in &sheet.zones {
        canvas.zone(zone.id, zone.label, zone.bounds, zone.dashed)?;
    }
    for heading in &sheet.headers {
        header(&mut canvas, heading)?;
    }
    canvas.connect_solved(&sheet.routes, &sheet.solution)?;
    for (i, node) in view.nodes.iter().enumerate() {
        if node.data.case().is_some() {
            super::assurance::draw(&mut canvas, node, sheet.bounds[i], node_tag(view, node))?;
            continue;
        }
        let (badge, heading) = face(view, i);
        canvas.headed_node(
            node,
            sheet.bounds[i],
            shape(node),
            node_tag(view, node),
            badge.as_deref(),
            heading.as_deref(),
        )?;
    }
    if matches!(sheet.legend, Key::Strip) {
        canvas.legend(legend())?;
    }
    canvas.finish()
}

/// Every arrangement of a view as its own drawing, widest first. Each carries
/// the complete view; the page shows the widest one that fits.
pub(super) fn draw_all(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Vec<Drawing>> {
    validate(view)?;
    let sheets = match model(view)? {
        Some((model, back)) => fitted(view, &model, back, limits, cancel, false)?,
        None => vec![planned(view, limits, cancel)?],
    };
    sheets
        .iter()
        .enumerate()
        .map(|(position, sheet)| {
            write(
                view,
                prefix,
                sheet,
                limits,
                cancel,
                DrawMode {
                    arrangement: position as u8,
                    ..mode
                },
            )
        })
        .collect()
}

/// The widest arrangement: the drawing a receipt and a static preview record.
pub(super) fn draw(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    validate(view)?;
    let sheet = match model(view)? {
        Some((model, back)) => fitted(view, &model, back, limits, cancel, true)?.remove(0),
        None => planned(view, limits, cancel)?,
    };
    write(view, prefix, &sheet, limits, cancel, mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Shipped views that must read whole in a 358px column: chains, small
    /// fans and a role-by-step flow.
    const PHONE_VIEWS: [&str; 10] = [
        "diagrams-0/overview",
        "diagrams-0/rendering",
        "architecture/monitor-detail",
        "data-flow/handoffs",
        "flowchart/review",
        "palette-mappings/overview",
        "verify-0/round-trip",
        "trace-0/provenance",
        "convert-0/conversion",
        "documentation-0/guide-flow",
    ];

    #[test]
    fn clearance_bands_expand_only_requested_intervals() {
        let mut axis = AxisBudget::new(2);
        axis.request(10.0, 20.0, 20.0);
        axis.request(15.0, 25.0, 30.0);
        axis.prepare();
        assert!(axis.map(20.0) - axis.map(10.0) >= 20.0);
        assert!(axis.map(25.0) - axis.map(15.0) >= 30.0);
        assert_eq!(axis.map(5.0), 5.0);
        assert_eq!(axis.map(30.0) - axis.map(25.0), 5.0);
        axis.clear();
        assert_eq!(axis.map(30.0), 30.0);
    }

    #[test]
    fn fixed_canvas_observes_cancellation_between_selections() -> Result<()> {
        struct CancelAfter {
            polls: std::cell::Cell<usize>,
            allowed: usize,
        }
        impl Cancellation for CancelAfter {
            fn is_cancelled(&self) -> bool {
                let polls = self.polls.get();
                self.polls.set(polls + 1);
                polls >= self.allowed
            }
        }
        let mut view = authored(
            json!({"kind":"architecture","direction":"right"}),
            json!([{"id":"a","label":"A"}]),
            json!([]),
        );
        view.size = Size::DocInline;
        let (model, back) = model(&view)?
            .ok_or_else(|| fail(&view, "architecture test view has no graph model"))?;
        let limits = Limits::bounded();
        let preset = CancelAfter {
            polls: 0.into(),
            allowed: usize::MAX,
        };
        fitted(&view, &model, back, &limits, &preset, true)?;
        let responsive = CancelAfter {
            polls: 0.into(),
            allowed: preset.polls.get(),
        };
        let Err(error) = fitted(&view, &model, back, &limits, &responsive, false) else {
            return Err(fail(
                &view,
                "expected cancellation after selecting the fixed canvas",
            ));
        };
        assert_eq!(
            error.disposition,
            regen_core::contracts::Disposition::Cancelled
        );
        assert_eq!(error.code, "cancelled");
        assert_eq!(error.message, "document operation cancelled");
        Ok(())
    }

    #[test]
    fn full_label_text_is_kept_without_inflating_cards() {
        let label = "Inspect the complete generated artifact and native trace";
        let wide = authored(
            json!({"kind":"architecture","direction":"right"}),
            json!([{"id":"a","label":"Input"},{"id":"b","label":"Output"}]),
            json!([{"id":"ab","from":"a","to":"b","label":label}]),
        );
        let plain = authored(
            json!({"kind":"architecture","direction":"right"}),
            json!([{"id":"a","label":"Input"},{"id":"b","label":"Output"}]),
            json!([{"id":"ab","from":"a","to":"b"}]),
        );
        let geometry = |view: &View| {
            draw(
                view,
                "channel",
                &Limits::bounded(),
                &regen_core::NeverCancel,
                DrawMode::INTERACTIVE,
            )
            .unwrap()
            .geometry
        };
        let (labelled, bare) = (geometry(&wide), geometry(&plain));
        let sizes = |value: &serde_json::Value| -> Vec<(u64, u64)> {
            value["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|node| {
                    let b = &node["bounds"];
                    (b["width"].as_u64().unwrap(), b["height"].as_u64().unwrap())
                })
                .collect()
        };
        assert_eq!(sizes(&labelled), sizes(&bare));
        assert_eq!(labelled["paths"][0]["data"]["labels"][0]["text"], label);
    }

    /// Every graph view the repository ships: the authored examples and the
    /// diagram fences of the guide.
    fn shipped() -> Vec<(String, View)> {
        let mut books: Vec<(String, String)> = [
            (
                "architecture",
                include_str!("../../../../examples/diagrams/graph/architecture.json"),
            ),
            (
                "flowchart",
                include_str!("../../../../examples/diagrams/graph/flowchart.json"),
            ),
            (
                "state-machine",
                include_str!("../../../../examples/diagrams/graph/state-machine.json"),
            ),
            (
                "tree",
                include_str!("../../../../examples/diagrams/graph/tree.json"),
            ),
            (
                "data-flow",
                include_str!("../../../../examples/diagrams/graph/data-flow.json"),
            ),
            (
                "dependency-graph",
                include_str!("../../../../examples/diagrams/graph/dependency-graph.json"),
            ),
            (
                "palette-mappings",
                include_str!("../../../../examples/diagrams/palette-mappings.json"),
            ),
            (
                "assurance-case",
                include_str!("../../../../examples/diagrams/graph/assurance-case-complete.json"),
            ),
        ]
        .into_iter()
        .map(|(name, source)| (name.to_owned(), source.to_owned()))
        .collect();
        for (page, source) in [
            ("diagrams", include_str!("../../../../docs/diagrams.md")),
            (
                "assurance-cases",
                include_str!("../../../../docs/assurance-cases.md"),
            ),
            ("convert", include_str!("../../../../docs/convert.md")),
            ("verify", include_str!("../../../../docs/verify.md")),
            ("trace", include_str!("../../../../docs/trace.md")),
            ("site", include_str!("../../../../docs/site.md")),
            ("report", include_str!("../../../../docs/report.md")),
            (
                "documentation",
                include_str!("../../../../docs/documentation.md"),
            ),
        ] {
            for (index, fence) in source.split("\n\n```regen-diagram\n").skip(1).enumerate() {
                books.push((
                    format!("{page}-{index}"),
                    fence.split("\n```").next().unwrap().to_owned(),
                ));
            }
        }
        let mut views = Vec::new();
        for (name, source) in books {
            let book: Book =
                serde_json::from_str(&source).unwrap_or_else(|error| panic!("{name}: {error}"));
            for view in book.views {
                if model(&view).unwrap().is_some() {
                    views.push((format!("{name}/{}", view.id), view));
                }
            }
        }
        assert!(
            views.len() >= 16,
            "the shipped corpus shrank to {}",
            views.len()
        );
        views
    }
    type DrawnPath = (String, Vec<(f64, f64)>, Vec<[f64; 4]>);
    struct Drawn {
        width: f64,
        boxes: Vec<(String, [f64; 4])>,
        paths: Vec<DrawnPath>,
    }
    /// Every arrangement of every shipped view, drawn once for all the checks below.
    fn corpus() -> &'static Vec<(String, View, Vec<Drawn>)> {
        static CORPUS: std::sync::OnceLock<Vec<(String, View, Vec<Drawn>)>> =
            std::sync::OnceLock::new();
        CORPUS.get_or_init(|| {
            shipped()
                .into_iter()
                .map(|(name, view)| {
                    let all = drawn(&view);
                    (name, view, all)
                })
                .collect()
        })
    }
    fn drawn(view: &View) -> Vec<Drawn> {
        draw_all(
            view,
            "shipped",
            &Limits::bounded(),
            &regen_core::NeverCancel,
            DrawMode::INTERACTIVE,
        )
        .unwrap()
        .into_iter()
        .map(|drawing| {
            let boxes = drawing.geometry["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|node| {
                    let n = |key: &str| node["bounds"][key].as_f64().unwrap() / 100.0;
                    (
                        node["id"].as_str().unwrap().to_owned(),
                        [n("x"), n("y"), n("x") + n("width"), n("y") + n("height")],
                    )
                })
                .collect();
            let paths = drawing.geometry["paths"]
                .as_array()
                .unwrap()
                .iter()
                .map(|path| {
                    let points = path["data"]["points"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()))
                        .collect();
                    let labels = path["data"]["labels"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|label| {
                            let n = |key: &str| label["bounds"][key].as_f64().unwrap();
                            [n("x"), n("y"), n("x") + n("width"), n("y") + n("height")]
                        })
                        .collect();
                    (path["id"].as_str().unwrap().to_owned(), points, labels)
                })
                .collect();
            Drawn {
                width: drawing.geometry["width"].as_f64().unwrap(),
                boxes,
                paths,
            }
        })
        .collect()
    }
    fn overlap(a: [f64; 4], b: [f64; 4]) -> bool {
        a[0] < b[2] - 0.01 && a[2] > b[0] + 0.01 && a[1] < b[3] - 0.01 && a[3] > b[1] + 0.01
    }
    /// A leg as the thin box it covers, for the same overlap test as cards.
    fn leg(a: (f64, f64), b: (f64, f64)) -> [f64; 4] {
        [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
    }
    fn passes(a: (f64, f64), b: (f64, f64), card: [f64; 4]) -> bool {
        let leg = leg(a, b);
        if (a.1 - b.1).abs() < 0.01 {
            a.1 > card[1] + 0.01
                && a.1 < card[3] - 0.01
                && leg[2] > card[0] + 0.01
                && leg[0] < card[2] - 0.01
        } else {
            a.0 > card[0] + 0.01
                && a.0 < card[2] - 0.01
                && leg[3] > card[1] + 0.01
                && leg[1] < card[3] - 0.01
        }
    }

    #[test]
    fn cross_band_events_stay_outside_frames_and_bypass_unrelated_states()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        for source in [
            include_str!("../../../regen-state/contracts/architecture.json"),
            include_str!("../../../../examples/diagrams/graph/state-machine.json"),
        ] {
            let book: Book = serde_json::from_str(source)?;
            let view = book.views.first().ok_or("missing overview")?;
            let (model, back) = model(view)?.ok_or("missing band model")?;
            let limits = Limits::bounded();
            let sheets = fitted(view, &model, back, &limits, &regen_core::NeverCancel, false)?;
            for sheet in sheets {
                for (edge, route) in view.edges.iter().zip(&sheet.solution.routed) {
                    let a = *sheet
                        .bounds
                        .get(index(view, &edge.from)?)
                        .ok_or("missing source")?;
                    let b = *sheet
                        .bounds
                        .get(index(view, &edge.to)?)
                        .ok_or("missing target")?;
                    for frame in &sheet.frames {
                        let wall = frame.bounds;
                        if !wall.intersects(a) || !wall.intersects(b) {
                            for (label, mask) in &route.labels {
                                assert!(!wall.intersects(*mask), "{label} inside {}", frame.label);
                            }
                        }
                        if !wall.intersects(a) && !wall.intersects(b) {
                            for [start, end] in route.points.array_windows() {
                                assert!(
                                    !passes(
                                        (start.x, start.y),
                                        (end.x, end.y),
                                        [wall.x, wall.y, wall.right(), wall.bottom()]
                                    ),
                                    "{} through {}",
                                    edge.id,
                                    frame.label
                                );
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn shipped_views_place_cards_apart_and_route_around_them() {
        for (name, view, arrangements) in corpus() {
            for (position, drawn) in arrangements.iter().enumerate() {
                let at = format!("{name} arrangement {position}");
                for (index, (_, a)) in drawn.boxes.iter().enumerate() {
                    for (_, b) in &drawn.boxes[index + 1..] {
                        assert!(
                            !overlap([a[0] - 8.0, a[1] - 8.0, a[2] + 8.0, a[3] + 8.0], *b),
                            "{at}: cards closer than eight pixels"
                        );
                    }
                }
                assert_eq!(
                    drawn.paths.len(),
                    view.edges.len(),
                    "{at}: a relation is missing"
                );
                for (id, points, labels) in &drawn.paths {
                    let edge = view.edges.iter().find(|edge| edge.id == *id).unwrap();
                    // A label for every labelled relation; the displayed return of a
                    // dependency cycle carries its note as well.
                    assert!(
                        labels.len() >= usize::from(!edge.label.is_empty()),
                        "{at}: {id} lost its label"
                    );
                    // Decisions and the round, slanted, tabbed or marked GSN outlines
                    // sit inside their box: their own end legs start on the outline.
                    let node = |card: &str| view.nodes.iter().find(|node| node.id == card).unwrap();
                    let diamond = |card: &str| {
                        matches!(node(card).data, NodeData::Decision {} | NodeData::Merge {})
                    };
                    let inset = |card: &str| diamond(card) || node(card).data.case().is_some();
                    for (leg, pair) in points.windows(2).enumerate() {
                        // Every leg is upright or level, and stays out of every card.
                        assert!(
                            (pair[0].0 - pair[1].0).abs() < 0.01
                                || (pair[0].1 - pair[1].1).abs() < 0.01,
                            "{at}: {id} has a slanted leg"
                        );
                        for (card, bounds) in &drawn.boxes {
                            // A decision is a diamond inside its box: its own first
                            // or last leg starts on the slanted edge.
                            let own = (leg == 0 && *card == edge.from
                                || leg + 2 == points.len() && *card == edge.to)
                                && inset(card);
                            assert!(
                                own || !passes(pair[0], pair[1], *bounds),
                                "{at}: {id} passes through {card}"
                            );
                        }
                    }
                    // Both ends stand on the border of their own card; on a GSN
                    // element, exactly where assurance::project moves the border
                    // point the end leg leaves from onto the drawn outline.
                    for (point, card, next) in [
                        (points[0], &edge.from, points[1]),
                        (points[points.len() - 1], &edge.to, points[points.len() - 2]),
                    ] {
                        let bounds = drawn.boxes.iter().find(|(id, _)| id == card).unwrap().1;
                        if let Some(outline) = super::super::assurance::outline(node(card)) {
                            let (side, border) = if (point.0 - next.0).abs() < 0.01 {
                                if next.1 < point.1 {
                                    (
                                        Side::Top,
                                        Point {
                                            x: point.0,
                                            y: bounds[1],
                                        },
                                    )
                                } else {
                                    (
                                        Side::Bottom,
                                        Point {
                                            x: point.0,
                                            y: bounds[3],
                                        },
                                    )
                                }
                            } else if next.0 < point.0 {
                                (
                                    Side::Left,
                                    Point {
                                        x: bounds[0],
                                        y: point.1,
                                    },
                                )
                            } else {
                                (
                                    Side::Right,
                                    Point {
                                        x: bounds[2],
                                        y: point.1,
                                    },
                                )
                            };
                            let rect = Rect {
                                x: bounds[0],
                                y: bounds[1],
                                width: bounds[2] - bounds[0],
                                height: bounds[3] - bounds[1],
                            };
                            let expected =
                                super::super::assurance::project(outline, rect, side, border);
                            assert!(
                                (expected.x - point.0).abs() < 0.5
                                    && (expected.y - point.1).abs() < 0.5,
                                "{at}: {id} ends at {point:?}, not on the outline of {card} at ({}, {})",
                                expected.x,
                                expected.y
                            );
                            continue;
                        }
                        let on_border = (point.0 >= bounds[0] - 0.01
                            && point.0 <= bounds[2] + 0.01
                            && point.1 >= bounds[1] - 0.01
                            && point.1 <= bounds[3] + 0.01)
                            && !(point.0 > bounds[0] + 0.01
                                && point.0 < bounds[2] - 0.01
                                && point.1 > bounds[1] + 0.01
                                && point.1 < bounds[3] - 0.01
                                && !diamond(card));
                        assert!(on_border, "{at}: {id} does not meet the border of {card}");
                    }
                    for label in labels {
                        for (card, bounds) in &drawn.boxes {
                            assert!(
                                !overlap(*label, *bounds),
                                "{at}: the label of {id} covers {card}"
                            );
                        }
                        for (other, legs, masks) in &drawn.paths {
                            for pair in legs.windows(2) {
                                assert!(
                                    !passes(pair[0], pair[1], *label),
                                    "{at}: {other} runs over the label of {id}"
                                );
                            }
                            for mask in masks {
                                assert!(
                                    other == id && mask == label || !overlap(*label, *mask),
                                    "{at}: labels of {id} and {other} collide"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn shipped_views_attach_every_relation_at_its_own_point() {
        for (name, view, arrangements) in corpus() {
            for (position, drawn) in arrangements.iter().enumerate() {
                let mut ends: Vec<(String, (f64, f64), String)> = Vec::new();
                for (id, points, _) in &drawn.paths {
                    let edge = view.edges.iter().find(|edge| edge.id == *id).unwrap();
                    ends.push((edge.from.clone(), points[0], id.clone()));
                    ends.push((edge.to.clone(), points[points.len() - 1], id.clone()));
                }
                for (index, a) in ends.iter().enumerate() {
                    for b in &ends[index + 1..] {
                        if a.0 == b.0 {
                            let apart = (a.1.0 - b.1.0).abs() + (a.1.1 - b.1.1).abs();
                            assert!(
                                apart >= 7.99,
                                "{name} arrangement {position}: {} and {} share an attachment point on {}",
                                a.2,
                                b.2,
                                a.0
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn shipped_views_keep_relations_short_of_bends() {
        let (mut relations, mut bends, mut straight, mut detours) = (0, 0, 0, 0);
        // Every shipped view, the complete GSN case included: since the case's Module is
        // supported by its Goal (GSN 1:4.2), no arrangement needs more than the budget.
        for (name, _, arrangements) in corpus() {
            for (position, drawn) in arrangements.iter().enumerate() {
                let mut long = 0;
                for (id, points, _) in &drawn.paths {
                    let count = points.len() - 2;
                    assert!(
                        count <= 6,
                        "{name} arrangement {position}: {id} takes {count} bends"
                    );
                    long += usize::from(count > 2);
                    if position == 0 {
                        relations += 1;
                        bends += count;
                        straight += usize::from(count == 0);
                        detours += usize::from(count > 2);
                    }
                }
                assert!(
                    long <= 3,
                    "{name} arrangement {position}: {long} relations take more than two bends"
                );
            }
        }
        // The widest arrangements together: two bends is the common case, straight the most common.
        assert!(
            bends * 10 <= relations * 12,
            "{bends} bends on {relations} relations"
        );
        assert!(
            straight * 2 >= relations,
            "only {straight} of {relations} relations are straight"
        );
        assert!(
            detours * 10 <= relations,
            "{detours} of {relations} relations take more than two bends"
        );
    }

    #[test]
    fn shipped_views_read_at_native_size_in_an_article_column() {
        // The page shows the widest arrangement whose world fits the figure, inside
        // a one-pixel frame, and never enlarges it past a third. A scale of one is
        // 12px names and 11px labels.
        let scale = |widths: &[f64], container: f64| {
            let shown = widths
                .iter()
                .copied()
                .find(|width| width + 2.0 <= container)
                .unwrap_or(*widths.last().unwrap());
            ((container - 2.0) / shown).min(4.0 / 3.0)
        };
        let mut narrow = Vec::new();
        for (name, _, arrangements) in corpus() {
            let widths: Vec<f64> = arrangements.iter().map(|drawn| drawn.width).collect();
            assert!(
                widths.windows(2).all(|pair| pair[1] < pair[0]),
                "{name}: arrangements are not strictly narrower: {widths:?}"
            );
            for container in [1440.0, 1024.0, 733.0] {
                assert!(
                    scale(&widths, container) >= 1.0,
                    "{name}: names fall below 12px in a {container}px column ({widths:?})"
                );
            }
            if scale(&widths, 358.0) < 1.0 {
                narrow.push(name.as_str());
            }
        }
        // In a 358px column the plainer views still read whole. Views whose
        // relations need more room than 356 pixels in every arrangement open at
        // native size with zoom controls instead; they stay a minority.
        for name in PHONE_VIEWS {
            assert!(corpus().iter().any(|(id, _, _)| id == name), "{name}");
            assert!(
                !narrow.contains(&name),
                "{name} no longer fits a 358px column"
            );
        }
        assert!(
            narrow.len() * 2 <= corpus().len(),
            "{} of {} views need controls in a 358px column: {narrow:?}",
            narrow.len(),
            corpus().len()
        );
    }

    #[test]
    fn drawing_is_deterministic() {
        // Exercise authored groups and bands as well as the guide's ranked views.
        let selected = [
            "flowchart/review",
            "architecture/overview",
            "verify-0/round-trip",
            "documentation-0/guide-flow",
            "state-machine/lifecycle",
            "tree/decomposition",
            "data-flow/handoffs",
        ];
        let views = shipped();
        for name in selected {
            assert!(views.iter().any(|(id, _)| id == name), "{name}");
        }
        for (name, view) in views
            .into_iter()
            .filter(|(id, _)| selected.contains(&id.as_str()))
        {
            let once = draw_all(
                &view,
                "same",
                &Limits::bounded(),
                &regen_core::NeverCancel,
                DrawMode::INTERACTIVE,
            )
            .unwrap();
            let again = draw_all(
                &view,
                "same",
                &Limits::bounded(),
                &regen_core::NeverCancel,
                DrawMode::INTERACTIVE,
            )
            .unwrap();
            assert_eq!(once.len(), again.len(), "{name}");
            for (a, b) in once.iter().zip(&again) {
                assert!(
                    a.svg == b.svg && a.geometry == b.geometry,
                    "{name}: two runs differ"
                );
            }
            // The widest arrangement is the one a single drawing returns.
            let single = draw(
                &view,
                "same",
                &Limits::bounded(),
                &regen_core::NeverCancel,
                DrawMode::INTERACTIVE,
            )
            .unwrap();
            assert!(
                single.svg == once[0].svg,
                "{name}: the receipt drawing is not the widest arrangement"
            );
        }
    }

    #[test]
    fn content_without_a_clean_route_is_drawn_not_refused() {
        // Nine cards, every one tied to the next three: far more relations than
        // any tidy arrangement has room for. The view is still drawn whole.
        let nodes: Vec<_> = (0..9).map(|i| json!({"id":format!("n{i}"),"label":format!("Component with a long name {i}"),"technical":"technical/detail/that/wraps and wraps"})).collect();
        let mut edges = Vec::new();
        for i in 0..9 {
            for step in [1, 2, 4] {
                if edges.len() < 12 {
                    edges.push(json!({"id":format!("e{i}-{step}"),"from":format!("n{i}"),"to":format!("n{}", (i + step) % 9),"label":"RELATION LABEL","relation":"reference"}));
                }
            }
        }
        let view = authored(
            json!({"kind":"architecture","direction":"right"}),
            json!(nodes),
            json!(edges),
        );
        let drawings = draw_all(
            &view,
            "dense",
            &Limits::bounded(),
            &regen_core::NeverCancel,
            DrawMode::INTERACTIVE,
        )
        .unwrap();
        for drawing in &drawings {
            assert_eq!(drawing.geometry["nodes"].as_array().unwrap().len(), 9);
            let paths = drawing.geometry["paths"].as_array().unwrap();
            assert_eq!(paths.len(), 12);
            assert!(
                paths
                    .iter()
                    .all(|path| path["data"]["labels"].as_array().unwrap().len() == 1)
            );
        }
    }

    #[test]
    fn admitted_populations_always_draw_every_card_relation_and_label() {
        // A fixed pseudo-random population of admitted ungrouped, grouped and
        // ranked views up to the node and edge budgets: sparse, dense, cyclic,
        // disconnected, with self-contained groups and long labels.
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = |bound: usize| -> usize {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound as u64) as usize
        };
        let words = [
            "Source",
            "Renderer",
            "Independent review packet",
            "Store",
            "A",
            "Reconciliation of retained originals",
            "Gate",
            "native-output.json",
            "Queue",
        ];
        let labels = ["", "READS", "EXACT CLOSURE", "TO", "LOST RESPONSE", ""];
        for case in 0..14 {
            let count = 1 + next(9);
            let grouped = case % 3 == 1;
            let direction = if next(2) == 0 { "right" } else { "down" };
            let nodes: Vec<_> = (0..count).map(|i| {
                let mut node = json!({"id":format!("n{i}"),"label":words[next(words.len())],"technical":if next(3) == 0 { "detail/path + notes" } else { "" }});
                if grouped { node["group"] = json!(format!("g{}", i % 3.min(count))); }
                node
            }).collect();
            let wanted = next(13);
            let mut edges = Vec::new();
            for index in 0..wanted {
                let (from, to) = (next(count), next(count));
                if from == to {
                    continue;
                }
                let (label, relation) = (
                    labels[next(labels.len())],
                    ["flow", "reference", "read"][next(3)],
                );
                edges.push(json!({"id":format!("e{index}"),"from":format!("n{from}"),"to":format!("n{to}"),"label":label,"relation":relation}));
            }
            let layout = if grouped {
                let used: BTreeSet<usize> = (0..count).map(|i| i % 3.min(count)).collect();
                let titles = [
                    "Authored change and exact originals",
                    "Zone",
                    "Local inspection",
                ];
                json!({"kind":"architecture","direction":direction,"groups":used.iter().map(|g| json!({"id":format!("g{g}"),"label":titles[*g]})).collect::<Vec<_>>()})
            } else {
                json!({"kind":"architecture","direction":direction})
            };
            let view = authored(layout, json!(nodes), json!(edges));
            validate(&view).unwrap_or_else(|error| panic!("case {case}: {error}"));
            let drawings = draw_all(
                &view,
                "population",
                &Limits::bounded(),
                &regen_core::NeverCancel,
                DrawMode::INTERACTIVE,
            )
            .unwrap_or_else(|error| panic!("case {case}: {error}"));
            assert!(!drawings.is_empty() && drawings.len() <= 3, "case {case}");
            for drawing in &drawings {
                assert_eq!(
                    drawing.geometry["nodes"].as_array().unwrap().len(),
                    count,
                    "case {case}"
                );
                let paths = drawing.geometry["paths"].as_array().unwrap();
                assert_eq!(paths.len(), view.edges.len(), "case {case}");
                for edge in &view.edges {
                    let path = paths.iter().find(|path| path["id"] == edge.id).unwrap();
                    assert_eq!(
                        path["data"]["labels"].as_array().unwrap().len(),
                        usize::from(!edge.label.is_empty()),
                        "case {case}: {}",
                        edge.id
                    );
                }
            }
        }
    }

    #[test]
    fn long_names_widen_their_card_instead_of_refusing_the_view() {
        let name = "Reconciliation of independently retained originals";
        let technical =
            "a/very/long/technical/path/that/has/no/spaces/at/all/and/keeps/going/for/a/while.json";
        let view = authored(
            json!({"kind":"architecture","direction":"right","groups":[{"id":"g","label":"An unusually long group title that has to wrap inside a narrow column"}]}),
            json!([{"id":"a","label":name,"technical":technical,"group":"g"},{"id":"b","label":"B","group":"g"}]),
            json!([{"id":"ab","from":"a","to":"b","label":"TO"}]),
        );
        for drawing in draw_all(
            &view,
            "long",
            &Limits::bounded(),
            &regen_core::NeverCancel,
            DrawMode::INTERACTIVE,
        )
        .unwrap()
        {
            let svg = String::from_utf8(drawing.svg).unwrap();
            assert!(
                svg.contains("Reconciliation")
                    && svg.contains("while.json")
                    && svg.contains("unusually")
            );
        }
    }

    fn authored(
        layout: serde_json::Value,
        nodes: serde_json::Value,
        edges: serde_json::Value,
    ) -> View {
        serde_json::from_value(serde_json::json!({ "id": "test", "title": "Test", "description": "Authored test topology.",
            "size": "fit", "layout": layout, "nodes": nodes, "edges": edges })).unwrap()
    }

    #[test]
    fn published_cert_lineage_keeps_every_analysis_label() {
        // Artifact relationships projected through the shared mapping;
        // retain the label widths for this layout regression.
        let source=br#"{
          "format":"regen.diagram/1","id":"cert-case-lineage","title":"Artifact lineage",
          "description":"Relationships recorded by the native producer; select an artifact to inspect its exact retained content.",
          "root":"lineage","views":[{
            "id":"lineage","title":"Artifact lineage",
            "description":"Follow the producer-declared relationships between retained artifacts.",
            "size":"fit","layout":{"kind":"architecture","direction":"right"},
            "nodes":[
              {"id":"follow-up-examination-json","label":"follow-up-examination.json","technical":"Evidence","description":"application/json; 6037 bytes; SHA-256 ac04159e63c365b0d2111971ff7d67ada4d241687f19d7c2c4c442dfda15fcf5"},
              {"id":"packet-json","label":"packet.json","technical":"Output","description":"application/json; 4926 bytes; SHA-256 64c05acc8c2aed21c8065d41ce88cad48ae9201d95aa96034e0c18b02ccaec5a"},
              {"id":"partial-examination-json","label":"partial-examination.json","technical":"Evidence","description":"application/json; 5557 bytes; SHA-256 ce339b95a265969f543b9745427e207b8e5f33f3c3ab88a00900df1d9d9c4a04"},
              {"id":"unexamined-examination-json","label":"unexamined-examination.json","technical":"Evidence","description":"application/json; 5221 bytes; SHA-256 0c30a28469b6a4e4386709392d4db9452aa2c5d1d0fc595317a09c785a6362c3"},
              {"id":"unexamined-cert","label":"unexamined: native CASE analysis","technical":"Evidence","description":"application/json; 10953 bytes; SHA-256 2e60ab33ef4f5fc96dd346bfc50852de9307c71eca44083a8384a2e3ed2eea8b"},
              {"id":"partial-cert","label":"partial: native CASE analysis","technical":"Evidence","description":"application/json; 11268 bytes; SHA-256 e649ab5238bc6d7c731adca94a84e722329545dc33e08492429ef90eddce02b2"},
              {"id":"follow-up-cert","label":"follow-up: native CASE analysis","technical":"Evidence","description":"application/json; 11762 bytes; SHA-256 76c145bf84b86ed96c62eb961c32539815b76f29a04ad3eab1fcf4deeb005451"}
            ],
            "edges":[
              {"id":"relation-0","from":"packet-json","to":"unexamined-examination-json","label":"unexamined"},
              {"id":"relation-1","from":"packet-json","to":"partial-examination-json","label":"partial"},
              {"id":"relation-2","from":"packet-json","to":"follow-up-examination-json","label":"follow-up"},
              {"id":"relation-3","from":"unexamined-examination-json","to":"unexamined-cert","label":"case analysis"},
              {"id":"relation-4","from":"partial-examination-json","to":"partial-cert","label":"case analysis"},
              {"id":"relation-5","from":"follow-up-examination-json","to":"follow-up-cert","label":"case analysis"}
            ]
          }]
        }"#;
        let book: Book = serde_json::from_slice(source).unwrap();
        let view = &book.views[0];
        let drawing = draw(
            view,
            "published-cert-lineage",
            &Limits::bounded(),
            &regen_core::NeverCancel,
            DrawMode::INTERACTIVE,
        )
        .unwrap();
        let nodes = drawing.geometry["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 7);
        for node in &view.nodes {
            assert!(nodes.iter().any(|record| record["id"] == node.id));
        }
        let paths = drawing.geometry["paths"].as_array().unwrap();
        assert_eq!(paths.len(), 6);
        for edge in &view.edges {
            let path = paths.iter().find(|path| path["id"] == edge.id).unwrap();
            let text = edge.label.as_str();
            assert!(
                path["data"]["labels"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|label| label["text"] == text),
                "{}",
                edge.id
            );
        }
    }

    #[test]
    fn captured_workflow_lineage_keeps_actual_artifact_labels_and_every_relation() {
        // A native artifact lineage, including the authored order,
        // roles and identities.
        let source=br#"{
          "format":"regen.diagram/1","id":"workflow-case-lineage","title":"Artifact lineage",
          "description":"Relationships recorded by the native producer; select an artifact to inspect its exact retained content.",
          "root":"lineage","views":[{
            "id":"lineage","title":"Artifact lineage",
            "description":"Follow the producer-declared relationships between retained artifacts.",
            "size":"fit","layout":{"kind":"architecture","direction":"right"},
            "nodes":[
              {"id":"result-summary","label":"Computed native results","technical":"Evidence","description":"text/plain; 454 bytes; SHA-256 7d2f371eea2704c1b88115e212e7f78250942e203e1ceaabd3bb49467a3f7955"},
              {"id":"baseline-rs","label":"baseline.rs","technical":"Input","description":"text/plain; 111 bytes; SHA-256 ff49e70f9d67afa3711ffef84f771b6149d0f4aeb6e755880a3c2fa7e8cbf9c6"},
              {"id":"candidate-rs","label":"candidate.rs","technical":"Input","description":"text/plain; 110 bytes; SHA-256 63a9b83b7356d7b49e57055fa828297786a82ef65addb93c8644f64d417d7859"},
              {"id":"follow-up-examination-json","label":"follow-up-examination.json","technical":"Evidence","description":"application/json; 6037 bytes; SHA-256 ac04159e63c365b0d2111971ff7d67ada4d241687f19d7c2c4c442dfda15fcf5"},
              {"id":"packet-json","label":"packet.json","technical":"Output","description":"application/json; 4926 bytes; SHA-256 64c05acc8c2aed21c8065d41ce88cad48ae9201d95aa96034e0c18b02ccaec5a"},
              {"id":"partial-examination-json","label":"partial-examination.json","technical":"Evidence","description":"application/json; 5557 bytes; SHA-256 ce339b95a265969f543b9745427e207b8e5f33f3c3ab88a00900df1d9d9c4a04"},
              {"id":"plan-md","label":"plan.md","technical":"Input","description":"text/plain; 174 bytes; SHA-256 11df7e3b96cb740cad110abb6800ef799435b7bcf2d91689303e8295bc4595aa"},
              {"id":"unexamined-examination-json","label":"unexamined-examination.json","technical":"Evidence","description":"application/json; 5221 bytes; SHA-256 0c30a28469b6a4e4386709392d4db9452aa2c5d1d0fc595317a09c785a6362c3"},
              {"id":"verification-md","label":"verification.md","technical":"Input","description":"text/plain; 196 bytes; SHA-256 1a4fd1579b4bef6196ab982950e3b93961fcea4376b4a6d44bc7fb378e47b993"}
            ],
            "edges":[
              {"id":"relation-0","from":"plan-md","to":"packet-json","label":"intent"},
              {"id":"relation-1","from":"candidate-rs","to":"packet-json","label":"candidate"},
              {"id":"relation-2","from":"baseline-rs","to":"packet-json","label":"baseline"},
              {"id":"relation-3","from":"verification-md","to":"packet-json","label":"planned checks"},
              {"id":"relation-4","from":"packet-json","to":"unexamined-examination-json","label":"unexamined"},
              {"id":"relation-5","from":"packet-json","to":"partial-examination-json","label":"partial"},
              {"id":"relation-6","from":"packet-json","to":"follow-up-examination-json","label":"follow-up"},
              {"id":"relation-7","from":"result-summary","to":"packet-json","label":"exact closure"}
            ]
          }]
        }"#;
        let book: Book = serde_json::from_slice(source).unwrap();
        let view = &book.views[0];
        let drawing = draw(
            view,
            "actual-workflow-lineage",
            &Limits::bounded(),
            &regen_core::NeverCancel,
            DrawMode::INTERACTIVE,
        )
        .unwrap();
        let nodes = drawing.geometry["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), 9);
        for node in &view.nodes {
            assert!(nodes.iter().any(|record| record["id"] == node.id));
        }
        let paths = drawing.geometry["paths"].as_array().unwrap();
        assert_eq!(paths.len(), 8);
        for edge in &view.edges {
            let path = paths.iter().find(|path| path["id"] == edge.id).unwrap();
            let text = edge.label.as_str();
            assert!(
                path["data"]["labels"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|label| label["text"] == text),
                "{}",
                edge.id
            );
        }
    }

    #[test]
    fn admitted_fan_and_containment_populations_keep_every_connector_label() {
        type Case = (
            &'static str,
            usize,
            &'static [(usize, usize)],
            Option<usize>,
        );
        let cases: &[Case] = &[
            ("single", 1, &[], Some(0)),
            ("isolated", 3, &[], None),
            ("forest", 4, &[(0, 1), (2, 3)], None),
            ("tree", 4, &[(2, 0), (2, 1), (1, 3)], Some(2)),
            ("deep", 5, &[(0, 1), (1, 2), (2, 3), (3, 4)], None),
            (
                "wide",
                7,
                &[(0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (0, 6)],
                None,
            ),
            ("cycle", 3, &[(0, 1), (1, 2), (2, 0)], None),
            ("multiparent", 3, &[(0, 2), (1, 2)], None),
            (
                "independent-cycles",
                3,
                &[(0, 1), (1, 0), (0, 2), (2, 0)],
                None,
            ),
            ("disconnected-cycle", 3, &[(1, 2), (2, 1)], None),
            (
                "mixed-fan",
                9,
                &[
                    (0, 4),
                    (1, 4),
                    (2, 4),
                    (3, 4),
                    (4, 5),
                    (4, 6),
                    (4, 7),
                    (8, 4),
                ],
                None,
            ),
        ];
        let limits = Limits::bounded();
        for &(name, count, relations, root) in cases {
            let nodes: Vec<_> = (0..count)
                .map(|i| json!({"id":format!("n-{i}"),"label":format!("Unit {i}")}))
                .collect();
            let labels = [
                "intent",
                "candidate",
                "baseline",
                "planned checks",
                "unexamined",
                "partial",
                "follow-up",
                "exact closure",
            ];
            let edges: Vec<_> = relations
                .iter()
                .enumerate()
                .map(|(i, (from, to))| {
                    json!({
                        "id":format!("e-{i}"),"from":format!("n-{from}"),"to":format!("n-{to}"),
                        "label":if name=="mixed-fan" {labels[i]} else {"contains"},
                        "relation":if root.is_some() {"flow"} else {"reference"},
                    })
                })
                .collect();
            let layout = match root {
                Some(root) => json!({"kind":"tree","direction":"right","root":format!("n-{root}")}),
                None => json!({"kind":"architecture","direction":"right"}),
            };
            let view = authored(layout, json!(nodes), json!(edges));
            let drawing = draw(
                &view,
                "label-population",
                &limits,
                &regen_core::NeverCancel,
                DrawMode::INTERACTIVE,
            )
            .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(
                drawing.geometry["nodes"].as_array().unwrap().len(),
                count,
                "{name}"
            );
            let paths = drawing.geometry["paths"].as_array().unwrap();
            assert_eq!(paths.len(), relations.len(), "{name}");
            for edge in &view.edges {
                let path = paths.iter().find(|path| path["id"] == edge.id).unwrap();
                let expected = edge.label.as_str();
                assert!(
                    path["data"]["labels"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|label| label["text"] == expected),
                    "{name}: {}",
                    edge.id
                );
            }
        }
    }

    #[test]
    fn dependency_keeps_fan_in_and_one_cycle() {
        let view = authored(
            serde_json::json!({"kind":"dependency_graph"}),
            serde_json::json!([{"id":"a","label":"A"},{"id":"b","label":"B"},{"id":"c","label":"C"}]),
            serde_json::json!([{"id":"ab","from":"a","to":"b","relation":"dependency"},
                {"id":"ac","from":"a","to":"c","relation":"dependency"},
                {"id":"bc","from":"b","to":"c","relation":"dependency"},
                {"id":"ca","from":"c","to":"a","relation":"dependency"}]),
        );
        validate(&view).unwrap();
        let (rank, back) = dependency_ranks(&view).unwrap();
        assert!(back.is_some());
        assert_eq!(degree(&view, 2, true), 2);
        assert_eq!(rank.len(), view.nodes.len());
    }

    #[test]
    fn tree_rejects_shared_parentage() {
        let view = authored(
            serde_json::json!({"kind":"tree","root":"a"}),
            serde_json::json!([{"id":"a","label":"A"},{"id":"b","label":"B"},{"id":"c","label":"C"}]),
            serde_json::json!([{"id":"ab","from":"a","to":"b"},{"id":"ac","from":"a","to":"c"},{"id":"bc","from":"b","to":"c"}]),
        );
        assert!(validate(&view).is_err());
    }

    #[test]
    fn flowchart_rejects_indistinguishable_branches() {
        let view = authored(
            serde_json::json!({"kind":"flowchart"}),
            serde_json::json!([{"id":"s","label":"Start","data":{"kind":"start"}},
                {"id":"d","label":"Ready?","data":{"kind":"decision"}},
                {"id":"a","label":"Done","data":{"kind":"end"}},{"id":"b","label":"Stop","data":{"kind":"end"}}]),
            serde_json::json!([{"id":"sd","from":"s","to":"d"},{"id":"da","from":"d","to":"a","label":"yes"},
                {"id":"db","from":"d","to":"b","label":"YES"}]),
        );
        assert!(validate(&view).is_err());
    }

    #[test]
    fn state_rejects_terminal_with_outgoing_transition() {
        let view = authored(
            serde_json::json!({"kind":"state_machine"}),
            serde_json::json!([{"id":"s","label":"Start","data":{"kind":"start"}},
                {"id":"a","label":"Done","data":{"kind":"state","band":"success"}}]),
            serde_json::json!([{"id":"sa","from":"s","to":"a","label":"finish"},{"id":"as","from":"a","to":"s","label":"restart"}]),
        );
        assert!(validate(&view).is_err());
    }

    #[test]
    fn data_flow_rejects_two_nodes_in_one_role_step_cell() {
        let view = authored(
            serde_json::json!({"kind":"data_flow","lanes":[{"id":"role","label":"Author"}],"steps":[{"id":"write","label":"Write"}]}),
            serde_json::json!([{"id":"a","label":"A","group":"role","stage":"write"},{"id":"b","label":"B","group":"role","stage":"write"}]),
            serde_json::json!([]),
        );
        assert!(validate(&view).is_err());
    }

    #[test]
    fn architecture_feedback_remains_in_one_component_rank() {
        let view = authored(
            serde_json::json!({"kind":"architecture"}),
            serde_json::json!([{"id":"a","label":"A"},{"id":"b","label":"B"},{"id":"c","label":"C"}]),
            serde_json::json!([{"id":"ab","from":"a","to":"b"},{"id":"ba","from":"b","to":"a"},
                {"id":"bc","from":"b","to":"c"}]),
        );
        validate(&view).unwrap();
        let rank = architecture_ranks(&view).unwrap();
        assert_eq!(rank[0], rank[1]);
        assert!(rank[2] > rank[1]);
    }

    #[test]
    fn tree_keeps_levels_apart_and_a_parent_in_line_with_a_child() {
        let view = authored(
            serde_json::json!({"kind":"tree","root":"a"}),
            serde_json::json!([{"id":"a","label":"A"},{"id":"b","label":"B"},{"id":"c","label":"C"},
                {"id":"d","label":"D"},{"id":"e","label":"E"}]),
            serde_json::json!([{"id":"ab","from":"a","to":"b"},{"id":"ac","from":"a","to":"c"},
                {"id":"bd","from":"b","to":"d"},{"id":"be","from":"b","to":"e"}]),
        );
        validate(&view).unwrap();
        let drawing = draw(
            &view,
            "tree",
            &Limits::bounded(),
            &regen_core::NeverCancel,
            DrawMode::INTERACTIVE,
        )
        .unwrap();
        let bounds: Vec<(f64, f64, f64, f64)> = view
            .nodes
            .iter()
            .map(|node| {
                let record = drawing.geometry["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|record| record["id"] == node.id)
                    .unwrap();
                let n = |key: &str| record["bounds"][key].as_f64().unwrap() / 100.0;
                (n("x"), n("y"), n("width"), n("height"))
            })
            .collect();
        let centre = |i: usize| bounds[i].0 + bounds[i].2 / 2.0;
        // Each level sits under the one before it, siblings side by side.
        assert!(bounds[0].1 + bounds[0].3 < bounds[1].1 && bounds[1].1 + bounds[1].3 < bounds[3].1);
        assert!(bounds[1].0 + bounds[1].2 < bounds[2].0 && bounds[3].0 + bounds[3].2 < bounds[4].0);
        // A parent stands in line with one of its children, so that relation is straight.
        assert!(
            [1, 2]
                .iter()
                .any(|&child| (centre(0) - centre(child)).abs() < 0.5)
        );
        assert!(
            [3, 4]
                .iter()
                .any(|&child| (centre(1) - centre(child)).abs() < 0.5)
        );
        let straight = drawing.geometry["paths"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|path| path["data"]["points"].as_array().unwrap().len() == 2)
            .count();
        assert!(straight >= 2);
    }

    #[test]
    fn high_level_separates_sources_cluster_and_crosscut()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let view = authored(
            serde_json::json!({"kind":"high_level",
            "phases":[{"id":"input","label":"Source material for publication in every supported language\nincluding attachments"},{"id":"render","label":"Render"}],
            "boundary":"Proposed cluster","orchestration":"schedule","crosscuts":["access"]}),
            serde_json::json!([{"id":"source","label":"Source","stage":"input","data":{"kind":"component","role":"input"}},
                {"id":"render","label":"Render","stage":"render"},{"id":"schedule","label":"Schedule"},
                {"id":"access","label":"Access"}]),
            serde_json::json!([{"id":"sr","from":"source","to":"render","label":"JSON"},
                {"id":"trigger","from":"schedule","to":"render","relation":"trigger"}]),
        );
        validate(&view)?;
        let Layout::HighLevel {
            phases,
            boundary,
            orchestration,
            crosscuts,
        } = &view.layout
        else {
            unreachable!()
        };
        let plan = high_plan(&view, phases, boundary, orchestration.as_deref(), crosscuts);
        let [source, cluster] = plan.zones.as_slice() else {
            return Err("expected two zones".into());
        };
        let [input, render, schedule, access] = plan.bounds.as_slice() else {
            return Err("expected four nodes".into());
        };
        let [first, second] = plan.headers.as_slice() else {
            return Err("expected two phase headers".into());
        };
        assert!(input.right() < cluster.bounds.x && input.x >= source.bounds.x);
        assert!(render.x >= cluster.bounds.x && render.right() <= cluster.bounds.right());
        assert!(schedule.bottom() < render.y && access.y > cluster.bounds.bottom());
        let (long, short) = first.label.split_once('\n').ok_or("expected two lines")?;
        let width = super::super::text::width(long, 14.0);
        assert!(width > input.width + 80.0);
        assert!(width + 48.0 <= first.bounds.width);

        let drawing = draw(
            &view,
            "phases",
            &Limits::bounded(),
            &regen_core::NeverCancel,
            DrawMode::INTERACTIVE,
        )?;
        let svg = std::str::from_utf8(&drawing.svg)?;
        for (node, phase, label, offset) in [
            (input, first, long, -10.0),
            (input, first, short, 10.0),
            (render, second, "Render", 0.0),
        ] {
            let x = node.cx();
            let y = phase.bounds.cy() + 4.0 + offset;
            assert!(svg.contains(&format!(
                r#"<text x="{x}" y="{y}" class="rgd-group" text-anchor="middle">{label}</text>"#
            )));
        }
        Ok(())
    }

    #[test]
    fn dependency_rejects_two_independent_cycles() {
        let view = authored(
            serde_json::json!({"kind":"dependency_graph"}),
            serde_json::json!([{"id":"a","label":"A"},{"id":"b","label":"B"},{"id":"c","label":"C"},{"id":"d","label":"D"}]),
            serde_json::json!([{"id":"ab","from":"a","to":"b","relation":"dependency"},
                {"id":"ba","from":"b","to":"a","relation":"dependency"},
                {"id":"cd","from":"c","to":"d","relation":"dependency"},
                {"id":"dc","from":"d","to":"c","relation":"dependency"}]),
        );
        assert!(validate(&view).is_err());
    }

    #[test]
    fn graph_rejects_irrelevant_relational_metadata() {
        let view = authored(
            serde_json::json!({"kind":"architecture"}),
            serde_json::json!([{"id":"a","label":"A"},{"id":"b","label":"B"}]),
            serde_json::json!([{"id":"ab","from":"a","to":"b","multiplicity":{"from":"1","to":"*"}}]),
        );
        assert!(validate(&view).is_err());
    }
}
