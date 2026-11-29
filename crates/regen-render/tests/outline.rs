// SPDX-License-Identifier: Apache-2.0
//! Outline views: every element drawn within the tree layout's budget, the
//! caller's order kept, wide branches split into continuation views and the
//! depth chosen per branch deciding what is expanded.
#![cfg(feature = "diagram")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::diagram::outline::{Depth, Outline, OutlineNode, PER_VIEW, Projected, project};
use std::collections::BTreeSet;

fn leaf(label: &str) -> OutlineNode {
    OutlineNode {
        label: label.to_owned(),
        technical: "string".to_owned(),
        description: format!("{label} in full"),
        children: Vec::new(),
    }
}
fn branch(label: &str, children: Vec<usize>) -> OutlineNode {
    OutlineNode {
        label: label.to_owned(),
        technical: "map".to_owned(),
        description: String::new(),
        children,
    }
}

/// Root with `wide` members; member 1 is a branch of three leaves, member 2 a branch with one sub-branch of two leaves.
fn sample(wide: usize) -> Vec<OutlineNode> {
    let mut nodes = vec![branch("root", Vec::new())];
    for at in 0..wide {
        nodes.push(leaf(&format!("member {at}")));
    }
    nodes[0].children = (1..=wide).collect();
    let first = nodes.len();
    for at in 0..3 {
        nodes.push(leaf(&format!("leaf {at}")));
    }
    nodes[1].children = (first..first + 3).collect();
    let deep = nodes.len();
    nodes.push(branch("inner", vec![deep + 1, deep + 2]));
    nodes.push(leaf("deep a"));
    nodes.push(leaf("deep b"));
    nodes[2].children = vec![deep];
    nodes
}
fn render_all(projected: &Projected) {
    for view in &projected.views {
        let bytes = serde_json::to_vec(&view.book).unwrap();
        regen_render::diagram::render_fragment(
            &bytes,
            &view.id,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap_or_else(|error| panic!("{} does not render: {error}", view.id));
        let nodes = view.book["views"][0]["nodes"].as_array().unwrap().len();
        assert!(
            nodes <= 1 + PER_VIEW + 1
                && view.book["views"][0]["edges"].as_array().unwrap().len() < nodes
        );
    }
}

#[test]
fn a_wide_branch_splits_into_continuation_views_and_draws_every_element() {
    let nodes = sample(13);
    let outline = Outline {
        id: "doc",
        title: "A wide document",
        nodes: &nodes,
        root: 0,
    };
    let projected = project(&outline, &Depth::default()).unwrap();
    render_all(&projected);
    let root_views: Vec<_> = projected
        .views
        .iter()
        .filter(|view| view.branch == 0)
        .collect();
    assert_eq!(
        root_views
            .iter()
            .map(|view| view.shown.len() - 1)
            .collect::<Vec<_>>(),
        vec![4, 4, 4, 1]
    );
    assert_eq!(root_views[0].continues.as_deref(), Some("doc-v0-2"));
    assert_eq!(root_views[3].continues, None);
    assert_eq!(
        projected.drawn,
        (0..nodes.len()).collect::<BTreeSet<_>>(),
        "every element is drawn"
    );
    assert!(projected.collapsed.is_empty());
    // Every element but the root heads or is drawn as a member in exactly one view.
    let mut members: Vec<usize> = projected
        .views
        .iter()
        .flat_map(|view| view.shown[1..].iter().copied())
        .collect();
    members.sort_unstable();
    assert_eq!(members, (1..nodes.len()).collect::<Vec<_>>());
    assert_eq!(
        root_views[0].opens,
        vec![(1, "doc-v1".to_owned()), (2, "doc-v2".to_owned())]
    );
}

#[test]
fn the_callers_order_is_the_order_each_view_draws() {
    let mut nodes = sample(5);
    let forward = project(
        &Outline {
            id: "doc",
            title: "Doc",
            nodes: &nodes,
            root: 0,
        },
        &Depth::default(),
    )
    .unwrap();
    nodes[0].children.reverse();
    nodes[0].children.truncate(3);
    let lensed = project(
        &Outline {
            id: "doc",
            title: "Doc",
            nodes: &nodes,
            root: 0,
        },
        &Depth::default(),
    )
    .unwrap();
    assert_eq!(forward.views[0].shown, vec![0, 1, 2, 3, 4]);
    assert_eq!(lensed.views[0].shown, vec![0, 5, 4, 3]);
    let order = |projected: &Projected| {
        projected.views[0].book["views"][0]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["label"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_ne!(order(&forward), order(&lensed));
    render_all(&lensed);
}

#[test]
fn depth_collapses_branches_and_a_branch_choice_overrides_it() {
    let nodes = sample(3);
    let outline = Outline {
        id: "doc",
        title: "Doc",
        nodes: &nodes,
        root: 0,
    };
    let shallow = project(
        &outline,
        &Depth {
            default: Some(1),
            branches: Default::default(),
        },
    )
    .unwrap();
    assert_eq!(shallow.views.len(), 1);
    assert_eq!(shallow.collapsed, vec![1, 2]);
    assert!(shallow.views[0].opens.is_empty());
    // Expanding member 2 two levels below it opens its branch and the inner one; member 1 stays collapsed.
    let chosen = project(
        &outline,
        &Depth {
            default: Some(1),
            branches: [(2, 2)].into_iter().collect(),
        },
    )
    .unwrap();
    assert_eq!(
        chosen
            .views
            .iter()
            .map(|view| view.branch)
            .collect::<Vec<_>>(),
        vec![0, 2, 7]
    );
    assert_eq!(chosen.collapsed, vec![1]);
    assert_eq!(chosen.views[0].opens, vec![(2, "doc-v2".to_owned())]);
    let all = project(&outline, &Depth::default()).unwrap();
    assert!(all.views.len() > chosen.views.len() && chosen.views.len() > shallow.views.len());
    render_all(&chosen);
    let zero = project(
        &outline,
        &Depth {
            default: Some(0),
            branches: Default::default(),
        },
    )
    .unwrap();
    assert!(zero.views.is_empty() && zero.collapsed == vec![0]);
}

#[test]
fn a_large_outline_renders_within_budget_with_nothing_truncated() {
    // 1 + 40 branches of 0..12 leaves each, labels longer than a node holds.
    let mut nodes = vec![branch("root", Vec::new())];
    for at in 0..40 {
        let index = nodes.len();
        nodes.push(branch(
            &format!("section {at} with a long descriptive name that exceeds the label budget"),
            Vec::new(),
        ));
        nodes[0].children.push(index);
        for item in 0..(at % 13) {
            let child = nodes.len();
            nodes.push(leaf(&format!(
                "item {item} of section {at}: {}",
                "x".repeat(item * 20)
            )));
            nodes[index].children.push(child);
        }
    }
    let projected = project(
        &Outline {
            id: "large",
            title: "Large",
            nodes: &nodes,
            root: 0,
        },
        &Depth::default(),
    )
    .unwrap();
    render_all(&projected);
    assert_eq!(projected.drawn.len(), nodes.len());
    assert_eq!(
        projected
            .views
            .iter()
            .filter(|view| view.branch == 0)
            .count(),
        10
    );
}

#[test]
fn a_cycle_or_a_shared_member_is_refused() {
    let mut nodes = sample(2);
    nodes[1].children.push(2);
    assert!(
        project(
            &Outline {
                id: "doc",
                title: "Doc",
                nodes: &nodes,
                root: 0
            },
            &Depth::default()
        )
        .is_err()
    );
    let nodes = vec![branch("a", vec![1]), branch("b", vec![0])];
    assert!(
        project(
            &Outline {
                id: "doc",
                title: "Doc",
                nodes: &nodes,
                root: 0
            },
            &Depth::default()
        )
        .is_err()
    );
}
