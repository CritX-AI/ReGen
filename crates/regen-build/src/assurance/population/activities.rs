// SPDX-License-Identifier: Apache-2.0
//! Host-only activity composition; this does not alter any frozen wire schema.
use super::native::{admit_assertions, assess, combine};
use super::*;
use std::rc::Rc;

pub const CASE_ACTIVITIES_SCHEMA_ID: &str = "urn:regen:host:case-activities:2";
pub const CASE_ACTIVITIES_SCHEMA_BYTES: &[u8] = include_bytes!("case-activities.schema.json");
pub const NATIVE_ACTIVITY_OBSERVATION_SCHEMA_ID: &str =
    "urn:regen:host:native-activity-observation:1";
pub fn case_activities_profile() -> Result<BindingStorage> {
    BindingStorage::new(
        CASE_ACTIVITIES_SCHEMA_ID,
        "2.0.0",
        regen_core::sha256(CASE_ACTIVITIES_SCHEMA_BYTES),
    )
}
fn native_evidence(
    id: &str,
    bytes: Vec<u8>,
    store: &crate::PayloadStore,
) -> Result<AcceptedArtifact> {
    let profile = BindingStorage::new(
        NATIVE_ACTIVITY_OBSERVATION_SCHEMA_ID,
        "1.0.0",
        regen_core::sha256(CASE_ACTIVITIES_SCHEMA_BYTES),
    )?;
    let metadata = ArtifactStorage::capture(
        id,
        "native-activity-facts",
        "application/json",
        profile,
        &bytes,
    )?;
    Ok(AcceptedArtifact {
        metadata,
        payload: crate::payload::Payload::evidence(bytes, store)?,
        kind: "report".into(),
    })
}

/// Exact review byte admission, not authentication or reviewer independence.
#[derive(Debug)]
pub struct ActivityAdmission<'a> {
    pub case_manifest: &'a ArtifactRef<'a>,
    pub case_sha256: &'a str,
    pub specification: &'a ArtifactRef<'a>,
    pub review: &'a ArtifactRef<'a>,
}
pub struct CaseActivities<'a> {
    pub case_id: &'a str,
    pub specification: &'a ArtifactRef<'a>,
    pub reader: &'a dyn ArtifactReader,
    pub admission: Option<&'a ActivityAdmission<'a>>,
    pub experiments: &'a [CaseExperiment<'a>],
    pub native: &'a [NativeActivitySelection<'a>],
}
impl std::fmt::Debug for CaseActivities<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaseActivities")
            .field("case_id", &self.case_id)
            .field("experiments", &self.experiments.len())
            .field("native", &self.native.len())
            .finish_non_exhaustive()
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Specification {
    format: String,
    case_manifest: ArtifactStorage,
    case_sha256: String,
    activities: Vec<Activity>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Execution {
    Assurance {
        experiment_manifest: ArtifactStorage,
    },
    Native {
        request: ArtifactStorage,
    },
}
impl Execution {
    fn request(&self) -> &ArtifactStorage {
        match self {
            Self::Assurance {
                experiment_manifest,
            } => experiment_manifest,
            Self::Native { request } => request,
        }
    }
    fn assurance(&self) -> bool {
        matches!(self, Self::Assurance { .. })
    }
}
#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SubjectApplicability {
    Applicable,
    NotApplicable,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Activity {
    id: String,
    execution: Execution,
    request_id: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    observer: Option<ArtifactStorage>,
    subjects: Vec<ArtifactStorage>,
    inputs: Vec<ArtifactStorage>,
    oracles: Vec<ArtifactStorage>,
    subject_applicability: SubjectApplicability,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    expected_disposition: Option<Disposition>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    expected_phase: Option<DiagnosticPhase>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    expected_validation_stage: Option<ValidationStage>,
    expected_dimensions: Vec<ExpectedDimension>,
    native_assertions: Vec<NativeAssertion>,
}
#[derive(Deserialize)]
enum ValidationStage {
    #[serde(rename = "original_format_validity")]
    Original,
    #[serde(rename = "forward_output_format_validity")]
    ForwardOutput,
    #[serde(rename = "reconstruction_format_validity")]
    Reconstruction,
}
impl ValidationStage {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Original => "original_format_validity",
            Self::ForwardOutput => "forward_output_format_validity",
            Self::Reconstruction => "reconstruction_format_validity",
        }
    }
}
#[derive(Serialize)]
pub struct ActivityObservation {
    pub id: String,
    pub request: ArtifactStorage,
    pub expectation_match: Verdict,
    pub actual_disposition: Option<Disposition>,
    pub actual_phase: Option<DiagnosticPhase>,
    pub validation_failure: Option<ValidationFailure>,
    pub properties: Vec<DimensionStorage>,
    pub evidence: Vec<ArtifactStorage>,
    pub reason: String,
}
impl std::fmt::Debug for ActivityObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActivityObservation")
            .field("id", &self.id)
            .field("expectation_match", &self.expectation_match)
            .field("actual_disposition", &self.actual_disposition)
            .finish_non_exhaustive()
    }
}
#[derive(Serialize)]
struct Failure<'a> {
    disposition: Disposition,
    phase: DiagnosticPhase,
    code: &'a str,
    message: &'a str,
}
struct Selected {
    experiment: Option<usize>,
    observer: Option<usize>,
    declared: Frozen,
    experiment_inputs: Option<Rc<Frozen>>,
    manifest: Option<Rc<Vec<u8>>>,
}
pub(super) struct Admitted {
    frozen: Frozen,
    specification: Specification,
    selected: Vec<Selected>,
    pub(super) metadata_charge: u64,
}
fn invalid(message: &'static str) -> Error {
    Error::invalid("activity_specification", message)
}
fn capture(
    bindings: &[&ArtifactStorage],
    reader: &dyn ArtifactReader,
    limits: &Limits,
    cancel: &dyn Cancellation,
    store: &crate::PayloadStore,
) -> Result<Frozen> {
    regen_core::with_artifact_views(bindings, |views| {
        Frozen::capture(
            &views.iter().collect::<Vec<_>>(),
            reader,
            limits,
            cancel,
            store,
            budget::Budget::new(limits)?,
        )
    })
}
struct DeclaredReader<'a> {
    selected: &'a dyn ArtifactReader,
    experiment: Option<&'a dyn ArtifactReader>,
}
impl ArtifactReader for DeclaredReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        match self.selected.read_at(artifact, offset, buffer) {
            Err(ReadError::UnknownHandle) => self
                .experiment
                .ok_or(ReadError::UnknownHandle)?
                .read_at(artifact, offset, buffer),
            result => result,
        }
    }
}
struct CapturedReader<'a> {
    selected: &'a Selected,
    activity: &'a Activity,
}
impl ArtifactReader for CapturedReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let count = if self.activity.execution.request().matches(artifact)
            && let Some(bytes) = self.selected.manifest.as_ref()
        {
            let offset = usize::try_from(offset).map_err(|_| ReadError::OutOfBounds)?;
            let bytes = bytes.get(offset..).ok_or(ReadError::OutOfBounds)?;
            let count = bytes.len().min(buffer.len());
            buffer[..count].copy_from_slice(&bytes[..count]);
            count
        } else {
            match self
                .selected
                .declared
                .snapshot
                .read_at(artifact, offset, buffer)
            {
                Err(ReadError::UnknownHandle) => self
                    .selected
                    .experiment_inputs
                    .as_ref()
                    .ok_or(ReadError::UnknownHandle)?
                    .snapshot
                    .read_at(artifact, offset, buffer)?,
                result => result?,
            }
        };
        self.selected.declared.budget.read(count as u64)?;
        Ok(count)
    }
}
struct ObserverReader<'a> {
    captured: &'a CapturedReader<'a>,
    activity: &'a Activity,
}
impl ArtifactReader for ObserverReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        if self.activity.execution.request().matches(artifact)
            || self
                .activity
                .subjects
                .iter()
                .chain(&self.activity.inputs)
                .any(|a| a.matches(artifact))
        {
            self.captured.read_at(artifact, offset, buffer)
        } else {
            Err(ReadError::UnknownHandle)
        }
    }
}
fn admit_platform(
    experiment: &CaseExperiment<'_>,
    frozen: &Frozen,
    schemas: &control::Schemas,
    limits: &Limits,
) -> Result<()> {
    let platform = experiment.platform;
    if !regen_core::valid_digest(platform.environment_sha256)
        || !regen_core::valid_id(platform.os)
        || !regen_core::valid_id(platform.architecture)
        || !regen_core::valid_id(platform.target)
        || !regen_core::valid_digest(platform.runtime_closure.sha256.0)
    {
        return Err(Error::invalid(
            "experiment_identity",
            "invalid selected platform identity",
        ));
    }
    crate::validate_binding(platform.toolchain)?;
    let forward = experiment
        .plan
        .nodes
        .iter()
        .find(|n| n.id.0 == "forward")
        .ok_or_else(|| invalid("assurance forward stage missing"))?;
    let mut resources = forward
        .resources
        .resources
        .iter()
        .filter(|r| r.artifact.role.0 == "platform");
    let resource = resources
        .next()
        .ok_or_else(|| invalid("prebound platform resource missing"))?
        .artifact;
    if resources.next().is_some() {
        return Err(Error::invalid(
            "platform_binding",
            "duplicate platform resource",
        ));
    }
    let bytes = crate::read(frozen, resource, limits.control_bytes)?;
    schemas.check("Platform", &schema_value(&bytes, limits)?)?;
    let captured: PlatformStorage = decode(&bytes, limits, limits.control_bytes)?;
    if !captured.with_view(|bound| {
        Ok::<_, Error>(
            bound.os == platform.os
                && bound.architecture == platform.architecture
                && bound.target == platform.target
                && bound.environment_sha256 == platform.environment_sha256
                && exact_json(bound.toolchain, platform.toolchain, limits)?
                && exact_json(bound.runtime_closure, platform.runtime_closure, limits)?,
        )
    })? {
        return Err(Error::invalid(
            "platform_binding",
            "platform API arguments differ from captured resource",
        ));
    }
    Ok(())
}
fn admit_controls(experiment: &CaseExperiment<'_>, frozen: &Frozen, limits: &Limits) -> Result<()> {
    let schemas = control::Schemas::new()?;
    let mut stages = BTreeMap::new();
    for node in experiment.plan.nodes {
        if stages
            .insert(
                node.id.0,
                admit_stage(node, frozen, experiment.registry, &schemas, limits)?,
            )
            .is_some()
        {
            return Err(invalid("duplicate assurance stage"));
        }
    }
    let forward = stages
        .get("forward")
        .ok_or_else(|| invalid("assurance forward stage missing"))?;
    let binding = crate::bound_policy_resource(forward.node)?;
    let bytes = crate::read(frozen, binding, limits.control_bytes)?;
    let bound = crate::binding::PolicyStorage::from_json(&bytes, limits.control_bytes)?;
    experiment.registry.with_policy("forward", |selected| {
        if bound.with_view(|policy| crate::policy_json(policy, limits.control_bytes))?
            != crate::policy_json(selected, limits.control_bytes)?
        {
            return Err(invalid(
                "selected assurance policy differs from captured bytes",
            ));
        }
        bound.with_view(|policy| {
            for stage in stages.values() {
                if stage.node.id.0 == "comparator" || stage.node.id.0 == "mapping-comparator" {
                    check_compare_config(stage, frozen, policy, None, limits)?;
                }
            }
            if let Some(relation) = policy.expected_relation {
                if !frozen
                    .metadata(relation.selection_manifest.id.0)?
                    .matches(relation.selection_manifest)
                    || !frozen
                        .metadata(relation.policy.artifact.id.0)?
                        .matches(relation.policy.artifact)
                {
                    return Err(invalid(
                        "assurance relation selection/policy binding differs",
                    ));
                }
                if !frozen.snapshot.entries.values().any(|(a, _)| {
                    a.digest() == relation.specification.sha256.0
                        && a.len() == relation.specification.bytes
                }) {
                    return Err(invalid("assurance relation specification missing"));
                }
                match relation.oracle {
                    Oracle::V0(oracle) => {
                        let stage = stages
                            .get("oracle")
                            .ok_or_else(|| invalid("selected implementation oracle missing"))?;
                        if !exact_json(stage.node.operation, oracle.operation, limits)? {
                            return Err(invalid("implementation oracle rebound"));
                        }
                    }
                    Oracle::V1(oracle) => {
                        if !frozen
                            .metadata(oracle.manifest.id.0)?
                            .matches(oracle.manifest)
                        {
                            return Err(invalid("oracle manifest rebound"));
                        }
                        let bytes = crate::read(frozen, oracle.manifest, limits.control_bytes)?;
                        let inventory: Vec<ArtifactStorage> =
                            decode(&bytes, limits, limits.control_bytes)?;
                        if inventory.is_empty()
                            || inventory.len() != oracle.artifacts.len()
                            || !inventory
                                .iter()
                                .zip(oracle.artifacts)
                                .all(|(a, b)| a.matches(b))
                        {
                            return Err(invalid("oracle inventory rebound"));
                        }
                        for a in oracle.artifacts {
                            if !frozen.metadata(a.id.0)?.matches(a) {
                                return Err(invalid("oracle payload binding differs"));
                            }
                        }
                    }
                }
            }
            Ok(())
        })
    })
}
/// Complete source-bound admission, before provider, observer, or destination effects.
pub(super) fn admit(
    case: &Case,
    manifest: &ArtifactRef<'_>,
    selection: &CaseActivities<'_>,
    limits: &Limits,
    store: &crate::PayloadStore,
    cancel: &dyn Cancellation,
) -> Result<Admitted> {
    if let Some(admission) = selection.admission
        && (!crate::artifact_equal(admission.case_manifest, manifest)
            || admission.case_sha256 != case.exact_sha256
            || !crate::artifact_equal(admission.specification, selection.specification))
    {
        return Err(invalid(
            "activity admission rebinds manifest/case/specification",
        ));
    }
    let bindings = [
        selection.specification,
        selection
            .admission
            .map_or(selection.specification, |a| a.review),
    ];
    let bindings = &bindings[..1 + usize::from(selection.admission.is_some())];
    for &a in bindings {
        regen_core::validate_artifact(a)?;
        if a.bytes > limits.control_bytes {
            return Err(Error::limit("activity specification/review control bytes"));
        }
    }
    if CASE_ACTIVITIES_SCHEMA_BYTES.len() as u64
        > limits
            .control_bytes
            .min(limits.input_resource_bytes)
            .min(limits.memory_bytes / 8)
    {
        return Err(Error::limit("activity schema source bytes"));
    }
    let profile = case_activities_profile()?;
    if selection.specification.profile.id.0 != profile.id()
        || selection.specification.profile.version.0 != profile.version()
        || selection.specification.profile.sha256.0 != profile.digest()
    {
        return Err(invalid(
            "activity specification schema source binding differs",
        ));
    }
    let frozen = Frozen::capture(
        bindings,
        selection.reader,
        limits,
        cancel,
        store,
        budget::Budget::new(limits)?,
    )?;
    let bytes = crate::read(&frozen, selection.specification, limits.control_bytes)?;
    // Host-only integers use i64/u64. Bound the original tokens without either
    // frozen safe-53 admission or mathematical-integer Value normalization.
    control::preflight_json(&bytes, limits)?;
    let specification: Specification = serde_json::from_slice(&bytes)
        .map_err(|error| Error::invalid("activity_specification", error.to_string()))?;
    drop(bytes);
    if specification.format != "regen.case-activities/2"
        || !specification.case_manifest.matches(manifest)
        || specification.case_sha256 != case.exact_sha256
        || specification.activities.is_empty()
        || specification.activities.len() as u64 > limits.units
    {
        return Err(invalid(
            "specification omits/rebinds exact case or nonempty population",
        ));
    }
    if selection.experiments.len() as u64 > limits.units
        || selection.native.len() as u64 > limits.units
    {
        return Err(Error::limit("activity selections"));
    }
    let mut experiments = BTreeMap::new();
    let mut observers = BTreeMap::new();
    for (i, e) in selection.experiments.iter().enumerate() {
        if experiments.insert(e.case_id, i).is_some() {
            return Err(invalid("duplicate activity experiment"));
        }
    }
    for (i, e) in selection.native.iter().enumerate() {
        if observers.insert(e.activity_id, i).is_some() {
            return Err(invalid("duplicate native selection"));
        }
    }
    let mut ids = BTreeSet::new();
    let mut selected = Vec::with_capacity(specification.activities.len());
    let mut metadata_charge = 0u64;
    // Exact equal plan bytes share captured payload ownership, not occurrences.
    let mut captured = BTreeMap::<String, (Rc<Frozen>, Rc<Vec<u8>>)>::new();
    let mut admitted_controls = BTreeSet::new();
    let schemas = control::Schemas::new()?;
    for activity in &specification.activities {
        crate::check_cancel(cancel)?;
        if !regen_core::valid_id(&activity.id)
            || !regen_core::valid_id(&activity.request_id)
            || !ids.insert(activity.id.as_str())
            || activity
                .expected_dimensions
                .iter()
                .map(|d| d.dimension)
                .collect::<BTreeSet<_>>()
                .len()
                != activity.expected_dimensions.len()
        {
            return Err(invalid("invalid/duplicate activity identity or dimensions"));
        }
        let assurance = activity.execution.assurance();
        if activity.expected_disposition == Some(Disposition::Completed)
            && (activity.expected_phase.is_some() || activity.expected_validation_stage.is_some())
            || activity
                .expected_disposition
                .is_some_and(|d| d != Disposition::Completed)
                && activity.expected_phase.is_none()
            || activity.expected_validation_stage.is_some()
                && (!assurance || activity.expected_phase.is_none())
            || activity.expected_disposition.is_none()
                && (assurance
                    || activity.subject_applicability != SubjectApplicability::NotApplicable
                    || activity.expected_phase.is_some())
            || activity.expected_disposition.is_some()
                && activity.subject_applicability != SubjectApplicability::Applicable
            || !assurance
                && (!activity.expected_dimensions.is_empty()
                    || activity.native_assertions.is_empty()
                    || activity.observer.is_none())
            || !activity.native_assertions.is_empty() && activity.observer.is_none()
            || activity.subjects.is_empty()
        {
            return Err(invalid(
                "incoherent disposition/applicability/observer/assertions",
            ));
        }
        for list in [&activity.subjects, &activity.inputs, &activity.oracles] {
            if list.len() as u64 > limits.artifacts {
                return Err(Error::limit("activity input bindings"));
            }
            for a in list {
                a.validate()?;
            }
        }
        admit_assertions(&activity.native_assertions, &activity.oracles, limits)?;
        let request = activity.execution.request();
        request.validate()?;
        if request.len() > limits.control_bytes {
            return Err(Error::limit("activity request control bytes"));
        }
        let experiment = experiments.remove(activity.id.as_str());
        let observer = observers.remove(activity.id.as_str());
        if experiment.is_some() && !assurance {
            return Err(invalid("native activity supplied an assurance experiment"));
        }
        if let Some(i) = observer {
            let expected = activity
                .observer
                .as_ref()
                .ok_or_else(|| invalid("undeclared native observer"))?;
            if !expected.matches(selection.native[i].observer) {
                return Err(invalid("selected native observer binding differs"));
            }
        }
        let mut fresh_charge = 0u64;
        let (experiment_inputs, manifest) = if let Some(i) = experiment {
            let e = &selection.experiments[i];
            if e.request_id != activity.request_id {
                return Err(invalid("assurance request ID differs"));
            }
            if e.manifest_bytes.len() as u64 > limits.control_bytes {
                return Err(Error::limit("activity experiment manifest"));
            }
            request.verify(e.manifest_bytes)?;
            let value = schema_value(e.manifest_bytes, limits)?;
            schemas.check("BuildPlan", &value)?;
            if value != schema_value(&crate::bounded_json(e.plan, limits.control_bytes)?, limits)? {
                return Err(invalid("typed plan differs from prebound manifest"));
            }
            if activity.inputs.len() != e.plan.inputs.len()
                || !activity
                    .inputs
                    .iter()
                    .zip(e.plan.inputs)
                    .all(|(a, b)| a.matches(b))
            {
                return Err(invalid("assurance input inventory differs"));
            }
            let (inputs, manifest) = if let Some((inputs, manifest)) =
                captured.get(request.digest())
            {
                (inputs.clone(), manifest.clone())
            } else {
                let count =
                    e.plan
                        .nodes
                        .iter()
                        .try_fold(e.plan.inputs.len() as u64, |n, node| {
                            n.checked_add(1 + node.resources.resources.len() as u64)
                                .ok_or_else(|| Error::limit("activity plan bindings"))
                        })?;
                if count > limits.artifacts.saturating_add(limits.resources) {
                    return Err(Error::limit("activity plan bindings"));
                }
                let mut artifacts = Vec::with_capacity(
                    usize::try_from(count).map_err(|_| Error::limit("activity plan bindings"))?,
                );
                artifacts.extend_from_slice(e.plan.inputs);
                for node in e.plan.nodes {
                    artifacts.push(node.operation.config.artifact);
                    for r in node.resources.resources {
                        artifacts.push(r.artifact);
                    }
                }
                let inputs = Rc::new(Frozen::capture(
                    &artifacts,
                    e.reader,
                    limits,
                    cancel,
                    store,
                    budget::Budget::new(limits)?,
                )?);
                let manifest = Rc::new(e.manifest_bytes.to_vec());
                fresh_charge = (inputs.snapshot.entries.len() as u64)
                    .checked_mul(4096)
                    .and_then(|n| n.checked_add(manifest.len() as u64))
                    .ok_or_else(|| Error::limit("captured activity metadata"))?;
                captured.insert(
                    request.digest().to_owned(),
                    (inputs.clone(), manifest.clone()),
                );
                (inputs, manifest)
            };
            if admitted_controls.insert((
                request.digest().to_owned(),
                e.registry as *const ProviderRegistry<'_> as usize,
            )) {
                admit_controls(e, inputs.as_ref(), limits)?;
            }
            // Selection-specific platform facts are never covered by the plan/registry cache.
            admit_platform(e, inputs.as_ref(), &schemas, limits)?;
            (Some(inputs), Some(manifest))
        } else {
            (None, None)
        };
        let mut declared: Vec<_> = activity
            .subjects
            .iter()
            .chain(&activity.inputs)
            .chain(&activity.oracles)
            .collect();
        if let Some(a) = &activity.observer {
            a.validate()?;
            declared.push(a);
        }
        if !assurance || experiment.is_none() {
            declared.push(request);
        }
        if let Some(plan) = &experiment_inputs {
            for binding in &declared {
                if let Some((actual, _)) = plan.snapshot.entries.get(binding.id())
                    && !binding.with_view(|binding| actual.matches(binding))
                {
                    return Err(invalid(
                        "declared subject/input/oracle rebinds a plan artifact",
                    ));
                }
            }
        }
        // A plan-bound artifact already has immutable captured custody. Reuse that
        // owner; its full metadata still participates in each activity's reader
        // and evidence occurrence, without retaining another source-sized copy.
        declared.retain(|binding| {
            !experiment_inputs.as_ref().is_some_and(|plan| {
                plan.snapshot
                    .entries
                    .get(binding.id())
                    .is_some_and(|(actual, _)| binding.with_view(|binding| actual.matches(binding)))
            })
        });
        let source = DeclaredReader {
            selected: selection.reader,
            experiment: experiment.map(|i| selection.experiments[i].reader),
        };
        let declared = capture(&declared, &source, limits, cancel, store)?;
        let entries = declared.snapshot.entries.len();
        metadata_charge = metadata_charge
            .checked_add((entries as u64).saturating_mul(4096))
            .and_then(|n| n.checked_add(fresh_charge))
            .filter(|n| *n <= limits.memory_bytes / 8)
            .ok_or_else(|| Error::limit("retained activity input metadata"))?;
        selected.push(Selected {
            experiment,
            observer,
            declared,
            experiment_inputs,
            manifest,
        });
    }
    if !experiments.is_empty() || !observers.is_empty() {
        return Err(invalid(
            "supplied activity absent from exact selected population",
        ));
    }
    Ok(Admitted {
        frozen,
        specification,
        selected,
        metadata_charge,
    })
}
fn transfer(
    case: &str,
    frozen: Frozen,
    row: Option<&mut ActivityObservation>,
    evidence: &mut dyn FnMut(&str, AcceptedArtifact) -> Result<()>,
) -> Result<()> {
    let mut row = row;
    for (_, (metadata, payload)) in frozen.snapshot.entries {
        if let Some(row) = row.as_deref_mut() {
            row.evidence.push(metadata.clone());
        }
        evidence(
            case,
            AcceptedArtifact {
                metadata,
                payload,
                kind: "report".into(),
            },
        )?;
    }
    Ok(())
}
fn transfer_shared(
    case: &str,
    frozen: Rc<Frozen>,
    row: &mut ActivityObservation,
    limits: &Limits,
    store: &crate::PayloadStore,
    cancel: &dyn Cancellation,
    evidence: &mut dyn FnMut(&str, AcceptedArtifact) -> Result<()>,
) -> Result<()> {
    match Rc::try_unwrap(frozen) {
        Ok(frozen) => transfer(case, frozen, Some(row), evidence),
        Err(frozen) => {
            for (metadata, _) in frozen.snapshot.entries.values() {
                let payload = metadata.with_view(|binding| {
                    store.capture(&frozen.snapshot, binding, limits, cancel)
                })?;
                row.evidence.push(metadata.clone());
                evidence(
                    case,
                    AcceptedArtifact {
                        metadata: metadata.clone(),
                        payload,
                        kind: "report".into(),
                    },
                )?;
            }
            Ok(())
        }
    }
}
#[derive(Serialize)]
struct NativeRecord<'a> {
    format: &'static str,
    case_sha256: &'a str,
    specification: &'a ArtifactRef<'a>,
    activity_id: &'a str,
    request: &'a ArtifactStorage,
    request_id: &'a str,
    observer: &'a ArtifactStorage,
    subjects: &'a [ArtifactStorage],
    runtime: &'a ArtifactStorage,
    disposition: Option<Disposition>,
    phase: Option<DiagnosticPhase>,
    facts: &'a [NativeFact],
    evidence: &'a [NativeEvidence],
}
enum NativeStatus {
    Observed(Verdict),
    Failed(Error),
}
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: one native observation; the arguments are its independent inputs"
)]
fn observe_native(
    case: &Case,
    selection: &CaseActivities<'_>,
    activity: &Activity,
    selected: &Selected,
    assurance: Option<&AssuranceAttempt>,
    limits: &Limits,
    store: &crate::PayloadStore,
    cancel: &dyn Cancellation,
    row: &mut ActivityObservation,
    evidence: &mut dyn FnMut(&str, AcceptedArtifact) -> Result<()>,
) -> Result<NativeStatus> {
    if activity.native_assertions.is_empty() {
        return Ok(NativeStatus::Observed(Verdict::Pass));
    }
    let Some(index) = selected.observer else {
        return Ok(NativeStatus::Observed(Verdict::Unknown));
    };
    let observer = &selection.native[index];
    let captured = CapturedReader { selected, activity };
    let reader = ObserverReader {
        captured: &captured,
        activity,
    };
    let request = NativeRequest {
        request: activity.execution.request(),
        request_id: &activity.request_id,
        subjects: &activity.subjects,
        inputs: &activity.inputs,
        reader: &reader,
    };
    // Every non-destination native failure is deferred while assurance custody drains.
    let attempt = match observer.observe.observe(
        NativeRequest {
            request: request.request,
            request_id: request.request_id,
            subjects: request.subjects,
            inputs: request.inputs,
            reader: request.reader,
        },
        assurance,
        cancel,
    ) {
        Ok(attempt) => attempt,
        Err(error) => return Ok(NativeStatus::Failed(error)),
    };
    let prepared = (|| -> Result<(Verdict, AcceptedArtifact)> {
        if let Some(assurance) = assurance {
            let (disposition, phase) = match &assurance.result {
                Ok(_) => (Some(Disposition::Completed), None),
                Err(e) => (Some(e.disposition), Some(e.phase)),
            };
            if attempt.disposition != disposition || attempt.phase != phase {
                return Err(invalid(
                    "native facts rebind same-attempt assurance disposition",
                ));
            }
        }
        if attempt.disposition.is_none()
            && (activity.subject_applicability != SubjectApplicability::NotApplicable
                || attempt.phase.is_some())
            || attempt.disposition == Some(Disposition::Completed) && attempt.phase.is_some()
            || attempt
                .disposition
                .is_some_and(|d| d != Disposition::Completed)
                && attempt.phase.is_none()
        {
            return Err(invalid(
                "native attempt lacks coherent applicable subject outcome",
            ));
        }
        let verdict = assess(
            &attempt,
            &request,
            observer.observer,
            &activity.native_assertions,
            limits,
            &captured,
            cancel,
        )?;
        if assurance.is_none() {
            row.actual_disposition = attempt.disposition;
            row.actual_phase = attempt.phase;
        }
        let record = NativeRecord {
            format: "regen.native-activity-observation/1",
            case_sha256: &case.exact_sha256,
            specification: selection.specification,
            activity_id: &activity.id,
            request: &attempt.request,
            request_id: &attempt.request_id,
            observer: &attempt.observer,
            subjects: &attempt.subjects,
            runtime: &attempt.runtime,
            disposition: attempt.disposition,
            phase: attempt.phase,
            facts: &attempt.facts,
            evidence: &attempt.evidence,
        };
        let native = native_evidence(
            &format!("activity-{}-native", activity.id),
            crate::bounded_json(&record, limits.control_bytes.min(limits.memory_bytes / 64))?,
            store,
        )?;
        Ok((verdict, native))
    })();
    let (verdict, native) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => return Ok(NativeStatus::Failed(error)),
    };
    for e in attempt.evidence {
        row.evidence.push(e.artifact.metadata.clone());
        evidence(&case.id, e.artifact)?;
    }
    row.evidence.push(native.metadata.clone());
    evidence(&case.id, native)?;
    Ok(NativeStatus::Observed(verdict))
}
pub(super) fn execute(
    case: &Case,
    selection: &CaseActivities<'_>,
    admitted: Admitted,
    limits: &Limits,
    store: &crate::PayloadStore,
    cancel: &dyn Cancellation,
    evidence: &mut dyn FnMut(&str, AcceptedArtifact) -> Result<()>,
) -> Result<CaseObservation> {
    let Admitted {
        frozen,
        specification,
        selected,
        ..
    } = admitted;
    if specification.case_sha256 != case.exact_sha256 {
        return Err(invalid("admitted case changed before execution"));
    }
    transfer(&case.id, frozen, None, evidence)?;
    evidence(
        &case.id,
        super::super::evidence(
            "case-activities-schema",
            "host-activity-schema",
            CASE_ACTIVITIES_SCHEMA_BYTES.to_vec(),
            store,
        )?,
    )?;
    let maximum = limits
        .report_bytes
        .min(limits.memory_bytes / 8)
        .min(limits.output_bytes)
        .min(limits.stream_bytes);
    let mut observations = store.begin(limits)?;
    observations.write(b"[", maximum)?;
    let mut first = true;
    let mut verdict = Verdict::Pass;
    for (activity, selected) in specification.activities.into_iter().zip(selected) {
        crate::check_cancel(cancel)?;
        let mut row = ActivityObservation {
            id: activity.id.clone(),
            request: activity.execution.request().clone(),
            expectation_match: Verdict::Unknown,
            actual_disposition: None,
            actual_phase: None,
            validation_failure: None,
            properties: Vec::new(),
            evidence: Vec::new(),
            reason: String::new(),
        };
        let mut native_failure = None;
        let ran = if let Some(index) = selected.experiment {
            let experiment = &selection.experiments[index];
            let manifest = selected
                .manifest
                .as_ref()
                .ok_or_else(|| invalid("captured experiment absent"))?;
            let plan = AcceptedArtifact {
                metadata: activity.execution.request().clone(),
                payload: crate::payload::Payload::evidence(manifest.as_ref().clone(), store)?,
                kind: "report".into(),
            };
            row.evidence.push(plan.metadata.clone());
            evidence(&case.id, plan)?;
            let inputs = selected
                .experiment_inputs
                .as_ref()
                .ok_or_else(|| invalid("captured experiment inputs absent"))?;
            let attempt = evaluate_observed(
                experiment.plan,
                manifest,
                &activity.request_id,
                &inputs.snapshot,
                experiment.registry,
                experiment.platform,
                cancel,
            );
            let native = match observe_native(
                case,
                selection,
                &activity,
                &selected,
                Some(&attempt),
                limits,
                store,
                cancel,
                &mut row,
                evidence,
            )? {
                NativeStatus::Observed(verdict) => verdict,
                NativeStatus::Failed(error) => {
                    native_failure = Some(error);
                    Verdict::Unknown
                }
            };
            for artifact in attempt.rejection_evidence {
                row.evidence.push(artifact.metadata.clone());
                evidence(&case.id, artifact)?;
            }
            match attempt.result {
                Ok(evaluation) => {
                    row.actual_disposition = Some(Disposition::Completed);
                    row.properties = evaluation.dimensions;
                    let report = super::super::evidence(
                        &format!("activity-{}-report", row.id),
                        "assurance-report",
                        evaluation.report,
                        store,
                    )?;
                    for artifact in evaluation
                        .evidence
                        .into_iter()
                        .chain(std::iter::once(report))
                        .chain(evaluation.forward.outputs)
                    {
                        row.evidence.push(artifact.metadata.clone());
                        evidence(&case.id, artifact)?;
                    }
                    if let Some(reconstruction) = evaluation.reconstruction {
                        for artifact in reconstruction.outputs {
                            row.evidence.push(artifact.metadata.clone());
                            evidence(&case.id, artifact)?;
                        }
                    }
                    row.reason =
                        "actual assurance evaluation completed; no qualification inferred".into();
                }
                Err(error) => {
                    row.actual_disposition = Some(error.disposition);
                    row.actual_phase = Some(error.phase);
                    if [
                        "original_format_validity",
                        "forward_output_format_validity",
                        "reconstruction_format_validity",
                    ]
                    .contains(&error.code)
                    {
                        row.validation_failure = Some(decode(
                            error.message.as_bytes(),
                            limits,
                            limits.control_bytes,
                        )?);
                    }
                    if error.code == "original_format_validity"
                        && error.phase == DiagnosticPhase::Input
                        && error.disposition == Disposition::InvalidInput
                    {
                        row.properties.push(DimensionStorage::new(Dimension::FormatValidity,Verdict::Fail,"host-selected strict original validation rejected actual original bytes",row.validation_failure.as_ref().map(|f|vec![f.artifact.clone()]).unwrap_or_default()));
                    }
                    let failure = Failure {
                        disposition: error.disposition,
                        phase: error.phase,
                        code: error.code,
                        message: &error.message,
                    };
                    let artifact = super::super::evidence(
                        &format!("activity-{}-failure", row.id),
                        "host-activity-failure",
                        crate::bounded_json(&failure, limits.control_bytes)?,
                        store,
                    )?;
                    row.evidence.push(artifact.metadata.clone());
                    evidence(&case.id, artifact)?;
                    row.reason = format!("{}: {}", error.code, error.message);
                }
            }
            Some(native)
        } else if !activity.execution.assurance() && selected.observer.is_some() {
            let native = match observe_native(
                case, selection, &activity, &selected, None, limits, store, cancel, &mut row,
                evidence,
            )? {
                NativeStatus::Observed(verdict) => verdict,
                NativeStatus::Failed(error) => {
                    native_failure = Some(error);
                    Verdict::Unknown
                }
            };
            row.reason = "actual caller-selected native observation; bindings checked, native truth and qualification not inferred".into();
            Some(native)
        } else {
            row.reason = "required exact experiment/observer missing".into();
            None
        };
        if let Some(native) = ran {
            let stage = activity.expected_validation_stage.as_ref().is_none_or(|s| {
                row.validation_failure
                    .as_ref()
                    .is_some_and(|f| f.stage == s.as_str())
            });
            let properties = activity.expected_dimensions.iter().all(|e| {
                row.properties
                    .iter()
                    .any(|a| a.dimension == e.dimension && a.verdict == e.verdict)
            });
            let subject = if row.actual_disposition == activity.expected_disposition
                && row.actual_phase == activity.expected_phase
                && stage
                && properties
            {
                Verdict::Pass
            } else {
                Verdict::Fail
            };
            row.expectation_match = combine(subject, native);
        }
        transfer(&case.id, selected.declared, Some(&mut row), evidence)?;
        if let Some(inputs) = selected.experiment_inputs {
            transfer_shared(&case.id, inputs, &mut row, limits, store, cancel, evidence)?;
        }
        // Preserve actual custody on every non-destination native failure.
        // A destination rejection still stops delivery immediately, unchanged.
        if let Some(error) = native_failure {
            return Err(error);
        }
        let bytes = crate::bounded_json(&row, limits.report_bytes.min(limits.memory_bytes / 64))?;
        if !first {
            observations.write(b",", maximum)?;
        }
        observations.write(&bytes, maximum)?;
        first = false;
        verdict = combine(verdict, row.expectation_match);
    }
    crate::check_cancel(cancel)?;
    observations.write(b"]", maximum)?;
    let (payload, digest) = observations.finish()?;
    let profile = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        crate::COMMON_SCHEMA_SHA256,
    )?;
    let metadata = profile.with_view(|profile| {
        ArtifactStorage::from_view(&ArtifactRef {
            id: &Id(&format!("activities-{}", case.id)),
            role: &Id("case-activity-observations"),
            media_type: "application/json",
            profile,
            bytes: payload.len(),
            sha256: &Digest(&digest),
            display_name: None,
        })
    })?;
    let binding = metadata.clone();
    evidence(
        &case.id,
        AcceptedArtifact {
            metadata,
            payload,
            kind: "report".into(),
        },
    )?;
    Ok(CaseObservation {
        case_id: case.id.clone(),
        expectation_match: if selection.admission.is_some() {
            verdict
        } else {
            Verdict::Unknown
        },
        actual_disposition: None,
        properties: Vec::new(),
        report: Some(binding),
        validation_failure: None,
        reason: if selection.admission.is_some() {
            "host-observed activities under exact review-byte admission; no native authenticity, completeness, independence or qualification inferred".into()
        } else {
            "held: exact review admission absent; observations retained without promotion".into()
        },
    })
}
