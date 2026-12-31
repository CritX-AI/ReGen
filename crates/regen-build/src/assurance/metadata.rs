// SPDX-License-Identifier: Apache-2.0
//! Owning storage of frozen control objects, not a data-format intermediate.
use regen_core::{ArtifactStorage, BindingStorage, Error, Result, contracts::*};
use serde::{
    Deserialize, Serialize,
    de::{DeserializeSeed, MapAccess, SeqAccess, Visitor},
};
use std::{collections::BTreeSet, sync::Arc};

/// Public owning backing for the unchanged frozen `ExpectedRelation` contract.
pub use crate::binding::RelationStorage;

/// Host-selected validation provenance; provider phases cannot relabel inputs.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationFailure {
    pub stage: String,
    pub phase: DiagnosticPhase,
    pub artifact: ArtifactStorage,
    pub invocation_sha256: String,
}

struct Budget {
    remaining: u64,
    units: u64,
    maximum_units: u64,
    depth: u64,
    exceeded: bool,
}
struct Scan<'a> {
    budget: &'a mut Budget,
    depth: u64,
}
impl Budget {
    fn charge<E: serde::de::Error>(&mut self, n: u64) -> std::result::Result<(), E> {
        self.remaining = self.remaining.checked_sub(n).ok_or_else(|| {
            self.exceeded = true;
            E::custom("metadata memory limit")
        })?;
        Ok(())
    }
}
impl<'de> DeserializeSeed<'de> for Scan<'_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        decoder: D,
    ) -> std::result::Result<(), D::Error> {
        if self.depth > self.budget.depth || self.budget.units >= self.budget.maximum_units {
            self.budget.exceeded = true;
            return Err(serde::de::Error::custom("metadata depth/unit limit"));
        }
        self.budget.units += 1;
        self.budget.charge::<D::Error>(256)?;
        decoder.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Scan<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("bounded strict JSON control metadata")
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: serde::de::Error>(self, n: u64) -> std::result::Result<(), E> {
        if n > 9_007_199_254_740_991 {
            return Err(E::custom("metadata integer range"));
        }
        Ok(())
    }
    fn visit_i64<E: serde::de::Error>(self, n: i64) -> std::result::Result<(), E> {
        if n < -9_007_199_254_740_991 {
            return Err(E::custom("metadata integer range"));
        }
        Ok(())
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> std::result::Result<(), E> {
        Err(E::custom("metadata fractional number"))
    }
    fn visit_str<E: serde::de::Error>(self, text: &str) -> std::result::Result<(), E> {
        if text.contains('\0') {
            return Err(E::custom("NUL in control metadata"));
        }
        self.budget
            .charge::<E>((text.len() as u64).saturating_mul(4))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<(), A::Error> {
        while seq
            .next_element_seed(Scan {
                budget: &mut *self.budget,
                depth: self.depth + 1,
            })?
            .is_some()
        {}
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<(), A::Error> {
        let mut keys = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            self.budget
                .charge::<A::Error>((key.len() as u64).saturating_mul(4).saturating_add(128))?;
            if key.contains('\0') || !keys.insert(key) {
                return Err(serde::de::Error::custom("duplicate/NUL control field"));
            }
            map.next_value_seed(Scan {
                budget: &mut *self.budget,
                depth: self.depth + 1,
            })?;
        }
        Ok(())
    }
}
pub(crate) fn preflight(bytes: &[u8], limits: &Limits, maximum: u64) -> Result<()> {
    if bytes.len() as u64 > maximum.min(limits.memory_bytes / 16) {
        return Err(Error::limit("control metadata bytes"));
    }
    let mut budget = Budget {
        remaining: limits.memory_bytes / 4,
        units: 0,
        maximum_units: limits.units,
        depth: limits.depth,
        exceeded: false,
    };
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    Scan {
        budget: &mut budget,
        depth: 0,
    }
    .deserialize(&mut decoder)
    .map_err(|e| {
        if budget.exceeded {
            Error::limit("control metadata memory/depth/units")
        } else {
            Error::invalid("assurance_metadata", e.to_string())
        }
    })?;
    decoder
        .end()
        .map_err(|e| Error::invalid("assurance_metadata", e.to_string()))
}
pub(crate) fn decode<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    limits: &Limits,
    maximum: u64,
) -> Result<T> {
    preflight(bytes, limits, maximum)?;
    serde_json::from_slice(bytes).map_err(|e| Error::invalid("assurance_metadata", e.to_string()))
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SpanOwner {
    pub artifact_id: String,
    pub sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpanStorage {
    pub(crate) owner: Arc<SpanOwner>,
    pub start: u64,
    pub end: u64,
}
impl Serialize for SpanStorage {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            artifact_id: &'a str,
            sha256: &'a str,
            start: u64,
            end: u64,
        }
        Wire {
            artifact_id: self.artifact_id(),
            sha256: self.digest(),
            start: self.start,
            end: self.end,
        }
        .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for SpanStorage {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            artifact_id: String,
            sha256: String,
            start: u64,
            end: u64,
        }
        let wire = Wire::deserialize(deserializer)?;
        Ok(Self::new(
            wire.artifact_id,
            wire.sha256,
            wire.start,
            wire.end,
        ))
    }
}
impl SpanStorage {
    pub fn new(
        artifact_id: impl Into<String>,
        sha256: impl Into<String>,
        start: u64,
        end: u64,
    ) -> Self {
        Self {
            owner: Arc::new(SpanOwner {
                artifact_id: artifact_id.into(),
                sha256: sha256.into(),
            }),
            start,
            end,
        }
    }
    pub fn artifact_id(&self) -> &str {
        &self.owner.artifact_id
    }
    pub fn digest(&self) -> &str {
        &self.owner.sha256
    }
    pub(crate) fn validate<'a>(
        &self,
        artifacts: &'a [&ArtifactStorage],
    ) -> Result<&'a ArtifactStorage> {
        let artifact = artifacts
            .iter()
            .find(|a| a.id() == self.artifact_id())
            .copied()
            .ok_or_else(|| Error::invalid("span_artifact", "unknown span artifact"))?;
        if self.digest() != artifact.digest() || self.start > self.end || self.end > artifact.len()
        {
            return Err(Error::invalid(
                "span_binding",
                "span outside exact artifact",
            ));
        }
        Ok(artifact)
    }
}
#[cfg(feature = "executable")]
impl SpanStorage {
    pub(crate) fn matches_json(&self, value: &serde_json::Value) -> bool {
        value.get("artifact_id").and_then(|v| v.as_str()) == Some(self.artifact_id())
            && value.get("sha256").and_then(|v| v.as_str()) == Some(self.digest())
            && value.get("start").and_then(|v| v.as_u64()) == Some(self.start)
            && value.get("end").and_then(|v| v.as_u64()) == Some(self.end)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitStorage {
    pub id: String,
    pub universe: Universe,
    pub universe_version: Arc<String>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub span: Option<SpanStorage>,
    pub occurrence: u64,
    pub path: Arc<Vec<String>>,
}
impl UnitStorage {
    pub(crate) fn heap_bytes(&self) -> u64 {
        let span = self.span.as_ref().map_or(0, |span| {
            span.owner.artifact_id.capacity()
                + span.owner.sha256.capacity()
                + size_of::<SpanOwner>()
                + 2 * size_of::<usize>()
        });
        (self.id.capacity()
            + self.universe_version.capacity()
            + span
            + 4 * size_of::<usize>()
            + size_of::<String>()
            + size_of::<Vec<String>>()
            + self.path.capacity() * size_of::<String>()
            + self.path.iter().map(String::capacity).sum::<usize>()) as u64
    }
}

/// Intern repeated occurrence metadata, never unit IDs or occurrence rows.
/// Count shared allocations once and reserve conservative B-tree node storage
/// before insertion. Dropping the pool leaves the units' immutable Arc custody.
pub(crate) struct UnitPool {
    versions: BTreeSet<Arc<String>>,
    owners: BTreeSet<Arc<SpanOwner>>,
    paths: BTreeSet<Arc<Vec<String>>>,
    bytes: u64,
    maximum: u64,
}
impl UnitPool {
    pub(crate) fn new(maximum: u64) -> Self {
        Self {
            versions: BTreeSet::new(),
            owners: BTreeSet::new(),
            paths: BTreeSet::new(),
            bytes: 0,
            maximum,
        }
    }
    pub(crate) fn retained_bytes(&self) -> u64 {
        self.bytes
    }
    fn charge(&mut self, bytes: u64) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(bytes)
            .filter(|total| *total <= self.maximum)
            .ok_or_else(|| Error::limit("shared source-unit metadata"))?;
        Ok(())
    }
    fn version(&mut self, value: &mut Arc<String>) -> Result<()> {
        if let Some(existing) = self.versions.get(value.as_ref()) {
            *value = existing.clone();
        } else {
            self.charge(value.capacity() as u64 + 128)?;
            self.versions.insert(value.clone());
        }
        Ok(())
    }
    pub(crate) fn admit(&mut self, unit: &mut UnitStorage) -> Result<()> {
        self.charge(unit.id.capacity() as u64)?;
        self.version(&mut unit.universe_version)?;
        if let Some(span) = &mut unit.span {
            if let Some(existing) = self.owners.get(span.owner.as_ref()) {
                span.owner = existing.clone();
            } else {
                self.charge(
                    (span.owner.artifact_id.capacity() + span.owner.sha256.capacity() + 128) as u64,
                )?;
                self.owners.insert(span.owner.clone());
            }
        }
        if let Some(existing) = self.paths.get(unit.path.as_ref()) {
            unit.path = existing.clone();
        } else {
            let bytes = (unit.path.capacity() * size_of::<String>()
                + unit.path.iter().map(String::capacity).sum::<usize>())
                as u64;
            self.charge(bytes.saturating_add(128))?;
            self.paths.insert(unit.path.clone());
        }
        Ok(())
    }
}

/// Retain each admitted inventory allocation in place. Flattening would
/// temporarily duplicate a large UnitStorage vector while another ledger lives.
pub(crate) struct UnitPopulation {
    parts: Vec<Vec<UnitStorage>>,
    count: usize,
    bytes: u64,
}
impl UnitPopulation {
    pub(crate) fn new(parts: usize, limits: &Limits) -> Result<Self> {
        let bytes = (parts as u64)
            .checked_mul(size_of::<Vec<UnitStorage>>() as u64)
            .filter(|bytes| *bytes <= limits.memory_bytes / 8)
            .ok_or_else(|| Error::limit("unit inventory partitions"))?;
        Ok(Self {
            parts: Vec::with_capacity(parts),
            count: 0,
            bytes,
        })
    }
    pub(crate) fn len(&self) -> usize {
        self.count
    }
    pub(crate) fn memory_bytes(&self) -> u64 {
        self.bytes
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = &UnitStorage> + Clone {
        self.parts.iter().flat_map(|part| part.iter())
    }
    pub(crate) fn push(
        &mut self,
        units: Vec<UnitStorage>,
        bytes: u64,
        limits: &Limits,
    ) -> Result<()> {
        let count = self
            .count
            .checked_add(units.len())
            .filter(|count| *count as u64 <= limits.units)
            .ok_or_else(|| Error::limit("complete source-unit inventory"))?;
        if bytes < (units.capacity() * size_of::<UnitStorage>()) as u64
            || self.parts.len() == self.parts.capacity()
        {
            return Err(Error::limit("unaccounted source-unit storage"));
        }
        let retained = self
            .bytes
            .checked_add(bytes)
            .filter(|bytes| *bytes <= limits.memory_bytes / 2)
            .ok_or_else(|| Error::limit("complete source-unit retained storage"))?;
        self.parts.push(units);
        self.count = count;
        self.bytes = retained;
        Ok(())
    }
}
#[cfg(feature = "executable")]
impl UnitStorage {
    /// Compare an already schema-admitted wire view without allocating a second
    /// owning copy of every occurrence/path during contextual native checking.
    pub(crate) fn matches_json(&self, value: &serde_json::Value) -> bool {
        let universe: std::result::Result<Universe, _> =
            Deserialize::deserialize(&value["universe"]);
        value.get("id").and_then(|v| v.as_str()) == Some(self.id.as_str())
            && universe.ok() == Some(self.universe)
            && value.get("universe_version").and_then(|v| v.as_str())
                == Some(self.universe_version.as_str())
            && value.get("occurrence").and_then(|v| v.as_u64()) == Some(self.occurrence)
            && value
                .get("path")
                .and_then(|v| v.as_array())
                .is_some_and(|parts| {
                    parts.len() == self.path.len()
                        && parts
                            .iter()
                            .zip(self.path.iter())
                            .all(|(a, b)| a.as_str() == Some(b.as_str()))
                })
            && value.get("span").is_some_and(|span| match &self.span {
                Some(expected) => expected.matches_json(span),
                None => span.is_null(),
            })
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispositionStorage {
    pub unit: UnitStorage,
    pub disposition: DispositionRecordDisposition,
    pub outputs: Vec<UnitStorage>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub policy: Option<BindingStorage>,
    pub reason: String,
}
impl std::fmt::Debug for DispositionStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DispositionStorage")
            .field("disposition", &self.disposition)
            .field("outputs", &self.outputs.len())
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectorStorage {
    pub span: SpanStorage,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub json_pointer: Option<String>,
}
impl std::fmt::Debug for SelectorStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectorStorage")
            .field("span", &self.span)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisclosureStorage {
    pub kind: DisclosureKind,
    pub source: SpanStorage,
    pub destination: SelectorStorage,
    pub encoding: BindingStorage,
    pub purpose: String,
    pub extent: DisclosureExtent,
    pub required_for_inverse: bool,
}
impl std::fmt::Debug for DisclosureStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DisclosureStorage")
            .field("kind", &self.kind)
            .field("extent", &self.extent)
            .field("required_for_inverse", &self.required_for_inverse)
            .finish_non_exhaustive()
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryStorage {
    pub artifact: ArtifactStorage,
    pub kind: OutputEntryKind,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryStorage {
    pub format: String,
    pub request_id: String,
    pub entries: Vec<EntryStorage>,
    pub inverse_mode: InverseMode,
    pub disclosure_state: OutputInventoryDisclosureState,
    pub disclosures: Vec<DisclosureStorage>,
    pub source_carrying_codec: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionStorage {
    pub dimension: Dimension,
    pub verdict: Verdict,
    pub reason: String,
    pub evidence: Vec<ArtifactStorage>,
    pub comparison_artifacts: Vec<ArtifactStorage>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub expected_relation: Option<RelationStorage>,
}
impl std::fmt::Debug for DimensionStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DimensionStorage")
            .field("dimension", &self.dimension)
            .field("verdict", &self.verdict)
            .field("evidence", &self.evidence.len())
            .finish_non_exhaustive()
    }
}
impl DimensionStorage {
    pub fn new(
        dimension: Dimension,
        verdict: Verdict,
        reason: impl Into<String>,
        artifacts: Vec<ArtifactStorage>,
    ) -> Self {
        Self {
            dimension,
            verdict,
            reason: reason.into(),
            evidence: Vec::new(),
            comparison_artifacts: artifacts,
            expected_relation: None,
        }
    }
    /// Bind the relation actually used by this comparison, not an unused fixture.
    pub fn with_expected_relation(
        mut self,
        relation: &ExpectedRelation<'_>,
        limits: &Limits,
    ) -> Result<Self> {
        self.expected_relation = Some(RelationStorage::from_view(relation, limits)?);
        Ok(self)
    }
}
#[derive(Debug, Serialize)]
pub struct MeasurementStorage {
    pub artifact: ArtifactStorage,
    pub universe: Universe,
    pub universe_version: String,
    pub total: u64,
    pub mapped: u64,
    pub consumed: u64,
    pub passthrough: u64,
    pub excluded: u64,
    pub failed: u64,
    pub unknown: u64,
    pub preserved: u64,
    pub verdict: Verdict,
    pub empty_inventory: Option<ArtifactStorage>,
    pub dispositions: ArtifactStorage,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExtractConfig {
    pub format: String,
    pub profile: BindingStorage,
    pub universes: Vec<Universe>,
    pub include_unexecuted_branches: bool,
    pub malformed_intervals: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EmptyInventories {
    pub format: String,
    pub artifact: ArtifactStorage,
    pub configuration: ArtifactStorage,
    pub universes: Vec<EmptyUniverse>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EmptyUniverse {
    pub universe: Universe,
    pub universe_version: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompareConfig {
    pub format: String,
    pub policy: crate::binding::EquivalenceStorage,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub expected_relation: Option<RelationStorage>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum LocationStorage {
    Known {
        selector: SelectorStorage,
        #[serde(deserialize_with = "regen_core::required_nullable")]
        unit: Option<UnitStorage>,
    },
    Unknown {
        artifact_id: String,
        reason: String,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EdgeStorage {
    pub output: LocationStorage,
    pub sources: Vec<LocationStorage>,
    pub relation: ProvenanceEdgeRelation,
    pub operation: crate::binding::OperationStorage,
    pub reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlatformStorage {
    pub os: String,
    pub architecture: String,
    pub target: String,
    pub toolchain: BindingStorage,
    pub runtime_closure: RuntimeBytes,
    pub environment_sha256: String,
    // The complete Platform schema is checked before this projection. Actual
    // isolation comes from registration observations, never this declaration.
    #[serde(rename = "isolation")]
    _isolation: serde::de::IgnoredAny,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RuntimeBytes {
    pub sha256: String,
    pub bytes: u64,
}
impl PlatformStorage {
    pub(crate) fn with_view<T>(&self, f: impl FnOnce(&super::ExperimentPlatform<'_>) -> T) -> T {
        self.toolchain.with_view(|toolchain| {
            let digest = Digest(&self.runtime_closure.sha256);
            let runtime_closure = ByteBinding {
                sha256: &digest,
                bytes: self.runtime_closure.bytes,
            };
            f(&super::ExperimentPlatform {
                os: &self.os,
                architecture: &self.architecture,
                target: &self.target,
                toolchain,
                runtime_closure: &runtime_closure,
                environment_sha256: &self.environment_sha256,
            })
        })
    }
}
