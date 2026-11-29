// SPDX-License-Identifier: Apache-2.0
//! What one measured step carried, changed and lost, per nesting depth of its source.
//!
//! The rows split the step's own reading: the source layer's typed values and
//! the step's links, unreduced. A source value's depth is the number of
//! containers above it, the document excluded: the root value stands at depth
//! 0, its members (their names and their values) at depth 1. A linked container
//! is carried where its counterpart is a container of the same class and changed
//! where it is not; a linked name or scalar is carried where the host found its
//! value the same and changed where it did not (another value, or one it could
//! not compare); a value with no link is lost. The document node is the artifact
//! itself and is in no row. Like every measure, a development signal: it does
//! not judge whether what was lost mattered.
use super::Measured;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The typed values of one nesting depth and what the step did with them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepthRow {
    pub depth: u64,
    /// Typed values at this depth: `carried + changed + lost`.
    pub elements: u64,
    pub carried: u64,
    pub changed: u64,
    pub lost: u64,
}

/// The depth of every source element, `None` for the document node.
pub fn depths(measured: &Measured) -> Vec<Option<u64>> {
    let layer = &measured.source;
    let mut depth: Vec<Option<u64>> = vec![None; layer.elements.len()];
    // Elements come parents first: a container's group names it, and it precedes its members.
    for (at, element) in layer.elements.iter().enumerate() {
        if element.role == "document" {
            continue;
        }
        let parent = element
            .group
            .and_then(|group| layer.groups.get(group as usize))
            .and_then(|group| group.element)
            .map(|parent| parent as usize);
        depth[at] = Some(match parent {
            Some(parent) if parent < at => depth[parent].map_or(0, |above| above + 1),
            _ => 0,
        });
    }
    depth
}

/// Carried, changed and lost typed values of `measured`'s source, one row per nesting depth in ascending order.
pub fn by_depth(measured: &Measured) -> Vec<DepthRow> {
    let layer = &measured.source;
    // Per linked source element: whether some link keeps its value, and whether some link keeps its class.
    let mut linked: BTreeMap<u64, (bool, bool)> = BTreeMap::new();
    for link in &measured.step.links {
        let has = |flag: &str| link.same.iter().any(|found| found == flag);
        let entry = linked.entry(link.from).or_insert((false, false));
        *entry = (entry.0 || has("value"), entry.1 || has("class"));
    }
    let containers: BTreeSet<&str> = ["document", "map", "sequence"].into_iter().collect();
    let mut rows: BTreeMap<u64, DepthRow> = BTreeMap::new();
    for (at, depth) in depths(measured).into_iter().enumerate() {
        let Some(depth) = depth else { continue };
        let row = rows.entry(depth).or_insert(DepthRow {
            depth,
            ..DepthRow::default()
        });
        row.elements += 1;
        let class = layer.elements[at].class.as_deref().unwrap_or("other");
        match linked.get(&(at as u64)) {
            None => row.lost += 1,
            Some((_, class_kept)) if containers.contains(class) => {
                if *class_kept {
                    row.carried += 1
                } else {
                    row.changed += 1
                }
            }
            Some((true, _)) => row.carried += 1,
            Some((false, _)) => row.changed += 1,
        }
    }
    rows.into_values().collect()
}
