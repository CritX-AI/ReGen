// SPDX-License-Identifier: Apache-2.0
//! Read-only graph projections. Declarations and supplied evidence are not execution,
//! verification, permission or scheduling. Occurrence identity is never a digest.
use crate::{
    ArtifactStorage, BindingStorage, Cancellation, Error, Result,
    contracts::{Disposition, Limits},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Capability,
    Planned,
    Observed,
    Domain,
    Engine,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Available,
    Unavailable,
    Unknown,
    Unsupported,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Subject {
    Capability {
        profile: BindingStorage,
    },
    Artifact {
        artifact: ArtifactStorage,
    },
    Domain {
        model: BindingStorage,
        state: String,
    },
    Engine {
        owner: BindingStorage,
        observation: ArtifactStorage,
        native_id: String,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// Stable occurrence ID, including for two occurrences of identical bytes.
    pub id: String,
    pub label: String,
    pub availability: Availability,
    pub subject: Subject,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    pub availability: Availability,
    #[serde(deserialize_with = "crate::required_nullable")]
    pub binding: Option<BindingStorage>,
    pub detail: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Derivation,
    Configuration,
    Template,
    Model,
    Policy,
    Reference,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transformation {
    /// First-class transformation occurrence, independent of operation identity.
    /// Multiple port edges may name this occurrence; inconsistent reuse rejects.
    pub id: String,
    /// Exact operation semantics, not an effect or authority grant.
    pub operation: BindingStorage,
    pub profile: BindingStorage,
    pub resources: Vec<ArtifactStorage>,
    pub declared_losses: Vec<String>,
    pub inverse: Constraint,
    pub comparator: Constraint,
    pub qualification: Constraint,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub id: String,
    pub relation: Relation,
    pub from: String,
    pub from_port: String,
    pub to: String,
    pub to_port: String,
    /// Additional conjunctive prerequisites. The `from` endpoint is also required.
    pub prerequisites: Vec<String>,
    pub transformation: Transformation,
    pub evidence: Vec<Evidence>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    Coverage,
    RoundTripBytes,
    RoundTripSyntax,
    RoundTripValues,
    RoundTripDomain,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Finding {
    Supported,
    Failed,
    Unknown,
    Unsupported,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OccurrenceBinding {
    pub occurrence: String,
    pub artifact: ArtifactStorage,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub id: String,
    pub transformation: String,
    pub edge: String,
    pub from_port: String,
    pub to_port: String,
    pub dimension: Dimension,
    pub finding: Finding,
    pub detail: String,
    pub reference: ArtifactStorage,
    /// Applicability is exact and checked against the edge, including resources
    /// and occurrence IDs. Supported is a supplied finding, never host verification.
    pub operation: BindingStorage,
    pub profile: BindingStorage,
    pub resources: Vec<ArtifactStorage>,
    pub inputs: Vec<OccurrenceBinding>,
    pub outputs: Vec<OccurrenceBinding>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub format: String,
    pub id: String,
    pub title: String,
    /// A graph has exactly one lane; a renderer never synthesizes a joined lane.
    pub layer: Layer,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub nodes: usize,
    pub edges: usize,
    pub text_bytes: usize,
    pub steps: usize,
}
impl Bounds {
    pub fn selected(limits: &Limits) -> Self {
        Self {
            nodes: limits.dag_nodes as usize,
            edges: limits.dag_edges as usize,
            text_bytes: limits.control_bytes.min(limits.memory_bytes / 32) as usize,
            steps: limits.expansion_nodes as usize,
        }
    }
    fn validate(&self, limits: &Limits) -> Result<()> {
        let maximum = Self::selected(limits);
        if self.nodes == 0
            || self.edges == 0
            || self.text_bytes == 0
            || self.steps == 0
            || self.nodes > maximum.nodes
            || self.edges > maximum.edges
            || self.text_bytes > maximum.text_bytes
            || self.steps > maximum.steps
        {
            return Err(Error::limit("graph selected positive bounds"));
        }
        Ok(())
    }
}
fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("graph", message)
}
struct Budget<'a> {
    left: usize,
    text: usize,
    max_text: usize,
    cancel: &'a dyn Cancellation,
}
impl Budget<'_> {
    fn step(&mut self) -> Result<()> {
        if self.cancel.is_cancelled() {
            return Err(Error::new(
                Disposition::Cancelled,
                "graph_cancelled",
                "graph projection cancelled",
            ));
        }
        self.left = self
            .left
            .checked_sub(1)
            .ok_or_else(|| Error::limit("graph work budget"))?;
        Ok(())
    }
    fn text(&mut self, text: &str) -> Result<()> {
        self.step()?;
        self.text = self
            .text
            .checked_add(text.len())
            .ok_or_else(|| Error::limit("graph text"))?;
        if self.text > self.max_text
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            return Err(Error::limit("graph text bound or control character"));
        }
        Ok(())
    }
    fn id(&mut self, id: &str) -> Result<()> {
        self.text(id)?;
        if !crate::valid_id(id) {
            return Err(invalid("invalid graph identity"));
        }
        Ok(())
    }
    fn binding(&mut self, binding: &BindingStorage) -> Result<()> {
        self.text(binding.id())?;
        self.text(binding.version())?;
        self.text(binding.digest())?;
        binding.validate()
    }
    fn artifact(&mut self, artifact: &ArtifactStorage) -> Result<()> {
        self.id(artifact.id())?;
        self.text(artifact.role())?;
        self.text(artifact.media_type())?;
        self.text(artifact.digest())?;
        self.binding(artifact.profile())?;
        artifact.with_view(|view| view.display_name.map_or(Ok(()), |name| self.text(name)))?;
        artifact.validate()
    }
}
pub fn same_artifact(left: &ArtifactStorage, right: &ArtifactStorage) -> bool {
    right.with_view(|view| left.matches(view))
}
fn same_resources(left: &[ArtifactStorage], right: &[ArtifactStorage]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| same_artifact(a, b))
}
fn same_constraint(left: &Constraint, right: &Constraint) -> bool {
    left.availability == right.availability
        && left.binding == right.binding
        && left.detail == right.detail
}
fn same_transformation(left: &Transformation, right: &Transformation) -> bool {
    left.id == right.id
        && left.operation == right.operation
        && left.profile == right.profile
        && same_resources(&left.resources, &right.resources)
        && left.declared_losses == right.declared_losses
        && same_constraint(&left.inverse, &right.inverse)
        && same_constraint(&left.comparator, &right.comparator)
        && same_constraint(&left.qualification, &right.qualification)
}
/// Indexed borrowed source. No graph clone or digest deduplication is performed.
pub struct Validated<'a> {
    graph: &'a Graph,
    nodes: BTreeMap<&'a str, usize>,
    edges: BTreeMap<&'a str, usize>,
    transformations: BTreeMap<&'a str, &'a Transformation>,
    outgoing: Vec<Vec<usize>>,
    incoming: Vec<Vec<usize>>,
    bounds: Bounds,
}
impl std::fmt::Debug for Validated<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Validated")
            .field("nodes", &self.nodes.len())
            .field("edges", &self.edges.len())
            .field("transformations", &self.transformations.len())
            .finish_non_exhaustive()
    }
}
impl Graph {
    pub fn validate<'a>(
        &'a self,
        bounds: &Bounds,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Validated<'a>> {
        limits.validate()?;
        bounds.validate(limits)?;
        let mut budget = Budget {
            left: bounds.steps,
            text: 0,
            max_text: bounds.text_bytes,
            cancel,
        };
        budget.step()?;
        if self.format != "regen.graph/1"
            || self.nodes.len() > bounds.nodes
            || self.edges.len() > bounds.edges
        {
            return Err(invalid("graph version or population bound"));
        }
        budget.id(&self.id)?;
        budget.text(&self.title)?;
        let mut nodes = BTreeMap::new();
        for (index, node) in self.nodes.iter().enumerate() {
            budget.id(&node.id)?;
            budget.text(&node.label)?;
            if nodes.insert(node.id.as_str(), index).is_some() {
                return Err(invalid("duplicate occurrence ID"));
            }
            match (&self.layer, &node.subject) {
                (Layer::Capability, Subject::Capability { profile }) => budget.binding(profile)?,
                (Layer::Planned | Layer::Observed, Subject::Artifact { artifact }) => {
                    budget.artifact(artifact)?;
                    // Artifact IDs can repeat; the node ID is the exact occurrence.
                }
                (Layer::Domain, Subject::Domain { model, state }) => {
                    budget.binding(model)?;
                    budget.text(state)?;
                }
                (
                    Layer::Engine,
                    Subject::Engine {
                        owner,
                        observation,
                        native_id,
                    },
                ) => {
                    budget.binding(owner)?;
                    budget.artifact(observation)?;
                    budget.text(native_id)?;
                    if native_id.is_empty() {
                        return Err(invalid("empty native engine observation identity"));
                    }
                }
                _ => return Err(invalid("subject belongs to a different graph layer")),
            }
        }
        let mut outgoing = vec![Vec::new(); self.nodes.len()];
        let mut incoming = vec![Vec::new(); self.nodes.len()];
        let mut edge_ids = BTreeMap::new();
        let mut evidence_ids = BTreeSet::new();
        let mut transformations = BTreeMap::<&str, &Transformation>::new();
        for (index, edge) in self.edges.iter().enumerate() {
            budget.id(&edge.id)?;
            budget.id(&edge.from_port)?;
            budget.id(&edge.to_port)?;
            budget.id(&edge.from)?;
            budget.id(&edge.to)?;
            if edge_ids.insert(edge.id.as_str(), index).is_some() {
                return Err(invalid("duplicate edge identity"));
            }
            let from = *nodes
                .get(edge.from.as_str())
                .ok_or_else(|| invalid("dangling edge source"))?;
            let to = *nodes
                .get(edge.to.as_str())
                .ok_or_else(|| invalid("dangling edge target"))?;
            let mut required = BTreeSet::new();
            required.insert(edge.from.as_str());
            for prerequisite in &edge.prerequisites {
                budget.id(prerequisite)?;
                if !nodes.contains_key(prerequisite.as_str()) || !required.insert(prerequisite) {
                    return Err(invalid("dangling or duplicate prerequisite"));
                }
            }
            budget.id(&edge.transformation.id)?;
            if nodes.contains_key(edge.transformation.id.as_str()) {
                return Err(invalid(
                    "transformation and artifact occurrence identities collide",
                ));
            }
            for constraint in [
                &edge.transformation.inverse,
                &edge.transformation.comparator,
                &edge.transformation.qualification,
            ] {
                budget.text(&constraint.detail)?;
                if let Some(binding) = &constraint.binding {
                    budget.binding(binding)?;
                }
                if constraint.availability == Availability::Available
                    && constraint.binding.is_none()
                {
                    return Err(invalid(
                        "available capability constraint requires its exact binding",
                    ));
                }
            }
            budget.binding(&edge.transformation.operation)?;
            budget.binding(&edge.transformation.profile)?;
            let mut resources = BTreeSet::new();
            if edge.transformation.resources.len() as u64 > limits.resources {
                return Err(Error::limit("graph transformation resources"));
            }
            for resource in &edge.transformation.resources {
                budget.artifact(resource)?;
                if !resources.insert(resource.id()) {
                    return Err(invalid("duplicate transformation resource identity"));
                }
            }
            for loss in &edge.transformation.declared_losses {
                budget.text(loss)?;
            }
            if let Some(previous) =
                transformations.insert(&edge.transformation.id, &edge.transformation)
                && !same_transformation(previous, &edge.transformation)
            {
                return Err(invalid("inconsistent transformation occurrence reuse"));
            }
            if nodes.len() + transformations.len() > bounds.nodes {
                return Err(Error::limit(
                    "artifact and transformation occurrence population",
                ));
            }
            if edge.relation == Relation::Reference
                && (!edge.prerequisites.is_empty() || !edge.evidence.is_empty())
            {
                return Err(invalid(
                    "references cannot masquerade as prerequisite or conversion evidence",
                ));
            }
            for evidence in &edge.evidence {
                budget.id(&evidence.id)?;
                budget.text(&evidence.detail)?;
                budget.artifact(&evidence.reference)?;
                budget.id(&evidence.transformation)?;
                if evidence.transformation != edge.transformation.id {
                    return Err(invalid("evidence transformation occurrence mismatch"));
                }
                budget.id(&evidence.edge)?;
                budget.id(&evidence.from_port)?;
                budget.id(&evidence.to_port)?;
                if evidence.edge != edge.id
                    || evidence.from_port != edge.from_port
                    || evidence.to_port != edge.to_port
                {
                    return Err(invalid("evidence edge or port applicability mismatch"));
                }
                if !evidence_ids.insert(evidence.id.as_str()) {
                    return Err(invalid("duplicate evidence identity"));
                }
                budget.binding(&evidence.operation)?;
                budget.binding(&evidence.profile)?;
                if evidence.resources.len() as u64 > limits.resources {
                    return Err(Error::limit("graph evidence resources"));
                }
                for resource in &evidence.resources {
                    budget.artifact(resource)?;
                }
                if evidence.operation != edge.transformation.operation
                    || evidence.profile != edge.transformation.profile
                    || !same_resources(&evidence.resources, &edge.transformation.resources)
                {
                    return Err(invalid(
                        "evidence operation/profile/resource applicability mismatch",
                    ));
                }
                if !matches!(self.layer, Layer::Observed)
                    && matches!(evidence.finding, Finding::Supported | Finding::Failed)
                {
                    return Err(invalid(
                        "performed conversion findings require an observed artifact lane",
                    ));
                }
                if evidence.inputs.len() != required.len() || evidence.outputs.len() != 1 {
                    return Err(invalid(
                        "evidence must bind every actual operand occurrence",
                    ));
                }
                let mut seen = BTreeSet::new();
                for operand in &evidence.inputs {
                    budget.id(&operand.occurrence)?;
                    budget.artifact(&operand.artifact)?;
                    if !required.contains(operand.occurrence.as_str())
                        || !seen.insert(operand.occurrence.as_str())
                    {
                        return Err(invalid("evidence input occurrence mismatch"));
                    }
                    let node = &self.nodes[nodes[operand.occurrence.as_str()]];
                    if !matches!(&node.subject,Subject::Artifact{artifact} if same_artifact(artifact,&operand.artifact))
                    {
                        return Err(invalid("evidence input byte identity mismatch"));
                    }
                }
                let output = &evidence.outputs[0];
                budget.id(&output.occurrence)?;
                budget.artifact(&output.artifact)?;
                if output.occurrence != edge.to
                    || !matches!(&self.nodes[to].subject,Subject::Artifact{artifact} if same_artifact(artifact,&output.artifact))
                {
                    return Err(invalid(
                        "evidence output occurrence or byte identity mismatch",
                    ));
                }
            }
            if edge.relation != Relation::Reference {
                outgoing[from].push(index);
            }
            incoming[to].push(index);
            // Prerequisites are real DAG dependencies, even without a separately
            // declared visual edge. They participate in cycle admission.
        }
        for edges in &mut outgoing {
            edges.sort_by(|a, b| self.edges[*a].id.cmp(&self.edges[*b].id));
        }
        for edges in &mut incoming {
            edges.sort_by(|a, b| self.edges[*a].id.cmp(&self.edges[*b].id));
        }
        if matches!(self.layer, Layer::Planned | Layer::Observed) {
            let mut degree = vec![0usize; self.nodes.len()];
            let mut dependents = vec![Vec::new(); self.nodes.len()];
            for edge in &self.edges {
                if edge.relation == Relation::Reference {
                    continue;
                }
                let to = nodes[edge.to.as_str()];
                for source in std::iter::once(&edge.from).chain(&edge.prerequisites) {
                    budget.step()?;
                    degree[to] += 1;
                    dependents[nodes[source.as_str()]].push(to);
                }
            }
            let mut ready: VecDeque<_> = degree
                .iter()
                .enumerate()
                .filter(|(_, d)| **d == 0)
                .map(|(i, _)| i)
                .collect();
            let mut visited = 0;
            while let Some(node) = ready.pop_front() {
                budget.step()?;
                visited += 1;
                for &to in &dependents[node] {
                    budget.step()?;
                    degree[to] -= 1;
                    if degree[to] == 0 {
                        ready.push_back(to);
                    }
                }
            }
            if visited != self.nodes.len() {
                return Err(invalid("artifact dependency graph contains a cycle"));
            }
        }
        Ok(Validated {
            graph: self,
            nodes,
            edges: edge_ids,
            transformations,
            outgoing,
            incoming,
            bounds: bounds.clone(),
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectedNode<'a> {
    pub id: &'a str,
    pub boundary: bool,
    /// Number of incoming edge declarations hidden behind this exact stub.
    pub hidden_incoming: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct Projection<'a> {
    pub graph_id: &'a str,
    pub layer: Layer,
    pub nodes: Vec<ProjectedNode<'a>>,
    pub transformations: Vec<&'a str>,
    pub edges: Vec<&'a str>,
    /// Exact prerequisite relations, including those without standalone edges.
    pub prerequisites: Vec<Prerequisite<'a>>,
    pub hidden_nodes: usize,
    pub hidden_transformations: usize,
    pub hidden_edges: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct Prerequisite<'a> {
    pub edge: &'a str,
    pub occurrence: &'a str,
    pub target: &'a str,
}
#[derive(Clone, Debug, Serialize)]
pub struct MissingPrerequisite<'a> {
    pub occurrence: &'a str,
    pub availability: Availability,
}
#[derive(Clone, Debug, Serialize)]
pub struct ConstraintGap<'a> {
    pub transformation: &'a str,
    pub constraint: &'static str,
    pub availability: Availability,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosureScope {
    /// All non-reference incoming artifact dependencies and their prerequisites.
    ArtifactAncestors,
    /// Chosen capability/domain/engine transitions and their explicit prerequisites;
    /// unrelated incoming alternatives are not conjunctive obligations.
    PathObligations,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Path<'a> {
    Selected {
        /// Ordered shortest chain only; never the whole prerequisite population.
        chain_edges: Vec<&'a str>,
        /// Stable complete declared obligation inventory under `closure_scope`.
        required_edges: Vec<&'a str>,
        required_occurrences: Vec<&'a str>,
        prerequisites: Vec<Prerequisite<'a>>,
        closure_scope: ClosureScope,
        unavailable: Vec<MissingPrerequisite<'a>>,
        constraints: Vec<ConstraintGap<'a>>,
        /// Structural shortest-path selection never performs admission.
        admissibility: &'static str,
    },
    Unreachable,
    HopBound,
}
impl<'a> Validated<'a> {
    pub fn source(&self) -> &'a Graph {
        self.graph
    }
    pub fn node(&self, id: &str) -> Option<&'a Node> {
        self.nodes.get(id).map(|i| &self.graph.nodes[*i])
    }
    pub fn edge(&self, id: &str) -> Option<&'a Edge> {
        self.edges.get(id).map(|i| &self.graph.edges[*i])
    }
    pub fn transformation(&self, id: &str) -> Option<&'a Transformation> {
        self.transformations.get(id).copied()
    }
    fn budget<'b>(&self, cancel: &'b dyn Cancellation) -> Budget<'b> {
        Budget {
            left: self.bounds.steps,
            text: 0,
            max_text: self.bounds.text_bytes,
            cancel,
        }
    }
    /// Empty selection means the complete graph. Nonempty selection keeps all
    /// incoming edges and conjunctive prerequisites as exact-ID boundary stubs.
    pub fn project(
        &self,
        selected: &[String],
        cancel: &dyn Cancellation,
    ) -> Result<Projection<'a>> {
        let mut budget = self.budget(cancel);
        budget.step()?;
        if selected.len() > self.bounds.nodes {
            return Err(Error::limit("graph selection"));
        }
        let mut visible = BTreeSet::new();
        if selected.is_empty() {
            for id in self.nodes.keys() {
                budget.step()?;
                visible.insert(*id);
            }
        } else {
            for id in selected {
                budget.step()?;
                let (id, _) = self
                    .nodes
                    .get_key_value(id.as_str())
                    .ok_or_else(|| invalid("unknown selected occurrence"))?;
                visible.insert(*id);
            }
        }
        let mut included = visible.clone();
        let mut edges = Vec::new();
        let mut prerequisites = Vec::new();
        let mut transformations = BTreeSet::new();
        for edge in &self.graph.edges {
            budget.step()?;
            if visible.contains(edge.to.as_str()) {
                included.insert(edge.from.as_str());
                edges.push(edge.id.as_str());
                transformations.insert(edge.transformation.id.as_str());
                for source in &edge.prerequisites {
                    budget.step()?;
                    included.insert(source.as_str());
                    prerequisites.push(Prerequisite {
                        edge: &edge.id,
                        occurrence: source,
                        target: &edge.to,
                    });
                }
            }
        }
        edges.sort_unstable();
        prerequisites.sort_by(|a, b| (a.edge, a.occurrence).cmp(&(b.edge, b.occurrence)));
        let nodes = included
            .iter()
            .map(|&id| ProjectedNode {
                id,
                boundary: !visible.contains(id),
                hidden_incoming: if visible.contains(id) {
                    0
                } else {
                    self.incoming[self.nodes[id]].len()
                },
            })
            .collect();
        let hidden_transformations = self.transformations.len() - transformations.len();
        Ok(Projection {
            graph_id: &self.graph.id,
            layer: self.graph.layer,
            nodes,
            transformations: transformations.into_iter().collect(),
            hidden_nodes: self.graph.nodes.len() - included.len(),
            hidden_transformations,
            hidden_edges: self.graph.edges.len() - edges.len(),
            edges,
            prerequisites,
        })
    }
    /// One deterministic shortest path, not all-path enumeration. Every queued
    /// node is visited once, cyclic domain/engine lanes terminate, and a work cap
    /// or cancellation rejects instead of returning an apparently complete path.
    pub fn path(
        &self,
        start: &str,
        end: &str,
        max_hops: usize,
        cancel: &dyn Cancellation,
    ) -> Result<Path<'a>> {
        let mut budget = self.budget(cancel);
        budget.step()?;
        if max_hops > self.bounds.nodes {
            return Err(Error::limit("graph path hop bound"));
        }
        let start = *self
            .nodes
            .get(start)
            .ok_or_else(|| invalid("unknown path source"))?;
        let end = *self
            .nodes
            .get(end)
            .ok_or_else(|| invalid("unknown path target"))?;
        let mut distance = vec![usize::MAX; self.graph.nodes.len()];
        let mut previous = vec![None; self.graph.nodes.len()];
        distance[start] = 0;
        let mut queue = VecDeque::from([start]);
        let mut bounded = false;
        while let Some(node) = queue.pop_front() {
            budget.step()?;
            if node == end {
                break;
            }
            for &edge in &self.outgoing[node] {
                budget.step()?;
                let target = self.nodes[self.graph.edges[edge].to.as_str()];
                if distance[target] != usize::MAX {
                    continue;
                }
                if distance[node] == max_hops {
                    bounded = true;
                    continue;
                }
                distance[target] = distance[node] + 1;
                previous[target] = Some(edge);
                queue.push_back(target);
            }
        }
        if distance[end] == usize::MAX {
            return Ok(if bounded {
                Path::HopBound
            } else {
                Path::Unreachable
            });
        }
        let mut chain_edges = Vec::new();
        let mut required = BTreeSet::from([start, end]);
        let mut cursor = end;
        while cursor != start {
            budget.step()?;
            let index = previous[cursor].ok_or_else(|| invalid("broken path predecessor"))?;
            let edge = &self.graph.edges[index];
            chain_edges.push(edge.id.as_str());
            for prerequisite in &edge.prerequisites {
                budget.step()?;
                required.insert(self.nodes[prerequisite.as_str()]);
            }
            cursor = self.nodes[edge.from.as_str()];
            required.insert(cursor);
        }
        chain_edges.reverse();
        // Build/lineage dependencies are conjunctive. Incoming alternative
        // capability conversions or domain/engine transitions are not.
        let artifact_lane = matches!(self.graph.layer, Layer::Planned | Layer::Observed);
        if artifact_lane {
            let mut pending: VecDeque<_> = required.iter().copied().collect();
            while let Some(node) = pending.pop_front() {
                budget.step()?;
                for &index in &self.incoming[node] {
                    budget.step()?;
                    let edge = &self.graph.edges[index];
                    if edge.relation == Relation::Reference {
                        continue;
                    }
                    for id in std::iter::once(&edge.from).chain(&edge.prerequisites) {
                        budget.step()?;
                        let index = self.nodes[id.as_str()];
                        if required.insert(index) {
                            pending.push_back(index);
                        }
                    }
                }
            }
        }
        let selected_edges = if artifact_lane {
            BTreeSet::new()
        } else {
            chain_edges.iter().copied().collect()
        };
        let mut gaps = BTreeMap::new();
        let mut required_edges = Vec::new();
        let mut prerequisites = Vec::new();
        for edge in &self.graph.edges {
            budget.step()?;
            let relevant = if artifact_lane {
                required.contains(&self.nodes[edge.to.as_str()])
            } else {
                selected_edges.contains(edge.id.as_str())
            };
            if edge.relation == Relation::Reference || !relevant {
                continue;
            }
            required_edges.push(edge.id.as_str());
            for occurrence in &edge.prerequisites {
                budget.step()?;
                prerequisites.push(Prerequisite {
                    edge: &edge.id,
                    occurrence,
                    target: &edge.to,
                });
            }
            for (name, constraint) in [
                ("inverse", &edge.transformation.inverse),
                ("comparator", &edge.transformation.comparator),
                ("qualification", &edge.transformation.qualification),
            ] {
                budget.step()?;
                if constraint.availability != Availability::Available {
                    gaps.insert(
                        (edge.transformation.id.as_str(), name),
                        ConstraintGap {
                            transformation: &edge.transformation.id,
                            constraint: name,
                            availability: constraint.availability,
                        },
                    );
                }
            }
        }
        required_edges.sort_unstable();
        prerequisites.sort_by(|a, b| (a.edge, a.occurrence).cmp(&(b.edge, b.occurrence)));
        let mut unavailable = Vec::new();
        let mut required_occurrences = Vec::with_capacity(required.len());
        for index in required {
            budget.step()?;
            let node = &self.graph.nodes[index];
            required_occurrences.push(node.id.as_str());
            if node.availability != Availability::Available {
                unavailable.push(MissingPrerequisite {
                    occurrence: &node.id,
                    availability: node.availability,
                });
            }
        }
        required_occurrences.sort_unstable();
        unavailable.sort_by_key(|item| item.occurrence);
        Ok(Path::Selected {
            chain_edges,
            required_edges,
            required_occurrences,
            prerequisites,
            closure_scope: if artifact_lane {
                ClosureScope::ArtifactAncestors
            } else {
                ClosureScope::PathObligations
            },
            unavailable,
            constraints: gaps.into_values().collect(),
            admissibility: "not_evaluated",
        })
    }
}
