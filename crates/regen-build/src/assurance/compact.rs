// SPDX-License-Identifier: Apache-2.0
//! Lossless report carriers. Original report bytes remain evidence; these views
//! resolve only independently admitted artifact/unit identities, never paths.
use super::*;
use regen_core::unit_identity::OccurrenceRef;
use std::sync::Arc;

type UnitRow = (u8, u64, Option<[u64; 2]>, Vec<String>);
pub(super) fn marker(rows: &control::ArrayRows<'_>, format: &str, limits: &Limits) -> Result<bool> {
    rows.get(0)
        .map(|bytes| control::parse(bytes, limits).map(|value| value.as_str() == Some(format)))
        .transpose()
        .map(|value| value.unwrap_or(false))
}

#[derive(Clone, Copy)]
pub(crate) enum UnitOwnerMatch {
    Exact,
    #[cfg(feature = "executable")]
    MappingAlias,
}
pub(crate) struct DecodedUnits {
    pub units: Vec<UnitStorage>,
    pub memory_bytes: u64,
}

/// One strict admission path for ordinary and compact unit inventories.
/// The alias mode is selected only by the owning mapping transport: that
/// protocol changes role/display metadata, never artifact ID, bytes or profile.
pub(crate) fn decode_units(
    bytes: &[u8],
    artifacts: &[&ArtifactStorage],
    owner_match: UnitOwnerMatch,
    limits: &Limits,
    schemas: &control::Schemas,
    cancel: &dyn Cancellation,
) -> Result<DecodedUnits> {
    let rows = control::ArrayRows::new(bytes, limits)?;
    if marker(&rows, "regen.source-units.compact/2", limits)? {
        return source_units(&rows, artifacts, owner_match, limits, schemas, cancel);
    }
    let vector_bytes = (rows.len() as u64)
        .checked_mul(size_of::<UnitStorage>() as u64)
        .ok_or_else(|| Error::limit("source-unit typed storage"))?;
    let mut retained = rows
        .retained_bytes()
        .checked_add(vector_bytes)
        .filter(|bytes| *bytes <= limits.memory_bytes / 2)
        .ok_or_else(|| Error::limit("source-unit typed storage"))?;
    let mut units = Vec::with_capacity(rows.len());
    let base = retained;
    let mut pool = UnitPool::new(limits.memory_bytes / 2 - base);
    rows.values(limits, cancel, |_, value, storage| {
        if retained.saturating_add(storage.saturating_mul(2)) > limits.memory_bytes / 2 {
            return Err(Error::limit("source-unit decode peak"));
        }
        schemas.check("UnitRef", &value)?;
        let mut unit: UnitStorage = serde_json::from_value(value)
            .map_err(|error| Error::invalid("source_units_schema", error.to_string()))?;
        pool.admit(&mut unit)?;
        retained = base.saturating_add(pool.retained_bytes());
        units.push(unit);
        Ok(())
    })?;
    Ok(DecodedUnits {
        units,
        memory_bytes: retained - rows.retained_bytes(),
    })
}
fn source_units(
    rows: &control::ArrayRows<'_>,
    artifacts: &[&ArtifactStorage],
    owner_match: UnitOwnerMatch,
    limits: &Limits,
    schemas: &control::Schemas,
    cancel: &dyn Cancellation,
) -> Result<DecodedUnits> {
    if rows.len() < 3 || artifacts.len() != 1 {
        return Err(Error::invalid(
            "source_units_binding",
            "complete single-artifact compact inventory required",
        ));
    }
    let schema = control::parse(regen_core::COMPACT_SOURCE_UNITS_SCHEMA_BYTES, limits)?;
    let count = rows.len() - 3;
    let mut retained = rows
        .retained_bytes()
        .saturating_add((count * size_of::<UnitStorage>()) as u64);
    if count as u64 > limits.units || retained > limits.memory_bytes / 2 {
        return Err(Error::limit("compact source-unit expansion storage"));
    }
    let base = retained;
    let mut pool = UnitPool::new(limits.memory_bytes / 2 - base);
    let owner = artifacts[0];
    let mut version = None;
    let mut identity = None;
    let mut units = Vec::with_capacity(count);
    let span_owner = Arc::new(SpanOwner {
        artifact_id: owner.id().into(),
        sha256: owner.digest().into(),
    });
    rows.values_as(limits, cancel, |index, value, storage| {
        if retained.saturating_add(storage.saturating_mul(2)) > limits.memory_bytes / 2 {
            return Err(Error::limit("compact source-unit decode peak"));
        }
        let shape = if index < 3 {
            &schema["prefixItems"][index]
        } else {
            &schema["items"]
        };
        schemas.supplied(shape, &value, &[])?;
        match index {
            0 => (),
            1 => {
                let actual: ArtifactStorage = serde_json::from_value(value)
                    .map_err(|error| Error::invalid("source_units_schema", error.to_string()))?;
                let bound = match owner_match {
                    UnitOwnerMatch::Exact => owner.with_view(|artifact| actual.matches(artifact)),
                    #[cfg(feature = "executable")]
                    UnitOwnerMatch::MappingAlias => {
                        if !matches!(owner.role(), "mapping-original" | "mapping-output") {
                            return Err(Error::invalid(
                                "source_units_binding",
                                "mapping alias mode requires the actual native transport role",
                            ));
                        }
                        let alias = mapping::alias(&actual, actual.id(), owner.role())?;
                        owner.with_view(|artifact| alias.matches(artifact))
                    }
                };
                if !bound {
                    return Err(Error::invalid(
                        "source_units_binding",
                        "compact inventory differs from the exact extraction input",
                    ));
                }
            }
            2 => {
                let selected = serde_json::from_value::<String>(value)
                    .map_err(|error| Error::invalid("source_units_schema", error.to_string()))?;
                identity = Some(regen_core::unit_identity::artifact_identity(
                    owner.id(),
                    owner.digest(),
                    &selected,
                ));
                version = Some(Arc::new(selected));
            }
            _ => {
                let (universe, occurrence, span, path): UnitRow = serde_json::from_value(value)
                    .map_err(|error| Error::invalid("source_units_schema", error.to_string()))?;
                let universe =
                    regen_core::unit_identity::universe_from_code(universe).ok_or_else(|| {
                        Error::invalid("source_units_schema", "unknown compact universe code")
                    })?;
                let version = version
                    .as_ref()
                    .expect("ordered complete prefix admitted before unit rows");
                let id = regen_core::unit_identity::unit_id(
                    identity
                        .as_ref()
                        .expect("complete canonical identity header"),
                    universe,
                    occurrence,
                    span.map(|[start, end]| (start, end)),
                    path.iter().map(String::as_str),
                )
                .as_str()
                .to_owned();
                let mut unit = UnitStorage {
                    id,
                    universe,
                    universe_version: version.clone(),
                    occurrence,
                    path: Arc::new(path),
                    span: span.map(|[start, end]| SpanStorage {
                        owner: span_owner.clone(),
                        start,
                        end,
                    }),
                };
                pool.admit(&mut unit)?;
                retained = base.saturating_add(pool.retained_bytes());
                units.push(unit);
            }
        }
        // One row of this carrier states one unit; its marker, owner and version are its header.
        Ok(if index < 3 {
            control::RowCount::Header
        } else {
            control::RowCount::Unit
        })
    })?;
    Ok(DecodedUnits {
        units,
        memory_bytes: retained - rows.retained_bytes(),
    })
}

type DispositionRow = (
    OccurrenceRef,
    DispositionRecordDisposition,
    Vec<OccurrenceRef>,
    Option<Box<BindingStorage>>,
    usize,
);
pub(super) struct DispositionTable {
    version: String,
    sources: Vec<ArtifactStorage>,
    outputs: Vec<ArtifactStorage>,
    reasons: Vec<String>,
    records: Vec<DispositionRow>,
    retained_bytes: u64,
}
pub(super) enum Records {
    Expanded(Vec<DispositionStorage>, u64),
    Compact(DispositionTable),
}
// Binding text maxima are 128/64/64 bytes. Reserve eight times that total for
// retained capacity and decoder movement; the containing struct is counted above.
fn policy_heap(present: bool) -> u64 {
    if present { 8 * (128 + 64 + 64) } else { 0 }
}
impl Records {
    pub(super) fn decode_bytes(
        bytes: &[u8],
        limits: &Limits,
        schemas: &control::Schemas,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let rows = control::ArrayRows::new(bytes, limits)?;
        if marker(&rows, "regen.dispositions.compact/2", limits)? {
            if rows.len() < 5 {
                return Err(Error::invalid(
                    "disposition_schema",
                    "complete compact dictionaries required",
                ));
            }
            let schema = control::parse(regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES, limits)?;
            let count = rows.len() - 5;
            let mut retained = rows
                .retained_bytes()
                .saturating_add((count * size_of::<DispositionRow>()) as u64);
            if retained > limits.memory_bytes / 2 {
                return Err(Error::limit("compact disposition storage"));
            }
            let mut table = DispositionTable {
                version: String::new(),
                sources: Vec::new(),
                outputs: Vec::new(),
                reasons: Vec::new(),
                records: Vec::with_capacity(count),
                retained_bytes: 0,
            };
            rows.values_as(limits, cancel, |index, value, storage| {
                if retained.saturating_add(storage.saturating_mul(2)) > limits.memory_bytes / 2 {
                    return Err(Error::limit("compact disposition decode peak"));
                }
                let shape = if index < 5 {
                    &schema["prefixItems"][index]
                } else {
                    &schema["items"]
                };
                schemas.supplied(shape, &value, &[])?;
                if index < 5 {
                    // Control admission accounts every dictionary string,
                    // container and node before moving it into typed custody.
                    retained = retained.saturating_add(storage.saturating_mul(2));
                    match index {
                        0 => (),
                        1 => {
                            table.version = serde_json::from_value(value).map_err(|error| {
                                Error::invalid("disposition_schema", error.to_string())
                            })?
                        }
                        2 => {
                            table.sources = serde_json::from_value(value).map_err(|error| {
                                Error::invalid("disposition_schema", error.to_string())
                            })?
                        }
                        3 => {
                            table.outputs = serde_json::from_value(value).map_err(|error| {
                                Error::invalid("disposition_schema", error.to_string())
                            })?
                        }
                        4 => {
                            table.reasons = serde_json::from_value(value).map_err(|error| {
                                Error::invalid("disposition_schema", error.to_string())
                            })?
                        }
                        _ => unreachable!(),
                    }
                } else {
                    let row: DispositionRow = serde_json::from_value(value)
                        .map_err(|error| Error::invalid("disposition_schema", error.to_string()))?;
                    retained = retained
                        .saturating_add((row.2.capacity() * size_of::<OccurrenceRef>()) as u64)
                        .saturating_add(policy_heap(row.3.is_some()));
                    table.records.push(row);
                }
                if retained > limits.memory_bytes / 2 {
                    return Err(Error::limit("compact disposition retained storage"));
                }
                // One row states what became of one unit; the marker and the dictionaries are the header.
                Ok(if index < 5 {
                    control::RowCount::Header
                } else {
                    control::RowCount::Unit
                })
            })?;
            table.retained_bytes = retained - rows.retained_bytes();
            Ok(Self::Compact(table))
        } else {
            let mut retained = rows
                .retained_bytes()
                .saturating_add((rows.len() * size_of::<DispositionStorage>()) as u64);
            if retained > limits.memory_bytes / 2 {
                return Err(Error::limit("disposition storage"));
            }
            let mut records = Vec::with_capacity(rows.len());
            rows.values(limits, cancel, |_, value, storage| {
                if retained.saturating_add(storage.saturating_mul(2)) > limits.memory_bytes / 2 {
                    return Err(Error::limit("disposition decode peak"));
                }
                schemas.check("DispositionRecord", &value)?;
                let record: DispositionStorage = serde_json::from_value(value)
                    .map_err(|error| Error::invalid("disposition_schema", error.to_string()))?;
                retained = retained
                    .saturating_add(record.unit.heap_bytes())
                    .saturating_add(
                        record
                            .outputs
                            .iter()
                            .map(UnitStorage::heap_bytes)
                            .sum::<u64>(),
                    )
                    .saturating_add(
                        (record.outputs.capacity() * size_of::<UnitStorage>()
                            + record.reason.capacity()) as u64,
                    )
                    .saturating_add(policy_heap(record.policy.is_some()));
                if retained > limits.memory_bytes / 2 {
                    return Err(Error::limit("disposition retained storage"));
                }
                records.push(record);
                Ok(())
            })?;
            Ok(Self::Expanded(records, retained - rows.retained_bytes()))
        }
    }
    pub(super) fn retained_bytes(&self) -> u64 {
        match self {
            Self::Expanded(_, bytes) => *bytes,
            Self::Compact(table) => table.retained_bytes,
        }
    }
    pub(super) fn resolve<'a>(
        self,
        sources: &UnitIndex<'a>,
        outputs: &UnitIndex<'a>,
        limits: &Limits,
        resident: u64,
    ) -> Result<ResolvedRecords<'a>> {
        let (count, targets, policies) = match &self {
            Self::Expanded(records, _) => records.iter().try_fold(
                (records.len(), 0usize, 0usize),
                |(count, targets, policies), row| {
                    Ok((
                        count,
                        targets
                            .checked_add(row.outputs.len())
                            .ok_or_else(|| Error::limit("disposition target count"))?,
                        policies + usize::from(row.policy.is_some()),
                    ))
                },
            )?,
            Self::Compact(table) => table.records.iter().try_fold(
                (table.records.len(), 0usize, 0usize),
                |(count, targets, policies), row| {
                    Ok((
                        count,
                        targets
                            .checked_add(row.2.len())
                            .ok_or_else(|| Error::limit("disposition target count"))?,
                        policies + usize::from(row.3.is_some()),
                    ))
                },
            )?,
        };
        let references = (count as u64)
            .checked_mul(size_of::<ResolvedRow<'_>>() as u64)
            .and_then(|bytes| {
                bytes.checked_add(
                    (targets as u64).saturating_mul(size_of::<(usize, &UnitStorage)>() as u64),
                )
            })
            .and_then(|bytes| {
                bytes.checked_add(
                    (policies as u64).saturating_mul(size_of::<BindingStorage>() as u64),
                )
            })
            .ok_or_else(|| Error::limit("resolved disposition storage"))?;
        let peak = self.retained_bytes().saturating_add(references);
        if references > limits.memory_bytes / 8
            || peak > limits.memory_bytes / 2
            || resident.saturating_add(peak) > limits.memory_bytes - limits.memory_bytes / 4
        {
            return Err(Error::limit("disposition resolution peak"));
        }
        let mut result = ResolvedRecords {
            rows: Vec::with_capacity(count),
            outputs: Vec::with_capacity(targets),
            policies: Vec::with_capacity(policies),
            reasons: Vec::new(),
            bytes: references,
        };
        match self {
            Self::Expanded(records, _) => {
                let reason_slots = (count as u64).saturating_mul(size_of::<String>() as u64);
                result.bytes = result.bytes.saturating_add(reason_slots);
                if result.bytes > limits.memory_bytes / 2 {
                    return Err(Error::limit("resolved reason storage"));
                }
                result.reasons = Vec::with_capacity(count);
                for row in records {
                    let (position, unit) = sources.indexed(&row.unit.id).ok_or_else(|| {
                        Error::invalid("disposition_unit", "unknown original unit")
                    })?;
                    if unit != &row.unit {
                        return Err(Error::invalid(
                            "disposition_binding",
                            "rebound original unit",
                        ));
                    }
                    let start = result.outputs.len();
                    for target in &row.outputs {
                        let actual = outputs
                            .indexed(&target.id)
                            .filter(|(_, actual)| *actual == target)
                            .ok_or_else(|| {
                                Error::invalid(
                                    "disposition_target",
                                    "unknown or rebound output unit",
                                )
                            })?;
                        result.outputs.push(actual);
                    }
                    let policy = row.policy.map(|policy| {
                        let index = result.policies.len();
                        result.policies.push(policy);
                        std::num::NonZeroUsize::new(index + 1)
                            .expect("policy index bounded by admitted rows")
                    });
                    result.bytes = result
                        .bytes
                        .saturating_add(row.reason.capacity() as u64)
                        .saturating_add(policy_heap(policy.is_some()));
                    if result.bytes > limits.memory_bytes / 2 {
                        return Err(Error::limit("resolved disposition storage"));
                    }
                    let reason = result.reasons.len();
                    result.reasons.push(row.reason);
                    result.rows.push(ResolvedRow {
                        unit,
                        position,
                        disposition: row.disposition,
                        outputs: start..result.outputs.len(),
                        policy,
                        reason,
                    });
                }
            }
            Self::Compact(table) => {
                sources.admit_dictionary(&table.sources)?;
                outputs.admit_dictionary(&table.outputs)?;
                result.bytes = result.bytes.saturating_add(
                    (table.reasons.capacity() * size_of::<String>()
                        + table.reasons.iter().map(String::capacity).sum::<usize>())
                        as u64,
                );
                result.reasons = table.reasons;
                for (source, disposition, targets, policy, reason) in table.records {
                    let (position, unit) = sources
                        .occurrence(&table.sources, &table.version, source)
                        .ok_or_else(|| {
                            Error::invalid(
                                "disposition_unit",
                                "compact report references an unknown original occurrence",
                            )
                        })?;
                    if reason >= result.reasons.len() {
                        return Err(Error::invalid(
                            "disposition_reason",
                            "compact reason index outside its exact table",
                        ));
                    }
                    let start = result.outputs.len();
                    for target in targets {
                        result.outputs.push(
                            outputs
                                .occurrence(&table.outputs, &table.version, target)
                                .ok_or_else(|| {
                                    Error::invalid(
                                        "disposition_target",
                                        "compact report references an unknown output occurrence",
                                    )
                                })?,
                        );
                    }
                    let policy = policy.map(|policy| {
                        let index = result.policies.len();
                        result.policies.push(*policy);
                        std::num::NonZeroUsize::new(index + 1)
                            .expect("policy index bounded by admitted rows")
                    });
                    result.bytes = result.bytes.saturating_add(policy_heap(policy.is_some()));
                    if result.bytes > limits.memory_bytes / 2 {
                        return Err(Error::limit("resolved disposition storage"));
                    }
                    result.rows.push(ResolvedRow {
                        unit,
                        position,
                        disposition,
                        outputs: start..result.outputs.len(),
                        policy,
                        reason,
                    });
                }
            }
        }
        Ok(result)
    }
}
struct ResolvedRow<'a> {
    unit: &'a UnitStorage,
    position: usize,
    disposition: DispositionRecordDisposition,
    outputs: std::ops::Range<usize>,
    policy: Option<std::num::NonZeroUsize>,
    reason: usize,
}
pub(super) struct ResolvedRecords<'a> {
    rows: Vec<ResolvedRow<'a>>,
    outputs: Vec<(usize, &'a UnitStorage)>,
    policies: Vec<BindingStorage>,
    reasons: Vec<String>,
    bytes: u64,
}
impl<'u> ResolvedRecords<'u> {
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }
    pub(super) fn retained_bytes(&self) -> u64 {
        self.bytes
    }
    pub(super) fn iter(&self) -> RecordIter<'_, 'u> {
        RecordIter {
            rows: self.rows.iter(),
            owner: self,
        }
    }
}
#[derive(Clone)]
pub(super) struct RecordIter<'a, 'u> {
    rows: std::slice::Iter<'a, ResolvedRow<'u>>,
    owner: &'a ResolvedRecords<'u>,
}
impl<'a, 'u: 'a> Iterator for RecordIter<'a, 'u> {
    type Item = Record<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        self.rows.next().map(|row| Record {
            unit: row.unit,
            position: row.position,
            disposition: row.disposition,
            outputs: Outputs(&self.owner.outputs[row.outputs.clone()]),
            policy: row
                .policy
                .map(|index| &self.owner.policies[index.get() - 1]),
            reason: &self.owner.reasons[row.reason],
        })
    }
}
impl<'a, 'u: 'a> IntoIterator for &'a ResolvedRecords<'u> {
    type Item = Record<'a>;
    type IntoIter = RecordIter<'a, 'u>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
pub(super) struct Record<'a> {
    pub unit: &'a UnitStorage,
    pub position: usize,
    pub disposition: DispositionRecordDisposition,
    pub outputs: Outputs<'a>,
    pub policy: Option<&'a BindingStorage>,
    pub reason: &'a str,
}
impl Record<'_> {
    pub(super) fn matches(&self, row: &DispositionStorage) -> bool {
        self.unit == &row.unit
            && self.disposition == row.disposition
            && self.policy == row.policy.as_ref()
            && self.reason == row.reason
            && self.outputs.len() == row.outputs.len()
            && self
                .outputs
                .iter()
                .zip(&row.outputs)
                .all(|(actual, expected)| actual == expected)
    }
}
pub(super) struct Outputs<'a>(&'a [(usize, &'a UnitStorage)]);
impl<'a> Outputs<'a> {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn iter(&self) -> OutputIter<'a> {
        OutputIter(self.0.iter())
    }
    pub fn indexed(&self) -> std::iter::Copied<std::slice::Iter<'a, (usize, &'a UnitStorage)>> {
        self.0.iter().copied()
    }
}
pub(super) struct OutputIter<'a>(std::slice::Iter<'a, (usize, &'a UnitStorage)>);
impl<'a> Iterator for OutputIter<'a> {
    type Item = &'a UnitStorage;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(_, unit)| *unit)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}
impl ExactSizeIterator for OutputIter<'_> {}
impl<'a> IntoIterator for &Outputs<'a> {
    type Item = &'a UnitStorage;
    type IntoIter = OutputIter<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::NeverCancel;
    use serde_json::json;
    fn artifact(id: &str) -> ArtifactStorage {
        ArtifactStorage::capture(
            id,
            "source",
            "text/plain",
            BindingStorage::new("utf8", "1.0.0", regen_core::sha256(b"profile")).unwrap(),
            b"ab",
        )
        .unwrap()
    }
    fn unit(id: &str, artifact: &ArtifactStorage) -> UnitStorage {
        UnitStorage {
            id: id.into(),
            universe: Universe::SourceBytes,
            universe_version: Arc::new("1.0.0".into()),
            occurrence: 0,
            path: Arc::new(Vec::new()),
            span: Some(SpanStorage::new(
                artifact.id(),
                artifact.digest(),
                0,
                artifact.len(),
            )),
        }
    }
    #[test]
    fn compact_inventory_rejects_rebound_owner_and_missing_actual_roots() {
        let source = artifact("source");
        let limits = Limits::bounded();
        let schemas = control::Schemas::new().unwrap();
        let original = json!([
            "regen.source-units.compact/2",
            source,
            "1.0.0",
            [0, 0, [0, 2], []],
            [1, 0, [0, 2], []],
            [2, 0, [0, 2], []],
            [3, 0, [0, 2], []]
        ]);
        let check = |value: &serde_json::Value| -> Result<()> {
            let bytes = serde_json::to_vec(value).unwrap();
            let decoded = decode_units(
                &bytes,
                &[&source],
                UnitOwnerMatch::Exact,
                &limits,
                &schemas,
                &NeverCancel,
            )?;
            validate_units(
                &decoded.units,
                &[&source],
                &[
                    Universe::SourceBytes,
                    Universe::LexicalTrivia,
                    Universe::Syntax,
                    Universe::TypedValues,
                ],
                &limits,
            )
        };
        check(&original).unwrap();
        let mut rebound = original.clone();
        rebound[1]["role"] = json!("different-role");
        assert_eq!(check(&rebound).unwrap_err().code, "source_units_binding");
        let mut root = original.clone();
        root[5][3] = json!(["not-root"]);
        assert_eq!(check(&root).unwrap_err().code, "root_missing");
        let mut missing = original.clone();
        missing[4][2] = serde_json::Value::Null;
        assert_eq!(check(&missing).unwrap_err().code, "source_unit_owner");
        let mut beyond = original;
        beyond[6][2] = json!([0, 3]);
        assert_eq!(check(&beyond).unwrap_err().code, "span_binding");
    }
    #[test]
    fn compact_references_preserve_equal_content_occurrences_and_reject_missing_targets() {
        let source_artifact = artifact("source");
        let first_artifact = artifact("first");
        let second_artifact = artifact("second");
        let source_units = [unit("source-unit", &source_artifact)];
        let output_units = [
            unit("first-unit", &first_artifact),
            unit("second-unit", &second_artifact),
        ];
        let source_metadata = [&source_artifact];
        let output_metadata = [&first_artifact, &second_artifact];
        let owners = BTreeMap::new();
        let limits = Limits::bounded();
        let schemas = control::Schemas::new().unwrap();
        let sources = UnitIndex::new(
            source_units.iter(),
            source_units.len(),
            &owners,
            &source_metadata,
            &limits,
        )
        .unwrap();
        let outputs = UnitIndex::new(
            output_units.iter(),
            output_units.len(),
            &owners,
            &output_metadata,
            &limits,
        )
        .unwrap();
        let original = json!([
            "regen.dispositions.compact/2",
            "1.0.0",
            [source_artifact],
            [first_artifact, second_artifact],
            ["copy"],
            ["0/0/0", "passthrough", ["1/0/0"], null, 0]
        ]);
        let decode = |value: &serde_json::Value| {
            Records::decode_bytes(
                &serde_json::to_vec(value).unwrap(),
                &limits,
                &schemas,
                &NeverCancel,
            )
        };
        let views = decode(&original)
            .unwrap()
            .resolve(&sources, &outputs, &limits, 0)
            .unwrap();
        assert_eq!(
            views
                .iter()
                .next()
                .unwrap()
                .outputs
                .iter()
                .next()
                .unwrap()
                .span
                .as_ref()
                .unwrap()
                .artifact_id(),
            "second"
        );
        let mut unknown = original.clone();
        unknown[5][2] = json!(["2/0/0"]);
        assert_eq!(
            decode(&unknown)
                .unwrap()
                .resolve(&sources, &outputs, &limits, 0)
                .err()
                .unwrap()
                .code,
            "disposition_target"
        );
        let mut reason = original.clone();
        reason[5][4] = json!(1);
        assert_eq!(
            decode(&reason)
                .unwrap()
                .resolve(&sources, &outputs, &limits, 0)
                .err()
                .unwrap()
                .code,
            "disposition_reason"
        );
        let mut rebound = original.clone();
        rebound[3][1]["role"] = json!("different-role");
        assert_eq!(
            decode(&rebound)
                .unwrap()
                .resolve(&sources, &outputs, &limits, 0)
                .err()
                .unwrap()
                .code,
            "disposition_owner"
        );
        let mut source = original;
        source[5][0] = json!("0/0/1");
        assert_eq!(
            decode(&source)
                .unwrap()
                .resolve(&sources, &outputs, &limits, 0)
                .err()
                .unwrap()
                .code,
            "disposition_unit"
        );
    }
    #[test]
    fn checked_copy_origin_requires_exact_owner_width_and_relative_offsets() {
        let source = SpanStorage::new("source", regen_core::sha256(b"source"), 2, 4);
        let target = SpanStorage::new("target", regen_core::sha256(b"target"), 7, 9);
        let copy = CheckedCopy {
            source: &source,
            target: &target,
            output_position: 0,
        };
        let mut parent_source = source.clone();
        parent_source.start = 0;
        parent_source.end = 6;
        let mut parent_target = target.clone();
        parent_target.start = 5;
        parent_target.end = 11;
        assert!(copy.covered_by(&parent_source, &parent_target));
        let mut wrong = parent_target.clone();
        wrong.start = 4;
        wrong.end = 10;
        assert!(!copy.covered_by(&parent_source, &wrong));
        let wrong = SpanStorage::new(
            "equal-content-other-occurrence",
            parent_source.digest(),
            parent_source.start,
            parent_source.end,
        );
        assert!(!copy.covered_by(&wrong, &parent_target));
        let wrong = SpanStorage::new(
            parent_source.artifact_id(),
            regen_core::sha256(b"changed"),
            parent_source.start,
            parent_source.end,
        );
        assert!(!copy.covered_by(&wrong, &parent_target));
        let mut wrong = parent_source.clone();
        wrong.start = 3;
        assert!(!copy.covered_by(&wrong, &parent_target));
        let mut wrong = parent_target;
        wrong.end = 12;
        assert!(!copy.covered_by(&parent_source, &wrong));
    }
}
