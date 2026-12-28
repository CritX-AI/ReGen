// SPDX-License-Identifier: Apache-2.0
//! Frozen case execution and deterministic, bounded witness inputs. Expected
//! grammar classification is always supplied independently, never guessed from
//! a mutation or from the transformation being evaluated.
use super::*;
use serde::{
    Deserialize,
    de::{DeserializeSeed, MapAccess, SeqAccess, Visitor},
};
mod activities;
mod native;
pub use activities::{
    ActivityAdmission, ActivityObservation, CASE_ACTIVITIES_SCHEMA_BYTES,
    CASE_ACTIVITIES_SCHEMA_ID, CaseActivities, NATIVE_ACTIVITY_OBSERVATION_SCHEMA_ID,
    case_activities_profile,
};
pub use native::{
    NativeActivitySelection, NativeAssertion, NativeAttempt, NativeEffect, NativeEvent,
    NativeEvidence, NativeEvidenceRef, NativeFact, NativeInteger, NativeObserver, NativeRequest,
    NativeScalar, NativeValue,
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    #[serde(rename = "path")]
    _path: serde::de::IgnoredAny,
    sha256: String,
    bytes: u64,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectedDimension {
    dimension: Dimension,
    verdict: Verdict,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    profile: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    input: Option<Fixture>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    oracle: Option<Fixture>,
    stimulus: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    expected_disposition: Option<Disposition>,
    expected_dimensions: Vec<ExpectedDimension>,
    expected: String,
    #[serde(rename = "purpose")]
    _purpose: serde::de::IgnoredAny,
    #[serde(rename = "source", deserialize_with = "regen_core::required_nullable")]
    _source: Option<serde::de::IgnoredAny>,
    result: String,
    #[serde(skip)]
    exact_sha256: String,
}
/// Every case uses the normal admitted host evaluator and supplied providers.
/// The manifest selects expectations; this entry only binds its actual inputs,
/// implementation/platform and precommitted experiment bytes.
pub struct CaseExperiment<'a> {
    pub case_id: &'a str,
    pub plan: &'a BuildPlan<'a>,
    pub manifest_bytes: &'a [u8],
    pub request_id: &'a str,
    pub reader: &'a dyn ArtifactReader,
    pub registry: &'a ProviderRegistry<'a>,
    pub platform: &'a ExperimentPlatform<'a>,
}
impl std::fmt::Debug for CaseExperiment<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaseExperiment")
            .field("case_id", &self.case_id)
            .field("request_id", &self.request_id)
            .finish_non_exhaustive()
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseObservation {
    pub case_id: String,
    pub expectation_match: Verdict,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub actual_disposition: Option<Disposition>,
    pub properties: Vec<DimensionStorage>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub report: Option<ArtifactStorage>,
    pub reason: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub validation_failure: Option<ValidationFailure>,
}
impl std::fmt::Debug for CaseObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaseObservation")
            .field("case_id", &self.case_id)
            .field("expectation_match", &self.expectation_match)
            .field("actual_disposition", &self.actual_disposition)
            .finish_non_exhaustive()
    }
}
/// Caller-owned destinations for retained evidence and streamed observations.
pub struct CaseOutput<'a> {
    pub store: &'a crate::PayloadStore,
    pub observe: &'a mut dyn FnMut(CaseObservation) -> Result<()>,
    /// Transfer each artifact before its case observation; the ID is borrowed
    /// unchanged from the frozen manifest and the caller owns the payload.
    pub evidence: &'a mut dyn FnMut(&str, AcceptedArtifact) -> Result<()>,
}
impl std::fmt::Debug for CaseOutput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaseOutput").finish_non_exhaustive()
    }
}
#[derive(Debug, Serialize)]
pub struct CorpusSummary {
    pub manifest: ArtifactStorage,
    pub required: u64,
    pub observed: u64,
    pub matched: u64,
    pub mismatched: u64,
    pub missing: u64,
    pub incomplete: u64,
    pub expectation_match: Verdict,
    pub scope: &'static str,
}
#[derive(Debug)]
pub struct CaseExecution {
    pub summary: CorpusSummary,
    observation_sha256: String,
}
// Exact ID bytes plus a conservative tree-entry allowance; this is retained
// metadata accounting, not a process-RSS or allocator measurement.
fn index_charge(id: &str) -> Result<u64> {
    (id.len() as u64)
        .checked_add(8 * size_of::<Box<str>>() as u64)
        .ok_or_else(|| Error::limit("case identity index"))
}
struct Cursor<'a> {
    artifact: &'a ArtifactRef<'a>,
    reader: &'a dyn ArtifactReader,
    offset: u64,
}
impl Read for Cursor<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let n = self
            .reader
            .read_at(self.artifact, self.offset, buffer)
            .map_err(|e| std::io::Error::other(format!("{e:?}")))?;
        self.offset += n as u64;
        Ok(n)
    }
}
type CaseHashes = BTreeMap<Box<str>, String>;
struct CasesSeed<'a, 'b> {
    run: &'a mut dyn FnMut(Case) -> Result<()>,
    failure: &'a mut Option<Error>,
    precommitted: Option<&'a mut CaseHashes>,
    limits: &'b Limits,
    schemas: &'b control::Schemas,
}
impl<'de> DeserializeSeed<'de> for CasesSeed<'_, '_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for CasesSeed<'_, '_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("frozen qualification cases")
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> std::result::Result<(), A::Error> {
        let mut count = 0;
        while let Some(raw) = seq.next_element::<Box<serde_json::value::RawValue>>()? {
            count += 1;
            if count > self.limits.units {
                return Err(serde::de::Error::custom("case count limit"));
            }
            let mut case: Case = if self.precommitted.is_some() {
                // The same immutable captured bytes already passed schema and
                // strict JSON admission. Keep only one decoded row live.
                serde_json::from_str(raw.get()).map_err(serde::de::Error::custom)?
            } else {
                let bytes = raw.get().as_bytes();
                let value = schema_value(bytes, self.limits).map_err(serde::de::Error::custom)?;
                self.schemas
                    .check("QualificationCase", &value)
                    .map_err(serde::de::Error::custom)?;
                decode(bytes, self.limits, self.limits.control_bytes)
                    .map_err(serde::de::Error::custom)?
            };
            case.exact_sha256 = if let Some(hashes) = self.precommitted.as_deref_mut() {
                hashes.remove(case.id.as_str()).ok_or_else(|| {
                    serde::de::Error::custom("case absent from immutable admission")
                })?
            } else {
                regen_core::sha256(raw.get().as_bytes())
            };
            if let Err(error) = (self.run)(case) {
                *self.failure = Some(error);
                return Err(serde::de::Error::custom("case execution stopped"));
            }
        }
        if count == 0 {
            return Err(serde::de::Error::custom("zero cases cannot qualify"));
        }
        Ok(())
    }
}
struct ManifestSeed<'a, 'b> {
    run: &'a mut dyn FnMut(Case) -> Result<()>,
    failure: &'a mut Option<Error>,
    precommitted: Option<&'a mut CaseHashes>,
    limits: &'b Limits,
    schemas: &'b control::Schemas,
}
impl<'de> DeserializeSeed<'de> for ManifestSeed<'_, '_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for ManifestSeed<'_, '_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("closed frozen case manifest")
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> std::result::Result<(), A::Error> {
        let mut keys = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !keys.insert(key.clone()) {
                return Err(serde::de::Error::custom("duplicate manifest field"));
            }
            match key.as_str() {
                "format" => {
                    if map.next_value::<String>()? != "regen.case-manifest/1" {
                        return Err(serde::de::Error::custom("case manifest format"));
                    }
                }
                "case_matching" => {
                    let text = map.next_value::<String>()?;
                    if text.is_empty() || text.len() > 65536 {
                        return Err(serde::de::Error::custom("case matching description"));
                    }
                }
                "actual_results" => {
                    let results = map.next_value::<Vec<ArtifactStorage>>()?;
                    if !results.is_empty() {
                        return Err(serde::de::Error::custom(
                            "expectations must not contain replayed actual results",
                        ));
                    }
                }
                "cases" => map.next_value_seed(CasesSeed {
                    run: &mut *self.run,
                    failure: &mut *self.failure,
                    precommitted: self.precommitted.as_deref_mut(),
                    limits: self.limits,
                    schemas: self.schemas,
                })?,
                _ => return Err(serde::de::Error::custom("unknown case manifest field")),
            }
        }
        if keys.len() != 4 {
            return Err(serde::de::Error::custom("incomplete case manifest"));
        }
        Ok(())
    }
}

fn walk_manifest(
    manifest: &ArtifactRef<'_>,
    frozen: &Frozen,
    schemas: &control::Schemas,
    limits: &Limits,
    cancel: &dyn Cancellation,
    precommitted: Option<&mut CaseHashes>,
    run: &mut dyn FnMut(Case) -> Result<()>,
) -> Result<()> {
    let deadline = budget::Deadline {
        budget: &frozen.budget,
        parent: cancel,
    };
    let exceeded = std::cell::Cell::new(false);
    // Exactly two fixed metadata traversals over the captured N-byte snapshot
    // are bounded by 2*N plus the existing wall/CPU/cancellation guards. They
    // are not provider-DAG rereads and must not consume its invocation allowance.
    let cursor = std::io::BufReader::with_capacity(
        CHUNK,
        Cursor {
            artifact: manifest,
            reader: &frozen.snapshot,
            offset: 0,
        },
    );
    let guarded = ManifestReader {
        inner: cursor,
        depth: 0,
        in_string: false,
        escaped: false,
        token_bytes: 0,
        element_bytes: 0,
        limits,
        exceeded: &exceeded,
        cancel: &deadline,
    };
    let mut failure = None;
    let mut decoder = serde_json::Deserializer::from_reader(guarded);
    let parsed = ManifestSeed {
        run,
        failure: &mut failure,
        precommitted,
        limits,
        schemas,
    }
    .deserialize(&mut decoder)
    .and_then(|()| decoder.end());
    if let Some(error) = failure {
        return Err(error);
    }
    frozen.budget.check(cancel)?;
    parsed.map_err(|e| {
        if exceeded.get() {
            Error::limit("case manifest element/depth limit")
        } else {
            Error::invalid("case_manifest", e.to_string())
        }
    })
}
/// Admit the complete immutable case population and all supplied activity
/// specifications before any provider or destination callback. Missing cases
/// remain visible; a filtered selection never changes the denominator.
/// Transfer each complete observation to `output.observe` once, in manifest order.
/// Observations are not retained by the executor. A consumer error stops the
/// stream unchanged; no successful corpus summary is returned for that prefix.
pub fn execute_case_manifest(
    manifest: &ArtifactRef<'_>,
    reader: &dyn ArtifactReader,
    experiments: &[CaseExperiment<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
    output: CaseOutput<'_>,
) -> Result<CaseExecution> {
    execute_case_manifest_with_activities(
        manifest,
        reader,
        experiments,
        &[],
        limits,
        cancel,
        output,
    )
}
/// Named AD/TA cases require a complete independently admitted activity spec;
/// absent admission remains held, even if supplied activities happen to match.
/// Observation delivery and error custody are the same as `execute_case_manifest`.
pub fn execute_case_manifest_with_activities(
    manifest: &ArtifactRef<'_>,
    reader: &dyn ArtifactReader,
    experiments: &[CaseExperiment<'_>],
    activities: &[CaseActivities<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
    output: CaseOutput<'_>,
) -> Result<CaseExecution> {
    let CaseOutput {
        store,
        observe,
        evidence,
    } = output;
    limits.validate()?;
    let frozen = Frozen::capture(
        &[manifest],
        reader,
        limits,
        cancel,
        store,
        budget::Budget::new(limits)?,
    )?;
    let caller_cancel = cancel;
    let deadline = budget::Deadline {
        budget: &frozen.budget,
        parent: cancel,
    };
    let cancel: &dyn Cancellation = &deadline;
    let schemas = control::Schemas::new()?;
    let mut entries = BTreeMap::new();
    for experiment in experiments {
        if entries.insert(experiment.case_id, experiment).is_some() {
            return Err(Error::invalid(
                "case_duplicate",
                "duplicate supplied case experiment",
            ));
        }
    }
    let mut named = BTreeMap::new();
    for selection in activities {
        if entries.contains_key(selection.case_id)
            || named.insert(selection.case_id, selection).is_some()
        {
            return Err(Error::invalid(
                "case_duplicate",
                "case must select exactly one fixture experiment or activity composition",
            ));
        }
    }
    let mut hashes = CaseHashes::new();
    let mut id_retained = 0u64;
    let mut admitted_activities = BTreeMap::new();
    let mut admit_case = |case: Case| -> Result<()> {
        frozen.budget.check(caller_cancel)?;
        id_retained = id_retained
            .checked_add(index_charge(&case.id)?)
            .and_then(|bytes| bytes.checked_add(64))
            .filter(|bytes| *bytes <= limits.memory_bytes / 8)
            .ok_or_else(|| Error::limit("case identity and digest index"))?;
        if hashes.contains_key(case.id.as_str()) {
            return Err(Error::invalid(
                "case_duplicate",
                "duplicate case ID in frozen manifest",
            ));
        }
        if case.result != "not_run"
            || case
                .expected_dimensions
                .iter()
                .map(|d| d.dimension)
                .collect::<BTreeSet<_>>()
                .len()
                != case.expected_dimensions.len()
        {
            return Err(Error::invalid(
                "case_expectation",
                "invalid or duplicate prebound expectation",
            ));
        }
        if let Some(selection) = named.get(case.id.as_str()) {
            if case.expected_disposition.is_some() {
                return Err(Error::invalid(
                    "case_activity",
                    "machine fixture expectations cannot be replaced by named activity expectations",
                ));
            }
            // Conservative retained specification/review and decoded-metadata
            // accounting, not an allocator or process-RSS measurement.
            let charge = selection
                .specification
                .bytes
                .checked_mul(16)
                .and_then(|bytes| {
                    bytes.checked_add(selection.admission.map_or(0, |a| a.review.bytes))
                })
                .and_then(|bytes| bytes.checked_add(4096))
                .ok_or_else(|| Error::limit("activity admission metadata"))?;
            id_retained = id_retained
                .checked_add(charge)
                .filter(|bytes| *bytes <= limits.memory_bytes / 8)
                .ok_or_else(|| Error::limit("complete activity admission metadata"))?;
            let admitted = activities::admit(&case, manifest, selection, limits, store, cancel)?;
            id_retained = id_retained
                .checked_add(admitted.metadata_charge)
                .filter(|bytes| *bytes <= limits.memory_bytes / 8)
                .ok_or_else(|| Error::limit("complete captured activity metadata"))?;
            admitted_activities.insert(Box::<str>::from(case.id.as_str()), admitted);
        }
        if let Some(experiment) = entries.get(case.id.as_str())
            && let Some(input) = &case.input
            && !experiment.plan.inputs.iter().any(|a| {
                a.sha256.0 == input.sha256
                    && a.bytes == input.bytes
                    && a.profile.id.0 == case.profile
            })
        {
            return Err(Error::invalid(
                "case_input",
                "experiment does not bind frozen case input/profile",
            ));
        }
        hashes.insert(Box::<str>::from(case.id.as_str()), case.exact_sha256);
        Ok(())
    };
    walk_manifest(
        manifest,
        &frozen,
        &schemas,
        limits,
        caller_cancel,
        None,
        &mut admit_case,
    )?;
    drop(admit_case);
    if entries
        .keys()
        .chain(named.keys())
        .any(|id| !hashes.contains_key(*id))
    {
        return Err(Error::invalid(
            "case_unknown",
            "supplied experiment/activity case is absent from complete manifest",
        ));
    }
    let (mut required, mut matched, mut mismatched, mut missing, mut incomplete) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut observation_hash = StreamHasher::default();
    let mut run = |case: Case| -> Result<()> {
        frozen.budget.check(caller_cancel)?;
        let mut row = CaseObservation {
            case_id: case.id.clone(),
            expectation_match: Verdict::Unknown,
            actual_disposition: None,
            properties: Vec::new(),
            report: None,
            validation_failure: None,
            reason: if case.expected_disposition.is_none() {
                format!(
                    "held: exact activity population and machine expectations are not bound by frozen case {}; stimulus: {}; required: {}",
                    case.id, case.stimulus, case.expected
                )
            } else {
                "required case has no supplied prebound experiment".into()
            },
        };
        if let Some(selection) = named.remove(case.id.as_str()) {
            let admitted = admitted_activities
                .remove(case.id.as_str())
                .ok_or_else(|| {
                    Error::invalid("activity_admission", "captured activity admission absent")
                })?;
            row = activities::execute(&case, selection, admitted, limits, store, cancel, evidence)?;
        }
        if let Some(experiment) = entries.remove(case.id.as_str()) {
            let mut oracle_consumption_held = false;
            let attempt = evaluate_observed(
                experiment.plan,
                experiment.manifest_bytes,
                experiment.request_id,
                experiment.reader,
                experiment.registry,
                experiment.platform,
                cancel,
            );
            if !attempt.rejection_evidence.is_empty() {
                // A provider-chosen Report role cannot assert host provenance.
                // Require the exact binding emitted by the host Error path too.
                let mut bound_failure = None;
                for artifact in &attempt.rejection_evidence {
                    if artifact.metadata.role() == "host-validation-failure" {
                        let body = report_body(artifact, limits)?;
                        if attempt
                            .result
                            .as_ref()
                            .err()
                            .is_some_and(|error| error.message.as_bytes() == body.as_ref())
                        {
                            bound_failure = Some(artifact);
                            break;
                        }
                    }
                }
                if let Some(failure) = bound_failure {
                    row.validation_failure = Some(decode(
                        &report_body(failure, limits)?,
                        limits,
                        limits.control_bytes,
                    )?);
                }
                for native in attempt.rejection_evidence {
                    evidence(&case.id, native)?;
                }
            }
            match attempt.result {
                Ok(evaluation) => {
                    if let Some(oracle) = &case.oracle {
                        let selected = evaluation
                            .dimensions
                            .iter()
                            .find(|dimension| {
                                dimension.dimension == Dimension::ForwardDomainValidation
                            })
                            .and_then(|dimension| dimension.expected_relation.as_ref())
                            .map(|relation| {
                                relation.with_view(|relation| match relation.oracle {
                                    Oracle::V1(expected) => Some(
                                        expected.artifacts.len() == 1
                                            && expected.artifacts[0].sha256.0 == oracle.sha256
                                            && expected.artifacts[0].bytes == oracle.bytes,
                                    ),
                                    Oracle::V0(_) => None,
                                })
                            });
                        match selected {
                            Some(Some(true)) => {}
                            Some(None) => oracle_consumption_held = true,
                            _ => {
                                return Err(Error::invalid(
                                    "case_oracle",
                                    "measured domain relation does not select the exact frozen case oracle as its expected output",
                                ));
                            }
                        }
                    }
                    let artifact = super::evidence(
                        &format!("case-report-{}", required + 1),
                        "assurance-report",
                        evaluation.report,
                        store,
                    )?;
                    for native in evaluation
                        .evidence
                        .into_iter()
                        .chain(evaluation.forward.outputs)
                    {
                        evidence(&case.id, native)?;
                    }
                    if let Some(reconstruction) = evaluation.reconstruction {
                        for native in reconstruction.outputs {
                            evidence(&case.id, native)?;
                        }
                    }
                    row.actual_disposition = Some(Disposition::Completed);
                    row.properties = evaluation.dimensions;
                    row.report = Some(artifact.metadata.clone());
                    evidence(&case.id, artifact)?;
                    row.reason="actual host report compared with predeclared case properties/disposition; not profile acceptance".into();
                }
                Err(error) => {
                    row.actual_disposition = Some(error.disposition);
                    row.reason = format!("{}: {}", error.code, error.message);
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
                        row.properties.push(DimensionStorage::new(Dimension::FormatValidity,Verdict::Fail,"host-selected strict original validation rejected the actual original artifact",row.validation_failure.as_ref().map(|failure|vec![failure.artifact.clone()]).unwrap_or_default()));
                    }
                    if [
                        Disposition::Cancelled,
                        Disposition::Timeout,
                        Disposition::LimitExceeded,
                        Disposition::ProtocolError,
                        Disposition::ProviderError,
                    ]
                    .contains(&error.disposition)
                    {
                        row.expectation_match = Verdict::Unknown;
                    }
                }
            }
            let properties_match = case.expected_dimensions.iter().all(|expected| {
                row.properties.iter().any(|actual| {
                    actual.dimension == expected.dimension && actual.verdict == expected.verdict
                })
            });
            let original_rejection = case.expected_disposition != Some(Disposition::InvalidInput)
                || case.input.is_none()
                || row.validation_failure.as_ref().is_some_and(|failure| {
                    failure.stage == "original_format_validity"
                        && failure.phase == DiagnosticPhase::Input
                });
            row.expectation_match = match case.expected_disposition {
                None => {
                    row.reason = format!(
                        "held: {} requires an exact independently prebound multi-activity specification; a single experiment cannot establish its prose requirements: {}",
                        case.id, case.expected
                    );
                    Verdict::Unknown
                }
                Some(expected) => {
                    if Some(expected) == row.actual_disposition
                        && properties_match
                        && original_rejection
                    {
                        Verdict::Pass
                    } else {
                        Verdict::Fail
                    }
                }
            };
            if oracle_consumption_held {
                row.expectation_match = Verdict::Unknown;
                row.reason="held: selected implementation oracle lacks an independently bound record that it actually consumed the frozen fixture as its expected answer; resource presence alone is insufficient".into();
            }
        }
        frozen.budget.check(caller_cancel)?;
        let available = (limits.memory_bytes / 8)
            .checked_sub(id_retained)
            .ok_or_else(|| Error::limit("case observation"))?;
        let row_bytes = crate::bounded_json(&row, limits.report_bytes.min(available / 8))?;
        required += 1;
        matched += u64::from(row.expectation_match == Verdict::Pass);
        mismatched += u64::from(row.expectation_match == Verdict::Fail);
        missing += u64::from(row.actual_disposition.is_none() && row.report.is_none());
        incomplete += u64::from(
            row.expectation_match == Verdict::Unknown
                && (row.actual_disposition.is_some() || row.report.is_some()),
        );
        observation_hash.update(&(row_bytes.len() as u64).to_be_bytes());
        observation_hash.update(&row_bytes);
        drop(row_bytes);
        observe(row)?;
        Ok(())
    };
    let parsed = walk_manifest(
        manifest,
        &frozen,
        &schemas,
        limits,
        caller_cancel,
        Some(&mut hashes),
        &mut run,
    );
    drop(run);
    parsed?;
    if !hashes.is_empty() || !admitted_activities.is_empty() {
        return Err(Error::invalid(
            "case_admission",
            "immutable case admission was not fully consumed",
        ));
    }
    let summary = CorpusSummary {
        manifest: ArtifactStorage::from_view(manifest)?,
        required,
        observed: required - missing,
        matched,
        mismatched,
        missing,
        incomplete,
        expectation_match: if required > 0 && matched == required {
            Verdict::Pass
        } else if mismatched > 0 {
            Verdict::Fail
        } else {
            Verdict::Unknown
        },
        scope: "corpus expectation matching only; grammar witness completeness, formal implementation linkage, platform qualification and domain acceptance are separate",
    };
    Ok(CaseExecution {
        summary,
        observation_sha256: observation_hash.finish(),
    })
}

/// A deterministic bounded repeat/concatenate source. A 1GiB limit witness uses
/// a fixed scratch buffer and borrowed fragments, not a 1GiB allocation.
pub struct RepeatedWitness<'a> {
    pub prefix: &'a [u8],
    pub repeated: &'a [u8],
    pub repetitions: u64,
    pub suffix: &'a [u8],
}
impl std::fmt::Debug for RepeatedWitness<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RepeatedWitness")
            .field("repetitions", &self.repetitions)
            .field("repeated_bytes", &self.repeated.len())
            .finish_non_exhaustive()
    }
}
impl RepeatedWitness<'_> {
    pub fn len(&self) -> Result<u64> {
        (self.repeated.len() as u64)
            .checked_mul(self.repetitions)
            .and_then(|n| n.checked_add(self.prefix.len() as u64))
            .and_then(|n| n.checked_add(self.suffix.len() as u64))
            .ok_or_else(|| Error::limit("witness length"))
    }
    pub fn is_empty(&self) -> Result<bool> {
        self.len().map(|bytes| bytes == 0)
    }
    pub fn stream(&self, sink: &mut dyn Write, cancel: &dyn Cancellation) -> Result<String> {
        if self.repeated.is_empty() && self.repetitions > 0 {
            return Err(Error::invalid("witness_repeat", "empty repeated fragment"));
        }
        self.len()?;
        let mut hasher = StreamHasher::default();
        let mut emit = |bytes: &[u8]| -> Result<()> {
            for chunk in bytes.chunks(CHUNK) {
                crate::check_cancel(cancel)?;
                sink.write_all(chunk).map_err(io_error)?;
                hasher.update(chunk);
            }
            Ok(())
        };
        emit(self.prefix)?;
        for _ in 0..self.repetitions {
            emit(self.repeated)?;
        }
        emit(self.suffix)?;
        Ok(hasher.finish())
    }
}
pub fn limit_boundaries(limit: u64) -> Result<[u64; 3]> {
    Ok([
        limit
            .checked_sub(1)
            .ok_or_else(|| Error::invalid("limit_boundary", "zero limit"))?,
        limit,
        limit
            .checked_add(1)
            .ok_or_else(|| Error::limit("limit boundary overflow"))?,
    ])
}
/// Include every multibyte UTF8, CRLF, escape and delimiter cut. Returned cut
/// identities do not classify a mutation as syntactically invalid.
pub fn sensitive_chunk_cuts(bytes: &[u8], maximum: u64) -> Result<Vec<u64>> {
    let mut cuts = BTreeSet::from([0, bytes.len() as u64]);
    if !bytes.is_empty() {
        cuts.extend([1, bytes.len() as u64 - 1]);
    }
    for (i, byte) in bytes.iter().enumerate() {
        if byte & 0x80 != 0 || *byte == b'\\' || b"\r\n{}[](),:;\"'<>%+-=".contains(byte) {
            cuts.insert(i as u64);
            cuts.insert(i as u64 + 1);
            if *byte == b'\\' {
                for end in i + 1..=(i + 6).min(bytes.len()) {
                    cuts.insert(end as u64);
                }
            }
        }
        if cuts.len() as u64 > maximum {
            return Err(Error::limit("sensitive chunk cuts"));
        }
    }
    Ok(cuts.into_iter().collect())
}
// Descriptive fields are already checked by the exact WitnessManifest schema
// and retained in its byte binding; enumeration need not allocate them again.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Family {
    family_id: String,
    #[serde(rename = "selector")]
    _selector: serde::de::IgnoredAny,
    #[serde(rename = "ordering")]
    _ordering: serde::de::IgnoredAny,
    #[serde(rename = "selection")]
    _selection: serde::de::IgnoredAny,
    #[serde(rename = "absence")]
    _absence: serde::de::IgnoredAny,
    #[serde(rename = "expected")]
    _expected: serde::de::IgnoredAny,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WitnessUniverse {
    id: String,
    applicability: String,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WitnessProfile {
    id: String,
    operations: Vec<String>,
    universes: Vec<WitnessUniverse>,
    families: Vec<Family>,
    case_classes: Vec<String>,
    #[serde(rename = "oracle_requirement")]
    _oracle_requirement: serde::de::IgnoredAny,
    #[serde(rename = "implementation_status")]
    _implementation_status: serde::de::IgnoredAny,
    #[serde(rename = "candidate_sources")]
    _candidate_sources: serde::de::IgnoredAny,
    #[serde(rename = "candidate_case_ids")]
    _candidate_case_ids: serde::de::IgnoredAny,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WitnessManifest {
    profiles: Vec<WitnessProfile>,
    #[serde(rename = "format")]
    _format: serde::de::IgnoredAny,
    #[serde(rename = "class_rules")]
    _class_rules: serde::de::IgnoredAny,
    #[serde(rename = "operation_rules")]
    _operation_rules: serde::de::IgnoredAny,
    #[serde(rename = "product_rule")]
    _product_rule: serde::de::IgnoredAny,
    #[serde(rename = "generation_bounds")]
    _generation_bounds: serde::de::IgnoredAny,
    #[serde(rename = "independence")]
    _independence: serde::de::IgnoredAny,
    #[serde(rename = "execution_results")]
    _execution_results: serde::de::IgnoredAny,
}
#[derive(Debug, Serialize)]
pub struct WitnessCell<'a> {
    pub id: String,
    pub profile: &'a str,
    pub family: &'a str,
    pub operation: &'a str,
    pub universe: &'a str,
    pub case_class: &'a str,
    pub applicability: &'a str,
    pub reason: &'a str,
}
/// Enumerate the exact required Cartesian population. This is an inventory,
/// never classified witnesses, execution evidence or a coverage pass.
pub fn witness_population(
    specification: &[u8],
    binding: &ArtifactRef<'_>,
    limits: &Limits,
    mut emit: impl FnMut(&WitnessCell<'_>) -> Result<()>,
) -> Result<u64> {
    ArtifactStorage::from_view(binding)?.verify(specification)?;
    let mut metadata_limits = *limits;
    metadata_limits.control_bytes = limits.report_bytes;
    let value = schema_value(specification, &metadata_limits)?;
    control::Schemas::new()?.check("WitnessManifest", &value)?;
    // These fixed-size catalogs identify rules by ID, not by their prose.
    // Schema array cardinality alone does not exclude a duplicate/missing ID.
    for field in ["class_rules", "operation_rules"] {
        let rows = value[field]
            .as_array()
            .ok_or_else(|| Error::invalid("witness_rules", "rule catalog must be an array"))?;
        for (index, row) in rows.iter().enumerate() {
            if rows[..index]
                .iter()
                .any(|previous| previous["id"] == row["id"])
            {
                return Err(Error::invalid(
                    "witness_rule_identity",
                    format!("duplicate identity in {field}"),
                ));
            }
        }
    }
    drop(value);
    let manifest: WitnessManifest = decode(specification, limits, limits.report_bytes)?;
    let mut count = 0u64;
    let mut profiles = BTreeSet::new();
    for profile in &manifest.profiles {
        if !profiles.insert(&profile.id) {
            return Err(Error::invalid(
                "witness_profile",
                "duplicate profile identity",
            ));
        }
        for (index, universe) in profile.universes.iter().enumerate() {
            if profile.universes[..index]
                .iter()
                .any(|previous| previous.id == universe.id)
            {
                return Err(Error::invalid(
                    "witness_universe",
                    "duplicate universe identity",
                ));
            }
        }
        let mut families = BTreeSet::new();
        for family in &profile.families {
            if !families.insert(&family.family_id) {
                return Err(Error::invalid(
                    "witness_family",
                    "duplicate family identity",
                ));
            }
            for operation in &profile.operations {
                for universe in &profile.universes {
                    for class in &profile.case_classes {
                        count = count
                            .checked_add(1)
                            .ok_or_else(|| Error::limit("witness population"))?;
                        if count > limits.units {
                            return Err(Error::limit("witness population"));
                        }
                        let id = regen_core::sha256(
                            format!(
                                "{}\0{}\0{}\0{}\0{}",
                                profile.id, family.family_id, operation, universe.id, class
                            )
                            .as_bytes(),
                        );
                        emit(&WitnessCell {
                            id,
                            profile: &profile.id,
                            family: &family.family_id,
                            operation,
                            universe: &universe.id,
                            case_class: class,
                            applicability: &universe.applicability,
                            reason: &universe.reason,
                        })?;
                    }
                }
            }
        }
    }
    Ok(count)
}

/// One independently located lexical occurrence. Classification and expected
/// acceptance are not derived from token mutation.
#[derive(Debug)]
pub struct LexicalSite {
    pub start: u64,
    pub end: u64,
    pub occurrence: u64,
}
pub struct SplicedWitness<'a> {
    pub source: &'a [u8],
    pub start: u64,
    pub end: u64,
    pub replacement: &'a [u8],
}
impl std::fmt::Debug for SplicedWitness<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SplicedWitness")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("replacement_bytes", &self.replacement.len())
            .finish_non_exhaustive()
    }
}
impl SplicedWitness<'_> {
    pub fn stream(&self, sink: &mut dyn Write, cancel: &dyn Cancellation) -> Result<String> {
        let start = usize::try_from(self.start).map_err(|_| Error::limit("mutation offset"))?;
        let end = usize::try_from(self.end).map_err(|_| Error::limit("mutation offset"))?;
        if start > end || end > self.source.len() {
            return Err(Error::invalid(
                "mutation_span",
                "mutation lies outside source",
            ));
        }
        RepeatedWitness {
            prefix: &self.source[..start],
            repeated: self.replacement,
            repetitions: u64::from(!self.replacement.is_empty()),
            suffix: &self.source[end..],
        }
        .stream(sink, cancel)
    }
}
struct DigestWriter;
impl Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
/// Deterministic frozen negative/recovery operator: first-scalar deletion and
/// replacements, plus truncation at both token boundaries. Exact duplicates
/// are removed. Every emitted candidate still needs an independent prebound
/// grammar classification; NUL or a deleted closer is not assumed invalid.
pub fn token_mutations(
    source: &[u8],
    sites: &[LexicalSite],
    limits: &Limits,
    cancel: &dyn Cancellation,
    mut emit: impl FnMut(u64, &str, &SplicedWitness<'_>) -> Result<()>,
) -> Result<u64> {
    let mut seen = BTreeSet::new();
    let mut count = 0u64;
    for site in sites {
        crate::check_cancel(cancel)?;
        let start = usize::try_from(site.start).map_err(|_| Error::limit("token offset"))?;
        let end = usize::try_from(site.end).map_err(|_| Error::limit("token offset"))?;
        if start >= end || end > source.len() {
            return Err(Error::invalid(
                "token_span",
                "token mutation needs a nonempty original occurrence",
            ));
        }
        let token = std::str::from_utf8(&source[start..end]).map_err(|_| {
            Error::invalid(
                "token_utf8",
                "token boundaries do not identify valid scalar text",
            )
        })?;
        let scalar = token.chars().next().unwrap().len_utf8() as u64;
        let replacements: [&[u8]; 7] = [b"", b"\0", b" ", b"\"", b"'", b":", b"}"];
        for replacement in replacements {
            let witness = SplicedWitness {
                source,
                start: site.start,
                end: site.start + scalar,
                replacement,
            };
            let digest = witness.stream(&mut DigestWriter, cancel)?;
            if seen.insert(digest.clone()) {
                count += 1;
                if count > limits.units || count.saturating_mul(128) > limits.memory_bytes / 16 {
                    return Err(Error::limit("mutation identity population"));
                }
                emit(site.occurrence, &digest, &witness)?;
            }
        }
        for offset in [site.start, site.end] {
            let witness = SplicedWitness {
                source,
                start: offset,
                end: source.len() as u64,
                replacement: b"",
            };
            let digest = witness.stream(&mut DigestWriter, cancel)?;
            if seen.insert(digest.clone()) {
                count += 1;
                if count > limits.units || count.saturating_mul(128) > limits.memory_bytes / 16 {
                    return Err(Error::limit("mutation identity population"));
                }
                emit(site.occurrence, &digest, &witness)?;
            }
        }
    }
    Ok(count)
}
#[derive(Debug, Serialize)]
pub struct WitnessCoverage {
    pub specification: ArtifactStorage,
    pub cases: ArtifactStorage,
    pub required_cells: u64,
    pub observed_cells: u64,
    pub missing_cells: u64,
    pub mismatched_cells: u64,
    pub incomplete_cells: u64,
    pub expectation_match: Verdict,
    pub scope: &'static str,
}
/// Join generated case IDs of form CELL_SHA256-OCCURRENCE to the exact required
/// Cartesian population. All occurrences supplied for a cell must match.
/// A cell count does not establish the independent classifier's exhaustiveness
/// across grammar alternatives/contexts/lexical transitions.
/// Replay the complete observation stream in its original order. Its canonical,
/// length-framed digest must match the executor; filtering/reordering rows cannot
/// hide an occurrence. Only an aggregate verdict per cell is retained.
pub fn reconcile_witness_population(
    specification: &[u8],
    binding: &ArtifactRef<'_>,
    execution: &CaseExecution,
    limits: &Limits,
    observations: impl IntoIterator<Item = Result<CaseObservation>>,
) -> Result<WitnessCoverage> {
    limits.validate()?;
    let mut groups = BTreeMap::<Box<str>, Verdict>::new();
    let mut retained = 0u64;
    let mut count = 0u64;
    let mut observation_hash = StreamHasher::default();
    for row in observations {
        let row = row?;
        count += 1;
        if count > execution.summary.required || count > limits.units {
            return Err(Error::invalid(
                "witness_observation_binding",
                "observation stream cardinality differs",
            ));
        }
        let bytes = crate::bounded_json(&row, limits.report_bytes.min(limits.memory_bytes / 64))?;
        observation_hash.update(&(bytes.len() as u64).to_be_bytes());
        observation_hash.update(&bytes);
        let cell = row.case_id.get(..64).ok_or_else(|| {
            Error::invalid(
                "witness_case_id",
                "generated case ID omits required cell digest",
            )
        })?;
        if !regen_core::valid_digest(cell)
            || row.case_id.as_bytes().get(64) != Some(&b'-')
            || row.case_id.len() == 65
        {
            return Err(Error::invalid(
                "witness_case_id",
                "generated case ID requires an independent occurrence suffix",
            ));
        }
        if let Some(verdict) = groups.get_mut(cell) {
            if row.expectation_match == Verdict::Fail {
                *verdict = Verdict::Fail;
            } else if *verdict != Verdict::Fail && row.expectation_match != Verdict::Pass {
                *verdict = Verdict::Unknown;
            }
        } else {
            retained = retained
                .checked_add(index_charge(cell)?)
                .and_then(|bytes| bytes.checked_add(size_of::<Verdict>() as u64))
                .filter(|bytes| *bytes <= limits.memory_bytes / 8)
                .ok_or_else(|| Error::limit("witness observation index"))?;
            groups.insert(Box::<str>::from(cell), row.expectation_match);
        }
    }
    if count != execution.summary.required
        || observation_hash.finish() != execution.observation_sha256
    {
        return Err(Error::invalid(
            "witness_observation_binding",
            "complete ordered observation stream differs",
        ));
    }
    let mut missing = 0;
    let mut mismatched = 0;
    let mut incomplete = 0;
    let mut observed = 0;
    let required = witness_population(specification, binding, limits, |cell| {
        if let Some(verdict) = groups.remove(cell.id.as_str()) {
            observed += 1;
            if verdict == Verdict::Fail {
                mismatched += 1;
            } else if verdict != Verdict::Pass {
                incomplete += 1;
            }
        } else {
            missing += 1;
        }
        Ok(())
    })?;
    if !groups.is_empty() {
        return Err(Error::invalid(
            "witness_unknown_cell",
            "observed generated case names a cell absent from selected specification",
        ));
    }
    Ok(WitnessCoverage {
        specification: ArtifactStorage::from_view(binding)?,
        cases: execution.summary.manifest.clone(),
        required_cells: required,
        observed_cells: observed,
        missing_cells: missing,
        mismatched_cells: mismatched,
        incomplete_cells: incomplete,
        expectation_match: if required > 0 && missing == 0 && mismatched == 0 && incomplete == 0 {
            Verdict::Pass
        } else if mismatched > 0 {
            Verdict::Fail
        } else {
            Verdict::Unknown
        },
        scope: "finite cell expectation matching only; classified per-alternative/context/lexical-transition witness completeness, hostile comparator challenges and native platform qualification require separate evidence",
    })
}

/// Guard serde's streaming buffer before a malicious single element/string can
/// allocate the entire corpus. The corpus itself is never a control-sized Vec.
struct ManifestReader<'a, R> {
    inner: R,
    depth: u64,
    in_string: bool,
    escaped: bool,
    token_bytes: u64,
    element_bytes: u64,
    limits: &'a Limits,
    exceeded: &'a std::cell::Cell<bool>,
    cancel: &'a dyn Cancellation,
}
impl<R: Read> Read for ManifestReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(std::io::Error::other("cancelled"));
        }
        let n = self.inner.read(buffer)?;
        for &byte in &buffer[..n] {
            if self.depth >= 3 {
                self.element_bytes += 1;
            }
            if self.in_string {
                self.token_bytes += 1;
                if self.escaped {
                    self.escaped = false;
                } else if byte == b'\\' {
                    self.escaped = true;
                } else if byte == b'"' {
                    self.in_string = false;
                }
            } else {
                match byte {
                    b'"' => {
                        self.in_string = true;
                        self.token_bytes = 0;
                    }
                    b'{' | b'[' => {
                        self.depth += 1;
                        if self.depth == 3 {
                            self.element_bytes = 1;
                        }
                    }
                    b'}' | b']' => {
                        self.depth = self.depth.saturating_sub(1);
                        if self.depth < 3 {
                            self.element_bytes = 0;
                        }
                    }
                    _ => (),
                }
            }
            if self.depth > self.limits.depth
                || self.token_bytes > self.limits.control_bytes
                || self.element_bytes > self.limits.control_bytes
            {
                self.exceeded.set(true);
                return Err(std::io::Error::other("bounded case element/depth exceeded"));
            }
        }
        Ok(n)
    }
}
