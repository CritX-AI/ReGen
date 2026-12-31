// SPDX-License-Identifier: Apache-2.0
//! Views of an outline: a tree of elements a caller extracted from one artifact
//! (the members of a document, the sections of a text, the hunks of a diff),
//! projected into single-view `regen.diagram/1` books that each stay within the
//! tree layout's budget. A branch heads its own view and draws its members
//! beneath it, at most [`PER_VIEW`] at a time; the rest continue in child views
//! reached from a "more" node, so a branch of any width is drawn whole without
//! truncation. The caller's order of members is kept, so a lens that orders or
//! selects elements decides what each view shows. A depth per branch decides how
//! far below it branches are expanded into views; a branch left collapsed is
//! drawn as one node and listed as such. The projection records, per view, which
//! outline nodes it draws: that is its coverage.
use super::{canvas::invalid, id};
use regen_core::Result;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Members drawn under their branch in one view; the tree layout allows five nodes a level.
pub const PER_VIEW: usize = 4;
/// Outline nodes a projection accepts.
pub const MAX_NODES: usize = 200_000;
const LABEL: usize = 40;
const TECHNICAL: usize = 60;
const DESCRIPTION: usize = 600;

/// One element of the outline. `children` index into the outline's nodes, in display order.
#[derive(Clone, Debug, Default)]
pub struct OutlineNode {
    pub label: String,
    pub technical: String,
    pub description: String,
    pub children: Vec<usize>,
}

/// An outline: its nodes and the index of its root.
#[derive(Clone, Debug)]
pub struct Outline<'a> {
    /// A diagram identifier the view identifiers start with.
    pub id: &'a str,
    pub title: &'a str,
    pub nodes: &'a [OutlineNode],
    pub root: usize,
}

/// How deep branches are expanded: a default and a depth per branch, counted below that branch.
#[derive(Clone, Debug, Default)]
pub struct Depth {
    /// Levels below the root that are expanded into views; `None` expands every branch.
    pub default: Option<u32>,
    /// A branch's own choice: levels below it that are expanded, overriding the default for its subtree.
    pub branches: BTreeMap<usize, u32>,
}

/// One projected view: a book of one `tree` view.
#[derive(Clone, Debug, Serialize)]
pub struct OutlineView {
    /// The view identifier, also the book's root.
    pub id: String,
    /// The outline node that heads the view.
    pub branch: usize,
    /// Which part of the branch's members the view draws, from 1.
    pub part: usize,
    pub parts: usize,
    /// The outline nodes the view draws, the branch first: the view's coverage.
    pub shown: Vec<usize>,
    /// Drawn members whose own view the reader opens from here, with that view's identifier.
    pub opens: Vec<(usize, String)>,
    /// The view the "more" node continues to.
    pub continues: Option<String>,
    /// The `regen.diagram/1` book.
    pub book: Value,
}

/// The projection of an outline.
#[derive(Clone, Debug, Serialize)]
pub struct Projected {
    pub views: Vec<OutlineView>,
    /// Branches drawn as a node but not expanded, at the depth chosen.
    pub collapsed: Vec<usize>,
    /// Every outline node some view draws.
    pub drawn: BTreeSet<usize>,
}

fn clip(text: &str, maximum: usize) -> String {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = text.trim();
    if text.chars().count() <= maximum {
        text.to_owned()
    } else {
        text.chars()
            .take(maximum - 1)
            .chain(std::iter::once('…'))
            .collect()
    }
}
fn view_id(outline: &Outline<'_>, branch: usize, part: usize) -> String {
    if part == 1 {
        format!("{}-v{branch}", outline.id)
    } else {
        format!("{}-v{branch}-{part}", outline.id)
    }
}

/// Project `outline` into views within the tree layout's budget, expanding branches to `depth`.
pub fn project(outline: &Outline<'_>, depth: &Depth) -> Result<Projected> {
    id(outline.id)?;
    let nodes = outline.nodes;
    if nodes.is_empty() || nodes.len() > MAX_NODES || outline.root >= nodes.len() {
        return Err(invalid(format!(
            "an outline holds 1..={MAX_NODES} nodes and names one of them as its root"
        )));
    }
    // Every node below the root exactly once: a tree.
    let mut parent = vec![None; nodes.len()];
    for (at, node) in nodes.iter().enumerate() {
        for &child in &node.children {
            if child >= nodes.len() || child == outline.root || parent[child].is_some() {
                return Err(invalid(
                    "an outline is a tree: every node but the root has exactly one parent",
                ));
            }
            parent[child] = Some(at);
        }
    }
    let (mut views, mut collapsed, mut drawn) = (Vec::new(), Vec::new(), BTreeSet::new());
    drawn.insert(outline.root);
    // Breadth first, so the root's view comes first and a branch's view precedes its members' views.
    let mut queue = std::collections::VecDeque::from([(outline.root, 0u32, depth.default)]);
    let mut reached = 0usize;
    while let Some((branch, level, limit)) = queue.pop_front() {
        reached += 1;
        if reached > nodes.len() {
            return Err(invalid("an outline is a tree: it contains a cycle"));
        }
        let members = &nodes[branch].children;
        if members.is_empty() {
            continue;
        }
        let expand = expanded(depth, branch, level, limit);
        let limit = own_limit(depth, branch, level, limit);
        if !expand {
            collapsed.push(branch);
            continue;
        }
        let parts = members.len().div_ceil(PER_VIEW);
        for (index, chunk) in members.chunks(PER_VIEW).enumerate() {
            let part = index + 1;
            let id = view_id(outline, branch, part);
            let continues = (part < parts).then(|| view_id(outline, branch, part + 1));
            let mut shown = vec![branch];
            shown.extend_from_slice(chunk);
            let opens: Vec<(usize, String)> = chunk
                .iter()
                .copied()
                .filter(|member| {
                    !nodes[*member].children.is_empty()
                        && expanded(depth, *member, level + 1, limit)
                })
                .map(|member| (member, view_id(outline, member, 1)))
                .collect();
            drawn.extend(chunk.iter().copied());
            views.push(OutlineView {
                book: book(
                    outline,
                    branch,
                    part,
                    parts,
                    chunk,
                    &opens,
                    continues.as_deref(),
                    &id,
                )?,
                id,
                branch,
                part,
                parts,
                shown,
                opens,
                continues,
            });
        }
        for &member in members {
            queue.push_back((member, level + 1, limit));
        }
    }
    Ok(Projected {
        views,
        collapsed,
        drawn,
    })
}

/// The depth limit in force at `branch`: its own choice, counted from its level, else the one it inherits.
fn own_limit(depth: &Depth, branch: usize, level: u32, inherited: Option<u32>) -> Option<u32> {
    depth
        .branches
        .get(&branch)
        .map_or(inherited, |below| Some(level.saturating_add(*below)))
}
/// Whether the branch at `level` is expanded into views under the limit it inherits.
fn expanded(depth: &Depth, branch: usize, level: u32, inherited: Option<u32>) -> bool {
    own_limit(depth, branch, level, inherited).is_none_or(|limit| level < limit)
}

fn node(outline: &Outline<'_>, at: usize, focal: bool, opens: Option<&str>) -> Value {
    let source = &outline.nodes[at];
    let label = clip(&source.label, LABEL);
    let mut technical = clip(&source.technical, TECHNICAL);
    if opens.is_some() && !focal {
        let count = source.children.len();
        technical = clip(
            &format!(
                "{}{}{count} member{}",
                technical,
                if technical.is_empty() { "" } else { ", " },
                if count == 1 { "" } else { "s" }
            ),
            TECHNICAL,
        );
    }
    json!({"id": format!("n{at}"), "label": if label.is_empty() { "(empty)".to_owned() } else { label }, "technical": technical,
        "description": clip(&source.description, DESCRIPTION), "focal": focal})
}

#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: independent source, target and execution controls on the existing conversion interface"
)] // one call site; the parameters are the part being emitted
fn book(
    outline: &Outline<'_>,
    branch: usize,
    part: usize,
    parts: usize,
    chunk: &[usize],
    opens: &[(usize, String)],
    continues: Option<&str>,
    id: &str,
) -> Result<Value> {
    let source = &outline.nodes[branch];
    let mut nodes = vec![node(outline, branch, true, None)];
    let mut edges = Vec::new();
    for &member in chunk {
        let view = opens
            .iter()
            .find(|(at, _)| *at == member)
            .map(|(_, view)| view.as_str());
        nodes.push(node(outline, member, false, view));
        edges.push(json!({"id": format!("e{member}"), "from": format!("n{branch}"), "to": format!("n{member}")}));
    }
    if continues.is_some() {
        let rest = source.children.len() - (part - 1) * PER_VIEW - chunk.len();
        nodes.push(json!({"id": "more", "label": format!("{rest} more"), "technical": format!("part {} of {parts}", part + 1)}));
        edges.push(
            json!({"id": "e-more", "from": format!("n{branch}"), "to": "more", "optional": false}),
        );
    }
    let title = clip(
        &if parts > 1 {
            format!("{} ({part}/{parts})", source.label)
        } else {
            source.label.clone()
        },
        60,
    );
    let title = if title.is_empty() {
        "(empty)".to_owned()
    } else {
        title
    };
    let description = clip(
        &format!(
            "{}, {} of {} members",
            outline.title,
            chunk.len(),
            source.children.len()
        ),
        600,
    );
    Ok(json!({
        "format": "regen.diagram/1", "id": id, "title": if outline.title.trim().is_empty() { "Outline".to_owned() } else { clip(outline.title, 120) }, "description": description, "root": id,
        "views": [{"id": id, "title": title, "description": description, "size": "fit",
            "layout": {"kind": "tree", "root": format!("n{branch}"), "direction": "down"}, "nodes": nodes, "edges": edges}]
    }))
}
