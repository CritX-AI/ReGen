// SPDX-License-Identifier: Apache-2.0
//! Relationships between rows of the closed Foundation repository records.
use super::{
    ADD, BRIEF, BTreeMap, BTreeSet, GRAPH, LEGACY_ADD, MIB, OVERLAY, Result, V, array, has,
    invalid, num, ordered, string,
};
use crate::json::{Kind, Node};

// Inspect the original tokens before conversion to Value (in particular, -0).
// Keys and values both consume one JSON node. Per-list limits are in the shapes.
pub(super) fn budget(root: &Node<'_>, size: usize) -> Result<()> {
    let (bytes, mut remaining, depth) = match root.get("format").and_then(|f| f.string().ok()) {
        Some(GRAPH) => (16 * MIB, 2_097_152, 16),
        Some(OVERLAY) => (4 * MIB, 524_288, 16),
        Some(BRIEF) => (8192, 4096, 12),
        Some(ADD | LEGACY_ADD) => (MIB, MIB, 16),
        _ => return Ok(()),
    };
    if size > bytes || !within(root, depth, &mut remaining) {
        return Err(invalid());
    }
    Ok(())
}

fn within(n: &Node<'_>, depth: usize, left: &mut usize) -> bool {
    let Some(rest) = left.checked_sub(1) else {
        return false;
    };
    *left = rest;
    match &n.kind {
        Kind::Object(fields) => {
            let Some(rest) = left.checked_sub(fields.len()) else {
                return false;
            };
            *left = rest;
            depth > 0 && fields.iter().all(|m| within(&m.value, depth - 1, left))
        }
        Kind::Array(xs) => depth > 0 && xs.iter().all(|x| within(x, depth - 1, left)),
        Kind::Number(s) => s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u64>().is_ok(),
        _ => true,
    }
}

fn sorted<'a, T: Ord>(rows: &'a V, key: impl Fn(&'a V) -> T) -> bool {
    array(rows).iter().map(key).is_sorted_by(|a, b| a < b)
}
fn strings(v: &V, names: &[&str]) -> bool {
    names.iter().all(|k| sorted(&v[*k], string))
}
fn by_id(v: &V, names: &[&str]) -> bool {
    names.iter().all(|k| ordered(&v[*k], "id"))
}
fn id(row: &V) -> &str {
    string(&row["id"])
}

// Multiple parents are legal. Propagate longest depth only after the last
// parent has been visited, without recursing through untrusted edges.
fn containment<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)>) -> bool {
    #[derive(Default)]
    struct Vertex<'a> {
        parents: usize,
        depth: usize,
        children: Vec<&'a str>,
    }
    let mut pending = BTreeMap::<_, Vertex<'_>>::new();
    for (from, to) in pairs {
        pending.entry(from).or_default().children.push(to);
        pending.entry(to).or_default().parents += 1;
    }
    let mut ready: Vec<_> = pending
        .iter()
        .filter_map(|(&k, v)| (v.parents == 0).then_some(k))
        .collect();
    while let Some(key) = ready.pop() {
        let Some(parent) = pending.remove(key) else {
            return false;
        };
        for key in parent.children {
            let Some(child) = pending.get_mut(key) else {
                return false;
            };
            child.depth = child.depth.max(parent.depth + 1);
            if child.depth > 64 {
                return false;
            }
            child.parents -= 1;
            if child.parents == 0 {
                ready.push(key);
            }
        }
    }
    pending.is_empty()
}

fn kind(node: &V) -> &str {
    string(&node["kind"])
}
fn original(node: &V) -> bool {
    has(node, "source") && !matches!(kind(node), "gsn_goal" | "gsn_solution" | "target")
}
type Nodes<'a> = BTreeMap<&'a str, &'a V>;

fn edges(rows: &[V], nodes: &Nodes<'_>) -> bool {
    let mut identities = BTreeSet::new();
    for row in rows {
        let (a, b) = (string(&row["from"]), string(&row["to"]));
        let (Some(from), Some(to)) = (nodes.get(a), nodes.get(b)) else {
            return false;
        };
        let allowed = match kind(row) {
            "contains" | "imports" | "depends_on" => true,
            "implements_requirement" => kind(from) == "module" && kind(to) == "requirement",
            "verifies_requirement" => {
                matches!(kind(from), "module" | "test") && kind(to) == "requirement"
            }
            "evidences_goal" if kind(to) == "gsn_solution" => original(from) && has(to, "source"),
            "evidences_goal" if kind(to) == "gsn_goal" => {
                kind(from) == "gsn_goal" || kind(from) == "gsn_solution" && has(from, "source")
            }
            _ => false,
        };
        if !allowed
            || nodes.contains_key(id(row))
            || !identities.insert((kind(row), a, b, row["detail"].as_str()))
        {
            return false;
        }
    }
    containment(
        rows.iter()
            .filter(|e| kind(e) == "contains")
            .map(|e| (string(&e["from"]), string(&e["to"]))),
    )
}

fn targets(v: &V, nodes: &Nodes<'_>) -> bool {
    let is = |k: &V, expected: &str| nodes.get(string(k)).is_some_and(|n| kind(n) == expected);
    let source = |k: &V| nodes.get(string(k)).is_some_and(|n| original(n));
    let targets = array(&v["targets"]);
    targets.len() == nodes.values().filter(|n| kind(n) == "target").count()
        && targets.iter().all(|t| {
            nodes.get(id(t)).is_some_and(|n| {
                kind(n) == "target" && (!has(n, "package") || n["package"] == t["package"])
            }) && t.get("package").is_none_or(|k| is(k, "package"))
                && t.get("entry").is_none_or(|k| is(k, "module"))
                && strings(t, &["features"])
        })
        && sorted(&v["inputs"], |r| {
            (
                string(&r["target_id"]),
                string(&r["source_id"]),
                kind(r),
                r["site_id"].as_str(),
                r["line"].as_u64(),
            )
        })
        && array(&v["inputs"]).iter().all(|r| {
            is(&r["target_id"], "target")
                && source(&r["source_id"])
                && r.get("site_id").is_none_or(source)
        })
        && sorted(&v["unresolved"], |r| {
            (
                string(&r["source_id"]),
                r["target_id"].as_str(),
                string(&r["reason"]),
            )
        })
        && array(&v["unresolved"])
            .iter()
            .all(|r| source(&r["source_id"]) && r.get("target_id").is_none_or(|k| is(k, "target")))
}

pub(super) fn graph(v: &V) -> bool {
    let relations = array(&v["edges"]);
    if relations.len() + array(&v["inputs"]).len() > 131_072
        || !by_id(v, &["nodes", "targets", "edges"])
        || !strings(v, &["include_roots", "omitted_sources"])
    {
        return false;
    }
    let nodes: Nodes<'_> = array(&v["nodes"]).iter().map(|n| (id(n), n)).collect();
    let mut originals = BTreeMap::new();
    let mut symbols = 0;
    for node in nodes.values() {
        let entries = &node["symbols"];
        symbols += array(entries).len();
        if symbols > 65_536
            || !array(entries).is_empty() && kind(node) != "module"
            || !sorted(entries, |s| (num(&s["line"]), kind(s), string(&s["name"])))
            || node
                .get("package")
                .is_some_and(|k| nodes.get(string(k)).is_none_or(|p| kind(p) != "package"))
        {
            return false;
        }
        if let Some(source) = node.get("source")
            && originals
                .insert(string(&source["key"]), source)
                .is_some_and(|prior| prior != source)
        {
            return false;
        }
    }
    targets(v, &nodes) && edges(relations, &nodes)
}

pub(super) fn overlay(v: &V) -> bool {
    let lists = ["subsystems", "annotations", "links", "inputs"];
    let mut ids = BTreeSet::new();
    let groups = array(&v["subsystems"]);
    if !by_id(v, &lists)
        || !lists
            .iter()
            .flat_map(|k| array(&v[*k]))
            .all(|row| ids.insert(id(row)))
        || groups
            .iter()
            .map(|g| array(&g["members"]).len())
            .sum::<usize>()
            > 16_384
        || !groups
            .iter()
            .all(|g| strings(g, &["members", "invariants"]))
        || !containment(
            groups
                .iter()
                .flat_map(|g| array(&g["members"]).iter().map(|m| (id(g), string(m)))),
        )
    {
        return false;
    }
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for note in array(&v["annotations"]) {
        let spans = &note["citations"];
        let interval = |s: &V| (num(&s["byte_offset"]), num(&s["byte_len"]));
        if !strings(note, &["invariants"])
            || !sorted(spans, |s| (string(&s["source_key"]), interval(s)))
        {
            return false;
        }
        for span in array(spans) {
            let (start, len) = interval(span);
            total += len;
            if start.checked_add(len).is_none()
                || total > 64 << 20
                || !seen.insert((string(&span["source_key"]), start, len))
                || span.to_string().len() > 2048
            {
                return false;
            }
        }
    }
    true
}

pub(super) fn brief(v: &V) -> bool {
    let build = &v["build"];
    let assurance = &v["assurance"];
    let baseline = has(v, "baseline_sha256");
    let changes = ["opened", "resolved", "newly_stale"];
    by_id(v, &["packages", "subsystems", "modules", "checks"])
        && array(&v["packages"])
            .iter()
            .all(|r| strings(r, &["roles", "depends_on"]))
        && array(&v["subsystems"])
            .iter()
            .all(|r| strings(r, &["members"]))
        && strings(build, &["triples"])
        && by_id(build, &["feature_sets"])
        && array(&build["feature_sets"])
            .iter()
            .all(|r| strings(r, &["features"]))
        && sorted(&v["protected_paths"], |r| {
            (
                string(&r["pattern"]),
                kind(r),
                r["floor"].as_str(),
                r["binding"].as_str(),
            )
        })
        && array(&v["checks"])
            .iter()
            .all(|r| strings(r, &["owners", "features", "triples"]))
        && strings(v, &["invariants", "missing"])
        && ordered(&v["omitted"], "section")
        && array(&v["missing"]).iter().any(|k| k == "baseline") != baseline
        && by_id(assurance, &["roots", "gaps", "notes"])
        && strings(assurance, &["open"])
        && strings(assurance, &changes)
        && (baseline || changes.iter().all(|k| array(&assurance[*k]).is_empty()))
        && array(&assurance["notes"]).iter().all(|r| {
            r["status"]
                == match (r.get("bound_sha256"), r.get("current_sha256")) {
                    (_, None) => "target_missing",
                    (None, _) => "unbound",
                    (Some(a), Some(b)) if a == b => "fresh",
                    _ => "stale",
                }
        })
}

// graph() has already established agreement across all citations of a key.
pub(super) fn sources(v: &V) -> Vec<V> {
    array(&v["nodes"])
        .iter()
        .filter_map(|n| n.get("source"))
        .map(|s| (string(&s["key"]), s))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .cloned()
        .collect()
}
