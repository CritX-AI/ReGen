// SPDX-License-Identifier: Apache-2.0
//! Multi-depth transformation and artifact-structure diagram generator (`regen.diagram/1`).
//!
//! Builds deterministic, bounded, fail-closed diagram books at four selectable depths
//! (`summary`, `steps`, `structure`, `full`) from:
//! - `regen.element-trace/1` and `regen.element-trace/2` (all document, requirements,
//!   chain, and 10-format deployment projections),
//! - `critx.workload-review/2`, `critx.public-workload/1`, and `critx.stack-verdict/1`,
//! - `critx.rollout-review/1` (manifest-driven and typed-plan startup wave reviews),
//! - `critx.repo-graph/2`, historical `critx.repo-graph/1` and `regen.graph/1` repository and evidence graphs,
//! - requirement sets, ADD bundles, transformation metrics and measured sets,
//! - target measurement and instrumentation equivalence declarations.

use super::{
    Book, Direction, Edge, Group, Layout, Node, NodeData, Relation, Role, Size, TimingMarker,
    TimingSegment, View, WaveformState, palette, validate,
};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{DiagnosticPhase, Limits},
};
use regen_formats::json::Document;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

mod bubbles;
mod repository;
#[cfg(test)]
mod tests;

const MAX_VIEWS: usize = 32;
const MAX_GROUPS_PER_VIEW: usize = 6;

/// Selectable detail depth for generated transformation and artifact-structure diagrams.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TransformationDepth {
    /// One overview view: source, intermediate, and target artifacts linked through steps.
    Summary,
    /// Overview plus per-step child views decomposing transformation rules and gates.
    Steps,
    /// Overview plus per-artifact child views decomposing source and target structure.
    Structure,
    /// Overview, per-step views, per-artifact structure views, and cross-format field-mapping views.
    #[default]
    Full,
}

impl TransformationDepth {
    /// Parse a lowercase CLI depth name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "summary" => Some(Self::Summary),
            "steps" => Some(Self::Steps),
            "structure" => Some(Self::Structure),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    /// Canonical CLI spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Steps => "steps",
            Self::Structure => "structure",
            Self::Full => "full",
        }
    }

    const fn include_steps(self) -> bool {
        matches!(self, Self::Steps | Self::Full)
    }

    const fn include_structure(self) -> bool {
        matches!(self, Self::Structure | Self::Full)
    }

    const fn include_mappings(self) -> bool {
        matches!(self, Self::Full)
    }
}

/// Generated diagram book together with the detected source contract profile.
#[derive(Debug)]
pub struct GeneratedDiagram {
    pub book: Book,
    pub detected_profile: &'static str,
}

fn finish_book(
    mut book: Book,
    detected_profile: &'static str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    // Optional and truncated content can leave a generated group without nodes.
    for view in &mut book.views {
        if let Layout::Architecture { groups, .. } = &mut view.layout {
            groups.retain(|group| {
                view.nodes
                    .iter()
                    .any(|node| node.group.as_deref() == Some(group.id.as_str()))
            });
        }
    }
    validate(&book, limits, cancel)?;
    Ok(GeneratedDiagram {
        book,
        detected_profile,
    })
}

fn invalid(code: &'static str, message: impl Into<String>) -> Error {
    Error::invalid(code, message).in_phase(DiagnosticPhase::Input)
}

/// Inclusive capture and parse limit for generated diagram sources. As with graph
/// products, reserve room for the decoded JSON, the projection and its rendering.
/// Receipts use the report budget (4 MiB bounded, 16 MiB large after reservation).
/// Honor a caller's tighter control limit for restricted readers as well.
#[must_use]
pub fn input_maximum(limits: &Limits) -> u64 {
    let cap = limits
        .report_bytes
        .min(limits.input_resource_bytes)
        .min(limits.stream_bytes)
        .min(regen_core::capacity::product_bytes(limits) / 8);
    if limits.control_bytes < Limits::bounded().control_bytes {
        cap.min(limits.control_bytes)
    } else {
        cap
    }
}

/// Report the same measured charge before host allocation and during library admission.
#[must_use]
pub fn input_refusal(observed: u64, ceiling: u64) -> Error {
    let budget = "diagram_input_bytes";
    Error::limit(format!(
        "diagram source: budget {budget}, observed {observed}, ceiling {ceiling} bytes. Reduce the input or use --capacity large (up to 16 MiB)."
    )).with_refusal(regen_core::LimitRefusal {
        budget, what: "diagram source", observed, ceiling,
        unit: regen_core::Quantity::Bytes, exact: true, for_record: false,
    }).in_phase(DiagnosticPhase::Input)
}

fn bounded_document<'a>(
    bytes: &'a [u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Document<'a>> {
    let cap = input_maximum(limits);
    if bytes.is_empty() {
        return Err(invalid(
            "diagram_source_empty",
            "supply a nonempty JSON diagram source",
        ));
    }
    let observed = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if observed > cap {
        return Err(input_refusal(observed, cap));
    }
    Document::parse_with_cancel(bytes, limits, cancel)
}

fn parse_bounded_json(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Value> {
    bounded_document(bytes, limits, cancel)?;
    serde_json::from_slice(bytes)
        .map_err(|err| invalid("diagram_source_json", format!("invalid JSON input: {err}")))
}

/// Keep the final slot for an aggregate only if the population exceeds the view.
fn with_overflow<T>(items: &[T], slots: usize) -> (&[T], &[T]) {
    if items.len() > slots {
        items
            .split_at_checked(slots.saturating_sub(1))
            .unwrap_or((items, &[]))
    } else {
        (items, &[])
    }
}

fn sanitize_text(text: &str, max_chars: usize, fallback: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in text.chars() {
        if ch.is_control() && ch != '\n' && ch != '\t' {
            continue;
        }
        if count >= max_chars {
            break;
        }
        out.push(ch);
        count += 1;
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn portable_label(text: &str, max_chars: usize, fallback: &str) -> String {
    let expanded = text.replace("->", " to ");
    let mut cleaned = String::with_capacity(expanded.len().min(max_chars));
    let mut prev: Option<char> = None;
    for raw in expanded.chars() {
        let ch = if raw.is_alphanumeric() || matches!(raw, ' ' | '.' | ',' | '?' | '-' | '_') {
            raw
        } else {
            ' '
        };
        if matches!(ch, ' ' | '-' | '_' | '.') && prev == Some(ch) {
            continue;
        }
        if ch == ' ' && cleaned.is_empty() {
            continue;
        }
        cleaned.push(ch);
        prev = Some(ch);
    }
    let trimmed = cleaned.trim_matches(' ');
    let safe = if [
        "direction TB",
        "direction TD",
        "direction BT",
        "direction LR",
        "direction RL",
    ]
    .iter()
    .any(|pat| {
        trimmed
            .to_ascii_lowercase()
            .contains(&pat.to_ascii_lowercase())
    }) {
        trimmed
            .replace("direction ", "dir ")
            .replace("Direction ", "Dir ")
    } else {
        trimmed.to_owned()
    };
    let mut out = String::new();
    for (i, ch) in safe.chars().enumerate() {
        if i >= max_chars {
            break;
        }
        out.push(ch);
    }
    let final_str = out.trim_matches(' ');
    if final_str.is_empty() {
        fallback.to_owned()
    } else {
        final_str.to_owned()
    }
}

fn clip_edge(text: &str) -> String {
    portable_label(text, 14, "flow")
}

fn clip_title(text: &str) -> String {
    sanitize_text(text, 60, "Diagram")
}

fn clip_label(text: &str) -> String {
    portable_label(text, 80, "Item")
}

fn clip_tech(text: &str) -> String {
    sanitize_text(text, 160, "")
}

fn clip_desc(text: &str) -> String {
    sanitize_text(text, 3900, "Details omitted.")
}

fn safe_id(prefix: &str, raw: &str, index: usize) -> String {
    let mut out = String::with_capacity(32);
    out.push_str(prefix);
    if !prefix.is_empty() && !prefix.ends_with('-') {
        out.push('-');
    }
    let mut last_dash = false;
    for ch in raw.chars() {
        if out.len() >= 48 {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.ends_with('-') {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() || out == prefix.trim_end_matches('-') {
        let _ = write!(out, "{prefix}-{index}");
    } else {
        let _ = write!(out, "-{index}");
    }
    if out.len() > 64 {
        out.truncate(64);
    }
    out
}

fn short_sha(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{} B ({:.1} KiB)", bytes, bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn format_construct_label(profile: Option<&str>, media_type: &str) -> (&'static str, &'static str) {
    let p = profile.unwrap_or("");
    match p {
        "workload.compose" | "workload-compose-v2" => ("Compose YAML", "Compose service"),
        "workload.k8s" | "workload-k8s-v2" => ("Kubernetes YAML", "Deployment + Service"),
        "workload.pod" | "workload-pod-v2" => ("Kubernetes Pod JSON", "v1 Pod container"),
        "workload.nixos" | "workload-nixos-v2" => ("NixOS OCI JSON", "oci-containers entry"),
        "workload.quadlet" | "workload-quadlet-v2" => {
            ("Podman Quadlet", "Quadlet [Container] unit")
        }
        "workload.ansible" | "workload-ansible-v2" => ("Ansible playbook", "podman_container task"),
        "workload.terraform" | "workload-terraform-v2" => {
            ("Terraform HCL2", "docker_container resource")
        }
        "workload.puppet" | "workload-puppet-v2" => {
            ("Puppet 8 manifest", "podman::container resource")
        }
        "workload.chef" | "workload-chef-v2" => ("Chef Infra recipe", "docker_container resource"),
        "workload.salt" | "workload-salt-v2" => ("SaltStack SLS", "docker_container.running state"),
        _ if p.contains("asciidoc") => ("AsciiDoc", "section / block"),
        _ if p.contains("reqif") => ("ReqIF XML", "SPEC-OBJECT / specification"),
        _ if p.contains("sysml") => ("SysML v2", "requirement / element"),
        _ if p.contains("needs") || p.contains("rst") => ("Sphinx-Needs / reST", "need directive"),
        _ if p.contains("toml") => ("TOML", "table / key"),
        _ if p.contains("yaml") => ("YAML", "mapping / sequence"),
        _ if p.contains("jsonl") => ("JSON Lines", "record sequence"),
        _ if p.contains("csv") => ("CSV table", "header / rows"),
        _ if p.contains("sql") => ("SQL dump", "table / statements"),
        _ if p.contains("json") => ("JSON", "object / member"),
        _ if p.contains("xhtml") || p.contains("xml") => ("XML / XHTML", "element subtree"),
        _ if p.contains("html") => ("HTML", "document section"),
        _ if p.contains("commonmark") || p.contains("markdown") => ("Markdown", "section / block"),
        _ => match media_type {
            "application/yaml" => ("YAML", "document section"),
            "application/json" => ("JSON", "object / member"),
            "text/html" => ("HTML", "document section"),
            "text/markdown" => ("Markdown", "section"),
            _ => ("Structured artifact", "structural section"),
        },
    }
}

fn make_node(
    id: String,
    label: String,
    technical: String,
    description: String,
    role: Role,
    group: Option<String>,
    focal: bool,
    child: Option<String>,
) -> Node {
    Node {
        id,
        label: clip_label(&label),
        description: clip_desc(&description),
        technical: clip_tech(&technical),
        focal,
        weight: None,
        child,
        group,
        stage: None,
        data: NodeData::Component { role },
        notes: Vec::new(),
        metadata: palette::Metadata::default(),
    }
}

fn make_edge(
    id: String,
    from: String,
    to: String,
    label: &str,
    description: String,
    relation: Relation,
) -> Edge {
    Edge {
        label: clip_edge(label),
        description: clip_desc(&description),
        relation,
        ..empty_flow(id, from, to)
    }
}

fn empty_flow(id: String, from: String, to: String) -> Edge {
    Edge {
        id,
        from,
        to,
        label: String::new(),
        description: String::new(),
        relation: Relation::Flow,
        optional: false,
        defeated: false,
        claim_point: None,
        from_field: None,
        to_field: None,
        multiplicity: None,
        on_delete: None,
        message_kind: None,
        activate: false,
        deactivate: false,
        quantity: None,
        before: None,
        after: None,
        notes: Vec::new(),
        metadata: palette::Metadata::default(),
    }
}

fn make_group(id: &str, label: &str, description: &str) -> Group {
    Group {
        id: id.to_owned(),
        label: sanitize_text(label, 60, "Group"),
        description: sanitize_text(description, 1024, ""),
    }
}

/// Optional enrichment parsed from a `critx.workload-review/2` receipt alongside a trace.
struct WorkloadEnrichment<'a> {
    decision: &'a str,
    preserved: usize,
    reconstructed: usize,
    context_only: usize,
    blocked: usize,
    secret_screen_passed: bool,
    readback_equal: bool,
    port_conflicts: usize,
    mount_conflicts: usize,
    supplement_name: Option<&'a str>,
}

impl<'a> WorkloadEnrichment<'a> {
    fn from_receipt(val: &'a Value) -> Option<Self> {
        let fmt = val.get("format").and_then(Value::as_str);
        if fmt != Some("critx.workload-review/2") {
            return None;
        }
        let count_ptr = |ptr: &str| {
            val.pointer(ptr)
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        };
        Some(Self {
            decision: val
                .get("decision")
                .and_then(Value::as_str)
                .unwrap_or("projection-only-review"),
            preserved: count_ptr("/dispositions/preserved"),
            reconstructed: count_ptr("/dispositions/reconstructed"),
            context_only: count_ptr("/dispositions/context_only"),
            blocked: count_ptr("/dispositions/blocked"),
            secret_screen_passed: val
                .pointer("/checks/secret_screen_passed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            readback_equal: val
                .pointer("/checks/readback_equal")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            port_conflicts: count_ptr("/checks/port_conflicts"),
            mount_conflicts: count_ptr("/checks/mount_conflicts"),
            supplement_name: val.pointer("/supplement/name").and_then(Value::as_str),
        })
    }
}

struct TraceLayerRef<'a> {
    id: &'a str,
    label: &'a str,
    role: &'a str,
    profile: Option<&'a str>,
    media_type: &'a str,
    bytes: u64,
    sha256: &'a str,
    universe: &'a str,
    unit: &'a str,
    total_elements: u64,
    listed_elements: u64,
    groups: &'a [Value],
    elements: &'a [Value],
}

struct TraceStepRef<'a> {
    id: &'a str,
    label: &'a str,
    disposition: &'a str,
    sources: Vec<&'a str>,
    target: Option<&'a str>,
    adapter: &'a str,
    scope_universe: &'a str,
    scope_measured: u64,
    scope_outside: u64,
    rules: &'a [Value],
    links: &'a [Value],
    total_links: u64,
    ends: &'a [Value],
    starts: &'a [Value],
    carried: u64,
    ended: u64,
    started: u64,
}

fn parse_trace_layers<'a>(
    root: &'a Value,
    steps: &[TraceStepRef<'_>],
) -> Result<Vec<TraceLayerRef<'a>>> {
    let arr = root
        .get("layers")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty() && a.len() <= 16)
        .ok_or_else(|| {
            invalid(
                "diagram_trace_layers",
                "element trace must declare 1 to 16 layers",
            )
        })?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("diagram_trace_layers", "layer missing id"))?;
        let label = item.get("label").and_then(Value::as_str).unwrap_or(id);
        let role = match item.get("role") {
            Some(role) => role
                .as_str()
                .ok_or_else(|| invalid("diagram_trace_layers", "layer role must be a string"))?,
            None if !steps.iter().any(|step| step.target == Some(id)) => "source",
            None if steps.iter().any(|step| step.sources.contains(&id)) => "intermediate",
            None => "target",
        };
        let artifact = item
            .get("artifact")
            .and_then(Value::as_object)
            .ok_or_else(|| invalid("diagram_trace_layers", "layer missing artifact"))?;
        let media_type = artifact
            .get("media_type")
            .and_then(Value::as_str)
            .unwrap_or("application/octet-stream");
        let profile = artifact.get("profile").and_then(Value::as_str);
        let bytes = artifact.get("bytes").and_then(Value::as_u64).unwrap_or(0);
        let sha256 = artifact.get("sha256").and_then(Value::as_str).unwrap_or("");
        let universe = item
            .get("universe")
            .and_then(Value::as_str)
            .unwrap_or("typed_values");
        let unit = item
            .get("unit")
            .and_then(Value::as_str)
            .unwrap_or("elements");
        let total_elements = item
            .pointer("/totals/elements")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let listed_elements = item
            .pointer("/totals/listed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let groups = item
            .get("groups")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let elements = item
            .get("elements")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        out.push(TraceLayerRef {
            id,
            label,
            role,
            profile,
            media_type,
            bytes,
            sha256,
            universe,
            unit,
            total_elements,
            listed_elements,
            groups,
            elements,
        });
    }
    Ok(out)
}

fn parse_trace_steps(root: &Value) -> Result<Vec<TraceStepRef<'_>>> {
    let arr = root
        .get("steps")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty() && a.len() <= 16)
        .ok_or_else(|| {
            invalid(
                "diagram_trace_steps",
                "element trace must declare 1 to 16 steps",
            )
        })?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("diagram_trace_steps", "step missing id"))?;
        let label = item.get("label").and_then(Value::as_str).unwrap_or(id);
        let disposition = item
            .get("disposition")
            .and_then(Value::as_str)
            .unwrap_or("completed");
        let sources: Vec<&str> = item
            .get("sources")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let target = item.get("target").and_then(Value::as_str);
        let adapter = item
            .get("adapter")
            .and_then(Value::as_str)
            .unwrap_or("adapter");
        let scope_universe = item
            .pointer("/scope/universe")
            .and_then(Value::as_str)
            .unwrap_or("typed_values");
        let scope_measured = item
            .pointer("/scope/measured")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let scope_outside = item
            .pointer("/scope/outside")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let rules = item
            .get("rules")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let links = item
            .get("links")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let ends = item
            .get("ends")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let starts = item
            .get("starts")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let carried = item
            .pointer("/totals/carried")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let ended = item
            .pointer("/totals/ended")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let started = item
            .pointer("/totals/started")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        out.push(TraceStepRef {
            id,
            label,
            disposition,
            sources,
            target,
            adapter,
            scope_universe,
            scope_measured,
            scope_outside,
            rules,
            links,
            total_links: item
                .pointer("/totals/links")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .max(links.len() as u64),
            ends,
            starts,
            carried,
            ended,
            started,
        });
    }
    Ok(out)
}

/// Structural bucket derived either from explicit `layer.groups` or top-level element addresses/kinds.
struct StructuralBucket {
    id_slug: String,
    label: String,
    kind_label: String,
    element_indices: Vec<usize>,
    total_count: u64,
    span_range: Option<(u64, u64)>,
    sample_fields: Vec<String>,
}

fn element_span(el: &Value) -> Option<(u64, u64)> {
    let start = el.pointer("/span/start").and_then(Value::as_u64)?;
    let end = el.pointer("/span/end").and_then(Value::as_u64)?;
    (start < end).then_some((start, end))
}

fn bucket_top_address(address: &str, kind: &str) -> String {
    let trimmed = address.trim_start_matches('/');
    if trimmed.is_empty() {
        return kind.to_owned();
    }
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts.first() == Some(&"services") && parts.len() >= 2 {
        return format!("service: {}", parts.get(1).copied().unwrap_or("default"));
    }
    parts
        .first()
        .map(|s| (*s).to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| kind.to_owned())
}

// Assign descendants to roots iteratively. Group indices need not be parent-first.
fn group_members(layer: &TraceLayerRef<'_>) -> Result<BTreeMap<usize, Vec<usize>>> {
    let bad = || {
        invalid(
            "diagram_trace_groups",
            "invalid trace group reference or parent cycle",
        )
    };
    let index = |value: &Value| {
        value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(bad)
    };
    let mut children = vec![Vec::new(); layer.groups.len()];
    let mut pending = Vec::new();
    let mut members = BTreeMap::new();
    for (i, group) in layer.groups.iter().enumerate() {
        if let Some(parent) = group.get("parent").filter(|p| !p.is_null()) {
            children.get_mut(index(parent)?).ok_or_else(bad)?.push(i);
        } else {
            pending.push((i, i));
            members.insert(i, Vec::new());
        }
    }
    let mut roots = vec![None; layer.groups.len()];
    while let Some((group, root)) = pending.pop() {
        *roots.get_mut(group).ok_or_else(bad)? = Some(root);
        pending.extend(
            children
                .get(group)
                .ok_or_else(bad)?
                .iter()
                .map(|&child| (child, root)),
        );
    }
    if roots.iter().any(Option::is_none) {
        return Err(bad());
    }
    for (i, el) in layer.elements.iter().enumerate() {
        if let Some(group) = el.get("group").filter(|g| !g.is_null()) {
            let root = roots
                .get(index(group)?)
                .copied()
                .flatten()
                .ok_or_else(bad)?;
            members.get_mut(&root).ok_or_else(bad)?.push(i);
        }
    }
    // A document element owns the outermost group and has no enclosing group.
    for (&root, indices) in &mut members {
        if let Some(owner) = layer
            .groups
            .get(root)
            .and_then(|g| g.get("element"))
            .filter(|e| !e.is_null())
        {
            let i = index(owner)?;
            if layer
                .elements
                .get(i)
                .ok_or_else(bad)?
                .get("group")
                .is_none_or(Value::is_null)
            {
                indices.push(i);
            }
        }
    }
    Ok(members)
}

fn derive_buckets(layer: &TraceLayerRef<'_>) -> Result<Vec<StructuralBucket>> {
    let (_, default_construct) = format_construct_label(layer.profile, layer.media_type);
    if !layer.groups.is_empty() {
        let mut buckets = Vec::new();
        for (root, indices) in group_members(layer)? {
            let Some(grp) = layer.groups.get(root) else {
                continue;
            };
            let label = grp.get("label").and_then(Value::as_str).unwrap_or("group");
            let kind = grp
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or(default_construct);
            let mut bucket = structural_bucket(
                layer,
                label.to_owned(),
                indices,
                format!("{default_construct} ({kind})"),
            );
            bucket.total_count = grp
                .get("elements")
                .and_then(Value::as_u64)
                .unwrap_or(bucket.total_count);
            buckets.push(bucket);
        }
        return Ok(buckets);
    }

    // Derive deterministic structural buckets from flat element addresses / kinds.
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (ei, el) in layer.elements.iter().enumerate() {
        let addr = el.get("address").and_then(Value::as_str).unwrap_or("");
        let kind = el.get("kind").and_then(Value::as_str).unwrap_or("value");
        let role = el.get("role").and_then(Value::as_str).unwrap_or("value");
        if role == "document" && layer.elements.len() > 1 {
            continue;
        }
        let key = bucket_top_address(addr, kind);
        grouped.entry(key).or_default().push(ei);
    }
    if grouped.is_empty() {
        return Ok(vec![StructuralBucket {
            id_slug: "root".to_owned(),
            label: layer.label.to_owned(),
            kind_label: default_construct.to_owned(),
            element_indices: (0..layer.elements.len()).collect(),
            total_count: layer.total_elements.max(layer.elements.len() as u64),
            span_range: None,
            sample_fields: Vec::new(),
        }]);
    }
    Ok(grouped
        .into_iter()
        .map(|(name, indices)| {
            structural_bucket(layer, name, indices, default_construct.to_owned())
        })
        .collect())
}

fn structural_bucket(
    layer: &TraceLayerRef<'_>,
    name: String,
    indices: Vec<usize>,
    kind_label: String,
) -> StructuralBucket {
    let mut span_min: Option<u64> = None;
    let mut span_max: Option<u64> = None;
    let mut samples = Vec::new();
    for &ei in &indices {
        if let Some(el) = layer.elements.get(ei) {
            if let Some((s, e)) = element_span(el) {
                span_min = Some(span_min.map_or(s, |cur| cur.min(s)));
                span_max = Some(span_max.map_or(e, |cur| cur.max(e)));
            }
            if samples.len() < 8 {
                let lbl = el
                    .get("label")
                    .and_then(Value::as_str)
                    .or_else(|| el.get("address").and_then(Value::as_str))
                    .unwrap_or("item");
                if let Some((s, e)) = element_span(el) {
                    samples.push(format!("{lbl} [{s},{e})"));
                } else {
                    samples.push(lbl.to_owned());
                }
            }
        }
    }
    let total_count = indices.len() as u64;
    StructuralBucket {
        id_slug: name.clone(),
        label: name,
        kind_label,
        element_indices: indices,
        total_count,
        span_range: span_min.zip(span_max),
        sample_fields: samples,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: assembles bounded per-step transformation rule and check breakdown view"
)]
fn build_step_view(
    step_idx: usize,
    step: &TraceStepRef<'_>,
    layers_by_id: &BTreeMap<&str, &TraceLayerRef<'_>>,
    workload: Option<&WorkloadEnrichment<'_>>,
) -> View {
    let view_id = safe_id("step", step.id, step_idx);
    let src_layer = step
        .sources
        .first()
        .and_then(|id| layers_by_id.get(id).copied());
    let tgt_layer = step.target.and_then(|id| layers_by_id.get(id).copied());
    let src_name = src_layer.map_or("Source", |l| l.label);
    let tgt_name = tgt_layer.map_or("No output", |l| l.label);

    let mut nodes = Vec::new();
    let mut edges = Vec::new();

    // 1. Input scope node
    let mut scope_desc = format!(
        "Input artifact: {src_name}; measured {} units in universe {} ({} outside scope).",
        step.scope_measured, step.scope_universe, step.scope_outside
    );
    if let Some(wl) = workload {
        let _ = write!(
            scope_desc,
            " Secret screen passed: {}; decision: {}.",
            wl.secret_screen_passed, wl.decision
        );
    }
    nodes.push(make_node(
        "in-scope".to_owned(),
        format!("Input: {src_name}"),
        format!("{} measured ({})", step.scope_measured, step.scope_universe),
        scope_desc,
        Role::Input,
        Some("scope".to_owned()),
        false,
        None,
    ));

    // 2. Rules & checks (max 5 nodes in middle column so total <= 9 nodes and <= 12 edges!)
    let mut fired_rules: Vec<(usize, &Value, u64)> = step
        .rules
        .iter()
        .enumerate()
        .map(|(i, r)| (i, r, r.get("count").and_then(Value::as_u64).unwrap_or(0)))
        .filter(|(_, _, count)| *count > 0)
        .collect();
    if fired_rules.is_empty() {
        for (i, r) in step.rules.iter().enumerate().take(4) {
            fired_rules.push((i, r, 0));
        }
    }
    let reserve_gate = usize::from(workload.is_some());
    let max_rule_slots = 5usize.saturating_sub(reserve_gate);
    let (direct_rules, overflow_rules) = with_overflow(&fired_rules, max_rule_slots);

    let mut rule_node_ids = Vec::new();
    for (slot, &(r_idx, rule, count)) in direct_rules.iter().enumerate() {
        let rlabel = rule
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("Transformation rule");
        let effect = rule
            .get("effect")
            .and_then(Value::as_str)
            .unwrap_or("mapped");
        let basis = rule.get("basis").and_then(Value::as_str).unwrap_or("table");
        let src_kind = rule
            .get("source_kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        let tgt_kind = rule
            .get("target_kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        let when = rule.get("when").and_then(Value::as_str).unwrap_or("");
        let code = rule.get("code").and_then(Value::as_str).unwrap_or("");
        let detail = rule.get("detail").and_then(Value::as_str).unwrap_or("");

        let mut desc = format!(
            "Rule {r_idx}: {rlabel}; effect: {effect}; basis: {basis}; fired on {count} unit(s)."
        );
        if !src_kind.is_empty() || !tgt_kind.is_empty() {
            let _ = write!(desc, " Mapping: {src_kind} -> {tgt_kind}.");
        }
        if !when.is_empty() {
            let _ = write!(desc, " Condition: {when}.");
        }
        if !code.is_empty() {
            let _ = write!(desc, " Code: {code}.");
        }
        if !detail.is_empty() {
            let _ = write!(desc, " {detail}");
        }

        let role = if matches!(effect, "excluded" | "refused") {
            Role::Boundary
        } else {
            Role::Backend
        };
        let nid = format!("rule-{slot}");
        nodes.push(make_node(
            nid.clone(),
            rlabel.to_owned(),
            format!("{effect}; {count} units"),
            desc,
            role,
            Some("rules".to_owned()),
            slot < 2,
            None,
        ));
        rule_node_ids.push((nid, count, effect));
    }

    if !overflow_rules.is_empty() {
        let total_overflow: u64 = overflow_rules.iter().map(|(_, _, c)| *c).sum();
        let names: Vec<String> = overflow_rules
            .iter()
            .take(12)
            .map(|(_, r, c)| {
                let lbl = r.get("label").and_then(Value::as_str).unwrap_or("rule");
                format!("{lbl} ({c})")
            })
            .collect();
        let nid = "rule-more".to_owned();
        nodes.push(make_node(
            nid.clone(),
            format!("Additional rules (+{})", overflow_rules.len()),
            format!(
                "{total_overflow} units across {} rules",
                overflow_rules.len()
            ),
            format!(
                "Aggregated {} remaining fired rules totaling {total_overflow} units: {}.",
                overflow_rules.len(),
                names.join("; ")
            ),
            Role::Backend,
            Some("rules".to_owned()),
            false,
            None,
        ));
        rule_node_ids.push((nid, total_overflow, "mapped"));
    }

    if let Some(wl) = workload {
        let nid = "gate-readback".to_owned();
        let desc = format!(
            "Offline verification gate: secret_screen_passed={}, readback_equal={}, port_conflicts={}, mount_conflicts={}. Dispositions: {} preserved, {} reconstructed, {} context-only, {} blocked.",
            wl.secret_screen_passed,
            wl.readback_equal,
            wl.port_conflicts,
            wl.mount_conflicts,
            wl.preserved,
            wl.reconstructed,
            wl.context_only,
            wl.blocked
        );
        nodes.push(make_node(
            nid.clone(),
            "Readback and conflict gate".to_owned(),
            format!(
                "{}p/{}r/{}b; readback={}",
                wl.preserved, wl.reconstructed, wl.blocked, wl.readback_equal
            ),
            desc,
            Role::Boundary,
            Some("rules".to_owned()),
            false,
            None,
        ));
        rule_node_ids.push((nid, step.carried, "verified"));
    }

    // 3. Target outcome node
    let mut out_desc = format!(
        "Target artifact: {tgt_name}; disposition: {}; {} carried, {} ended, {} started.",
        step.disposition, step.carried, step.ended, step.started
    );
    if !step.ends.is_empty() {
        let reasons: Vec<String> = step
            .ends
            .iter()
            .take(6)
            .map(|end| {
                let st = end.get("state").and_then(Value::as_str).unwrap_or("ended");
                let rsn = end.get("reason").and_then(Value::as_str).unwrap_or("");
                if rsn.is_empty() {
                    st.to_owned()
                } else {
                    format!("{st}: {rsn}")
                }
            })
            .collect();
        let _ = write!(out_desc, " Ended items: {}.", reasons.join("; "));
    }
    if !step.starts.is_empty() {
        let _ = write!(
            out_desc,
            " Synthesized target items: {}.",
            step.starts.len()
        );
    }
    nodes.push(make_node(
        "outcome".to_owned(),
        format!("Outcome: {tgt_name}"),
        format!("{} carried; {} ended", step.carried, step.ended),
        out_desc,
        if tgt_layer.is_some() {
            Role::Store
        } else {
            Role::Boundary
        },
        Some("outcome".to_owned()),
        false,
        None,
    ));

    // Edges: in-scope -> each rule -> outcome (strictly <= 10 edges <= 12).
    for (idx, (rid, count, effect)) in rule_node_ids.iter().enumerate() {
        edges.push(make_edge(
            format!("e-in-{idx}"),
            "in-scope".to_owned(),
            rid.clone(),
            "checks",
            format!("Evaluates input elements under {rid}."),
            Relation::Flow,
        ));
        let lbl = if *effect == "verified" {
            "verified".to_owned()
        } else {
            format!("{count} {effect}")
        };
        edges.push(make_edge(
            format!("e-out-{idx}"),
            rid.clone(),
            "outcome".to_owned(),
            &lbl,
            format!("{count} unit(s) resolved via {rid} ({effect})."),
            Relation::Flow,
        ));
    }

    let groups = vec![
        make_group("scope", "Input scope", "Measured source artifact scope"),
        make_group(
            "rules",
            "Transformation rules and checks",
            "Fired rules, reconstructions, and verification gates",
        ),
        make_group(
            "outcome",
            "Target outcome",
            "Carried values and declared losses",
        ),
    ];
    let notes = vec![sanitize_text(
        &format!(
            "Adapter: {}; disposition: {}; {} links carried, {} ended, {} started.",
            step.adapter, step.disposition, step.carried, step.ended, step.started
        ),
        1024,
        "Step summary.",
    )];

    View {
        id: view_id,
        title: clip_title(&format!("Step: {} ({src_name} to {tgt_name})", step.label)),
        description: clip_desc(&format!(
            "Detailed rule and check decomposition for step {} ({}) transforming {src_name} to {tgt_name}.",
            step.id, step.adapter
        )),
        size: Size::Fit,
        layout: Layout::Architecture {
            groups,
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes,
    }
}

/// Build a Tier-3 cross-format field & byte-span mapping view for one structural bucket.
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: constructs bounded source-field -> rule -> target-field mapping view with exact UTF-8 byte spans"
)]
fn build_field_mapping_view(
    view_id: String,
    bucket: &StructuralBucket,
    src_layer: &TraceLayerRef<'_>,
    step: &TraceStepRef<'_>,
    tgt_layer: &TraceLayerRef<'_>,
) -> Option<View> {
    let bucket_set: BTreeSet<usize> = bucket.element_indices.iter().copied().collect();
    if bucket_set.is_empty() {
        return None;
    }

    // Collect links and ends originating from elements in this structural bucket.
    struct MappedField<'a> {
        scalar: bool,
        src_label: &'a str,
        src_span: Option<(u64, u64)>,
        src_val: &'a str,
        tgt_label: &'a str,
        tgt_span: Option<(u64, u64)>,
        tgt_val: &'a str,
        rule_label: &'a str,
        reconstructed: bool,
    }
    struct EndedField {
        src_label: String,
        src_span: Option<(u64, u64)>,
        state: String,
        reason: String,
    }

    let mut mapped = Vec::new();
    for link in step.links {
        if link.get("source").and_then(Value::as_u64).unwrap_or(0) != 0 {
            continue;
        }
        let Some(from_u64) = link.get("from").and_then(Value::as_u64) else {
            continue;
        };
        let Ok(from_idx) = usize::try_from(from_u64) else {
            continue;
        };
        if !bucket_set.contains(&from_idx) {
            continue;
        }
        let Some(to_u64) = link.get("to").and_then(Value::as_u64) else {
            continue;
        };
        let Ok(to_idx) = usize::try_from(to_u64) else {
            continue;
        };
        let Some(src_el) = src_layer.elements.get(from_idx) else {
            continue;
        };
        let Some(tgt_el) = tgt_layer.elements.get(to_idx) else {
            continue;
        };
        let rule_idx = link
            .get("rule")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        let rule = step.rules.get(rule_idx);
        let rule_label = rule
            .and_then(|r| r.get("label"))
            .and_then(Value::as_str)
            .unwrap_or("Map field");
        let when = rule
            .and_then(|r| r.get("when"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let reconstructed =
            when.contains("reconstruct") || rule_label.to_ascii_lowercase().contains("reconstruct");
        mapped.push(MappedField {
            scalar: src_el.get("role").and_then(Value::as_str) == Some("value")
                && src_el.get("text").is_some_and(Value::is_string),
            src_label: src_el
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("source field"),
            src_span: element_span(src_el),
            src_val: src_el.get("text").and_then(Value::as_str).unwrap_or(""),
            tgt_label: tgt_el
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("target field"),
            tgt_span: element_span(tgt_el),
            tgt_val: tgt_el.get("text").and_then(Value::as_str).unwrap_or(""),
            rule_label,
            reconstructed,
        });
    }

    let mut ended = Vec::new();
    for end in step.ends {
        if end.get("source").and_then(Value::as_u64).unwrap_or(0) != 0 {
            continue;
        }
        let Some(el_idx) = end
            .get("element")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
        else {
            continue;
        };
        if !bucket_set.contains(&el_idx) {
            continue;
        }
        if let Some(src_el) = src_layer.elements.get(el_idx) {
            ended.push(EndedField {
                src_label: src_el
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("omitted field")
                    .to_owned(),
                src_span: element_span(src_el),
                state: end
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("omitted")
                    .to_owned(),
                reason: end
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("not representable in target")
                    .to_owned(),
            });
        }
    }

    if mapped.is_empty() && ended.is_empty() {
        return None;
    }

    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let span_tag = |sp: Option<(u64, u64)>| match sp {
        Some((s, e)) => format!("bytes {s}..{e}"),
        None => "no byte span".to_owned(),
    };

    // Retain trace order within each class. Three pairs, two rules and a
    // single remainder fit nine nodes. Reserve one pair for omissions.
    mapped.sort_by_key(|field| !field.scalar);
    let max_pairs = if ended.is_empty() { 3 } else { 2 };
    let (shown_mapped, rest_mapped) = mapped.split_at_checked(max_pairs).unwrap_or((&mapped, &[]));

    let has_preserved = mapped.iter().any(|m| !m.reconstructed);
    let has_reconstructed = mapped.iter().any(|m| m.reconstructed);

    let pres_rule_id = "rule-preserve".to_owned();
    let rec_rule_id = "rule-reconstruct".to_owned();
    if has_preserved {
        let pcount = mapped.iter().filter(|m| !m.reconstructed).count();
        nodes.push(make_node(
            pres_rule_id.clone(),
            "Preserve and carry".to_owned(),
            format!("{pcount} field(s)"),
            format!(
                "Direct field preservation under {} ({pcount} fields carried with matching semantics).",
                step.adapter
            ),
            Role::Backend,
            Some("rules".to_owned()),
            true,
            None,
        ));
    }
    if has_reconstructed {
        let rcount = mapped.iter().filter(|m| m.reconstructed).count();
        nodes.push(make_node(
            rec_rule_id.clone(),
            "Reconstruct for target".to_owned(),
            format!("{rcount} field(s)"),
            format!(
                "Target-schema reconstruction under {} ({rcount} fields reshaped into target constructs).",
                step.adapter
            ),
            Role::Backend,
            Some("rules".to_owned()),
            true,
            None,
        ));
    }

    for (i, item) in shown_mapped.iter().enumerate() {
        let sid = format!("src-{i}");
        let tid = format!("tgt-{i}");
        let rid = if item.reconstructed && has_reconstructed {
            &rec_rule_id
        } else {
            &pres_rule_id
        };
        nodes.push(make_node(
            sid.clone(),
            item.src_label.to_owned(),
            if item.scalar {
                format!("{}  {}", span_tag(item.src_span), item.src_val)
            } else {
                span_tag(item.src_span)
            },
            format!(
                "Source field {} ({}) value: {}.",
                item.src_label,
                span_tag(item.src_span),
                item.src_val
            ),
            Role::Input,
            Some("source".to_owned()),
            false,
            None,
        ));
        nodes.push(make_node(
            tid.clone(),
            item.tgt_label.to_owned(),
            if item.scalar {
                format!("{}  {}", span_tag(item.tgt_span), item.tgt_val)
            } else {
                span_tag(item.tgt_span)
            },
            format!(
                "Target field {} ({}) value: {}. Rule: {}.",
                item.tgt_label,
                span_tag(item.tgt_span),
                item.tgt_val,
                item.rule_label
            ),
            Role::Store,
            Some("target".to_owned()),
            false,
            None,
        ));
        edges.push(make_edge(
            format!("es-{i}"),
            sid,
            rid.clone(),
            "reads",
            format!("Reads {} ({}).", item.src_label, span_tag(item.src_span)),
            Relation::Flow,
        ));
        edges.push(make_edge(
            format!("et-{i}"),
            rid.clone(),
            tid,
            if item.reconstructed {
                "reshapes"
            } else {
                "carries"
            },
            format!("Writes {} ({}).", item.tgt_label, span_tag(item.tgt_span)),
            Relation::Flow,
        ));
    }

    if !rest_mapped.is_empty() {
        let details = rest_mapped
            .iter()
            .take(14)
            .map(|m| {
                format!(
                    "{} ({}) to {} ({})",
                    m.src_label,
                    span_tag(m.src_span),
                    m.tgt_label,
                    span_tag(m.tgt_span)
                )
            })
            .collect::<Vec<_>>();
        nodes.push(make_node(
            "src-rest".to_owned(),
            format!("{} more links", rest_mapped.len()),
            format!("{} of {} displayed", shown_mapped.len(), mapped.len()),
            format!(
                "Additional links (first {}): {}.",
                details.len(),
                details.join("; ")
            ),
            Role::Optional,
            Some("source".to_owned()),
            false,
            None,
        ));
    }

    if !ended.is_empty() && nodes.len() + 2 <= 9 && edges.len() + 1 <= 12 {
        let details: Vec<String> = ended
            .iter()
            .take(8)
            .map(|e| {
                format!(
                    "{} ({}; {}: {})",
                    e.src_label,
                    span_tag(e.src_span),
                    e.state,
                    e.reason
                )
            })
            .collect();
        nodes.push(make_node(
            "src-ended".to_owned(),
            format!("Ended source fields ({})", ended.len()),
            "declared loss / omitted".to_owned(),
            format!(
                "Source fields not carried to target: {}.",
                details.join("; ")
            ),
            Role::Input,
            Some("source".to_owned()),
            false,
            None,
        ));
        nodes.push(make_node(
            "tgt-ended".to_owned(),
            "Declared omission boundary".to_owned(),
            format!("{} ended", ended.len()),
            format!(
                "Fields stopped before target emission: {}.",
                details.join("; ")
            ),
            Role::Boundary,
            Some("target".to_owned()),
            false,
            None,
        ));
        edges.push(make_edge(
            "e-ended".to_owned(),
            "src-ended".to_owned(),
            "tgt-ended".to_owned(),
            "omitted",
            "Declared omission or target-unsupported boundary.".to_owned(),
            Relation::Dependency,
        ));
    }

    let mut groups = vec![make_group("source", "Source fields", src_layer.label)];
    if !mapped.is_empty() {
        groups.push(make_group("rules", "Transformation rules", step.adapter));
    }
    groups.push(make_group("target", "Target fields", tgt_layer.label));
    let mut mapping_notes = vec![
        format!(
            "Source trace links in this section: {} displayed, {} undisplayed ({} total).",
            shown_mapped.len(),
            rest_mapped.len(),
            mapped.len()
        ),
        sanitize_text(
            &format!(
                "Cross-format field mapping for {} ({} mapped, {} ended) from {} to {}.",
                bucket.label,
                mapped.len(),
                ended.len(),
                src_layer.label,
                tgt_layer.label
            ),
            1024,
            "Field mapping.",
        ),
    ];
    if step.total_links > mapped.len() as u64 {
        mapping_notes.push(format!(
            "Source trace links across the step: {} displayed here, {} undisplayed ({} total).",
            shown_mapped.len(),
            step.total_links - shown_mapped.len() as u64,
            step.total_links
        ));
    }
    for field in shown_mapped {
        if let (Some((a, b)), Some((c, d))) = (field.src_span, field.tgt_span) {
            mapping_notes.push(sanitize_text(
                &format!(
                    "UTF-8 [{a},{b}) -> [{c},{d}): {} to {}.",
                    field.src_label, field.tgt_label
                ),
                1024,
                "Field byte ranges",
            ));
        }
    }

    Some(View {
        id: view_id,
        title: clip_title(&format!(
            "Fields: {} ({} to {})",
            bucket.label, src_layer.label, tgt_layer.label
        )),
        description: clip_desc(&format!(
            "UTF-8 byte-span field mappings for {} from {} to {} under {}.",
            bucket.label, src_layer.label, tgt_layer.label, step.adapter
        )),
        size: Size::Fit,
        layout: Layout::Architecture {
            groups,
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes: mapping_notes,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: builds artifact structural anatomy view plus optional Tier-3 field-mapping child views within 32-view budget"
)]
fn build_artifact_view(
    layer_idx: usize,
    layer: &TraceLayerRef<'_>,
    depth: TransformationDepth,
    outgoing_step: Option<(&TraceStepRef<'_>, &TraceLayerRef<'_>)>,
    remaining_view_budget: &mut usize,
) -> Result<(View, Vec<View>)> {
    let view_id = safe_id("artifact", layer.id, layer_idx);
    let (format_name, construct_name) = format_construct_label(layer.profile, layer.media_type);
    let buckets = derive_buckets(layer)?;

    let (shown_buckets, overflow_buckets) = with_overflow(&buckets, MAX_GROUPS_PER_VIEW);

    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut child_views = Vec::new();

    let root_role = if layer.role == "target" {
        Role::Store
    } else {
        Role::Input
    };
    nodes.push(make_node(
        "root".to_owned(),
        format!("{} ({format_name})", layer.label),
        format!("{}; {} {}", format_bytes(layer.bytes), layer.total_elements, layer.unit),
        format!(
            "Artifact ID: {}; format: {format_name} ({}); SHA-256: {}; universe: {}; {} total elements ({} listed) across {} structural section(s).",
            layer.id,
            layer.media_type,
            short_sha(layer.sha256),
            layer.universe,
            layer.total_elements,
            layer.listed_elements,
            buckets.len()
        ),
        root_role,
        Some("artifact".to_owned()),
        true,
        None,
    ));

    for (bi, bucket) in shown_buckets.iter().enumerate() {
        let nid = format!("sec-{bi}");
        let mut child_id = None;
        if depth.include_mappings()
            && *remaining_view_budget > 0
            && let Some((step, tgt_layer)) = outgoing_step
        {
            let map_id = safe_id("map", &format!("{}-{}", layer.id, bucket.id_slug), bi);
            if let Some(map_view) =
                build_field_mapping_view(map_id.clone(), bucket, layer, step, tgt_layer)
            {
                *remaining_view_budget = remaining_view_budget.saturating_sub(1);
                child_views.push(map_view);
                child_id = Some(map_id);
            }
        }
        let span_text = match bucket.span_range {
            Some((s, e)) => format!("bytes {s}..{e}"),
            None => format!("{} elements", bucket.total_count),
        };
        let mut desc = format!(
            "Construct: {}; {} element(s); byte window: {span_text}.",
            bucket.kind_label, bucket.total_count
        );
        if !bucket.sample_fields.is_empty() {
            let _ = write!(desc, " Fields: {}.", bucket.sample_fields.join("; "));
        }
        if child_id.is_some() {
            desc.push_str(" Open child view for cross-format field and byte-span mappings.");
        }
        nodes.push(make_node(
            nid.clone(),
            bucket.label.clone(),
            format!("{construct_name}; {span_text}"),
            desc,
            if layer.role == "target" {
                Role::Store
            } else {
                Role::Backend
            },
            Some("sections".to_owned()),
            false,
            child_id,
        ));
        edges.push(make_edge(
            format!("e-sec-{bi}"),
            "root".to_owned(),
            nid,
            &format!("{} items", bucket.total_count),
            format!(
                "Contains {} ({} elements).",
                bucket.label, bucket.total_count
            ),
            Relation::Reference,
        ));
    }

    if !overflow_buckets.is_empty() {
        let total_more = overflow_buckets
            .iter()
            .fold(0u64, |sum, b| sum.saturating_add(b.total_count));
        let names: Vec<String> = overflow_buckets
            .iter()
            .take(16)
            .map(|b| format!("{} ({})", b.label, b.total_count))
            .collect();
        let nid = "sec-more".to_owned();
        nodes.push(make_node(
            nid.clone(),
            format!("Remaining sections (+{})", overflow_buckets.len()),
            format!(
                "{total_more} elements across {} sections",
                overflow_buckets.len()
            ),
            format!(
                "Aggregated {} additional sections totaling {total_more} elements: {}.",
                overflow_buckets.len(),
                names.join("; ")
            ),
            Role::Optional,
            Some("sections".to_owned()),
            false,
            None,
        ));
        edges.push(make_edge(
            "e-sec-more".to_owned(),
            "root".to_owned(),
            nid,
            &format!("+{} groups", overflow_buckets.len()),
            "Remaining bounded structural sections.".to_owned(),
            Relation::Reference,
        ));
    }

    let groups = vec![
        make_group("artifact", "Artifact", format_name),
        make_group("sections", "Structural anatomy", construct_name),
    ];
    let notes = vec![sanitize_text(
        &format!(
            "{format_name} ({}) SHA-256 {}; {} elements in {}.",
            format_bytes(layer.bytes),
            short_sha(layer.sha256),
            layer.total_elements,
            layer.universe
        ),
        1024,
        "Artifact structure.",
    )];

    let view = View {
        id: view_id,
        title: clip_title(&format!("Structure: {} ({format_name})", layer.label)),
        description: clip_desc(&format!(
            "Internal structural anatomy of {} ({format_name}, {} bytes, {} elements).",
            layer.label, layer.bytes, layer.total_elements
        )),
        size: Size::Fit,
        layout: Layout::Architecture {
            groups,
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes,
    };
    Ok((view, child_views))
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: orchestrates overview, step, artifact structure, and field-mapping view assembly under 32-view budget"
)]
fn build_book_from_trace_value(
    root: &Value,
    workload_receipt: Option<&Value>,
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let format_str = root
        .get("format")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("diagram_trace_format", "missing format field"))?;
    let detected_profile: &'static str = match format_str {
        "regen.element-trace/1" => "regen.element-trace/1",
        "regen.element-trace/2" => "regen.element-trace/2",
        _ => {
            return Err(invalid(
                "diagram_trace_format",
                "expected regen.element-trace/1 or regen.element-trace/2",
            ));
        }
    };
    let steps = parse_trace_steps(root)?;
    let layers = parse_trace_layers(root, &steps)?;
    let enrichment = workload_receipt.and_then(WorkloadEnrichment::from_receipt);

    let layers_by_id: BTreeMap<&str, &TraceLayerRef<'_>> =
        layers.iter().map(|l| (l.id, l)).collect();

    // Select primary overview chain (strictly <= 9 nodes and <= 12 edges).
    // Up to 4 steps + their primary source/target layers (<= 5 layers) = <= 9 nodes.
    let (shown_steps, overflow_steps) = steps.split_at_checked(4).unwrap_or((&steps, &[]));
    let shown_step_count = shown_steps.len();

    let mut overview_layer_ids: Vec<&str> = Vec::new();
    for step in shown_steps {
        if let Some(&src) = step.sources.first()
            && !overview_layer_ids.contains(&src)
        {
            overview_layer_ids.push(src);
        }
        if let Some(tgt) = step.target
            && !overview_layer_ids.contains(&tgt)
        {
            overview_layer_ids.push(tgt);
        }
    }
    // Cap overview layers so overview_layers + shown_steps (+ 1 overflow if needed) <= 9.
    let overflow_slot = usize::from(!overflow_steps.is_empty());
    let max_layers = 9usize.saturating_sub(shown_step_count + overflow_slot);
    if overview_layer_ids.len() > max_layers {
        overview_layer_ids.truncate(max_layers);
    }

    let mut all_views = Vec::new();
    // Reserve slot 0 for overview; remaining budget <= 31 child views.
    let mut step_view_ids: BTreeMap<usize, String> = BTreeMap::new();
    let mut artifact_view_ids: BTreeMap<&str, String> = BTreeMap::new();
    let mut step_views = Vec::new();
    let mut artifact_views = Vec::new();
    let mut map_views = Vec::new();

    let mut remaining = MAX_VIEWS.saturating_sub(1);

    if depth.include_steps() {
        for (si, step) in shown_steps.iter().enumerate() {
            if remaining == 0 {
                break;
            }
            let view = build_step_view(
                si,
                step,
                &layers_by_id,
                if shown_steps.len() == 1 {
                    enrichment.as_ref()
                } else {
                    None
                },
            );
            step_view_ids.insert(si, view.id.clone());
            step_views.push(view);
            remaining = remaining.saturating_sub(1);
        }
    }

    if depth.include_structure() {
        // Reserve budget for every overview artifact view before spending on Tier-3 map views.
        let planned_artifacts = overview_layer_ids.len().min(remaining);
        let mut map_budget = remaining.saturating_sub(planned_artifacts);
        for (li, &lid) in overview_layer_ids.iter().enumerate() {
            if remaining == 0 {
                break;
            }
            let Some(&layer) = layers_by_id.get(lid) else {
                continue;
            };
            let outgoing = shown_steps.iter().find_map(|s| {
                if s.sources.first().copied() == Some(lid) {
                    let tgt = s.target.and_then(|t| layers_by_id.get(t).copied())?;
                    Some((s, tgt))
                } else {
                    None
                }
            });
            let (aview, mut children) =
                build_artifact_view(li, layer, depth, outgoing, &mut map_budget)?;
            remaining = remaining.saturating_sub(1 + children.len());
            artifact_view_ids.insert(lid, aview.id.clone());
            artifact_views.push(aview);
            map_views.append(&mut children);
        }
    }

    // Assemble Overview View (strictly <= 9 nodes, <= 12 edges, <= 2 focal).
    let mut ov_nodes = Vec::new();
    let mut ov_edges = Vec::new();
    let mut node_id_for_layer: BTreeMap<&str, String> = BTreeMap::new();

    let has_intermediates = overview_layer_ids.iter().any(|lid| {
        layers_by_id
            .get(lid)
            .is_some_and(|l| l.role == "intermediate")
    });

    for (li, &lid) in overview_layer_ids.iter().enumerate() {
        let Some(&layer) = layers_by_id.get(lid) else {
            continue;
        };
        let (fmt_name, _) = format_construct_label(layer.profile, layer.media_type);
        let nid = safe_id("art", lid, li);
        let (grp, role) = match layer.role {
            "target" => ("targets", Role::Store),
            "intermediate" => ("transforms", Role::Store),
            _ => ("sources", Role::Input),
        };
        let mut desc = format!(
            "{} ({fmt_name}; {}; SHA-256 {}). Universe: {}; {} total elements ({} listed) across {} groups.",
            layer.label,
            format_bytes(layer.bytes),
            short_sha(layer.sha256),
            layer.universe,
            layer.total_elements,
            layer.listed_elements,
            layer.groups.len()
        );
        if let Some(wl) = &enrichment
            && layer.role == "target"
            && let Some(supp) = wl.supplement_name
        {
            let _ = write!(desc, " Accompanied by unevaluated supplement {supp}.");
        }
        let child = artifact_view_ids.get(lid).cloned();
        ov_nodes.push(make_node(
            nid.clone(),
            layer.label.to_owned(),
            format!("{fmt_name} ({})", format_bytes(layer.bytes)),
            desc,
            role,
            Some(grp.to_owned()),
            false,
            child,
        ));
        node_id_for_layer.insert(lid, nid);
    }

    for (si, step) in shown_steps.iter().enumerate() {
        let sid = safe_id("op", step.id, si);
        let mut desc = format!(
            "Step {} ({}) with disposition {}. Carried {} links, {} ended, {} started across {} rule(s).",
            step.id,
            step.adapter,
            step.disposition,
            step.carried,
            step.ended,
            step.started,
            step.rules.len()
        );
        if let Some(wl) = &enrichment
            && shown_steps.len() == 1
        {
            let _ = write!(
                desc,
                " Workload review ({}): {} preserved, {} reconstructed, {} context-only, {} blocked; secret screen {}, readback {}.",
                wl.decision,
                wl.preserved,
                wl.reconstructed,
                wl.context_only,
                wl.blocked,
                if wl.secret_screen_passed {
                    "passed"
                } else {
                    "failed"
                },
                if wl.readback_equal {
                    "equal"
                } else {
                    "not verified"
                }
            );
        }
        ov_nodes.push(make_node(
            sid.clone(),
            step.label.to_owned(),
            format!("{} ({})", step.adapter, step.disposition),
            desc,
            Role::Backend,
            Some("transforms".to_owned()),
            si < 2,
            step_view_ids.get(&si).cloned(),
        ));
        if let Some(&src_lid) = step.sources.first()
            && let Some(src_nid) = node_id_for_layer.get(src_lid)
            && ov_edges.len() < 12
        {
            ov_edges.push(make_edge(
                format!("e-s-{si}"),
                src_nid.clone(),
                sid.clone(),
                &format!("{} in", step.scope_measured),
                format!(
                    "Feeds {} measured units into {}.",
                    step.scope_measured, step.id
                ),
                Relation::Flow,
            ));
        }
        if let Some(tgt_lid) = step.target
            && let Some(tgt_nid) = node_id_for_layer.get(tgt_lid)
            && ov_edges.len() < 12
        {
            ov_edges.push(make_edge(
                format!("e-t-{si}"),
                sid,
                tgt_nid.clone(),
                &format!("{} carried", step.carried),
                format!(
                    "Produces {} carried links ({} ended, {} started).",
                    step.carried, step.ended, step.started
                ),
                Relation::Flow,
            ));
        }
    }

    if !overflow_steps.is_empty() && ov_nodes.len() < 9 {
        let names: Vec<&str> = overflow_steps.iter().map(|s| s.adapter).collect();
        ov_nodes.push(make_node(
            "op-more".to_owned(),
            format!("Additional steps (+{})", overflow_steps.len()),
            format!("{} trailing chain steps", overflow_steps.len()),
            format!(
                "Remaining {} transformation steps aggregated within the 9-node overview cap: {}.",
                overflow_steps.len(),
                names.join(" -> ")
            ),
            Role::Optional,
            Some("transforms".to_owned()),
            false,
            None,
        ));
    }

    let ov_groups = vec![
        make_group("sources", "Source artifacts", "Input artifacts and schemas"),
        make_group(
            "transforms",
            if has_intermediates {
                "Transformation pipeline"
            } else {
                "Transformation steps"
            },
            if has_intermediates {
                "Conversion steps and intermediate chain artifacts"
            } else {
                "Deterministic conversion and projection operations"
            },
        ),
        make_group(
            "targets",
            "Target artifacts",
            "Generated candidate or output artifacts",
        ),
    ];

    let title_raw = root
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Transformation overview");
    let summary_raw = root
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("End-to-end transformation and artifact-structure diagram.");
    let listing_mode = root
        .pointer("/listing/mode")
        .and_then(Value::as_str)
        .unwrap_or("complete");

    let mut notes = vec![sanitize_text(
        &format!(
            "Depth: {}; trace listing: {}; {} layers, {} steps.",
            depth.as_str(),
            listing_mode,
            layers.len(),
            steps.len()
        ),
        1024,
        "Overview.",
    )];
    if depth != TransformationDepth::Summary {
        notes.push(
            "Select any linked node to inspect transformation step rules, artifact structure, or cross-format field byte spans."
                .to_owned(),
        );
    }

    let overview = View {
        id: "overview".to_owned(),
        title: clip_title(title_raw),
        description: clip_desc(summary_raw),
        size: Size::Fit,
        layout: Layout::Architecture {
            groups: ov_groups,
            direction: Direction::Right,
        },
        nodes: ov_nodes,
        edges: ov_edges,
        notes,
    };

    all_views.push(overview);
    all_views.extend(step_views);
    all_views.extend(artifact_views);
    all_views.extend(map_views);

    let book = Book {
        interactive: None,
        format: "regen.diagram/1".to_owned(),
        id: "transformation-diagram".to_owned(),
        title: sanitize_text(title_raw, 120, "Transformation diagram"),
        description: clip_desc(summary_raw),
        root: "overview".to_owned(),
        views: all_views,
        palette: None,
    };
    let detected_profile = if workload_receipt.is_some() {
        "critx.workload-review/2"
    } else {
        detected_profile
    };
    finish_book(book, detected_profile, limits, cancel)
}

/// Generate a multi-depth `regen.diagram/1` book from `regen.element-trace/1` or `/2` bytes.
///
/// # Errors
/// Refuses empty, oversized, malformed, or non-trace JSON inputs or diagram validation failures.
pub fn from_trace(
    bytes: &[u8],
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let root = parse_bounded_json(bytes, limits, cancel)?;
    build_book_from_trace_value(&root, None, depth, limits, cancel)
}

/// Generate a multi-depth `regen.diagram/1` book from a `critx.workload-review/2`,
/// `critx.public-workload/1`, or `critx.stack-verdict/1` receipt.
///
/// When `trace_bytes` is supplied alongside a receipt (as in `regen workload ... --diagram`),
/// the book combines exact UTF-8 byte-span structure and field mappings with workload checks.
///
/// # Errors
/// Refuses malformed, oversized, or unrecognized workload receipts.
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: handles extended workload-review/2, canonical public-workload/1, and stack-verdict/1 receipts"
)]
pub fn from_workload(
    bytes: &[u8],
    trace_bytes: Option<&[u8]>,
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let receipt = parse_bounded_json(bytes, limits, cancel)?;

    if let Some(tb) = trace_bytes {
        let trace_val = parse_bounded_json(tb, limits, cancel)?;
        return build_book_from_trace_value(&trace_val, Some(&receipt), depth, limits, cancel);
    }

    let format = receipt.get("format").and_then(Value::as_str);
    let profile = receipt.get("profile").and_then(Value::as_str);

    if format == Some("critx.stack-verdict/1") {
        return build_stack_verdict_book(&receipt, depth, limits, cancel);
    }
    if profile == Some("critx.public-workload/1") {
        return build_legacy_workload_book(&receipt, depth, limits, cancel);
    }
    if format != Some("critx.workload-review/2") {
        return Err(invalid(
            "diagram_workload_format",
            "expected critx.workload-review/2, critx.public-workload/1, or critx.stack-verdict/1",
        ));
    }

    let src_fmt = receipt
        .pointer("/source/format")
        .and_then(Value::as_str)
        .unwrap_or("source");
    let src_bytes = receipt
        .pointer("/source/bytes")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let src_sha = receipt
        .pointer("/source/sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    let decision = receipt
        .get("decision")
        .and_then(Value::as_str)
        .unwrap_or("projection-only-review");
    let cand_fmt = receipt.pointer("/candidate/format").and_then(Value::as_str);
    let cand_name = receipt
        .pointer("/candidate/name")
        .and_then(Value::as_str)
        .unwrap_or("blocked");
    let cand_bytes = receipt
        .pointer("/candidate/bytes")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cand_sha = receipt
        .pointer("/candidate/sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    let supp_name = receipt.pointer("/supplement/name").and_then(Value::as_str);
    let services = receipt
        .get("services")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let wl = WorkloadEnrichment::from_receipt(&receipt);

    let mut views = Vec::new();
    let mut extra_views = Vec::new();
    let mut remaining = MAX_VIEWS.saturating_sub(1);

    let step_view_id = if depth.include_steps() && remaining > 0 {
        remaining = remaining.saturating_sub(1);
        let sv = build_workload_receipt_step_view(
            &receipt,
            src_fmt,
            cand_fmt.unwrap_or("blocked"),
            decision,
        );
        let id = sv.id.clone();
        extra_views.push(sv);
        Some(id)
    } else {
        None
    };

    let (src_view_id, tgt_view_id) = if depth.include_structure() && remaining >= 2 {
        remaining = remaining.saturating_sub(2);
        let (sv, mut map_children) = build_workload_services_view(
            "artifact-source",
            &format!("Source structure ({src_fmt})"),
            src_fmt,
            src_bytes,
            src_sha,
            services,
            &receipt,
            depth.include_mappings(),
            &mut remaining,
        );
        let tv = build_workload_target_view(
            "artifact-target",
            cand_fmt.unwrap_or("blocked"),
            cand_name,
            cand_bytes,
            cand_sha,
            supp_name,
            &receipt,
        );
        let sid = sv.id.clone();
        let tid = tv.id.clone();
        extra_views.push(sv);
        extra_views.push(tv);
        extra_views.append(&mut map_children);
        (Some(sid), Some(tid))
    } else {
        (None, None)
    };

    let mut ov_nodes = vec![
        make_node(
            "source".to_owned(),
            format!("Source ({src_fmt})"),
            format!("{} ({} services)", format_bytes(src_bytes), services.len()),
            format!(
                "Source format: {src_fmt}; {}; SHA-256 {}; {} declared service(s).",
                format_bytes(src_bytes),
                short_sha(src_sha),
                services.len()
            ),
            Role::Input,
            Some("source".to_owned()),
            false,
            src_view_id,
        ),
        make_node(
            "project".to_owned(),
            format!("Project ({decision})"),
            format!(
                "{}p/{}r/{}b",
                wl.as_ref().map_or(0, |w| w.preserved),
                wl.as_ref().map_or(0, |w| w.reconstructed),
                wl.as_ref().map_or(0, |w| w.blocked)
            ),
            format!(
                "Offline workload projection ({decision}). Applied: false; secret screen passed: {}; readback equal: {}.",
                wl.as_ref().is_some_and(|w| w.secret_screen_passed),
                wl.as_ref().is_some_and(|w| w.readback_equal)
            ),
            Role::Backend,
            Some("transform".to_owned()),
            true,
            step_view_id,
        ),
    ];

    let mut ov_edges = vec![make_edge(
        "e-src".to_owned(),
        "source".to_owned(),
        "project".to_owned(),
        &format!("{} svcs", services.len()),
        "Admits bounded public workload specification.".to_owned(),
        Relation::Flow,
    )];

    if let Some(cf) = cand_fmt {
        ov_nodes.push(make_node(
            "target".to_owned(),
            format!("Candidate ({cf})"),
            format!("{cand_name} ({})", format_bytes(cand_bytes)),
            format!(
                "Generated inert candidate {cand_name} ({cf}; {}; SHA-256 {}). Not applied or activated.",
                format_bytes(cand_bytes),
                short_sha(cand_sha)
            ),
            Role::Store,
            Some("target".to_owned()),
            false,
            tgt_view_id,
        ));
        ov_edges.push(make_edge(
            "e-tgt".to_owned(),
            "project".to_owned(),
            "target".to_owned(),
            "readback ok",
            "Readback-verified inert candidate.".to_owned(),
            Relation::Flow,
        ));
        if let Some(sname) = supp_name {
            ov_nodes.push(make_node(
                "supplement".to_owned(),
                format!("Supplement ({sname})"),
                "unevaluated Nix fragment".to_owned(),
                format!("Unevaluated module supplement {sname} emitted alongside candidate."),
                Role::Optional,
                Some("target".to_owned()),
                false,
                None,
            ));
            ov_edges.push(make_edge(
                "e-supp".to_owned(),
                "project".to_owned(),
                "supplement".to_owned(),
                "unevaluated",
                "Unevaluated Nix supplement.".to_owned(),
                Relation::Reference,
            ));
        }
    } else {
        ov_nodes.push(make_node(
            "target".to_owned(),
            "Blocked (no candidate)".to_owned(),
            format!(
                "{} blocked obligation(s)",
                wl.as_ref().map_or(0, |w| w.blocked)
            ),
            "Projection stopped because blocked obligations exist without --allow-loss.".to_owned(),
            Role::Boundary,
            Some("target".to_owned()),
            false,
            tgt_view_id,
        ));
        ov_edges.push(make_edge(
            "e-blk".to_owned(),
            "project".to_owned(),
            "target".to_owned(),
            "blocked",
            "Blocked obligations prevented candidate emission.".to_owned(),
            Relation::Dependency,
        ));
    }

    let title = format!(
        "Workload review: {src_fmt} to {}",
        cand_fmt.unwrap_or("blocked")
    );
    let summary = format!(
        "Offline critx.workload-review/2 projection ({decision}) across {} service(s); depth: {}.",
        services.len(),
        depth.as_str()
    );
    views.push(View {
        id: "overview".to_owned(),
        title: clip_title(&title),
        description: clip_desc(&summary),
        size: Size::DocWide,
        layout: Layout::Architecture {
            groups: vec![
                make_group("source", "Source manifest", src_fmt),
                make_group("transform", "Workload projection", "critx.workload-spec/2"),
                make_group("target", "Review candidate", cand_fmt.unwrap_or("blocked")),
            ],
            direction: Direction::Right,
        },
        nodes: ov_nodes,
        edges: ov_edges,
        notes: vec![format!(
            "Offline review only (applied: false); depth: {}.",
            depth.as_str()
        )],
    });
    views.extend(extra_views);

    let book = Book {
        interactive: None,
        format: "regen.diagram/1".to_owned(),
        id: "workload-review-diagram".to_owned(),
        title: sanitize_text(&title, 120, "Workload review"),
        description: clip_desc(&summary),
        root: "overview".to_owned(),
        views,
        palette: None,
    };
    finish_book(book, "critx.workload-review/2", limits, cancel)
}

fn build_workload_receipt_step_view(
    receipt: &Value,
    src_fmt: &str,
    tgt_fmt: &str,
    decision: &str,
) -> View {
    let bucket_summary = |ptr: &str| -> (usize, String) {
        let items = receipt
            .pointer(ptr)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let sample: Vec<String> = items
            .iter()
            .take(8)
            .map(|row| {
                let svc = row
                    .get("service")
                    .and_then(Value::as_str)
                    .unwrap_or("stack");
                let fld = row.get("field").and_then(Value::as_str).unwrap_or("field");
                format!("{svc}.{fld}")
            })
            .collect();
        (items.len(), sample.join("; "))
    };
    let (p_n, p_list) = bucket_summary("/dispositions/preserved");
    let (r_n, r_list) = bucket_summary("/dispositions/reconstructed");
    let (c_n, c_list) = bucket_summary("/dispositions/context_only");
    let (b_n, b_list) = bucket_summary("/dispositions/blocked");
    let secret_ok = receipt
        .pointer("/checks/secret_screen_passed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let readback_ok = receipt
        .pointer("/checks/readback_equal")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let port_c = receipt
        .pointer("/checks/port_conflicts")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let mount_c = receipt
        .pointer("/checks/mount_conflicts")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let nodes = vec![
        make_node(
            "admit".to_owned(),
            format!("Admit {src_fmt}"),
            format!("secret screen={secret_ok}"),
            format!(
                "Validates bounded {src_fmt} grammar, @sha256 image pins, secret screen ({secret_ok}), and host-escape refusals."
            ),
            Role::Input,
            Some("scope".to_owned()),
            false,
            None,
        ),
        make_node(
            "preserved".to_owned(),
            format!("Preserved ({p_n})"),
            "native counterpart".to_owned(),
            format!("Carried verbatim into {tgt_fmt}: {p_list}."),
            Role::Backend,
            Some("rules".to_owned()),
            true,
            None,
        ),
        make_node(
            "reconstructed".to_owned(),
            format!("Reconstructed ({r_n})"),
            "documented reshape".to_owned(),
            format!("Reshaped for {tgt_fmt} target constructs: {r_list}."),
            Role::Backend,
            Some("rules".to_owned()),
            true,
            None,
        ),
        make_node(
            "context".to_owned(),
            format!("Context only ({c_n})"),
            "review metadata".to_owned(),
            format!("Context-only fields retained for review: {c_list}."),
            Role::Optional,
            Some("rules".to_owned()),
            false,
            None,
        ),
        make_node(
            "blocked".to_owned(),
            format!("Blocked ({b_n})"),
            format!("conflicts: {port_c}p/{mount_c}m"),
            format!(
                "Unmet target obligations ({b_n}): {b_list}. Port conflicts: {port_c}; mount conflicts: {mount_c}."
            ),
            Role::Boundary,
            Some("rules".to_owned()),
            false,
            None,
        ),
        make_node(
            "outcome".to_owned(),
            format!("Decision: {decision}"),
            format!("readback_equal={readback_ok}"),
            format!("Target {tgt_fmt} readback check: {readback_ok}. Applied: false."),
            Role::Store,
            Some("outcome".to_owned()),
            false,
            None,
        ),
    ];
    let mut edges = Vec::new();
    for (idx, (id, lbl)) in [
        ("preserved", format!("{p_n} preserved")),
        ("reconstructed", format!("{r_n} reshaped")),
        ("context", format!("{c_n} context")),
        ("blocked", format!("{b_n} blocked")),
    ]
    .into_iter()
    .enumerate()
    {
        edges.push(make_edge(
            format!("ea-{idx}"),
            "admit".to_owned(),
            id.to_owned(),
            "classifies",
            format!("Classifies fields into {id}."),
            Relation::Flow,
        ));
        edges.push(make_edge(
            format!("eb-{idx}"),
            id.to_owned(),
            "outcome".to_owned(),
            &lbl,
            format!("Reports {lbl} in receipt."),
            Relation::Flow,
        ));
    }

    View {
        id: "step-project".to_owned(),
        title: clip_title(&format!("Step: {src_fmt} to {tgt_fmt} dispositions")),
        description: clip_desc(&format!(
            "Four-tier disposition classification and offline verification gates for {src_fmt} to {tgt_fmt}."
        )),
        size: Size::DocWide,
        layout: Layout::Architecture {
            groups: vec![
                make_group("scope", "Admission", "Grammar, pin, and secret screening"),
                make_group(
                    "rules",
                    "Disposition ledger",
                    "Four-tier field classification",
                ),
                make_group("outcome", "Verification", "Readback and decision"),
            ],
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes: vec![format!(
            "Decision: {decision}; readback_equal={readback_ok}; secret_screen_passed={secret_ok}."
        )],
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: builds service structural anatomy and optional per-service disposition views"
)]
fn build_workload_services_view(
    view_id: &str,
    title: &str,
    fmt: &str,
    bytes: u64,
    sha: &str,
    services: &[Value],
    receipt: &Value,
    include_maps: bool,
    remaining: &mut usize,
) -> (View, Vec<View>) {
    let mut nodes = vec![make_node(
        "root".to_owned(),
        format!("Manifest ({fmt})"),
        format!("{}; {} services", format_bytes(bytes), services.len()),
        format!(
            "Format: {fmt}; {}; SHA-256 {}; {} declared services.",
            format_bytes(bytes),
            short_sha(sha),
            services.len()
        ),
        Role::Input,
        Some("manifest".to_owned()),
        true,
        None,
    )];
    let mut edges = Vec::new();
    let mut children = Vec::new();

    let (shown, rest) = with_overflow(services, MAX_GROUPS_PER_VIEW);

    for (si, svc) in shown.iter().enumerate() {
        let sid = svc.get("id").and_then(Value::as_str).unwrap_or("service");
        let img = svc.get("image").and_then(Value::as_str).unwrap_or("");
        let reps = svc.get("replicas").and_then(Value::as_u64).unwrap_or(1);
        let ports = svc.get("ports").and_then(Value::as_u64).unwrap_or(0);
        let mounts = svc.get("mounts").and_then(Value::as_u64).unwrap_or(0);
        let hc = svc
            .get("has_healthcheck")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let ro = svc
            .get("read_only_rootfs")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let deps: Vec<&str> = svc
            .get("depends_on")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|d| d.get("service").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();

        let child_id = if include_maps && *remaining > 0 {
            *remaining = remaining.saturating_sub(1);
            let mid = safe_id("map", sid, si);
            children.push(build_service_disposition_view(mid.clone(), sid, receipt));
            Some(mid)
        } else {
            None
        };

        let nid = format!("svc-{si}");
        nodes.push(make_node(
            nid.clone(),
            format!("Service: {sid}"),
            format!("replicas={reps}; {ports} ports; {mounts} mounts"),
            format!(
                "Image: {img}; replicas: {reps}; ports: {ports}; mounts: {mounts}; healthcheck: {hc}; read_only_rootfs: {ro}; depends_on: [{}].",
                deps.join(", ")
            ),
            Role::Backend,
            Some("services".to_owned()),
            false,
            child_id,
        ));
        edges.push(make_edge(
            format!("es-{si}"),
            "root".to_owned(),
            nid,
            &format!("rep={reps}"),
            format!("Declares service {sid}."),
            Relation::Reference,
        ));
    }

    if !rest.is_empty() {
        let names: Vec<&str> = rest
            .iter()
            .filter_map(|s| s.get("id").and_then(Value::as_str))
            .collect();
        nodes.push(make_node(
            "svc-more".to_owned(),
            format!("Additional services (+{})", rest.len()),
            format!("{} services", rest.len()),
            format!("Remaining services: {}.", names.join(", ")),
            Role::Optional,
            Some("services".to_owned()),
            false,
            None,
        ));
        edges.push(make_edge(
            "es-more".to_owned(),
            "root".to_owned(),
            "svc-more".to_owned(),
            &format!("+{} svcs", rest.len()),
            "Remaining services.".to_owned(),
            Relation::Reference,
        ));
    }

    let view = View {
        id: view_id.to_owned(),
        title: clip_title(title),
        description: clip_desc(&format!(
            "Service inventory and runtime parameters parsed from {fmt} ({}).",
            format_bytes(bytes)
        )),
        size: Size::DocWide,
        layout: Layout::Architecture {
            groups: vec![
                make_group("manifest", "Manifest", fmt),
                make_group("services", "Declared services", "Container specifications"),
            ],
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes: vec![format!("{} declared service(s) in {fmt}.", services.len())],
    };
    (view, children)
}

fn build_service_disposition_view(view_id: String, svc_id: &str, receipt: &Value) -> View {
    let pick = |ptr: &str| -> Vec<String> {
        receipt
            .pointer(ptr)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter(|item| item.get("service").and_then(Value::as_str) == Some(svc_id))
                    .map(|item| {
                        let f = item.get("field").and_then(Value::as_str).unwrap_or("field");
                        let detail = item
                            .get("detail")
                            .or_else(|| item.get("condition"))
                            .or_else(|| item.get("reason"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if detail.is_empty() {
                            f.to_owned()
                        } else {
                            format!("{f}: {detail}")
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let pres = pick("/dispositions/preserved");
    let rec = pick("/dispositions/reconstructed");
    let ctx = pick("/dispositions/context_only");
    let blk = pick("/dispositions/blocked");

    let nodes = vec![
        make_node(
            "svc".to_owned(),
            format!("Service: {svc_id}"),
            format!(
                "{}p/{}r/{}c/{}b",
                pres.len(),
                rec.len(),
                ctx.len(),
                blk.len()
            ),
            format!("Per-field disposition breakdown for service {svc_id}."),
            Role::Input,
            Some("service".to_owned()),
            true,
            None,
        ),
        make_node(
            "pres".to_owned(),
            format!("Preserved ({})", pres.len()),
            "exact target field".to_owned(),
            if pres.is_empty() {
                "None.".to_owned()
            } else {
                pres.join("; ")
            },
            Role::Store,
            Some("dispositions".to_owned()),
            false,
            None,
        ),
        make_node(
            "rec".to_owned(),
            format!("Reconstructed ({})", rec.len()),
            "reshaped construct".to_owned(),
            if rec.is_empty() {
                "None.".to_owned()
            } else {
                rec.join("; ")
            },
            Role::Backend,
            Some("dispositions".to_owned()),
            false,
            None,
        ),
        make_node(
            "blk".to_owned(),
            format!("Blocked ({})", blk.len()),
            format!("context only: {}", ctx.len()),
            format!(
                "Blocked: {}. Context-only: {}.",
                if blk.is_empty() {
                    "none".to_owned()
                } else {
                    blk.join("; ")
                },
                if ctx.is_empty() {
                    "none".to_owned()
                } else {
                    ctx.join("; ")
                }
            ),
            Role::Boundary,
            Some("dispositions".to_owned()),
            false,
            None,
        ),
    ];
    let edges = vec![
        make_edge(
            "ep".to_owned(),
            "svc".to_owned(),
            "pres".to_owned(),
            &format!("{} fields", pres.len()),
            "Preserved fields.".to_owned(),
            Relation::Flow,
        ),
        make_edge(
            "er".to_owned(),
            "svc".to_owned(),
            "rec".to_owned(),
            &format!("{} fields", rec.len()),
            "Reconstructed fields.".to_owned(),
            Relation::Flow,
        ),
        make_edge(
            "eb".to_owned(),
            "svc".to_owned(),
            "blk".to_owned(),
            &format!("{} blocked", blk.len()),
            "Blocked or context-only fields.".to_owned(),
            Relation::Dependency,
        ),
    ];
    View {
        id: view_id,
        title: clip_title(&format!("Field dispositions: {svc_id}")),
        description: clip_desc(&format!(
            "Preserved, reconstructed, context-only, and blocked field dispositions for service {svc_id}."
        )),
        size: Size::DocWide,
        layout: Layout::Architecture {
            groups: vec![
                make_group("service", "Service", svc_id),
                make_group(
                    "dispositions",
                    "Field outcomes",
                    "Target disposition buckets",
                ),
            ],
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes: vec![format!(
            "Service {svc_id}: {} preserved, {} reconstructed, {} blocked.",
            pres.len(),
            rec.len(),
            blk.len()
        )],
    }
}

fn build_workload_target_view(
    view_id: &str,
    cand_fmt: &str,
    cand_name: &str,
    cand_bytes: u64,
    cand_sha: &str,
    supp_name: Option<&str>,
    receipt: &Value,
) -> View {
    let excluded: Vec<&str> = receipt
        .get("excluded")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut nodes = vec![
        make_node(
            "cand".to_owned(),
            format!("Candidate: {cand_name}"),
            format!("{cand_fmt}; {}", format_bytes(cand_bytes)),
            format!(
                "Target format: {cand_fmt}; SHA-256: {}; bytes: {cand_bytes}. Offline review only.",
                short_sha(cand_sha)
            ),
            Role::Store,
            Some("artifact".to_owned()),
            true,
            None,
        ),
        make_node(
            "boundary".to_owned(),
            "Excluded authority claims".to_owned(),
            format!("{} excluded claims", excluded.len()),
            format!("Explicitly excluded from review: {}.", excluded.join("; ")),
            Role::Boundary,
            Some("bounds".to_owned()),
            false,
            None,
        ),
    ];
    let mut edges = vec![make_edge(
        "eb".to_owned(),
        "cand".to_owned(),
        "boundary".to_owned(),
        "excludes",
        "Explicit review boundary exclusions.".to_owned(),
        Relation::Reference,
    )];
    if let Some(sname) = supp_name {
        nodes.push(make_node(
            "supp".to_owned(),
            format!("Supplement: {sname}"),
            "evaluated=false".to_owned(),
            format!("Unevaluated {sname} emitted beside {cand_name}."),
            Role::Optional,
            Some("bounds".to_owned()),
            false,
            None,
        ));
        edges.push(make_edge(
            "es".to_owned(),
            "cand".to_owned(),
            "supp".to_owned(),
            "supplement",
            "Unevaluated supplement.".to_owned(),
            Relation::Reference,
        ));
    }
    View {
        id: view_id.to_owned(),
        title: clip_title(&format!("Target structure: {cand_name}")),
        description: clip_desc(&format!(
            "Generated target artifact {cand_name} ({cand_fmt}) and explicit non-authority boundaries."
        )),
        size: Size::DocWide,
        layout: Layout::Architecture {
            groups: vec![
                make_group("artifact", "Candidate artifact", cand_fmt),
                make_group("bounds", "Supplements and exclusions", "Review boundaries"),
            ],
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes: vec!["No candidate is applied, evaluated, or activated.".to_owned()],
    }
}

fn build_legacy_workload_book(
    receipt: &Value,
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let src_fmt = receipt
        .pointer("/source/format")
        .and_then(Value::as_str)
        .unwrap_or("source");
    let tgt_fmt = receipt
        .pointer("/candidate/format")
        .and_then(Value::as_str)
        .unwrap_or("target");
    let wid = receipt
        .pointer("/projection/workload_id")
        .and_then(Value::as_str)
        .unwrap_or("workload");
    let img = receipt
        .pointer("/projection/image")
        .and_then(Value::as_str)
        .unwrap_or("");
    let args_n = receipt
        .pointer("/projection/args")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let env_n = receipt
        .pointer("/projection/env")
        .and_then(Value::as_object)
        .map_or(0, serde_json::Map::len);
    let reverse_ok = receipt
        .pointer("/checks/exact_reverse_bytes")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut views = Vec::new();
    let mut extras = Vec::new();
    let step_child = if depth.include_steps() {
        extras.push(View {
            id: "step-canonical".to_owned(),
            title: clip_title(&format!("Step: canonical {src_fmt} to {tgt_fmt}")),
            description: clip_desc("Four-field canonical critx.public-workload/1 projection with exact reverse-byte round-trip verification."),
            size: Size::DocWide,
            layout: Layout::Architecture {
                groups: vec![
                    make_group("admit", "Admission", "4-field canonical grammar"),
                    make_group("verify", "Projection and reverse check", "Lean-checked correspondence"),
                ],
                direction: Direction::Right,
            },
            nodes: vec![
                make_node("gram".to_owned(), format!("Canonical {src_fmt}"), "4 fields; <= 16 KiB".to_owned(), "Validates restricted ID, @sha256 pin, ordered args, and sorted PUBLIC_ env.".to_owned(), Role::Input, Some("admit".to_owned()), false, None),
                make_node("proj".to_owned(), "Project 4 fields".to_owned(), format!("id={wid}"), format!("Maps workload_id ({wid}), image, {args_n} args, and {env_n} PUBLIC_ env entries."), Role::Backend, Some("verify".to_owned()), true, None),
                make_node("rev".to_owned(), "Exact reverse-byte check".to_owned(), format!("exact={reverse_ok}"), format!("Re-projects {tgt_fmt} back to {src_fmt} and verifies byte identity: {reverse_ok}."), Role::Store, Some("verify".to_owned()), true, None),
            ],
            edges: vec![
                make_edge("e1".to_owned(), "gram".to_owned(), "proj".to_owned(), "4 fields", "Validated canonical fields.".to_owned(), Relation::Flow),
                make_edge("e2".to_owned(), "proj".to_owned(), "rev".to_owned(), "round-trip", "Checks exact reverse bytes.".to_owned(), Relation::Flow),
            ],
            notes: vec![format!("exact_reverse_bytes={reverse_ok}.")],
        });
        Some("step-canonical".to_owned())
    } else {
        None
    };

    let struct_child = if depth.include_structure() {
        extras.push(View {
            id: "artifact-fields".to_owned(),
            title: clip_title(&format!("Structure: {wid} (4 canonical fields)")),
            description: clip_desc("Canonical four-field launch payload carried identically across pod, nixos, and quadlet."),
            size: Size::DocWide,
            layout: Layout::Architecture {
                groups: vec![
                    make_group("root", "Workload", wid),
                    make_group("fields", "Canonical fields", "critx.public-workload/1"),
                ],
                direction: Direction::Right,
            },
            nodes: vec![
                make_node("w".to_owned(), format!("Workload: {wid}"), "critx.public-workload/1".to_owned(), format!("Logical workload {wid}."), Role::Input, Some("root".to_owned()), true, None),
                make_node("f1".to_owned(), "workload_id".to_owned(), wid.to_owned(), format!("Restricted logical ID: {wid}."), Role::Store, Some("fields".to_owned()), false, None),
                make_node("f2".to_owned(), "image".to_owned(), "@sha256 pin".to_owned(), format!("Pinned OCI image: {img}."), Role::Store, Some("fields".to_owned()), false, None),
                make_node("f3".to_owned(), "args".to_owned(), format!("{args_n} literal args"), format!("Ordered argument vector ({args_n} entries)."), Role::Store, Some("fields".to_owned()), false, None),
                make_node("f4".to_owned(), "env".to_owned(), format!("{env_n} PUBLIC_ vars"), format!("Sorted PUBLIC_ environment bindings ({env_n} entries)."), Role::Store, Some("fields".to_owned()), false, None),
            ],
            edges: vec![
                make_edge("ef1".to_owned(), "w".to_owned(), "f1".to_owned(), "id", "Logical ID.".to_owned(), Relation::Reference),
                make_edge("ef2".to_owned(), "w".to_owned(), "f2".to_owned(), "image", "Digest-pinned image.".to_owned(), Relation::Reference),
                make_edge("ef3".to_owned(), "w".to_owned(), "f3".to_owned(), "args", "Argument vector.".to_owned(), Relation::Reference),
                make_edge("ef4".to_owned(), "w".to_owned(), "f4".to_owned(), "env", "Public env map.".to_owned(), Relation::Reference),
            ],
            notes: vec!["Platform-specific residuals remain outside the 4-field canonical payload.".to_owned()],
        });
        Some("artifact-fields".to_owned())
    } else {
        None
    };

    views.push(View {
        id: "overview".to_owned(),
        title: clip_title(&format!("Launch review: {src_fmt} to {tgt_fmt}")),
        description: clip_desc(&format!(
            "Canonical critx.public-workload/1 projection for {wid} from {src_fmt} to {tgt_fmt} (exact_reverse_bytes={reverse_ok})."
        )),
        size: Size::DocWide,
        layout: Layout::Architecture {
            groups: vec![
                make_group("src", "Source", src_fmt),
                make_group("op", "Projection", "critx.public-workload/1"),
                make_group("tgt", "Candidate", tgt_fmt),
            ],
            direction: Direction::Right,
        },
        nodes: vec![
            make_node("s".to_owned(), format!("Source ({src_fmt})"), format!("workload {wid}"), format!("Canonical {src_fmt} declaration for {wid}."), Role::Input, Some("src".to_owned()), false, struct_child.clone()),
            make_node("p".to_owned(), "Canonical projection".to_owned(), format!("reverse={reverse_ok}"), format!("4-field projection with exact reverse-byte check ({reverse_ok})."), Role::Backend, Some("op".to_owned()), true, step_child),
            make_node("t".to_owned(), format!("Candidate ({tgt_fmt})"), "inert review copy".to_owned(), format!("Generated {tgt_fmt} candidate for {wid}; applied: false."), Role::Store, Some("tgt".to_owned()), false, struct_child),
        ],
        edges: vec![
            make_edge("e1".to_owned(), "s".to_owned(), "p".to_owned(), "4 fields", "Reads canonical 4 fields.".to_owned(), Relation::Flow),
            make_edge("e2".to_owned(), "p".to_owned(), "t".to_owned(), "exact bytes", "Emits canonical candidate.".to_owned(), Relation::Flow),
        ],
        notes: vec![format!("Depth: {}; applied: false.", depth.as_str())],
    });
    views.extend(extras);

    let book = Book {
        interactive: None,
        format: "regen.diagram/1".to_owned(),
        id: "launch-review-diagram".to_owned(),
        title: sanitize_text(
            &format!("Canonical launch: {src_fmt} to {tgt_fmt}"),
            120,
            "Launch review",
        ),
        description: clip_desc("Exact offline critx.public-workload/1 projection."),
        root: "overview".to_owned(),
        views,
        palette: None,
    };
    finish_book(book, "critx.public-workload/1", limits, cancel)
}

fn stack_obligations(route: &Value) -> Result<Vec<String>> {
    let bad = || {
        invalid(
            "diagram_stack_needs",
            "expected named unresolved stack obligations",
        )
    };
    let entries = route
        .get("unresolved")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    entries
        .iter()
        .map(|entry| {
            let need = entry
                .as_str()
                .or_else(|| entry.get("need")?.as_str())
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(bad)?;
            match entry.get("basis") {
                Some(basis) => Ok(format!("{need} ({})", basis.as_str().ok_or_else(bad)?)),
                None => Ok(need.to_owned()),
            }
        })
        .collect()
}

fn route_summary(route: &Value, index: usize, status: &str, needs: &[String]) -> String {
    let target = route.get("target").and_then(Value::as_str).map_or_else(
        || format!("Route {}", index + 1),
        |s| sanitize_text(s, 36, "Route"),
    );
    let status = sanitize_text(
        route
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or(status),
        20,
        "BLOCKED",
    );
    if needs.is_empty() {
        format!("{target} {status} No needs listed")
    } else {
        format!("{target} {status} {} unresolved", needs.len())
    }
}

fn build_stack_verdict_book(
    receipt: &Value,
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let routes = receipt
        .get("routes")
        .and_then(Value::as_array)
        .filter(|routes| (1..=MAX_GROUPS_PER_VIEW).contains(&routes.len()))
        .ok_or_else(|| invalid("diagram_stack_routes", "expected one to six stack routes"))?;
    let mut nodes = vec![make_node(
        "inv".to_owned(),
        "Detached stack and launch Pod".to_owned(),
        "critx.stack-verdict/1".to_owned(),
        "The inventory names the ConfigMap, Secret handle, Deployment and Service compared with the launch Pod. Live availability remains unobserved."
            .to_owned(),
        Role::Input,
        Some("inputs".to_owned()),
        false,
        None,
    )];
    let mut edges = Vec::new();
    let mut route_notes = Vec::new();
    let mut details = Vec::new();
    let status = receipt
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("BLOCKED");
    for (i, route) in routes.iter().enumerate() {
        let needs = stack_obligations(route)?;
        let summary = route_summary(route, i, status, &needs);
        let description = format!("{summary}. {}", needs.join(", "));
        route_notes.push(sanitize_text(&description, 1024, "Stack obligations"));
        let id = format!("route-{i}");
        let child = if depth.include_steps() && !needs.is_empty() {
            let view_id = format!("step-obligations-{i}");
            details.push(stack_detail_view(&view_id, &summary, &needs));
            Some(view_id)
        } else {
            None
        };
        nodes.push(make_node(
            id.clone(),
            summary,
            route
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            description,
            Role::Boundary,
            Some("verdict".to_owned()),
            i < 2,
            child,
        ));
        edges.push(make_edge(
            format!("review-{i}"),
            "inv".to_owned(),
            id,
            "review",
            "Compare the snapshot with the target launch route.".to_owned(),
            Relation::Dependency,
        ));
    }
    let mut views = vec![View {
        id: "overview".to_owned(),
        title: "Detached stack review".to_owned(),
        description: clip_desc(&format!(
            "Offline stack transfer verdict by route at {} depth.",
            depth.as_str()
        )),
        size: Size::Fit,
        layout: Layout::Architecture {
            groups: vec![
                make_group("inputs", "Inputs", "Inventory and Pod"),
                make_group(
                    "verdict",
                    "Transfer routes",
                    "Unresolved obligations by target",
                ),
            ],
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes: route_notes,
    }];
    views.extend(details);
    let book = Book {
        interactive: None,
        format: "regen.diagram/1".to_owned(),
        id: "stack-verdict-diagram".to_owned(),
        title: "Detached stack verdict".to_owned(),
        description: "Stack transfer review showing unresolved obligations by route.".to_owned(),
        root: "overview".to_owned(),
        views,
        palette: None,
    };
    finish_book(book, "critx.stack-verdict/1", limits, cancel)
}

fn stack_detail_view(id: &str, summary: &str, needs: &[String]) -> View {
    let (shown, rest) = with_overflow(needs, 8);
    let mut nodes = vec![make_node(
        "route".to_owned(),
        summary.to_owned(),
        String::new(),
        needs.join(", "),
        Role::Input,
        Some("route".to_owned()),
        true,
        None,
    )];
    let mut edges = Vec::new();
    for (i, need) in shown.iter().enumerate() {
        let nid = format!("need-{i}");
        nodes.push(make_node(
            nid.clone(),
            need.clone(),
            String::new(),
            need.clone(),
            Role::Boundary,
            Some("needs".to_owned()),
            false,
            None,
        ));
        edges.push(make_edge(
            format!("check-{i}"),
            "route".to_owned(),
            nid,
            "needs",
            need.clone(),
            Relation::Dependency,
        ));
    }
    if !rest.is_empty() {
        nodes.push(make_node(
            "more".to_owned(),
            format!("{} more obligations", rest.len()),
            String::new(),
            rest.join(", "),
            Role::Boundary,
            Some("needs".to_owned()),
            false,
            None,
        ));
        edges.push(make_edge(
            "remaining".to_owned(),
            "route".to_owned(),
            "more".to_owned(),
            "needs",
            rest.join(", "),
            Relation::Dependency,
        ));
    }
    View {
        id: id.to_owned(),
        title: clip_title(summary),
        description: clip_desc(&needs.join(", ")),
        size: Size::Fit,
        layout: Layout::Architecture {
            groups: vec![
                make_group("route", "Transfer route", summary),
                make_group("needs", "Unresolved obligations", "Needs and their basis"),
            ],
            direction: Direction::Right,
        },
        nodes,
        edges,
        notes: vec![sanitize_text(summary, 1024, "Stack obligations")],
    }
}

fn format_rollout_key(val: &Value) -> String {
    if let Some(arr) = val.as_array()
        && arr.len() == 4
        && let (Some(b), Some(r), Some(k), Some(n)) = (
            arr.first().and_then(Value::as_str),
            arr.get(1).and_then(Value::as_u64),
            arr.get(2).and_then(Value::as_u64),
            arr.get(3).and_then(Value::as_u64),
        )
    {
        return format!("{b}/{r}/{k}/{n}");
    }
    "unknown".to_owned()
}

fn wave_precedence(nodes: &[Node]) -> Vec<Edge> {
    nodes
        .windows(2)
        .enumerate()
        .filter_map(|(i, pair)| {
            let [before, after] = pair else { return None };
            Some(make_edge(
                format!("precedes-{i}"),
                before.id.clone(),
                after.id.clone(),
                "precedes",
                format!("{} precedes {}.", before.label, after.label),
                Relation::Dependency,
            ))
        })
        .collect()
}

fn wave_summary(wave: u64, jobs: &[String], child: Option<String>) -> Node {
    let names = jobs
        .iter()
        .take(8)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    make_node(
        format!("w-{wave}"),
        if jobs.len() == 1 {
            format!("Wave {wave}, 1 job")
        } else {
            format!("Wave {wave}, {} jobs", jobs.len())
        },
        names,
        format!("Wave {wave} jobs: {}.", jobs.join(", ")),
        if wave == 0 {
            Role::Input
        } else {
            Role::Backend
        },
        Some("waves".to_owned()),
        wave == 0,
        child,
    )
}

fn grouped_waves(
    by_wave: &BTreeMap<u64, Vec<String>>,
    wave_views: &BTreeMap<u64, String>,
    extra_views: &mut Vec<View>,
) -> Vec<Node> {
    let waves = by_wave.iter().collect::<Vec<_>>();
    let mut nodes = Vec::new();
    // Keep the last slot for the full tail if even six groups would overflow.
    let (prefix, tail) = waves
        .split_at_checked((MAX_GROUPS_PER_VIEW - 1) * MAX_GROUPS_PER_VIEW)
        .unwrap_or((&waves, &[]));
    for group in prefix
        .chunks(MAX_GROUPS_PER_VIEW)
        .chain(std::iter::once(tail))
    {
        let (Some(&(&first, _)), Some(&(&last, _))) = (group.first(), group.last()) else {
            continue;
        };
        if let [(_, jobs)] = group {
            nodes.push(wave_summary(first, jobs, wave_views.get(&first).cloned()));
            continue;
        }
        let jobs: usize = group.iter().map(|(_, jobs)| jobs.len()).sum();
        let label = format!("Waves {first} to {last}, {jobs} jobs");
        let id = format!("waves-{first}-{last}");
        let child = if wave_views.is_empty() || group.len() > MAX_GROUPS_PER_VIEW {
            None
        } else {
            let members = group
                .iter()
                .map(|&(&wave, jobs)| wave_summary(wave, jobs, wave_views.get(&wave).cloned()))
                .collect::<Vec<_>>();
            extra_views.push(View {
                id: id.clone(),
                title: clip_title(&label),
                description: label.clone(),
                size: Size::Fit,
                layout: Layout::Architecture {
                    groups: vec![make_group(
                        "waves",
                        "Startup waves",
                        "Earliest legal precedence slots",
                    )],
                    direction: Direction::Right,
                },
                edges: wave_precedence(&members),
                nodes: members,
                notes: Vec::new(),
            });
            Some(id.clone())
        };
        nodes.push(make_node(
            id,
            label.clone(),
            format!("{} startup waves", group.len()),
            label,
            if first == 0 {
                Role::Input
            } else {
                Role::Backend
            },
            Some("waves".to_owned()),
            first == 0,
            child,
        ));
    }
    nodes
}

/// Generate a multi-depth `regen.diagram/1` book from `critx.rollout-review/1` bytes.
///
/// # Errors
/// Refuses empty, oversized, malformed, or non-rollout JSON inputs.
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: builds startup-wave overview, rollout verification pipeline, and per-wave availability views"
)]
pub fn from_rollout(
    bytes: &[u8],
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let root = parse_bounded_json(bytes, limits, cancel)?;
    if root.get("format").and_then(Value::as_str) != Some("critx.rollout-review/1") {
        return Err(invalid(
            "diagram_rollout_format",
            "expected critx.rollout-review/1",
        ));
    }

    let status = root
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("proposal");
    let source_format = root
        .get("source_format")
        .and_then(Value::as_str)
        .unwrap_or("plan");
    let generation = root.get("generation").and_then(Value::as_u64).unwrap_or(1);

    let mut key_names: BTreeMap<String, String> = BTreeMap::new();
    if let Some(dict) = root.get("key_dictionary").and_then(Value::as_object) {
        for (k, v) in dict {
            if let Some(name) = v.as_str() {
                key_names.insert(k.clone(), sanitize_text(name, 160, "job"));
            }
        }
    }
    let display_key =
        |k: &str| -> String { key_names.get(k).cloned().unwrap_or_else(|| k.to_owned()) };

    let slots_arr = root
        .get("slots")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let strict_arr = root
        .get("strict_dependencies")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let obligations_arr = root
        .get("obligations")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let outstanding_arr = root
        .get("outstanding")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let avail_arr = root
        .get("rollout_availability")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let port_conflicts = root
        .get("port_conflicts")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let mount_conflicts = root
        .get("mount_conflicts")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    if slots_arr.is_empty() || slots_arr.len() > 256 {
        return Err(invalid(
            "diagram_rollout_slots",
            "expected 1 to 256 scheduled jobs",
        ));
    }
    // Group services by wave.
    let mut by_wave: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    for slot in slots_arr {
        let wave = slot
            .get("wave")
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid("diagram_rollout_wave", "slot missing wave number"))?;
        let raw_k = slot
            .get("key")
            .map(format_rollout_key)
            .unwrap_or_else(|| "job".to_owned());
        let name = display_key(&raw_k);
        by_wave.entry(wave).or_default().push(name);
    }

    let mut extra_views = Vec::new();
    let mut remaining = MAX_VIEWS.saturating_sub(1);

    let schedule = if depth.include_steps() {
        if root
            .get("strict_dependencies")
            .is_some_and(|v| !v.is_array())
        {
            return Err(invalid_schedule());
        }
        let schedule = startup_schedule(slots_arr, strict_arr, &key_names)?;
        let id = schedule.id.clone();
        extra_views.push(schedule);
        remaining -= 1;
        Some(id)
    } else {
        None
    };

    // Tier 2A: Rollout verification pipeline view (Steps or Full)
    let step_view_id = if depth.include_steps() && remaining > 0 {
        remaining = remaining.saturating_sub(1);
        let deadlocked = avail_arr
            .iter()
            .filter(|a| a.get("deadlocked").and_then(Value::as_bool) == Some(true))
            .count();
        let single_gaps = avail_arr
            .iter()
            .filter(|a| a.get("single_slot_gap").and_then(Value::as_bool) == Some(true))
            .count();
        extra_views.push(View {
            id: "step-rollout-gates".to_owned(),
            title: clip_title("Step: rollout verification gates"),
            description: clip_desc("Four offline rollout verification gates: admission, strict DAG acyclicity, conflict checks, and OrchestratorRollout availability plus observations."),
            size: Size::Fit,
            layout: Layout::Architecture {
                groups: vec![
                    make_group("in", "Input", source_format),
                    make_group("gates", "Verification gates", "Static rollout checks"),
                    make_group("out", "Verdict", status),
                ],
                direction: Direction::Right,
            },
            nodes: vec![
                make_node("in".to_owned(), format!("Source ({source_format})"), format!("{} jobs; gen {generation}", slots_arr.len()), format!("Bounded {source_format} rollout input with {} selected jobs.", slots_arr.len()), Role::Input, Some("in".to_owned()), false, None),
                make_node("dag".to_owned(), "DAG and cycle gate".to_owned(), format!("{} waves; {} strict", by_wave.len(), strict_arr.len()), format!("Computes earliest legal startup waves ({} waves) across {} strict dependencies; strict cycles fail closed.", by_wave.len(), strict_arr.len()), Role::Backend, Some("gates".to_owned()), true, schedule),
                make_node("conf".to_owned(), "Port and mount conflicts".to_owned(), format!("{port_conflicts} port; {mount_conflicts} mount"), format!("Checks concurrent host port bindings ({port_conflicts} conflicts) and writable mounts ({mount_conflicts} conflicts)."), Role::Boundary, Some("gates".to_owned()), false, None),
                make_node("avail".to_owned(), "Availability and evidence".to_owned(), format!("{deadlocked} deadlock; {single_gaps} gap"), format!("Evaluates OrchestratorRollout bounds ({} services; {deadlocked} deadlocked; {single_gaps} single-slot gaps) and {} guard obligations ({} outstanding).", avail_arr.len(), obligations_arr.len(), outstanding_arr.len()), Role::Backend, Some("gates".to_owned()), true, None),
                make_node("verdict".to_owned(), format!("Verdict: {status}"), format!("{} outstanding", outstanding_arr.len()), format!("Offline rollout review status: {status}. Applied: false."), Role::Store, Some("out".to_owned()), false, None),
            ],
            edges: vec![
                make_edge("e1".to_owned(), "in".to_owned(), "dag".to_owned(), "jobs", "Extracts dependency graph.".to_owned(), Relation::Flow),
                make_edge("e2".to_owned(), "in".to_owned(), "conf".to_owned(), "bindings", "Checks port/mount collisions.".to_owned(), Relation::Flow),
                make_edge("e3".to_owned(), "dag".to_owned(), "avail".to_owned(), "waves", "Supplies consumer boundaries.".to_owned(), Relation::Flow),
                make_edge("e4".to_owned(), "conf".to_owned(), "verdict".to_owned(), "conflicts", "Reports static conflicts.".to_owned(), Relation::Flow),
                make_edge("e5".to_owned(), "avail".to_owned(), "verdict".to_owned(), status, "Reconciles observations and bounds.".to_owned(), Relation::Flow),
            ],
            notes: vec![format!("Status: {status}; port conflicts: {port_conflicts}; mount conflicts: {mount_conflicts}.")],
        });
        Some("step-rollout-gates".to_owned())
    } else {
        None
    };

    // Reserve all group links before allocating wave details. Larger schedules still
    // show every job in a named range even when the 32-view book cannot expand it.
    let grouped = by_wave.len() > MAX_GROUPS_PER_VIEW;
    let group_count = if grouped {
        by_wave
            .len()
            .div_ceil(MAX_GROUPS_PER_VIEW)
            .min(MAX_GROUPS_PER_VIEW)
    } else {
        0
    };
    let mut wave_view_ids = BTreeMap::new();
    if depth.include_structure() {
        for (&wave, jobs) in by_wave.iter().take(remaining.saturating_sub(group_count)) {
            let vid = format!("wave-{wave}");
            let mut wnodes = vec![make_node(
                "wave-root".to_owned(),
                format!("Wave {wave} boundary"),
                format!("{} job(s)", jobs.len()),
                format!(
                    "Earliest legal startup wave {wave} containing {} scheduled job(s).",
                    jobs.len()
                ),
                Role::Input,
                Some("wave".to_owned()),
                true,
                None,
            )];
            let mut wedges = Vec::new();
            let (shown_jobs, rest_jobs) = with_overflow(jobs, MAX_GROUPS_PER_VIEW);
            for (ji, jname) in shown_jobs.iter().enumerate() {
                let av = avail_arr
                    .iter()
                    .find(|a| a.get("service").and_then(Value::as_str) == Some(jname.as_str()));
                let (tech, desc) = if let Some(a) = av {
                    let desired = a.get("desired").and_then(Value::as_u64).unwrap_or(1);
                    let surge = a.get("surge").and_then(Value::as_u64).unwrap_or(0);
                    let floor = a.get("floor").and_then(Value::as_u64).unwrap_or(0);
                    let gap = a
                        .get("single_slot_gap")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let dead = a
                        .get("deadlocked")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let hosts = a
                        .get("full_overlap_hosts")
                        .and_then(Value::as_u64)
                        .unwrap_or_else(|| desired.saturating_add(surge));
                    (
                        format!("d={desired}; s={surge}; floor={floor}"),
                        format!(
                            "Service {jname} in wave {wave}. OrchestratorRollout: desired={desired}, surge={surge}, floor={floor}, single_slot_gap={gap}, deadlocked={dead}, full_overlap_hosts={hosts}."
                        ),
                    )
                } else {
                    (
                        format!("wave {wave}"),
                        format!("Scheduled job {jname} in wave {wave}."),
                    )
                };
                let nid = format!("job-{ji}");
                wnodes.push(make_node(
                    nid.clone(),
                    jname.clone(),
                    tech,
                    desc,
                    Role::Backend,
                    Some("jobs".to_owned()),
                    false,
                    None,
                ));
                wedges.push(make_edge(
                    format!("ew-{ji}"),
                    "wave-root".to_owned(),
                    nid,
                    "schedules",
                    format!("Schedules {jname} at wave {wave}."),
                    Relation::Reference,
                ));
            }
            if !rest_jobs.is_empty() {
                wnodes.push(make_node(
                    "job-more".to_owned(),
                    format!("More jobs (+{})", rest_jobs.len()),
                    format!("{} jobs", rest_jobs.len()),
                    format!("Additional wave {wave} jobs: {}.", rest_jobs.join(", ")),
                    Role::Optional,
                    Some("jobs".to_owned()),
                    false,
                    None,
                ));
                wedges.push(make_edge(
                    "ew-more".to_owned(),
                    "wave-root".to_owned(),
                    "job-more".to_owned(),
                    &format!("+{} jobs", rest_jobs.len()),
                    "Additional wave jobs.".to_owned(),
                    Relation::Reference,
                ));
            }
            wave_view_ids.insert(wave, vid.clone());
            extra_views.push(View {
                id: vid,
                title: clip_title(&format!("Wave {wave}: services and availability")),
                description: clip_desc(&format!(
                    "Services, formal rollout availability bounds, and obligations at startup wave {wave}."
                )),
                size: Size::Fit,
                layout: Layout::Architecture {
                    groups: vec![
                        make_group("wave", "Startup wave", &format!("Wave {wave}")),
                        make_group("jobs", "Scheduled services", "OrchestratorRollout bounds"),
                    ],
                    direction: Direction::Right,
                },
                nodes: wnodes,
                edges: wedges,
                notes: vec![format!("{} job(s) in wave {wave}.", jobs.len())],
            });
        }
    }

    let mut ov_nodes = Vec::new();
    let mut ov_edges = Vec::new();
    let use_service_nodes =
        !grouped && slots_arr.len() <= 7 && strict_arr.len() <= 11 && !slots_arr.is_empty();

    if use_service_nodes {
        let mut nid_by_key: BTreeMap<String, String> = BTreeMap::new();
        for (idx, slot) in slots_arr.iter().enumerate() {
            let wave = slot.get("wave").and_then(Value::as_u64).unwrap_or(0);
            let raw_k = slot
                .get("key")
                .map(format_rollout_key)
                .unwrap_or_else(|| format!("job-{idx}"));
            let name = display_key(&raw_k);
            let nid = safe_id("job", &name, idx);
            let child = wave_view_ids.get(&wave).cloned();
            ov_nodes.push(make_node(
                nid.clone(),
                name.clone(),
                format!("Wave {wave}"),
                format!("Service {name} (key {raw_k}) scheduled at earliest wave {wave}."),
                if wave == 0 {
                    Role::Input
                } else {
                    Role::Backend
                },
                Some("waves".to_owned()),
                wave == 0 && idx == 0,
                child,
            ));
            nid_by_key.insert(raw_k, nid);
        }
        for (ei, edge) in strict_arr.iter().enumerate() {
            let prov = edge
                .get("provider")
                .map(format_rollout_key)
                .unwrap_or_default();
            let cons = edge
                .get("consumer")
                .map(format_rollout_key)
                .unwrap_or_default();
            let mode = edge.get("mode").and_then(Value::as_str).unwrap_or("order");
            if let (Some(from_id), Some(to_id)) = (nid_by_key.get(&prov), nid_by_key.get(&cons)) {
                ov_edges.push(make_edge(
                    format!("e-dep-{ei}"),
                    from_id.clone(),
                    to_id.clone(),
                    mode,
                    format!(
                        "Strict {mode} dependency from {} to {}.",
                        display_key(&prov),
                        display_key(&cons)
                    ),
                    Relation::Dependency,
                ));
            }
        }
    } else {
        ov_nodes = if grouped {
            grouped_waves(&by_wave, &wave_view_ids, &mut extra_views)
        } else {
            by_wave
                .iter()
                .map(|(&wave, jobs)| wave_summary(wave, jobs, wave_view_ids.get(&wave).cloned()))
                .collect()
        };
        ov_edges = wave_precedence(&ov_nodes);
    }

    // A single wave also needs a directed link for topology exchange.
    if ov_edges.is_empty()
        && let Some(node) = ov_nodes.first()
    {
        ov_edges.push(make_edge(
            "e-review".to_owned(),
            node.id.clone(),
            "rollout-gate".to_owned(),
            "review",
            "Review the startup schedule.".to_owned(),
            Relation::Reference,
        ));
    }

    // Add rollout gate summary node when room permits (links to step-rollout-gates in steps/full).
    if ov_nodes.len() < 9 {
        ov_nodes.push(make_node(
            "rollout-gate".to_owned(),
            format!("Rollout check: {status}"),
            format!("{} obligations; {} conflicts", obligations_arr.len(), port_conflicts + mount_conflicts),
            format!(
                "Offline rollout review status: {status}; {} guard obligations ({} outstanding); {} port conflicts; {} mount conflicts.",
                obligations_arr.len(),
                outstanding_arr.len(),
                port_conflicts,
                mount_conflicts
            ),
            Role::Store,
            Some("verdict".to_owned()),
            ov_nodes.iter().filter(|n| n.focal).count() < 2,
            step_view_id,
        ));
    }

    let mut notes = vec![format!(
        "Depth: {}; generation {generation}; applied: false.",
        depth.as_str()
    )];
    if depth.include_structure() && wave_view_ids.len() < by_wave.len() {
        notes.push(format!(
            "{} of {} waves have individual detail views within the {MAX_VIEWS}-view limit.",
            wave_view_ids.len(),
            by_wave.len()
        ));
    }
    let title = format!("Rollout waves ({source_format}; {status})");
    let desc = format!(
        "Offline critx.rollout-review/1 startup waves ({} jobs across {} waves, status {status}); depth: {}.",
        slots_arr.len(),
        by_wave.len(),
        depth.as_str()
    );

    let mut views = vec![View {
        id: "overview".to_owned(),
        title: clip_title(&title),
        description: clip_desc(&desc),
        size: Size::Fit,
        layout: Layout::Architecture {
            groups: vec![
                make_group("waves", "Startup waves", "Earliest legal precedence slots"),
                make_group(
                    "verdict",
                    "Rollout verification",
                    "Obligations, conflicts, and bounds",
                ),
            ],
            direction: Direction::Right,
        },
        nodes: ov_nodes,
        edges: ov_edges,
        notes,
    }];
    views.extend(extra_views);

    let book = Book {
        interactive: None,
        format: "regen.diagram/1".to_owned(),
        id: "rollout-review-diagram".to_owned(),
        title: sanitize_text(&title, 120, "Rollout review"),
        description: clip_desc(&desc),
        root: "overview".to_owned(),
        views,
        palette: None,
    };
    finish_book(book, "critx.rollout-review/1", limits, cancel)
}

#[derive(Clone, Debug)]
struct RepoUnit {
    id: String,
    label: String,
    technical: String,
    description: String,
    parent: Option<String>,
    role: Role,
    forged: bool,
}

#[derive(Clone, Debug)]
struct RepoLink {
    from: String,
    to: String,
    label: String,
    description: String,
    relation: Relation,
}

fn str_any<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| val.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn collect_forged_notes(val: &Value) -> (BTreeMap<String, Vec<String>>, Vec<String>) {
    let mut by_target: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut global = Vec::new();
    for key in ["annotations", "forge", "forged"] {
        let Some(section) = val.get(key) else {
            continue;
        };
        match section {
            Value::Array(items) => {
                for item in items {
                    if let Some(s) = item.as_str() {
                        let cleaned = sanitize_text(s, 320, "");
                        if !cleaned.is_empty() {
                            global.push(cleaned);
                        }
                        continue;
                    }
                    let note =
                        str_any(item, &["note", "summary", "description", "detail", "label"])
                            .unwrap_or("");
                    let author = str_any(item, &["author", "origin", "by"]);
                    let boundary = str_any(item, &["boundary", "contract", "kind"]);
                    let mut line = String::new();
                    if let Some(b) = boundary {
                        let _ = write!(line, "[{b}] ");
                    }
                    if let Some(status) = str_any(item, &["status"]) {
                        let _ = write!(line, "[{status}] ");
                    }
                    line.push_str(&sanitize_text(note, 280, ""));
                    if let Some(invariants) = item.get("invariants").and_then(Value::as_array) {
                        for invariant in invariants.iter().filter_map(Value::as_str) {
                            let _ =
                                write!(line, " Invariant: {}", sanitize_text(invariant, 280, ""));
                        }
                    }
                    if line.is_empty() {
                        continue;
                    }
                    if let Some(a) = author {
                        let _ = write!(line, " ({a})");
                    }
                    if let Some(target) = str_any(
                        item,
                        &["target_id", "target", "node", "package", "module", "id"],
                    ) {
                        by_target.entry(target.to_owned()).or_default().push(line);
                    } else {
                        global.push(line);
                    }
                }
            }
            Value::Object(map) => {
                if let Some(inner) = map.get("annotations").or_else(|| map.get("notes"))
                    && inner.is_array()
                {
                    let wrapped = serde_json::json!({"annotations": inner});
                    let (sub_map, sub_global) = collect_forged_notes(&wrapped);
                    for (k, v) in sub_map {
                        by_target.entry(k).or_default().extend(v);
                    }
                    global.extend(sub_global);
                } else {
                    for (target, entry) in map {
                        let text = entry.as_str().or_else(|| {
                            str_any(entry, &["note", "summary", "description", "label"])
                        });
                        if let Some(t) = text {
                            let cleaned = sanitize_text(t, 280, "");
                            if !cleaned.is_empty() {
                                by_target.entry(target.clone()).or_default().push(cleaned);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (by_target, global)
}

fn enrich_desc(base: String, id: &str, notes: &BTreeMap<String, Vec<String>>) -> (String, bool) {
    if let Some(entries) = notes.get(id)
        && !entries.is_empty()
    {
        let joined = entries.join(" | ");
        (format!("{base} Architectural overlay: {joined}"), true)
    } else {
        (base, false)
    }
}

fn relation_for(raw: &str) -> Relation {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("dep")
        || lower.contains("use")
        || lower.contains("import")
        || lower.contains("call")
    {
        Relation::Dependency
    } else if lower.contains("flow")
        || lower.contains("deriv")
        || lower.contains("emit")
        || lower.contains("produc")
        || lower.contains("stage")
    {
        Relation::Flow
    } else {
        Relation::Reference
    }
}

fn add_repo_links(links: &[RepoLink], ids: &BTreeMap<&str, String>, edges: &mut Vec<Edge>) {
    let mut seen = BTreeSet::new();
    for (i, link) in links.iter().enumerate() {
        if edges.len() >= 12 {
            break;
        }
        if let (Some(a), Some(b)) = (ids.get(link.from.as_str()), ids.get(link.to.as_str()))
            && a != b
            && seen.insert((a, b))
        {
            edges.push(make_edge(
                format!("link-{i}"),
                a.clone(),
                b.clone(),
                &link.label,
                link.description.clone(),
                link.relation,
            ));
        }
    }
}

/// Prefer an exact node ID, then the longest matching path component prefix.
/// A member such as "crates/app" must not also match "crates/apple".
fn subsystem_for<'a>(members: &BTreeMap<&str, &'a str>, id: &str, path: &str) -> Option<&'a str> {
    if let Some(sub) = members.get(id) {
        return Some(sub);
    }
    let mut candidate = path;
    while !candidate.is_empty() {
        if let Some(sub) = members.get(candidate) {
            return Some(sub);
        }
        candidate = candidate.rsplit_once('/')?.0;
    }
    None
}

fn repo_array<'a>(val: &'a Value, key: &str) -> Result<&'a [Value]> {
    match val.get(key) {
        None => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        _ => Err(invalid(
            "diagram_repo_graph_schema",
            format!("{key} must be an array"),
        )),
    }
}

/// Index package identities before visiting any modules. The scanner emits
/// "pkg:name" as the node ID but "name" as the owner, often much earlier.
fn package_owners<'a>(
    nodes: &'a [Value],
    links: &'a [RepoLink],
) -> Result<BTreeMap<&'a str, &'a str>> {
    let mut owners = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for node in nodes {
        let id = str_any(node, &["id", "name"]).ok_or_else(|| {
            invalid(
                "diagram_repo_graph_schema",
                "each repository node needs a nonempty id",
            )
        })?;
        if !ids.insert(id) {
            return Err(invalid(
                "diagram_repo_graph_schema",
                "duplicate repository node id",
            ));
        }
        if matches!(
            str_any(node, &["kind", "level", "type"]),
            Some("package" | "crate")
        ) {
            owners.insert(id, id);
            if let Some(name) = id.strip_prefix("pkg:") {
                owners.insert(name, id);
            }
        }
    }
    for node in nodes {
        if let Some(id) = str_any(node, &["id", "name"])
            && let Some(name) = str_any(node, &["package", "crate", "parent", "owner"])
            && let Some(&owner) = owners.get(name)
        {
            owners.entry(id).or_insert(owner);
        }
    }
    // A package can own a module, which in turn contains a test. Keep
    // unscoped requirements and assurance claims at workspace scope.
    for prefix in ["pkg:", "mod:"] {
        for link in links {
            if link.label == "contains"
                && link.from.starts_with(prefix)
                && let Some(&owner) = owners.get(link.from.as_str())
            {
                owners.entry(link.to.as_str()).or_insert(owner);
            }
        }
    }
    Ok(owners)
}

impl RepoUnit {
    fn kind(&self) -> &str {
        self.technical
            .split_once(';')
            .map_or(&self.technical, |(kind, _)| kind)
    }
}

/// Reserve workspace and dependency anchors, then sample each binding kind
/// across owners before filling the remaining package slots.
fn visible_owners<'a>(
    packages: &'a BTreeMap<String, RepoUnit>,
    bindings: &BTreeMap<String, Vec<RepoUnit>>,
    links: &'a [RepoLink],
    limit: usize,
) -> BTreeSet<&'a str> {
    let mut visible = BTreeSet::new();
    if packages.contains_key(WORKSPACE) {
        visible.insert(WORKSPACE);
    }
    let mut dependencies = links.iter().filter(|link| {
        link.label == "depends_on"
            && link.from != link.to
            && packages.contains_key(&link.from)
            && packages.contains_key(&link.to)
    });
    if let Some(first) = dependencies.next() {
        visible.insert(first.from.as_str());
        visible.insert(first.to.as_str());
    }
    let mut representatives = BTreeMap::new();
    for (id, items) in bindings {
        if let Some((owner, _)) = packages.get_key_value(id) {
            for item in items {
                let key = item.kind();
                if visible.contains(owner.as_str()) {
                    representatives.insert(key, owner.as_str());
                } else {
                    representatives.entry(key).or_insert(owner.as_str());
                }
            }
        }
    }
    let owners = ["requirement", "test", "gsn_goal", "gsn_solution", "symbol"]
        .into_iter()
        .filter_map(|kind| representatives.get(kind).copied());
    let annotated = packages
        .values()
        .filter(|p| p.forged)
        .map(|p| p.id.as_str());
    let endpoints = dependencies.flat_map(|link| [link.from.as_str(), link.to.as_str()]);
    for owner in owners
        .chain(annotated)
        .chain(endpoints)
        .chain(packages.keys().map(String::as_str))
    {
        if visible.len() >= limit {
            break;
        }
        visible.insert(owner);
    }
    visible
}

/// Preserve directed cross-view references as text instead of inventing an
/// edge to an unrelated package. In-view references are drawn as edges.
fn binding_notes(
    owner: &str,
    count: usize,
    ids: &BTreeMap<&str, String>,
    links: &[RepoLink],
) -> Vec<String> {
    let mut notes = vec![format!(
        "{count} bound item(s) on {}.",
        sanitize_text(owner, 160, "workspace")
    )];
    let mut seen = BTreeSet::new();
    for link in links {
        if matches!(
            link.label.as_str(),
            "implements_requirement" | "verifies_requirement" | "evidences_goal" | "declared_link"
        ) && ids.contains_key(link.from.as_str()) != ids.contains_key(link.to.as_str())
            && seen.insert(&link.label)
        {
            notes.push(format!(
                "{} {} {}",
                sanitize_text(&link.from, 450, "source"),
                link.label,
                sanitize_text(&link.to, 450, "target")
            ));
        }
    }
    notes
}

/// Pick representatives of every kind before filling spare slots. A large
/// symbol list cannot hide tests, requirements or either GSN kind.
fn prioritize_kinds(units: &mut Vec<RepoUnit>) {
    units.sort_by(|a, b| (!a.forged, &a.id).cmp(&(!b.forged, &b.id)));
    let mut kinds = BTreeSet::new();
    let (mut first, rest): (Vec<_>, Vec<_>) = units
        .drain(..)
        .partition(|unit| kinds.insert(unit.kind().to_owned()));
    first.extend(rest);
    *units = first;
}

const WORKSPACE: &str = ""; // No graph node may have an empty ID.

/// Project a Workflow repository graph as nested, byte-weighted directories.
/// Summary shows the root, steps adds one level, and structure and full
/// follow all directory levels within the diagram limits.
///
/// # Errors
/// Returns an error for malformed graphs, unsupported formats, exceeded
/// resource budgets, or cancellation.
pub fn repo_graph_to_bubble_book(
    bytes: &[u8],
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let source = repository::Source::read(bytes, limits, cancel)?;
    if source.profile == repository::LEGACY {
        bubbles::project(&source.graph, depth, limits, cancel)
    } else {
        bubbles::semantic::project(&source, true, depth, limits, cancel)
    }
}

/// Generate a bounded architecture book from an observed graph and optional
/// architectural overlay, a historical graph or a `ReGen` evidence graph.
///
/// # Errors
/// Returns a fail-closed input diagnostic if the JSON document is empty, exceeds bounded
/// admission ceilings, declares an unsupported format, or contains zero graph elements.
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: deterministic four-depth repository overview projection from critx.repo-graph/1 and regen.graph/1 within 9-node/12-edge view bounds"
)]
pub fn from_repo_graph(
    bytes: &[u8],
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let source = repository::Source::read(bytes, limits, cancel)?;
    if source.profile == repository::OBSERVED {
        return bubbles::semantic::project(&source, false, depth, limits, cancel);
    }
    let val = source.graph;
    let detected_profile = source.profile;

    let repo_title = str_any(&val, &["workspace_name", "title", "name", "repo"])
        .or_else(|| {
            val.get("repository").and_then(|r| {
                r.as_str()
                    .or_else(|| str_any(r, &["title", "name", "id", "root"]))
            })
        })
        .unwrap_or(if detected_profile == "regen.graph/1" {
            "Evidence graph overview"
        } else {
            "Repository architecture"
        });

    let (forged_notes, global_notes) = collect_forged_notes(&val);
    let mut subsystems: BTreeMap<String, RepoUnit> = BTreeMap::new();
    let mut packages: BTreeMap<String, RepoUnit> = BTreeMap::new();
    let mut stages: Vec<RepoUnit> = Vec::new();
    let mut modules_by_pkg: BTreeMap<String, Vec<RepoUnit>> = BTreeMap::new();
    let mut bindings_by_owner: BTreeMap<String, Vec<RepoUnit>> = BTreeMap::new();
    let mut raw_links: Vec<RepoLink> = Vec::new();

    if detected_profile == "regen.graph/1" {
        if let Some(nodes) = val.get("nodes").and_then(Value::as_array) {
            for (idx, n) in nodes.iter().enumerate() {
                let id = str_any(n, &["id"]).map_or_else(|| format!("node-{idx}"), str::to_owned);
                let label = str_any(n, &["label"]).unwrap_or(&id).to_owned();
                let avail = str_any(n, &["availability"]).unwrap_or("available");
                let kind = n
                    .get("subject")
                    .and_then(|s| str_any(s, &["kind"]))
                    .unwrap_or("artifact");
                let role = match kind {
                    "capability" => Role::Input,
                    "domain" => Role::Boundary,
                    "engine" => Role::Backend,
                    _ => Role::Store,
                };
                subsystems
                    .entry(kind.to_owned())
                    .or_insert_with(|| RepoUnit {
                        id: kind.to_owned(),
                        label: format!("{kind} layer"),
                        technical: "regen.graph/1 subject".to_owned(),
                        description: format!("Evidence graph nodes in subject class {kind}."),
                        parent: None,
                        role,
                        forged: false,
                    });
                let base_desc =
                    format!("Graph node {label} ({id}); kind: {kind}; availability: {avail}.");
                let (desc, forged) = enrich_desc(base_desc, &id, &forged_notes);
                packages.insert(
                    id.clone(),
                    RepoUnit {
                        id: id.clone(),
                        label,
                        technical: format!("{kind}; {avail}"),
                        description: desc,
                        parent: Some(kind.to_owned()),
                        role,
                        forged,
                    },
                );
                if let Some(subj) = n.get("subject") {
                    let detail_label = subj
                        .pointer("/profile/id")
                        .or_else(|| subj.pointer("/artifact/id"))
                        .or_else(|| subj.pointer("/model/id"))
                        .or_else(|| subj.pointer("/owner/id"))
                        .and_then(Value::as_str)
                        .unwrap_or(kind);
                    modules_by_pkg
                        .entry(id.clone())
                        .or_default()
                        .push(RepoUnit {
                            id: format!("{id}-subject"),
                            label: detail_label.to_owned(),
                            technical: kind.to_owned(),
                            description: format!(
                                "Bound {kind} subject {detail_label} of node {id}."
                            ),
                            parent: Some(id),
                            role,
                            forged: false,
                        });
                }
            }
        }
        if let Some(edges) = val.get("edges").and_then(Value::as_array) {
            let mut seen_tx = BTreeSet::new();
            for (ei, e) in edges.iter().enumerate() {
                let from = str_any(e, &["from"]).unwrap_or("").to_owned();
                let to = str_any(e, &["to"]).unwrap_or("").to_owned();
                let rel = str_any(e, &["relation"]).unwrap_or("derivation");
                let tx_id = e
                    .pointer("/transformation/id")
                    .and_then(Value::as_str)
                    .unwrap_or("tx");
                let op_id = e
                    .pointer("/transformation/operation/id")
                    .and_then(Value::as_str)
                    .unwrap_or(rel);
                if !from.is_empty() && !to.is_empty() {
                    raw_links.push(RepoLink {
                        from: from.clone(),
                        to: to.clone(),
                        label: rel.to_owned(),
                        description: format!(
                            "Graph {rel} edge from {from} to {to} via {op_id} ({tx_id})."
                        ),
                        relation: relation_for(rel),
                    });
                }
                if seen_tx.insert(tx_id.to_owned()) {
                    stages.push(RepoUnit {
                        id: format!("tx-{ei}"),
                        label: op_id.to_owned(),
                        technical: rel.to_owned(),
                        description: format!(
                            "Transformation {tx_id} ({op_id}) connecting {from} to {to}."
                        ),
                        parent: Some(from.clone()),
                        role: Role::Backend,
                        forged: false,
                    });
                }
                if let Some(evs) = e.get("evidence").and_then(Value::as_array) {
                    for (vi, ev) in evs.iter().take(4).enumerate() {
                        let dim = str_any(ev, &["dimension"]).unwrap_or("evidence");
                        let st = str_any(ev, &["verdict", "status"]).unwrap_or("recorded");
                        bindings_by_owner
                            .entry(to.clone())
                            .or_default()
                            .push(RepoUnit {
                                id: format!("ev-{ei}-{vi}"),
                                label: format!("{dim}: {st}"),
                                technical: "evidence".to_owned(),
                                description: format!(
                                    "Transformation {tx_id} evidence dimension {dim} ({st})."
                                ),
                                parent: Some(to.clone()),
                                role: Role::Store,
                                forged: false,
                            });
                    }
                }
            }
        }
    } else {
        // critx.repo-graph/1: support explicit subsystems/packages/crates/modules/workflows/bindings AND/OR flat nodes[].
        let mut members = BTreeMap::new();
        for (idx, s) in repo_array(&val, "subsystems")?.iter().enumerate() {
            let id =
                str_any(s, &["id", "name"]).map_or_else(|| format!("sub-{idx}"), str::to_owned);
            if let Some(key) = str_any(s, &["id", "name"]) {
                for member in repo_array(s, "members")? {
                    let path = member.as_str().ok_or_else(|| {
                        invalid(
                            "diagram_repo_graph_schema",
                            "subsystem members must be IDs or paths",
                        )
                    })?;
                    members.insert(path.trim_end_matches('/'), key);
                }
            }
            let label = str_any(s, &["label", "title", "name"])
                .unwrap_or(&id)
                .to_owned();
            let summary =
                str_any(s, &["description", "summary", "role"]).unwrap_or("Repository subsystem.");
            let target = format!("subsystem:{id}");
            let (desc, forged) = enrich_desc(
                summary.to_owned(),
                if forged_notes.contains_key(&target) {
                    &target
                } else {
                    &id
                },
                &forged_notes,
            );
            subsystems.insert(
                id.clone(),
                RepoUnit {
                    id,
                    label,
                    technical: str_any(s, &["role", "layer", "kind"])
                        .unwrap_or("subsystem")
                        .to_owned(),
                    description: desc,
                    parent: None,
                    role: Role::Backend,
                    forged: forged || s.get("forged").and_then(Value::as_bool).unwrap_or(false),
                },
            );
        }

        for pkg_key in ["packages", "crates"] {
            if let Some(arr) = val.get(pkg_key).and_then(Value::as_array) {
                for (idx, p) in arr.iter().enumerate() {
                    let id = str_any(p, &["id", "name"])
                        .map_or_else(|| format!("pkg-{idx}"), str::to_owned);
                    let label = str_any(p, &["label", "name"]).unwrap_or(&id).to_owned();
                    let sub = subsystem_for(
                        &members,
                        &id,
                        str_any(p, &["path", "manifest"]).unwrap_or(""),
                    )
                    .or_else(|| str_any(p, &["subsystem", "parent", "layer", "group", "category"]))
                    .map(str::to_owned);
                    if let Some(ref sid) = sub {
                        subsystems.entry(sid.clone()).or_insert_with(|| RepoUnit {
                            id: sid.clone(),
                            label: sid.clone(),
                            technical: "subsystem".to_owned(),
                            description: format!("Subsystem {sid}."),
                            parent: None,
                            role: Role::Backend,
                            forged: false,
                        });
                    }
                    let kind = str_any(p, &["kind", "type", "language"]).unwrap_or("package");
                    let path = str_any(p, &["path", "manifest"]).unwrap_or("");
                    let tech = if path.is_empty() {
                        kind.to_owned()
                    } else {
                        format!("{kind}; {path}")
                    };
                    let summary = str_any(p, &["description", "summary", "purpose"])
                        .map_or_else(|| format!("Package {label}."), str::to_owned);
                    let (desc, forged) = enrich_desc(summary, &id, &forged_notes);
                    let role =
                        if kind.contains("cli") || kind.contains("bin") || kind.contains("app") {
                            Role::Input
                        } else if kind.contains("core")
                            || kind.contains("contract")
                            || kind.contains("store")
                        {
                            Role::Store
                        } else {
                            Role::Backend
                        };
                    packages.insert(
                        id.clone(),
                        RepoUnit {
                            id: id.clone(),
                            label: label.clone(),
                            technical: tech,
                            description: desc,
                            parent: sub,
                            role,
                            forged: forged
                                || p.get("forged").and_then(Value::as_bool).unwrap_or(false),
                        },
                    );

                    // Nested modules/contracts inside package
                    for (mkey, mrole, mtag) in [
                        ("modules", Role::Backend, "module"),
                        ("contracts", Role::Store, "contract"),
                        ("interfaces", Role::Boundary, "interface"),
                    ] {
                        if let Some(marr) = p.get(mkey).and_then(Value::as_array) {
                            for (mi, m) in marr.iter().take(24).enumerate() {
                                let (mid, mlabel, mdesc, mtech) = if let Some(s) = m.as_str() {
                                    (
                                        format!("{id}-{mtag}-{mi}"),
                                        s.to_owned(),
                                        format!("{mtag} {s} in package {label}."),
                                        mtag.to_owned(),
                                    )
                                } else {
                                    let mid = str_any(m, &["id", "name", "path"])
                                        .map_or_else(|| format!("{id}-{mtag}-{mi}"), str::to_owned);
                                    let mlabel = str_any(m, &["label", "name", "id"])
                                        .unwrap_or(&mid)
                                        .to_owned();
                                    let mpath = str_any(m, &["path"]).unwrap_or(mtag);
                                    let msum = str_any(m, &["description", "summary"]).map_or_else(
                                        || format!("{mtag} {mlabel} in {label}."),
                                        str::to_owned,
                                    );
                                    (mid, mlabel, msum, mpath.to_owned())
                                };
                                let (edesc, mforged) = enrich_desc(mdesc, &mid, &forged_notes);
                                modules_by_pkg
                                    .entry(id.clone())
                                    .or_default()
                                    .push(RepoUnit {
                                        id: mid,
                                        label: mlabel,
                                        technical: mtech,
                                        description: edesc,
                                        parent: Some(id.clone()),
                                        role: mrole,
                                        forged: mforged,
                                    });
                            }
                        }
                    }

                    // Nested symbols/tests/requirements/gsn inside package
                    for (bkey, brole, btag) in [
                        ("symbols", Role::Backend, "symbol"),
                        ("tests", Role::Boundary, "test"),
                        ("requirements", Role::Input, "requirement"),
                        ("gsn", Role::Store, "gsn"),
                    ] {
                        if let Some(barr) = p.get(bkey).and_then(Value::as_array) {
                            for (bi, b) in barr.iter().take(16).enumerate() {
                                let (bid, blabel, bdesc) = if let Some(s) = b.as_str() {
                                    (
                                        format!("{id}-{btag}-{bi}"),
                                        s.to_owned(),
                                        format!("Bound {btag} {s} for package {label}."),
                                    )
                                } else {
                                    let bid = str_any(b, &["id", "name"])
                                        .map_or_else(|| format!("{id}-{btag}-{bi}"), str::to_owned);
                                    let blabel = str_any(b, &["label", "name", "id"])
                                        .unwrap_or(&bid)
                                        .to_owned();
                                    let bsum = str_any(b, &["description", "statement", "summary"])
                                        .map_or_else(
                                            || format!("Bound {btag} {blabel} for {label}."),
                                            str::to_owned,
                                        );
                                    (bid, blabel, bsum)
                                };
                                let (edesc, bforged) = enrich_desc(bdesc, &bid, &forged_notes);
                                bindings_by_owner
                                    .entry(id.clone())
                                    .or_default()
                                    .push(RepoUnit {
                                        id: bid,
                                        label: blabel,
                                        technical: btag.to_owned(),
                                        description: edesc,
                                        parent: Some(id.clone()),
                                        role: brole,
                                        forged: bforged,
                                    });
                            }
                        }
                    }
                }
            }
        }

        // Top-level modules[] and contracts[]
        for (mkey, mrole, mtag) in [
            ("modules", Role::Backend, "module"),
            ("contracts", Role::Store, "contract"),
        ] {
            if let Some(marr) = val.get(mkey).and_then(Value::as_array) {
                for (mi, m) in marr.iter().take(128).enumerate() {
                    let mid = str_any(m, &["id", "name", "path"])
                        .map_or_else(|| format!("{mtag}-{mi}"), str::to_owned);
                    let mlabel = str_any(m, &["label", "name", "id"])
                        .unwrap_or(&mid)
                        .to_owned();
                    let owner = str_any(m, &["package", "crate", "parent", "subsystem"])
                        .or_else(|| packages.keys().next().map(String::as_str))
                        .unwrap_or("root")
                        .to_owned();
                    let mpath = str_any(m, &["path", "kind"]).unwrap_or(mtag).to_owned();
                    let msum = str_any(m, &["description", "summary"])
                        .map_or_else(|| format!("{mtag} {mlabel} ({owner})."), str::to_owned);
                    let (edesc, mforged) = enrich_desc(msum, &mid, &forged_notes);
                    let list = modules_by_pkg.entry(owner.clone()).or_default();
                    if !list.iter().any(|existing| existing.id == mid) {
                        list.push(RepoUnit {
                            id: mid.clone(),
                            label: mlabel.clone(),
                            technical: mpath,
                            description: edesc,
                            parent: Some(owner.clone()),
                            role: mrole,
                            forged: mforged,
                        });
                    }
                    for (bkey, brole, btag) in [
                        ("symbols", Role::Backend, "symbol"),
                        ("tests", Role::Boundary, "test"),
                        ("requirements", Role::Input, "requirement"),
                        ("gsn", Role::Store, "gsn"),
                    ] {
                        if let Some(barr) = m.get(bkey).and_then(Value::as_array) {
                            for (bi, b) in barr.iter().take(8).enumerate() {
                                let blabel = b
                                    .as_str()
                                    .or_else(|| str_any(b, &["label", "name", "id"]))
                                    .unwrap_or(btag)
                                    .to_owned();
                                bindings_by_owner.entry(owner.clone()).or_default().push(
                                    RepoUnit {
                                        id: format!("{mid}-{btag}-{bi}"),
                                        label: blabel.clone(),
                                        technical: format!("{btag}; {mlabel}"),
                                        description: format!(
                                            "Bound {btag} {blabel} on module {mlabel}."
                                        ),
                                        parent: Some(mid.clone()),
                                        role: brole,
                                        forged: false,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        // Top-level bindings arrays (symbols, tests, requirements, gsn)
        for (bkey, brole, btag) in [
            ("symbols", Role::Backend, "symbol"),
            ("tests", Role::Boundary, "test"),
            ("requirements", Role::Input, "requirement"),
            ("gsn", Role::Store, "gsn"),
        ] {
            if let Some(barr) = val.get(bkey).and_then(Value::as_array) {
                for (bi, b) in barr.iter().take(64).enumerate() {
                    let bid = b
                        .as_str()
                        .or_else(|| str_any(b, &["id", "name"]))
                        .map_or_else(|| format!("{btag}-{bi}"), str::to_owned);
                    let blabel = b
                        .as_str()
                        .or_else(|| str_any(b, &["label", "name", "id"]))
                        .unwrap_or(&bid)
                        .to_owned();
                    let owner = if b.is_object() {
                        str_any(b, &["package", "crate", "module", "target", "owner"])
                    } else {
                        None
                    }
                    .or_else(|| packages.keys().next().map(String::as_str))
                    .unwrap_or("root")
                    .to_owned();
                    let bsum = if b.is_object() {
                        str_any(b, &["description", "statement", "summary"])
                    } else {
                        None
                    }
                    .map_or_else(|| format!("Bound {btag} {blabel}."), str::to_owned);
                    let (edesc, bforged) = enrich_desc(bsum, &bid, &forged_notes);
                    let list = bindings_by_owner.entry(owner.clone()).or_default();
                    if !list.iter().any(|x| x.id == bid) {
                        list.push(RepoUnit {
                            id: bid,
                            label: blabel,
                            technical: btag.to_owned(),
                            description: edesc,
                            parent: Some(owner),
                            role: brole,
                            forged: bforged,
                        });
                    }
                }
            }
        }

        // Top-level workflows / stages / pipelines
        for wkey in ["workflows", "stages", "pipelines"] {
            if let Some(warr) = val.get(wkey).and_then(Value::as_array) {
                for (wi, w) in warr.iter().take(16).enumerate() {
                    let wid = w
                        .as_str()
                        .or_else(|| str_any(w, &["id", "name"]))
                        .map_or_else(|| format!("stage-{wi}"), str::to_owned);
                    let wlabel = w
                        .as_str()
                        .or_else(|| str_any(w, &["label", "title", "name", "id"]))
                        .unwrap_or(&wid)
                        .to_owned();
                    let wtech = if w.is_object() {
                        str_any(w, &["command", "tool", "kind"]).unwrap_or("workflow")
                    } else {
                        "workflow"
                    };
                    let wdesc = if w.is_object() {
                        str_any(w, &["description", "summary"])
                    } else {
                        None
                    }
                    .map_or_else(|| format!("Workflow stage {wlabel}."), str::to_owned);
                    let (edesc, wforged) = enrich_desc(wdesc, &wid, &forged_notes);
                    stages.push(RepoUnit {
                        id: wid,
                        label: wlabel,
                        technical: wtech.to_owned(),
                        description: edesc,
                        parent: None,
                        role: Role::Boundary,
                        forged: wforged,
                    });
                }
            }
        }

        // Index all edges before assigning owners. The emitter sorts by source
        // ID, so dependencies can follow thousands of module imports.
        for e in repo_array(&val, "edges")? {
            let (Some(from), Some(to)) = (
                str_any(e, &["from", "source", "caller", "consumer"]),
                str_any(e, &["to", "target", "callee", "provider"]),
            ) else {
                return Err(invalid(
                    "diagram_repo_graph_schema",
                    "each repository edge needs from and to",
                ));
            };
            let kind = str_any(e, &["kind", "relation", "type", "label"]).unwrap_or("depends");
            let kind = if matches!(kind, "forged_link" | "ForgedLink") {
                "declared_link"
            } else {
                kind
            };
            let desc = str_any(e, &["description", "detail", "reason"]).map_or_else(
                || format!("{kind} edge from {from} to {to}."),
                str::to_owned,
            );
            raw_links.push(RepoLink {
                from: from.to_owned(),
                to: to.to_owned(),
                label: kind.to_owned(),
                description: desc,
                relation: relation_for(kind),
            });
        }
        raw_links.sort_by(|a, b| {
            (a.label != "depends_on", &a.from, &a.to, &a.label).cmp(&(
                b.label != "depends_on",
                &b.from,
                &b.to,
                &b.label,
            ))
        });
        let nodes = repo_array(&val, "nodes")?;
        let owners = package_owners(nodes, &raw_links)?;
        for n in nodes {
            let Some(id) = str_any(n, &["id", "name"]) else {
                continue;
            };
            let kind = str_any(n, &["kind", "level", "type"]).ok_or_else(|| {
                invalid(
                    "diagram_repo_graph_schema",
                    "each repository node needs a kind",
                )
            })?;
            let label = str_any(n, &["label", "title", "name"]).unwrap_or(id);
            let path = str_any(n, &["path"]).unwrap_or("");
            let summary = str_any(n, &["description", "summary", "statement"])
                .map_or_else(|| format!("{kind} {label}."), str::to_owned);
            let (description, annotated) = enrich_desc(summary, id, &forged_notes);
            let owner = owners
                .get(id)
                .copied()
                .or_else(|| str_any(n, &["package", "crate", "parent", "owner"]))
                .unwrap_or(WORKSPACE);
            let subsystem = subsystem_for(&members, id, path);
            let mut unit = RepoUnit {
                id: id.to_owned(),
                label: label.to_owned(),
                technical: if path.is_empty() {
                    kind.to_owned()
                } else {
                    format!("{kind}; {path}")
                },
                description,
                parent: None,
                role: Role::Backend,
                forged: annotated || n.get("forged").and_then(Value::as_bool).unwrap_or(false),
            };
            match kind {
                "subsystem" | "layer" | "domain" => {
                    let key = id.strip_prefix("subsystem:").unwrap_or(id);
                    subsystems.entry(key.to_owned()).or_insert(unit);
                }
                "package" | "crate" => {
                    unit.parent = subsystem
                        .or_else(|| str_any(n, &["subsystem", "parent"]))
                        .map(|s| s.strip_prefix("subsystem:").unwrap_or(s).to_owned());
                    packages.entry(id.to_owned()).or_insert(unit);
                }
                "module" | "file" | "component" | "contract" | "schema" | "interface" => {
                    if let Some(key) = subsystem {
                        let _ = write!(
                            unit.description,
                            " Subsystem: {}.",
                            sanitize_text(key, 160, "unnamed")
                        );
                    }
                    if matches!(kind, "contract" | "schema" | "interface") {
                        unit.role = Role::Store;
                    }
                    if kind == "module" {
                        let symbols = repo_array(n, "symbols")?;
                        // Avoid expanding an unbounded module ID or label into every symbol.
                        let module = sanitize_text(label, 160, "module");
                        let stem = sanitize_text(id, 160, "module");
                        let bindings = bindings_by_owner.entry(owner.to_owned()).or_default();
                        for (i, sym) in symbols.iter().enumerate() {
                            let name = sym
                                .as_str()
                                .or_else(|| str_any(sym, &["name", "label", "id"]))
                                .ok_or_else(|| {
                                    invalid(
                                        "diagram_repo_graph_schema",
                                        "module symbol needs a name",
                                    )
                                })?;
                            let tag = str_any(sym, &["kind"]).unwrap_or("symbol");
                            let line = sym
                                .get("line")
                                .and_then(Value::as_u64)
                                .map_or_else(String::new, |number| format!(":{number}"));
                            bindings.push(RepoUnit {
                                id: format!("{stem}#{i}"),
                                label: name.to_owned(),
                                technical: format!("symbol; {tag}"),
                                description: format!("{tag} {name} in {module}{line}."),
                                parent: None,
                                role: Role::Backend,
                                forged: false,
                            });
                        }
                    }
                    modules_by_pkg
                        .entry(owner.to_owned())
                        .or_default()
                        .push(unit);
                }
                "symbol" | "test" | "requirement" | "gsn" | "gsn_goal" | "gsn_solution"
                | "evidence" => {
                    unit.role = match kind {
                        "requirement" => Role::Input,
                        "test" => Role::Boundary,
                        "gsn" | "gsn_goal" | "gsn_solution" | "evidence" => Role::Store,
                        _ => Role::Backend,
                    };
                    bindings_by_owner
                        .entry(owner.to_owned())
                        .or_default()
                        .push(unit);
                }
                "workflow" | "stage" | "step" | "pipeline" => stages.push(unit),
                _ => {
                    return Err(invalid(
                        "diagram_repo_graph_schema",
                        "unknown repository node kind",
                    ));
                }
            }
        }
    }

    // Fallback: if packages is empty, promote subsystems or module owners into packages so overview is non-empty.
    if packages.is_empty() {
        if !subsystems.is_empty() {
            for (k, v) in &subsystems {
                packages.insert(k.clone(), v.clone());
            }
        } else if !modules_by_pkg.is_empty() {
            for (owner, mods) in &modules_by_pkg {
                if owner.is_empty() {
                    continue;
                }
                packages.insert(
                    owner.clone(),
                    RepoUnit {
                        id: owner.clone(),
                        label: owner.clone(),
                        technical: format!("{} modules", mods.len()),
                        description: format!("Package {owner} ({} modules).", mods.len()),
                        parent: None,
                        role: Role::Backend,
                        forged: false,
                    },
                );
            }
        } else if !stages.is_empty() {
            for st in &stages {
                packages.insert(st.id.clone(), st.clone());
            }
        }
    }
    let package_count = packages.len();
    // Ownerless modules, requirements and GSN claims belong to the workspace,
    // never to whichever package happens to sort first.
    if modules_by_pkg.contains_key(WORKSPACE) || bindings_by_owner.contains_key(WORKSPACE) {
        packages.insert(
            WORKSPACE.to_owned(),
            RepoUnit {
                id: WORKSPACE.to_owned(),
                label: "Workspace".to_owned(),
                technical: "workspace".to_owned(),
                description: "Modules and bindings without a package owner.".to_owned(),
                parent: None,
                role: Role::Boundary,
                forged: false,
            },
        );
    }
    if packages.is_empty() {
        return Err(invalid(
            "diagram_repo_graph_empty",
            "repository graph contains no subsystems, packages, modules, or nodes",
        ));
    }

    // Build child views within the 32-view budget (overview takes 1 slot -> at most 31 child views).
    let mut extra_views: Vec<View> = Vec::new();
    let max_extra = MAX_VIEWS - 1;
    let mut binding_view_for_pkg: BTreeMap<String, String> = BTreeMap::new();
    let mut structure_view_for_pkg: BTreeMap<String, String> = BTreeMap::new();
    let mut step_view_id: Option<String> = None;

    // Choose the visible owners once, after classification. Keep dependency
    // endpoints together and allocate children only to reachable anchors.
    let max_primary = if depth.include_steps() { 8 } else { 9 };
    let limit = if packages.len() > max_primary {
        max_primary - 1
    } else {
        packages.len()
    };
    let visible = visible_owners(&packages, &bindings_by_owner, &raw_links, limit);
    let shown: Vec<_> = packages
        .iter()
        .filter(|(id, _)| visible.contains(id.as_str()))
        .collect();
    for owner in &visible {
        if depth.include_structure()
            && let Some(items) = modules_by_pkg.get_mut(*owner)
        {
            prioritize_kinds(items);
        }
        if depth.include_mappings()
            && let Some(items) = bindings_by_owner.get_mut(*owner)
        {
            prioritize_kinds(items);
        }
    }

    // 1. Steps view (workflow / build & verification stages + inter-package flow) when depth includes steps.
    if depth.include_steps() && extra_views.len() < max_extra {
        let vid = "steps-workflow".to_owned();
        let mut snodes = Vec::new();
        let mut sedges = Vec::new();
        if !stages.is_empty() {
            let shown = stages.len().min(8);
            let mut prev: Option<String> = None;
            for (idx, st) in stages.iter().take(shown).enumerate() {
                let nid = safe_id("st", &st.id, idx);
                snodes.push(make_node(
                    nid.clone(),
                    st.label.clone(),
                    st.technical.clone(),
                    st.description.clone(),
                    st.role,
                    Some("stages".to_owned()),
                    idx == 0,
                    None,
                ));
                if let Some(p) = prev {
                    sedges.push(make_edge(
                        format!("e-st-{idx}"),
                        p,
                        nid.clone(),
                        "next",
                        format!("Advances workflow to {}.", st.label),
                        Relation::Flow,
                    ));
                }
                prev = Some(nid);
            }
            if stages.len() > shown {
                let rem = stages.len() - shown;
                let nid = "st-more".to_owned();
                snodes.push(make_node(
                    nid.clone(),
                    format!("More stages (+{rem})"),
                    format!("{rem} stages"),
                    format!("{rem} additional workflow stages."),
                    Role::Optional,
                    Some("stages".to_owned()),
                    false,
                    None,
                ));
                if let Some(p) = prev
                    && sedges.len() < 12
                {
                    sedges.push(make_edge(
                        "e-st-more".to_owned(),
                        p,
                        nid,
                        "more",
                        "Additional stages.".to_owned(),
                        Relation::Flow,
                    ));
                }
            }
        } else {
            // Synthesize package verification & dependency flow steps when no explicit workflow array was supplied.
            let mut id_map = BTreeMap::new();
            for (idx, &(_, p)) in shown.iter().enumerate() {
                let nid = if p.id.is_empty() {
                    "step-workspace".to_owned()
                } else {
                    safe_id("step-pkg", &p.id, idx)
                };
                id_map.insert(p.id.as_str(), nid.clone());
                snodes.push(make_node(
                    nid,
                    p.label.clone(),
                    p.technical.clone(),
                    format!(
                        "Build and verification step for {}. {}",
                        p.label, p.description
                    ),
                    p.role,
                    Some("stages".to_owned()),
                    idx == 0,
                    None,
                ));
            }
            add_repo_links(&raw_links, &id_map, &mut sedges);
        }
        if !snodes.is_empty() {
            let mut notes = vec![format!(
                "Depth: {}; {} total edges.",
                depth.as_str(),
                raw_links.len()
            )];
            for gn in global_notes.iter().take(3) {
                notes.push(gn.clone());
            }
            step_view_id = Some(vid.clone());
            extra_views.push(View {
                id: vid,
                title: clip_title(&format!("{repo_title}: workflow and flow steps")),
                description: clip_desc("Build, transformation, and verification flow across repository stages and architectural overlay notes."),
                size: Size::Fit,
                layout: Layout::Architecture {
                    groups: vec![make_group("stages", "Workflow and dependency stages", "Deterministic execution and dependency order")],
                    direction: Direction::Right,
                },
                nodes: snodes,
                edges: sedges,
                notes,
            });
        }
    }

    // 2. Full bindings views (symbols, tests, requirements, GSN) when depth == Full.
    if depth.include_mappings() {
        for (bi_pkg, &(owner, pkg)) in shown.iter().enumerate() {
            let Some(binds) = bindings_by_owner.get(owner).filter(|v| !v.is_empty()) else {
                continue;
            };
            let vid = safe_id(
                "bind",
                if owner.is_empty() { "workspace" } else { owner },
                bi_pkg,
            );
            let mut bnodes = Vec::new();
            let mut bedges = Vec::new();
            let root_id = "owner-anchor".to_owned();
            let owner_label = pkg.label.as_str();
            bnodes.push(make_node(
                root_id.clone(),
                owner_label.to_owned(),
                if owner.is_empty() {
                    "workspace"
                } else {
                    "package / module"
                }
                .to_owned(),
                format!("Symbols, tests, requirement IDs, and GSN bindings for {owner_label}."),
                Role::Backend,
                Some("owner".to_owned()),
                true,
                None,
            ));
            let limit = binds.len().min(5);
            let mut binding_ids = BTreeMap::new();
            for (idx, b) in binds.iter().take(limit).enumerate() {
                let nid = safe_id("b", &b.id, idx);
                binding_ids.insert(b.id.as_str(), nid.clone());
                bnodes.push(make_node(
                    nid.clone(),
                    b.label.clone(),
                    b.technical.clone(),
                    b.description.clone(),
                    b.role,
                    Some("bindings".to_owned()),
                    false,
                    None,
                ));
                if bedges.len() < 12 {
                    bedges.push(make_edge(
                        format!("eb-{idx}"),
                        root_id.clone(),
                        nid,
                        &b.technical,
                        b.description.clone(),
                        Relation::Reference,
                    ));
                }
            }
            if binds.len() > limit {
                let rem = binds.len() - limit;
                let nid = "b-more".to_owned();
                bnodes.push(make_node(
                    nid.clone(),
                    format!("More bindings (+{rem})"),
                    format!("{rem} items"),
                    format!("{rem} additional symbols, tests, requirements, or GSN bindings."),
                    Role::Optional,
                    Some("bindings".to_owned()),
                    false,
                    None,
                ));
                if bedges.len() < 12 {
                    bedges.push(make_edge(
                        "eb-more".to_owned(),
                        root_id,
                        nid,
                        "more",
                        "Additional bindings.".to_owned(),
                        Relation::Reference,
                    ));
                }
            }
            add_repo_links(&raw_links, &binding_ids, &mut bedges);
            binding_view_for_pkg.insert(owner.clone(), vid.clone());
            extra_views.push(View {
                id: vid,
                title: clip_title(&format!("{owner_label}: symbols, tests and GSN")),
                description: clip_desc(&format!(
                    "Verification tests, exported symbols, requirement IDs, and GSN assurance bindings for {owner_label}."
                )),
                size: Size::Fit,
                layout: Layout::Architecture {
                    groups: vec![
                        make_group("owner", "Component", owner_label),
                        make_group("bindings", "Symbols, tests, requirements and GSN", "Verification and assurance bindings"),
                    ],
                    direction: Direction::Right,
                },
                nodes: bnodes,
                edges: bedges,
                notes: binding_notes(owner_label, binds.len(), &binding_ids, &raw_links),
            });
        }
    }

    // 3. Structure views (modules & contracts per package) when depth includes structure.
    if depth.include_structure() {
        for (pi, &(pkg_id, pkg)) in shown.iter().enumerate() {
            if extra_views.len() >= max_extra {
                break;
            }
            let Some(mods) = modules_by_pkg.get(pkg_id).filter(|v| !v.is_empty()) else {
                continue;
            };
            let bind_child = binding_view_for_pkg.get(pkg_id).cloned();
            let vid = safe_id(
                "struct",
                if pkg_id.is_empty() {
                    "workspace"
                } else {
                    pkg_id
                },
                pi,
            );
            let mut mnodes = Vec::new();
            let mut medges = Vec::new();
            let anchor_id = "pkg-anchor".to_owned();
            mnodes.push(make_node(
                anchor_id.clone(),
                pkg.label.clone(),
                pkg.technical.clone(),
                pkg.description.clone(),
                pkg.role,
                Some("package".to_owned()),
                true,
                bind_child.clone(),
            ));
            let limit = if mods.len() > 5 { 4 } else { mods.len() };
            let mut mod_id_map = BTreeMap::new();
            for (mi, m) in mods.iter().take(limit).enumerate() {
                let nid = safe_id("mod", &m.id, mi);
                mod_id_map.insert(m.id.as_str(), nid.clone());
                mnodes.push(make_node(
                    nid.clone(),
                    m.label.clone(),
                    m.technical.clone(),
                    m.description.clone(),
                    m.role,
                    Some("modules".to_owned()),
                    false,
                    None,
                ));
                if medges.len() < 12 {
                    medges.push(make_edge(
                        format!("em-own-{mi}"),
                        anchor_id.clone(),
                        nid,
                        "contains",
                        format!("{} contains {}.", pkg.label, m.label),
                        Relation::Reference,
                    ));
                }
            }
            add_repo_links(&raw_links, &mod_id_map, &mut medges);
            if mods.len() > limit {
                let rem = mods.len() - limit;
                let nid = "mod-more".to_owned();
                mnodes.push(make_node(
                    nid.clone(),
                    format!("More modules (+{rem})"),
                    format!("{rem} modules"),
                    format!("{rem} additional modules or contracts in {}.", pkg.label),
                    Role::Optional,
                    Some("modules".to_owned()),
                    false,
                    None,
                ));
                if medges.len() < 12 {
                    medges.push(make_edge(
                        "em-more".to_owned(),
                        anchor_id,
                        nid,
                        "more",
                        "Additional modules.".to_owned(),
                        Relation::Reference,
                    ));
                }
            }
            structure_view_for_pkg.insert(pkg_id.clone(), vid.clone());
            extra_views.push(View {
                id: vid,
                title: clip_title(&format!("{}: modules and contracts", pkg.label)),
                description: clip_desc(&format!(
                    "Module decomposition, contracts, and declared boundaries inside {}.",
                    pkg.label
                )),
                size: Size::Fit,
                layout: Layout::Architecture {
                    groups: vec![
                        make_group("package", "Package", &pkg.label),
                        make_group(
                            "modules",
                            "Modules and contracts",
                            "Internal modules and public interfaces",
                        ),
                    ],
                    direction: Direction::Right,
                },
                nodes: mnodes,
                edges: medges,
                notes: vec![format!(
                    "{} module(s)/contract(s) in {}.",
                    mods.len(),
                    pkg.label
                )],
            });
        }
    }

    // 4. Root "overview" view (strictly 1..=9 nodes, 0..=12 edges, 0..=3 groups).
    let max_pkg_groups = if step_view_id.is_some() { 2 } else { 3 };
    let mut ov_nodes = Vec::new();
    let mut ov_edges = Vec::new();
    let mut ov_groups = Vec::new();
    let mut group_map = BTreeMap::new();
    let mut pkg_node_ids = BTreeMap::new();
    for (idx, &(pid, pkg)) in shown.iter().enumerate() {
        let nid = if pid.is_empty() {
            "workspace".to_owned()
        } else {
            safe_id("pkg", pid, idx)
        };
        let group = pkg
            .parent
            .as_deref()
            .map(|name| name.strip_prefix("subsystem:").unwrap_or(name));
        let raw = group.unwrap_or("packages");
        if !pid.is_empty() && !group_map.contains_key(raw) && group_map.len() < max_pkg_groups {
            let gid = safe_id("grp", raw, group_map.len());
            let label = subsystems
                .get(raw)
                .map_or(if group.is_none() { "Packages" } else { raw }, |s| {
                    s.label.as_str()
                });
            let desc = subsystems
                .get(raw)
                .map_or("Repository subsystem", |s| s.description.as_str());
            ov_groups.push(make_group(&gid, label, desc));
            group_map.insert(raw, gid);
        }
        let child = structure_view_for_pkg
            .get(pid)
            .or_else(|| binding_view_for_pkg.get(pid))
            .cloned();
        ov_nodes.push(make_node(
            nid.clone(),
            pkg.label.clone(),
            pkg.technical.clone(),
            pkg.description.clone(),
            pkg.role,
            group_map.get(raw).cloned(),
            idx == 0,
            child,
        ));
        pkg_node_ids.insert(pid.as_str(), nid);
    }
    add_repo_links(&raw_links, &pkg_node_ids, &mut ov_edges);
    let remaining = packages.len().saturating_sub(shown.len());
    if remaining > 0 {
        ov_nodes.push(make_node(
            "pkg-more".to_owned(),
            format!("More packages (+{remaining})"),
            format!("{remaining} packages"),
            format!("{remaining} additional repository packages."),
            Role::Optional,
            None,
            false,
            None,
        ));
    }

    if let Some(svid) = step_view_id
        && ov_nodes.len() < 9
    {
        ov_groups.push(make_group(
            "workflow",
            "Workflow and forge",
            "Stages and architectural overlay notes",
        ));
        ov_nodes.push(make_node(
            "repo-workflow".to_owned(),
            "Workflow and stages".to_owned(),
            format!(
                "{} stages; {} architectural overlay notes",
                stages.len(),
                forged_notes.len() + global_notes.len()
            ),
            "Open workflow stages, build/verification pipelines, and human/agent architectural overlay notes."
                .to_owned(),
            Role::Boundary,
            Some("workflow".to_owned()),
            false,
            Some(svid),
        ));
    }

    let forged_total: usize =
        forged_notes.values().map(Vec::len).sum::<usize>() + global_notes.len();
    let mut ov_notes = vec![format!(
        "Profile: {detected_profile}; depth: {}; {} package(s), {} edge(s), {} architectural overlay note(s).",
        depth.as_str(),
        package_count,
        raw_links.len(),
        forged_total
    )];
    for gn in global_notes.iter().take(4) {
        ov_notes.push(gn.clone());
    }

    let desc = format!(
        "Deterministic multi-depth repository overview ({detected_profile}; {} packages, {} subsystems, {} edges; depth {}).",
        package_count,
        subsystems.len(),
        raw_links.len(),
        depth.as_str()
    );
    let mut views = vec![View {
        id: "overview".to_owned(),
        title: clip_title(repo_title),
        description: clip_desc(&desc),
        size: Size::Fit,
        layout: Layout::Architecture {
            groups: ov_groups,
            direction: Direction::Right,
        },
        nodes: ov_nodes,
        edges: ov_edges,
        notes: ov_notes,
    }];
    views.extend(extra_views);

    let book = Book {
        interactive: None,
        format: "regen.diagram/1".to_owned(),
        id: "repo-graph-diagram".to_owned(),
        title: sanitize_text(repo_title, 120, "Repository overview"),
        description: clip_desc(&desc),
        root: "overview".to_owned(),
        views,
        palette: None,
    };
    finish_book(book, detected_profile, limits, cancel)
}

// Generated views share the same admission and final validation as trace books.
fn artifact_view(id: &str, title: &str, description: &str, layout: Layout) -> View {
    View {
        id: id.into(),
        title: clip_title(title),
        description: clip_desc(description),
        size: Size::Fit,
        layout,
        nodes: Vec::new(),
        edges: Vec::new(),
        notes: Vec::new(),
    }
}

fn artifact_book(
    views: Vec<View>,
    profile: &'static str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let root = views
        .first()
        .ok_or_else(|| invalid("diagram_source_empty", "no records to draw"))?;
    let book = Book {
        interactive: None,
        format: "regen.diagram/1".into(),
        id: format!("{}-diagram", root.layout.kind()),
        title: root.title.clone(),
        description: root.description.clone(),
        root: root.id.clone(),
        views,
        palette: None,
    };
    finish_book(book, profile, limits, cancel)
}

fn typed_node(id: &str, label: &str, data: NodeData) -> Node {
    Node {
        id: id.into(),
        label: sanitize_text(label, 80, "Item"),
        data,
        description: String::new(),
        technical: String::new(),
        weight: None,
        focal: false,
        child: None,
        group: None,
        stage: None,
        notes: Vec::new(),
        metadata: palette::Metadata::default(),
    }
}

fn flow_edge(id: usize, from: &str, to: &str) -> Edge {
    empty_flow(format!("flow-{id}"), from.into(), to.into())
}

fn supplied<'a>(item: &'a Value, field: &str) -> Result<&'a str> {
    item.get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
        .ok_or_else(|| {
            invalid(
                "diagram_source_field",
                format!("expected nonempty text in {field}"),
            )
        })
}

fn count_field(item: &Value, field: &str) -> Result<u64> {
    item.get(field).and_then(Value::as_u64).ok_or_else(|| {
        invalid(
            "diagram_source_count",
            format!("expected an unsigned integer in {field}"),
        )
    })
}

// Keep navigation shallow even for a full book. The caller reserves these
// node positions separately from its own links to detail views.
fn link_pages(pages: &mut [View], slots: &[usize; 4]) -> Result<()> {
    for index in 1..pages.len() {
        let link = index - 1;
        let child = pages.get(index).map(|p| p.id.clone());
        let target = pages
            .get_mut(link / slots.len())
            .and_then(|v| {
                slots
                    .get(link % slots.len())
                    .and_then(|&i| v.nodes.get_mut(i))
            })
            .ok_or_else(|| invalid("diagram_pages", "missing page link"))?;
        target.child = child;
    }
    Ok(())
}

struct TraceLinks {
    design: Option<(String, String)>,
    verification: Option<(String, String)>,
}

fn trace_link(value: Option<Value>) -> Result<Option<(String, String)>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let (id, label) = if let Some(id) = value.as_str() {
        (id, id)
    } else {
        let id = supplied(&value, "id")?;
        let label = if value.get("label").is_some() {
            supplied(&value, "label")?
        } else {
            id
        };
        (id, label)
    };
    if !regen_core::valid_id(id) {
        return Err(invalid(
            "diagram_requirement_link",
            "use a single named trace endpoint",
        ));
    }
    Ok(Some((id.into(), clip_label(label))))
}

fn requirements(
    mut root: Value,
) -> Result<(regen_core::requirement_set::RequirementSet, Vec<TraceLinks>)> {
    // The portable set has scope, strength and an optional property, but no
    // implementation or test IDs. Accept explicitly supplied links separately.
    let rows = root
        .get_mut("requirements")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| invalid("diagram_requirements", "expected a requirements array"))?;
    if rows.is_empty() || rows.len() > MAX_VIEWS * 8 {
        return Err(invalid(
            "diagram_requirements",
            "supply 1 to 256 requirements",
        ));
    }
    let mut links = Vec::with_capacity(rows.len());
    for row in rows {
        let fields = row
            .as_object_mut()
            .ok_or_else(|| invalid("diagram_requirements", "expected a requirement object"))?;
        links.push(TraceLinks {
            design: trace_link(fields.remove("satisfied_by"))?,
            verification: trace_link(fields.remove("verified_by"))?,
        });
    }
    let Ok(set) = serde_json::from_value::<regen_core::requirement_set::RequirementSet>(root)
    else {
        return Err(invalid(
            "diagram_requirements",
            "expected a bound requirement set with ID, shall, acceptance and strength",
        ));
    };
    set.validate()?;
    Ok((set, links))
}

fn trace_node(
    req: &regen_core::requirement_set::Requirement,
    links: &TraceLinks,
    source: &str,
) -> Node {
    let strength = format!("{:?}", req.strength);
    let mut node = typed_node(
        &req.id,
        &req.shall,
        NodeData::TraceRow {
            source_id: if regen_core::valid_id(source) {
                source.into()
            } else {
                "sources".into()
            },
            source_label: source.into(),
            satisfied_by_id: links.design.as_ref().map(|(id, _)| id.clone()),
            satisfied_by_label: links
                .design
                .as_ref()
                .map_or_else(String::new, |(_, label)| label.clone()),
            verified_by_id: links.verification.as_ref().map(|(id, _)| id.clone()),
            verified_by_label: links
                .verification
                .as_ref()
                .map_or_else(String::new, |(_, label)| {
                    clip_label(&format!("{label} {strength}"))
                }),
        },
    );
    let property = req.property.as_ref().map_or_else(String::new, |p| {
        format!(" Property {} in {}.", p.element_id, p.record.key)
    });
    node.technical = clip_tech(&format!(
        "Required strength {strength}. {}",
        req.domain.as_deref().unwrap_or_default()
    ));
    node.description = clip_desc(&format!(
        "{} Acceptance: {}. Required strength {strength}.{property}",
        req.shall, req.acceptance
    ));
    node
}

fn domain_tree(id: &str, source: &str, rows: &[regen_core::requirement_set::Requirement]) -> View {
    // One root, up to four domains, up to four leaves. Preserve source order
    // within each domain and use the actual requirement IDs in both views.
    let mut tree = artifact_view(
        id,
        "Requirements by domain",
        "Declared domains and requirement statements.",
        Layout::Tree {
            root: "source".into(),
            direction: Direction::Right,
        },
    );
    tree.nodes
        .push(typed_node("source", source, NodeData::default()));
    let mut domains = BTreeMap::new();
    for req in rows {
        let domain = req.domain.as_deref().unwrap_or("No domain specified");
        let parent = domains.entry(domain).or_insert_with(|| {
            let key = format!("domain-{}", tree.nodes.len());
            tree.nodes
                .push(typed_node(&key, domain, NodeData::default()));
            tree.edges
                .push(flow_edge(tree.edges.len() + 1, "source", &key));
            key
        });
        tree.nodes
            .push(typed_node(&req.id, &req.shall, NodeData::default()));
        tree.edges
            .push(flow_edge(tree.edges.len() + 1, parent, &req.id));
    }
    tree
}

fn trace_pages(
    root: Value,
    depth: TransformationDepth,
    cancel: &dyn Cancellation,
) -> Result<Vec<View>> {
    let (set, links) = requirements(root)?;
    let source = if let [one] = set.sources.as_slice() {
        sanitize_text(&one.key, 80, "Source")
    } else {
        format!("{} bound sources", set.sources.len())
    };
    let citation = set
        .sources
        .iter()
        .map(|s| s.key.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let description = clip_desc(&format!(
        "Source bindings: {citation}. Strength is a verification requirement. Only explicit links name designs and tests."
    ));
    let pages = set.requirements.len().div_ceil(8);
    let trees = if depth.include_structure() {
        set.requirements.len().div_ceil(4)
    } else {
        0
    };
    if pages + trees > MAX_VIEWS {
        return Err(Error::limit(
            "requirement domains exceed 32 views; split the set or use --depth summary",
        ));
    }
    let mut views = Vec::new();
    let mut details = Vec::new();
    for (i, (rows, refs)) in set.requirements.chunks(8).zip(links.chunks(8)).enumerate() {
        crate::check(cancel)?;
        let id = if i == 0 {
            "overview".into()
        } else {
            format!("requirements-{}", i + 1)
        };
        let mut page = artifact_view(
            &id,
            &format!("Requirement traceability {} of {pages}", i + 1),
            &description,
            Layout::RequirementTraceability {},
        );
        page.nodes = rows
            .iter()
            .zip(refs)
            .map(|(req, links)| trace_node(req, links, &source))
            .collect();
        if depth.include_structure() {
            for (chunk, nodes) in rows.chunks(4).zip(page.nodes.chunks_mut(4)) {
                let key = format!("domains-{}", details.len() + 1);
                for node in nodes {
                    node.child = Some(key.clone());
                }
                details.push(domain_tree(&key, &source, chunk));
            }
        }
        views.push(page);
    }
    link_pages(&mut views, &[7, 6, 5, 3])?;
    views.extend(details);
    Ok(views)
}

fn bundle_trace(root: &Value, depth: TransformationDepth) -> Result<Vec<View>> {
    let id = supplied(root, "id")?;
    let summary = root
        .get("trace_summary")
        .ok_or_else(|| invalid("diagram_bundle", "missing trace summary"))?;
    let total = count_field(summary, "requirements_total")?;
    let implemented = count_field(summary, "implemented_count")?;
    let verified = count_field(summary, "verified_count")?;
    if implemented > total || verified > total || !regen_core::valid_id(id) {
        return Err(invalid(
            "diagram_bundle",
            "invalid bundle ID or inconsistent trace counts",
        ));
    }
    let binding = |name: &str| {
        root.get(name)
            .ok_or_else(|| invalid("diagram_bundle", "missing trace binding"))
            .and_then(|v| supplied(v, "key"))
    };
    let current = root
        .get("format")
        .is_some_and(|f| f == "critx.add-bundle/2");
    let (overlay, stale) = if current {
        ("repo_graph_overlay", "stale_overlay_notes")
    } else {
        ("repo_graph_forge", "stale_forged_notes")
    };
    let graph = binding("repo_graph")?;
    let case = binding("assurance_case")?;
    let mut page = artifact_view(
        "overview",
        "Requirement trace summary",
        "Bundle counts and record bindings only. The bundle does not identify individual requirements or assign evidence to them.",
        Layout::RequirementTraceability {},
    );
    let mut node = typed_node(
        "trace-summary",
        &format!("{total} requirements"),
        NodeData::TraceRow {
            source_id: id.into(),
            source_label: "ADD bundle".into(),
            satisfied_by_id: Some(sanitize_text(graph, 80, "Graph")),
            satisfied_by_label: format!("{implemented} implemented"),
            verified_by_id: Some(sanitize_text(case, 80, "Case")),
            verified_by_label: format!("{verified} verified"),
        },
    );
    node.description = clip_desc(&format!(
        "{graph} and {case} are aggregate bindings. {} stale architectural overlay notes and {} unresolved challenges.",
        count_field(summary, stale)?,
        count_field(summary, "unresolved_challenges")?
    ));
    let mut views = Vec::new();
    if depth.include_structure() {
        let mut tree = artifact_view(
            "bindings",
            "Bundle bindings",
            "Bound documents and their roles.",
            Layout::Tree {
                root: "bundle".into(),
                direction: Direction::Right,
            },
        );
        tree.nodes
            .push(typed_node("bundle", id, NodeData::default()));
        for (key, label) in [
            ("repo_graph", graph),
            ("assurance_case", case),
            ("guidelines_lock", binding("guidelines_lock")?),
        ] {
            tree.nodes.push(typed_node(key, label, NodeData::default()));
            tree.edges
                .push(flow_edge(tree.edges.len() + 1, "bundle", key));
        }
        if let Some(record) = root.get(overlay) {
            let mut item = typed_node(overlay, "Architectural overlay", NodeData::default());
            item.description = format!(
                "{} · SHA-256 {}",
                binding(overlay)?,
                supplied(record, "sha256")?
            );
            tree.nodes.push(item);
            tree.edges
                .push(flow_edge(tree.edges.len() + 1, "bundle", overlay));
        }
        node.child = Some(tree.id.clone());
        views.push(tree);
    }
    page.nodes.push(node);
    views.insert(0, page);
    Ok(views)
}

/// Draw requirement rows or the aggregate trace and record bindings of an ADD bundle.
///
/// # Errors
/// Refuses malformed sets, inconsistent counts and books outside the view budget.
pub fn from_requirements(
    bytes: &[u8],
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let root = parse_bounded_json(bytes, limits, cancel)?;
    let (profile, views) = match root.get("format").and_then(Value::as_str) {
        Some("regen.requirement-set/1") => {
            ("regen.requirement-set/1", trace_pages(root, depth, cancel)?)
        }
        Some("critx.add-bundle/1" | "critx.add-bundle/2") => {
            regen_formats::check(
                regen_formats::Profile::CritxAddBundle,
                bytes,
                &regen_formats::Context::default(),
                limits,
                cancel,
            )?;
            let profile = if root
                .get("format")
                .is_some_and(|f| f == "critx.add-bundle/2")
            {
                "critx.add-bundle/2"
            } else {
                "critx.add-bundle/1"
            };
            (profile, bundle_trace(&root, depth)?)
        }
        _ => {
            return Err(invalid(
                "diagram_requirements_format",
                "expected regen.requirement-set/1 or critx.add-bundle/2 or /1",
            ));
        }
    };
    artifact_book(views, profile, limits, cancel)
}

// Sum disjoint categories from a single source universe. A coverage share
// and its own breakdown (e.g. scalar values) must never be added together.
type Counts = BTreeMap<&'static str, u64>;

fn bad_metrics() -> Error {
    invalid(
        "diagram_metrics_counts",
        "supply consistent, nonempty source counts or a coverage share with a positive denominator",
    )
}

fn increment(counts: &mut Counts, category: &'static str, amount: u64) -> Result<()> {
    if amount > 0 {
        let total = counts.entry(category).or_default();
        *total = total.checked_add(amount).ok_or_else(bad_metrics)?;
    }
    Ok(())
}

fn population_size(counts: &Counts) -> Result<u64> {
    counts
        .values()
        .try_fold(0u64, |sum, n| sum.checked_add(*n).ok_or_else(bad_metrics))
}

fn dispositions(row: &Value, counts: &mut Counts, kind: bool) -> Result<()> {
    let mut parts = Counts::new();
    let categories: &[(&str, &'static str)] = if kind {
        &[
            ("mapped", "Carried"),
            ("passthrough", "Carried"),
            ("consumed", "Consumed"),
            ("excluded", "Excluded"),
            ("failed", "Refused"),
            ("unknown", "Unclassified"),
        ]
    } else {
        &[
            ("carried", "Carried"),
            ("reconstructed", "Reconstructed"),
            ("excluded", "Excluded"),
            ("omitted", "Omitted"),
            ("refused", "Refused"),
        ]
    };
    for &(field, name) in categories {
        if kind || row.get(field).is_some() {
            increment(&mut parts, name, count_field(row, field)?)?;
        }
    }
    let sum = population_size(&parts)?;
    if kind || row.get("total").is_some() {
        let total = count_field(row, "total")?;
        let missing = total.checked_sub(sum).ok_or_else(bad_metrics)?;
        increment(&mut parts, "Omitted", missing)?;
    }
    for (name, value) in parts {
        increment(counts, name, value)?;
    }
    Ok(())
}

struct MetricFlow {
    label: String,
    unit: String,
    counts: Counts,
}

fn case_status(record: &Value) -> Result<&'static str> {
    match record.get("disposition").and_then(Value::as_str) {
        Some("completed") => Ok("Completed"),
        Some("unsupported" | "refused") => Ok("Refused"),
        Some("invalid" | "invalid_input") => Ok("Invalid"),
        Some(
            "failed" | "limit_exceeded" | "protocol_error" | "provider_error" | "timeout"
            | "cancelled",
        ) => Ok("Failed"),
        Some("held") => Ok("Held"),
        Some("missing" | "dependency_incomplete") => Ok("Missing"),
        _ => Err(bad_metrics()),
    }
}

fn coverage(record: &Value) -> Result<(String, Counts)> {
    let metrics = match record.get("metrics").or_else(|| record.get("headline")) {
        Some(value) => value.as_array().ok_or_else(bad_metrics)?.as_slice(),
        None => &[],
    };
    for (key, unit) in [
        ("coverage.typed_values", "typed values"),
        ("coverage.elements", "elements"),
        ("coverage.scalars", "scalars"),
    ] {
        let mut rows = metrics
            .iter()
            .filter(|row| row.get("id").and_then(Value::as_str) == Some(key));
        let Some(row) = rows.next() else {
            continue;
        };
        if rows.next().is_some() {
            return Err(bad_metrics());
        }
        let total = count_field(row, "of")?;
        let carried = count_field(row, "value")?;
        let missing = total.checked_sub(carried).ok_or_else(bad_metrics)?;
        if total == 0 {
            continue;
        }
        let mut counts = Counts::new();
        increment(&mut counts, "Carried", carried)?;
        let refused = matches!(
            record.get("disposition").and_then(Value::as_str),
            Some("unsupported" | "refused")
        );
        increment(
            &mut counts,
            if refused { "Refused" } else { "Omitted" },
            missing,
        )?;
        return Ok((unit.into(), counts));
    }
    // A missing case or a member without a measured denominator contributes
    // one case. It never contributes an invented source element.
    let outcome = case_status(record)?;
    Ok(("cases".into(), Counts::from([(outcome, 1)])))
}

fn metric_flow(record: &Value, cancel: &dyn Cancellation) -> Result<MetricFlow> {
    let label = str_any(record, &["label", "id", "conversion"]).unwrap_or("Transformation");
    crate::check(cancel)?;
    let mut counts = Counts::new();
    let unit = if let Some(parts) = record.get("dispositions") {
        let fields = parts.as_object().ok_or_else(bad_metrics)?;
        if fields.keys().all(|key| key == "total")
            || fields.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "carried" | "reconstructed" | "excluded" | "omitted" | "refused" | "total"
                )
            })
        {
            return Err(bad_metrics());
        }
        dispositions(parts, &mut counts, false)?;
        "elements".to_owned()
    } else if let Some(kinds) = record.get("kinds") {
        let rows = kinds.as_array().ok_or_else(bad_metrics)?;
        let measured = record
            .pointer("/measured/universe")
            .and_then(Value::as_str)
            .or_else(|| rows.first()?.get("universe")?.as_str())
            .ok_or_else(bad_metrics)?;
        let mut known_kinds = BTreeSet::new();
        for row in rows {
            crate::check(cancel)?;
            if supplied(row, "universe")? == measured {
                if !known_kinds.insert(supplied(row, "kind")?) {
                    return Err(bad_metrics());
                }
                dispositions(row, &mut counts, true)?;
            }
        }
        match measured {
            "source_bytes" => "bytes".to_owned(),
            "lexical_trivia" => "trivia".to_owned(),
            "typed_values" => "typed values".to_owned(),
            "scalar_values" => "scalars".to_owned(),
            "domain_obligations" => "obligations".to_owned(),
            "program_branches" => "branches".to_owned(),
            _ => sanitize_text(measured, 12, "elements"),
        }
    } else {
        let (unit, share) = coverage(record)?;
        counts = share;
        unit
    };
    if population_size(&counts)? == 0 {
        return Err(bad_metrics());
    }
    Ok(MetricFlow {
        label: clip_label(label),
        counts,
        unit,
    })
}

fn flow_node(id: &str, label: &str, stage: &str, value: u64) -> Node {
    let mut node = typed_node(
        id,
        label,
        NodeData::SankeyNode {
            value_text: value.to_string(),
        },
    );
    node.stage = Some(stage.into());
    node
}

fn quantity_edge(i: usize, from: &str, to: &str, count: u64) -> Edge {
    let mut edge = flow_edge(i, from, to);
    edge.quantity = Some(count.to_string());
    edge
}

fn metrics_view(id: &str, flow: &MetricFlow) -> Result<View> {
    let size = population_size(&flow.counts)?;
    if size == 0 || flow.counts.len() > 7 {
        return Err(bad_metrics());
    }
    let mut view = artifact_view(
        id,
        &format!("{} by disposition", flow.label),
        &format!(
            "{} source {}. Each unit contributes to exactly one outcome. Unclassified units have no known disposition.",
            size, flow.unit
        ),
        Layout::Sankey {
            stages: vec![
                make_group("stage-1", "Source universe", ""),
                make_group("stage-2", "Transformation", ""),
                make_group("stage-3", "Dispositions", ""),
            ],
            unit: flow.unit.clone(),
        },
    );
    let label = clip_label(&format!("Source {}", flow.unit));
    let step = clip_label(&format!("Step {}", flow.label));
    view.nodes
        .push(flow_node("source", &label, "stage-1", size));
    view.nodes
        .push(flow_node("transform", &step, "stage-2", size));
    view.edges
        .push(quantity_edge(1, "source", "transform", size));
    for (name, value) in &flow.counts {
        let key = name.to_ascii_lowercase();
        view.nodes.push(flow_node(&key, name, "stage-3", *value));
        view.edges.push(quantity_edge(
            view.edges.len() + 1,
            "transform",
            &key,
            *value,
        ));
    }
    Ok(view)
}

fn metrics_records(root: &Value) -> Result<Vec<&Value>> {
    let members = root
        .get("members")
        .or_else(|| root.get("records"))
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(bad_metrics)?;
    if members.len() > 256 {
        return Err(Error::limit("more than 256 metrics members; split the set"));
    }
    // The set embeds at most 32 records. Missing cases have only a manifest
    // entry. Never zip the two lists or mistake a headline for another case.
    let mut by_id = BTreeMap::new();
    if let Some(records) = root.get("records") {
        let rows = records.as_array().ok_or_else(bad_metrics)?;
        if rows.len() > members.len() {
            return Err(bad_metrics());
        }
        for row in rows {
            if by_id.insert(supplied(row, "id")?, row).is_some() {
                return Err(bad_metrics());
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut resolved = Vec::with_capacity(members.len());
    for member in members {
        let id = supplied(member, "id")?;
        if !seen.insert(id) {
            return Err(bad_metrics());
        }
        let record = by_id.remove(id).unwrap_or(member);
        if let Some(status) = member.get("disposition")
            && record.get("disposition") != Some(status)
        {
            return Err(bad_metrics());
        }
        resolved.push(record);
    }
    if !by_id.is_empty() {
        return Err(bad_metrics());
    }
    Ok(resolved)
}

fn combined_flow(root: &Value, records: &[&Value], members: &[MetricFlow]) -> Result<MetricFlow> {
    let mut counts = Counts::new();
    let first = members.first().ok_or_else(bad_metrics)?;
    let population = root.get("population");
    let held = if let Some(declared) = population {
        if count_field(declared, "cases")? != records.len() as u64 {
            return Err(bad_metrics());
        }
        count_field(declared, "held")?
    } else {
        0
    };
    let unit = if held == 0 && members.iter().all(|flow| flow.unit == first.unit) {
        for flow in members {
            for (&name, &value) in &flow.counts {
                increment(&mut counts, name, value)?;
            }
        }
        first.unit.clone()
    } else {
        // A mixed set cannot use a sum of scalars and document elements.
        if let Some(declared) = population {
            for name in [
                "Completed",
                "Refused",
                "Invalid",
                "Failed",
                "Held",
                "Missing",
            ] {
                increment(
                    &mut counts,
                    name,
                    count_field(declared, &name.to_ascii_lowercase())?,
                )?;
            }
            if population_size(&counts)? != records.len() as u64 {
                return Err(bad_metrics());
            }
        } else {
            for row in records {
                increment(&mut counts, case_status(row)?, 1)?;
            }
        }
        "cases".into()
    };
    Ok(MetricFlow {
        label: "Measure set".into(),
        unit,
        counts,
    })
}

fn member_index(id: &str, entries: &[View]) -> View {
    let mut index = artifact_view(
        id,
        "Measured cases",
        "Open a case to inspect its own source universe.",
        Layout::Tree {
            root: "cases".into(),
            direction: Direction::Right,
        },
    );
    index
        .nodes
        .push(typed_node("cases", "Cases", NodeData::default()));
    for (i, view) in entries.iter().enumerate() {
        let mut node = typed_node(&view.id, &view.title, NodeData::default());
        node.child = Some(view.id.clone());
        index.nodes.push(node);
        index.edges.push(flow_edge(i + 1, "cases", &view.id));
    }
    index
}

fn metrics_details(views: &mut Vec<View>, members: &[MetricFlow]) -> Result<()> {
    if members.len() > 25 {
        return Err(Error::limit(
            "more than 25 detail cases; split the measure set or use --depth summary",
        ));
    }
    let details = members
        .iter()
        .enumerate()
        .map(|(i, flow)| metrics_view(&format!("member-{}", i + 1), flow))
        .collect::<Result<Vec<_>>>()?;
    let mut indexes = Vec::new();
    if details.len() > 5 {
        for (i, chunk) in details.chunks(5).enumerate() {
            let mut page = member_index(&format!("cases-{}", i + 1), chunk);
            page.title = format!("Cases {} to {}", i * 5 + 1, i * 5 + chunk.len());
            indexes.push(page);
        }
    }
    let index = member_index(
        "members",
        if indexes.is_empty() {
            &details
        } else {
            &indexes
        },
    );
    if let Some(step) = views.first_mut().and_then(|v| v.nodes.get_mut(1)) {
        step.child = Some(index.id.clone());
    }
    views.push(index);
    views.extend(indexes);
    views.extend(details);
    Ok(())
}

/// Draw source-unit conservation from a metrics record or a measured set.
///
/// # Errors
/// Refuses unknown formats, duplicate cases, invalid counts, overflows and oversized detail sets.
pub fn from_metrics(
    bytes: &[u8],
    depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let root = parse_bounded_json(bytes, limits, cancel)?;
    let (profile, set) = match root.get("format").and_then(Value::as_str) {
        Some("regen.metrics/1") => ("regen.metrics/1", false),
        Some("regen.measure-set/1") => ("regen.measure-set/1", true),
        Some("regen.transformation-metrics/1") => ("regen.transformation-metrics/1", false),
        Some("regen.transformation-metrics/2") => ("regen.transformation-metrics/2", false),
        Some("regen.transformation-metrics-set/1") => ("regen.transformation-metrics-set/1", true),
        Some("regen.transformation-metrics-set/2") => ("regen.transformation-metrics-set/2", true),
        _ => {
            return Err(invalid(
                "diagram_metrics_format",
                "expected a metrics record or measure set",
            ));
        }
    };
    let mut views = Vec::new();
    if set {
        let records = metrics_records(&root)?;
        let members = records
            .iter()
            .map(|r| metric_flow(r, cancel))
            .collect::<Result<Vec<_>>>()?;
        views.push(metrics_view(
            "overview",
            &combined_flow(&root, &records, &members)?,
        )?);
        if depth.include_steps() {
            metrics_details(&mut views, &members)?;
        }
    } else {
        views.push(metrics_view("overview", &metric_flow(&root, cancel)?)?);
    }
    artifact_book(views, profile, limits, cancel)
}

fn segment(until: u64, state: WaveformState, label: &str) -> TimingSegment {
    TimingSegment {
        until,
        state,
        label: sanitize_text(label, 40, ""),
    }
}

fn timing_track(id: &str, name: &str, segments: Vec<TimingSegment>) -> Node {
    typed_node(id, name, NodeData::TimingTrack { segments })
}

fn timing_view(
    id: &str,
    title: &str,
    description: &str,
    duration: u64,
    unit: &str,
    marker: TimingMarker,
) -> View {
    artifact_view(
        id,
        title,
        description,
        Layout::TimingDiagram {
            duration,
            unit: unit.into(),
            markers: vec![marker],
        },
    )
}

fn bad_measurement() -> Error {
    invalid(
        "diagram_measurement",
        "supply a declared timing budget or bounded channel sample requirements",
    )
}

fn instrumentation(root: &Value, environment: &str) -> Result<View> {
    let budget = root.get("timing_budget").ok_or_else(bad_measurement)?;
    let deadline = count_field(budget, "deadline_us")?;
    let overhead = count_field(budget, "max_overhead_us")?;
    let within = budget
        .get("require_instrumented_within_deadline")
        .and_then(Value::as_bool)
        .ok_or_else(bad_measurement)?;
    let duration = if within {
        deadline
    } else {
        deadline.checked_add(overhead).ok_or_else(bad_measurement)?
    };
    if deadline == 0 {
        return Err(bad_measurement());
    }
    let baseline = duration.checked_sub(overhead).ok_or_else(bad_measurement)?;
    let mut view = timing_view(
        "overview",
        &format!("Instrumentation budget on {environment}"),
        &format!(
            "Declared budget in {environment}. The baseline reserves the maximum overhead of {overhead} us. Instrumented execution must meet the deadline: {within}. No observed runtime is supplied."
        ),
        duration,
        "us",
        TimingMarker {
            id: "deadline".into(),
            at: deadline,
            label: "Deadline".into(),
            deadline: true,
        },
    );
    let mut base = Vec::new();
    if baseline > 0 {
        base.push(segment(baseline, WaveformState::Executing, "Budget"));
    }
    if overhead > 0 {
        base.push(segment(duration, WaveformState::Idle, "Reserve"));
    }
    let mut plain = timing_track("baseline", "Baseline", base);
    let mut traced = timing_track(
        "instrumented",
        "Instrumented",
        vec![segment(duration, WaveformState::Executing, "Budget")],
    );
    for (node, field) in [
        (&mut plain, "uninstrumented_artifact"),
        (&mut traced, "instrumented_artifact"),
    ] {
        if let Some(binding) = root.get(field) {
            node.technical = clip_tech(supplied(binding, "key")?);
        }
    }
    view.nodes.push(plain);
    view.nodes.push(traced);
    let kind = supplied(root, "instrumentation_kind")?;
    if !matches!(
        kind,
        "tracing" | "profiling" | "coverage" | "sanitizer" | "assertion_probes"
    ) {
        return Err(bad_measurement());
    }
    view.nodes.push(timing_track(
        "overhead",
        "Overhead limit",
        vec![segment(
            duration,
            WaveformState::Value,
            &format!("{kind} {overhead} us"),
        )],
    ));
    Ok(view)
}

fn channel_track(channel: &Value, duration: u64, number: usize) -> Result<Node> {
    let id = supplied(channel, "id")?;
    let samples = count_field(channel, "min_samples")?;
    let scale = count_field(channel, "scale")?;
    let unit = supplied(channel, "unit")?;
    let bound = |key: &str| {
        channel
            .get(key)
            .map(|v| v.as_i64().ok_or_else(bad_measurement))
            .transpose()
    };
    let (low, high) = (bound("min_value")?, bound("max_value")?);
    if !matches!(
        scale,
        1 | 10
            | 100
            | 1_000
            | 10_000
            | 100_000
            | 1_000_000
            | 10_000_000
            | 100_000_000
            | 1_000_000_000
    ) || samples == 0
        || (low.is_none() && high.is_none())
        || low.zip(high).is_some_and(|(lo, hi)| lo > hi)
    {
        return Err(bad_measurement());
    }
    let text = |bound: Option<i64>| bound.map_or_else(|| "open".into(), |n| n.to_string());
    let mut segments = vec![segment(
        samples,
        WaveformState::Value,
        &format!("{samples} samples"),
    )];
    if samples < duration {
        segments.push(segment(duration, WaveformState::Idle, ""));
    }
    let mut track = timing_track(&format!("channel-{number}"), id, segments);
    track.technical = clip_tech(&format!(
        "{} to {} at scale {scale} {unit}",
        text(low),
        text(high)
    ));
    track.description = clip_desc(&format!(
        "{} requires at least {samples} samples of {}. {}.",
        id,
        supplied(channel, "column")?,
        track.technical
    ));
    Ok(track)
}

fn target_channels(root: &Value, environment: &str) -> Result<Vec<View>> {
    let clock = root
        .pointer("/provenance/clock_domain")
        .and_then(Value::as_str)
        .filter(|s| regen_core::valid_id(s))
        .ok_or_else(bad_measurement)?;
    let channels = root
        .get("channels")
        .and_then(Value::as_array)
        .filter(|v| !v.is_empty() && v.len() <= 128)
        .ok_or_else(bad_measurement)?;
    let mut ids = BTreeSet::new();
    let mut duration = 0;
    for channel in channels {
        if !ids.insert(supplied(channel, "id")?) {
            return Err(bad_measurement());
        }
        duration = duration.max(count_field(channel, "min_samples")?);
    }
    let mut pages = Vec::new();
    for (i, chunk) in channels.chunks(4).enumerate() {
        let id = if i == 0 {
            "overview".to_owned()
        } else {
            format!("channels-{}", i + 1)
        };
        let mut view = timing_view(
            &id,
            &format!("Sample requirements on {environment}"),
            &format!(
                "Declared channel minima in {environment}, clock {clock}. The horizontal axis counts samples. No sampling period or observed trace is implied."
            ),
            duration,
            "samples",
            TimingMarker {
                id: "minimum".into(),
                at: duration,
                label: "Sample minimum".into(),
                deadline: false,
            },
        );
        view.nodes.push(timing_track(
            "clock",
            "Clock domain",
            vec![segment(duration, WaveformState::Value, clock)],
        ));
        for (j, channel) in chunk.iter().enumerate() {
            view.nodes
                .push(channel_track(channel, duration, i * 4 + j + 1)?);
        }
        pages.push(view);
    }
    link_pages(&mut pages, &[1, 2, 3, 4])?;
    Ok(pages)
}

/// Draw declared limits. Time is in microseconds for instrumentation and
/// sample indices for channels without a declared sampling period.
///
/// # Errors
/// Refuses a missing clock or budget, invalid channels and arithmetic overflow.
pub fn from_measurement(
    bytes: &[u8],
    _depth: TransformationDepth,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<GeneratedDiagram> {
    let root = parse_bounded_json(bytes, limits, cancel)?;
    let environment = supplied(&root, "environment")?;
    if !matches!(
        environment,
        "sil_simulation" | "hil_bench" | "embedded_target"
    ) {
        return Err(bad_measurement());
    }
    let (profile, mut views) = match root.get("format").and_then(Value::as_str) {
        Some("critx.target-measurement/1") => (
            "critx.target-measurement/1",
            target_channels(&root, environment)?,
        ),
        Some("critx.instrumentation-equivalence/1") => (
            "critx.instrumentation-equivalence/1",
            vec![instrumentation(&root, environment)?],
        ),
        _ => {
            return Err(invalid(
                "diagram_measurement_format",
                "expected critx.target-measurement/1 or critx.instrumentation-equivalence/1",
            ));
        }
    };
    let declaration = supplied(&root, "id")?;
    let mut note = format!("Declaration {declaration} uses {environment}.");
    if root.get("required_environment").is_some() {
        let required = supplied(&root, "required_environment")?;
        let _ = write!(note, " Required environment is {required}.");
    }
    for view in &mut views {
        view.notes
            .push(sanitize_text(&note, 1024, "Declared environment"));
    }
    artifact_book(views, profile, limits, cancel)
}

struct Startup {
    id: String,
    name: String,
    wave: usize,
    earliest: usize,
    latest: usize,
    successors: BTreeSet<usize>,
}

fn invalid_schedule() -> Error {
    invalid(
        "diagram_rollout_schedule",
        "strict dependencies must name selected jobs and agree with their earliest startup waves",
    )
}

fn startup_tasks(
    slots: &[Value],
    strict: &[Value],
    names: &BTreeMap<String, String>,
) -> Result<Vec<Startup>> {
    if strict.len() > 1024 {
        return Err(Error::limit("more than 1024 strict rollout dependencies"));
    }
    let mut keys = BTreeMap::new();
    let mut tasks = Vec::new();
    for (i, slot) in slots.iter().enumerate() {
        let key = format_rollout_key(slot.get("key").ok_or_else(invalid_schedule)?);
        if key == "unknown" || key.len() > 256 || keys.insert(key.clone(), i).is_some() {
            return Err(invalid_schedule());
        }
        let Ok(wave) = usize::try_from(count_field(slot, "wave")?) else {
            return Err(invalid_schedule());
        };
        if wave >= slots.len() {
            return Err(invalid_schedule());
        }
        tasks.push(Startup {
            id: format!("task-{}", i + 1),
            name: names.get(&key).cloned().unwrap_or(key),
            wave,
            earliest: 0,
            latest: 0,
            successors: BTreeSet::new(),
        });
    }
    let last = tasks
        .iter()
        .map(|t| t.wave)
        .max()
        .ok_or_else(invalid_schedule)?;
    for edge in strict {
        let endpoint = |field: &str| {
            edge.get(field)
                .map(format_rollout_key)
                .and_then(|key| keys.get(&key).copied())
                .ok_or_else(invalid_schedule)
        };
        let (from, to) = (endpoint("provider")?, endpoint("consumer")?);
        let task = tasks.get_mut(from).ok_or_else(invalid_schedule)?;
        task.successors.insert(to);
        let start = task.wave + 1;
        let next = tasks.get_mut(to).ok_or_else(invalid_schedule)?;
        next.earliest = next.earliest.max(start);
    }
    // A strict edge increases the validated wave, so reverse wave order is
    // topological. Unit durations make latest minus earliest exact in waves.
    if tasks.iter().any(|t| t.earliest != t.wave) {
        return Err(invalid_schedule());
    }
    for wave in (0..=last).rev() {
        for i in 0..tasks.len() {
            let task = tasks.get(i).ok_or_else(invalid_schedule)?;
            if task.wave != wave {
                continue;
            }
            let mut latest = last;
            for &to in &task.successors {
                let successor = tasks.get(to).ok_or_else(invalid_schedule)?;
                latest = latest.min(
                    successor
                        .latest
                        .checked_sub(1)
                        .ok_or_else(invalid_schedule)?,
                );
            }
            tasks.get_mut(i).ok_or_else(invalid_schedule)?.latest = latest;
        }
    }
    Ok(tasks)
}

fn joined_schedule(tasks: &[Startup]) -> bool {
    let mut seen = BTreeSet::from([0usize]);
    loop {
        let before = seen.len();
        for (i, task) in tasks.iter().enumerate() {
            if seen.contains(&i) || !seen.is_disjoint(&task.successors) {
                seen.insert(i);
                seen.extend(&task.successors);
            }
        }
        if seen.len() == before {
            return seen.len() == tasks.len();
        }
    }
}

fn task_node(id: &str, name: &str, duration: usize) -> Node {
    let title: String = name
        .chars()
        .take(18)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect();
    typed_node(
        id,
        &title,
        NodeData::ScheduleTask {
            duration: duration.to_string(),
        },
    )
}

fn wave_schedule(view: &mut View, jobs: &[Startup], waves: usize) {
    // Summarize only after computing each job's float on the complete DAG.
    // Each range spans the stated number of waves along a longest path.
    view.description = "Critical wave ranges. Each task spans consecutive waves on the longest path. Inspect the task for individual service float from the complete DAG.".into();
    let width = waves.div_ceil(5);
    for first in (0..waves).step_by(width) {
        let end = waves.min(first + width);
        let label = if first + 1 == end {
            format!("Wave {first}")
        } else {
            format!("Waves {first} to {}", end - 1)
        };
        let mut task = task_node(&format!("wave-{first}"), &label, end - first);
        let mut details = String::new();
        for job in jobs.iter().filter(|j| (first..end).contains(&j.wave)) {
            let _ = write!(details, "{} TF {}. ", job.name, job.latest - job.wave);
        }
        if details.chars().count() > 3900 {
            // Use one-based slot numbers when full service names would hide
            // the tail of a large wave. Every scheduled job retains its float.
            "Slot numbers in input order. ".clone_into(&mut details);
            for (i, job) in jobs
                .iter()
                .enumerate()
                .filter(|(_, job)| (first..end).contains(&job.wave))
            {
                let _ = write!(details, "{} TF {}. ", i + 1, job.latest - job.wave);
            }
        }
        task.description = clip_desc(&details);
        if let Some(prev) = view.nodes.last() {
            view.edges
                .push(flow_edge(view.edges.len() + 1, &prev.id, &task.id));
        }
        view.nodes.push(task);
    }
}

fn startup_schedule(
    slots: &[Value],
    strict: &[Value],
    names: &BTreeMap<String, String>,
) -> Result<View> {
    let jobs = startup_tasks(slots, strict, names)?;
    let waves = jobs
        .iter()
        .map(|t| t.wave + 1)
        .max()
        .ok_or_else(invalid_schedule)?;
    let mut view = artifact_view(
        "startup-schedule",
        "Startup critical path",
        "Each service takes one startup wave. Total float (TF) is the delay in waves that leaves project completion unchanged. TF 0 identifies every critical service.",
        Layout::ScheduleNetwork {
            unit: "waves".into(),
        },
    );
    let gate = jobs.len() == 1 || !joined_schedule(&jobs);
    let links: usize = jobs
        .iter()
        .map(|job| job.successors.len().max(usize::from(gate)))
        .sum();
    if jobs.len() + usize::from(gate) > 8 || links > 12 || waves + usize::from(gate) > 5 {
        wave_schedule(&mut view, &jobs, waves);
        if view.nodes.len() == 1 {
            view.edges.push(flow_edge(1, "wave-0", "ready"));
        }
    } else {
        for job in &jobs {
            let mut node = task_node(&job.id, &job.name, 1);
            let slack = job.latest - job.wave;
            let status = if slack == 0 { "critical" } else { "slack" };
            node.technical = format!("TF {slack} waves, {status}");
            node.description = format!(
                "{} starts in wave {}. {}.",
                job.name, job.wave, node.technical
            );
            for &to in &job.successors {
                let next = jobs.get(to).ok_or_else(invalid_schedule)?;
                view.edges
                    .push(flow_edge(view.edges.len() + 1, &job.id, &next.id));
            }
            if gate && job.successors.is_empty() {
                view.edges
                    .push(flow_edge(view.edges.len() + 1, &job.id, "ready"));
            }
            view.nodes.push(node);
        }
    }
    if view.edges.iter().any(|e| e.to == "ready") {
        view.nodes.push(task_node("ready", "Readiness gate", 1));
        view.description.push_str(" A shared one-wave readiness gate joins independent services and leaves their float unchanged.");
    }
    Ok(view)
}
