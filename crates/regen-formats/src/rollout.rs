// SPDX-License-Identifier: Apache-2.0
//! Offline startup-wave proposals for typed public plans. Neither the proposal nor a matching
//! observation bag establishes live readiness, authenticates the observer, or authorizes action.

use regen_core::{Error, Result, sha256};
use serde::de::{self, MapAccess, SeqAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::marker::PhantomData;

/// The byte ceiling for each plan or observation file, including whitespace.
pub const MAX_INPUT_BYTES: usize = 256 * 1024;
const MAX_CATALOG: usize = 1024;
const MAX_SELECTED: usize = 256;
const MAX_EDGES: usize = 1024;
const MAX_OBSERVATIONS: usize = 1024;

/// The report from an offline startup review.
pub const REPORT_FORMAT: &str = "critx.rollout-review/1";

// serde_json's deserialize_struct accepts positional arrays as well as maps. Request a map
// explicitly wherever the wire shape is an object, retaining derive's field and duplicate checks.
#[derive(Debug)]
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        object(input).map(Self)
    }
}

fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> std::result::Result<T, D::Error> {
    struct Map<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Map<T> {
        type Value = T;

        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("a rollout object")
        }

        fn visit_map<A: MapAccess<'de>>(self, fields: A) -> std::result::Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(fields))
        }
    }
    input.deserialize_map(Map(PhantomData))
}

// serde's unit enum variants also have an externally tagged object form. Only strings are keys
// and modes in this profile. StrDeserializer also accepts JSON strings with valid escapes.
fn enum_string<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> std::result::Result<T, D::Error> {
    struct StringEnum<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for StringEnum<T> {
        type Value = T;

        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("a rollout enum string")
        }

        fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<T, E> {
            T::deserialize(de::value::StrDeserializer::new(value))
        }
    }
    input.deserialize_str(StringEnum(PhantomData))
}

#[derive(Debug)]
struct List<T, const MAX: usize>(Vec<T>);

impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for List<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        struct Elements<T, const MAX: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for Elements<T, MAX> {
            type Value = List<T, MAX>;

            fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(out, "a rollout array of at most {MAX} items")
            }

            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while let Some(value) = seq.next_element()? {
                    if values.len() == MAX {
                        return Err(de::Error::invalid_length(MAX + 1, &self));
                    }
                    values.push(value);
                }
                Ok(List(values))
            }
        }
        input.deserialize_seq(Elements::<T, MAX>(PhantomData))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
enum Backend {
    Compose,
    Kubernetes,
    Nixos,
    Quadlet,
    Ansible,
    Terraform,
    Puppet,
    Chef,
    Salt,
}

impl Backend {
    const fn name(self) -> &'static str {
        match self {
            Self::Compose => "compose",
            Self::Kubernetes => "kubernetes",
            Self::Nixos => "nixos",
            Self::Quadlet => "quadlet",
            Self::Ansible => "ansible",
            Self::Terraform => "terraform",
            Self::Puppet => "puppet",
            Self::Chef => "chef",
            Self::Salt => "salt",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Key(
    #[serde(deserialize_with = "enum_string")] Backend,
    u64,
    u64,
    u64,
);

impl Key {
    fn diagram_id(self) -> String {
        let Self(backend, realm, kind, name) = self;
        format!("{}-{realm:x}-{kind:x}-{name:x}", backend.name())
    }
}

impl fmt::Display for Key {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(backend, realm, kind, name) = self;
        write!(out, "{}/{realm}/{kind}/{name}", backend.name())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Order,
    Required,
    Resource,
    Ready,
    Soft,
}

impl Mode {
    const fn strict(self) -> bool {
        matches!(self, Self::Order | Self::Resource | Self::Ready)
    }

    const fn guarded(self) -> bool {
        matches!(self, Self::Resource | Self::Ready)
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    serial: u64,
    provider: Key,
    consumer: Key,
    #[serde(deserialize_with = "enum_string")]
    mode: Mode,
    condition: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    generation: u64,
    catalog: List<Key, MAX_CATALOG>,
    selected: List<Key, MAX_SELECTED>,
    edges: List<Object<Edge>, MAX_EDGES>,
}

#[derive(Debug, Serialize)]
struct Slot {
    key: Key,
    wave: u64,
}

#[derive(Debug, Serialize)]
struct Obligation<'a> {
    generation: u64,
    edge: &'a Edge,
    boundary: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    generation: u64,
    #[serde(deserialize_with = "object")]
    edge: Edge,
    boundary: u64,
    passed: bool,
}

type ObservationRows = List<Object<Observation>, MAX_OBSERVATIONS>;
const MANIFEST_GENERATION: u64 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ObservationEnvelope {
    manifest_sha256: String,
    generation: u64,
    key_dictionary: BTreeMap<String, String>,
    observations: ObservationRows,
}

struct ManifestIdentity<'a> {
    digest: &'a str,
    dictionary: &'a BTreeMap<String, String>,
}

fn read_observations(
    bytes: &[u8],
    manifest: Option<ManifestIdentity<'_>>,
) -> std::result::Result<(ObservationRows, bool), &'static str> {
    if let Some(expected) = manifest
        && bytes.trim_ascii_start().starts_with(b"{")
    {
        // Map deserialization alone would silently overwrite duplicate job keys.
        crate::json::Document::parse(bytes, &regen_core::contracts::Limits::bounded())
            .map_err(|_err| "observation_json")?;
        let Object(envelope) = serde_json::from_slice::<Object<ObservationEnvelope>>(bytes)
            .map_err(|_err| "observation_json")?;
        if envelope.manifest_sha256 != expected.digest {
            return Err("observation_manifest_sha256_mismatch");
        }
        if envelope.generation != MANIFEST_GENERATION {
            return Err("observation_generation_mismatch");
        }
        if &envelope.key_dictionary != expected.dictionary {
            return Err("observation_key_dictionary_mismatch");
        }
        Ok((envelope.observations, true))
    } else {
        serde_json::from_slice(bytes)
            .map(|rows| (rows, false))
            .map_err(|_err| "observation_json")
    }
}

/// A read-only startup proposal computed from a coherent, acyclic plan.
#[derive(Debug)]
pub struct Proposal {
    generation: u64,
    input: Binding,
    catalog: BTreeSet<Key>,
    selected: BTreeMap<Key, usize>,
    slots: Vec<Slot>,
    edges: Vec<Object<Edge>>,
}

/// Optional evidence input. A failed capture is distinct from an absent input.
#[derive(Clone, Copy, Debug)]
pub enum Observations<'a> {
    NotSupplied,
    Bytes(&'a [u8]),
    Unavailable,
    Oversized,
}

/// The review result, before any external authentication of supplied evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Proposal,
    Supported,
    Unsupported,
}

/// The outcome and its public-data-only report.
#[derive(Debug)]
pub struct Review {
    pub status: Status,
    pub report: Value,
}

#[derive(Debug, Serialize)]
struct Binding {
    bytes: usize,
    sha256: String,
}

impl Binding {
    fn of(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.len(),
            sha256: sha256(bytes),
        }
    }
}

impl Proposal {
    /// Parse and validate a public plan and compute its earliest permissible slots.
    ///
    /// # Errors
    /// Refuses oversized or malformed JSON, incoherent populations and occurrences, and strict
    /// dependency cycles. Parser errors do not repeat untrusted text.
    #[expect(
        clippy::indexing_slicing,
        reason = "J-FALSE-POSITIVE: the selected index is assigned from the same population used to size the graph"
    )]
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_INPUT_BYTES {
            return Err(Error::invalid(
                "rollout_plan_bytes",
                format!("the rollout plan exceeds {MAX_INPUT_BYTES} bytes"),
            ));
        }
        let Object(Plan { generation, catalog, selected, edges }) = serde_json::from_slice(bytes)
            .map_err(|_| Error::invalid("rollout_plan_json", "supply a typed JSON plan with unique fields and at most 1024 catalog keys, 256 selected jobs and 1024 edges"))?;
        let catalog_count = catalog.0.len();
        let inventory: BTreeSet<_> = catalog.0.into_iter().collect();
        if inventory.len() != catalog_count {
            return Err(Error::invalid(
                "rollout_catalog_duplicate",
                "catalog keys must be unique",
            ));
        }
        if selected.0.is_empty() {
            return Err(Error::invalid(
                "rollout_selection_empty",
                "select at least one cataloged job",
            ));
        }
        let mut keys = BTreeMap::new();
        for (index, key) in selected.0.iter().copied().enumerate() {
            if !inventory.contains(&key) {
                return Err(Error::invalid(
                    "rollout_selection_unknown",
                    format!("selected job {key} is not in the catalog"),
                ));
            }
            if keys.insert(key, index).is_some() {
                return Err(Error::invalid(
                    "rollout_selection_duplicate",
                    format!("selected job {key} occurs more than once"),
                ));
            }
        }
        let mut serials = BTreeSet::new();
        let mut outgoing = vec![Vec::new(); keys.len()];
        let mut indegree = vec![0; keys.len()];
        for Object(edge) in &edges.0 {
            if !serials.insert(edge.serial) {
                return Err(edge_error(
                    "rollout_serial_duplicate",
                    edge,
                    "edge serials must be unique",
                ));
            }
            let Some(&consumer) = keys.get(&edge.consumer) else {
                return Err(edge_error(
                    "rollout_consumer_unselected",
                    edge,
                    "the consumer must be selected",
                ));
            };
            let provider = keys.get(&edge.provider).copied();
            if edge.mode == Mode::Required && provider.is_none() {
                return Err(edge_error(
                    "rollout_required_unselected",
                    edge,
                    "a required provider must be selected",
                ));
            }
            if edge.mode != Mode::Soft && provider.is_none() && !inventory.contains(&edge.provider)
            {
                return Err(edge_error(
                    "rollout_provider_unknown",
                    edge,
                    "a non-advisory provider must be in the catalog",
                ));
            }
            if let Some(provider) = provider.filter(|_| edge.mode.strict()) {
                outgoing[provider].push(consumer);
                indegree[consumer] += 1;
            }
        }
        let waves = earliest(&selected.0, &outgoing, indegree)?;
        let slots = selected
            .0
            .into_iter()
            .zip(waves)
            .map(|(key, wave)| Slot { key, wave })
            .collect();
        Ok(Self {
            generation,
            input: Binding::of(bytes),
            catalog: inventory,
            selected: keys,
            slots,
            edges: edges.0,
        })
    }

    /// Return the proposal and reconcile a separately supplied observation bag, if any.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "J-FALSE-POSITIVE: consumer indices were checked and assigned when these same slots were built"
    )]
    pub fn review(&self, observations: Observations<'_>) -> Review {
        let mut strict = Vec::new();
        let mut membership = Vec::new();
        let mut advisories = Vec::new();
        let mut external = BTreeSet::new();
        let mut obligations = Vec::new();
        for Object(edge) in &self.edges {
            let selected = self.selected.contains_key(&edge.provider);
            let outside = !selected && self.catalog.contains(&edge.provider);
            if outside {
                external.insert(edge.provider);
            }
            if selected && edge.mode.strict() {
                strict.push(edge);
            }
            match edge.mode {
                Mode::Required => membership.push(edge),
                Mode::Soft => advisories.push(json!({"edge":edge,"provider":if selected { "selected" } else if outside { "external" } else { "unresolved" }})),
                Mode::Ready | Mode::Resource => obligations.push(Obligation {
                    generation: self.generation,
                    edge,
                    boundary: self.slots[self.selected[&edge.consumer]].wave,
                }),
                Mode::Order => (),
            }
        }
        obligations.sort_unstable_by_key(|row| (row.boundary, row.edge.serial));
        let checked = reconcile(&obligations, observations, None);
        let diagram = diagram(&self.slots, &strict);
        let diagram_omitted = diagram.is_none().then_some("graph_limits");
        Review {
            status: checked.status,
            report: json!({
                "format": REPORT_FORMAT,
                "generation": self.generation,
                "status": checked.status,
                "applied": false,
                "scope": "Offline only. Supplied rows are not authenticated; no deployment or activation was performed.",
                "input": self.input,
                "evidence": checked.binding,
                "observation_binding_verified": checked.binding_verified,
                "observation_binding_scope": checked.binding_scope,
                "slots": self.slots,
                "strict_dependencies": strict,
                "membership": membership,
                "advisories": advisories,
                "external_providers": external,
                "obligations": obligations,
                "outstanding": checked.outstanding,
                "diagnostics": checked.diagnostics,
                "diagram": diagram,
                "diagram_omitted": diagram_omitted,
            }),
        }
    }
}

fn edge_error(code: &'static str, edge: &Edge, message: &str) -> Error {
    Error::invalid(code, format!("edge {}: {message}", edge.serial))
}

// Process the sources of the strict graph. A job becomes available after every strict
// predecessor, at which point its maximum predecessor wave + 1 is final. Parallel occurrences
// each increment and decrement indegree once; membership and advisory edges never enter it.
#[expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: worklist entries and endpoints are indices into all three graph tables"
)]
fn earliest(
    selected: &[Key],
    outgoing: &[Vec<usize>],
    mut indegree: Vec<usize>,
) -> Result<Vec<u64>> {
    let mut queue: VecDeque<_> = indegree
        .iter()
        .enumerate()
        .filter_map(|(i, &degree)| (degree == 0).then_some(i))
        .collect();
    let mut waves = vec![0; selected.len()];
    while let Some(provider) = queue.pop_front() {
        let following = waves[provider] + 1;
        for &consumer in &outgoing[provider] {
            waves[consumer] = waves[consumer].max(following);
            indegree[consumer] -= 1;
            if indegree[consumer] == 0 {
                queue.push_back(consumer);
            }
        }
    }
    if let Some(start) = indegree.iter().position(|&degree| degree != 0) {
        return Err(cycle(selected, outgoing, &indegree, start));
    }
    Ok(waves)
}

#[expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: the residual graph uses the checked indices of the selected population, and path positions index prior walk entries"
)]
fn cycle(selected: &[Key], outgoing: &[Vec<usize>], indegree: &[usize], start: usize) -> Error {
    // Every residual vertex still has a predecessor in the residual graph. Follow these
    // predecessors until one repeats; reverse the repeated section to show provider → consumer.
    let mut predecessor: Vec<_> = (0..selected.len()).collect();
    for (provider, consumers) in outgoing.iter().enumerate() {
        if indegree[provider] != 0 {
            for &consumer in consumers {
                if indegree[consumer] != 0 {
                    predecessor[consumer] = provider;
                }
            }
        }
    }
    let mut path = Vec::new();
    let mut positions = vec![None; selected.len()];
    let mut current = start;
    let first = loop {
        if let Some(first) = positions[current] {
            break first;
        }
        positions[current] = Some(path.len());
        path.push(current);
        current = predecessor[current];
    };
    let display = std::iter::once(current)
        .chain(path[first..].iter().rev().copied())
        .map(|index| selected[index].to_string())
        .collect::<Vec<_>>()
        .join(" -> ");
    Error::invalid(
        "rollout_strict_cycle",
        format!("strict dependency cycle: {display}"),
    )
}

#[derive(Debug)]
struct EvidenceCheck {
    status: Status,
    binding: Option<Binding>,
    binding_verified: bool,
    binding_scope: &'static str,
    outstanding: Vec<u64>,
    diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Serialize)]
struct Diagnostic {
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    row: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    serial: Option<u64>,
}

#[derive(Debug, Eq, PartialEq)]
enum Match {
    Unseen,
    Exact,
    Rejected,
}

fn reconcile(
    obligations: &[Obligation<'_>],
    supplied: Observations<'_>,
    manifest: Option<ManifestIdentity<'_>>,
) -> EvidenceCheck {
    let unchecked = |binding, code: Option<_>| EvidenceCheck {
        status: if code.is_some() {
            Status::Unsupported
        } else {
            Status::Proposal
        },
        binding,
        binding_verified: false,
        binding_scope: if code.is_some() {
            "unverified"
        } else {
            "not_supplied"
        },
        outstanding: obligations.iter().map(|row| row.edge.serial).collect(),
        diagnostics: code
            .map(|code| Diagnostic {
                code,
                row: None,
                serial: None,
            })
            .into_iter()
            .collect(),
    };
    let bytes = match supplied {
        Observations::NotSupplied => return unchecked(None, None),
        Observations::Unavailable => return unchecked(None, Some("observation_capture")),
        Observations::Oversized => return unchecked(None, Some("observation_bytes")),
        Observations::Bytes(bytes) if bytes.len() > MAX_INPUT_BYTES => {
            return unchecked(None, Some("observation_bytes"));
        }
        Observations::Bytes(bytes) => bytes,
    };
    let binding = Some(Binding::of(bytes));
    let (List(observations), binding_verified) = match read_observations(bytes, manifest) {
        Ok(rows) => rows,
        Err(code) => return unchecked(binding, Some(code)),
    };
    match_observations(obligations, &observations, binding, binding_verified)
}

fn match_observations(
    obligations: &[Obligation<'_>],
    observations: &[Object<Observation>],
    binding: Option<Binding>,
    binding_verified: bool,
) -> EvidenceCheck {
    let mut by_serial: BTreeMap<_, _> = obligations
        .iter()
        .map(|row| (row.edge.serial, (row, Match::Unseen)))
        .collect();
    let mut diagnostics = Vec::new();
    for (index, Object(row)) in observations.iter().enumerate() {
        let Some((expected, state)) = by_serial.get_mut(&row.edge.serial) else {
            diagnostics.push(Diagnostic {
                code: "observation_extra",
                row: Some(index + 1),
                serial: None,
            });
            continue;
        };
        let code = if *state != Match::Unseen {
            "observation_duplicate"
        } else if row.generation != expected.generation {
            "observation_generation"
        } else if &row.edge != expected.edge {
            "observation_edge"
        } else if row.boundary != expected.boundary {
            "observation_boundary"
        } else if !row.passed {
            "observation_negative"
        } else {
            *state = Match::Exact;
            continue;
        };
        *state = Match::Rejected;
        diagnostics.push(Diagnostic {
            code,
            row: Some(index + 1),
            serial: Some(expected.edge.serial),
        });
    }
    let mut outstanding = Vec::new();
    for obligation in obligations {
        let serial = obligation.edge.serial;
        match by_serial.get(&serial) {
            Some((_, Match::Exact)) => (),
            Some((_, Match::Unseen)) | None => {
                diagnostics.push(Diagnostic {
                    code: "observation_missing",
                    row: None,
                    serial: Some(serial),
                });
                outstanding.push(serial);
            }
            Some((_, Match::Rejected)) => outstanding.push(serial),
        }
    }
    let status = if diagnostics.is_empty() {
        Status::Supported
    } else {
        Status::Unsupported
    };
    EvidenceCheck {
        status,
        binding,
        binding_verified,
        binding_scope: if binding_verified {
            "manifest_sha256_generation_key_dictionary"
        } else {
            "edge_rows_only_unpinned"
        },
        outstanding,
        diagnostics,
    }
}

fn diagram_with_labels(
    slots: &[Slot],
    strict: &[&Edge],
    names: Option<&BTreeMap<Key, String>>,
) -> Option<Value> {
    // The native architecture renderer has a fixed view inventory budget independent of rollout.
    if slots.len() > 9 || strict.len() > 12 {
        return None;
    }
    let nodes: Vec<_> = slots
        .iter()
        .map(|slot| {
            let technical = names
                .and_then(|map| map.get(&slot.key))
                .cloned()
                .unwrap_or_else(|| slot.key.to_string());
            json!({
                "id": slot.key.diagram_id(),
                "label": format!("Wave {}", slot.wave),
                "technical": technical,
            })
        })
        .collect();
    let edges: Vec<_> = strict
        .iter()
        .map(|edge| {
            json!({
                "id": format!("edge-{}", edge.serial),
                "from": edge.provider.diagram_id(),
                "to": edge.consumer.diagram_id(),
                "label": edge.mode,
                "relation": "dependency",
            })
        })
        .collect();
    let description = "Arrows show strict precedence between selected jobs. External providers have no startup slot; membership, advisory references and observations are reported separately.";
    Some(json!({
        "format": "regen.diagram/1", "id": "rollout-review", "root": "startup",
        "title": "Earliest startup waves", "description": description,
        "views": [{"id": "startup", "title": "Selected jobs", "description": description,
            "size": "fit", "layout": {"kind": "architecture", "direction": "right"},
            "nodes": nodes, "edges": edges}]
    }))
}

fn diagram(slots: &[Slot], strict: &[&Edge]) -> Option<Value> {
    diagram_with_labels(slots, strict, None)
}

/// Extract a `critx.rollout-review/1` startup-wave, conflict, and formal rollout-availability
/// review directly from a deployment manifest in any of the 10 supported formats.
///
/// # Errors
/// Refuses unsupported formats, malformed/unpinned/secret-bearing manifests, unknown dependency
/// targets, and strict dependency cycles (with human-readable service names in the cycle path).
#[expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: service indices are assigned sequentially from the same service vector used to size the graph"
)]
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: single-pass manifest rollout review binds keys, edges, availability, conflicts, and diagram coherently"
)]
pub fn review_manifest(
    format: &str,
    bytes: &[u8],
    observations: Observations<'_>,
) -> Result<Review> {
    use crate::workload_spec::{self, DependencyCondition, SpecFormat};

    let Some(spec_format) = SpecFormat::named(format) else {
        return Err(Error::invalid(
            "rollout_manifest_format",
            "Select compose, k8s, pod, nixos, quadlet, ansible, terraform, puppet, chef, or salt for --rollout",
        ));
    };
    let backend = match spec_format {
        SpecFormat::Compose => Backend::Compose,
        SpecFormat::K8s | SpecFormat::Pod => Backend::Kubernetes,
        SpecFormat::Nixos => Backend::Nixos,
        SpecFormat::Quadlet => Backend::Quadlet,
        SpecFormat::Ansible => Backend::Ansible,
        SpecFormat::Terraform => Backend::Terraform,
        SpecFormat::Puppet => Backend::Puppet,
        SpecFormat::Chef => Backend::Chef,
        SpecFormat::Salt => Backend::Salt,
    };

    let spec = workload_spec::parse_spec(spec_format, bytes)?;
    let mut service_keys: BTreeMap<String, (Key, usize)> = BTreeMap::new();
    let mut key_to_name: BTreeMap<Key, String> = BTreeMap::new();
    let mut key_dictionary: BTreeMap<String, String> = BTreeMap::new();
    let mut selected_keys: Vec<Key> = Vec::with_capacity(spec.services.len());
    for (idx, svc) in spec.services.iter().enumerate() {
        let key = Key(backend, 0, 1, (idx + 1) as u64);
        service_keys.insert(svc.id.clone(), (key, idx));
        key_to_name.insert(key, svc.id.clone());
        key_dictionary.insert(key.to_string(), svc.id.clone());
        selected_keys.push(key);
    }

    let mut outgoing = vec![Vec::new(); selected_keys.len()];
    let mut indegree = vec![0usize; selected_keys.len()];
    let mut edges: Vec<Object<Edge>> = Vec::new();
    let mut next_serial = 1u64;

    for (consumer_idx, svc) in spec.services.iter().enumerate() {
        let consumer_key = selected_keys[consumer_idx];
        for dep in &svc.depends_on {
            let Some(&(provider_key, provider_idx)) = service_keys.get(&dep.service) else {
                return Err(Error::invalid(
                    "rollout_provider_unknown",
                    format!(
                        "service {} depends on undeclared service {}",
                        svc.id, dep.service
                    ),
                ));
            };
            let (mode, condition) = match dep.condition {
                DependencyCondition::ServiceStarted | DependencyCondition::UnitAfter => {
                    (Mode::Order, 1)
                }
                DependencyCondition::UnitRequires => (Mode::Required, 4),
                DependencyCondition::UnitWants => (Mode::Soft, 5),
                DependencyCondition::ServiceHealthy => (Mode::Ready, 2),
                DependencyCondition::ServiceCompletedSuccessfully => (Mode::Resource, 3),
            };
            if mode.strict() {
                outgoing[provider_idx].push(consumer_idx);
                indegree[consumer_idx] += 1;
            }
            edges.push(Object(Edge {
                serial: next_serial,
                provider: provider_key,
                consumer: consumer_key,
                mode,
                condition,
            }));
            next_serial += 1;
        }
    }

    // Compute earliest permissible startup waves; map any cycle to human-readable service names.
    let waves = match earliest(&selected_keys, &outgoing, indegree) {
        Ok(w) => w,
        Err(mut err) => {
            if err.code == "rollout_strict_cycle" {
                let mut readable = err.message.clone();
                for (key_str, svc_name) in &key_dictionary {
                    readable = readable.replace(key_str, svc_name);
                }
                err.message = readable;
            }
            return Err(err);
        }
    };

    let slots: Vec<Slot> = selected_keys
        .iter()
        .copied()
        .zip(waves)
        .map(|(key, wave)| Slot { key, wave })
        .collect();
    let selected_map: BTreeMap<Key, usize> = selected_keys
        .iter()
        .copied()
        .enumerate()
        .map(|(i, k)| (k, i))
        .collect();
    let mut strict = Vec::new();
    let mut membership = Vec::new();
    let mut obligations = Vec::new();
    for Object(edge) in &edges {
        if edge.mode.strict() {
            strict.push(edge);
        } else {
            membership.push(edge);
        }
        if edge.mode.guarded() {
            obligations.push(Obligation {
                generation: MANIFEST_GENERATION,
                edge,
                boundary: slots[selected_map[&edge.consumer]].wave,
            });
        }
    }
    obligations.sort_unstable_by_key(|row| (row.boundary, row.edge.serial));

    let input = Binding::of(bytes);
    let checked = reconcile(
        &obligations,
        observations,
        Some(ManifestIdentity {
            digest: &input.sha256,
            dictionary: &key_dictionary,
        }),
    );
    let port_conflicts = workload_spec::detect_port_conflicts(&spec);
    let mount_conflicts = workload_spec::detect_mount_conflicts(&spec);
    let availability = workload_spec::rollout_availability(&spec);
    let has_conflicts = !port_conflicts.is_empty() || !mount_conflicts.is_empty();
    let has_deadlock = availability.iter().any(|a| a.deadlocked);
    let status = if has_conflicts || has_deadlock {
        Status::Unsupported
    } else {
        checked.status
    };
    let mut diagnostics = serde_json::to_value(&checked.diagnostics).unwrap_or_else(|_| json!([]));
    if let Some(arr) = diagnostics.as_array_mut() {
        for _ in &port_conflicts {
            arr.push(json!({"code": "rollout_port_conflict"}));
        }
        for _ in &mount_conflicts {
            arr.push(json!({"code": "rollout_mount_conflict"}));
        }
        for entry in &availability {
            if entry.deadlocked {
                arr.push(json!({
                    "code": "rollout_availability_deadlock",
                    "service": entry.service
                }));
            }
        }
    }

    let diagram = diagram_with_labels(&slots, &strict, Some(&key_to_name));
    let diagram_omitted = diagram.is_none().then_some("graph_limits");
    let condition_dictionary = json!({
        "1": "service_started",
        "2": "service_healthy",
        "3": "service_completed_successfully",
        "4": "required_key",
        "5": "wanted_key"
    });

    Ok(Review {
        status,
        report: json!({
            "format": REPORT_FORMAT,
            "generation": MANIFEST_GENERATION,
            "source_format": spec_format.as_str(),
            "status": status,
            "applied": false,
            "scope": "Offline only. Supplied rows are not authenticated; no deployment or activation was performed.",
            "input": input,
            "evidence": checked.binding,
            "observation_binding_verified": checked.binding_verified,
            "observation_binding_scope": checked.binding_scope,
            "key_dictionary": key_dictionary,
            "condition_dictionary": condition_dictionary,
            "slots": slots,
            "strict_dependencies": strict,
            "membership": membership,
            "advisories": [],
            "external_providers": [],
            "obligations": obligations,
            "outstanding": checked.outstanding,
            "diagnostics": diagnostics,
            "port_conflicts": port_conflicts,
            "mount_conflicts": mount_conflicts,
            "rollout_availability": availability,
            "diagram": diagram,
            "diagram_omitted": diagram_omitted,
        }),
    })
}
