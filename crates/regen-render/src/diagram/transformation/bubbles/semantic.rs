// SPDX-License-Identifier: Apache-2.0
//! The two layouts use the same ownership, adjacency and note index. A view
//! draws links where their endpoints separate. File detail repeats local links
//! so a reader can inspect both the consumer and the original.
use super::super::{
    Direction, GeneratedDiagram, Layout, Node, NodeData, Relation, Role, TransformationDepth, View,
    artifact_book, artifact_view, clip_desc, clip_tech, invalid, make_edge,
    repository::{Graph, Link, Note, Source, Style, Vertex, field, rows},
    typed_node,
};
use super::{BubbleTypes, MAX_EDGES, MAX_NODES, MAX_VIEWS, SCHEMA, quantity};
use regen_core::{Cancellation, Error, Result, contracts::Limits, sha256};
use serde_json::Value;

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Write as _,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Subsystem,
    Package,
    Module,
    Leaf,
}

struct Unit<'a> {
    level: Level,
    key: &'a str,
    label: &'a str,
    members: Vec<&'a str>,
    children: Vec<Self>,
}

impl<'a> Unit<'a> {
    fn item(level: Level, key: &'a str, label: &'a str) -> Self {
        Self {
            level,
            key,
            label,
            members: vec![key],
            children: Vec::new(),
        }
    }
    fn parent(level: Level, key: &'a str, label: &'a str, children: Vec<Self>) -> Self {
        let members = children
            .iter()
            .flat_map(|child| child.members.iter().copied())
            .collect();
        Self {
            level,
            key,
            label,
            members,
            children,
        }
    }
    fn expandable(&self, graph: &Graph<'_>) -> bool {
        !self.children.is_empty()
            || self.level == Level::Module
                && graph.nodes.get(self.key).is_some_and(|n| {
                    !n.notes.is_empty()
                        || n.kind() == "module"
                            && (!rows(n.row, "symbols").is_empty()
                                || !n.incoming.is_empty()
                                || !n.outgoing.is_empty())
                })
    }
}

// One primary grouping per node. A direct membership takes priority over an
// inherited package membership. Sorted IDs break ties in both cases.
fn hierarchy<'a>(graph: &'a Graph<'a>) -> Vec<Unit<'a>> {
    let mut groups = BTreeMap::<_, BTreeMap<_, Vec<_>>>::new();
    let mut subsystems = BTreeSet::new();
    for (&id, node) in &graph.nodes {
        if node.kind() == "subsystem" {
            subsystems.insert(id);
            groups.entry(id).or_default();
            continue;
        }
        let package = if node.kind() == "package" {
            id
        } else {
            node.package
        };
        let group = node
            .groups
            .first()
            .or_else(|| graph.nodes.get(package)?.groups.first())
            .copied()
            .unwrap_or("");
        let directory = if package.is_empty() {
            node.source()
                .and_then(|s| field(s, "key").rsplit_once('/'))
                .map_or("", |(dir, _)| dir)
        } else {
            ""
        };
        groups
            .entry(group)
            .or_default()
            .entry((package, directory))
            .or_default()
            .push(Unit::item(Level::Module, id, node.label()));
    }
    let mut root = Vec::new();
    for (group, packages) in groups {
        let mut children = Vec::new();
        if let Some(node) = graph.nodes.get(group) {
            children.push(Unit::item(Level::Module, group, node.label()));
        }
        for ((key, dir), items) in packages {
            let label = graph.nodes.get(key).map_or(
                if dir.is_empty() { "Workspace" } else { dir },
                Vertex::label,
            );
            children.push(Unit::parent(Level::Package, key, label, items));
        }
        if subsystems.is_empty() {
            root.extend(children);
        } else {
            let title = graph.nodes.get(group).map_or("Unassigned", Vertex::label);
            root.push(Unit::parent(Level::Subsystem, group, title, children));
        }
    }
    root
}

fn describe(vertex: &Vertex<'_>) -> String {
    let mut detail = format!(
        "{} · {} {}",
        vertex.label(),
        vertex.kind(),
        field(vertex.row, "id")
    );
    if let Some(source) = vertex.source() {
        let _ = write!(
            detail,
            " · {} · {} bytes · SHA-256 {}",
            field(source, "key"),
            source.get("byte_len").unwrap_or(&source["bytes"]),
            field(source, "sha256")
        );
        if !vertex.owner.is_empty() && vertex.owner != field(vertex.row, "id") {
            let _ = write!(detail, " · reference, area counted at {}", vertex.owner);
        }
    }
    if let Some(line) = vertex.row.get("line") {
        let _ = write!(detail, " · line {line}");
    }
    if let Some(t) = vertex.target {
        let _ = write!(
            detail,
            " · {} {} · {} · {} · entry {} · defaults {} · features {}",
            field(t, "scope"),
            field(t, "name"),
            field(t, "triple"),
            field(t, "profile"),
            field(t, "entry"),
            t["default_features"],
            t["features"]
        );
    }
    if !vertex.groups.is_empty() {
        let _ = write!(
            detail,
            " · subsystem memberships {}",
            vertex
                .groups
                .iter()
                .take(6)
                .copied()
                .collect::<Vec<_>>()
                .join(", ")
        );
        if vertex.groups.len() > 6 {
            let _ = write!(detail, " (+{} references)", vertex.groups.len() - 6);
        }
    }
    for (name, links) in [
        ("incoming", &vertex.incoming),
        ("outgoing", &vertex.outgoing),
    ] {
        let _ = write!(detail, "\n{} {name}", links.len());
        for link in links.iter().take(4) {
            let endpoint = if name == "incoming" {
                link.from
            } else {
                link.to
            };
            let _ = write!(detail, " · {} {endpoint}", link.label);
        }
        if links.len() > 4 {
            let _ = write!(detail, " · {} more", links.len() - 4);
        }
    }
    if let Some(note) = vertex.notes.first() {
        let _ = write!(
            detail,
            "\n{} annotation(s). {}",
            vertex.notes.len(),
            note.description()
        );
    }
    if let Some(summary) = vertex.row.get("summary").and_then(Value::as_str) {
        let _ = write!(detail, "\n{summary}");
    }
    detail
}

fn component(id: &str, label: &str, role: Role, bytes: u64) -> Result<Node> {
    let mut node = typed_node(id, label, NodeData::Component { role });
    node.weight = Some(
        serde_json::Number::from(bytes.max(1))
            .as_f64()
            .ok_or_else(|| Error::limit("bubble weight"))?,
    );
    Ok(node)
}

fn aggregate(graph: &Graph<'_>, item: &Unit<'_>, cap: LayoutLimits) -> Result<Node> {
    let mut bytes = 0u64;
    let parent = matches!(item.level, Level::Subsystem | Level::Package);
    let mut types = BubbleTypes::default();
    let mut modules = 0;
    let (mut packages, mut symbols, mut targets, mut stale) = (0, 0, 0, 0);
    let mut scopes = BTreeSet::new();
    let members: BTreeSet<_> = item.members.iter().copied().collect();
    let (mut incoming, mut outgoing) = (0, 0);
    for id in &item.members {
        let vertex = graph.nodes.get(id).ok_or_else(missing)?;
        bytes = bytes
            .checked_add(vertex.owned)
            .ok_or_else(|| Error::limit("repository byte total"))?;
        // Only the owner contributes to a group. A reference still identifies
        // its source type when displayed on its own.
        if cap.bubbles
            && (!parent || vertex.owner.is_empty() || vertex.owner == *id)
            && let Some(source) = vertex.source()
        {
            types.add(field(source, "key"), vertex.owned);
        }
        modules += usize::from(vertex.kind() == "module");
        packages += usize::from(vertex.kind() == "package");
        symbols += rows(vertex.row, "symbols").len();
        if let Some(t) = vertex.target {
            targets += 1;
            scopes.insert(field(t, "scope"));
        }
        stale += vertex.notes.iter().filter(|n| n.stale()).count();
        incoming += vertex
            .incoming
            .iter()
            .filter(|e| !members.contains(e.from))
            .count();
        outgoing += vertex
            .outgoing
            .iter()
            .filter(|e| !members.contains(e.to))
            .count();
    }
    let own = graph.nodes.get(item.key);
    let synthetic = format!(
        "-g{:.60}",
        sha256(
            format!(
                "{}/{}",
                item.label,
                item.members.first().copied().unwrap_or("")
            )
            .as_bytes()
        )
    );
    let mut node = component(
        if item.key.is_empty() {
            &synthetic
        } else {
            item.key
        },
        item.label,
        if parent { Role::Backend } else { Role::Store },
        bytes,
    )?;
    let names =
        |count, singular: &str| format!("{count} {singular}{}", if count == 1 { "" } else { "s" });
    let mut detail = if parent {
        let scopes = if scopes.is_empty() {
            String::new()
        } else {
            format!(
                " · target scopes {}",
                scopes.into_iter().collect::<Vec<_>>().join(", ")
            )
        };
        format!(
            "{} · {} · {incoming} incoming · {outgoing} outgoing{scopes}\n",
            item.label,
            names(packages, "package")
        )
    } else {
        String::new()
    };
    let summary = format!(
        "{bytes} bytes · {} · {} · {stale} stale",
        names(symbols, "symbol"),
        names(targets, "target")
    );
    if cap.bubbles {
        types.assign(&mut node);
        let mut badge = vec![quantity(bytes)];
        if parent {
            badge.push(if modules > 0 {
                names(modules, "module")
            } else {
                names(item.members.len(), "item")
            });
        } else if symbols > 0 {
            badge.push(names(symbols, "symbol"));
        }
        node.technical = badge.join(", ");
        let _ = writeln!(detail, "{summary}");
    } else {
        node.technical = clip_tech(&summary);
    }
    if let Some(vertex) = own {
        detail.push_str(&describe(vertex));
    }
    node.description = clip_desc(&detail);
    Ok(node)
}

fn missing() -> Error {
    invalid(SCHEMA, "missing repository view member")
}

#[derive(Clone, Copy)]
struct LayoutLimits {
    bubbles: bool,
    nodes: usize,
    edges: usize,
    views: usize,
    depth: usize,
}

impl LayoutLimits {
    fn separator(self) -> &'static str {
        if self.bubbles { ", " } else { " · " }
    }

    fn new(bubbles: bool, depth: TransformationDepth, limits: &Limits) -> Self {
        let (nodes, edges, views, levels) = if bubbles {
            (MAX_NODES, MAX_EDGES, MAX_VIEWS, 32)
        } else {
            (9, 12, 32, 6)
        };
        let depth = match depth {
            TransformationDepth::Summary => 1,
            TransformationDepth::Steps => 2,
            TransformationDepth::Structure => 3,
            TransformationDepth::Full => levels,
        };
        Self {
            bubbles,
            nodes,
            edges,
            views,
            depth: depth.min(usize::try_from(limits.depth).unwrap_or(levels)),
        }
    }
    fn layout(self) -> Layout {
        if self.bubbles {
            Layout::BubbleGraph {
                metric: "bytes".into(),
            }
        } else {
            Layout::Architecture {
                groups: Vec::new(),
                direction: Direction::Right,
            }
        }
    }
    fn relation(self, style: Style) -> Relation {
        match style {
            Style::Observed => Relation::Dependency,
            Style::Verification if self.bubbles => Relation::Realization,
            Style::Stale if self.bubbles => Relation::Association,
            Style::Verification => Relation::Flow,
            Style::Declared | Style::Stale => Relation::Reference,
        }
    }
}

struct Panel<'a> {
    id: String,
    title: &'a str,
    items: Vec<Unit<'a>>,
    focus: Option<&'a str>,
    depth: usize,
}

fn context<'a>(graph: &'a Graph<'a>, id: &'a str) -> Result<Vec<Unit<'a>>> {
    let center = graph.nodes.get(id).ok_or_else(missing)?;
    let mut neighbors = BTreeSet::new();
    for link in center.incoming.iter().chain(&center.outgoing) {
        let other = if link.from == id { link.to } else { link.from };
        neighbors.insert(other);
    }
    // A module's requirement and solution disclose their tests and supporting
    // goals. Visit each first-hop endpoint once, even with repeated reads.
    let first = neighbors.clone();
    for key in first {
        let node = graph.nodes.get(key).ok_or_else(missing)?;
        if matches!(node.kind(), "requirement" | "gsn_solution") {
            for link in node
                .incoming
                .iter()
                .chain(&node.outgoing)
                .filter(|e| e.style == Style::Verification)
            {
                neighbors.extend([link.from, link.to]);
            }
        }
    }
    neighbors.remove(id);
    let mut items = vec![Unit::item(Level::Leaf, id, center.label())];
    for key in neighbors {
        let node = graph.nodes.get(key).ok_or_else(missing)?;
        items.push(Unit::item(Level::Leaf, key, node.label()));
    }
    Ok(items)
}

fn add_note(
    view: &mut View,
    note: &Note<'_>,
    owner: Option<&str>,
    cap: LayoutLimits,
) -> Result<()> {
    let id = format!("-a{:.60}", sha256(field(note.row, "id").as_bytes()));
    let mut badge = component(&id, field(note.row, "id"), Role::Boundary, 0)?;
    badge.technical = [note.status, field(note.row, "author")].join(cap.separator());
    badge.description = clip_desc(&note.description());
    if let Some(to) = owner {
        let (label, style) = if note.stale() {
            ("Stale binding", Style::Stale)
        } else {
            ("Annotation", Style::Declared)
        };
        view.edges.push(make_edge(
            format!("binding-{}", view.edges.len()),
            id,
            to.to_owned(),
            label,
            badge.description.clone(),
            cap.relation(style),
        ));
    }
    view.nodes.push(badge);
    Ok(())
}

fn add_detail(view: &mut View, vertex: &Vertex<'_>, cap: LayoutLimits) -> Result<()> {
    let id = field(vertex.row, "id");
    let symbols = rows(vertex.row, "symbols");
    let before = view.nodes.len();
    for note in &vertex.notes {
        if view.nodes.len() >= cap.nodes {
            break;
        }
        add_note(view, note, Some(id), cap)?;
    }
    for symbol in symbols {
        if view.nodes.len() >= cap.nodes {
            break;
        }
        let name = field(symbol, "name");
        let kind = field(symbol, "kind");
        let line = &symbol["line"];
        let key = sha256(format!("{id}/{line}/{kind}/{name}").as_bytes());
        let mut leaf = component(&format!("-s{key:.60}"), name, Role::Store, 0)?;
        leaf.technical = clip_tech(&format!("{kind}{}line {line}", cap.separator()));
        leaf.description = clip_desc(&format!(
            "{kind} {name} · {}:{line}\n{}",
            field(&vertex.row["source"], "key"),
            describe(vertex)
        ));
        view.nodes.push(leaf);
    }
    disclose(
        view,
        symbols.len() + vertex.notes.len() - (view.nodes.len() - before),
        "symbols or annotations",
    );
    Ok(())
}

fn disclose(view: &mut View, count: usize, what: &str) {
    if count > 0 {
        let _ = write!(view.description, " · {count} {what} omitted");
    }
}

fn links<'a>(
    graph: &'a Graph<'a>,
    view: &mut View,
    mapping: &BTreeMap<&'a str, usize>,
    cap: LayoutLimits,
) -> Result<()> {
    let mut pairs = BTreeMap::<_, (usize, Link<'_>)>::new();
    for (&id, &left) in mapping {
        let vertex = graph.nodes.get(id).ok_or_else(missing)?;
        for &link in &vertex.outgoing {
            if let Some(&right) = mapping.get(link.to)
                && left != right
            {
                pairs
                    .entry((left, right, link.style, link.label))
                    .or_insert((0, link))
                    .0 += 1;
            }
        }
    }
    let mut omitted = 0;
    for ((a, b, style, label), (count, link)) in pairs {
        if view.edges.len() >= cap.edges {
            omitted += count;
            continue;
        }
        let endpoint = |i| {
            view.nodes
                .get(i)
                .map(|node: &Node| node.id.clone())
                .ok_or_else(missing)
        };
        let description = format!("{count} × {}", link.description());
        view.edges.push(make_edge(
            format!("relation-{}", view.edges.len()),
            endpoint(a)?,
            endpoint(b)?,
            label,
            description,
            cap.relation(style),
        ));
    }
    disclose(view, omitted, "relations");
    Ok(())
}

fn enqueue<'a>(
    queue: &mut VecDeque<Panel<'a>>,
    panel: &Panel<'a>,
    item: Unit<'a>,
    node: &mut Node,
) {
    let key = format!("{}/{}/{}", panel.id, node.id, panel.depth);
    let id = format!("view-{}", sha256(key.as_bytes()));
    let focus = item.children.is_empty().then_some(item.key);
    node.child = Some(id.clone());
    queue.push_back(Panel {
        id,
        title: item.label,
        items: item.children,
        focus,
        depth: panel.depth + 1,
    });
}

fn build<'a>(
    graph: &'a Graph<'a>,
    mut panel: Panel<'a>,
    queue: &mut VecDeque<Panel<'a>>,
    used: usize,
    cap: LayoutLimits,
) -> Result<View> {
    let mut view = artifact_view(&panel.id, panel.title, &graph.summary, cap.layout());
    view.notes.clone_from(&graph.bindings);
    if panel.depth == 1 {
        view.description.push_str(if cap.bubbles {
            " · Area counts each original once. Zero-byte nodes use a minimum area."
        } else {
            " · Observed and declared relationships retain their origin."
        });
    }
    let mut mapping = BTreeMap::new();
    let mut items = std::mem::take(&mut panel.items);
    if let Some(id) = panel.focus {
        items = context(graph, id)?;
    }
    let mut room = cap.nodes;
    let can_page =
        panel.focus.is_none() && panel.depth < cap.depth && used + queue.len() + 1 < cap.views;
    if items.len() > room && can_page {
        let tail = items.split_off(room - 1);
        let count = tail.len();
        let first = tail.first().ok_or_else(missing)?.label;
        let page = Unit::parent(Level::Package, "", panel.title, tail);
        let mut more = aggregate(graph, &page, cap)?;
        more.id = "-more".into();
        more.label = format!("{count} more items");
        more.description = clip_desc(&format!("Starting with {first}. {}", more.description));
        for &id in &page.members {
            mapping.insert(id, view.nodes.len());
        }
        enqueue(queue, &panel, page, &mut more);
        view.nodes.push(more);
        room -= 1;
    }
    let total = items.len();
    let mut shown = 0;
    for item in items.into_iter().take(room) {
        shown += 1;
        let mut node = aggregate(graph, &item, cap)?;
        for &id in &item.members {
            mapping.insert(id, view.nodes.len());
        }
        if item.expandable(graph) {
            if panel.depth < cap.depth && used + queue.len() + 1 < cap.views {
                enqueue(queue, &panel, item, &mut node);
            } else {
                let count = if item.children.is_empty() {
                    let vertex = graph.nodes.get(item.key).ok_or_else(missing)?;
                    rows(vertex.row, "symbols").len()
                        + vertex.notes.len()
                        + vertex.incoming.len()
                        + vertex.outgoing.len()
                } else {
                    item.children.len()
                };
                node.notes.push(format!(
                    "{count} child items folded at the selected depth or view limit."
                ));
            }
        }
        view.nodes.push(node);
        if let Some(id) = panel.focus
            && shown == 1
        {
            add_detail(&mut view, graph.nodes.get(id).ok_or_else(missing)?, cap)?;
        }
        if view.nodes.len() >= cap.nodes {
            break;
        }
    }
    disclose(&mut view, total - shown, "items");
    if panel.depth == 1 {
        let available = cap.nodes - view.nodes.len();
        for note in graph.missing.iter().take(available) {
            add_note(&mut view, note, None, cap)?;
        }
        disclose(
            &mut view,
            graph.missing.len().saturating_sub(available),
            "missing targets",
        );
    }
    links(graph, &mut view, &mapping, cap)?;
    Ok(view)
}

pub(in super::super) fn project(
    source: &Source,
    bubbles: bool,
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let graph = Graph::resolve(source, cancel)?;
    let cap = LayoutLimits::new(bubbles, depth, limits);
    let mut queue = VecDeque::from([Panel {
        id: "overview".into(),
        title: graph.title,
        items: hierarchy(&graph),
        focus: None,
        depth: 1,
    }]);
    let mut views = Vec::new();
    let (mut nodes, mut edges) = (0u64, 0u64);
    while let Some(panel) = queue.pop_front() {
        crate::check(cancel)?;
        let view = build(&graph, panel, &mut queue, views.len(), cap)?;
        nodes = nodes.saturating_add(u64::try_from(view.nodes.len()).unwrap_or(u64::MAX));
        edges = edges.saturating_add(u64::try_from(view.edges.len()).unwrap_or(u64::MAX));
        if nodes > limits.dag_nodes || edges > limits.dag_edges {
            return Err(Error::limit("repository diagram size"));
        }
        views.push(view);
    }
    artifact_book(views, source.profile, limits, cancel)
}
