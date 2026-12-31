// SPDX-License-Identifier: Apache-2.0
//! Resolve a diagram against one checked snapshot. Keep the two wire records
//! separate and borrow the origin of each relation, including expanded reads.
use super::{bounded_document, invalid};
use regen_core::{Cancellation, Error, Result, contracts::Limits, sha256};
use serde_json::Value;
use std::{collections::BTreeMap, fmt::Write as _};

pub(super) const OBSERVED: &str = "critx.repo-graph/2";
pub(super) const LEGACY: &str = "critx.repo-graph/1";
pub(super) const EVIDENCE: &str = "regen.graph/1";
const SCHEMA: &str = "diagram_repo_graph_schema";

pub(super) struct Source {
    pub profile: &'static str,
    pub graph: Value,
    pub overlay: Option<Value>,
}

impl Source {
    pub fn read(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        let doc = bounded_document(bytes, limits, cancel)?;
        let root = doc.root();
        let profile = match root
            .get("format")
            .map(regen_formats::json::Node::string)
            .transpose()?
        {
            Some(OBSERVED) | None
                if root.get("graph").is_some()
                    || root.get("repo_graph").is_some()
                    || root.get("format").is_some() =>
            {
                let (graph, overlay) = regen_formats::foundation::repository_records(doc)?;
                return Ok(Self {
                    profile: OBSERVED,
                    graph,
                    overlay,
                });
            }
            Some(LEGACY) => LEGACY,
            Some(EVIDENCE) => {
                let graph: regen_core::graph::Graph = serde_json::from_slice(bytes)
                    .map_err(|e| invalid(SCHEMA, format!("invalid regen.graph/1: {e}")))?;
                graph.validate(&regen_core::graph::Bounds::selected(limits), limits, cancel)?;
                EVIDENCE
            }
            _ => {
                return Err(invalid(
                    "diagram_source_format",
                    "expected critx.repo-graph/2, critx.repo-graph/1 or regen.graph/1",
                ));
            }
        };
        let graph = serde_json::from_slice(bytes).map_err(|e| invalid(SCHEMA, e.to_string()))?;
        Ok(Self {
            profile,
            graph,
            overlay: None,
        })
    }
}

pub(super) fn digest(row: &Value) -> Result<String> {
    let mut canonical = row.clone();
    canonical.sort_all_objects();
    Ok(sha256(
        &serde_json::to_vec(&canonical).map_err(|e| invalid(SCHEMA, e.to_string()))?,
    ))
}

pub(super) fn rows<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

pub(super) fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Style {
    Observed,
    Declared,
    Verification,
    Stale,
}

#[derive(Clone, Copy)]
pub(super) struct Link<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub label: &'a str,
    pub style: Style,
    pub origin: &'a Value,
}

impl Link<'_> {
    pub fn description(self) -> String {
        let detail = super::str_any(self.origin, &["rationale", "detail", "kind"]).unwrap_or("");
        let site = field(self.origin, "site_id");
        let line = self
            .origin
            .get("line")
            .and_then(Value::as_u64)
            .map_or_else(String::new, |n| format!(" line {n}"));
        let author = field(self.origin, "author");
        let relation = field(self.origin, "relation");
        format!(
            "{} → {} · {} {} {relation} {author} {site}{line} {detail}",
            self.from,
            self.to,
            self.label,
            field(self.origin, "id")
        )
    }
}

pub(super) struct Note<'a> {
    pub row: &'a Value,
    pub status: &'static str,
    pub current: String,
}
impl Note<'_> {
    pub fn stale(&self) -> bool {
        matches!(self.status, "stale" | "target_missing")
    }
    pub fn description(&self) -> String {
        let citations = rows(self.row, "citations");
        let cite = citations.first().map_or_else(String::new, |c| {
            format!(
                " · {} citation(s), first {} at byte {} for {} bytes, SHA-256 {}",
                citations.len(),
                field(c, "source_key"),
                c["byte_offset"],
                c["byte_len"],
                field(c, "sha256")
            )
        });
        format!(
            "Architectural overlay {} · {} · {} {} · target {} · bound {} · current {}{cite} · {}",
            field(self.row, "id"),
            self.status,
            field(self.row, "author"),
            field(self.row, "role"),
            field(self.row, "target_id"),
            self.row
                .get("bound_sha256")
                .and_then(Value::as_str)
                .unwrap_or("none"),
            self.current,
            field(self.row, "summary")
        )
    }
}

pub(super) struct Vertex<'a> {
    pub row: &'a Value,
    pub target: Option<&'a Value>,
    pub groups: Vec<&'a str>,
    pub package: &'a str,
    pub incoming: Vec<Link<'a>>,
    pub outgoing: Vec<Link<'a>>,
    pub notes: Vec<Note<'a>>,
    pub owned: u64,
    pub owner: &'a str,
}

impl<'a> Vertex<'a> {
    fn new(row: &'a Value) -> Self {
        Self {
            row,
            target: None,
            groups: Vec::new(),
            package: field(row, "package"),
            incoming: Vec::new(),
            outgoing: Vec::new(),
            notes: Vec::new(),
            owned: 0,
            owner: "",
        }
    }
    pub fn label(&self) -> &str {
        super::str_any(self.row, &["label", "title", "id"]).unwrap_or("Item")
    }
    pub fn kind(&self) -> &str {
        self.row
            .get("kind")
            .or_else(|| self.row.pointer("/subject/kind"))
            .and_then(Value::as_str)
            .unwrap_or("subsystem")
    }
    pub fn source(&self) -> Option<&Value> {
        self.row
            .get("source")
            .or_else(|| self.row.pointer("/subject/artifact"))
    }
}

pub(super) struct Graph<'a> {
    pub nodes: BTreeMap<&'a str, Vertex<'a>>,
    pub missing: Vec<Note<'a>>,
    pub title: &'a str,
    pub summary: String,
    pub bindings: Vec<String>,
    relations: usize,
}

impl<'a> Graph<'a> {
    pub fn resolve(source: &'a Source, cancel: &dyn Cancellation) -> Result<Self> {
        let graph = &source.graph;
        let mut nodes = BTreeMap::new();
        let mut owners = BTreeMap::new();
        for row in rows(graph, "nodes") {
            crate::check(cancel)?;
            let id = field(row, "id");
            let mut vertex = Vertex::new(row);
            if let Some(bytes) = row.get("source") {
                vertex.owner = *owners.entry(field(bytes, "key")).or_insert(id);
                if vertex.owner == id {
                    vertex.owned = bytes["byte_len"].as_u64().unwrap_or_default();
                }
            } else if let Some(bytes) = row.pointer("/subject/artifact/bytes") {
                vertex.owned = bytes.as_u64().unwrap_or_default();
            }
            nodes.insert(id, vertex);
        }
        for row in rows(graph, "targets") {
            let node = nodes.get_mut(field(row, "id")).ok_or_else(missing)?;
            node.package = field(row, "package");
            node.target = Some(row);
        }
        let title = super::str_any(graph, &["workspace_id", "title", "id"]).unwrap_or("Repository");
        let mut view = Self {
            nodes,
            missing: Vec::new(),
            relations: 0,
            title,
            summary: format!("{} · {} nodes", source.profile, rows(graph, "nodes").len()),
            bindings: vec![format!("Graph SHA-256 {}", digest(graph)?)],
        };
        if source.profile == OBSERVED {
            let scan = if graph["complete"] == true && rows(graph, "omitted_sources").is_empty() {
                "Complete scan"
            } else {
                "Incomplete scan"
            };
            view.bindings.push(format!(
                "Manifest SHA-256 {}",
                field(graph, "manifest_sha256")
            ));
            let _ = write!(
                view.summary,
                " · {scan}, {} omitted sources, {} unresolved inputs",
                rows(graph, "omitted_sources").len(),
                rows(graph, "unresolved").len()
            );
        }
        for edge in rows(graph, "edges") {
            let (from, to) = (field(edge, "from"), field(edge, "to"));
            let kind = super::str_any(edge, &["kind", "relation"]).unwrap_or("link");
            if kind == "contains"
                && view.nodes.get(from).is_some_and(|n| n.kind() == "package")
                && let Some(n) = view.nodes.get_mut(to)
                && n.package.is_empty()
            {
                n.package = from;
            }
            let (label, style) = match kind {
                "implements_requirement" => ("Implements", Style::Verification),
                "verifies_requirement" => ("Verifies", Style::Verification),
                "evidences_goal" => ("EvidencesGoal", Style::Verification),
                "imports" => ("Imports", Style::Observed),
                "depends_on" => ("DependsOn", Style::Observed),
                _ => (kind, Style::Observed),
            };
            view.connect(Link {
                from,
                to,
                label,
                style,
                origin: edge,
            })?;
        }
        for binding in rows(graph, "inputs") {
            view.connect(Link {
                from: field(binding, "target_id"),
                to: field(binding, "source_id"),
                label: "ReadsInput",
                style: Style::Observed,
                origin: binding,
            })?;
        }
        if let Some(overlay) = &source.overlay {
            view.join(overlay, cancel)?;
        }
        if view.nodes.is_empty() {
            return Err(invalid(SCHEMA, "no repository nodes to draw"));
        }
        Ok(view)
    }

    fn connect(&mut self, link: Link<'a>) -> Result<()> {
        self.relations += 1;
        if self.relations > 262_144 {
            return Err(Error::limit("resolved repository relationships"));
        }
        self.nodes
            .get_mut(link.from)
            .ok_or_else(missing)?
            .outgoing
            .push(link);
        self.nodes
            .get_mut(link.to)
            .ok_or_else(missing)?
            .incoming
            .push(link);
        Ok(())
    }

    fn join(&mut self, overlay: &'a Value, cancel: &dyn Cancellation) -> Result<()> {
        let groups = rows(overlay, "subsystems");
        for group in groups {
            if self
                .nodes
                .insert(field(group, "id"), Vertex::new(group))
                .is_some()
            {
                return Err(invalid(
                    SCHEMA,
                    "subsystem ID conflicts with an observed node",
                ));
            }
        }
        for group in groups {
            let id = field(group, "id");
            for member in rows(group, "members").iter().filter_map(Value::as_str) {
                self.nodes
                    .get_mut(member)
                    .ok_or_else(missing)?
                    .groups
                    .push(id);
                self.relations += 1;
            }
        }
        for link in rows(overlay, "links") {
            self.connect(Link {
                from: field(link, "from"),
                to: field(link, "to"),
                label: "DeclaredLink",
                style: Style::Declared,
                origin: link,
            })?;
        }
        let mut sources = BTreeMap::<_, Vec<_>>::new();
        for (&id, node) in &self.nodes {
            if let Some(source) = node.row.get("source")
                && !matches!(node.kind(), "gsn_solution" | "gsn_goal")
            {
                sources.entry(field(source, "key")).or_default().push(id);
            }
        }
        for input in rows(overlay, "inputs") {
            crate::check(cancel)?;
            let from = field(input, "target_id");
            if self.nodes.get(from).is_none_or(|n| n.target.is_none()) {
                return Err(missing());
            }
            let tree = input["tree"] == true;
            let prefix = format!("{}{}", field(input, "key"), if tree { "/" } else { "" });
            let before = self.relations;
            for (key, ids) in sources.range(prefix.as_str()..) {
                if !(if tree {
                    key.starts_with(&prefix)
                } else {
                    *key == prefix
                }) {
                    break;
                }
                for &to in ids {
                    self.connect(Link {
                        from,
                        to,
                        label: "DeclaredInput",
                        style: Style::Declared,
                        origin: input,
                    })?;
                }
            }
            if self.relations == before {
                return Err(invalid(SCHEMA, "declared input matches no original"));
            }
        }
        self.annotate(overlay)?;
        self.bindings.push(format!(
            "Architectural overlay SHA-256 {}",
            digest(overlay)?
        ));
        let _ = write!(
            self.summary,
            " · Architectural overlay with {} subsystems, {} stale notes and {} missing annotation targets",
            groups.len(),
            self.nodes
                .values()
                .flat_map(|node| &node.notes)
                .filter(|note| note.stale())
                .count(),
            self.missing.len()
        );
        Ok(())
    }

    fn annotate(&mut self, overlay: &'a Value) -> Result<()> {
        let mut hashes = BTreeMap::new();
        for note in rows(overlay, "annotations") {
            let id = field(note, "target_id");
            let Some(node) = self.nodes.get_mut(id) else {
                self.missing.push(Note {
                    row: note,
                    current: "missing".into(),
                    status: "target_missing",
                });
                continue;
            };
            if !hashes.contains_key(id) {
                let hash = if let Some(source) = node.source() {
                    field(source, "sha256").to_owned()
                } else {
                    digest(node.target.unwrap_or(node.row))?
                };
                hashes.insert(id, hash);
            }
            let current = hashes.get(id).ok_or_else(missing)?;
            let status = match note.get("bound_sha256").and_then(Value::as_str) {
                None => "unbound",
                Some(pin) if pin == current => "fresh",
                Some(_) => "stale",
            };
            node.notes.push(Note {
                row: note,
                current: current.clone(),
                status,
            });
        }
        Ok(())
    }
}

fn missing() -> Error {
    invalid(
        SCHEMA,
        "unresolved architectural overlay or repository endpoint",
    )
}
