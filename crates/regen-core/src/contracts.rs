// SPDX-License-Identifier: Apache-2.0
//! Implemented closure of regen.contract-signatures/1. Field shapes and wire semantics
//! are the frozen shared declarations; owning implementation storage is separate.
#[derive(Debug, serde::Serialize)]
pub struct Id<'a>(pub &'a str);
#[derive(Debug, serde::Serialize)]
pub struct Digest<'a>(pub &'a str);
#[derive(serde::Serialize)]
pub struct Text<'a>(pub &'a str);
impl std::fmt::Debug for Text<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Text")
            .field("bytes", &self.0.len())
            .finish_non_exhaustive()
    }
}
#[derive(Debug, serde::Serialize)]
pub struct Version<'a>(pub &'a str);
#[derive(serde::Serialize)]
pub struct Path<'a>(pub &'a str);
impl std::fmt::Debug for Path<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Path")
            .field("bytes", &self.0.len())
            .finish_non_exhaustive()
    }
}
#[derive(Debug, serde::Serialize)]
pub struct Count(pub u64);
#[derive(Debug, serde::Serialize)]
pub struct Bool(pub bool);
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Parse,
    Serialize,
    Transform,
    Render,
    Index,
    Compare,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Completed,
    Unsupported,
    InvalidInput,
    DependencyIncomplete,
    LimitExceeded,
    Cancelled,
    Timeout,
    ProtocolError,
    ProviderError,
}
#[derive(Debug, serde::Serialize)]
pub struct Binding<'a> {
    pub id: &'a Id<'a>,
    pub version: &'a Version<'a>,
    pub sha256: &'a Digest<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct ByteBinding<'a> {
    pub sha256: &'a Digest<'a>,
    pub bytes: u64,
}
#[derive(Debug, serde::Serialize)]
pub struct Span<'a> {
    pub artifact_id: &'a Id<'a>,
    pub sha256: &'a Digest<'a>,
    pub start: u64,
    pub end: u64,
}
#[derive(serde::Serialize)]
pub struct Selector<'a> {
    pub span: &'a Span<'a>,
    pub json_pointer: Option<&'a str>,
}
impl std::fmt::Debug for Selector<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Selector")
            .field("span", &self.span)
            .finish_non_exhaustive()
    }
}
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Universe {
    SourceBytes,
    LexicalTrivia,
    Syntax,
    TypedValues,
    DomainObligations,
    ProgramBranches,
}
#[derive(Debug, serde::Serialize)]
pub struct UnitRef<'a> {
    pub id: &'a Id<'a>,
    pub universe: &'a Universe,
    pub universe_version: &'a Version<'a>,
    pub span: Option<&'a Span<'a>>,
    pub occurrence: &'a Count,
    pub path: &'a [&'a Text<'a>],
}
#[derive(serde::Serialize)]
pub struct ArtifactRef<'a> {
    pub id: &'a Id<'a>,
    pub role: &'a Id<'a>,
    pub media_type: &'a str,
    pub profile: &'a Binding<'a>,
    pub bytes: u64,
    pub sha256: &'a Digest<'a>,
    pub display_name: Option<&'a str>,
}
impl std::fmt::Debug for ArtifactRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArtifactRef")
            .field("id", &self.id)
            .field("role", &self.role)
            .field("bytes", &self.bytes)
            .field("sha256", &self.sha256)
            .finish_non_exhaustive()
    }
}
#[derive(Debug, serde::Serialize)]
pub struct BoundDocument<'a> {
    pub artifact: &'a ArtifactRef<'a>,
    pub schema: &'a Binding<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub control_bytes: u64,
    pub frame_bytes: u64,
    pub stream_bytes: u64,
    pub input_resource_bytes: u64,
    pub output_bytes: u64,
    pub report_bytes: u64,
    pub stderr_bytes: u64,
    pub spool_bytes: u64,
    pub memory_bytes: u64,
    pub artifacts: u64,
    pub resources: u64,
    pub outputs: u64,
    pub streams: u64,
    pub open_streams: u64,
    pub frames: u64,
    pub units: u64,
    pub diagnostics: u64,
    pub depth: u64,
    pub dag_nodes: u64,
    pub dag_edges: u64,
    pub wall_ms: u64,
    pub cpu_ms: u64,
    pub cancel_grace_ms: u64,
    pub kill_grace_ms: u64,
    pub handshake_ms: u64,
    pub credit_bytes: u64,
    pub queue_bytes: u64,
    pub expansion_nodes: u64,
    pub alias_depth: u64,
}
#[derive(Debug, serde::Serialize)]
pub struct Implementation<'a> {
    pub adapter_id: &'a Id<'a>,
    pub version: &'a Version<'a>,
    pub package_sha256: &'a Digest<'a>,
    pub descriptor_sha256: &'a Digest<'a>,
    pub runtime_closure: &'a ByteBinding<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct OperationBinding<'a> {
    pub implementation: &'a Implementation<'a>,
    pub operation: &'a Operation,
    pub profile: &'a Binding<'a>,
    pub config: &'a BoundDocument<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct MediaProfile<'a> {
    pub media_type: &'a str,
    pub profile: &'a Binding<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct Resource<'a> {
    pub logical_id: &'a Path<'a>,
    pub artifact: &'a ArtifactRef<'a>,
    pub kind: ResourceKind,
    pub base: Option<&'a Path<'a>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Template,
    Include,
    Import,
    Partial,
    Schema,
    Locale,
    Model,
    Data,
    Seed,
    Time,
}
#[derive(Debug, serde::Serialize)]
pub struct ResourceSet<'a> {
    pub format: ResourceSetFormat,
    pub resolution: ResourceSetResolution,
    pub resources: &'a [&'a Resource<'a>],
    pub closure_sha256: &'a Digest<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct ResourceSetFormat;
#[derive(Clone, Copy, Debug)]
pub struct ResourceSetResolution;
#[derive(Debug, serde::Serialize)]
pub struct ExpectedOutput<'a> {
    pub role: &'a Id<'a>,
    pub kind: ExpectedOutputKind,
    pub minimum: u64,
    pub maximum: u64,
    pub media_profiles: &'a [&'a MediaProfile<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpectedOutputKind {
    PrimaryRequired,
    PrimaryOptional,
    InverseSupport,
    Report,
}
#[derive(Debug, serde::Serialize)]
pub struct Diagnostic<'a> {
    pub code: &'a Id<'a>,
    pub severity: DiagnosticSeverity,
    pub message: &'a Text<'a>,
    pub phase: DiagnosticPhase,
    pub related_ids: &'a [&'a Id<'a>],
    pub spans: &'a [&'a Span<'a>],
    pub units: &'a [&'a UnitRef<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticPhase {
    Admission,
    Negotiation,
    Input,
    Operation,
    Comparison,
    Output,
    Installation,
    Recovery,
}
#[derive(Debug, serde::Serialize)]
pub struct OutputDeclaration<'a> {
    pub id: &'a Id<'a>,
    pub role: &'a Id<'a>,
    pub media_type: &'a str,
    pub profile: &'a Binding<'a>,
    pub kind: OutputDeclarationKind,
    pub maximum_bytes: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputDeclarationKind {
    PrimaryRequired,
    PrimaryOptional,
    InverseSupport,
    Report,
}
#[derive(Debug, serde::Serialize)]
pub struct ArtifactPort<'a> {
    pub artifact_id: &'a Id<'a>,
    pub role: &'a Id<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct BuildNode<'a> {
    pub id: &'a Id<'a>,
    pub kind: BuildNodeKind,
    pub operation: &'a OperationBinding<'a>,
    pub inputs: &'a [&'a ArtifactPort<'a>],
    pub resources: &'a ResourceSet<'a>,
    pub outputs: &'a [&'a ExpectedOutput<'a>],
    pub depends_on: &'a [&'a Id<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildNodeKind {
    Select,
    Project,
    Rename,
    Collect,
    Order,
    Index,
    Resolve,
    Adapter,
}
#[derive(Debug, serde::Serialize)]
pub struct InstallDestination<'a> {
    pub artifact_id: &'a Id<'a>,
    pub relative_path: &'a Path<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct BuildPlan<'a> {
    pub format: BuildPlanFormat,
    pub inputs: &'a [&'a ArtifactRef<'a>],
    pub nodes: &'a [&'a BuildNode<'a>],
    pub destinations: &'a [&'a InstallDestination<'a>],
    pub limits: &'a Limits,
}
#[derive(Clone, Copy, Debug)]
pub struct BuildPlanFormat;
macro_rules! constant_wire_string {
    ($type:ty,$value:literal) => {
        impl serde::Serialize for $type {
            fn serialize<S: serde::Serializer>(
                &self,
                serializer: S,
            ) -> std::result::Result<S::Ok, S::Error> {
                serializer.serialize_str($value)
            }
        }
    };
}
constant_wire_string!(BuildPlanFormat, "regen.build-plan/1");
constant_wire_string!(ResourceSetFormat, "regen.resources/1");
constant_wire_string!(ResourceSetResolution, "portable-relative-exact/1");
pub struct KeySegment<'a> {
    pub kind: KeySegmentKind,
    pub key: &'a str,
}
impl std::fmt::Debug for KeySegment<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeySegment")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug)]
pub struct KeySegmentKind;
#[derive(Debug)]
pub struct IndexSegment {
    pub kind: IndexSegmentKind,
    pub index: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct IndexSegmentKind;
#[derive(Debug)]
pub enum ValuePathSegment<'a> {
    V0(&'a KeySegment<'a>),
    V1(&'a IndexSegment),
}
#[derive(Debug)]
pub struct ValuePath<'a>(pub &'a [&'a ValuePathSegment<'a>]);
#[derive(Debug)]
pub struct SelectConfig<'a> {
    pub format: SelectConfigFormat,
    pub paths: &'a [&'a ValuePath<'a>],
    pub missing: SelectConfigMissing,
}
#[derive(Clone, Copy, Debug)]
pub struct SelectConfigFormat;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectConfigMissing {
    Reject,
    ExplicitExclusion,
}
pub struct ProjectionField<'a> {
    pub name: &'a str,
    pub source: &'a ValuePath<'a>,
    pub missing: ProjectionFieldMissing,
}
impl std::fmt::Debug for ProjectionField<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectionField")
            .field("missing", &self.missing)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectionFieldMissing {
    Reject,
    OmitWithDisposition,
}
#[derive(Debug)]
pub struct ProjectConfig<'a> {
    pub format: ProjectConfigFormat,
    pub fields: &'a [&'a ProjectionField<'a>],
    pub unselected: ProjectConfigUnselected,
}
#[derive(Clone, Copy, Debug)]
pub struct ProjectConfigFormat;
#[derive(Clone, Copy, Debug)]
pub struct ProjectConfigUnselected;
pub struct RenameField<'a> {
    pub source: &'a str,
    pub destination: &'a str,
}
impl std::fmt::Debug for RenameField<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenameField").finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub struct RenameConfig<'a> {
    pub format: RenameConfigFormat,
    pub at: &'a ValuePath<'a>,
    pub fields: &'a [&'a RenameField<'a>],
    pub collision: RenameConfigCollision,
}
#[derive(Clone, Copy, Debug)]
pub struct RenameConfigFormat;
#[derive(Clone, Copy, Debug)]
pub struct RenameConfigCollision;
#[derive(Debug)]
pub struct CollectConfig<'a> {
    pub format: CollectConfigFormat,
    pub input_roles: &'a [&'a Id<'a>],
    pub order: CollectConfigOrder,
    pub flatten: CollectConfigFlatten,
    pub missing: CollectConfigMissing,
}
#[derive(Clone, Copy, Debug)]
pub struct CollectConfigFormat;
#[derive(Clone, Copy, Debug)]
pub struct CollectConfigOrder;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectConfigFlatten {
    None,
    OneSequenceLevel,
}
#[derive(Clone, Copy, Debug)]
pub struct CollectConfigMissing;
#[derive(Debug)]
pub struct SortKey<'a> {
    pub path: &'a ValuePath<'a>,
    pub direction: SortKeyDirection,
    pub missing: SortKeyMissing,
    pub nulls: SortKeyNulls,
    pub comparison: &'a Binding<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKeyDirection {
    Ascending,
    Descending,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKeyMissing {
    Reject,
    First,
    Last,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKeyNulls {
    First,
    Last,
}
#[derive(Debug)]
pub struct OrderConfig<'a> {
    pub format: OrderConfigFormat,
    pub keys: &'a [&'a SortKey<'a>],
    pub stable: OrderConfigStable,
}
#[derive(Clone, Copy, Debug)]
pub struct OrderConfigFormat;
#[derive(Clone, Copy, Debug)]
pub struct OrderConfigStable;
#[derive(Debug)]
pub struct IndexConfig<'a> {
    pub format: IndexConfigFormat,
    pub key: &'a ValuePath<'a>,
    pub duplicate: IndexConfigDuplicate,
    pub missing: IndexConfigMissing,
}
#[derive(Clone, Copy, Debug)]
pub struct IndexConfigFormat;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexConfigDuplicate {
    Reject,
    OrderedGroup,
}
#[derive(Clone, Copy, Debug)]
pub struct IndexConfigMissing;
#[derive(Debug)]
pub struct ReferenceTarget<'a> {
    pub reference_id: &'a Id<'a>,
    pub artifact_id: &'a Id<'a>,
    pub path: &'a ValuePath<'a>,
}
#[derive(Debug)]
pub struct ResolveConfig<'a> {
    pub format: ResolveConfigFormat,
    pub references: &'a [&'a ReferenceTarget<'a>],
    pub missing: ResolveConfigMissing,
    pub cycles: ResolveConfigCycles,
}
#[derive(Clone, Copy, Debug)]
pub struct ResolveConfigFormat;
#[derive(Clone, Copy, Debug)]
pub struct ResolveConfigMissing;
#[derive(Clone, Copy, Debug)]
pub struct ResolveConfigCycles;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InverseMode {
    PrimaryOutputOnly,
    PrimaryPlusDeclaredInverseSupport,
}
#[derive(Debug, serde::Serialize)]
pub struct Disclosure<'a> {
    pub kind: DisclosureKind,
    pub source: &'a Span<'a>,
    pub destination: &'a Selector<'a>,
    pub encoding: &'a Binding<'a>,
    pub purpose: &'a Text<'a>,
    pub extent: DisclosureExtent,
    pub required_for_inverse: &'a Bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisclosureKind {
    RawSourceCopy,
    EncodedSource,
    LexicalOrResidualReconstructionData,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisclosureExtent {
    Full,
    Partial,
    Unknown,
}
#[derive(Debug, serde::Serialize)]
pub struct OutputEntry<'a> {
    pub artifact: &'a ArtifactRef<'a>,
    pub kind: OutputEntryKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputEntryKind {
    PrimaryRequired,
    PrimaryOptional,
    InverseSupport,
    Report,
}
#[derive(Debug, serde::Serialize)]
pub struct OutputInventory<'a> {
    pub format: OutputInventoryFormat,
    pub request_id: &'a Id<'a>,
    pub entries: &'a [&'a OutputEntry<'a>],
    pub inverse_mode: &'a InverseMode,
    pub disclosure_state: OutputInventoryDisclosureState,
    pub disclosures: &'a [&'a Disclosure<'a>],
    pub source_carrying_codec: &'a Bool,
}
#[derive(Clone, Copy, Debug)]
pub struct OutputInventoryFormat;
constant_wire_string!(OutputInventoryFormat, "regen.outputs/1");
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputInventoryDisclosureState {
    Complete,
    Unknown,
}

// Compiled operation facade declaration closure (regen.contract-signatures/1).
#[derive(Debug, serde::Serialize)]
pub struct InverseRelation<'a> {
    pub forward: &'a Operation,
    pub inverse_adapter: &'a Binding<'a>,
    pub inverse_operation: &'a Operation,
    pub mode: &'a InverseMode,
    pub required_support_roles: &'a [&'a Id<'a>],
}
#[derive(Debug, serde::Serialize)]
pub struct OperationDescriptor<'a> {
    pub operation: &'a Operation,
    pub inputs: &'a [&'a MediaProfile<'a>],
    pub outputs: &'a [&'a MediaProfile<'a>],
    pub config_schema: &'a Binding<'a>,
    pub result_schema: &'a Binding<'a>,
    pub determinism: OperationDescriptorDeterminism,
    pub inverse_relations: &'a [&'a InverseRelation<'a>],
    pub limits: &'a Limits,
    pub required_capabilities: &'a [&'a Id<'a>],
    pub streaming: &'a Bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationDescriptorDeterminism {
    PureDeterministic,
    EnvironmentBound,
    NotClaimed,
}
#[derive(Debug, serde::Serialize)]
pub struct Dependency<'a> {
    pub id: &'a Id<'a>,
    pub version: &'a Version<'a>,
    pub sha256: &'a Digest<'a>,
    pub license_expression: &'a str,
    pub notices: &'a [&'a ByteBinding<'a>],
    pub kind: DependencyKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyKind {
    Compiled,
    Interpreter,
    EntryScript,
    RuntimePackage,
    Asset,
}
#[derive(Debug, serde::Serialize)]
pub struct AdapterDescriptor<'a> {
    pub format: AdapterDescriptorFormat,
    pub id: &'a Id<'a>,
    pub version: &'a Version<'a>,
    pub package_sha256: &'a Digest<'a>,
    pub contract_major: AdapterDescriptorContractMajor,
    pub minor_min: AdapterDescriptorMinorMin,
    pub minor_max: AdapterDescriptorMinorMax,
    pub operations: &'a [&'a OperationDescriptor<'a>],
    pub license_expression: &'a str,
    pub notices: &'a [&'a ByteBinding<'a>],
    pub dependencies: &'a [&'a Dependency<'a>],
    pub targets: &'a [&'a Id<'a>],
}
#[derive(Clone, Copy, Debug)]
pub struct AdapterDescriptorFormat;
#[derive(Clone, Copy, Debug)]
pub struct AdapterDescriptorContractMajor {
    contract: crate::CommonContract,
}
#[expect(
    non_upper_case_globals,
    reason = "The version 1 value retains the public unit marker's name."
)]
pub const AdapterDescriptorContractMajor: AdapterDescriptorContractMajor =
    AdapterDescriptorContractMajor::new(crate::CommonContract::V1);
impl AdapterDescriptorContractMajor {
    #[must_use]
    pub const fn new(contract: crate::CommonContract) -> Self {
        Self { contract }
    }
    #[must_use]
    pub const fn contract(self) -> crate::CommonContract {
        self.contract
    }
}
#[derive(Clone, Copy, Debug)]
pub struct AdapterDescriptorMinorMin;
#[derive(Clone, Copy, Debug)]
pub struct AdapterDescriptorMinorMax;
constant_wire_string!(AdapterDescriptorFormat, "regen.adapter/1");
impl serde::Serialize for AdapterDescriptorContractMajor {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(self.contract.major())
    }
}
impl serde::Serialize for AdapterDescriptorMinorMin {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(0)
    }
}
impl serde::Serialize for AdapterDescriptorMinorMax {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(0)
    }
}
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    FormatValidity,
    StructuralReconciliation,
    StructuralPreservation,
    SemanticRoundTrip,
    HostByteRoundTrip,
    ForwardDomainValidation,
    InputIsolation,
    DeterminismObservation,
}
#[derive(Debug, serde::Serialize)]
pub struct EquivalencePolicy<'a> {
    pub id: &'a Binding<'a>,
    pub object_order: EquivalencePolicyObjectOrder,
    pub number: EquivalencePolicyNumber,
    pub negative_zero: EquivalencePolicyNegativeZero,
    pub nan: EquivalencePolicyNan,
    pub unicode: EquivalencePolicyUnicode,
    pub absence: EquivalencePolicyAbsence,
    pub record_order: EquivalencePolicyRecordOrder,
    pub multiplicity: EquivalencePolicyMultiplicity,
    pub trivia: EquivalencePolicyTrivia,
    pub datetime: EquivalencePolicyDatetime,
    pub allowed_losses: &'a [&'a Id<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquivalencePolicyObjectOrder {
    Significant,
    Insignificant,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquivalencePolicyNumber {
    ExactValue,
    ExactSpelling,
    IeeeBits,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquivalencePolicyNegativeZero {
    Distinct,
    Equal,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquivalencePolicyNan {
    KindEqual,
    BitsEqual,
    Unsupported,
}
#[derive(Clone, Copy, Debug)]
pub struct EquivalencePolicyUnicode;
#[derive(Clone, Copy, Debug)]
pub struct EquivalencePolicyAbsence;
#[derive(Clone, Copy, Debug)]
pub struct EquivalencePolicyRecordOrder;
#[derive(Clone, Copy, Debug)]
pub struct EquivalencePolicyMultiplicity;
constant_wire_string!(EquivalencePolicyUnicode, "scalar_exact");
constant_wire_string!(EquivalencePolicyAbsence, "distinct_from_null");
constant_wire_string!(EquivalencePolicyRecordOrder, "significant");
constant_wire_string!(EquivalencePolicyMultiplicity, "preserved");
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquivalencePolicyTrivia {
    Significant,
    Ignored,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquivalencePolicyDatetime {
    TypedComponents,
    InstantEqual,
}
#[derive(Debug, serde::Serialize)]
pub struct ImplementationOracle<'a> {
    pub kind: ImplementationOracleKind,
    pub operation: &'a OperationBinding<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct ImplementationOracleKind;
constant_wire_string!(ImplementationOracleKind, "implementation");
#[derive(Debug, serde::Serialize)]
pub struct ExpectedArtifactsOracle<'a> {
    pub kind: ExpectedArtifactsOracleKind,
    pub manifest: &'a ArtifactRef<'a>,
    pub artifacts: &'a [&'a ArtifactRef<'a>],
}
#[derive(Clone, Copy, Debug)]
pub struct ExpectedArtifactsOracleKind;
constant_wire_string!(ExpectedArtifactsOracleKind, "expected_artifacts");
#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum Oracle<'a> {
    V0(&'a ImplementationOracle<'a>),
    V1(&'a ExpectedArtifactsOracle<'a>),
}
#[derive(Debug, serde::Serialize)]
pub struct ExpectedRelation<'a> {
    pub id: &'a Binding<'a>,
    pub specification: &'a ByteBinding<'a>,
    pub policy: &'a BoundDocument<'a>,
    pub oracle: &'a Oracle<'a>,
    pub selection_manifest: &'a ArtifactRef<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct EvaluationPolicy<'a> {
    pub dimensions: &'a [&'a Dimension],
    pub equivalence: &'a EquivalencePolicy<'a>,
    pub inverse_mode: &'a InverseMode,
    pub inverse: Option<&'a OperationBinding<'a>>,
    pub comparator: Option<&'a OperationBinding<'a>>,
    pub extractor: &'a OperationBinding<'a>,
    pub expected_relation: Option<&'a ExpectedRelation<'a>>,
    pub isolation: EvaluationPolicyIsolation,
    pub payload_disclosure_required: &'a Bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluationPolicyIsolation {
    TrustedInProcess,
    ConfinedProcess,
}
#[derive(Debug, serde::Serialize)]
pub struct Invocation<'a> {
    pub format: InvocationFormat,
    pub request_id: &'a Id<'a>,
    pub contract_major: InvocationContractMajor,
    pub contract_minor: InvocationContractMinor,
    pub operation: &'a OperationBinding<'a>,
    pub inputs: &'a [&'a ArtifactRef<'a>],
    pub resources: &'a ResourceSet<'a>,
    pub expected_outputs: &'a [&'a ExpectedOutput<'a>],
    pub evaluation: &'a EvaluationPolicy<'a>,
    pub limits: &'a Limits,
}
#[derive(Clone, Copy, Debug)]
pub struct InvocationFormat;
#[derive(Clone, Copy, Debug)]
pub struct InvocationContractMajor {
    contract: crate::CommonContract,
}
#[expect(
    non_upper_case_globals,
    reason = "The version 1 value retains the public unit marker's name."
)]
pub const InvocationContractMajor: InvocationContractMajor =
    InvocationContractMajor::new(crate::CommonContract::V1);
impl InvocationContractMajor {
    #[must_use]
    pub const fn new(contract: crate::CommonContract) -> Self {
        Self { contract }
    }
    #[must_use]
    pub const fn contract(self) -> crate::CommonContract {
        self.contract
    }
}
#[derive(Clone, Copy, Debug)]
pub struct InvocationContractMinor;
constant_wire_string!(InvocationFormat, "regen.invocation/1");
impl serde::Serialize for InvocationContractMajor {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(self.contract.major())
    }
}
impl serde::Serialize for InvocationContractMinor {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(0)
    }
}

#[test]
fn common_contract_majors_are_serialized_on_the_wire() -> Result<(), Box<dyn std::error::Error>> {
    use crate::CommonContract;

    for (major, descriptor, invocation) in [
        (1, AdapterDescriptorContractMajor, InvocationContractMajor),
        (
            2,
            AdapterDescriptorContractMajor::new(CommonContract::V2),
            InvocationContractMajor::new(CommonContract::V2),
        ),
    ] {
        let expected = CommonContract::from_major(major)?;
        assert_eq!(descriptor.contract(), expected);
        assert_eq!(invocation.contract(), expected);
        assert_eq!(serde_json::to_value(descriptor)?.as_u64(), Some(major));
        assert_eq!(serde_json::to_value(invocation)?.as_u64(), Some(major));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    Unknown,
    Unsupported,
    NotRun,
    NotApplicable,
}
#[derive(Debug, serde::Serialize)]
pub struct DimensionResult<'a> {
    pub dimension: &'a Dimension,
    pub verdict: &'a Verdict,
    pub reason: &'a Text<'a>,
    pub evidence: &'a [&'a ArtifactRef<'a>],
    pub comparison_artifacts: &'a [&'a ArtifactRef<'a>],
    pub expected_relation: Option<&'a ExpectedRelation<'a>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispositionRecordDisposition {
    Mapped,
    Consumed,
    Passthrough,
    Excluded,
    Failed,
    Unknown,
}
#[derive(Debug, serde::Serialize)]
pub struct DispositionRecord<'a> {
    pub unit: &'a UnitRef<'a>,
    pub disposition: DispositionRecordDisposition,
    pub outputs: &'a [&'a UnitRef<'a>],
    pub policy: Option<&'a Binding<'a>>,
    pub reason: &'a Text<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct Measurement<'a> {
    pub artifact: &'a ArtifactRef<'a>,
    pub universe: &'a Universe,
    pub universe_version: &'a Version<'a>,
    pub total: u64,
    pub mapped: u64,
    pub consumed: u64,
    pub passthrough: u64,
    pub excluded: u64,
    pub failed: u64,
    pub unknown: u64,
    pub preserved: u64,
    pub verdict: &'a Verdict,
    pub empty_inventory: Option<&'a ArtifactRef<'a>>,
    pub dispositions: &'a ArtifactRef<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct KnownLocation<'a> {
    pub kind: KnownLocationKind,
    pub selector: &'a Selector<'a>,
    pub unit: Option<&'a UnitRef<'a>>,
}
#[derive(Clone, Copy, Debug)]
pub struct KnownLocationKind;
constant_wire_string!(KnownLocationKind, "known");
#[derive(Debug, serde::Serialize)]
pub struct UnknownLocation<'a> {
    pub kind: UnknownLocationKind,
    pub artifact_id: &'a Id<'a>,
    pub reason: &'a Text<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct UnknownLocationKind;
constant_wire_string!(UnknownLocationKind, "unknown");
#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum Location<'a> {
    V0(&'a KnownLocation<'a>),
    V1(&'a UnknownLocation<'a>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvenanceEdgeRelation {
    Copy,
    Derived,
    Merge,
    Generated,
    Normalization,
    Discard,
}
#[derive(Debug, serde::Serialize)]
pub struct ProvenanceEdge<'a> {
    pub output: &'a Location<'a>,
    pub sources: &'a [&'a Location<'a>],
    pub relation: ProvenanceEdgeRelation,
    pub operation: &'a OperationBinding<'a>,
    pub reason: &'a Text<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct ProvenanceMap<'a> {
    pub format: ProvenanceMapFormat,
    pub invocation_sha256: &'a Digest<'a>,
    pub edges: &'a [&'a ProvenanceEdge<'a>],
}
#[derive(Clone, Copy, Debug)]
pub struct ProvenanceMapFormat;
constant_wire_string!(ProvenanceMapFormat, "regen.provenance/1");
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationRequested {
    TrustedInProcess,
    ConfinedProcess,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationActual {
    InputIsolationNotEnforced,
    EnforcedDeniedOriginal,
    KnownSourceLeakage,
    Unknown,
}
#[derive(Debug, serde::Serialize)]
pub struct Isolation<'a> {
    pub requested: IsolationRequested,
    pub actual: IsolationActual,
    pub controls: &'a [&'a Binding<'a>],
    pub ambient_capabilities: &'a [&'a Id<'a>],
    pub limitations: &'a [&'a Text<'a>],
}
#[derive(Debug, serde::Serialize)]
pub struct Platform<'a> {
    pub os: &'a Id<'a>,
    pub architecture: &'a Id<'a>,
    pub target: &'a Id<'a>,
    pub toolchain: &'a Binding<'a>,
    pub runtime_closure: &'a ByteBinding<'a>,
    pub environment_sha256: &'a Digest<'a>,
    pub isolation: &'a Isolation<'a>,
}
#[derive(Debug, serde::Serialize)]
pub struct PerInputScope<'a> {
    pub kind: PerInputScopeKind,
    pub manifest: &'a ArtifactRef<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct PerInputScopeKind;
constant_wire_string!(PerInputScopeKind, "per_input");
#[derive(Debug, serde::Serialize)]
pub struct CorpusScope<'a> {
    pub kind: CorpusScopeKind,
    pub manifest: &'a ArtifactRef<'a>,
    pub generator: Option<&'a Binding<'a>>,
    pub seed: Option<&'a ArtifactRef<'a>>,
    pub reports: &'a [&'a ArtifactRef<'a>],
    pub aggregation: &'a Binding<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct CorpusScopeKind;
constant_wire_string!(CorpusScopeKind, "corpus");
#[derive(Debug, serde::Serialize)]
pub struct FormalScope<'a> {
    pub kind: FormalScopeKind,
    pub property: &'a BoundDocument<'a>,
    pub domain: &'a BoundDocument<'a>,
    pub assumptions: &'a [&'a Text<'a>],
    pub proof: &'a ArtifactRef<'a>,
    pub tool: &'a Implementation<'a>,
    pub result: &'a ArtifactRef<'a>,
    pub implementation_correspondence: &'a ArtifactRef<'a>,
}
#[derive(Clone, Copy, Debug)]
pub struct FormalScopeKind;
constant_wire_string!(FormalScopeKind, "formal");
#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum EvidenceScope<'a> {
    V0(&'a PerInputScope<'a>),
    V1(&'a CorpusScope<'a>),
    V2(&'a FormalScope<'a>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostObservationsTermination {
    NotNeeded,
    Cooperative,
    ProcessTerminated,
    GroupTerminated,
    ContainmentUnknown,
}
#[derive(Debug, serde::Serialize)]
pub struct HostObservations<'a> {
    pub inputs: &'a [&'a ArtifactRef<'a>],
    pub outputs: &'a OutputInventory<'a>,
    pub provider_exit: Option<u64>,
    pub stdout_closed: &'a Bool,
    pub byte_comparisons: &'a [&'a DimensionResult<'a>],
    pub platform: &'a Platform<'a>,
    pub limits: &'a Limits,
    pub cancel_requested: &'a Bool,
    pub termination: HostObservationsTermination,
}
#[derive(Debug, serde::Serialize)]
pub struct ProviderAssertions<'a> {
    pub measurements: &'a [&'a Measurement<'a>],
    pub dimensions: &'a [&'a DimensionResult<'a>],
    pub provenance: &'a ArtifactRef<'a>,
    pub diagnostics: &'a [&'a Diagnostic<'a>],
    pub assumptions: &'a [&'a Text<'a>],
    pub losses: &'a [&'a Id<'a>],
}
#[derive(Debug, serde::Serialize)]
pub struct AssuranceReport<'a> {
    pub format: AssuranceReportFormat,
    pub invocation: &'a ArtifactRef<'a>,
    pub scope: &'a EvidenceScope<'a>,
    pub forward: &'a OperationBinding<'a>,
    pub inverse: Option<&'a OperationBinding<'a>>,
    pub comparator: Option<&'a OperationBinding<'a>>,
    pub extractor: &'a OperationBinding<'a>,
    pub expected_relation: Option<&'a ExpectedRelation<'a>>,
    pub source_inventory: &'a [&'a ArtifactRef<'a>],
    pub resources: &'a ResourceSet<'a>,
    pub output_inventory: &'a OutputInventory<'a>,
    pub reconstruction: &'a [&'a ArtifactRef<'a>],
    pub config_schemas: &'a [&'a Binding<'a>],
    pub disposition: &'a Disposition,
    pub host: &'a HostObservations<'a>,
    pub provider: &'a ProviderAssertions<'a>,
    pub independent_selection: &'a Bool,
    pub separately_maintained_comparator: &'a Bool,
    pub independent_execution: &'a Bool,
    pub independent_review: Option<&'a ArtifactRef<'a>>,
}
#[derive(Clone, Copy, Debug)]
pub struct AssuranceReportFormat;
constant_wire_string!(AssuranceReportFormat, "regen.assurance/1");

mod db;
pub use db::*;
