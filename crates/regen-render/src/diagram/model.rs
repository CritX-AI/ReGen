// SPDX-License-Identifier: Apache-2.0
//! Authored presentation data. These declarations are not execution or evidence findings.
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub format: String,
    pub id: String,
    pub title: String,
    pub description: String,
    pub root: String,
    pub views: Vec<View>,
    /// Override automatic viewer selection for embedded figures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "interactive_flag")]
    pub interactive: Option<bool>,
    #[serde(default)]
    pub palette: Option<super::palette::Palette>,
}

// A missing flag selects automatic mode. A supplied value must be a boolean.
fn interactive_flag<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<bool>, D::Error> {
    bool::deserialize(input).map(Some)
}

impl Book {
    /// Show controls only when navigation or inspection adds to the drawing.
    #[must_use]
    pub fn is_interactive(&self) -> bool {
        self.interactive.unwrap_or_else(|| {
            let [view] = self.views.as_slice() else {
                return self.views.len() > 1;
            };
            if matches!(
                view.layout,
                Layout::BubbleGraph { .. }
                    | Layout::ExplodedAxonometric { .. }
                    | Layout::AssuranceCase {}
            ) {
                return true;
            }
            let edge_details = view.edges.iter().any(|edge| {
                !edge.notes.is_empty()
                    || edge.before.is_some()
                    || edge.after.is_some()
                    || edge.metadata != super::palette::Metadata::default()
            });
            if edge_details || view.nodes.iter().any(Node::has_structural_details) {
                return true;
            }
            // Short node/edge descriptions on concise figures stay in the static transcript.
            view.nodes.len() > 8
                && (view
                    .nodes
                    .iter()
                    .any(|node| !node.description.trim().is_empty())
                    || view
                        .edges
                        .iter()
                        .any(|edge| !edge.description.trim().is_empty()))
        })
    }
}

impl Node {
    fn has_structural_details(&self) -> bool {
        if self.child.is_some()
            || !self.notes.is_empty()
            || self.metadata != super::palette::Metadata::default()
            || self.data.case().is_some()
        {
            return true;
        }
        // Roles, step numbers, bit ranges and trace cells already appear in the
        // drawing. Class compartments and table projections can hide rows.
        match &self.data {
            NodeData::Class {
                attributes,
                operations,
                ..
            } => attributes.len() > 5 || operations.len() > 5,
            NodeData::Table {
                columns,
                visible,
                indexes,
                ..
            } => !indexes.is_empty() || (!visible.is_empty() && visible.len() < columns.len()),
            NodeData::Host { artifacts, .. } => !artifacts.is_empty(),
            NodeData::Delta { before, after } => before.is_some() || after.is_some(),
            NodeData::LayerBand { note, .. } => !note.trim().is_empty() && note != &self.technical,
            // Physical dimensions, exact time intervals and calculated schedules
            // have readings beyond the visible labels.
            NodeData::Part { .. }
            | NodeData::TimingTrack { .. }
            | NodeData::ScheduleTask { .. } => true,
            _ => false,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub id: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub size: Size,
    pub layout: Layout,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    #[default]
    DocInline,
    DocWide,
    Fit,
}
impl Size {
    /// Fixed presets, or a minimum readable two-row legend strip for `Fit`.
    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Self::DocInline => (960, 600),
            Self::DocWide => (1280, 720),
            Self::Fit => (640, 160),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Down,
    Right,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Layout {
    Architecture {
        #[serde(default)]
        groups: Vec<Group>,
        #[serde(default)]
        direction: Direction,
    },
    Flowchart {
        #[serde(default)]
        direction: Direction,
    },
    StateMachine {
        #[serde(default)]
        direction: Direction,
    },
    Tree {
        root: String,
        #[serde(default)]
        direction: Direction,
    },
    HighLevel {
        phases: Vec<Group>,
        boundary: String,
        #[serde(default)]
        orchestration: Option<String>,
        #[serde(default)]
        crosscuts: Vec<String>,
    },
    DataFlow {
        lanes: Vec<Group>,
        steps: Vec<Group>,
    },
    Kanban {
        columns: Vec<BoardColumn>,
    },
    Deployment {
        zones: Vec<Group>,
    },
    DependencyGraph {},
    #[serde(rename = "bubble_graph")]
    BubbleGraph {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        metric: String,
    },
    UmlClass {},
    DatabaseSchema {},
    ArchitectureDelta {
        before: String,
        after: String,
    },
    Loop {
        hub: String,
        stations: Vec<String>,
    },
    ExplodedAxonometric {
        #[serde(default)]
        gap: Option<u32>,
    },
    /// A Goal Structuring Notation (GSN Community Standard v3) argument.
    /// Supported-by relations rank elements downward; in-context-of elements
    /// stand beside the element they qualify.
    AssuranceCase {},
    /// Time-ordered interactions across actor/service lifelines with optional activations and combined fragments.
    Sequence {
        #[serde(default)]
        fragments: Vec<SequenceFragment>,
    },
    /// Ordered numbered stages (`01`..`07`), with a separate number and content box in either direction.
    Steps {
        #[serde(default)]
        direction: Direction,
    },
    /// Vertically stacked abstraction, governance-control, or compensating-security bands.
    LayerStack {
        #[serde(default)]
        axis_label: String,
        #[serde(default)]
        axis_direction: LayerAxisDirection,
    },
    /// Fixed-width bit-offset header or register layout with a shared top bit-boundary ruler.
    PacketStructure {
        bits_per_row: u32,
        #[serde(default)]
        source: String,
    },
    /// Fixed four-column traceability matrix (`Source`, `Requirement`, `Satisfied by`, `Verified by`) surfacing missing links explicitly.
    RequirementTraceability {},
    /// Activity-on-node finish-to-start precedence DAG with computed ES, EF, LS, LF, total float, and critical path.
    ScheduleNetwork {
        unit: String,
    },
    /// Conserved or loss-tracked flow-quantity bars and horizontal-tangent ribbons across 2..=4 stage columns.
    Sankey {
        stages: Vec<Group>,
        #[serde(default)]
        unit: String,
    },
    /// Multi-track digital, bus/value, and execution-window waveforms over `[0, duration]` with deadline/budget markers.
    TimingDiagram {
        duration: u64,
        unit: String,
        #[serde(default)]
        markers: Vec<TimingMarker>,
    },
    /// Deductive Boolean Fault Tree Analysis (`AND`, `OR`, `Voting` gates and basic/undeveloped/conditioning/external events).
    FaultTree {
        top_event: String,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerAxisDirection {
    #[default]
    Down,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FragmentOperator {
    Opt,
    Alt,
    Loop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FragmentRegion {
    pub guard: String,
    /// 1-based inclusive start index into `view.edges`.
    pub start_message: u32,
    /// 1-based inclusive end index into `view.edges`.
    pub end_message: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceFragment {
    pub id: String,
    pub operator: FragmentOperator,
    pub regions: Vec<FragmentRegion>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    #[default]
    Sync,
    Return,
    Async,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimingSegment {
    pub until: u64,
    pub state: WaveformState,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaveformState {
    Low,
    High,
    Value,
    Idle,
    Executing,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimingMarker {
    pub id: String,
    pub at: u64,
    pub label: String,
    #[serde(default)]
    pub deadline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultEventKind {
    Intermediate,
    Basic,
    Undeveloped,
    Conditioning,
    External,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FaultGate {
    And {},
    Or {},
    Voting { at_least: u32, of: u32 },
}

impl Layout {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Architecture { .. } => "architecture",
            Self::Flowchart { .. } => "flowchart",
            Self::StateMachine { .. } => "state_machine",
            Self::Tree { .. } => "tree",
            Self::HighLevel { .. } => "high_level",
            Self::DataFlow { .. } => "data_flow",
            Self::Kanban { .. } => "kanban",
            Self::Deployment { .. } => "deployment",
            Self::DependencyGraph {} => "dependency_graph",
            Self::BubbleGraph { .. } => "bubble_graph",
            Self::UmlClass {} => "uml_class",
            Self::DatabaseSchema {} => "database_schema",
            Self::ArchitectureDelta { .. } => "architecture_delta",
            Self::Loop { .. } => "loop",
            Self::ExplodedAxonometric { .. } => "exploded_axonometric",
            Self::AssuranceCase {} => "assurance_case",
            Self::Sequence { .. } => "sequence",
            Self::Steps { .. } => "steps",
            Self::LayerStack { .. } => "layer_stack",
            Self::PacketStructure { .. } => "packet_structure",
            Self::RequirementTraceability {} => "requirement_traceability",
            Self::ScheduleNetwork { .. } => "schedule_network",
            Self::Sankey { .. } => "sankey",
            Self::TimingDiagram { .. } => "timing_diagram",
            Self::FaultTree { .. } => "fault_tree",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardColumn {
    pub id: String,
    pub label: String,
    pub state: ColumnState,
    #[serde(default)]
    pub limit: Option<u32>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnState {
    Queue,
    Active,
    Terminal,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(default)]
    pub technical: String,
    #[serde(default)]
    pub focal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(default)]
    pub child: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub data: NodeData,
    #[serde(default)]
    pub metadata: super::palette::Metadata,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NodeData {
    Component {
        #[serde(default)]
        role: Role,
    },
    Start {},
    End {},
    Step {},
    Decision {},
    Merge {},
    State {
        #[serde(default)]
        band: StateBand,
    },
    Class {
        #[serde(default)]
        interface: bool,
        #[serde(default, rename = "abstract")]
        is_abstract: bool,
        #[serde(default)]
        attributes: Vec<String>,
        #[serde(default)]
        operations: Vec<String>,
    },
    Table {
        schema: String,
        columns: Vec<Column>,
        #[serde(default)]
        visible: Vec<String>,
        #[serde(default)]
        indexes: Vec<String>,
    },
    Host {
        host_type: HostType,
        replicas: u32,
        artifacts: Vec<DeployedArtifact>,
    },
    Card {
        ticket: String,
        owner: String,
        state: CardState,
    },
    Part {
        footprint: Footprint,
        thickness: u32,
        level: u32,
    },
    Delta {
        before: Option<ComponentState>,
        after: Option<ComponentState>,
    },
    /// GSN Goal: a claim, drawn as a rectangle.
    Goal {
        statement: String,
        #[serde(default)]
        status: Option<CaseStatus>,
        #[serde(default)]
        undeveloped: bool,
        #[serde(default)]
        uninstantiated: bool,
        /// GSN Defeated decorator: a cross over the element.
        #[serde(default)]
        defeated: bool,
    },
    /// GSN Strategy: how a Goal is broken down, drawn as a parallelogram.
    Strategy {
        statement: String,
        #[serde(default)]
        status: Option<CaseStatus>,
        #[serde(default)]
        undeveloped: bool,
        #[serde(default)]
        uninstantiated: bool,
        /// GSN Defeated decorator: a cross over the element.
        #[serde(default)]
        defeated: bool,
    },
    /// GSN Solution: a reference to evidence, drawn as a circle.
    Solution {
        statement: String,
        #[serde(default)]
        status: Option<CaseStatus>,
        #[serde(default)]
        evidence: Option<Evidence>,
        #[serde(default)]
        uninstantiated: bool,
        /// GSN Defeated decorator: a cross over the element.
        #[serde(default)]
        defeated: bool,
        /// GSN Assurance Claim Point (1:5.2.2): the identifier of the
        /// confidence argument for the referenced artefact, drawn as a solid
        /// square with the identifier beside it.
        #[serde(default)]
        claim_point: Option<String>,
    },
    /// GSN Context, drawn as a rounded rectangle.
    Context {
        statement: String,
        #[serde(default)]
        status: Option<CaseStatus>,
        #[serde(default)]
        uninstantiated: bool,
        /// GSN Defeated decorator: a cross over the element.
        #[serde(default)]
        defeated: bool,
        /// GSN Assurance Claim Point (1:5.2.2) on the referenced artefact.
        #[serde(default)]
        claim_point: Option<String>,
    },
    /// GSN Assumption, drawn as an ellipse marked A.
    Assumption {
        statement: String,
        #[serde(default)]
        status: Option<CaseStatus>,
        #[serde(default)]
        uninstantiated: bool,
        /// GSN Defeated decorator: a cross over the element.
        #[serde(default)]
        defeated: bool,
    },
    /// GSN Justification, drawn as an ellipse marked J.
    Justification {
        statement: String,
        #[serde(default)]
        status: Option<CaseStatus>,
        #[serde(default)]
        uninstantiated: bool,
        /// GSN Defeated decorator: a cross over the element.
        #[serde(default)]
        defeated: bool,
    },
    /// GSN Away Goal: a Goal developed in another module, drawn as a
    /// rectangle with a band naming that module.
    AwayGoal {
        statement: String,
        module: String,
        /// The goal's identifier in its module, shown in place of the node id.
        #[serde(default)]
        goal: Option<String>,
        #[serde(default)]
        status: Option<CaseStatus>,
        #[serde(default)]
        uninstantiated: bool,
        /// GSN Defeated decorator: a cross over the element.
        #[serde(default)]
        defeated: bool,
    },
    /// GSN Module: a packaged argument, drawn as a tabbed rectangle. Its
    /// content opens through the node's `child` view.
    Module {
        statement: String,
        #[serde(default)]
        status: Option<CaseStatus>,
        #[serde(default)]
        uninstantiated: bool,
        /// GSN Defeated decorator: a cross over the element.
        #[serde(default)]
        defeated: bool,
    },
    /// Sequence diagram actor or service lifeline (`sequence` views).
    Participant {
        #[serde(default)]
        actor: bool,
    },
    /// Numbered method stage (`steps` views).
    StageStep {
        number: String,
    },
    /// Horizontal abstraction, control, or compensating-defense band (`layer_stack` views).
    LayerBand {
        index: String,
        #[serde(default)]
        note: String,
    },
    /// Fixed-width bit-offset header or register field (`packet_structure` views).
    BitField {
        bit_offset: u32,
        bit_width: u32,
    },
    /// Requirement traceability row (`requirement_traceability` views).
    TraceRow {
        source_id: String,
        #[serde(default)]
        source_label: String,
        #[serde(default)]
        satisfied_by_id: Option<String>,
        #[serde(default)]
        satisfied_by_label: String,
        #[serde(default)]
        verified_by_id: Option<String>,
        #[serde(default)]
        verified_by_label: String,
    },
    /// Activity-on-node schedule task with positive fixed-point/decimal duration (`schedule_network` views).
    ScheduleTask {
        duration: String,
    },
    /// Flow-quantity stage bar (`sankey` views; node `stage` names the `Sankey.stages` column ID).
    SankeyNode {
        #[serde(default)]
        value_text: String,
    },
    /// Waveform or execution track (`timing_diagram` views).
    TimingTrack {
        segments: Vec<TimingSegment>,
    },
    /// Fault-tree event with an optional logic gate decomposing into child events (`fault_tree` views).
    FaultEvent {
        event_kind: FaultEventKind,
        #[serde(default)]
        gate: Option<FaultGate>,
    },
}

/// The eight GSN element kinds of an assurance case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CaseKind {
    Goal,
    Strategy,
    Solution,
    Context,
    Assumption,
    Justification,
    AwayGoal,
    Module,
}
impl CaseKind {
    /// Reader-facing name of the kind.
    pub fn label(self) -> &'static str {
        match self {
            Self::Goal => "Goal",
            Self::Strategy => "Strategy",
            Self::Solution => "Solution",
            Self::Context => "Context",
            Self::Assumption => "Assumption",
            Self::Justification => "Justification",
            Self::AwayGoal => "Away Goal",
            Self::Module => "Module",
        }
    }
    /// The authored `data.kind` spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::Goal => "goal",
            Self::Strategy => "strategy",
            Self::Solution => "solution",
            Self::Context => "context",
            Self::Assumption => "assumption",
            Self::Justification => "justification",
            Self::AwayGoal => "away_goal",
            Self::Module => "module",
        }
    }
    /// Context, Assumption and Justification stand beside the element they qualify.
    pub fn contextual(self) -> bool {
        matches!(self, Self::Context | Self::Assumption | Self::Justification)
    }
}
/// A borrowed view of one assurance-case element's data.
#[derive(Clone, Copy, PartialEq)]
pub struct CaseElement<'a> {
    pub kind: CaseKind,
    pub statement: &'a str,
    pub status: Option<CaseStatus>,
    pub undeveloped: bool,
    pub uninstantiated: bool,
    pub defeated: bool,
    pub evidence: Option<&'a Evidence>,
    pub module: Option<&'a str>,
    /// An Away Goal's identifier in its own module.
    pub goal: Option<&'a str>,
    /// A claim point's identifier on a Solution or Context (GSN 1:5.2.2).
    pub claim_point: Option<&'a str>,
}
impl std::fmt::Debug for CaseElement<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaseElement")
            .field("kind", &self.kind)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}
impl NodeData {
    /// The GSN element this node is, if it is one.
    pub fn case(&self) -> Option<CaseElement<'_>> {
        fn element(
            kind: CaseKind,
            statement: &str,
            status: Option<CaseStatus>,
            undeveloped: bool,
            uninstantiated: bool,
            defeated: bool,
        ) -> CaseElement<'_> {
            CaseElement {
                kind,
                statement,
                status,
                undeveloped,
                uninstantiated,
                defeated,
                evidence: None,
                module: None,
                goal: None,
                claim_point: None,
            }
        }
        Some(match self {
            Self::Goal {
                statement,
                status,
                undeveloped,
                uninstantiated,
                defeated,
            } => element(
                CaseKind::Goal,
                statement,
                *status,
                *undeveloped,
                *uninstantiated,
                *defeated,
            ),
            Self::Strategy {
                statement,
                status,
                undeveloped,
                uninstantiated,
                defeated,
            } => element(
                CaseKind::Strategy,
                statement,
                *status,
                *undeveloped,
                *uninstantiated,
                *defeated,
            ),
            Self::Solution {
                statement,
                status,
                evidence,
                uninstantiated,
                defeated,
                claim_point,
            } => CaseElement {
                evidence: evidence.as_ref(),
                claim_point: claim_point.as_deref(),
                ..element(
                    CaseKind::Solution,
                    statement,
                    *status,
                    false,
                    *uninstantiated,
                    *defeated,
                )
            },
            Self::Context {
                statement,
                status,
                uninstantiated,
                defeated,
                claim_point,
            } => CaseElement {
                claim_point: claim_point.as_deref(),
                ..element(
                    CaseKind::Context,
                    statement,
                    *status,
                    false,
                    *uninstantiated,
                    *defeated,
                )
            },
            Self::Assumption {
                statement,
                status,
                uninstantiated,
                defeated,
            } => element(
                CaseKind::Assumption,
                statement,
                *status,
                false,
                *uninstantiated,
                *defeated,
            ),
            Self::Justification {
                statement,
                status,
                uninstantiated,
                defeated,
            } => element(
                CaseKind::Justification,
                statement,
                *status,
                false,
                *uninstantiated,
                *defeated,
            ),
            Self::AwayGoal {
                statement,
                module,
                goal,
                status,
                uninstantiated,
                defeated,
            } => CaseElement {
                module: Some(module.as_str()),
                goal: goal.as_deref(),
                ..element(
                    CaseKind::AwayGoal,
                    statement,
                    *status,
                    false,
                    *uninstantiated,
                    *defeated,
                )
            },
            Self::Module {
                statement,
                status,
                uninstantiated,
                defeated,
            } => element(
                CaseKind::Module,
                statement,
                *status,
                false,
                *uninstantiated,
                *defeated,
            ),
            _ => return None,
        })
    }
}
impl Default for NodeData {
    fn default() -> Self {
        Self::Component {
            role: Role::Backend,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Backend,
    Input,
    Store,
    External,
    Optional,
    Boundary,
}
/// Review status of an assurance-case element. Presentation only: it colours
/// the element under "Color by: state" and opens in the inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseStatus {
    Planned,
    InProgress,
    Supported,
    Challenged,
    Unknown,
    NotRun,
}
impl CaseStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Planned => "Planned",
            Self::InProgress => "In progress",
            Self::Supported => "Supported",
            Self::Challenged => "Challenged",
            Self::Unknown => "Unknown",
            Self::NotRun => "Not run",
        }
    }
}
/// The file a Solution cites, bound by its SHA-256.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub path: String,
    pub sha256: String,
    pub kind: String,
    /// The evidence class: a technical check, a human review record or an
    /// authored design record. Presentation only.
    #[serde(default)]
    pub class: Option<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateBand {
    #[default]
    Phase,
    Wait,
    Success,
    Failure,
    Cancelled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostType {
    Host,
    Vm,
    Pod,
    Managed,
    Edge,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeployedArtifact {
    pub name: String,
    pub version: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardState {
    Normal,
    Blocked,
    Waiting,
    Done,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    pub sql_type: String,
    #[serde(default)]
    pub constraints: Vec<Constraint>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Constraint {
    Pk,
    Fk,
    Uq,
    Nn,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Footprint {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub depth: u32,
    #[serde(default)]
    pub radius: u32,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentState {
    pub label: String,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub properties: Vec<Property>,
    #[serde(default)]
    pub position: Option<Position>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Property {
    pub name: String,
    pub value: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub column: u32,
    pub row: u32,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "J-INTERFACE: regen.diagram/1 exposes independent optional, defeated, activate and deactivate flags on the same public edge"
)]
pub struct Edge {
    pub id: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(default)]
    pub relation: Relation,
    #[serde(default)]
    pub optional: bool,
    /// GSN Defeated decorator on a relationship (assurance_case views only).
    #[serde(default)]
    pub defeated: bool,
    /// GSN Assurance Claim Point (1:5.2.1) on a supported_by or in_context_of
    /// relationship: the identifier of its confidence argument, drawn as a
    /// solid square on the relationship (assurance_case views only).
    #[serde(default)]
    pub claim_point: Option<String>,
    #[serde(default)]
    pub from_field: Option<String>,
    #[serde(default)]
    pub to_field: Option<String>,
    #[serde(default)]
    pub multiplicity: Option<Multiplicity>,
    #[serde(default)]
    pub on_delete: Option<DeleteAction>,
    #[serde(default)]
    pub before: Option<EdgeState>,
    #[serde(default)]
    pub after: Option<EdgeState>,
    #[serde(default)]
    pub metadata: super::palette::Metadata,
    #[serde(default)]
    pub message_kind: Option<MessageKind>,
    #[serde(default)]
    pub activate: bool,
    #[serde(default)]
    pub deactivate: bool,
    #[serde(default)]
    pub quantity: Option<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    #[default]
    Flow,
    Dependency,
    Reference,
    Trigger,
    Read,
    Association,
    Inheritance,
    Realization,
    Composition,
    Aggregation,
    ForeignKey,
    /// GSN SupportedBy: inferential or evidential support, from the supported
    /// element to the one supporting it.
    SupportedBy,
    /// GSN InContextOf: from a Goal or Strategy to its Context, Assumption,
    /// Justification, Away Goal or Module.
    InContextOf,
    /// GSN Challenges (dialectic extension): from a Goal, Away Goal or
    /// Solution to the element or relationship it challenges. `to` names a
    /// node or, for a challenge to a relationship, an edge of the same view.
    Challenges,
    Blocked,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Multiplicity {
    pub from: String,
    pub to: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteAction {
    Cascade,
    Restrict,
    SetNull,
    NoAction,
    SetDefault,
}
impl DeleteAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cascade => "DELETE CASCADE",
            Self::Restrict => "DELETE RESTRICT",
            Self::SetNull => "DELETE NULL",
            Self::NoAction => "NO ACTION",
            Self::SetDefault => "DELETE DEFAULT",
        }
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeState {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub relation: Relation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub format: String,
    pub theme: String,
    #[serde(default)]
    pub appearance: Appearance,
    /// Canvas behind the drawing in SVG and PNG images, independent of the ink.
    #[serde(default)]
    pub background: Background,
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub palette: Option<super::palette::Palette>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Image canvas only. Node fills, label masks and other marks keep their colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    #[default]
    Transparent,
    /// Opaque paper in the selected appearance.
    Paper,
}
