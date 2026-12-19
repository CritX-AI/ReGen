// SPDX-License-Identifier: Apache-2.0
//! The members of `regen.element-trace/1`, the listing a trace states and the
//! deterministic reduction that keeps a large trace inside its budget: totals
//! stay exact, and what is not listed is counted by groups, bundles and ends.
use super::record::Evidence;
use regen_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const DEFAULT_MAX_ELEMENTS: usize = 2048;
pub const DEFAULT_PER_STRATUM: u64 = 8;
/// The hard limits of the contract.
pub const MAX_LISTED_ELEMENTS: usize = 4096;
pub(super) const MAX_GROUPS: usize = 1024;
const MAX_LINKS: usize = 8192;
pub(super) const MAX_BUNDLES: usize = 2048;
const MAX_ENDS: usize = 4096;
const MAX_STARTS: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub start: u64,
    pub end: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerArtifact {
    pub id: String,
    pub media_type: String,
    pub profile: Option<String>,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Totals {
    pub elements: u64,
    pub listed: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub label: String,
    pub parent: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default)]
    pub element: Option<u64>,
    pub elements: u64,
    pub listed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub address: String,
    pub role: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub group: Option<u64>,
    #[serde(default)]
    pub span: Option<Span>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub id: String,
    pub label: String,
    pub role: String,
    pub rank: u64,
    #[serde(default)]
    pub lane: u64,
    pub artifact: LayerArtifact,
    pub universe: String,
    pub unit: String,
    pub totals: Totals,
    pub groups: Vec<Group>,
    pub elements: Vec<Element>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub layer: String,
    pub element: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub label: String,
    pub effect: String,
    pub basis: String,
    #[serde(default)]
    pub source_kind: Option<String>,
    #[serde(default)]
    pub target_kind: Option<String>,
    #[serde(default)]
    pub when: String,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub general: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<Site>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub count: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<u64>,
    pub from: u64,
    pub to: u64,
    pub rule: u64,
    #[serde(default)]
    pub same: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<u64>,
    pub from_group: u64,
    pub to_group: u64,
    pub rule: u64,
    pub count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Units {
    pub universe: String,
    pub label: String,
}
/// Where a path stops (an end) or begins (a start): about exactly one of an element, a group or units.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terminal {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<Units>,
    pub state: String,
    #[serde(default)]
    pub rule: Option<u64>,
    pub count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub universe: String,
    pub measured: u64,
    pub outside: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepTotals {
    pub links: u64,
    pub carried: u64,
    pub ended: u64,
    pub started: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub label: String,
    pub disposition: String,
    pub sources: Vec<String>,
    pub target: Option<String>,
    pub adapter: String,
    pub scope: Scope,
    pub rules: Vec<Rule>,
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundles: Option<Vec<Bundle>>,
    pub ends: Vec<Terminal>,
    pub starts: Vec<Terminal>,
    pub totals: StepTotals,
    pub evidence: Vec<Evidence>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_stratum: Option<u64>,
    pub elements_listed: u64,
    pub elements_total: u64,
    pub links_listed: u64,
    pub links_total: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trace {
    pub format: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub metrics_sha256: Option<String>,
    pub layers: Vec<Layer>,
    pub steps: Vec<Step>,
    pub listing: Listing,
}
impl Layer {
    /// Keep the artifact binding and totals, not the unrequested element listing.
    fn unlisted(&self) -> Self {
        Self {
            id: self.id.clone(),
            label: self.label.clone(),
            role: self.role.clone(),
            rank: self.rank,
            lane: self.lane,
            artifact: self.artifact.clone(),
            universe: self.universe.clone(),
            unit: self.unit.clone(),
            totals: Totals {
                elements: self.totals.elements,
                listed: 0,
            },
            groups: Vec::new(),
            elements: Vec::new(),
        }
    }
}
impl Trace {
    /// Layers and steps as produced, with the listing they amount to. Layers are
    /// referenced by id, so a layer two steps share is supplied once.
    pub fn assemble(
        title: &str,
        summary: &str,
        metrics_sha256: Option<String>,
        layers: Vec<Layer>,
        steps: Vec<Step>,
    ) -> Result<Self> {
        for (budget, count) in [("layers", layers.len()), ("steps", steps.len())] {
            if count == 0 {
                return Err(Error::invalid(
                    "trace_listing",
                    "a trace needs both layers and steps",
                ));
            }
            if count > 16 {
                return Err(crate::source::exceeded(
                    budget,
                    "an element trace holds 1 to 16 layers and 1 to 16 steps",
                    count as u64,
                    16,
                    regen_core::Quantity::Records,
                ));
            }
        }
        let (listed, total) = layers.iter().fold((0, 0), |sum, layer| {
            (
                sum.0 + layer.elements.len() as u64,
                sum.1 + layer.totals.elements,
            )
        });
        let (links_listed, links_total) = steps.iter().fold((0, 0), |sum, step| {
            (sum.0 + step.links.len() as u64, sum.1 + step.totals.links)
        });
        let complete = listed == total && links_listed == links_total;
        Ok(Self {
            format: super::TRACE_FORMAT.to_owned(),
            title: super::clip(title, 80),
            summary: super::clip(summary, 280),
            metrics_sha256,
            layers,
            steps,
            listing: Listing {
                mode: if complete { "complete" } else { "grouped" }.to_owned(),
                method: Some(
                    if complete {
                        "all"
                    } else {
                        "groups_for_unaddressed_runs"
                    }
                    .to_owned(),
                ),
                per_stratum: None,
                elements_listed: listed,
                elements_total: total,
                links_listed,
                links_total,
            },
        })
    }
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        super::to_bytes(self)
    }
    fn layer(&self, id: &str) -> Option<usize> {
        self.layers.iter().position(|layer| layer.id == id)
    }
    /// How many scalar values of the layer `first` reach the layer `last` by
    /// walking links step by step, and how many scalar values `first` holds.
    /// Counted on a complete listing only: a sampled trace cannot follow every element.
    pub fn survival(&self, first: &str, last: &str) -> Option<(u64, u64)> {
        let origin = &self.layers[self.layer(first)?];
        if origin.totals.elements != origin.elements.len() as u64 {
            return None;
        }
        let (mut reached, mut scalars) = (0, 0);
        for (element, entry) in origin.elements.iter().enumerate() {
            if !matches!(
                entry.class.as_deref(),
                Some("string" | "number" | "boolean" | "null" | "datetime")
            ) {
                continue;
            }
            scalars += 1;
            let (mut layer, mut at) = (first, element as u64);
            for step in &self.steps {
                if step.sources.first().map(String::as_str) != Some(layer) {
                    continue;
                }
                let Some(next) = step
                    .links
                    .iter()
                    .find(|link| link.source.unwrap_or(0) == 0 && link.from == at)
                else {
                    break;
                };
                let Some(target) = step.target.as_deref() else {
                    break;
                };
                (layer, at) = (target, next.to);
            }
            reached += u64::from(layer == last);
        }
        Some((reached, scalars))
    }
}

/// Bring a trace inside a listing budget of `maximum` elements a layer. A trace
/// that already fits is returned unchanged. Otherwise, of each group and each
/// rule or end state, the first `per_stratum` links and ended elements in
/// document order stay listed, with the containers that hold them; every other
/// link is counted in a bundle between its groups and every other ended element
/// in an end on its group. Where that still exceeds the budget, deeper groups
/// are folded into their ancestors, one level at a time. Nothing is random.
pub fn reduce(trace: &Trace, maximum: usize, per_stratum: u64) -> Result<Trace> {
    let maximum = maximum.min(MAX_LISTED_ELEMENTS);
    if per_stratum == 0 || per_stratum > 4096 {
        return Err(Error::invalid(
            "trace_listing",
            "per_stratum must be between 1 and 4096",
        ));
    }
    let excess = |trace: &Trace| {
        trace
            .layers
            .iter()
            .flat_map(|layer| {
                [
                    ("max_elements", layer.elements.len(), maximum),
                    ("groups", layer.groups.len(), MAX_GROUPS),
                ]
            })
            .chain(trace.steps.iter().flat_map(|step| {
                [
                    ("links", step.links.len(), MAX_LINKS),
                    (
                        "bundles",
                        step.bundles.as_ref().map_or(0, Vec::len),
                        MAX_BUNDLES,
                    ),
                    ("ends", step.ends.len(), MAX_ENDS),
                    ("starts", step.starts.len(), MAX_STARTS),
                ]
            }))
            .find(|(_, count, limit)| count > limit)
    };
    let Some(mut charge) = excess(trace) else {
        return Ok(trace.clone());
    };
    let depths: Vec<Vec<usize>> = trace
        .layers
        .iter()
        .map(|layer| {
            (0..layer.groups.len())
                .map(|group| {
                    let (mut at, mut depth) = (group, 0);
                    while let Some(parent) = layer.groups[at].parent {
                        at = parent as usize;
                        depth += 1;
                    }
                    depth
                })
                .collect()
        })
        .collect();
    let deepest = depths.iter().flatten().copied().max().unwrap_or(0);
    for depth in (0..=deepest).rev() {
        // Every group through this depth is retained, independently of link sampling.
        if depths.iter().any(|layer| {
            layer
                .iter()
                .filter(|d| **d <= depth)
                .take(MAX_GROUPS + 1)
                .count()
                > MAX_GROUPS
        }) {
            continue;
        }
        let reduced = attempt(trace, &depths, depth, per_stratum)?;
        let Some(refused) = excess(&reduced) else {
            return Ok(reduced);
        };
        charge = refused;
    }
    Err(crate::source::exceeded(
        charge.0,
        "the listing budget is too small for this trace",
        charge.1 as u64,
        charge.2 as u64,
        regen_core::Quantity::Records,
    ))
}
fn attempt(trace: &Trace, depths: &[Vec<usize>], depth: usize, per_stratum: u64) -> Result<Trace> {
    let missing = || {
        Error::invalid(
            "trace_reference",
            "a trace step names a layer or element that is not there",
        )
    };
    let position = |id: &str| trace.layer(id).ok_or_else(missing);
    // Each group's ancestor at the listed depth.
    let fold: Vec<Vec<usize>> = trace
        .layers
        .iter()
        .enumerate()
        .map(|(layer, entry)| {
            (0..entry.groups.len())
                .map(|group| {
                    let mut at = group;
                    while depths[layer][at] > depth {
                        at = entry.groups[at]
                            .parent
                            .expect("a deeper group has a parent")
                            as usize;
                    }
                    at
                })
                .collect()
        })
        .collect();
    let group_of = |layer: usize, element: u64| {
        trace.layers[layer]
            .elements
            .get(element as usize)
            .map(|entry| entry.group.map(|group| group as usize))
            .ok_or_else(missing)
    };
    let mut keep: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); trace.layers.len()];
    let mut places = Vec::new();
    for step in &trace.steps {
        let sources = step
            .sources
            .iter()
            .map(|id| position(id))
            .collect::<Result<Vec<_>>>()?;
        let target = step.target.as_deref().map(position).transpose()?;
        let source = |index: Option<u64>| {
            sources
                .get(index.unwrap_or(0) as usize)
                .copied()
                .ok_or_else(missing)
        };
        let mut seen: BTreeMap<(u8, u64, Option<usize>, u64, &str), u64> = BTreeMap::new();
        for link in &step.links {
            let (from, to) = (source(link.source)?, target.ok_or_else(missing)?);
            let (group, other) = (group_of(from, link.from)?, group_of(to, link.to)?);
            let taken = seen
                .entry((
                    0,
                    link.source.unwrap_or(0),
                    group.map(|group| fold[from][group]),
                    link.rule,
                    "",
                ))
                .or_insert(0);
            if group.is_none() || other.is_none() || *taken < per_stratum {
                *taken += 1;
                keep[from].insert(link.from as usize);
                keep[to].insert(link.to as usize);
            }
        }
        for (side, terminals) in [(1, &step.ends), (2, &step.starts)] {
            for terminal in terminals {
                let Some(element) = terminal.element else {
                    continue;
                };
                let layer = if side == 1 {
                    source(terminal.source)?
                } else {
                    target.ok_or_else(missing)?
                };
                let group = group_of(layer, element)?;
                let taken = seen
                    .entry((
                        side,
                        terminal.source.unwrap_or(0),
                        group.map(|group| fold[layer][group]),
                        0,
                        terminal.state.as_str(),
                    ))
                    .or_insert(0);
                if group.is_none() || *taken < per_stratum {
                    *taken += 1;
                    keep[layer].insert(element as usize);
                }
            }
        }
        for rule in &step.rules {
            if let Some(site) = &rule.site {
                keep[position(&site.layer)?].insert(site.element as usize);
            }
        }
        places.push((sources, target));
    }
    // A listed element keeps the containers that hold it.
    for (layer, entry) in trace.layers.iter().enumerate() {
        for element in keep[layer].clone() {
            let mut group = entry.elements[element].group;
            while let Some(at) = group {
                if let Some(container) = entry.groups[at as usize].element {
                    keep[layer].insert(container as usize);
                }
                group = entry.groups[at as usize].parent;
            }
        }
    }
    // Only the selected rows are copied below. Cloning the full trace first
    // would transiently double the largest allocation of a sampled run.
    let mut reduced = Trace {
        format: trace.format.clone(),
        title: trace.title.clone(),
        summary: trace.summary.clone(),
        metrics_sha256: trace.metrics_sha256.clone(),
        listing: trace.listing.clone(),
        layers: trace.layers.iter().map(Layer::unlisted).collect(),
        steps: trace
            .steps
            .iter()
            .map(|step| Step {
                id: step.id.clone(),
                label: step.label.clone(),
                disposition: step.disposition.clone(),
                sources: step.sources.clone(),
                target: step.target.clone(),
                adapter: step.adapter.clone(),
                scope: step.scope.clone(),
                rules: step.rules.clone(),
                links: Vec::new(),
                bundles: None,
                ends: Vec::new(),
                starts: Vec::new(),
                totals: step.totals,
                evidence: step.evidence.clone(),
            })
            .collect(),
    };
    let (mut elements, mut groups) = (Vec::new(), Vec::new());
    for (layer, entry) in trace.layers.iter().enumerate() {
        let element_map: BTreeMap<usize, u64> = keep[layer]
            .iter()
            .enumerate()
            .map(|(new, old)| (*old, new as u64))
            .collect();
        let group_map: BTreeMap<usize, u64> = (0..entry.groups.len())
            .filter(|group| depths[layer][*group] <= depth)
            .enumerate()
            .map(|(new, old)| (old, new as u64))
            .collect();
        let mut listed = vec![0u64; entry.groups.len()];
        for element in &keep[layer] {
            let mut group = entry.elements[*element].group;
            while let Some(at) = group {
                listed[at as usize] += 1;
                group = entry.groups[at as usize].parent;
            }
        }
        let out = &mut reduced.layers[layer];
        out.groups = group_map
            .keys()
            .map(|old| {
                let mut group = entry.groups[*old].clone();
                group.parent = group.parent.map(|parent| group_map[&(parent as usize)]);
                group.element = group
                    .element
                    .and_then(|element| element_map.get(&(element as usize)).copied());
                group.listed = listed[*old];
                group
            })
            .collect();
        out.elements = keep[layer]
            .iter()
            .map(|old| {
                let mut element = entry.elements[*old].clone();
                element.group = element
                    .group
                    .map(|group| group_map[&fold[layer][group as usize]]);
                element
            })
            .collect();
        out.totals.listed = out.elements.len() as u64;
        elements.push(element_map);
        groups.push(group_map);
    }
    let folded = |layer: usize, group: usize| groups[layer][&fold[layer][group]];
    for ((step, old), (sources, target)) in reduced.steps.iter_mut().zip(&trace.steps).zip(&places)
    {
        let source = |index: Option<u64>| sources[index.unwrap_or(0) as usize];
        let mut bundles: Vec<Bundle> = old
            .bundles
            .iter()
            .flatten()
            .map(|bundle| {
                let mut bundle = bundle.clone();
                (bundle.from_group, bundle.to_group) = (
                    folded(source(bundle.source), bundle.from_group as usize),
                    folded(
                        target.expect("a bundle has a target"),
                        bundle.to_group as usize,
                    ),
                );
                bundle
            })
            .collect();
        let (mut links, mut index) = (Vec::new(), BTreeMap::new());
        for link in &old.links {
            let (from, to) = (source(link.source), target.expect("a link has a target"));
            if let (Some(a), Some(b)) = (
                elements[from].get(&(link.from as usize)),
                elements[to].get(&(link.to as usize)),
            ) {
                links.push(Link {
                    from: *a,
                    to: *b,
                    ..link.clone()
                });
                continue;
            }
            // Only links between grouped elements can be unlisted: the others are always kept.
            let (a, b) = (
                group_of(from, link.from)?.ok_or_else(missing)?,
                group_of(to, link.to)?.ok_or_else(missing)?,
            );
            let key = (
                link.source.unwrap_or(0),
                folded(from, a),
                folded(to, b),
                link.rule,
            );
            let at = *index.entry(key).or_insert_with(|| {
                bundles.push(Bundle {
                    source: (key.0 != 0).then_some(key.0),
                    from_group: key.1,
                    to_group: key.2,
                    rule: key.3,
                    count: 0,
                    bytes: None,
                });
                bundles.len() - 1
            });
            bundles[at].count += 1;
        }
        step.links = links;
        step.bundles = (!bundles.is_empty() || old.bundles.is_some()).then_some(bundles);
        for side in [1, 2] {
            let (mut result, mut index): (Vec<Terminal>, BTreeMap<_, usize>) =
                (Vec::new(), BTreeMap::new());
            for terminal in if side == 1 { &old.ends } else { &old.starts } {
                let layer = if side == 1 {
                    Some(source(terminal.source))
                } else {
                    *target
                };
                let Some(element) = terminal.element else {
                    let mut terminal = terminal.clone();
                    if let (Some(group), Some(layer)) = (terminal.group, layer) {
                        terminal.group = Some(folded(layer, group as usize));
                    }
                    result.push(terminal);
                    continue;
                };
                let layer = layer.ok_or_else(missing)?;
                if let Some(kept) = elements[layer].get(&(element as usize)) {
                    result.push(Terminal {
                        element: Some(*kept),
                        ..terminal.clone()
                    });
                    continue;
                }
                let group = folded(layer, group_of(layer, element)?.ok_or_else(missing)?);
                let key = (
                    terminal.source.unwrap_or(0),
                    group,
                    terminal.state.clone(),
                    terminal.rule,
                    terminal.reason.clone(),
                    terminal.policy.clone(),
                    terminal.code.clone(),
                );
                let at = *index.entry(key).or_insert_with(|| {
                    result.push(Terminal {
                        element: None,
                        group: Some(group),
                        count: 0,
                        bytes: terminal.bytes.map(|_| 0),
                        ..terminal.clone()
                    });
                    result.len() - 1
                });
                result[at].count += terminal.count;
                if let (Some(sum), Some(bytes)) = (result[at].bytes.as_mut(), terminal.bytes) {
                    *sum += bytes;
                }
            }
            if side == 1 {
                step.ends = result;
            } else {
                step.starts = result;
            }
        }
        for rule in &mut step.rules {
            if let Some(site) = &mut rule.site {
                site.element = elements[trace.layer(&site.layer).ok_or_else(missing)?]
                    [&(site.element as usize)];
            }
        }
    }
    reduced.listing = Listing {
        mode: "sampled".to_owned(),
        method: Some("first_per_group_and_rule".to_owned()),
        per_stratum: Some(per_stratum),
        elements_listed: reduced
            .layers
            .iter()
            .map(|layer| layer.elements.len() as u64)
            .sum(),
        elements_total: trace.listing.elements_total,
        links_listed: reduced
            .steps
            .iter()
            .map(|step| step.links.len() as u64)
            .sum(),
        links_total: trace.listing.links_total,
    };
    Ok(reduced)
}
