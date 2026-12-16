// SPDX-License-Identifier: Apache-2.0
//! Resolve obligations on the original graphs, before splitting them for display.
use super::super::assurance::{MAX_EDGES, MAX_NODES, MAX_RANK_WIDTH};
use super::{
    bad,
    input::{Case, Cases, Element, Link, Point},
};
use regen_core::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};

type Graph<'a> = BTreeMap<&'a str, Vec<&'a str>>;

fn reachable<'a>(root: &'a str, graph: &Graph<'a>) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if seen.insert(id)
            && let Some(next) = graph.get(id)
        {
            stack.extend(next);
        }
    }
    seen
}

fn acyclic(graph: &Graph<'_>) -> Result<()> {
    let mut incoming = BTreeMap::<_, usize>::new();
    for (&id, children) in graph {
        incoming.entry(id).or_default();
        for &child in children {
            *incoming.entry(child).or_default() += 1;
        }
    }
    let mut ready: Vec<_> = incoming
        .iter()
        .filter_map(|(&id, &n)| (n == 0).then_some(id))
        .collect();
    while let Some(id) = ready.pop() {
        incoming.remove(id);
        for child in graph.get(id).into_iter().flatten() {
            if let Some(count) = incoming.get_mut(child) {
                *count -= 1;
                if *count == 0 {
                    ready.push(child);
                }
            }
        }
    }
    if let Some((id, _)) = incoming.first_key_value() {
        return Err(bad(format!("{id}: remove the reference cycle")));
    }
    Ok(())
}

pub(super) struct Page<'a> {
    pub anchor: &'a str,
    pub nodes: Vec<&'a str>,
    pub links: Vec<&'a Link>,
}

fn companion(link: &Link) -> &str {
    if link.kind == "challenges" {
        &link.from
    } else {
        &link.to
    }
}

impl<'a> Page<'a> {
    fn new(anchor: &'a str) -> Self {
        Self {
            anchor,
            nodes: vec![anchor],
            links: Vec::new(),
        }
    }

    // One fan has just two ranks. Contexts stand beside the anchor. An
    // objection stands beside its target, or the source of a challenged
    // relation (following challenges to challenges), as in assurance::bands.
    fn fits(&self, group: &[&Link]) -> bool {
        if self.links.len() + group.len() > MAX_EDGES {
            return false;
        }
        let links = self.links.iter().chain(group);
        let mut rank = BTreeMap::from([(self.anchor, false)]);
        let mut fan = 0;
        for link in links.clone().filter(|l| l.kind != "challenges") {
            fan += 1;
            rank.insert(link.to.as_str(), link.kind == "supported_by");
        }
        // Groups are in target-before-objection order. Ordinary edges
        // originate at the anchor, so only lower-rank challenges need IDs.
        let mut lower_edges = Vec::new();
        for link in links.filter(|l| l.kind == "challenges") {
            let below = rank
                .get(link.to.as_str())
                .copied()
                .unwrap_or_else(|| lower_edges.contains(&link.to.as_str()));
            rank.entry(link.from.as_str()).or_insert(below);
            if below {
                lower_edges.push(link.id.as_str());
            }
        }
        let below = rank.values().filter(|&&b| b).count();
        fan <= 4
            && rank.len() <= MAX_NODES
            && below <= MAX_RANK_WIDTH
            && rank.len() - below <= MAX_RANK_WIDTH
    }

    fn extend(&mut self, group: &[&'a Link]) {
        for &link in group {
            let node = companion(link);
            if !self.nodes.contains(&node) {
                self.nodes.push(node);
            }
            self.links.push(link);
        }
    }
}

pub(super) struct Plan<'a> {
    pub nodes: BTreeMap<&'a str, &'a Element>,
    pub pages: Vec<Page<'a>>,
    pub targets: BTreeMap<&'a str, (&'a str, &'a str)>,
    pub unsupported: BTreeSet<&'a str>,
}

pub(super) fn plan<'a>(cases: &'a Cases, root: &str) -> Result<BTreeMap<&'a str, Plan<'a>>> {
    let mut plans = BTreeMap::new();
    let mut graph = Graph::new();
    let mut goals = BTreeSet::new();
    for (id, case) in cases {
        let mut targets = BTreeMap::new();
        for node in &case.nodes {
            if let Some(away) = &node.away {
                let other = cases.get(&away.module).ok_or_else(|| {
                    bad(format!("{id}/{}: select module {}", node.id, away.module))
                })?;
                let goal = away.goal.as_deref().unwrap_or(&other.header.root_goal);
                if !other.nodes.iter().any(|n| n.id == goal && n.kind == "goal") {
                    return Err(bad(format!(
                        "{id}/{}: {}:{goal} is not a goal",
                        node.id, away.module
                    )));
                }
                graph.entry(id).or_default().push(&away.module);
                targets.insert(node.id.as_str(), (away.module.as_str(), goal));
                goals.insert((away.module.as_str(), goal));
            }
        }
        plans.insert(
            id.as_str(),
            Plan {
                nodes: BTreeMap::new(),
                pages: Vec::new(),
                targets,
                unsupported: BTreeSet::new(),
            },
        );
    }
    acyclic(&graph)?;
    if reachable(root, &graph).len() != cases.len() {
        return Err(bad(format!(
            "root {root}: connect every selected case through a module or away goal"
        )));
    }
    let mut pages = 0;
    for (id, plan) in &mut plans {
        let case = cases.get(*id).ok_or_else(|| bad("missing case"))?;
        plan.partition(case, &goals).map_err(|mut e| {
            e.message = format!("{id}: {}", e.message);
            e
        })?;
        pages += plan.pages.len();
        if pages > super::super::CASE_VIEWS {
            return Err(Error::limit("GSN diagram: at most 128 views"));
        }
    }
    Ok(plans)
}

// A support claim point spans every leg of the same inference. No other
// decorator shares its identifier.
fn point<'a>(
    point: &'a Point,
    owner: &'a str,
    nodes: &BTreeMap<&str, &Element>,
    root: &str,
    points: &mut BTreeMap<&'a str, (&'a str, &'a str)>,
    graph: &mut Graph<'a>,
) -> Result<()> {
    let target = point.confidence.as_str();
    let identity = (owner, target);
    if super::super::id(&point.id).is_err()
        || target == root
        || !nodes
            .get(target)
            .is_some_and(|n| matches!(n.kind.as_str(), "goal" | "away_goal"))
        || points
            .insert(&point.id, identity)
            .is_some_and(|other| other != identity)
    {
        return Err(bad(format!(
            "{owner}: use a distinct claim point naming a confidence goal"
        )));
    }
    graph.entry(owner).or_default().push(target);
    Ok(())
}

fn check_defeats(case: &Case, defeats: &BTreeSet<&str>) -> Result<()> {
    for id in case
        .nodes
        .iter()
        .filter(|n| n.defeated)
        .map(|n| &n.id)
        .chain(case.links.iter().filter(|l| l.defeated).map(|l| &l.id))
    {
        if !defeats.contains(id.as_str()) {
            return Err(bad(format!("{id}: defeat needs a challenge in force")));
        }
    }
    Ok(())
}

impl<'a> Plan<'a> {
    fn partition(&mut self, case: &'a Case, goals: &BTreeSet<(&str, &str)>) -> Result<()> {
        let root = case.header.root_goal.as_str();
        let mut ids = BTreeSet::new();
        for n in &case.nodes {
            if super::super::id(&n.id).is_err() || !ids.insert(n.id.as_str()) {
                return Err(bad(format!("{}: invalid or repeated node", n.id)));
            }
            self.nodes.insert(&n.id, n);
        }
        if self.nodes.get(root).is_none_or(|n| n.kind != "goal") {
            return Err(bad("root_goal must name a local goal"));
        }
        let mut attached = BTreeMap::<&str, Vec<&Link>>::new();
        let mut outgoing = BTreeMap::<&str, Vec<&Link>>::new();
        let mut support = Graph::new();
        let mut graph = Graph::new();
        let mut points = BTreeMap::new();
        let mut defeats = BTreeSet::new();
        let mut pairs = BTreeSet::new();
        let mut challenged = BTreeSet::new();
        for l in &case.links {
            if super::super::id(&l.id).is_err()
                || !ids.insert(&l.id)
                || !pairs.insert((&l.from, &l.to))
            {
                return Err(bad(format!(
                    "{}: invalid or repeated link ID or endpoints",
                    l.id
                )));
            }
            let from = self
                .nodes
                .get(l.from.as_str())
                .ok_or_else(|| bad(format!("{}: missing source {}", l.id, l.from)))?;
            if l.kind == "challenges" {
                if !l.defeated && !from.defeated {
                    defeats.insert(l.to.as_str());
                }
                attached.entry(&l.to).or_default().push(l);
                challenged.insert(l.from.as_str());
                graph.entry(&l.to).or_default().push(&l.id);
                graph.entry(&l.id).or_default().push(&l.from);
            } else {
                let to = self
                    .nodes
                    .get(l.to.as_str())
                    .ok_or_else(|| bad(format!("{}: missing target {}", l.id, l.to)))?;
                graph.entry(&l.from).or_default().push(&l.id);
                graph.entry(&l.id).or_default().push(&l.to);
                outgoing.entry(&l.from).or_default().push(l);
                if l.kind == "supported_by" {
                    if l.to == root
                        || to.evidence.as_ref().is_some_and(|e| {
                            matches!(from.claim_kind.as_deref(), Some("formal" | "observed"))
                                && Some(&e.kind) != from.claim_kind.as_ref()
                        })
                    {
                        return Err(bad(format!(
                            "{}: invalid root or incompatible evidence kind",
                            l.id
                        )));
                    }
                    support.entry(&l.from).or_default().push(&l.to);
                }
            }
            if let Some(p) = &l.claim_point {
                let owner = if l.kind == "supported_by" {
                    &l.from
                } else {
                    &l.id
                };
                point(p, owner, &self.nodes, root, &mut points, &mut graph)?;
            }
        }
        for n in &case.nodes {
            if let Some(p) = &n.claim_point {
                point(p, &n.id, &self.nodes, root, &mut points, &mut graph)?;
            }
            if matches!(n.kind.as_str(), "goal" | "strategy")
                && !support.contains_key(n.id.as_str())
            {
                if !n.undeveloped && !challenged.contains(n.id.as_str()) {
                    return Err(bad(format!(
                        "{}: provide support or mark undeveloped",
                        n.id
                    )));
                }
                self.unsupported.insert(&n.id);
            }
        }
        check_defeats(case, &defeats)?;
        acyclic(&support)?;
        if reachable(root, &graph) != ids {
            return Err(bad(
                "connect every node, link, challenge and confidence argument to the root",
            ));
        }
        let confidence = points.values().map(|&(_, id)| id).collect();
        self.pages(case, goals, &confidence, &outgoing, attached)
    }

    fn pages(
        &mut self,
        case: &'a Case,
        goals: &BTreeSet<(&str, &str)>,
        confidence: &BTreeSet<&str>,
        outgoing: &BTreeMap<&str, Vec<&'a Link>>,
        mut attached: BTreeMap<&str, Vec<&'a Link>>,
    ) -> Result<()> {
        let root = case.header.root_goal.as_str();
        let anchors: BTreeSet<_> = case
            .nodes
            .iter()
            .filter(|n| {
                let id = n.id.as_str();
                id == root
                    || outgoing.contains_key(id)
                    || goals.contains(&(case.header.id.as_str(), id))
                    || confidence.contains(id)
                    || (matches!(n.kind.as_str(), "goal" | "solution")
                        && n.claim_point.is_none()
                        && attached
                            .get(id)
                            .is_some_and(|ls| ls.len() >= MAX_RANK_WIDTH))
            })
            .map(|n| n.id.as_str())
            .collect();
        for anchor in std::iter::once(root).chain(
            case.nodes
                .iter()
                .map(|n| n.id.as_str())
                .filter(|&id| id != root && anchors.contains(id)),
        ) {
            let links = outgoing.get(anchor).map_or(&[][..], Vec::as_slice);
            self.check_span(links, &attached)?;
            let mut page = Page::new(anchor);
            // Develop objections to a branch on its own page, not beside
            // siblings in the parent fan. Individual anchor objections can
            // continue separately; an objection to an edge cannot leave it.
            let objections = attached.remove(anchor).unwrap_or_default();
            let mut group = Vec::new();
            for &link in links.iter().chain(&objections) {
                group.clear();
                group.push(link);
                let mut i = 0;
                while let Some(&next) = group.get(i) {
                    let node = companion(next);
                    if !anchors.contains(node) {
                        group.extend(attached.remove(node).into_iter().flatten());
                    }
                    group.extend(attached.remove(next.id.as_str()).into_iter().flatten());
                    i += 1;
                }
                if !page.fits(&group) {
                    self.pages.push(page);
                    page = Page::new(anchor);
                    if !page.fits(&group) {
                        return Err(Error::limit(format!(
                            "{}: split the challenge group to fit one GSN view ({MAX_RANK_WIDTH} elements per level)",
                            link.id
                        )));
                    }
                }
                page.extend(&group);
            }
            self.pages.push(page);
        }
        let placed: BTreeSet<_> = self.pages.iter().flat_map(|p| &p.nodes).collect();
        if !attached.is_empty() || placed.len() != case.nodes.len() {
            return Err(bad("a challenge or node has no view"));
        }
        Ok(())
    }

    fn check_span(&self, links: &[&Link], attached: &BTreeMap<&str, Vec<&Link>>) -> Result<()> {
        let support = links.iter().filter(|l| l.kind == "supported_by");
        if let Some(p) = support.clone().find_map(|l| l.claim_point.as_ref())
            && support.clone().any(|l| l.claim_point.as_ref() != Some(p))
        {
            return Err(bad(format!(
                "{}: mark the whole inference with its claim point",
                p.id
            )));
        }
        let goals = support.filter(|l| {
            self.nodes
                .get(l.to.as_str())
                .is_some_and(|n| matches!(n.kind.as_str(), "goal" | "away_goal" | "module"))
        });
        if goals.clone().count() > 1
            && goals
                .into_iter()
                .any(|l| attached.contains_key(l.id.as_str()))
        {
            return Err(bad(
                "challenge the strategy rather than one leg of its inference",
            ));
        }
        Ok(())
    }
}
