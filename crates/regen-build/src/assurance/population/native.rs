// SPDX-License-Identifier: Apache-2.0
//! Host-only finite observations. These bindings establish coherence, not host truth.
use super::*;

pub struct NativeActivitySelection<'a> {
    pub activity_id: &'a str,
    pub observer: &'a ArtifactRef<'a>,
    pub observe: &'a dyn NativeObserver,
}
impl std::fmt::Debug for NativeActivitySelection<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeActivitySelection")
            .field("activity_id", &self.activity_id)
            .field("observer", &self.observer)
            .finish_non_exhaustive()
    }
}
/// Explicit caller code, invoked on the current thread. No metadata resolution.
pub trait NativeObserver {
    fn observe(
        &self,
        request: NativeRequest<'_>,
        assurance: Option<&AssuranceAttempt>,
        cancel: &dyn Cancellation,
    ) -> Result<NativeAttempt>;
}
/// Only admitted actual inputs are exposed; expected answers are not observer inputs.
pub struct NativeRequest<'a> {
    pub request: &'a ArtifactStorage,
    pub request_id: &'a str,
    pub subjects: &'a [ArtifactStorage],
    pub inputs: &'a [ArtifactStorage],
    pub reader: &'a dyn ArtifactReader,
}
impl std::fmt::Debug for NativeRequest<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeRequest")
            .field("request_id", &self.request_id)
            .field("subjects", &self.subjects.len())
            .field("inputs", &self.inputs.len())
            .finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub struct NativeAttempt {
    pub request: ArtifactStorage,
    pub request_id: String,
    pub observer: ArtifactStorage,
    pub subjects: Vec<ArtifactStorage>,
    pub runtime: ArtifactStorage,
    pub disposition: Option<Disposition>,
    pub phase: Option<DiagnosticPhase>,
    pub facts: Vec<NativeFact>,
    pub evidence: Vec<NativeEvidence>,
}
pub struct NativeEvidence {
    pub stage: String,
    pub occurrence: String,
    pub artifact: AcceptedArtifact,
}
impl std::fmt::Debug for NativeEvidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeEvidence")
            .field("stage", &self.stage)
            .field("occurrence", &self.occurrence)
            .finish_non_exhaustive()
    }
}
impl Serialize for NativeEvidence {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Metadata<'a> {
            stage: &'a str,
            occurrence: &'a str,
            artifact: &'a ArtifactStorage,
        }
        Metadata {
            stage: &self.stage,
            occurrence: &self.occurrence,
            artifact: &self.artifact.metadata,
        }
        .serialize(serializer)
    }
}
impl NativeEvidence {
    /// Capture and verify actual host bytes into the selected payload custody.
    pub fn capture(
        stage: &str,
        occurrence: &str,
        metadata: ArtifactStorage,
        reader: &dyn ArtifactReader,
        store: &crate::PayloadStore,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        limits.validate()?;
        id(stage, limits)?;
        id(occurrence, limits)?;
        crate::bounded_json(
            &metadata,
            limits.control_bytes.min(limits.memory_bytes / 64),
        )?;
        if metadata.len() > limits.output_bytes {
            return Err(Error::limit("native evidence payload"));
        }
        let payload =
            metadata.with_view(|binding| store.capture(reader, binding, limits, cancel))?;
        Ok(Self {
            stage: stage.into(),
            occurrence: occurrence.into(),
            artifact: AcceptedArtifact {
                metadata,
                payload,
                kind: "report".into(),
            },
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeEvidenceRef {
    pub stage: String,
    pub occurrence: String,
    pub artifact: ArtifactStorage,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFact {
    pub id: String,
    pub source: NativeEvidenceRef,
    pub value: NativeValue,
}
/// Every native wire counter fits exactly; comparisons never pass through f64.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum NativeInteger {
    Signed(i64),
    Unsigned(u64),
}
impl NativeInteger {
    pub fn as_i128(self) -> i128 {
        match self {
            Self::Signed(n) => i128::from(n),
            Self::Unsigned(n) => i128::from(n),
        }
    }
}
impl From<i64> for NativeInteger {
    fn from(n: i64) -> Self {
        Self::Signed(n)
    }
}
impl From<u64> for NativeInteger {
    fn from(n: u64) -> Self {
        Self::Unsigned(n)
    }
}
impl PartialEq for NativeInteger {
    fn eq(&self, other: &Self) -> bool {
        self.as_i128() == other.as_i128()
    }
}
impl Eq for NativeInteger {}
impl PartialOrd for NativeInteger {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NativeInteger {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_i128().cmp(&other.as_i128())
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum NativeScalar {
    Boolean(bool),
    Text(String),
    Integer(NativeInteger),
}
impl std::fmt::Debug for NativeScalar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Boolean(_) => "Boolean(..)",
            Self::Text(_) => "Text(..)",
            Self::Integer(_) => "Integer(..)",
        })
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum NativeValue {
    Scalar {
        value: NativeScalar,
    },
    Integer {
        value: NativeInteger,
    },
    Artifact {
        artifact: ArtifactStorage,
    },
    Inventory {
        artifacts: Vec<ArtifactStorage>,
    },
    Bytes {
        artifact: ArtifactStorage,
    },
    Events {
        clock: String,
        complete: bool,
        events: Vec<NativeEvent>,
    },
    Effects {
        complete: bool,
        effects: Vec<NativeEffect>,
    },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeEvent {
    pub id: String,
    pub tick: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeEffect {
    Read,
    Write,
    Network,
    Execute,
    Environment,
    Descriptor,
    Install,
    Register,
    Download,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NativeAssertion {
    ValueEquals {
        fact: String,
        expected: NativeScalar,
    },
    IntegerRange {
        fact: String,
        minimum: NativeInteger,
        maximum: NativeInteger,
    },
    ArtifactEquals {
        fact: String,
        expected: ArtifactStorage,
    },
    InventoryEquals {
        fact: String,
        expected: Vec<ArtifactStorage>,
    },
    BytesEqual {
        fact: String,
        oracle: ArtifactStorage,
    },
    EventOrder {
        fact: String,
        clock: String,
        before: String,
        after: String,
        maximum_elapsed: u64,
    },
    ForbiddenEffects {
        fact: String,
        forbidden: Vec<NativeEffect>,
    },
}
fn invalid(message: &'static str) -> Error {
    Error::invalid("native_observation", message)
}
fn identity(a: &ArtifactStorage, b: &ArtifactStorage) -> bool {
    b.with_view(|b| a.matches(b))
}
fn identities(a: &[ArtifactStorage], b: &[ArtifactStorage]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| identity(a, b))
}
fn id(value: &str, limits: &Limits) -> Result<()> {
    if !regen_core::valid_id(value) {
        return Err(invalid("invalid native identifier"));
    }
    if value.len() as u64 > limits.control_bytes.min(limits.memory_bytes / 64) {
        return Err(Error::limit("native identifier"));
    }
    Ok(())
}
pub(super) fn admit_assertions(
    assertions: &[NativeAssertion],
    oracles: &[ArtifactStorage],
    limits: &Limits,
) -> Result<()> {
    if assertions.len() as u64 > limits.units {
        return Err(Error::limit("native assertions"));
    }
    for assertion in assertions {
        let fact = match assertion {
            NativeAssertion::ValueEquals { fact, expected } => {
                if let NativeScalar::Text(text) = expected
                    && text.len() as u64 > limits.control_bytes
                {
                    return Err(Error::limit("native scalar"));
                }
                fact
            }
            NativeAssertion::IntegerRange {
                fact,
                minimum,
                maximum,
            } => {
                if minimum > maximum {
                    return Err(invalid("inverted native bounds"));
                }
                fact
            }
            NativeAssertion::ArtifactEquals { fact, expected } => {
                expected.validate()?;
                fact
            }
            NativeAssertion::InventoryEquals { fact, expected } => {
                if expected.len() as u64 > limits.artifacts {
                    return Err(Error::limit("native expected inventory"));
                }
                for a in expected {
                    a.validate()?;
                }
                fact
            }
            NativeAssertion::BytesEqual { fact, oracle } => {
                oracle.validate()?;
                if !oracles.iter().any(|a| identity(a, oracle)) {
                    return Err(invalid("byte assertion oracle is not prebound"));
                }
                fact
            }
            NativeAssertion::EventOrder {
                fact,
                clock,
                before,
                after,
                ..
            } => {
                id(clock, limits)?;
                id(before, limits)?;
                id(after, limits)?;
                if before == after {
                    return Err(invalid("event order needs distinct events"));
                }
                fact
            }
            NativeAssertion::ForbiddenEffects { fact, forbidden } => {
                if forbidden.is_empty() || forbidden.len() > 9 {
                    return Err(invalid("empty or oversized forbidden-effect set"));
                }
                for (i, e) in forbidden.iter().enumerate() {
                    if forbidden[..i].contains(e) {
                        return Err(invalid("duplicate forbidden effect"));
                    }
                }
                fact
            }
        };
        id(fact, limits)?;
    }
    Ok(())
}
fn joined<'a>(
    reference: &NativeEvidenceRef,
    evidence: &'a [NativeEvidence],
) -> Option<&'a AcceptedArtifact> {
    evidence
        .iter()
        .find(|e| {
            e.stage == reference.stage
                && e.occurrence == reference.occurrence
                && identity(&e.artifact.metadata, &reference.artifact)
        })
        .map(|e| &e.artifact)
}
fn payload<'a>(
    binding: &ArtifactStorage,
    evidence: &'a [NativeEvidence],
) -> Option<&'a AcceptedArtifact> {
    evidence
        .iter()
        .find(|e| identity(&e.artifact.metadata, binding))
        .map(|e| &e.artifact)
}
fn compare(
    actual: &AcceptedArtifact,
    oracle: &ArtifactStorage,
    reader: &dyn ArtifactReader,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    if actual.metadata.len() != oracle.len() {
        return Ok(false);
    }
    let mut a = [0u8; CHUNK];
    let mut b = [0u8; CHUNK];
    let mut offset = 0;
    while offset < oracle.len() {
        crate::check_cancel(cancel)?;
        let count = (oracle.len() - offset).min(CHUNK as u64) as usize;
        let n = actual
            .payload
            .read_at(offset, &mut a[..count])
            .map_err(read_error)?;
        if n == 0 {
            return Err(invalid("native bytes ended early"));
        }
        let mut read = 0;
        while read < n {
            let got = oracle
                .with_view(|binding| reader.read_at(binding, offset + read as u64, &mut b[read..n]))
                .map_err(read_error)?;
            if got == 0 {
                return Err(invalid("oracle ended early"));
            }
            read += got;
        }
        if a[..n] != b[..n] {
            return Ok(false);
        }
        offset += n as u64;
    }
    Ok(true)
}
/// Validate every payload and occurrence before computing any assertion result.
pub(super) fn assess(
    attempt: &NativeAttempt,
    request: &NativeRequest<'_>,
    observer: &ArtifactRef<'_>,
    assertions: &[NativeAssertion],
    limits: &Limits,
    oracle_reader: &dyn ArtifactReader,
    cancel: &dyn Cancellation,
) -> Result<Verdict> {
    if !identity(&attempt.request, request.request)
        || attempt.request_id != request.request_id
        || !attempt.observer.matches(observer)
        || !identities(&attempt.subjects, request.subjects)
    {
        return Err(invalid("native attempt rebinds request/observer/subject"));
    }
    attempt.runtime.validate()?;
    if attempt.facts.len() as u64 > limits.units || attempt.evidence.len() as u64 > limits.artifacts
    {
        return Err(Error::limit("native facts/evidence"));
    }
    // Bounded serialization also accounts for nested strings and all retained metadata.
    crate::bounded_json(
        &(&attempt.facts, &attempt.evidence),
        limits.control_bytes.min(limits.memory_bytes / 64),
    )?;
    let mut occurrences = BTreeSet::new();
    let mut bytes = 0u64;
    let mut bindings = BTreeMap::<&str, &ArtifactStorage>::new();
    for e in &attempt.evidence {
        id(&e.stage, limits)?;
        id(&e.occurrence, limits)?;
        if !occurrences.insert((&e.stage, &e.occurrence)) {
            return Err(invalid("duplicate native evidence occurrence"));
        }
        e.artifact.metadata.validate()?;
        if let Some(old) = bindings.insert(e.artifact.metadata.id(), &e.artifact.metadata)
            && !identity(old, &e.artifact.metadata)
        {
            return Err(invalid(
                "native evidence reuses an artifact ID with different identity/role",
            ));
        }
        bytes = bytes
            .checked_add(e.artifact.metadata.len())
            .filter(|n| *n <= limits.output_bytes)
            .ok_or_else(|| Error::limit("native evidence payloads"))?;
        e.artifact.verify(cancel)?;
    }
    if payload(&attempt.runtime, &attempt.evidence).is_none() {
        return Err(invalid("runtime identity has no retained payload"));
    }
    let mut ids = BTreeSet::new();
    for fact in &attempt.facts {
        id(&fact.id, limits)?;
        if !ids.insert(&fact.id) {
            return Err(invalid("duplicate native fact"));
        }
        if joined(&fact.source, &attempt.evidence).is_none() {
            return Err(invalid("fact has no exact stage/occurrence evidence"));
        }
        match &fact.value {
            NativeValue::Artifact { artifact } | NativeValue::Bytes { artifact } => {
                if payload(artifact, &attempt.evidence).is_none() {
                    return Err(invalid("fact artifact has no exact payload"));
                }
            }
            NativeValue::Inventory { artifacts } => {
                if artifacts.len() as u64 > limits.artifacts {
                    return Err(Error::limit("native inventory"));
                }
                for a in artifacts {
                    if payload(a, &attempt.evidence).is_none() {
                        return Err(invalid("inventory member has no retained payload"));
                    }
                }
            }
            NativeValue::Events { clock, events, .. } => {
                id(clock, limits)?;
                if events.len() as u64 > limits.units {
                    return Err(Error::limit("native events"));
                }
                let mut seen = BTreeSet::new();
                let mut last = None;
                for event in events {
                    id(&event.id, limits)?;
                    if !seen.insert(&event.id) || last.is_some_and(|tick| tick > event.tick) {
                        return Err(invalid("duplicate or nonmonotonic event trace"));
                    }
                    last = Some(event.tick);
                }
            }
            NativeValue::Effects { effects, .. } if effects.len() as u64 > limits.units => {
                return Err(Error::limit("native effects"));
            }
            _ => (),
        }
    }
    let mut verdict = Verdict::Pass;
    for assertion in assertions {
        let fact_id = match assertion {
            NativeAssertion::ValueEquals { fact, .. }
            | NativeAssertion::IntegerRange { fact, .. }
            | NativeAssertion::ArtifactEquals { fact, .. }
            | NativeAssertion::InventoryEquals { fact, .. }
            | NativeAssertion::BytesEqual { fact, .. }
            | NativeAssertion::EventOrder { fact, .. }
            | NativeAssertion::ForbiddenEffects { fact, .. } => fact,
        };
        let actual = attempt.facts.iter().find(|f| &f.id == fact_id);
        let result = if let Some(actual) = actual {
            match (assertion, &actual.value) {
                (NativeAssertion::ValueEquals { expected, .. }, NativeValue::Scalar { value }) => {
                    if expected == value {
                        Verdict::Pass
                    } else {
                        Verdict::Fail
                    }
                }
                (
                    NativeAssertion::IntegerRange {
                        minimum, maximum, ..
                    },
                    NativeValue::Integer { value },
                ) => {
                    if value >= minimum && value <= maximum {
                        Verdict::Pass
                    } else {
                        Verdict::Fail
                    }
                }
                (
                    NativeAssertion::ArtifactEquals { expected, .. },
                    NativeValue::Artifact { artifact },
                ) => {
                    if identity(expected, artifact) {
                        Verdict::Pass
                    } else {
                        Verdict::Fail
                    }
                }
                (
                    NativeAssertion::InventoryEquals { expected, .. },
                    NativeValue::Inventory { artifacts },
                ) => {
                    if identities(expected, artifacts) {
                        Verdict::Pass
                    } else {
                        Verdict::Fail
                    }
                }
                (NativeAssertion::BytesEqual { oracle, .. }, NativeValue::Bytes { artifact }) => {
                    if compare(
                        payload(artifact, &attempt.evidence)
                            .ok_or_else(|| invalid("missing byte payload"))?,
                        oracle,
                        oracle_reader,
                        cancel,
                    )? {
                        Verdict::Pass
                    } else {
                        Verdict::Fail
                    }
                }
                (
                    NativeAssertion::EventOrder {
                        clock,
                        before,
                        after,
                        maximum_elapsed,
                        ..
                    },
                    NativeValue::Events {
                        clock: actual,
                        complete,
                        events,
                    },
                ) => {
                    if actual != clock {
                        Verdict::Fail
                    } else {
                        let a = events.iter().enumerate().find(|(_, e)| &e.id == before);
                        let b = events.iter().enumerate().find(|(_, e)| &e.id == after);
                        match (a, b) {
                            (Some((i, a)), Some((j, b))) => {
                                if i < j
                                    && b.tick
                                        .checked_sub(a.tick)
                                        .is_some_and(|d| d <= *maximum_elapsed)
                                {
                                    if *complete {
                                        Verdict::Pass
                                    } else {
                                        Verdict::Unknown
                                    }
                                } else {
                                    Verdict::Fail
                                }
                            }
                            _ => Verdict::Unknown,
                        }
                    }
                }
                (
                    NativeAssertion::ForbiddenEffects { forbidden, .. },
                    NativeValue::Effects { complete, effects },
                ) => {
                    if effects.iter().any(|e| forbidden.contains(e)) {
                        Verdict::Fail
                    } else if *complete {
                        Verdict::Pass
                    } else {
                        Verdict::Unknown
                    }
                }
                _ => Verdict::Fail,
            }
        } else {
            Verdict::Unknown
        };
        verdict = combine(verdict, result);
    }
    Ok(verdict)
}
pub(super) fn combine(a: Verdict, b: Verdict) -> Verdict {
    match (a, b) {
        (Verdict::Fail, _) | (_, Verdict::Fail) => Verdict::Fail,
        (Verdict::Pass, Verdict::Pass) => Verdict::Pass,
        _ => Verdict::Unknown,
    }
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
