// SPDX-License-Identifier: Apache-2.0
//! Independent bounded experiments through the ordinary provider registry.
//! A frozen BuildPlan is the experiment manifest; stage node IDs are documented
//! in the public README. This module does not install or archive artifacts.
mod budget;
pub(crate) mod compact;
mod mapping;
pub mod metadata;
mod population;
mod schema;
mod unit_index;
use unit_index::UnitIndex;
#[cfg(test)]
mod schema_tests;
use crate::{
    AcceptedArtifact, AcceptedGeneration, DeclarationStorage, ProviderRegistry, StagingSink,
    control,
};
use metadata::*;
pub use population::*;
#[cfg(test)]
use regen_core::contracts::{Resource, ResourceSetFormat, ResourceSetResolution};
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, Cancellation, CommonContract, Error,
    ReadError, Result, StreamHasher,
    contracts::{
        ArtifactRef, Binding, Bool, BoundDocument, BuildNode, BuildNodeKind, BuildPlan,
        ByteBinding, DiagnosticPhase, Digest, Dimension, DisclosureExtent, DisclosureKind,
        Disposition, DispositionRecordDisposition, EvaluationPolicy, EvaluationPolicyIsolation,
        ExpectedOutputKind, ExpectedRelation, HostObservationsTermination, Id, InverseMode,
        Invocation, InvocationContractMajor, InvocationContractMinor, InvocationFormat, Isolation,
        IsolationActual, IsolationRequested, Limits, Operation, OperationBinding, Oracle,
        OutputEntryKind, OutputInventoryDisclosureState, PerInputScope, PerInputScopeKind,
        Platform, ProvenanceEdgeRelation, ResourceKind, ResourceSet, Text, Universe, Verdict,
    },
};
pub(crate) use schema::ReportSchema;
pub(crate) use schema::{
    admit_report_evidence, load_report_schema, report_schema_key, report_schema_resource,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
};

const CHUNK: usize = 65_536;
fn io_error(e: std::io::Error) -> Error {
    Error::new(Disposition::ProviderError, "assurance_spool", e.to_string())
}
struct Frozen {
    snapshot: crate::snapshot::Snapshot,
    budget: budget::Budget,
    store: crate::PayloadStore,
}
impl Frozen {
    fn capture(
        artifacts: &[&ArtifactRef<'_>],
        reader: &dyn ArtifactReader,
        limits: &Limits,
        cancel: &dyn Cancellation,
        store: &crate::PayloadStore,
        budget: budget::Budget,
    ) -> Result<Self> {
        budget.check(cancel)?;
        let deadline = budget::Deadline {
            budget: &budget,
            parent: cancel,
        };
        let charged = budget::Reader {
            budget: &budget,
            inner: reader,
        };
        let snapshot =
            crate::snapshot::Snapshot::capture(artifacts, &charged, store, limits, &deadline)?;
        Ok(Self {
            snapshot,
            budget,
            store: store.clone(),
        })
    }
    fn metadata(&self, id: &str) -> Result<&ArtifactStorage> {
        self.snapshot.metadata(id)
    }
}
impl ArtifactReader for Frozen {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let n = self.snapshot.read_at(artifact, offset, buffer)?;
        self.budget.read(n as u64)?;
        Ok(n)
    }
}
fn read_error(error: ReadError) -> Error {
    match error {
        ReadError::Cancelled => Error::new(
            Disposition::Cancelled,
            "cancelled",
            "source reader cancelled",
        ),
        ReadError::LimitExceeded => Error::limit("source reader"),
        _ => Error::invalid("source_stream", format!("source read failed: {error:?}")),
    }
}
/// Exact selected platform evidence. The host overwrites the isolation part with
/// observations of the selected registrations; callers cannot assert confinement.
pub struct ExperimentPlatform<'a> {
    pub os: &'a str,
    pub architecture: &'a str,
    pub target: &'a str,
    pub toolchain: &'a Binding<'a>,
    pub runtime_closure: &'a ByteBinding<'a>,
    pub environment_sha256: &'a str,
}
#[derive(Serialize)]
pub struct ByteObservation {
    pub original: Option<ArtifactStorage>,
    pub reconstructed: Option<ArtifactStorage>,
    pub verdict: Verdict,
    pub first_difference: Option<u64>,
    pub reason: String,
}
#[derive(Serialize)]
pub struct CoverageObservation {
    pub artifact: String,
    pub universe: Universe,
    pub universe_version: String,
    pub accounted: bool,
    pub complete_for_policy: bool,
    pub full_preservation: bool,
    pub policy_authorization: Verdict,
}
/// Report bytes are the exact frozen AssuranceReport. Additional host details
/// live in byte-bound host evidence artifacts, never new frozen report fields.
pub struct AssuranceEvaluation {
    pub forward: AcceptedGeneration,
    pub reconstruction: Option<AcceptedGeneration>,
    pub dimensions: Vec<DimensionStorage>,
    pub measurements: Vec<MeasurementStorage>,
    pub byte_observations: Vec<ByteObservation>,
    pub coverage: Vec<CoverageObservation>,
    pub evidence: Vec<AcceptedArtifact>,
    report: Vec<u8>,
}
impl AssuranceEvaluation {
    pub fn report_json(&self) -> &[u8] {
        &self.report
    }
}
struct Stage<'a> {
    node: &'a BuildNode<'a>,
    declarations: Vec<DeclarationStorage>,
    validators: Vec<crate::binding::OperationStorage>,
    config_schemas: Vec<BindingStorage>,
    extraction: Option<ExtractConfig>,
}
struct StageReader<'a> {
    frozen: &'a Frozen,
    node: &'a BuildNode<'a>,
    inputs: &'a [(&'a ArtifactStorage, &'a dyn ArtifactReader)],
}
impl ArtifactReader for StageReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        if let Some((_, reader)) = self.inputs.iter().find(|(a, _)| a.matches(artifact)) {
            return reader.read_at(artifact, offset, buffer);
        }
        if crate::artifact_equal(artifact, self.node.operation.config.artifact)
            || self
                .node
                .resources
                .resources
                .iter()
                .any(|r| crate::artifact_equal(artifact, r.artifact))
        {
            return self.frozen.read_at(artifact, offset, buffer);
        }
        Err(ReadError::UnknownHandle)
    }
}
struct OutputsReader<'a>(&'a [AcceptedArtifact]);
// Completed, schema-admitted stage bytes keep their owner until the entire
// experiment accepts them. Unwinding a host rejection moves only Report and
// invocation/process/transport evidence into the existing, already-charged failure sink.
struct StageResult<'a> {
    completed: Option<CompletedStage>,
    budget: &'a budget::Budget,
}
// A dispatch can finish before its outputs pass whole-experiment accounting.
// Keep observed invocation/transport custody without fabricating a generation.
struct PendingInvocation<'a> {
    invocation: Option<AcceptedArtifact>,
    transport: Option<AcceptedArtifact>,
    budget: &'a budget::Budget,
}
impl PendingInvocation<'_> {
    fn invocation(&self) -> &AcceptedArtifact {
        self.invocation.as_ref().expect("owned pending invocation")
    }
    fn into_artifacts(mut self) -> (AcceptedArtifact, Option<AcceptedArtifact>) {
        (
            self.invocation.take().expect("owned pending invocation"),
            self.transport.take(),
        )
    }
}
impl Drop for PendingInvocation<'_> {
    fn drop(&mut self) {
        let mut failures = self.budget.failures.borrow_mut();
        failures.extend(self.invocation.take());
        failures.extend(self.transport.take());
    }
}
struct CompletedStage {
    generation: AcceptedGeneration,
    invocation: AcceptedArtifact,
    process: Option<AcceptedArtifact>,
    transport: Option<AcceptedArtifact>,
    provider_exit: Option<u64>,
    stdout_closed: bool,
}
struct EvaluationContext<'scope, 'policy, 'providers> {
    frozen: &'scope Frozen,
    policy: &'scope EvaluationPolicy<'policy>,
    registry: &'scope ProviderRegistry<'providers>,
    schemas: &'scope control::Schemas,
    cancel: &'scope dyn Cancellation,
    limits: &'scope Limits,
    request: &'scope str,
}
impl std::ops::Deref for CompletedStage {
    type Target = AcceptedGeneration;
    fn deref(&self) -> &Self::Target {
        &self.generation
    }
}
impl std::ops::Deref for StageResult<'_> {
    type Target = CompletedStage;
    fn deref(&self) -> &Self::Target {
        self.completed.as_ref().expect("owned completed stage")
    }
}
impl StageResult<'_> {
    fn into_completed(mut self) -> CompletedStage {
        self.completed.take().expect("owned completed stage")
    }
}
impl Drop for StageResult<'_> {
    fn drop(&mut self) {
        if let Some(result) = self.completed.take() {
            let mut failures = self.budget.failures.borrow_mut();
            failures.push(result.invocation);
            failures.extend(result.process);
            failures.extend(result.transport);
            failures.extend(
                result
                    .generation
                    .outputs
                    .into_iter()
                    .filter(|a| a.kind == "report"),
            );
        }
    }
}
// The same move-only ownership applies after stage evidence joins the existing
// aggregate vector; no second registry or copies of report bodies are needed.
struct Evidence<'a> {
    artifacts: Vec<AcceptedArtifact>,
    budget: &'a budget::Budget,
}
impl<'a> Evidence<'a> {
    fn new(budget: &'a budget::Budget) -> Self {
        Self {
            artifacts: Vec::new(),
            budget,
        }
    }
    fn take(&mut self) -> Vec<AcceptedArtifact> {
        std::mem::take(&mut self.artifacts)
    }
}
impl std::ops::Deref for Evidence<'_> {
    type Target = Vec<AcceptedArtifact>;
    fn deref(&self) -> &Self::Target {
        &self.artifacts
    }
}
impl std::ops::DerefMut for Evidence<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.artifacts
    }
}
impl Drop for Evidence<'_> {
    fn drop(&mut self) {
        self.budget
            .failures
            .borrow_mut()
            .extend(self.artifacts.drain(..).filter(|a| a.kind == "report"));
    }
}
impl ArtifactReader for OutputsReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let a = self
            .0
            .iter()
            .find(|a| a.metadata.matches(artifact))
            .ok_or(ReadError::UnknownHandle)?;
        a.read_at(offset, buffer)
    }
}
/// Sanitized inverse inputs borrow actual codec bytes; only the independently
/// predeclared inverse port IDs/roles survive. Display names are always stripped.
struct CodecReader<'a> {
    aliases: Vec<ArtifactStorage>,
    outputs: Vec<&'a AcceptedArtifact>,
}
impl ArtifactReader for CodecReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let i = self
            .aliases
            .iter()
            .position(|a| a.matches(artifact))
            .ok_or(ReadError::UnknownHandle)?;
        self.outputs[i].read_at(offset, buffer)
    }
}
fn exact_json<T: Serialize>(a: &T, b: &T, limits: &Limits) -> Result<bool> {
    Ok(crate::bounded_json(a, limits.control_bytes)?
        == crate::bounded_json(b, limits.control_bytes)?)
}
fn node<'a>(plan: &'a BuildPlan<'a>, id: &str) -> Option<&'a BuildNode<'a>> {
    plan.nodes.iter().copied().find(|n| n.id.0 == id)
}
fn schema_value(bytes: &[u8], limits: &Limits) -> Result<serde_json::Value> {
    schema_value_with_storage(bytes, limits).map(|(value, _)| value)
}
fn schema_value_with_storage(bytes: &[u8], limits: &Limits) -> Result<(serde_json::Value, u64)> {
    control::parse_with_storage(bytes, limits).map_err(|mut e| {
        if e.disposition == Disposition::ProtocolError {
            e.disposition = Disposition::InvalidInput;
        }
        e
    })
}
pub(super) fn individual_declarations<'a>(mut roles: impl Iterator<Item = &'a str>) -> Result<()> {
    if roles.any(|role| role == crate::OUTPUT_DECLARATION_TABLE_ROLE) {
        return Err(Error::new(
            Disposition::Unsupported,
            "output_declaration_table",
            "assurance requires individual output-declaration resources; split the table into declarations",
        ));
    }
    Ok(())
}
fn admit_stage<'a>(
    n: &'a BuildNode<'a>,
    frozen: &Frozen,
    registry: &ProviderRegistry<'_>,
    schemas: &control::Schemas,
    limits: &Limits,
) -> Result<Stage<'a>> {
    let (registration, operation) = registry.operation(n.id.0, n.operation)?;
    #[cfg(feature = "executable")]
    if let Some(provider) = registration.executable {
        provider.clear_observations();
        let limits = provider.wire_limits(*n.operation.operation, limits)?;
        provider.admit_invocation_counts(
            n.inputs.len(),
            n.resources.resources.len(),
            n.outputs,
            &limits,
        )?;
    }
    let _ = registration;
    if crate::resource_closure_bounded(n.resources, limits)? != n.resources.closure_sha256.0 {
        return Err(Error::invalid(
            "resource_closure",
            "auxiliary closure digest mismatch",
        ));
    }
    let mut paths = BTreeSet::new();
    for resource in n.resources.resources {
        if !regen_core::portable_path(resource.logical_id.0)
            || !paths.insert(resource.logical_id.0)
            || resource
                .base
                .is_some_and(|b| !regen_core::portable_path(b.0))
        {
            return Err(Error::invalid(
                "resource_path",
                "ambiguous or unsafe auxiliary resource path",
            ));
        }
    }
    if !n.resources.resources.iter().any(|r| {
        r.kind == ResourceKind::Schema && r.artifact.sha256.0 == operation.result_schema.sha256.0
    }) {
        return Err(Error::missing(
            "offline result schema not supplied before forward execution",
        ));
    }
    let admitted = admit_config(n.operation.config, n, frozen, schemas, limits)?;
    let mut config_schemas = admitted.schemas;
    let extraction = if n.id.0.contains("extractor") {
        if *n.operation.operation != Operation::Index {
            return Err(Error::invalid(
                "extractor_operation",
                "source-unit contexts require the selected Index operation",
            ));
        }
        let config: ExtractConfig = serde_json::from_value(admitted.value)
            .map_err(|e| Error::invalid("extract_config", e.to_string()))?;
        validate_extraction(&config, n)?;
        Some(config)
    } else {
        None
    };
    let mut declarations = Vec::new();
    let mut validators = Vec::new();
    for resource in n
        .resources
        .resources
        .iter()
        .filter(|r| r.artifact.role.0 == "format-validator")
    {
        let bytes = crate::read(frozen, resource.artifact, limits.control_bytes)?;
        let value = schema_value(&bytes, limits)?;
        schemas.check("OperationBinding", &value)?;
        let validator = crate::binding::OperationStorage::from_json(&bytes, limits.control_bytes)?;
        validator.with_view(|binding| {
            crate::validate_parser_binding(n, binding, registry)?;
            let admitted = admit_config(binding.config, n, frozen, schemas, limits)?;
            if admitted
                .value
                .get("mode")
                .and_then(serde_json::Value::as_str)
                == Some("recovery_preview")
            {
                return Err(Error::invalid(
                    "recovered_input",
                    "recovery cannot certify original format validity",
                ));
            }
            config_schemas.extend(admitted.schemas);
            Ok(())
        })?;
        validators.push(validator);
    }
    individual_declarations(n.resources.resources.iter().map(|r| r.artifact.role.0))?;
    for resource in n
        .resources
        .resources
        .iter()
        .filter(|r| r.artifact.role.0 == crate::OUTPUT_DECLARATION_ROLE)
    {
        let bytes = crate::read(frozen, resource.artifact, limits.control_bytes)?;
        let value = schema_value(&bytes, limits)?;
        schemas.check("OutputDeclaration", &value)?;
        let declaration = DeclarationStorage::from_json(&bytes)?;
        if declarations
            .iter()
            .any(|d: &DeclarationStorage| d.id() == declaration.id())
        {
            return Err(Error::invalid(
                "declaration_duplicate",
                "duplicate stage declaration",
            ));
        }
        if !n.outputs.iter().any(|expected| {
            expected.role.0 == declaration.role
                && matches!(
                    (declaration.kind.as_str(), expected.kind),
                    ("primary_required", ExpectedOutputKind::PrimaryRequired)
                        | ("primary_optional", ExpectedOutputKind::PrimaryOptional)
                        | ("inverse_support", ExpectedOutputKind::InverseSupport)
                        | ("report", ExpectedOutputKind::Report)
                )
                && expected.media_profiles.iter().any(|m| {
                    m.media_type == declaration.media_type
                        && declaration
                            .profile
                            .with_view(|p| crate::binding_equal(p, m.profile))
                })
        }) {
            return Err(Error::invalid(
                "output_contract",
                "declaration outside prebound expected kind/roles/media",
            ));
        }
        declaration.profile.with_view(|p| {
            if crate::supports(operation.outputs, &declaration.media_type, p) {
                Ok(())
            } else {
                Err(Error::new(
                    Disposition::Unsupported,
                    "output_profile",
                    "provider output declaration unsupported",
                ))
            }
        })?;
        declarations.push(declaration);
    }
    if declarations.len() as u64 > limits.outputs {
        return Err(Error::limit("stage declarations"));
    }
    for expected in n.outputs {
        let count = declarations
            .iter()
            .filter(|d| d.role == expected.role.0)
            .count() as u64;
        if expected.minimum > expected.maximum
            || count < expected.minimum
            || count > expected.maximum
        {
            return Err(Error::invalid(
                "output_cardinality",
                "prebound declarations contradict expected cardinality",
            ));
        }
    }
    Ok(Stage {
        node: n,
        declarations,
        validators,
        config_schemas,
        extraction,
    })
}
fn report_receipt(
    invocation: &ArtifactStorage,
    disposition: Disposition,
    reports: &[AcceptedArtifact],
    rejection: Option<&Error>,
    limits: &Limits,
    store: &crate::PayloadStore,
) -> Result<AcceptedArtifact> {
    let metadata: Vec<_> = reports
        .iter()
        .filter(|report| report.kind == "report")
        .map(|report| &report.metadata)
        .collect();
    let bytes = crate::bounded_json(
        &serde_json::json!({
            "format": "regen.invocation-report-evidence/1",
            "invocation": invocation,
            "disposition": disposition,
            "reports": metadata,
            "report_admission_failure": rejection.map(|error| serde_json::json!({
                "code": error.code, "disposition": error.disposition, "message": error.message
            }))
        }),
        limits.report_bytes,
    )?;
    evidence(
        &format!("report-evidence-{}", regen_core::sha256(&bytes)),
        "invocation-report-evidence",
        bytes,
        store,
    )
}
fn host_rejection(
    result: &StageResult<'_>,
    stage: &str,
    phase: DiagnosticPhase,
    artifact: &ArtifactStorage,
    error: Error,
    context: &EvaluationContext<'_, '_, '_>,
) -> Error {
    let mut error = error.in_phase(phase);
    // Once cancelled/expired, owners only move bytes already admitted/charged.
    // No report parsing, source reads, provider calls or receipt work follows.
    if context.cancel.is_cancelled() {
        return error;
    }
    let retain = || -> Result<String> {
        let binding = ValidationFailure {
            stage: stage.into(),
            phase,
            artifact: artifact.clone(),
            invocation_sha256: result.invocation.metadata.digest().into(),
        };
        let failure = evidence(
            &format!("host-rejection-{}", result.invocation.metadata.digest()),
            "host-validation-failure",
            crate::bounded_json(&binding, context.limits.control_bytes)?,
            &context.frozen.store,
        )?;
        let receipt = report_receipt(
            &result.invocation.metadata,
            Disposition::Completed,
            result.outputs(),
            Some(&error),
            context.limits,
            &context.frozen.store,
        )?;
        // Only this small host binding is duplicated for the Error API and
        // retained artifact. Provider Report bodies are always moved unchanged.
        let message = String::from_utf8(
            failure
                .read_bytes(context.limits.report_bytes, &regen_core::NeverCancel)?
                .into_owned(),
        )
        .map_err(|_| Error::invalid("validation_provenance", "host rejection encoding"))?;
        context.frozen.budget.evidence(&failure)?;
        context.frozen.budget.failures.borrow_mut().push(failure);
        context.frozen.budget.evidence(&receipt)?;
        context.frozen.budget.failures.borrow_mut().push(receipt);
        Ok(message)
    };
    match retain() {
        Ok(message) => {
            error.message = message;
            error
        }
        Err(retention_error) => retention_error.in_phase(phase),
    }
}
fn run<'a>(
    stage: &Stage<'_>,
    inputs: &[(&ArtifactStorage, &dyn ArtifactReader)],
    context: &EvaluationContext<'a, '_, '_>,
) -> Result<StageResult<'a>> {
    let EvaluationContext {
        frozen,
        policy,
        registry,
        cancel,
        limits,
        request,
        ..
    } = *context;
    crate::check_cancel(cancel)?;
    let (registration, operation) = registry.operation(stage.node.id.0, stage.node.operation)?;
    if policy.isolation == EvaluationPolicyIsolation::ConfinedProcess
        && registration.observed.isolation != "linux-landlock-seccomp/2"
    {
        return Err(Error::new(
            Disposition::Unsupported,
            "isolation_unavailable",
            "this experiment requires the selected real Linux confined backend",
        ));
    }
    let streams = inputs.len() as u64 + stage.node.resources.resources.len() as u64 + 1;
    let effective = frozen.budget.begin(
        &crate::selected_limits(limits, operation.limits),
        streams,
        is_executable(registration),
    )?;
    if stage.node.inputs.len() != inputs.len()
        || !stage
            .node
            .inputs
            .iter()
            .zip(inputs)
            .all(|(port, (a, _))| port.artifact_id.0 == a.id() && port.role.0 == a.role())
    {
        return Err(Error::invalid(
            "stage_input_inventory",
            "actual ordered stage inputs differ from byte-bound manifest ports",
        ));
    }
    for (artifact, _) in inputs {
        if !artifact
            .profile()
            .with_view(|p| crate::supports(operation.inputs, artifact.media_type(), p))
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "stage_input_profile",
                "actual artifact outside selected operation capability",
            ));
        }
    }
    let reader = StageReader {
        frozen,
        node: stage.node,
        inputs,
    };
    let reader = budget::Reader {
        budget: &frozen.budget,
        inner: &reader,
    };
    let metadata: Vec<_> = inputs.iter().map(|(a, _)| *a).collect();
    regen_core::with_artifact_views(&metadata, |views| {
        let refs: Vec<_> = views.iter().collect();
        let request = Id(request);
        // Deliberately construct a new policy projection. In particular no
        // forward/inverse/oracle implementation/config/source identities enter I.
        let selected_dimension = match stage.node.id.0 {
            "comparator" => Dimension::SemanticRoundTrip,
            "mapping-comparator" => Dimension::StructuralPreservation,
            "oracle" => Dimension::ForwardDomainValidation,
            _ => Dimension::FormatValidity,
        };
        let dimensions = [&selected_dimension];
        let disclosure = Bool(false);
        let restricted = EvaluationPolicy {
            dimensions: &dimensions,
            equivalence: policy.equivalence,
            inverse_mode: policy.inverse_mode,
            inverse: None,
            comparator: None,
            extractor: stage.node.operation,
            expected_relation: if stage.node.id.0 == "oracle" {
                policy.expected_relation
            } else {
                None
            },
            isolation: policy.isolation,
            payload_disclosure_required: &disclosure,
        };
        let evaluation = if stage.node.id.0 == "forward" {
            policy
        } else {
            &restricted
        };
        let invocation = Invocation {
            format: InvocationFormat,
            request_id: &request,
            contract_major: InvocationContractMajor::new(
                registration.provider.descriptor().contract_major.contract(),
            ),
            contract_minor: InvocationContractMinor,
            operation: stage.node.operation,
            inputs: &refs,
            resources: stage.node.resources,
            expected_outputs: stage.node.outputs,
            evaluation,
            limits: &effective,
        };
        #[cfg(feature = "executable")]
        if let Some(provider) = registration.executable {
            provider.clear_observations();
        }
        let invocation_evidence = invocation_evidence(&invocation, registration, &frozen.store)?;
        frozen.budget.evidence(&invocation_evidence)?;
        let result_schema = stage
            .declarations
            .iter()
            .any(|declaration| declaration.kind == "report")
            .then(|| {
                load_report_schema(
                    operation.result_schema,
                    stage.node.resources,
                    frozen,
                    &effective,
                    context.schemas,
                )
            })
            .transpose()?;
        crate::check_cancel(cancel)?;
        let mut sink = StagingSink::with_store(
            &stage.declarations,
            if is_executable(registration) {
                limits
            } else {
                &effective
            },
            registry.payload_store.borrow().clone(),
        )?;
        let phase = if stage.node.id.0 == "extractor" {
            DiagnosticPhase::Input
        } else if ["comparator", "mapping-comparator", "oracle"].contains(&stage.node.id.0) {
            DiagnosticPhase::Comparison
        } else {
            DiagnosticPhase::Operation
        };
        let observed = crate::diagnostics::invoke(
            registry,
            registration,
            stage.node.id.0,
            &regen_core::InvocationContext {
                invocation: &invocation,
                reader: &reader,
                cancellation: cancel,
            },
            ("assurance_stage", phase),
            limits,
            &mut sink,
        );
        let disposition = observed
            .as_ref()
            .copied()
            .unwrap_or_else(|error| error.disposition);
        let pending_evidence = PendingInvocation {
            invocation: Some(invocation_evidence),
            transport: None,
            budget: &frozen.budget,
        };
        #[cfg(feature = "executable")]
        let pending_evidence = {
            let mut pending = pending_evidence;
            if let Some(provider) = registration.executable {
                let transport = provider.transport_observation();
                if let Some(transport) = transport.as_ref() {
                    let artifact =
                        transport_evidence(transport, provider.contract(), limits, &frozen.store)?;
                    frozen.budget.evidence(&artifact)?;
                    pending.transport = Some(artifact);
                } else if disposition == Disposition::Completed {
                    return Err(Error::invalid(
                        "transport_observation",
                        "completed executable has no actual transport observation",
                    ));
                }
            }
            pending
        };
        let cancelled = crate::check_cancel(cancel).err();
        if disposition != Disposition::Completed {
            let (mut reports, mut rejection) = match sink.completed_reports() {
                Ok(reports) => (reports, None),
                Err(error) => (Vec::new(), Some(error)),
            };
            if rejection.is_none() {
                rejection = admit_report_evidence(
                    &reports,
                    result_schema.as_ref(),
                    &effective,
                    context.schemas,
                )
                .err();
            }
            if rejection.is_some() {
                reports.clear();
            }
            let receipt = report_receipt(
                &pending_evidence.invocation().metadata,
                disposition,
                &reports,
                rejection.as_ref(),
                limits,
                &frozen.store,
            )?;
            for report in reports.into_iter().chain(std::iter::once(receipt)) {
                frozen.budget.evidence(&report)?;
                frozen.budget.failures.borrow_mut().push(report);
            }
            #[cfg(feature = "executable")]
            if let Some(provider) = registration.executable
                && let Some(observation) = provider.observation().as_ref()
            {
                let artifact = evidence(
                    &format!("{}-rejected-process", stage.node.id.0),
                    "process-observation",
                    crate::bounded_json(observation, limits.report_bytes)?,
                    &frozen.store,
                )?;
                frozen.budget.evidence(&artifact)?;
                frozen.budget.failures.borrow_mut().push(artifact);
            }
            return Err(observed.err().unwrap_or_else(|| {
                Error::new(
                    disposition,
                    "assurance_stage",
                    format!("{} did not complete", stage.node.id.0),
                )
                .in_phase(phase)
            }));
        }
        if let Some(error) = cancelled {
            return Err(error);
        }
        let result = sink.finish(request.0)?;
        frozen.budget.complete(result.outputs())?;
        for expected in stage.node.outputs {
            let count = result
                .outputs()
                .iter()
                .filter(|a| a.metadata.role() == expected.role.0)
                .count() as u64;
            if count < expected.minimum || count > expected.maximum {
                return Err(Error::invalid(
                    "output_cardinality",
                    "actual stage inventory incomplete",
                ));
            }
        }
        admit_report_evidence(
            result.outputs(),
            result_schema.as_ref(),
            &effective,
            context.schemas,
        )?;
        // Own already-charged, schema-admitted Reports and invocation before
        // any fallible process lookup, confinement check or evidence admission.
        let (invocation_evidence, transport) = pending_evidence.into_artifacts();
        let result = StageResult {
            completed: Some(CompletedStage {
                generation: result,
                invocation: invocation_evidence,
                process: None,
                transport,
                provider_exit: None,
                stdout_closed: false,
            }),
            budget: &frozen.budget,
        };
        #[cfg(feature = "executable")]
        let result = {
            let mut result = result;
            if let Some(provider) = registration.executable {
                let observed = provider.observation();
                let observation = observed.as_ref().ok_or_else(|| {
                    Error::invalid(
                        "process_observation",
                        "completed executable has no actual process observation",
                    )
                })?;
                if policy.isolation == EvaluationPolicyIsolation::ConfinedProcess
                    && observation.isolation != "linux-landlock-seccomp/2"
                {
                    return Err(Error::new(
                        Disposition::Unsupported,
                        "isolation_unavailable",
                        "actual execution did not establish selected Linux controls",
                    ));
                }
                let process = evidence(
                    &format!("{}-process", stage.node.id.0),
                    "process-observation",
                    crate::bounded_json(observation, limits.report_bytes)?,
                    &frozen.store,
                )?;
                // Attach only after charging succeeds: an unadmitted process
                // body must not enter the owner's rejection evidence sink.
                frozen.budget.evidence(&process)?;
                let completed = result.completed.as_mut().expect("owned completed stage");
                completed.process = Some(process);
                completed.provider_exit = observation.exit_code.and_then(|n| u64::try_from(n).ok());
                completed.stdout_closed = observation.stdout_eof;
            }
            result
        };
        let mut result = result;
        crate::output_metadata::finalize(
            request.0,
            &mut result
                .completed
                .as_mut()
                .expect("owned completed stage")
                .generation,
            &effective,
        )?;
        Ok(result)
    })
}
fn report<'a>(result: &'a AcceptedGeneration, role: &str) -> Result<&'a AcceptedArtifact> {
    let mut found = result
        .outputs()
        .iter()
        .filter(|a| a.kind == "report" && a.metadata.role() == role);
    let first = found
        .next()
        .ok_or_else(|| Error::missing(format!("required {role} report missing")))?;
    if found.next().is_some() {
        return Err(Error::invalid(
            "report_cardinality",
            "duplicate assurance report role",
        ));
    }
    Ok(first)
}
fn evidence(
    id: &str,
    role: &str,
    bytes: Vec<u8>,
    store: &crate::PayloadStore,
) -> Result<AcceptedArtifact> {
    bound_evidence(id, role, bytes, CommonContract::V2.binding()?, store)
}
fn bound_evidence(
    id: &str,
    role: &str,
    bytes: Vec<u8>,
    profile: BindingStorage,
    store: &crate::PayloadStore,
) -> Result<AcceptedArtifact> {
    Ok(AcceptedArtifact {
        metadata: ArtifactStorage::capture(id, role, "application/json", profile, &bytes)?,
        payload: crate::payload::Payload::evidence(bytes, store)?,
        kind: "report".into(),
    })
}
fn invocation_evidence(
    invocation: &Invocation<'_>,
    registration: &crate::Registration<'_>,
    store: &crate::PayloadStore,
) -> Result<AcceptedArtifact> {
    let make = |bytes: Vec<u8>, contract: CommonContract| {
        bound_evidence(
            &format!("invocation-{}", regen_core::sha256(&bytes)),
            "invocation",
            bytes,
            contract.binding()?,
            store,
        )
    };
    #[cfg(feature = "executable")]
    if let Some(provider) = registration.executable {
        let limits = provider.wire_limits(*invocation.operation.operation, invocation.limits)?;
        provider.admit_invocation_counts(
            invocation.inputs.len(),
            invocation.resources.resources.len(),
            invocation.expected_outputs,
            &limits,
        )?;
        return make(
            crate::bounded_json(
                &provider.wire_invocation(invocation, &limits)?,
                limits.control_bytes,
            )?,
            provider.contract(),
        );
    }
    let _ = registration;
    make(
        crate::bounded_json(invocation, invocation.limits.control_bytes)?,
        invocation.contract_major.contract(),
    )
}
#[cfg(feature = "executable")]
fn transport_evidence(
    observation: &crate::executable::TransportObservation,
    contract: CommonContract,
    limits: &Limits,
    store: &crate::PayloadStore,
) -> Result<AcceptedArtifact> {
    static V1_SHA: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        regen_core::sha256(crate::executable::TRANSPORT_OBSERVATION_SCHEMA_BYTES)
    });
    static V2_SHA: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        regen_core::sha256(crate::executable::TRANSPORT_OBSERVATION_V2_SCHEMA_BYTES)
    });
    let (schema_id, schema_sha) = match contract {
        CommonContract::V1 => ("urn:regen:host:transport-observation:1", V1_SHA.as_str()),
        CommonContract::V2 => ("urn:regen:host:transport-observation:2", V2_SHA.as_str()),
    };
    let bytes = crate::bounded_json(observation, limits.report_bytes)?;
    bound_evidence(
        &format!("transport-{}", regen_core::sha256(&bytes)),
        "transport-observation",
        bytes,
        BindingStorage::new(schema_id, contract.version(), schema_sha)?,
        store,
    )
}
fn report_body<'a>(
    artifact: &'a AcceptedArtifact,
    limits: &Limits,
) -> Result<std::borrow::Cow<'a, [u8]>> {
    artifact.read_bytes(limits.report_bytes, &regen_core::NeverCancel)
}
pub(crate) fn validate_units(
    units: &[UnitStorage],
    artifacts: &[&ArtifactStorage],
    universes: &[Universe],
    limits: &Limits,
) -> Result<()> {
    if units.len() as u64 > limits.units {
        return Err(Error::limit("source units"));
    }
    let mut ids = BTreeSet::new();
    let mut occurrences = BTreeSet::new();
    for unit in units {
        if !regen_core::valid_id(&unit.id)
            || !regen_core::valid_version(&unit.universe_version)
            || unit.path.len() as u64 > limits.depth
            || !universes.contains(&unit.universe)
            || !ids.insert(&unit.id)
        {
            return Err(Error::invalid(
                "source_unit",
                "invalid/duplicate unit or undeclared universe",
            ));
        }
        let owner = if let Some(span) = &unit.span {
            span.validate(artifacts)?.id()
        } else if artifacts.len() == 1
            && ![Universe::SourceBytes, Universe::LexicalTrivia].contains(&unit.universe)
        {
            artifacts[0].id()
        } else {
            return Err(Error::invalid(
                "source_unit_owner",
                "nullable unit requires an independently prebound single-artifact context; byte/lexical units require real spans",
            ));
        };
        if !occurrences.insert((
            owner,
            unit.universe,
            &unit.universe_version,
            unit.occurrence,
        )) {
            return Err(Error::invalid(
                "source_occurrence",
                "duplicate occurrence identity",
            ));
        }
    }
    for artifact in artifacts {
        for universe in universes {
            let selected: Vec<_> = units
                .iter()
                .filter(|u| {
                    u.universe == *universe
                        && (u
                            .span
                            .as_ref()
                            .is_some_and(|s| s.artifact_id() == artifact.id())
                            || (u.span.is_none() && artifacts.len() == 1))
                })
                .collect();
            if selected.is_empty()
                && ![Universe::DomainObligations, Universe::ProgramBranches].contains(universe)
            {
                return Err(Error::invalid(
                    "inventory_missing",
                    "extractor omitted declared artifact/universe, including empty roots",
                ));
            }
            if [Universe::Syntax, Universe::TypedValues].contains(universe)
                && !selected.iter().any(|u| {
                    u.path.is_empty()
                        && u.span
                            .as_ref()
                            .is_some_and(|s| s.start == 0 && s.end == artifact.len())
                })
            {
                return Err(Error::invalid(
                    "root_missing",
                    "extractor omitted the original root unit",
                ));
            }
            if [Universe::SourceBytes, Universe::LexicalTrivia].contains(universe) {
                let mut spans: Vec<_> = selected.iter().map(|u| u.span.as_ref().unwrap()).collect();
                spans.sort_by_key(|s| (s.start, s.end));
                let mut end = 0;
                for span in spans {
                    if span.start != end || (span.start == span.end && !artifact.is_empty()) {
                        return Err(Error::invalid(
                            "lexical_ownership",
                            "source leaves overlap or leave an unowned byte interval",
                        ));
                    }
                    end = span.end;
                }
                if end != artifact.len() {
                    return Err(Error::invalid(
                        "lexical_ownership",
                        "source leaf inventory is incomplete",
                    ));
                }
            }
        }
    }
    Ok(())
}
struct EmptyEvidence {
    universes: Vec<EmptyUniverse>,
    report: ArtifactStorage,
    invocation: ArtifactStorage,
}
struct Extracted<'a> {
    units: Vec<UnitStorage>,
    memory_bytes: u64,
    result: StageResult<'a>,
    universes: Vec<Universe>,
    empty: Option<EmptyEvidence>,
}
fn extract<'a>(
    stage: &Stage<'_>,
    inputs: &[(&ArtifactStorage, &dyn ArtifactReader)],
    context: &EvaluationContext<'a, '_, '_>,
) -> Result<Extracted<'a>> {
    let limits = context.limits;
    let config = stage
        .extraction
        .as_ref()
        .ok_or_else(|| Error::missing("pre-admitted extraction configuration"))?;
    let result = run(stage, inputs, context)?;
    crate::check_cancel(context.cancel)?;
    let admitted = (|| {
        let artifact = report(&result, "source-units")?;
        let mut report_limits = *limits;
        report_limits.control_bytes = limits.report_bytes;
        let bytes=report_body(artifact,limits)?;
        let metadata:Vec<_>=inputs.iter().map(|(artifact,_)|*artifact).collect();
        let schema=control::Schemas::new()?;
        let compact::DecodedUnits{units,memory_bytes}=compact::decode_units(
            &bytes,&metadata,compact::UnitOwnerMatch::Exact,&report_limits,&schema,context.cancel)?;
        drop(bytes);
        validate_units(&units, &metadata, &config.universes, limits)?;
        // An absent unit is not proof of an empty universe. The independently
        // selected extractor must explicitly bind the zero and its own version to
        // this exact input/configuration; never infer it from the profile version.
        let empty = if result.outputs().iter().any(|a| a.metadata.role() == "empty-inventories") {
            let report = report(&result, "empty-inventories")?;
            let value = schema_value(&report_body(report, limits)?, &report_limits)?;
            let selected = schema_value(regen_core::EMPTY_INVENTORIES_SCHEMA_BYTES, limits)?;
            schema.supplied(&selected, &value, &[])?;
            let empty: EmptyInventories = decode(&report_body(report, limits)?, limits, limits.report_bytes)?;
            if empty.format != "regen.empty-source-inventories/1"
                || inputs.len() != 1
                || !inputs[0].0.with_view(|input| empty.artifact.matches(input))
                || !empty.configuration.matches(stage.node.operation.config.artifact)
            {
                return Err(Error::invalid("empty_inventory_binding", "empty inventory differs from the actual extraction input/configuration"));
            }
            let mut seen = BTreeSet::new();
            for row in &empty.universes {
                if !config.universes.contains(&row.universe)
                    || !seen.insert(row.universe)
                    || units.iter().any(|u| u.universe == row.universe)
                {
                    return Err(Error::invalid("empty_inventory", "empty inventory is duplicated, undeclared, or contradicts actual units"));
                }
            }
            Some(EmptyEvidence {
                universes: empty.universes,
                report: report.metadata.clone(),
                invocation: result.invocation.metadata.clone(),
            })
        } else {
            None
        };
        for universe in &config.universes {
            if !units.iter().any(|u| u.universe == *universe)
                && !empty.as_ref().is_some_and(|e| e.universes.iter().any(|u| u.universe == *universe))
            {
                return Err(Error::invalid("inventory_missing", "empty selected universe requires exact independently extracted empty-inventory evidence"));
            }
        }
        Ok((units, memory_bytes, empty))
    })().map_err(|error| {
        host_rejection(
            &result, stage.node.id.0,
            if stage.node.id.0 == "extractor" || stage.node.id.0.starts_with("extractor-") {
                DiagnosticPhase::Input
            } else {
                DiagnosticPhase::Output
            },
            inputs[0].0, error, context,
        )
    })?;
    let (units, memory_bytes, empty) = admitted;
    Ok(Extracted {
        units,
        memory_bytes,
        result,
        universes: config.universes.clone(),
        empty,
    })
}
struct ByteSlice<'a> {
    artifact: &'a ArtifactStorage,
    reader: &'a dyn ArtifactReader,
    start: u64,
    bytes: u64,
}
impl<'a> ByteSlice<'a> {
    fn whole(artifact: &'a ArtifactStorage, reader: &'a dyn ArtifactReader) -> Self {
        Self {
            artifact,
            reader,
            start: 0,
            bytes: artifact.len(),
        }
    }
    // Callers have already validated the exact span against this artifact.
    fn span(
        artifact: &'a ArtifactStorage,
        reader: &'a dyn ArtifactReader,
        span: &SpanStorage,
    ) -> Self {
        Self {
            artifact,
            reader,
            start: span.start,
            bytes: span.end - span.start,
        }
    }
}
fn difference(
    a: ByteSlice<'_>,
    b: ByteSlice<'_>,
    cancel: &dyn Cancellation,
) -> Result<Option<u64>> {
    let ByteSlice {
        artifact: a,
        reader: ar,
        start: start_a,
        bytes: length_a,
    } = a;
    let ByteSlice {
        artifact: b,
        reader: br,
        start: start_b,
        bytes: length_b,
    } = b;
    let mut left = [0u8; CHUNK];
    let mut right = [0u8; CHUNK];
    let mut offset = 0;
    while offset < length_a.min(length_b) {
        crate::check_cancel(cancel)?;
        let count = CHUNK.min((length_a.min(length_b) - offset) as usize);
        a.with_view(|view| read_exact(ar, view, start_a + offset, &mut left[..count]))?;
        b.with_view(|view| read_exact(br, view, start_b + offset, &mut right[..count]))?;
        if let Some(i) = left[..count]
            .iter()
            .zip(&right[..count])
            .position(|(a, b)| a != b)
        {
            return Ok(Some(offset + i as u64));
        }
        offset += count as u64;
    }
    Ok((length_a != length_b).then_some(length_a.min(length_b)))
}
fn read_exact(
    reader: &dyn ArtifactReader,
    artifact: &ArtifactRef<'_>,
    mut offset: u64,
    mut buffer: &mut [u8],
) -> Result<()> {
    while !buffer.is_empty() {
        let n = reader
            .read_at(artifact, offset, buffer)
            .map_err(read_error)?;
        if n == 0 || n > buffer.len() {
            return Err(Error::invalid(
                "comparison_stream",
                "incomplete comparison stream",
            ));
        }
        offset += n as u64;
        buffer = &mut buffer[n..];
    }
    Ok(())
}
fn compare_bytes(
    originals: &[&ArtifactStorage],
    reader: &dyn ArtifactReader,
    reconstruction: &[AcceptedArtifact],
    cancel: &dyn Cancellation,
) -> Result<Vec<ByteObservation>> {
    let reconstructed: Vec<_> = reconstruction
        .iter()
        .filter(|a| a.kind != "report")
        .collect();
    let output_reader = OutputsReader(reconstruction);
    let mut rows = Vec::new();
    for i in 0..originals.len().max(reconstructed.len()) {
        crate::check_cancel(cancel)?;
        match (originals.get(i), reconstructed.get(i)) {
            (Some(a), Some(b)) => {
                let same_identity = a.role() == b.metadata.role()
                    && a.media_type() == b.metadata.media_type()
                    && a.profile() == b.metadata.profile();
                let offset = difference(
                    ByteSlice::whole(a, reader),
                    ByteSlice::whole(&b.metadata, &output_reader),
                    cancel,
                )?;
                rows.push(ByteObservation { original: Some((*a).clone()), reconstructed: Some(b.metadata.clone()), verdict: if same_identity && offset.is_none() { Verdict::Pass } else { Verdict::Fail }, first_difference: offset, reason: if same_identity { "direct ordered host byte comparison; display names excluded by this manifest profile" } else { "ordered role/media/profile mismatch" }.into() });
            }
            (a, b) => rows.push(ByteObservation {
                original: a.map(|a| (*a).clone()),
                reconstructed: b.map(|a| a.metadata.clone()),
                verdict: Verdict::Fail,
                first_difference: None,
                reason: "unmatched ordered role/cardinality".into(),
            }),
        }
    }
    Ok(rows)
}
fn admit_dimension(
    result: &AcceptedGeneration,
    dimension: Dimension,
    inputs: &[&ArtifactStorage],
    relation: Option<&ExpectedRelation<'_>>,
    schemas: &control::Schemas,
    limits: &Limits,
) -> Result<DimensionStorage> {
    let artifact = report(result, "comparison")?;
    let mut report_limits = *limits;
    report_limits.control_bytes = limits.report_bytes;
    let value = schema_value(&report_body(artifact, limits)?, &report_limits)?;
    schemas.check("DimensionResult", &value)?;
    let result: DimensionStorage =
        decode(&report_body(artifact, limits)?, limits, limits.report_bytes)?;
    if result.dimension != dimension
        || result.reason.is_empty()
        || result.comparison_artifacts.len() != inputs.len()
        || !result
            .comparison_artifacts
            .iter()
            .zip(inputs)
            .all(|(a, b)| a.with_view(|a| b.matches(a)))
    {
        return Err(Error::invalid(
            "comparison_binding",
            "comparator result replayed, rebound or incomplete",
        ));
    }
    let expected = relation
        .map(|r| crate::bounded_json(r, limits.control_bytes))
        .transpose()?;
    let actual = result
        .expected_relation
        .as_ref()
        .map(|r| crate::bounded_json(r, limits.control_bytes))
        .transpose()?;
    if expected != actual {
        return Err(Error::invalid(
            "oracle_binding",
            "comparator result has a different relation/oracle/policy",
        ));
    }
    Ok(result)
}
fn check_compare_config(
    stage: &Stage<'_>,
    frozen: &Frozen,
    policy: &EvaluationPolicy<'_>,
    relation: Option<&ExpectedRelation<'_>>,
    limits: &Limits,
) -> Result<()> {
    let bytes = crate::read(
        frozen,
        stage.node.operation.config.artifact,
        limits.control_bytes,
    )?;
    let config: CompareConfig = decode(&bytes, limits, limits.control_bytes)?;
    if config.format != "regen.compare-config/1"
        || crate::bounded_json(&config.policy, limits.control_bytes)?
            != crate::bounded_json(policy.equivalence, limits.control_bytes)?
        || config
            .expected_relation
            .as_ref()
            .map(|r| crate::bounded_json(r, limits.control_bytes))
            .transpose()?
            != relation
                .map(|r| crate::bounded_json(r, limits.control_bytes))
                .transpose()?
    {
        return Err(Error::invalid(
            "comparison_policy",
            "comparison config does not bind the independently selected policy and relation",
        ));
    }
    Ok(())
}

fn validate_inventory(
    forward: &StageResult<'_>,
    policy: &EvaluationPolicy<'_>,
    sources: &[&ArtifactStorage],
    frozen: &Frozen,
    schemas: &control::Schemas,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(InventoryStorage, Verdict)> {
    let inventory = report(forward, "output-inventory")?;
    let mut report_limits = *limits;
    report_limits.control_bytes = limits.report_bytes;
    let value = schema_value(&report_body(inventory, limits)?, &report_limits)?;
    schemas.check("OutputInventory", &value)?;
    let inventory: InventoryStorage = decode(
        &report_body(inventory, limits)?,
        limits,
        limits.report_bytes,
    )?;
    let actual: Vec<_> = forward
        .outputs()
        .iter()
        .filter(|a| a.kind != "report")
        .collect();
    if inventory.format != "regen.outputs/1"
        || inventory.request_id != forward.request_id
        || inventory.inverse_mode != *policy.inverse_mode
        || inventory.entries.len() != actual.len()
    {
        return Err(Error::invalid(
            "output_inventory_binding",
            "codec inventory does not bind this complete forward invocation",
        ));
    }
    for (declared, actual) in inventory.entries.iter().zip(actual) {
        let kind = match actual.kind.as_str() {
            "primary_required" => OutputEntryKind::PrimaryRequired,
            "primary_optional" => OutputEntryKind::PrimaryOptional,
            "inverse_support" => OutputEntryKind::InverseSupport,
            _ => OutputEntryKind::Report,
        };
        if declared.kind != kind || !declared.artifact.with_view(|a| actual.metadata.matches(a)) {
            return Err(Error::invalid(
                "output_inventory_binding",
                "codec inventory reordered/rebound actual outputs",
            ));
        }
    }
    let outputs: Vec<_> = forward.outputs().iter().map(|a| &a.metadata).collect();
    let reader = OutputsReader(forward.outputs());
    let mut full = false;
    let mut mechanism = if inventory.disclosure_state == OutputInventoryDisclosureState::Unknown {
        Verdict::Unknown
    } else {
        Verdict::Pass
    };
    for disclosure in &inventory.disclosures {
        crate::check_cancel(cancel)?;
        let source = disclosure.source.validate(sources)?;
        let output = disclosure.destination.span.validate(&outputs)?;
        disclosure.encoding.validate()?;
        if disclosure.purpose.is_empty()
            || disclosure
                .destination
                .json_pointer
                .as_ref()
                .is_some_and(|pointer| pointer.chars().count() > 4096)
        {
            return Err(Error::invalid(
                "payload_disclosure",
                "missing reconstruction purpose or excessive selector",
            ));
        }
        if disclosure.extent == DisclosureExtent::Full
            && (disclosure.source.start != 0 || disclosure.source.end != source.len())
        {
            return Err(Error::invalid(
                "payload_extent",
                "full disclosure does not cover full source",
            ));
        }
        if disclosure.extent == DisclosureExtent::Unknown {
            mechanism = Verdict::Unknown;
        }
        if disclosure.kind == DisclosureKind::RawSourceCopy {
            let source_span = &disclosure.source;
            let target = &disclosure.destination.span;
            if difference(
                ByteSlice::span(source, frozen, source_span),
                ByteSlice::span(output, &reader, target),
                cancel,
            )?
            .is_some()
            {
                return Err(Error::invalid(
                    "payload_contents",
                    "disclosed raw source is absent or tampered",
                ));
            }
        } else {
            // An encoding binding alone is not a decoder/content proof. Preserve
            // the exact emitted bytes and declare this mechanism unverified.
            mechanism = Verdict::Unknown;
        }
        full |= disclosure.extent == DisclosureExtent::Full;
    }
    if inventory.source_carrying_codec != full {
        return Err(Error::invalid(
            "source_carrying_codec",
            "full source carry flag contradicts emitted disclosure",
        ));
    }
    if policy.payload_disclosure_required.0
        && inventory.disclosure_state != OutputInventoryDisclosureState::Complete
    {
        mechanism = Verdict::Unknown;
    }
    Ok((inventory, mechanism))
}
struct CheckedCopy<'a> {
    source: &'a SpanStorage,
    target: &'a SpanStorage,
    output_position: usize,
}
impl CheckedCopy<'_> {
    fn key(&self) -> (&str, &str, u64) {
        (
            self.source.artifact_id(),
            self.target.artifact_id(),
            self.source.start,
        )
    }
    fn covered_by(&self, source: &SpanStorage, target: &SpanStorage) -> bool {
        source.start <= source.end
            && target.start <= target.end
            && source.owner == self.source.owner
            && target.owner == self.target.owner
            && source.start <= self.source.start
            && self.source.end <= source.end
            && target.start <= self.target.start
            && self.target.end <= target.end
            && source.end - source.start == target.end - target.start
            && self.source.start - source.start == self.target.start - target.start
            && self.source.end - source.start == self.target.end - target.start
    }
}
fn location<'a>(
    location: &LocationStorage,
    index: &UnitIndex<'a>,
) -> Result<Option<(usize, &'a UnitStorage)>> {
    let artifacts = index.artifacts();
    match location {
        LocationStorage::Known { selector, unit } => {
            selector.span.validate(artifacts)?;
            if let Some(unit) = unit {
                let (position, known) = index
                    .indexed(&unit.id)
                    .ok_or_else(|| Error::invalid("provenance_unit", "unknown provenance unit"))?;
                if known != unit {
                    return Err(Error::invalid(
                        "provenance_binding",
                        "provenance unit differs from independent extraction",
                    ));
                }
                if index.owner(known) != Some(selector.span.artifact_id())
                    || known
                        .span
                        .as_ref()
                        .is_some_and(|span| span != &selector.span)
                    || known.span.is_none()
                        && (selector.span.start != 0
                            || selector.span.end
                                != artifacts
                                    .iter()
                                    .find(|a| a.id() == selector.span.artifact_id())
                                    .unwrap()
                                    .len())
                {
                    return Err(Error::invalid(
                        "provenance_selector",
                        "selector must name the exact owned unit range, or actual full contextual range for an explicitly owned nullable unit",
                    ));
                }
                Ok(Some((position, known)))
            } else {
                Ok(None)
            }
        }
        LocationStorage::Unknown {
            artifact_id,
            reason,
        } => {
            if !artifacts.iter().any(|a| a.id() == artifact_id) || reason.is_empty() {
                return Err(Error::invalid(
                    "provenance_location",
                    "unbound unknown location",
                ));
            }
            Ok(None)
        }
    }
}
fn reconcile(
    indexes: (&UnitIndex<'_>, &UnitIndex<'_>),
    source_ledger: &UnitLedger<'_>,
    output_ledger: &UnitLedger<'_>,
    forward: &StageResult<'_>,
    forward_node: &BuildNode<'_>,
    context: &EvaluationContext<'_, '_, '_>,
    proof: &mapping::Proof,
) -> Result<(Vec<MeasurementStorage>, Vec<CoverageObservation>)> {
    let EvaluationContext {
        frozen,
        policy,
        schemas,
        cancel,
        limits,
        ..
    } = *context;
    let (source_index, output_index) = indexes;
    let sources = source_index.artifacts();
    let checked_mappings = &proof.checked;
    let authorized_losses = &proof.authorized;
    let units = &source_ledger.units;
    let dispositions_artifact = report(forward, "dispositions")?;
    let mut report_limits = *limits;
    report_limits.control_bytes = limits.report_bytes;
    let output_metadata = output_index.artifacts();
    let disposition_bytes = report_body(dispositions_artifact, limits)?;
    let record_data =
        compact::Records::decode_bytes(&disposition_bytes, &report_limits, schemas, cancel)?;
    drop(disposition_bytes);
    let resident = source_ledger
        .retained_unit_bytes()
        .saturating_add(output_ledger.retained_unit_bytes())
        .saturating_add(source_index.retained_bytes())
        .saturating_add(output_index.retained_bytes());
    let records = record_data.resolve(source_index, output_index, limits, resident)?;
    if records.len() != units.len() {
        return Err(Error::invalid(
            "disposition_count",
            "exactly one primary disposition per original unit is required",
        ));
    }
    let output_reader = OutputsReader(forward.outputs());
    let has_multiple_targets = records.iter().any(|record| record.outputs.len() > 1);
    let copy_bytes = (records.len() as u64).saturating_mul(size_of::<CheckedCopy<'_>>() as u64);
    let flag_bytes = (source_index.len() as u64)
        .saturating_mul(2)
        .saturating_add(output_index.len() as u64)
        .saturating_add(if has_multiple_targets {
            (output_index.len() * size_of::<usize>()) as u64
        } else {
            0
        });
    let retained = resident
        .saturating_add(records.retained_bytes())
        .saturating_add(copy_bytes)
        .saturating_add(flag_bytes);
    // Keep a quarter available to existing host/control work. This bounds our
    // joint metadata retention, not arbitrary compiled-provider allocations.
    if copy_bytes > limits.memory_bytes / 16
        || retained > limits.memory_bytes - limits.memory_bytes / 4
    {
        return Err(Error::limit("joint structural reconciliation storage"));
    }
    let mut seen = vec![false; source_index.len()];
    let mut preserved = vec![false; source_index.len()];
    let mut targets = if has_multiple_targets {
        vec![usize::MAX; output_index.len()]
    } else {
        Vec::new()
    };
    let mut checked_copies = Vec::with_capacity(records.len());
    for record in &records {
        crate::check_cancel(cancel)?;
        let known = record.unit;
        if seen[record.position] || record.reason.is_empty() {
            return Err(Error::invalid(
                "disposition_binding",
                "repeated/rebound source unit or missing reason",
            ));
        }
        seen[record.position] = true;
        if record.outputs.len() > 1 {
            for (position, _) in record.outputs.indexed() {
                if targets[position] == record.position {
                    return Err(Error::invalid(
                        "disposition_target",
                        "duplicate output unit",
                    ));
                }
                targets[position] = record.position;
            }
        }
        if [
            DispositionRecordDisposition::Mapped,
            DispositionRecordDisposition::Passthrough,
        ]
        .contains(&record.disposition)
            && record.outputs.is_empty()
        {
            return Err(Error::invalid(
                "disposition_target",
                "mapping requires actual output units",
            ));
        }
        if [
            DispositionRecordDisposition::Excluded,
            DispositionRecordDisposition::Consumed,
        ]
        .contains(&record.disposition)
        {
            let bound = record.policy.as_ref().ok_or_else(|| {
                Error::invalid(
                    "loss_policy",
                    "consumption/exclusion requires a selected policy",
                )
            })?;
            bound.validate()?;
            if !policy
                .equivalence
                .allowed_losses
                .iter()
                .any(|id| id.0 == bound.id())
                || !forward_node.resources.resources.iter().any(|r| {
                    r.artifact.id.0 == bound.id()
                        && r.artifact.profile.version.0 == bound.version()
                        && r.artifact.sha256.0 == bound.digest()
                })
            {
                return Err(Error::invalid(
                    "loss_policy",
                    "consumption/exclusion lacks the exact selected forward-closure loss artifact identity; selection alone is not independent authorization",
                ));
            }
        }
        if [
            DispositionRecordDisposition::Mapped,
            DispositionRecordDisposition::Passthrough,
        ]
        .contains(&record.disposition)
        {
            let mut exact = record.outputs.len() == 1;
            if let Some(source_span) = &known.span {
                let source = source_span.validate(sources)?;
                for target in &record.outputs {
                    if let Some(span) = &target.span {
                        let output = span.validate(output_metadata)?;
                        exact &= known.universe == target.universe
                            && (known.universe == Universe::SourceBytes
                                || source.profile() == output.profile());
                        exact &= difference(
                            ByteSlice::span(source, frozen, source_span),
                            ByteSlice::span(output, &output_reader, span),
                            cancel,
                        )?
                        .is_none();
                    } else {
                        exact = false;
                    }
                }
            } else {
                exact = false;
            }
            if record.disposition == DispositionRecordDisposition::Passthrough && !exact {
                return Err(Error::invalid(
                    "false_passthrough",
                    "passthrough requires actual matching ranges and source-bound context",
                ));
            }
            if record.disposition == DispositionRecordDisposition::Passthrough {
                let (output_position, target) = record
                    .outputs
                    .indexed()
                    .next()
                    .expect("exact passthrough has one output");
                checked_copies.push(CheckedCopy {
                    source: known.span.as_ref().expect("exact passthrough source span"),
                    target: target.span.as_ref().expect("exact passthrough target span"),
                    output_position,
                });
            }
            // Bytes prove only byte/trivia passthrough, never contextual syntax,
            // typed value, obligation or branch preservation.
            let byte_preserved =
                exact && [Universe::SourceBytes, Universe::LexicalTrivia].contains(&known.universe);
            if byte_preserved || checked_mappings.contains(&record.unit.id) {
                preserved[record.position] = true;
            }
        }
    }
    checked_copies.sort_unstable_by(|left, right| left.key().cmp(&right.key()));
    let provenance_artifact = report(forward, "provenance")?;
    let mut report_limits = *limits;
    report_limits.control_bytes = limits.report_bytes;
    report_limits.memory_bytes = limits
        .memory_bytes
        .checked_sub(retained)
        .ok_or_else(|| Error::limit("provenance reconciliation storage"))?;
    let provenance_bytes = report_body(provenance_artifact, limits)?;
    let provenance = control::ProvenanceRows::new(&provenance_bytes, &report_limits, schemas)?;
    if provenance.invocation() != forward.invocation.metadata.digest() {
        return Err(Error::invalid(
            "provenance_invocation",
            "provenance replayed from another exact invocation",
        ));
    }
    let mut origins = vec![false; output_index.len()];
    let mut origin_count = 0usize;
    let mut coarse_origins = BTreeSet::new();
    let expected_operation = crate::operation_json(forward_node.operation, limits.control_bytes)?;
    provenance.visit(&report_limits, schemas, cancel, |value| {
        let edge: EdgeStorage = serde_json::from_value(value)
            .map_err(|error| Error::invalid("provenance_schema", error.to_string()))?;
        if edge.reason.is_empty()
            || edge
                .operation
                .with_view(|op| crate::operation_json(op, limits.control_bytes))?
                != expected_operation
        {
            return Err(Error::invalid(
                "provenance_operation",
                "provenance does not bind selected forward operation",
            ));
        }
        let output = location(&edge.output, output_index)?;
        for source in &edge.sources {
            location(source, source_index)?;
        }
        if edge.relation == ProvenanceEdgeRelation::Generated && !edge.sources.is_empty() {
            return Err(Error::invalid(
                "generated_origin",
                "generated origin cannot hide source contributors",
            ));
        }
        if edge.relation != ProvenanceEdgeRelation::Generated && edge.sources.is_empty() {
            return Err(Error::invalid(
                "source_origin",
                "derived output has no declared contributors",
            ));
        }
        if let Some((position, _)) = output
            && !origins[position]
        {
            origins[position] = true;
            origin_count += 1;
        }
        // Containment alone never establishes origins. Join a span-only Copy
        // only to per-unit passthrough records whose actual bytes were compared
        // above, preserving artifact identity, interval width and offsets.
        if edge.relation == ProvenanceEdgeRelation::Copy
            && origin_count < output_index.len()
            && let LocationStorage::Known {
                selector: target,
                unit: None,
            } = &edge.output
        {
            for source in &edge.sources {
                if let LocationStorage::Known {
                    selector: source, ..
                } = source
                {
                    let key = (source.span.artifact_id(), target.span.artifact_id());
                    let first = checked_copies
                        .partition_point(|copy| copy.key() < (key.0, key.1, source.span.start));
                    for copy in checked_copies[first..].iter().take_while(|copy| {
                        let actual = copy.key();
                        actual.0 == key.0 && actual.1 == key.1 && actual.2 <= source.span.end
                    }) {
                        crate::check_cancel(cancel)?;
                        if !origins[copy.output_position]
                            && copy.covered_by(&source.span, &target.span)
                        {
                            origins[copy.output_position] = true;
                            origin_count += 1;
                        }
                    }
                }
            }
        }
        if let LocationStorage::Unknown { artifact_id, .. } = &edge.output {
            let owner = output_metadata
                .iter()
                .find(|owner| owner.id() == artifact_id)
                .expect("location admission already checked the exact output owner");
            coarse_origins.insert(owner.id());
        }
        Ok(())
    })?;
    if output_index.indexed_units().any(|(position, u)| {
        !origins[position]
            && !(u.span.is_none()
                && output_ledger
                    .owners
                    .get(&u.id)
                    .is_some_and(|owner| coarse_origins.contains(owner.as_str())))
    }) {
        return Err(Error::invalid(
            "output_origin",
            "output unit has no checked contributor/generated origin or explicitly coarse nullable origin",
        ));
    }
    let mut measurements = Vec::new();
    let mut coverage = Vec::new();
    for source in sources {
        for universe in &source_ledger.universes[source.id()] {
            let selected = records.iter().filter(|r| {
                r.unit.universe == *universe && source_index.owner(r.unit) == Some(source.id())
            });
            let version = selected
                .clone()
                .next()
                .map(|r| r.unit.universe_version.as_str())
                .or_else(|| {
                    source_ledger
                        .empty
                        .get(source.id())
                        .and_then(|e| e.universes.iter().find(|u| u.universe == *universe))
                        .map(|u| u.universe_version.as_str())
                })
                .ok_or_else(|| Error::missing("independently bound universe version"))?
                .to_owned();
            let mut counts = [0u64; 6];
            let mut kept = 0u64;
            let mut checked_mappings = true;
            let mut losses_checked = true;
            for record in selected {
                if record.unit.universe_version.as_str() != version {
                    return Err(Error::invalid(
                        "universe_version",
                        "mixed universe versions for one denominator",
                    ));
                }
                let weight = if *universe == Universe::SourceBytes {
                    let s = record.unit.span.as_ref().unwrap();
                    s.end - s.start
                } else {
                    1
                };
                let i = match record.disposition {
                    DispositionRecordDisposition::Mapped => 0,
                    DispositionRecordDisposition::Consumed => 1,
                    DispositionRecordDisposition::Passthrough => 2,
                    DispositionRecordDisposition::Excluded => 3,
                    DispositionRecordDisposition::Failed => 4,
                    DispositionRecordDisposition::Unknown => 5,
                };
                if matches!(
                    record.disposition,
                    DispositionRecordDisposition::Mapped
                        | DispositionRecordDisposition::Passthrough
                ) && !preserved[record.position]
                {
                    checked_mappings = false;
                }
                if matches!(
                    record.disposition,
                    DispositionRecordDisposition::Consumed | DispositionRecordDisposition::Excluded
                ) && !authorized_losses.contains(&record.unit.id)
                {
                    losses_checked = false;
                }
                counts[i] = counts[i]
                    .checked_add(weight)
                    .ok_or_else(|| Error::limit("measurement count"))?;
                if preserved[record.position] {
                    kept = kept
                        .checked_add(weight)
                        .ok_or_else(|| Error::limit("preserved count"))?;
                }
            }
            let total = counts.iter().try_fold(0u64, |n, c| {
                n.checked_add(*c)
                    .ok_or_else(|| Error::limit("measurement denominator"))
            })?;
            let needs_authorization = counts[1] > 0 || counts[3] > 0;
            // Per-unit policy rows are independent of generic mapping success.
            let complete = counts[4] == 0 && counts[5] == 0 && checked_mappings && losses_checked;
            let full = total > 0 && complete && !needs_authorization && kept == total;
            coverage.push(CoverageObservation {
                artifact: source.id().into(),
                universe: *universe,
                universe_version: version.clone(),
                accounted: true,
                complete_for_policy: complete,
                full_preservation: full,
                policy_authorization: if !needs_authorization {
                    Verdict::NotApplicable
                } else if losses_checked {
                    Verdict::Pass
                } else {
                    Verdict::Unknown
                },
            });
            measurements.push(MeasurementStorage {
                artifact: (*source).clone(),
                universe: *universe,
                universe_version: version,
                total,
                mapped: counts[0],
                consumed: counts[1],
                passthrough: counts[2],
                excluded: counts[3],
                failed: counts[4],
                unknown: counts[5],
                preserved: kept,
                verdict: if total == 0 {
                    Verdict::NotApplicable
                } else if full {
                    Verdict::Pass
                } else if counts[4] > 0 {
                    Verdict::Fail
                } else {
                    Verdict::Unknown
                },
                empty_inventory: None,
                dispositions: dispositions_artifact.metadata.clone(),
            });
        }
    }
    Ok((measurements, coverage))
}

/// A rejected experiment retains its actual failed invocation/process evidence.
/// It is not a completed assurance report or a successful qualification.
pub struct AssuranceAttempt {
    pub result: Result<AssuranceEvaluation>,
    pub rejection_evidence: Vec<AcceptedArtifact>,
    /// Native companion only; never part of the frozen AssuranceReport or
    /// evidence authority. Membership is fixed to this attempt on either result.
    pub provider_diagnostics: crate::ProviderDiagnostics,
}
pub fn evaluate_observed(
    plan: &BuildPlan<'_>,
    manifest_bytes: &[u8],
    request_id: &str,
    reader: &dyn ArtifactReader,
    registry: &ProviderRegistry<'_>,
    platform: &ExperimentPlatform<'_>,
    cancel: &dyn Cancellation,
) -> AssuranceAttempt {
    let pool = registry.diagnostics.borrow().clone();
    let start = crate::diagnostics::len(&pool);
    let mut rejection_evidence = Vec::new();
    let result = evaluate_inner(
        ExperimentRequest {
            plan,
            manifest_bytes,
            request_id,
        },
        reader,
        registry,
        platform,
        cancel,
        &mut rejection_evidence,
    );
    AssuranceAttempt {
        result,
        rejection_evidence,
        provider_diagnostics: crate::diagnostics::snapshot(&pool, start),
    }
}

/// Execute the exact precommitted stage manifest. No stage/dependency discovery
/// occurs after F. `manifest_bytes` must be the caller's actual BuildPlan bytes.
pub fn evaluate(
    plan: &BuildPlan<'_>,
    manifest_bytes: &[u8],
    request_id: &str,
    reader: &dyn ArtifactReader,
    registry: &ProviderRegistry<'_>,
    platform: &ExperimentPlatform<'_>,
    cancel: &dyn Cancellation,
) -> Result<AssuranceEvaluation> {
    evaluate_observed(
        plan,
        manifest_bytes,
        request_id,
        reader,
        registry,
        platform,
        cancel,
    )
    .result
}
struct ExperimentRequest<'scope, 'plan> {
    plan: &'scope BuildPlan<'plan>,
    manifest_bytes: &'scope [u8],
    request_id: &'scope str,
}

fn experiment_manifest_profile(
    plan: &BuildPlan<'_>,
    manifest: &serde_json::Value,
    registry: &ProviderRegistry<'_>,
) -> Result<BindingStorage> {
    let current = CommonContract::V2.binding()?;
    if let Some(mapping) = node(plan, "mapping-comparator") {
        let (_, operation) = registry.operation(mapping.id.0, mapping.operation)?;
        let accepts = |profile: &BindingStorage| {
            profile
                .with_view(|binding| crate::supports(operation.inputs, "application/json", binding))
        };
        if !accepts(&current) {
            let legacy = CommonContract::V1.binding()?;
            // The mapping operation receives the original plan bytes, not a
            // rewritten plan. Cite v1 only if the authored operation accepts
            // that exact profile and the original plan actually fits it.
            if accepts(&legacy)
                && control::Schemas::for_contract(CommonContract::V1)?
                    .check("BuildPlan", manifest)
                    .is_ok()
            {
                return Ok(legacy);
            }
        }
    }
    Ok(current)
}
fn evaluate_inner(
    request: ExperimentRequest<'_, '_>,
    reader: &dyn ArtifactReader,
    registry: &ProviderRegistry<'_>,
    platform: &ExperimentPlatform<'_>,
    cancel: &dyn Cancellation,
    rejection_evidence: &mut Vec<AcceptedArtifact>,
) -> Result<AssuranceEvaluation> {
    let ExperimentRequest {
        plan,
        manifest_bytes,
        request_id,
    } = request;
    let limits = plan.limits;
    limits.validate()?;
    crate::check_cancel(cancel)?;
    let experiment_budget = budget::Budget::new(limits)?;
    if !regen_core::valid_id(request_id)
        || !regen_core::valid_digest(platform.environment_sha256)
        || !regen_core::valid_id(platform.os)
        || !regen_core::valid_id(platform.architecture)
        || !regen_core::valid_id(platform.target)
    {
        return Err(Error::invalid(
            "experiment_identity",
            "invalid request/platform binding",
        ));
    }
    crate::validate_binding(platform.toolchain)?;
    if !regen_core::valid_digest(platform.runtime_closure.sha256.0) {
        return Err(Error::invalid(
            "platform_runtime",
            "invalid platform runtime closure",
        ));
    }
    let schemas = control::Schemas::new()?;
    let manifest_limits = Limits {
        control_bytes: regen_core::site_accounting::plan_bytes(limits),
        ..*limits
    };
    let actual_manifest = schema_value(manifest_bytes, &manifest_limits)?;
    schemas.check("BuildPlan", &actual_manifest)?;
    let typed_manifest = schema_value(
        &crate::bounded_json(plan, manifest_limits.control_bytes)?,
        &manifest_limits,
    )?;
    if actual_manifest != typed_manifest {
        return Err(Error::invalid(
            "experiment_manifest",
            "typed experiment differs from caller-supplied exact bytes",
        ));
    }
    drop(typed_manifest);
    if !plan.destinations.is_empty() {
        return Err(Error::invalid(
            "experiment_install",
            "assurance experiments cannot select installation destinations",
        ));
    }
    let mut ids = BTreeSet::new();
    for n in plan.nodes {
        let contextual = [
            "extractor-",
            "output-extractor-",
            "reconstruction-extractor-",
        ]
        .iter()
        .any(|prefix| {
            n.id.0.strip_prefix(prefix).is_some_and(|suffix| {
                suffix
                    .parse::<usize>()
                    .is_ok_and(|i| i > 0 && i.to_string() == suffix)
            })
        });
        if !ids.insert(n.id.0)
            || (!contextual
                && ![
                    "forward",
                    "extractor",
                    "inverse",
                    "comparator",
                    "oracle",
                    "mapping-comparator",
                    "output-extractor",
                    "reconstruction-extractor",
                ]
                .contains(&n.id.0))
            || n.kind != BuildNodeKind::Adapter
            || !n.depends_on.is_empty()
        {
            return Err(Error::invalid(
                "experiment_stage",
                "unknown/duplicate stage, non-adapter stage, or implicit DAG dependency",
            ));
        }
    }
    let forward_node =
        node(plan, "forward").ok_or_else(|| Error::missing("forward stage required"))?;
    let extractor_node = node(plan, "extractor")
        .ok_or_else(|| Error::missing("independently selected extractor stage required"))?;
    let mut artifacts = plan.inputs.to_vec();
    for n in plan.nodes {
        artifacts.push(n.operation.config.artifact);
        for r in n.resources.resources {
            artifacts.push(r.artifact);
        }
    }
    let frozen = Frozen::capture(
        &artifacts,
        reader,
        limits,
        cancel,
        &registry.payload_store.borrow(),
        experiment_budget,
    )?;
    let caller_cancel = cancel;
    let deadline = budget::Deadline {
        budget: &frozen.budget,
        parent: cancel,
    };
    let cancel: &dyn Cancellation = &deadline;
    let mut selected_platform = forward_node
        .resources
        .resources
        .iter()
        .filter(|r| r.artifact.role.0 == "platform");
    let platform_resource = selected_platform
        .next()
        .ok_or_else(|| Error::missing("platform must be a precommitted resource"))?
        .artifact;
    if selected_platform.next().is_some() {
        return Err(Error::invalid(
            "platform_binding",
            "duplicate platform resource",
        ));
    }
    let platform_bytes = crate::read(&frozen, platform_resource, limits.control_bytes)?;
    schemas.check("Platform", &schema_value(&platform_bytes, limits)?)?;
    let platform_storage: PlatformStorage = decode(&platform_bytes, limits, limits.control_bytes)?;
    if !platform_storage.with_view(|bound| {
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
            "platform API arguments differ from frozen platform resource",
        ));
    }
    let manifest_profile = experiment_manifest_profile(plan, &actual_manifest, registry)?;
    drop(actual_manifest);
    let manifest = bound_evidence(
        "experiment-manifest",
        "experiment-manifest",
        manifest_bytes.to_vec(),
        manifest_profile,
        &frozen.store,
    )?;
    frozen.budget.evidence(&manifest)?;
    let policy_artifact = crate::bound_policy_resource(forward_node)?;
    let policy_bytes = crate::read(&frozen, policy_artifact, limits.control_bytes)?;
    let policy_contract = CommonContract::from_binding(policy_artifact.profile)?;
    control::Schemas::for_contract(policy_contract)?
        .check("EvaluationPolicy", &schema_value(&policy_bytes, limits)?)?;
    let bound_policy =
        crate::binding::PolicyStorage::from_json(&policy_bytes, limits.control_bytes)?;
    let evaluated=registry.with_policy("forward", |selected| {
        if bound_policy.with_view(|bound| crate::policy_json(bound, limits.control_bytes))? != crate::policy_json(selected, limits.control_bytes)? { return Err(Error::invalid("evaluation_policy_binding", "registered policy differs from precommitted resource bytes")); }
        bound_policy.with_view(|policy| {
            let context = EvaluationContext { frozen: &frozen, policy, registry, schemas: &schemas, cancel, limits, request: request_id };
            let mut stages = BTreeMap::new();
            for n in plan.nodes { stages.insert(n.id.0, admit_stage(n, &frozen, registry, &schemas, limits)?); }
            if policy.isolation == EvaluationPolicyIsolation::ConfinedProcess {
                for stage in stages.values() {
                    if registry.operation(stage.node.id.0,stage.node.operation)?.0.observed.isolation != "linux-landlock-seccomp/2" { return Err(Error::new(Disposition::Unsupported,"isolation_unavailable","every selected experiment stage must use the actual selected Linux confined backend")); }
                    for validator in &stage.validators {
                        validator.with_view(|binding| if registry.operation(stage.node.id.0,binding)?.0.observed.isolation == "linux-landlock-seccomp/2" { Ok(()) } else { Err(Error::new(Disposition::Unsupported,"isolation_unavailable","selected parser is not confined by the actual Linux backend")) })?;
                    }
                }
            }
            let forward_stage = &stages["forward"];
            for stage in std::iter::once(forward_stage).chain(stages.get("inverse")) {
                for declaration in stage.declarations.iter().filter(|d|d.kind != "report") {
                    declaration.profile.with_view(|profile|crate::format_validator(&stage.validators,stage.node,&declaration.media_type,profile,registry))?;
                }
            }
            if !stages.contains_key("output-extractor") || (policy.inverse.is_some() && !stages.contains_key("reconstruction-extractor")) { return Err(Error::missing("explicit output/reconstruction extractor stages and exact input ports are required")); }
            if !exact_json(extractor_node.operation, policy.extractor, limits)? { return Err(Error::invalid("extractor_binding", "extractor stage does not identify independently selected operation")); }
            for (id, operation) in [("inverse", policy.inverse), ("comparator", policy.comparator)] {
                match (stages.get(id), operation) {
                    (Some(stage), Some(operation)) if exact_json(stage.node.operation, operation, limits)? => {},
                    (None, None) => {},
                    _ => return Err(Error::invalid("auxiliary_binding", "auxiliary stage missing, extra, or rebound from selected policy")),
                }
            }
            if let Some(comparator) = stages.get("comparator") { check_compare_config(comparator, &frozen, policy, None, limits)?; }
            if let Some(mapping)=stages.get("mapping-comparator"){check_compare_config(mapping,&frozen,policy,None,limits)?;}
            if let Some(relation) = policy.expected_relation {
                crate::validate_binding(relation.id)?;
                frozen.metadata(relation.selection_manifest.id.0)?.with_view(|a| if crate::artifact_equal(a, relation.selection_manifest) { Ok(()) } else { Err(Error::invalid("relation_selection", "relation selection manifest mismatch")) })?;
                frozen.metadata(relation.policy.artifact.id.0)?.with_view(|a| if crate::artifact_equal(a, relation.policy.artifact) { Ok(()) } else { Err(Error::invalid("relation_policy", "relation policy bytes missing")) })?;
                if !frozen.snapshot.entries.values().any(|(a,_)| a.digest() == relation.specification.sha256.0 && a.len() == relation.specification.bytes) { return Err(Error::missing("exact relation specification not supplied")); }
                match relation.oracle {
                    Oracle::V0(oracle) => {
                        let stage = stages.get("oracle").ok_or_else(|| Error::missing("selected implementation oracle stage missing"))?;
                        if !exact_json(stage.node.operation, oracle.operation, limits)? { return Err(Error::invalid("oracle_binding", "oracle implementation differs from precommitted relation")); }
                        // The operation already pins its complete descriptor,
                        // config/schema and independent invocation relation.
                        // Embedding that full relation in this config would
                        // require its own config artifact SHA-256 recursively.
                    },
                    Oracle::V1(oracle) => {
                        if stages.contains_key("oracle") { return Err(Error::invalid("oracle_binding", "unexpected implementation oracle for expected-artifacts relation")); }
                        frozen.metadata(oracle.manifest.id.0)?.with_view(|a| if crate::artifact_equal(a, oracle.manifest) { Ok(()) } else { Err(Error::invalid("oracle_manifest", "expected artifact manifest mismatch")) })?;
                        if oracle.artifacts.is_empty() { return Err(Error::invalid("oracle_inventory", "expected inventory cannot be empty")); }
                        let expected_bytes = crate::read(&frozen, oracle.manifest, limits.control_bytes)?;
                        let expected: Vec<ArtifactStorage> = decode(&expected_bytes, limits, limits.control_bytes)?;
                        if expected.len() != oracle.artifacts.len() || !expected.iter().zip(oracle.artifacts).all(|(a,b)| a.matches(b)) { return Err(Error::invalid("oracle_manifest", "expected manifest does not bind exact ordered expected inventory")); }
                        for a in oracle.artifacts { if !frozen.metadata(a.id.0)?.matches(a) { return Err(Error::invalid("oracle_artifact", "expected artifact binding differs")); } }
                    },
                }
            } else if stages.contains_key("oracle") { return Err(Error::invalid("oracle_binding", "oracle stage without preselected relation")); }
            let mut source_metadata = Vec::new();
            for port in forward_node.inputs {
                let artifact = plan.inputs.iter().find(|a| a.id.0 == port.artifact_id.0).ok_or_else(|| Error::invalid("forward_input", "forward inputs must belong to exact original inventory"))?;
                if artifact.role.0 != port.role.0 || source_metadata.iter().any(|a: &&ArtifactStorage| a.id() == artifact.id.0) { return Err(Error::invalid("forward_input", "role mismatch or repeated original artifact")); }
                source_metadata.push(frozen.metadata(artifact.id.0)?);
            }
            if source_metadata.len() != plan.inputs.len() || source_metadata.is_empty() { return Err(Error::invalid("source_inventory", "every declared original artifact must participate exactly once")); }
            let mut ledger_metadata = source_metadata.clone();
            for resource in forward_node.resources.resources.iter().filter(|r|matches!(r.kind,ResourceKind::Template|ResourceKind::Include|ResourceKind::Import|ResourceKind::Partial) || r.artifact.role.0 == "structural-source") {
                if !ledger_metadata.iter().any(|a|a.id()==resource.artifact.id.0) { ledger_metadata.push(frozen.metadata(resource.artifact.id.0)?); }
            }
            prebind_contexts("extractor",&ledger_metadata,&stages)?;
            let declared_outputs: Vec<_> = forward_stage.declarations.iter().filter(|d|d.kind!="report").collect();
            prebind_output_contexts("output-extractor",&declared_outputs,&stages)?;
            if let Some(inverse)=stages.get("inverse"){let outputs:Vec<_>=inverse.declarations.iter().filter(|d|d.kind!="report").collect();prebind_output_contexts("reconstruction-extractor",&outputs,&stages)?;}
            if let Some(mapping)=stages.get("mapping-comparator"){mapping::prebind(mapping,&ledger_metadata,&declared_outputs)?;}
            if let Some(inverse)=stages.get("inverse") {
                let codec:Vec<_>=forward_stage.declarations.iter().filter(|d| d.kind=="primary_required" || d.kind=="primary_optional" || (d.kind=="inverse_support" && *policy.inverse_mode==InverseMode::PrimaryPlusDeclaredInverseSupport)).collect();
                if inverse.node.inputs.len()!=codec.len(){return Err(Error::invalid("inverse_codec_inventory","prebound inverse must receive exactly the declared P or P+S inventory"));}
                for (index,(port,output)) in inverse.node.inputs.iter().zip(codec).enumerate() {
                    if port.artifact_id.0!=format!("codec-{index}") || port.role.0!=output.role {
                        return Err(Error::invalid("inverse_codec_policy","prebound inverse ports must be source-neutral codec ordinals with declared roles/order"));
                    }
                }
            }
            let mut schema_ids=BTreeSet::new();let mut config_schemas=Vec::new();
            for stage in stages.values(){for schema in &stage.config_schemas{if schema_ids.insert((schema.id().to_owned(),schema.version().to_owned(),schema.digest().to_owned())){config_schemas.push(schema.clone());}}}
            if config_schemas.len()>128{return Err(Error::limit("selected configuration schema inventory"));}
            let parser_calls=ledger_metadata.len()+declared_outputs.len()+stages.get("inverse").map_or(0,|s|s.declarations.iter().filter(|d|d.kind!="report").count());
            frozen.budget.reserve_calls(plan.nodes.len()as u64+parser_calls as u64)?;
            // A precommitted inverse closure may contain public schemas/config,
            // never original direct/bound-source handles or forward result resources.
            if let Some(stage) = stages.get("inverse") {
                let mut hints:Vec<Vec<u8>>=ledger_metadata.iter().map(|source|source.digest().as_bytes().to_vec()).collect();
                for source in &ledger_metadata{if let Some(name)=source.with_view(|view|view.display_name.map(|name|crate::bounded_json(&name,limits.control_bytes)).transpose())?{hints.push(name);}}
                for metadata in [crate::operation_json(stage.node.operation,limits.control_bytes)?,crate::bounded_json(policy.equivalence,limits.control_bytes)?]{
                    if hints.iter().any(|hint|metadata.windows(hint.len()).any(|window|window==hint)){return Err(Error::invalid("inverse_source_leak","inverse operation/public policy metadata contains original-only hints"));}
                }
                if stage.node.inputs.iter().any(|port|ledger_metadata.iter().any(|source|source.id()==port.artifact_id.0)){return Err(Error::invalid("inverse_source_leak","inverse codec port reuses an original source handle"));}
                for resource in stage.node.resources.resources {
                    if ledger_metadata.iter().any(|a|a.id()==resource.artifact.id.0||a.digest()==resource.artifact.sha256.0)
                        || ["evaluation-policy", "source-units", "provenance", "dispositions", "experiment-manifest"].contains(&resource.artifact.role.0)
                        || resource.artifact.display_name.is_some() { return Err(Error::invalid("inverse_source_leak", "inverse resource closure contains source/forward-only metadata or original bytes")); }
                }
                if ledger_metadata.iter().any(|a|a.id()==stage.node.operation.config.artifact.id.0||a.digest()==stage.node.operation.config.artifact.sha256.0){return Err(Error::invalid("inverse_source_leak","inverse configuration is an original source handle or copy"));}
                for artifact in std::iter::once(stage.node.operation.config.artifact).chain(stage.node.resources.resources.iter().map(|r|r.artifact)) {
                    if contains_hint(artifact,&frozen,&hints,cancel)?{return Err(Error::invalid("inverse_source_leak","inverse public context contains original-only digest/name hints"));}
                }
            }
            let source_inputs: Vec<_> = source_metadata.iter().map(|a| (*a, &frozen as &dyn ArtifactReader)).collect();
            let mut parser_evidence = Evidence::new(&frozen.budget);
            #[cfg(feature = "executable")]
            for (contract, id, bytes) in [
                (CommonContract::V1, "native-transport-schema", crate::executable::TRANSPORT_OBSERVATION_SCHEMA_BYTES),
                (CommonContract::V2, "native-transport-schema-v2", crate::executable::TRANSPORT_OBSERVATION_V2_SCHEMA_BYTES),
            ] {
                if registry.entries.iter().any(|entry| entry.executable.is_some_and(|provider| provider.contract() == contract)) {
                    let schema = bound_evidence(id, "native-transport-schema", bytes.to_vec(), contract.binding()?, &frozen.store)?;
                    frozen.budget.evidence(&schema)?;
                    parser_evidence.push(schema);
                }
            }
            let ledger_inputs:Vec<_>=ledger_metadata.iter().map(|a|(*a,&frozen as &dyn ArtifactReader)).collect();
            check_formats(forward_stage,&ledger_inputs,&context,&mut parser_evidence,"original_format_validity")?;
            let mut source_ledger=extract_population("extractor",&ledger_inputs,&stages,&context)?;
            let source_index=UnitIndex::new(source_ledger.units.iter(),source_ledger.units.len(),&source_ledger.owners,&ledger_metadata,limits)?;
            let forward = run(forward_stage, &source_inputs, &context)?;
            let (inventory, mechanism) = validate_inventory(&forward, policy, &ledger_metadata, &frozen, &schemas, limits, cancel)
                .map_err(|error| host_rejection(&forward, "forward_inventory", DiagnosticPhase::Output, &forward.invocation.metadata, error, &context))?;
            let forward_reader = OutputsReader(forward.outputs());
            let primary: Vec<_> = forward.outputs().iter().filter(|a| a.kind != "report").map(|a| (&a.metadata, &forward_reader as &dyn ArtifactReader)).collect();
            check_formats(forward_stage,&primary,&context,&mut parser_evidence,"forward_output_format_validity")?;
            let mut output_ledger=extract_population("output-extractor",&primary,&stages,&context)?;
            let output_metadata=primary.iter().map(|(artifact,_)|*artifact).collect::<Vec<_>>();
            let output_index=UnitIndex::new(output_ledger.units.iter(),output_ledger.units.len(),&output_ledger.owners,&output_metadata,limits)?;
            let mut dimensions = vec![
                DimensionStorage::new(Dimension::FormatValidity, Verdict::Pass, "independently selected strict parsers accepted actual original, primary/support and reconstructed inventories; no repaired substitution", Vec::new()),
            ];
            let mut evidence_artifacts = Evidence::new(&frozen.budget);
            evidence_artifacts.push(manifest);
            for result in std::mem::take(&mut source_ledger.results).into_iter().chain(std::mem::take(&mut output_ledger.results)){let result=result.into_completed();evidence_artifacts.push(result.invocation);evidence_artifacts.extend(result.process);evidence_artifacts.extend(result.transport);evidence_artifacts.extend(result.generation.outputs);}
            evidence_artifacts.extend(parser_evidence.take());
            for (artifact, _) in frozen.snapshot.entries.values() {
                if !ledger_metadata.iter().any(|source| source.id() == artifact.id()) && artifact.len()<=limits.control_bytes {
                    let bytes = artifact.with_view(|a| crate::read(&frozen, a, limits.control_bytes))?;
                    let retained=AcceptedArtifact { metadata: artifact.clone(), payload: crate::payload::Payload::evidence(bytes, &frozen.store)?, kind: "report".into() };
                    frozen.budget.evidence(&retained)?;evidence_artifacts.push(retained);
                }
            }
            let mut reconstruction = None;
            let mut byte_observations = Vec::new();
            let mut comparison_result = None;
            if let Some(inverse_stage) = stages.get("inverse") {
                let codec_outputs: Vec<_> = forward.outputs().iter().filter(|a| a.kind == "primary_required" || a.kind == "primary_optional" || (a.kind == "inverse_support" && *policy.inverse_mode == InverseMode::PrimaryPlusDeclaredInverseSupport)).collect();
                if inverse_stage.node.inputs.len() != codec_outputs.len() { return Err(Error::invalid("inverse_codec_inventory", "inverse must receive exactly selected P or P+S")); }
                let mut aliases = Vec::new();
                for (i, (port, output)) in inverse_stage.node.inputs.iter().zip(&codec_outputs).enumerate() {
                    if port.artifact_id.0 != format!("codec-{i}") || port.role.0 != output.metadata.role() { return Err(Error::invalid("inverse_codec_policy", "inverse port IDs must be source-neutral codec ordinals in emitted order")); }
                    aliases.push(output.metadata.with_view(|a| {
                        let id = Id(port.artifact_id.0);
                        ArtifactStorage::from_view(&ArtifactRef { id: &id, role: port.role, media_type: a.media_type, profile: a.profile, bytes: a.bytes, sha256: a.sha256, display_name: None })
                    })?);
                }
                let codec = CodecReader { aliases, outputs: codec_outputs };
                let inverse_inputs: Vec<_> = codec.aliases.iter().map(|a| (a, &codec as &dyn ArtifactReader)).collect();
                let inverse = run(inverse_stage, &inverse_inputs, &context)?;
                // Fix and validate the complete X' before any original is
                // released to the independently selected comparator.
                let inverse_reader = OutputsReader(inverse.outputs());
                let inverse_inputs: Vec<_> = inverse.outputs().iter().filter(|a| a.kind != "report").map(|a| (&a.metadata, &inverse_reader as &dyn ArtifactReader)).collect();
                check_formats(inverse_stage,&inverse_inputs,&context,&mut evidence_artifacts,"reconstruction_format_validity")?;
                let mut validation=extract_population("reconstruction-extractor",&inverse_inputs,&stages,&context)?;
                for result in std::mem::take(&mut validation.results){let result=result.into_completed();evidence_artifacts.push(result.invocation);evidence_artifacts.extend(result.process);evidence_artifacts.extend(result.transport);evidence_artifacts.extend(result.generation.outputs);}
                byte_observations = compare_bytes(&source_metadata, &frozen, inverse.outputs(), cancel)?;
                let byte_verdict = if byte_observations.iter().all(|r| r.verdict == Verdict::Pass) { Verdict::Pass } else { Verdict::Fail };
                let artifacts = source_metadata.iter().map(|a| (*a).clone()).chain(inverse.outputs().iter().filter(|a| a.kind != "report").map(|a| a.metadata.clone())).collect();
                dimensions.push(DimensionStorage::new(Dimension::HostByteRoundTrip, byte_verdict, "direct held-stream byte comparison, independent of C", artifacts));
                if let Some(comparator) = stages.get("comparator") {
                    let mut inputs = source_inputs.clone(); inputs.extend(inverse_inputs);
                    let comparison = run(comparator, &inputs, &context)?;
                    let metadata: Vec<_> = inputs.iter().map(|(a,_)| *a).collect();
                    let semantic = admit_dimension(&comparison, Dimension::SemanticRoundTrip, &metadata, None, &schemas, limits)?;
                    dimensions.push(semantic); comparison_result = Some(comparison);
                } else { dimensions.push(DimensionStorage::new(Dimension::SemanticRoundTrip, Verdict::Unsupported, "no independently selected comparator supplied; byte result remains independent", Vec::new())); }
                reconstruction = Some(inverse);
            } else {
                dimensions.push(DimensionStorage::new(Dimension::HostByteRoundTrip, Verdict::Unsupported, "selected provider has no inverse; original is never substituted", Vec::new()));
                dimensions.push(DimensionStorage::new(Dimension::SemanticRoundTrip, Verdict::Unsupported, "selected provider has no inverse", Vec::new()));
            }
            if let Some(comparison) = comparison_result { let comparison=comparison.into_completed(); evidence_artifacts.push(comparison.invocation); evidence_artifacts.extend(comparison.process); evidence_artifacts.extend(comparison.transport); evidence_artifacts.extend(comparison.generation.outputs); }
            let mut domain = DimensionStorage::new(Dimension::ForwardDomainValidation, Verdict::NotApplicable, "no forward domain relation requested", Vec::new());
            if let Some(relation) = policy.expected_relation {
                match relation.oracle {
                    Oracle::V0(_) => {
                        let mut inputs = source_inputs.clone(); inputs.extend(primary.iter().copied());
                        let oracle = run(&stages["oracle"], &inputs, &context)?;
                        let metadata: Vec<_> = inputs.iter().map(|(a,_)| *a).collect();
                        domain = admit_dimension(&oracle, Dimension::ForwardDomainValidation, &metadata, Some(relation), &schemas, limits)?;
                        let oracle=oracle.into_completed(); evidence_artifacts.push(oracle.invocation); evidence_artifacts.extend(oracle.process); evidence_artifacts.extend(oracle.transport); evidence_artifacts.extend(oracle.generation.outputs);
                    },
                    Oracle::V1(expected) => {
                        let actual: Vec<_> = forward.outputs().iter().filter(|a| a.kind == "primary_required" || a.kind == "primary_optional").collect();
                        let mut equal = actual.len() == expected.artifacts.len();
                        for (a,b) in actual.iter().zip(expected.artifacts) {
                            let expected = frozen.metadata(b.id.0)?;
                            equal &= a.metadata.role() == b.role.0 && a.metadata.media_type() == b.media_type && a.metadata.profile().with_view(|p| crate::binding_equal(p,b.profile));
                            equal &= difference(ByteSlice::whole(&a.metadata, &forward_reader), ByteSlice::whole(expected, &frozen), cancel)?.is_none();
                        }
                        domain = DimensionStorage::new(Dimension::ForwardDomainValidation, if equal { Verdict::Pass } else { Verdict::Fail }, "actual ordered primary outputs directly compared with independently prebound expected artifacts; no inverse tautology", actual.iter().map(|a| a.metadata.clone()).chain(expected.artifacts.iter().map(|a| ArtifactStorage::from_view(a)).collect::<Result<Vec<_>>>()?).collect());
                        domain.expected_relation = Some(decode(&crate::bounded_json(relation, limits.control_bytes)?, limits, limits.control_bytes)?);
                    },
                }
            }
            dimensions.push(domain);
            let mut mapping_proof=if let Some(stage)=stages.get("mapping-comparator"){mapping::verify(stage,&mapping::Inputs {sources:&ledger_inputs,outputs:&primary,source_ledger:&source_ledger,output_ledger:&output_ledger,source_index:&source_index,output_index:&output_index,forward:&forward,held:&evidence_artifacts,manifest:&evidence_artifacts[0]},&context)?}else{mapping::Proof::absent()};
            evidence_artifacts.extend(std::mem::take(&mut mapping_proof.evidence));
            let (mut measurements,coverage)=reconcile((&source_index,&output_index),&source_ledger,&output_ledger,&forward,forward_node,&context,&mapping_proof)
                .map_err(|error| host_rejection(&forward, "structural_reconciliation", DiagnosticPhase::Comparison, &forward.invocation.metadata, error, &context))?;
            for measurement in measurements.iter_mut().filter(|m|m.total==0){
                let index=ledger_metadata.iter().position(|a|a.id()==measurement.artifact.id()).ok_or_else(||Error::missing("empty denominator ownership"))?;
                let mut reason=DimensionStorage::new(Dimension::StructuralReconciliation,Verdict::NotApplicable,format!("independently parsed empty original inventory for {:?}/{}; actual source byte length {}; zero is not 100-percent preservation",measurement.universe,measurement.universe_version,measurement.artifact.len()),vec![measurement.artifact.clone()]);
                reason.evidence.extend([source_ledger.reports[index].clone(),measurement.dispositions.clone()]);
                reason.evidence.push(evidence_artifacts[0].metadata.clone());
                if let Some(empty)=source_ledger.empty.get(measurement.artifact.id()) {
                    reason.evidence.extend([empty.report.clone(),empty.invocation.clone()]);
                }
                let artifact=evidence(&format!("empty-{}",regen_core::sha256(format!("{}:{:?}",measurement.artifact.id(),measurement.universe).as_bytes())),"empty-inventory",crate::bounded_json(&reason,limits.report_bytes)?,&frozen.store)?;
                frozen.budget.evidence(&artifact)?;measurement.empty_inventory=Some(artifact.metadata.clone());evidence_artifacts.push(artifact);
            }
            dimensions.push(DimensionStorage::new(Dimension::StructuralReconciliation,Verdict::Pass,"complete original per-artifact denominators, exact dispositions and output origins reconciled; coarse nullable origins remain explicitly unknown",Vec::new()));
            let preservation_verdict = if mapping_proof.verdict == Verdict::Fail
                || measurements.iter().any(|m| m.failed > 0)
            {
                Verdict::Fail
            } else if measurements.iter().all(|m| m.total == 0) {
                Verdict::NotApplicable
            } else if measurements.iter().all(|m| matches!(m.verdict, Verdict::Pass | Verdict::NotApplicable)) {
                Verdict::Pass
            } else {
                Verdict::Unknown
            };
            let mut preservation=DimensionStorage::new(Dimension::StructuralPreservation,preservation_verdict,"byte/trivia preservation requires checked ranges; syntax/value/domain/branch preservation requires independently checked contextual C pairs; exact independently checked policy-disposition rows authorize only their bound consumed/excluded units, never preservation",Vec::new());
            if let Some(proof)=&mapping_proof.dimension{preservation.comparison_artifacts=proof.comparison_artifacts.clone();preservation.evidence.extend(proof.evidence.clone());}
            dimensions.push(preservation);evidence_artifacts.extend(frozen.budget.failures.borrow_mut().drain(..));
            let executed: Vec<_> = stages.values().map(|s| registry.operation(s.node.id.0, s.node.operation).map(|(r,_)| r.observed.isolation)).collect::<Result<_>>()?;
            let confined = policy.isolation == EvaluationPolicyIsolation::ConfinedProcess && mapping_proof.verdict!=Verdict::Unsupported && executed.iter().all(|s| *s == "linux-landlock-seccomp/2");
            dimensions.push(DimensionStorage::new(Dimension::InputIsolation, if confined { Verdict::Pass } else { Verdict::Unsupported }, if confined { "selected real Linux confined executions completed; mutable runtime/load races, preinstalled knowledge and undetected collusion remain outside the guarantee" } else if policy.isolation==EvaluationPolicyIsolation::ConfinedProcess { "a selected auxiliary operation did not establish completed Linux confinement; no stronger isolation establishment is reported" } else { "input_isolation_not_enforced: in-process separation is API discipline, not a security boundary" }, Vec::new()));
            dimensions.push(DimensionStorage::new(Dimension::DeterminismObservation, Verdict::NotRun, "one experiment is not a repeated determinism observation", Vec::new()));
            let details = evidence("host-byte-comparisons", "host-byte-comparisons", crate::bounded_json(&byte_observations, limits.report_bytes)?, &frozen.store)?;
            let coverage_details = evidence("host-source-reconciliation", "host-source-reconciliation", crate::bounded_json(&coverage, limits.report_bytes)?, &frozen.store)?;
            let mechanism_details = evidence("host-payload-disclosure", "host-payload-disclosure", crate::bounded_json(&DimensionStorage::new(Dimension::StructuralPreservation, mechanism, "source-carrying disclosures are separate from inverse-input mode; bound encoded/residual payload contents require a separately checked decoder relation", Vec::new()), limits.report_bytes)?, &frozen.store)?;
            frozen.budget.check(caller_cancel)?;
            let budget_details=evidence("host-experiment-budget","host-experiment-budget",crate::bounded_json(&DimensionStorage::new(Dimension::InputIsolation,Verdict::Unknown,frozen.budget.scope(),Vec::new()),limits.report_bytes)?,&frozen.store)?;
            for artifact in [&details,&coverage_details,&mechanism_details,&budget_details]{frozen.budget.evidence(artifact)?;}
            for dimension in &mut dimensions {
                dimension.evidence.push(evidence_artifacts[0].metadata.clone());
                if dimension.dimension == Dimension::HostByteRoundTrip { dimension.evidence.push(details.metadata.clone()); }
                if [Dimension::StructuralReconciliation, Dimension::StructuralPreservation].contains(&dimension.dimension) { dimension.evidence.push(coverage_details.metadata.clone()); }
                dimension.evidence.push(budget_details.metadata.clone());
            }
            evidence_artifacts.extend([details, coverage_details, mechanism_details,budget_details]);
            crate::check_cancel(cancel)?;
            let report_bytes = assemble_report(&ReportContents { forward: &forward, reconstruction: reconstruction.as_ref(), inventory: &inventory, dimensions: &dimensions, measurements: &measurements, confined, manifest: &evidence_artifacts[0].metadata, originals: &source_metadata, sources: &ledger_metadata, config_schemas: &config_schemas }, forward_node, platform, &context)?;
            frozen.budget.report(report_bytes.len()as u64)?;
            let mut report_limits = *limits; report_limits.control_bytes = limits.report_bytes;
            schemas.check("AssuranceReport", &schema_value(&report_bytes, &report_limits)?)?;
            let stage_evidence = std::iter::once(&forward)
                .chain(reconstruction.iter())
                .flat_map(|r| std::iter::once(&r.invocation).chain(r.process.iter()).chain(r.transport.iter()));
            let evidence_size = evidence_artifacts.iter().chain(stage_evidence).try_fold(0u64, |n,a| n.checked_add(a.metadata.len()).ok_or_else(|| Error::limit("aggregate assurance evidence")))?;
            if evidence_size.checked_add(report_bytes.len()as u64).is_none_or(|n|n>limits.report_bytes) { return Err(Error::limit("aggregate assurance evidence")); }
            let forward = forward.into_completed();
            evidence_artifacts.push(forward.invocation);
            evidence_artifacts.extend(forward.process);
            evidence_artifacts.extend(forward.transport);
            let reconstruction = reconstruction.map(|r| { let r=r.into_completed(); evidence_artifacts.push(r.invocation); evidence_artifacts.extend(r.process); evidence_artifacts.extend(r.transport); r.generation });
            Ok(AssuranceEvaluation { forward: forward.generation, reconstruction, dimensions, measurements, byte_observations, coverage, evidence: evidence_artifacts.take(), report: report_bytes })
        })
    });
    let evaluated = match frozen.budget.check(caller_cancel) {
        Ok(()) => evaluated,
        Err(error) => {
            if let Ok(evaluation) = evaluated {
                // Final deadline precedence must not drop already-admitted
                // native evidence or expose P/S as an accepted generation.
                let mut failures = frozen.budget.failures.borrow_mut();
                failures.extend(
                    evaluation
                        .evidence
                        .into_iter()
                        .filter(|a| a.kind == "report"),
                );
                failures.extend(
                    evaluation
                        .forward
                        .outputs
                        .into_iter()
                        .filter(|a| a.kind == "report"),
                );
                if let Some(reconstruction) = evaluation.reconstruction {
                    failures.extend(
                        reconstruction
                            .outputs
                            .into_iter()
                            .filter(|a| a.kind == "report"),
                    );
                }
            }
            Err(error)
        }
    };
    if evaluated.is_err() {
        rejection_evidence.extend(frozen.budget.failures.borrow_mut().drain(..));
    }
    evaluated
}

#[derive(Serialize)]
struct ReportHost<'a> {
    inputs: &'a [&'a ArtifactStorage],
    outputs: &'a InventoryStorage,
    provider_exit: Option<u64>,
    stdout_closed: bool,
    byte_comparisons: Vec<&'a DimensionStorage>,
    platform: &'a Platform<'a>,
    limits: &'a Limits,
    cancel_requested: bool,
    termination: HostObservationsTermination,
}
#[derive(Serialize)]
struct ReportProvider<'a> {
    measurements: &'a [MeasurementStorage],
    dimensions: Vec<&'a DimensionStorage>,
    provenance: &'a ArtifactStorage,
    diagnostics: [(); 0],
    assumptions: [&'a str; 1],
    losses: &'a [&'a Id<'a>],
}
#[derive(Serialize)]
struct ReportWire<'a> {
    format: &'static str,
    invocation: &'a ArtifactStorage,
    scope: &'a PerInputScope<'a>,
    forward: &'a OperationBinding<'a>,
    inverse: Option<&'a OperationBinding<'a>>,
    comparator: Option<&'a OperationBinding<'a>>,
    extractor: &'a OperationBinding<'a>,
    expected_relation: Option<&'a ExpectedRelation<'a>>,
    source_inventory: &'a [&'a ArtifactStorage],
    resources: &'a ResourceSet<'a>,
    output_inventory: &'a InventoryStorage,
    reconstruction: Vec<&'a ArtifactStorage>,
    config_schemas: &'a [BindingStorage],
    disposition: Disposition,
    host: &'a ReportHost<'a>,
    provider: &'a ReportProvider<'a>,
    independent_selection: bool,
    separately_maintained_comparator: bool,
    independent_execution: bool,
    independent_review: Option<&'a ArtifactStorage>,
}
struct ReportContents<'a> {
    forward: &'a StageResult<'a>,
    reconstruction: Option<&'a StageResult<'a>>,
    inventory: &'a InventoryStorage,
    dimensions: &'a [DimensionStorage],
    measurements: &'a [MeasurementStorage],
    confined: bool,
    manifest: &'a ArtifactStorage,
    originals: &'a [&'a ArtifactStorage],
    sources: &'a [&'a ArtifactStorage],
    config_schemas: &'a [BindingStorage],
}
fn assemble_report(
    contents: &ReportContents<'_>,
    forward_node: &BuildNode<'_>,
    platform: &ExperimentPlatform<'_>,
    context: &EvaluationContext<'_, '_, '_>,
) -> Result<Vec<u8>> {
    let ReportContents {
        forward,
        reconstruction,
        inventory,
        dimensions,
        measurements,
        confined,
        manifest,
        originals,
        sources,
        config_schemas,
    } = *contents;
    let policy = context.policy;
    let limits = context.limits;
    let os = Id(platform.os);
    let architecture = Id(platform.architecture);
    let target = Id(platform.target);
    let environment = Digest(platform.environment_sha256);
    let limitations = [
        Text(if confined {
            "Actual selected Linux input confinement does not establish absence of mutable runtime/load races, preinstalled knowledge or collusion"
        } else if policy.isolation == EvaluationPolicyIsolation::ConfinedProcess {
            "Selected auxiliary confinement was unsupported/unestablished; requested confinement has not been downgraded to trusted execution"
        } else {
            "input_isolation_not_enforced; arbitrary trusted Rust shares process memory and ambient privileges"
        }),
        Text(
            "Whole-experiment finite cooperative wall/cancellation/work/byte/count admission; CPU observation is Linux self + reaped children under sequential owned execution, with unrelated work conservatively counted and orphan use uncovered; no aggregate hostile-descendant CPU/RSS enforcement",
        ),
        Text(
            "The exact manifest binds all auxiliary closures, declarations, schemas and ownership contexts. Source inventory includes separately inventoried structural resources; ordered byte roundtrip concerns only the explicit forward-input inventory. Large authored files are held/referenced, not archived into reports",
        ),
    ];
    let limitation_refs: Vec<_> = limitations.iter().collect();
    let isolation = Isolation {
        requested: if policy.isolation == EvaluationPolicyIsolation::ConfinedProcess {
            IsolationRequested::ConfinedProcess
        } else {
            IsolationRequested::TrustedInProcess
        },
        actual: if confined {
            IsolationActual::EnforcedDeniedOriginal
        } else if policy.isolation == EvaluationPolicyIsolation::ConfinedProcess {
            IsolationActual::Unknown
        } else {
            IsolationActual::InputIsolationNotEnforced
        },
        controls: &[],
        ambient_capabilities: &[],
        limitations: &limitation_refs,
    };
    let platform = Platform {
        os: &os,
        architecture: &architecture,
        target: &target,
        toolchain: platform.toolchain,
        runtime_closure: platform.runtime_closure,
        environment_sha256: &environment,
        isolation: &isolation,
    };
    let host = ReportHost {
        inputs: originals,
        outputs: inventory,
        provider_exit: forward.provider_exit,
        stdout_closed: forward.stdout_closed,
        byte_comparisons: dimensions
            .iter()
            .filter(|d| d.dimension == Dimension::HostByteRoundTrip)
            .collect(),
        platform: &platform,
        limits,
        cancel_requested: false,
        termination: HostObservationsTermination::NotNeeded,
    };
    let provider = ReportProvider {
        measurements,
        dimensions: dimensions
            .iter()
            .filter(|d| d.dimension != Dimension::HostByteRoundTrip)
            .collect(),
        provenance: &report(forward, "provenance")?.metadata,
        diagnostics: [],
        assumptions: [
            "Trusted extractors/comparators can lie; finite independent host reconciliation is not a proof of grammar completeness or arbitrary program correctness",
        ],
        losses: policy.equivalence.allowed_losses,
    };
    manifest.with_view(|manifest_view| {
        let scope = PerInputScope {
            kind: PerInputScopeKind,
            manifest: manifest_view,
        };
        let report = ReportWire {
            format: "regen.assurance/1",
            invocation: &forward.invocation.metadata,
            scope: &scope,
            forward: forward_node.operation,
            inverse: policy.inverse,
            comparator: policy.comparator,
            extractor: policy.extractor,
            expected_relation: policy.expected_relation,
            source_inventory: sources,
            resources: forward_node.resources,
            output_inventory: inventory,
            reconstruction: reconstruction.map_or_else(Vec::new, |r| {
                r.outputs()
                    .iter()
                    .filter(|a| a.kind != "report")
                    .map(|a| &a.metadata)
                    .collect()
            }),
            config_schemas,
            disposition: Disposition::Completed,
            host: &host,
            provider: &provider,
            independent_selection: true,
            separately_maintained_comparator: false,
            independent_execution: confined,
            independent_review: None,
        };
        crate::bounded_json(&report, limits.report_bytes)
    })
}

struct DocumentAdmission<'scope, 'node> {
    node: &'scope BuildNode<'node>,
    frozen: &'scope Frozen,
    schemas: &'scope control::Schemas,
    limits: &'scope Limits,
    bindings: &'scope mut Vec<BindingStorage>,
}
fn admit_nested_documents(
    value: &serde_json::Value,
    selected_schema: Option<&serde_json::Value>,
    admission: &mut DocumentAdmission<'_, '_>,
    depth: u64,
) -> Result<()> {
    let node = admission.node;
    let frozen = admission.frozen;
    let schemas = admission.schemas;
    let limits = admission.limits;
    if depth > limits.depth {
        return Err(Error::limit("bound document depth"));
    }
    for value in schemas.bound_documents(selected_schema, value)? {
        schemas.check("BoundDocument", value)?;
        let artifact: ArtifactStorage = serde_json::from_value(value["artifact"].clone())
            .map_err(|e| Error::invalid("bound_document", e.to_string()))?;
        let binding: BindingStorage = serde_json::from_value(value["schema"].clone())
            .map_err(|e| Error::invalid("bound_document", e.to_string()))?;
        binding.validate()?;
        if !node
            .resources
            .resources
            .iter()
            .any(|r| artifact.matches(r.artifact))
        {
            return Err(Error::missing(
                "nested bound document is outside selected resource closure",
            ));
        }
        let resource = node
            .resources
            .resources
            .iter()
            .find(|r| r.kind == ResourceKind::Schema && r.artifact.sha256.0 == binding.digest())
            .ok_or_else(|| Error::missing("nested bound document offline schema unavailable"))?;
        let bytes = artifact.with_view(|a| crate::read(frozen, a, limits.control_bytes))?;
        let document = schema_value(&bytes, limits)?;
        let schema_bytes = crate::read(frozen, resource.artifact, limits.control_bytes)?;
        let supplied = if let Some(contract) = control::common_contract(binding.id())? {
            if contract.bytes() != schema_bytes || binding.version() != contract.version() {
                return Err(Error::invalid(
                    "bound_document_schema",
                    "canonical common schema identity mismatch",
                ));
            }
            control::Schemas::for_contract(contract)?.document(&document)?;
            None
        } else {
            let supplied = schema_value(&schema_bytes, limits)?;
            if supplied.get("$id").and_then(serde_json::Value::as_str) != Some(binding.id()) {
                return Err(Error::invalid(
                    "bound_document_schema",
                    "nested schema ID mismatch or shadowed canonical schema",
                ));
            }
            schemas.closed_object(&supplied)?;
            schemas.supplied(&supplied, &document, &[])?;
            Some(supplied)
        };
        admission.bindings.push(binding);
        admit_nested_documents(&document, supplied.as_ref(), admission, depth + 1)?;
    }
    Ok(())
}

/// Obtain platform metadata from the same precommitted caller resource closure,
/// not an unhashed side map. Claimed isolation is intentionally ignored.
pub fn evaluate_bound(
    plan: &BuildPlan<'_>,
    manifest_bytes: &[u8],
    request_id: &str,
    reader: &dyn ArtifactReader,
    registry: &ProviderRegistry<'_>,
    cancel: &dyn Cancellation,
) -> Result<AssuranceEvaluation> {
    evaluate_bound_observed(plan, manifest_bytes, request_id, reader, registry, cancel).result
}
/// Bound-platform variant retaining exact native rejection evidence for callers.
pub fn evaluate_bound_observed(
    plan: &BuildPlan<'_>,
    manifest_bytes: &[u8],
    request_id: &str,
    reader: &dyn ArtifactReader,
    registry: &ProviderRegistry<'_>,
    cancel: &dyn Cancellation,
) -> AssuranceAttempt {
    let selected = || -> Result<AssuranceAttempt> {
        let forward =
            node(plan, "forward").ok_or_else(|| Error::missing("forward stage required"))?;
        let mut selected = forward
            .resources
            .resources
            .iter()
            .filter(|r| r.artifact.role.0 == "platform");
        let artifact = selected
            .next()
            .ok_or_else(|| Error::missing("precommitted platform resource required"))?
            .artifact;
        if selected.next().is_some() {
            return Err(Error::invalid(
                "platform_binding",
                "exactly one platform resource required",
            ));
        }
        let bytes = crate::read(reader, artifact, plan.limits.control_bytes)?;
        control::Schemas::new()?.check("Platform", &schema_value(&bytes, plan.limits)?)?;
        let platform: PlatformStorage = decode(&bytes, plan.limits, plan.limits.control_bytes)?;
        Ok(platform.with_view(|platform| {
            evaluate_observed(
                plan,
                manifest_bytes,
                request_id,
                reader,
                registry,
                platform,
                cancel,
            )
        }))
    };
    match selected() {
        Ok(attempt) => attempt,
        Err(error) => AssuranceAttempt {
            result: Err(error),
            rejection_evidence: Vec::new(),
            provider_diagnostics: crate::ProviderDiagnostics::default(),
        },
    }
}

/// Caller-supplied native executable registration/descriptor bytes. This is
/// composition of the one existing registry, not a catalog or another loader.
#[cfg(feature = "executable")]
pub struct ExecutableSelection<'a> {
    pub registration: &'a [u8],
    pub descriptor: &'a [u8],
}
#[cfg(feature = "executable")]
pub fn with_executable_registry<T>(
    selections: &[ExecutableSelection<'_>],
    plan: &BuildPlan<'_>,
    reader: &dyn ArtifactReader,
    mut use_registry: impl FnMut(&ProviderRegistry<'_>) -> Result<T>,
) -> Result<T> {
    fn visit<T>(
        selections: &[ExecutableSelection<'_>],
        providers: &[&crate::executable::ExecutableProvider<'_>],
        limits: &Limits,
        use_providers: &mut dyn FnMut(&[&crate::executable::ExecutableProvider<'_>]) -> Result<T>,
    ) -> Result<T> {
        if let Some((selection, rest)) = selections.split_first() {
            let storage =
                crate::executable::DescriptorStorage::from_json(selection.descriptor, limits)?;
            storage.with_view(|descriptor| {
                let provider = crate::executable::ExecutableProvider::new(
                    descriptor,
                    selection.registration,
                    selection.descriptor,
                    limits,
                )?;
                let mut next = providers.to_vec();
                next.push(&provider);
                visit(rest, &next, limits, use_providers)
            })
        } else {
            use_providers(providers)
        }
    }
    if selections.is_empty() || selections.len() as u64 > plan.limits.resources {
        return Err(Error::invalid(
            "provider_selection",
            "empty or excessive executable provider selection",
        ));
    }
    let policy = crate::bound_policy_resource(
        node(plan, "forward").ok_or_else(|| Error::missing("forward stage required"))?,
    )?;
    let policy_bytes = crate::read(reader, policy, plan.limits.control_bytes)?;
    visit(selections, &[], plan.limits, &mut |providers| {
        let identities: Vec<_> = providers.iter().map(|p| p.identity()).collect();
        let mut registry = ProviderRegistry::default();
        for (provider, identity) in providers.iter().zip(&identities) {
            registry.register_executable(None, provider, identity, plan.limits)?;
        }
        registry.bind_policy_bytes("forward", &policy_bytes, plan.limits)?;
        use_registry(&registry)
    })
}

struct AdmittedConfig {
    value: serde_json::Value,
    schemas: Vec<BindingStorage>,
}
fn admit_config(
    config: &BoundDocument<'_>,
    node: &BuildNode<'_>,
    frozen: &Frozen,
    schemas: &control::Schemas,
    limits: &Limits,
) -> Result<AdmittedConfig> {
    let bytes = crate::read(frozen, config.artifact, limits.control_bytes)?;
    let value = schema_value(&bytes, limits)?;
    let resource = node
        .resources
        .resources
        .iter()
        .find(|r| r.kind == ResourceKind::Schema && r.artifact.sha256.0 == config.schema.sha256.0)
        .ok_or_else(|| Error::missing("offline configuration schema unavailable"))?;
    let bytes = crate::read(frozen, resource.artifact, limits.control_bytes)?;
    let supplied = if let Some(contract) = control::common_contract(config.schema.id.0)? {
        if bytes != contract.bytes() || config.schema.version.0 != contract.version() {
            return Err(Error::invalid(
                "schema_binding",
                "canonical common schema identity mismatch",
            ));
        }
        control::Schemas::for_contract(contract)?.document(&value)?;
        None
    } else {
        let supplied = schema_value(&bytes, limits)?;
        if supplied.get("$id").and_then(serde_json::Value::as_str) != Some(config.schema.id.0) {
            return Err(Error::invalid(
                "schema_binding",
                "supplied schema ID mismatch or shadowed canonical schema",
            ));
        }
        schemas.closed_object(&supplied)?;
        schemas.supplied(&supplied, &value, &[])?;
        Some(supplied)
    };
    let mut bindings = vec![BindingStorage::new(
        config.schema.id.0,
        config.schema.version.0,
        config.schema.sha256.0,
    )?];
    admit_nested_documents(
        &value,
        supplied.as_ref(),
        &mut DocumentAdmission {
            node,
            frozen,
            schemas,
            limits,
            bindings: &mut bindings,
        },
        0,
    )?;
    Ok(AdmittedConfig {
        value,
        schemas: bindings,
    })
}
fn check_formats(
    stage: &Stage<'_>,
    inputs: &[(&ArtifactStorage, &dyn ArtifactReader)],
    context: &EvaluationContext<'_, '_, '_>,
    evidence_artifacts: &mut Vec<AcceptedArtifact>,
    validation_stage: &'static str,
) -> Result<()> {
    let EvaluationContext {
        frozen,
        policy,
        registry,
        cancel,
        limits,
        request: request_id,
        ..
    } = *context;
    for (artifact, underlying) in inputs {
        let one = [(*artifact, *underlying)];
        let reader = StageReader {
            frozen,
            node: stage.node,
            inputs: &one,
        };
        let reader = budget::Reader {
            budget: &frozen.budget,
            inner: &reader,
        };
        let validator = artifact.profile().with_view(|profile| {
            crate::format_validator(
                &stage.validators,
                stage.node,
                artifact.media_type(),
                profile,
                registry,
            )
        })?;
        validator.with_view(|binding| {
            let registration = registry.operation(stage.node.id.0, binding)?.0;
            let effective = frozen.budget.begin(
                limits,
                stage.node.resources.resources.len() as u64 + 2,
                is_executable(registration),
            )?;
            let context = crate::FormatContext {
                reader: &reader,
                registry,
                request_id,
                limits: &effective,
                diagnostic_limits: limits,
                cancel,
                phase: if validation_stage == "original_format_validity" {
                    DiagnosticPhase::Input
                } else {
                    DiagnosticPhase::Output
                },
                stage: validation_stage,
                prepared: None,
            };
            let mut observe = |invocation: &Invocation<'_>,
                               registration: &crate::Registration<'_>,
                               disposition: Disposition,
                               reports: Vec<AcceptedArtifact>,
                               report_rejection: Option<&Error>| {
                let artifact = invocation_evidence(invocation, registration, &frozen.store)?;
                frozen.budget.evidence(&artifact)?;
                if !reports.is_empty() || report_rejection.is_some() {
                    let receipt = report_receipt(
                        &artifact.metadata,
                        disposition,
                        &reports,
                        report_rejection,
                        limits,
                        &frozen.store,
                    )?;
                    for report in reports.into_iter().chain(std::iter::once(receipt)) {
                        frozen.budget.evidence(&report)?;
                        if disposition == Disposition::Completed {
                            evidence_artifacts.push(report);
                        } else {
                            frozen.budget.failures.borrow_mut().push(report);
                        }
                    }
                }
                if disposition == Disposition::Completed {
                    evidence_artifacts.push(artifact);
                } else {
                    frozen.budget.failures.borrow_mut().push(artifact);
                }
                #[cfg(feature = "executable")]
                if let Some(provider) = registration.executable {
                    let transport = provider.transport_observation();
                    if let Some(transport) = transport.as_ref() {
                        let artifact = transport_evidence(
                            transport,
                            provider.contract(),
                            limits,
                            &frozen.store,
                        )?;
                        frozen.budget.evidence(&artifact)?;
                        if disposition == Disposition::Completed {
                            evidence_artifacts.push(artifact);
                        } else {
                            frozen.budget.failures.borrow_mut().push(artifact);
                        }
                    } else if disposition == Disposition::Completed {
                        return Err(Error::invalid(
                            "transport_observation",
                            "parser completed without actual transport observation",
                        ));
                    }
                    let observation = provider.observation();
                    let Some(observation) = observation.as_ref() else {
                        return if disposition == Disposition::Completed {
                            Err(Error::invalid(
                                "process_observation",
                                "parser completed without actual process observation",
                            ))
                        } else {
                            Ok(())
                        };
                    };
                    if disposition == Disposition::Completed
                        && policy.isolation == EvaluationPolicyIsolation::ConfinedProcess
                        && observation.isolation != "linux-landlock-seccomp/2"
                    {
                        return Err(Error::new(
                            Disposition::Unsupported,
                            "isolation_unavailable",
                            "actual parser execution lacks selected Linux controls",
                        ));
                    }
                    let bytes = crate::bounded_json(observation, limits.report_bytes)?;
                    let artifact = evidence(
                        &format!("process-{}", regen_core::sha256(&bytes)),
                        "process-observation",
                        bytes,
                        &frozen.store,
                    )?;
                    frozen.budget.evidence(&artifact)?;
                    if disposition == Disposition::Completed {
                        evidence_artifacts.push(artifact);
                    } else {
                        frozen.budget.failures.borrow_mut().push(artifact);
                    }
                }
                #[cfg(not(feature = "executable"))]
                let _ = registration;
                Ok(())
            };
            let validity = Dimension::FormatValidity;
            let dimensions = [&validity];
            let disclosure = Bool(false);
            let restricted = EvaluationPolicy {
                dimensions: &dimensions,
                equivalence: policy.equivalence,
                inverse_mode: policy.inverse_mode,
                inverse: None,
                comparator: None,
                extractor: binding,
                expected_relation: None,
                isolation: policy.isolation,
                payload_disclosure_required: &disclosure,
            };
            crate::format_check_observe(
                stage.node,
                &restricted,
                binding,
                artifact,
                &context,
                Some(&mut observe),
            )
        })?;
    }
    Ok(())
}

struct UnitLedger<'a> {
    units: UnitPopulation,
    owners: BTreeMap<String, String>,
    universes: BTreeMap<String, Vec<Universe>>,
    empty: BTreeMap<String, EmptyEvidence>,
    reports: Vec<ArtifactStorage>,
    results: Vec<StageResult<'a>>,
}
impl UnitLedger<'_> {
    fn retained_unit_bytes(&self) -> u64 {
        self.owners
            .iter()
            .fold(self.units.memory_bytes(), |bytes, (id, owner)| {
                bytes.saturating_add((id.capacity() + owner.capacity() + 128) as u64)
            })
    }
}
fn context_id(base: &str, index: usize) -> String {
    if index == 0 {
        base.into()
    } else {
        format!("{base}-{index}")
    }
}
fn prebind_contexts(
    base: &str,
    artifacts: &[&ArtifactStorage],
    stages: &BTreeMap<&str, Stage<'_>>,
) -> Result<()> {
    for (index, artifact) in artifacts.iter().enumerate() {
        let id = context_id(base, index);
        let stage = stages.get(id.as_str()).ok_or_else(|| {
            Error::missing(format!(
                "explicit per-artifact extraction context {id} required"
            ))
        })?;
        if stage.node.inputs.len() != 1
            || stage.node.inputs[0].artifact_id.0 != artifact.id()
            || stage.node.inputs[0].role.0 != artifact.role()
        {
            return Err(Error::invalid(
                "extractor_context",
                "single-artifact extraction ports differ from prebound ownership",
            ));
        }
    }
    Ok(())
}
fn prebind_output_contexts(
    base: &str,
    declarations: &[&DeclarationStorage],
    stages: &BTreeMap<&str, Stage<'_>>,
) -> Result<()> {
    for (index, declaration) in declarations.iter().enumerate() {
        let id = context_id(base, index);
        let stage = stages.get(id.as_str()).ok_or_else(|| {
            Error::missing(format!("explicit output extraction context {id} required"))
        })?;
        if stage.node.inputs.len() != 1
            || stage.node.inputs[0].artifact_id.0 != declaration.id
            || stage.node.inputs[0].role.0 != declaration.role
        {
            return Err(Error::invalid(
                "extractor_context",
                "prebound emitted artifact ownership does not match declared output inventory",
            ));
        }
    }
    Ok(())
}
fn extract_population<'a>(
    base: &str,
    inputs: &[(&ArtifactStorage, &dyn ArtifactReader)],
    stages: &BTreeMap<&str, Stage<'_>>,
    context: &EvaluationContext<'a, '_, '_>,
) -> Result<UnitLedger<'a>> {
    let limits = context.limits;
    let mut ledger = UnitLedger {
        units: UnitPopulation::new(inputs.len(), limits)?,
        owners: BTreeMap::new(),
        universes: BTreeMap::new(),
        empty: BTreeMap::new(),
        reports: Vec::new(),
        results: Vec::new(),
    };
    for (index, input) in inputs.iter().enumerate() {
        let id = context_id(base, index);
        let stage = stages
            .get(id.as_str())
            .ok_or_else(|| Error::missing("missing prebound extraction context"))?;
        let Extracted {
            units,
            memory_bytes,
            result,
            universes,
            empty,
        } = extract(stage, std::slice::from_ref(input), context)?;
        if let Some(empty) = empty {
            ledger.empty.insert(input.0.id().into(), empty);
        }
        (|| {
            if (ledger.units.len() + units.len()) as u64 > limits.units {
                return Err(Error::limit("complete source-unit inventory"));
            }
            for unit in units.iter().filter(|unit| unit.span.is_none()) {
                if ledger
                    .owners
                    .insert(unit.id.clone(), input.0.id().into())
                    .is_some()
                {
                    return Err(Error::invalid(
                        "unit_identity",
                        "unit ID repeated across independently bound artifact occurrences",
                    ));
                }
            }
            ledger.units.push(units, memory_bytes, limits)?;
            ledger
                .reports
                .push(report(&result, "source-units")?.metadata.clone());
            Ok(())
        })()
        .map_err(|error| {
            host_rejection(
                &result,
                stage.node.id.0,
                if base == "extractor" {
                    DiagnosticPhase::Input
                } else {
                    DiagnosticPhase::Output
                },
                input.0,
                error,
                context,
            )
        })?;
        ledger.universes.insert(input.0.id().into(), universes);
        ledger.results.push(result);
    }
    Ok(ledger)
}

pub(crate) fn is_executable(registration: &crate::Registration<'_>) -> bool {
    #[cfg(feature = "executable")]
    {
        registration.executable.is_some()
    }
    #[cfg(not(feature = "executable"))]
    {
        let _ = registration;
        false
    }
}

fn validate_extraction(config: &ExtractConfig, node: &BuildNode<'_>) -> Result<()> {
    if config.format != "regen.extract-config/1"
        || !config.include_unexecuted_branches
        || config.malformed_intervals != "retain_unknown"
        || config.universes.is_empty()
        || config.universes.len() > 6
        || config.universes.iter().collect::<BTreeSet<_>>().len() != config.universes.len()
        || !config
            .profile
            .with_view(|p| crate::binding_equal(p, node.operation.profile))
    {
        return Err(Error::invalid(
            "extract_config",
            "extractor config/profile differs from prebound complete extraction",
        ));
    }
    Ok(())
}

fn contains_hint(
    artifact: &ArtifactRef<'_>,
    reader: &Frozen,
    hints: &[Vec<u8>],
    cancel: &dyn Cancellation,
) -> Result<bool> {
    let overlap = hints.iter().map(Vec::len).max().unwrap_or(1) - 1;
    let mut buffer = vec![0u8; CHUNK + overlap];
    let mut offset = 0;
    let mut carry = 0;
    while offset < artifact.bytes {
        reader.budget.check(cancel)?;
        let count = CHUNK.min((artifact.bytes - offset) as usize);
        let n = reader
            .read_at(artifact, offset, &mut buffer[carry..carry + count])
            .map_err(read_error)?;
        if n == 0 || n > count {
            return Err(Error::invalid(
                "inverse_context",
                "public resource ended early or over-read",
            ));
        }
        let total = carry + n;
        if hints.iter().any(|hint| {
            buffer[..total]
                .windows(hint.len())
                .any(|window| window == hint)
        }) {
            return Ok(true);
        }
        carry = overlap.min(total);
        buffer.copy_within(total - carry..total, 0);
        offset += n as u64;
    }
    Ok(false)
}
