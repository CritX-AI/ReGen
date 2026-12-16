// SPDX-License-Identifier: Apache-2.0
//! Book-wide reading order. Node identifiers are view-local; only equal case records
//! with the same identifier share a row. A second parent gets a link to that row.
use super::{
    model::{Book, CaseElement, CaseKind, CaseStatus, Node, Relation},
    palette,
    text::Text,
};
use regen_core::Result;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn kind(kind: CaseKind, challenge: bool) -> (&'static str, &'static str, usize) {
    if challenge {
        return ("Challenge", "⚑", 8);
    }
    match kind {
        CaseKind::Goal => ("Goal", "□", 3),
        CaseKind::Strategy => ("Strategy", "▱", 0),
        CaseKind::Solution => ("Solution", "○", 6),
        CaseKind::Context => ("Context", "Ⓒ", 1),
        CaseKind::Assumption => ("Assumption", "Ⓐ", 4),
        CaseKind::Justification => ("Justification", "Ⓙ", 7),
        CaseKind::AwayGoal => ("Away goal", "⊟", 2),
        CaseKind::Module => ("Module", "⊔", 5),
    }
}
/// One 16-unit status mark for the face, outline, inspector and key.
/// Paths are filled so a half-disc and a hollow diamond stay distinct at 1×.
pub(super) fn mark(status: &str) -> &'static str {
    match status {
        "Supported" => "M1 8l2-2 3.2 3.2L13.7 2l1.6 1.7-9 9z",
        "In progress" => "M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1Zm0 2a5 5 0 0 1 0 10Z",
        "Planned" => "M8 0l8 8-8 8-8-8Zm0 3L3 8l5 5 5-5Z",
        "Challenged" => "M6.5 1h3l-.6 9H7.1Zm0 11h3v3h-3Z",
        "Open challenge" => "M2 1h2v1h9l-3 4 3 4H4v5H2Z",
        "Defeated" | "Defeated challenge" => {
            "m2 3.5 1.5-1.5L8 6.5 12.5 2 14 3.5 9.5 8l4.5 4.5-1.5 1.5L8 9.5 3.5 14 2 12.5 6.5 8Z"
        }
        "Not run" => "M1 7h14v2H1Z",
        _ => "M6 2h4v2h2v4l-3 2v1H7V9l3-2V5H6V4H4V3Zm1 11h2v2H7Z",
    }
}
fn status_icon(status: &str) -> String {
    format!(
        "<svg class=\"rgd-status-mark\" width=\"16\" height=\"16\" viewBox=\"0 0 16 16\" aria-hidden=\"true\"><path fill-rule=\"evenodd\" d=\"{}\"/></svg>",
        mark(status)
    )
}
#[derive(PartialEq)]
struct Branch<'a> {
    to: usize,
    relation: &'static str,
    target: &'a str,
    defeated: bool,
    point: Option<&'a str>,
}
struct Row<'a> {
    node: &'a Node,
    data: CaseElement<'a>,
    aliases: Vec<String>,
    children: Vec<Branch<'a>>,
    paint: usize,
    open_challenge: bool,
    defeated_challenge: bool,
    source: Option<(&'a str, &'a str)>,
}
impl Row<'_> {
    fn statuses(&self) -> impl Iterator<Item = &'static str> {
        self.data
            .status
            .map(CaseStatus::label)
            .into_iter()
            .chain(self.open_challenge.then_some("Open challenge"))
            .chain((self.data.defeated && !self.defeated_challenge).then_some("Defeated"))
            .chain(self.defeated_challenge.then_some("Defeated challenge"))
    }
}
fn closure() -> regen_core::Error {
    super::invalid("case outline references an absent element")
}
impl<'a> Row<'a> {
    fn attach(&mut self, edge: Branch<'a>) {
        if !self.children.contains(&edge) {
            self.children.push(edge);
        }
    }
}
type Positions<'a> = BTreeMap<(&'a str, &'a str), usize>;

/// Projected link IDs are unique across the set. Native edges have no
/// child field, so the outline connects each point to its exact view/node.
pub(super) type Confidence = BTreeMap<String, (String, String)>;

/// A whole Markdown link note can name a local retained copy of a cited file.
pub(super) fn source_note(note: &str) -> Option<(&str, &str, &str)> {
    let (label, url) = note
        .strip_prefix('[')?
        .strip_suffix(')')?
        .split_once("](")?;
    let copy = url.strip_prefix("../assets/source/")?;
    if !regen_core::portable_path(copy) {
        return None;
    }
    let file = if copy == label || copy.strip_suffix(".txt") == Some(label) {
        label
    } else {
        let (_, name) = label.strip_suffix(')')?.rsplit_once(" (")?;
        let path = if copy.rsplit('/').next()? == name {
            copy
        } else {
            copy.strip_suffix(".txt")?
        };
        if path.rsplit('/').next()? != name {
            return None;
        }
        path
    };
    Some((file, label, url))
}

pub(super) type Sources<'a> = BTreeMap<&'a str, (&'a str, &'a str)>;

pub(super) fn sources(book: &Book) -> Sources<'_> {
    book.views
        .iter()
        .flat_map(|v| &v.notes)
        .filter_map(|n| source_note(n))
        .map(|(path, label, url)| (path, (label, url)))
        .collect()
}

pub(super) fn citation(out: &mut Text, path: &str, source: Option<(&str, &str)>) -> Result<()> {
    if let Some((label, url)) = source {
        out.raw("<a href=\"")?;
        out.escaped(url)?;
        out.raw("\"><code>")?;
        out.escaped(label)?;
        out.raw("</code></a>")
    } else {
        out.raw("<code>")?;
        out.escaped(path)?;
        out.raw("</code>")
    }
}

fn elements<'a>(
    book: &'a Book,
    scope: &str,
    colors: &palette::CompiledPalette,
    sources: &Sources<'a>,
) -> Result<(Vec<Row<'a>>, Positions<'a>)> {
    let mut rows: Vec<Row<'a>> = Vec::new();
    let mut positions = Positions::new();
    for (view, paints) in book.views.iter().zip(&colors.views) {
        for (i, node) in view.nodes.iter().enumerate() {
            let data = node
                .data
                .case()
                .ok_or_else(|| super::invalid("case outline element"))?;
            let alias = format!("{scope}-view-{}-node-{}", view.id, node.id);
            let at = if let Some((at, existing)) = rows
                .iter_mut()
                .enumerate()
                .find(|(_, r)| r.node.id == node.id && r.data == data)
            {
                existing.aliases.push(alias);
                at
            } else {
                // A standalone book retains the citation, not the cited bytes.
                let source = data
                    .evidence
                    .and_then(|e| sources.get(e.path.as_str()).copied());
                rows.push(Row {
                    node,
                    data,
                    aliases: vec![alias],
                    children: Vec::new(),
                    paint: *paints
                        .frames
                        .first()
                        .and_then(|f| f.paints.get(i))
                        .ok_or_else(closure)?,
                    open_challenge: false,
                    defeated_challenge: false,
                    source,
                });
                rows.len() - 1
            };
            positions.insert((view.id.as_str(), node.id.as_str()), at);
        }
    }
    Ok((rows, positions))
}

fn connect<'a>(
    book: &'a Book,
    rows: &mut [Row<'a>],
    positions: &Positions<'a>,
    confidence: Option<&Confidence>,
) -> Result<BTreeMap<&'a str, Vec<usize>>> {
    let mut roots = BTreeMap::new();
    for view in &book.views {
        let pos = |id: &str| {
            positions
                .get(&(view.id.as_str(), id))
                .copied()
                .ok_or_else(closure)
        };
        let mut incoming = BTreeSet::new();
        for edge in &view.edges {
            let from = pos(&edge.from)?;
            let (parent, to, relation, target) = if edge.relation == Relation::Challenges {
                let rel = view.edges.iter().find(|e| e.id == edge.to);
                let target = rel.map_or(edge.to.as_str(), |e| e.from.as_str());
                let parent = pos(target)?;
                let target_node = rows.get(parent).ok_or_else(closure)?;
                let defeated = rel.map_or(target_node.data.defeated, |e| e.defeated);
                let answer = defeated
                    && rel.map_or_else(
                        || {
                            view.edges
                                .iter()
                                .any(|e| e.from == edge.to && e.relation == Relation::Challenges)
                        },
                        |e| e.relation == Relation::Challenges,
                    );
                let source = rows.get_mut(from).ok_or_else(closure)?;
                source.defeated_challenge |= edge.defeated || source.data.defeated;
                source.open_challenge |= !defeated && !edge.defeated && !source.data.defeated;
                (
                    parent,
                    from,
                    if answer {
                        "Answers"
                    } else if defeated {
                        "Defeats"
                    } else {
                        "Challenges"
                    },
                    edge.to.as_str(),
                )
            } else {
                (
                    from,
                    pos(&edge.to)?,
                    if edge.relation == Relation::InContextOf {
                        "In context"
                    } else {
                        "Support"
                    },
                    "",
                )
            };
            incoming.insert(to);
            rows.get_mut(parent).ok_or_else(closure)?.attach(Branch {
                to,
                relation,
                target,
                defeated: edge.defeated,
                point: edge.claim_point.as_deref(),
            });
            if let Some((view, goal)) = confidence.and_then(|m| m.get(&edge.id)) {
                let to = *positions
                    .get(&(view.as_str(), goal.as_str()))
                    .ok_or_else(closure)?;
                rows.get_mut(from).ok_or_else(closure)?.attach(Branch {
                    to,
                    relation: "Confidence for",
                    target: &edge.id,
                    defeated: false,
                    point: edge.claim_point.as_deref(),
                });
            }
        }
        roots.insert(
            view.id.as_str(),
            view.nodes
                .iter()
                .filter_map(|n| positions.get(&(view.id.as_str(), n.id.as_str())).copied())
                .filter(|i| !incoming.contains(i))
                .collect::<Vec<_>>(),
        );
    }
    connect_children(book, rows, positions, &roots)?;
    Ok(roots)
}

fn connect_children<'a>(
    book: &'a Book,
    rows: &mut [Row<'a>],
    positions: &Positions<'a>,
    roots: &BTreeMap<&str, Vec<usize>>,
) -> Result<()> {
    for view in &book.views {
        for node in &view.nodes {
            if let Some(child) = node.child.as_deref() {
                let parent = *positions
                    .get(&(view.id.as_str(), node.id.as_str()))
                    .ok_or_else(closure)?;
                for &to in roots.get(child).ok_or_else(closure)? {
                    if to != parent {
                        rows.get_mut(parent).ok_or_else(closure)?.attach(Branch {
                            to,
                            relation: "Developed in",
                            target: child,
                            defeated: false,
                            point: None,
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn render(
    out: &mut Text,
    book: &Book,
    scope: &str,
    colors: &palette::CompiledPalette,
    sources: &Sources<'_>,
    confidence: Option<&Confidence>,
) -> Result<()> {
    let (mut rows, positions) = elements(book, scope, colors, sources)?;
    let roots = connect(book, &mut rows, &positions, confidence)?;
    out.raw(
        "<div class=\"rgd-case-outline\" role=\"region\" aria-label=\"Argument outline\"><ul>",
    )?;
    let mut seen = BTreeSet::new();
    for i in roots
        .get(book.root.as_str())
        .ok_or_else(closure)?
        .iter()
        .copied()
        .chain(0..rows.len())
    {
        if !seen.contains(&i) {
            row(out, &rows, i, &mut seen, true, None, 0)?;
        }
    }
    out.raw("</ul></div><details class=\"rgd-case-key\"><summary>Case key</summary>")?;
    let mut types = BTreeMap::new();
    let mut statuses = BTreeMap::new();
    for r in &rows {
        let (name, glyph, _) = kind(r.data.kind, false);
        let entry = types.entry((name, glyph)).or_insert((0, Some(r.paint)));
        entry.0 += 1;
        if entry.1 != Some(r.paint) {
            entry.1 = None;
        }
        for status in r.statuses() {
            *statuses.entry(status).or_insert(0) += 1;
        }
    }
    let entries = |order: &[&'static str]| {
        order
            .iter()
            .filter_map(|&s| statuses.get(s).map(|&n| (s, status_icon(s), n, None)))
            .collect::<Vec<_>>()
    };
    for (heading, items) in [
        (
            "Status",
            entries(&[
                "Supported",
                "In progress",
                "Planned",
                "Challenged",
                "Not run",
                "Unknown",
                "Defeated",
            ]),
        ),
        (
            "Challenges",
            entries(&["Open challenge", "Defeated challenge"]),
        ),
        (
            "Element types",
            types
                .into_iter()
                .map(|((name, glyph), (n, paint))| (name, glyph.to_owned(), n, paint))
                .collect(),
        ),
    ] {
        if items.is_empty() {
            continue;
        }
        out.raw(&format!("<div><strong>{heading}</strong><ul>"))?;
        for (name, glyph, n, paint) in items {
            out.raw(&format!("<li><span data-case-key=\"{name}\""))?;
            if let Some(p) = paint {
                out.raw(&format!(" data-rgd-paint=\"{p}\""))?;
            }
            out.raw(&format!(
                "><b aria-hidden=\"true\">{glyph}</b> {name} <span>{n}</span></span></li>"
            ))?;
        }
        out.raw("</ul></div>")?;
    }
    out.raw("</details>")
}
fn attachment(out: &mut Text, via: Option<&Branch<'_>>) -> Result<()> {
    if let Some(edge) = via {
        if edge.relation != "Support" {
            out.raw("<span class=\"rgd-case-relation\">")?;
            out.raw(edge.relation)?;
            out.raw(" ")?;
            out.escaped(edge.target)?;
            out.raw("</span>")?;
        }
        if edge.defeated {
            out.raw(", Defeated")?;
        }
        if let Some(point) = edge.point {
            out.raw(", Claim point ")?;
            out.escaped(point)?;
        }
    }
    Ok(())
}
fn row(
    out: &mut Text,
    rows: &[Row<'_>],
    at: usize,
    seen: &mut BTreeSet<usize>,
    root: bool,
    via: Option<&Branch<'_>>,
    depth: usize,
) -> Result<()> {
    let r = rows.get(at).ok_or_else(closure)?;
    let id = &r.node.id;
    let anchor = r.aliases.first().ok_or_else(closure)?;
    // A chain can cross view boundaries through repeated records. Continue
    // deep branches as linked top-level rows rather than nesting indefinitely.
    if depth >= 32 || !seen.insert(at) {
        out.raw("<li>")?;
        attachment(out, via)?;
        return out.raw(&format!(
            "<a data-case-ref href=\"#{anchor}-row\">See {id}</a></li>"
        ));
    }
    let (name, glyph, _) = kind(r.data.kind, false);
    let disclosure = !r.children.is_empty();
    out.raw(&format!("<li data-case-node=\"{id}\" data-case-aliases=\"{}\" data-case-type=\"{name}\" data-case-states=\"{}\" data-rgd-paint=\"{}\">",r.aliases.join(" "),r.statuses().collect::<Vec<_>>().join("|"),r.paint))?;
    attachment(out, via)?;
    if disclosure {
        out.raw(if root {
            "<details open><summary"
        } else {
            "<details><summary"
        })?;
    } else {
        out.raw("<div")?;
    }
    out.raw(&format!(" class=\"rgd-case-row\" id=\"{anchor}-row\"><span class=\"rgd-case-meta\"><span class=\"rgd-case-kind\"><b aria-hidden=\"true\">{glyph}</b> <strong>{id}</strong> {name}</span>"))?;
    for status in r.statuses() {
        out.raw(&format!(
            " <span class=\"rgd-case-state\">{} {status}</span>",
            status_icon(status)
        ))?;
    }
    for (present, label) in [
        (r.data.undeveloped, "Undeveloped"),
        (r.data.uninstantiated, "Uninstantiated"),
    ] {
        if present {
            out.raw(", ")?;
            out.raw(label)?;
        }
    }
    for (label, value) in [
        ("Module", r.data.module),
        ("Goal", r.data.goal),
        ("Claim point", r.data.claim_point),
    ] {
        if let Some(value) = value {
            out.raw(", ")?;
            out.raw(label)?;
            out.raw(" ")?;
            out.escaped(value)?;
        }
    }
    out.raw("</span> <span class=\"rgd-case-statement\">")?;
    out.escaped(r.data.statement)?;
    out.raw(if disclosure {
        "</span></summary>"
    } else {
        "</span></div>"
    })?;
    if let Some(e) = r.data.evidence {
        out.raw("<div class=\"rgd-case-evidence\">")?;
        citation(out, &e.path, r.source)?;
        out.raw(", ")?;
        out.escaped(&e.kind.replace('_', " "))?;
        out.raw(&format!(
            "<details><summary>SHA-256 <code>{}…</code></summary><code>{}</code></details></div>",
            e.sha256.get(..12).ok_or_else(closure)?,
            e.sha256
        ))?;
    }
    if disclosure {
        out.raw("<ul>")?;
        for edge in &r.children {
            let first_strategy = root
                && rows
                    .get(edge.to)
                    .is_some_and(|child| child.data.kind == CaseKind::Strategy);
            row(
                out,
                rows,
                edge.to,
                seen,
                first_strategy,
                Some(edge),
                depth + 1,
            )?;
        }
        out.raw("</ul></details>")?;
    }
    out.raw("</li>")
}
