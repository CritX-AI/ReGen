// SPDX-License-Identifier: Apache-2.0
//! Borrowed exact-ID and occurrence indexes over independently admitted units.
//! Dictionary positions are delivery references, never substitute identities.
use super::{ArtifactStorage, Error, Limits, Result, SpanStorage, UnitStorage};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct UnitIndex<'a> {
    ids: Vec<&'a UnitStorage>,
    occurrences: Vec<(usize, usize)>,
    artifacts: &'a [&'a ArtifactStorage],
    artifact_index: BTreeMap<&'a str, usize>,
    nullable_owners: &'a BTreeMap<String, String>,
}
impl<'a> UnitIndex<'a> {
    pub(crate) fn new(
        units: impl Iterator<Item = &'a UnitStorage>,
        count: usize,
        nullable_owners: &'a BTreeMap<String, String>,
        artifacts: &'a [&'a ArtifactStorage],
        limits: &Limits,
    ) -> Result<Self> {
        let bytes = (count as u64)
            .checked_mul((size_of::<&UnitStorage>() + size_of::<(usize, usize)>()) as u64)
            .and_then(|bytes| bytes.checked_add((artifacts.len() as u64).saturating_mul(128)))
            .ok_or_else(|| Error::limit("unit reference index overflow"))?;
        if count as u64 > limits.units || bytes > limits.memory_bytes / 8 {
            return Err(Error::limit("unit reference indexes"));
        }
        let mut artifact_index = BTreeMap::new();
        for (index, artifact) in artifacts.iter().enumerate() {
            if artifact_index.insert(artifact.id(), index).is_some() {
                return Err(Error::invalid(
                    "unit_owner",
                    "duplicate indexed artifact occurrence",
                ));
            }
        }
        let mut ids = Vec::with_capacity(count);
        let mut occurrences = Vec::with_capacity(count);
        for unit in units {
            if ids.len() == count {
                return Err(Error::limit("unit reference count changed"));
            }
            ids.push(unit);
        }
        if ids.len() != count {
            return Err(Error::invalid(
                "unit_population",
                "unit reference population changed",
            ));
        }
        ids.sort_unstable_by(|left, right| left.id.cmp(&right.id));
        if ids.windows(2).any(|pair| pair[0].id == pair[1].id) {
            return Err(Error::invalid(
                "unit_identity",
                "repeated independently extracted unit ID",
            ));
        }
        for (position, unit) in ids.iter().enumerate() {
            let owner = unit
                .span
                .as_ref()
                .map(SpanStorage::artifact_id)
                .or_else(|| nullable_owners.get(&unit.id).map(String::as_str))
                .ok_or_else(|| {
                    Error::invalid(
                        "unit_owner",
                        "unit lacks independently bound artifact ownership",
                    )
                })?;
            let index = *artifact_index.get(owner).ok_or_else(|| {
                Error::invalid(
                    "unit_owner",
                    "unit owner absent from actual artifact population",
                )
            })?;
            occurrences.push((index, position));
        }
        occurrences.sort_unstable_by(|left, right| key(*left, &ids).cmp(&key(*right, &ids)));
        if occurrences
            .windows(2)
            .any(|pair| key(pair[0], &ids) == key(pair[1], &ids))
        {
            return Err(Error::invalid(
                "source_occurrence",
                "repeated independently extracted occurrence",
            ));
        }
        Ok(Self {
            ids,
            occurrences,
            artifacts,
            artifact_index,
            nullable_owners,
        })
    }
    fn position(&self, id: &str) -> Option<usize> {
        self.ids
            .binary_search_by(|unit| unit.id.as_str().cmp(id))
            .ok()
    }
    pub(crate) fn len(&self) -> usize {
        self.ids.len()
    }
    pub(crate) fn indexed_units(&self) -> impl Iterator<Item = (usize, &'a UnitStorage)> + Clone {
        self.ids.iter().copied().enumerate()
    }
    pub(crate) fn get(&self, id: &str) -> Option<&&'a UnitStorage> {
        self.position(id).map(|index| &self.ids[index])
    }
    pub(crate) fn indexed(&self, id: &str) -> Option<(usize, &'a UnitStorage)> {
        self.position(id).map(|index| (index, self.ids[index]))
    }
    pub(crate) fn artifacts(&self) -> &'a [&'a ArtifactStorage] {
        self.artifacts
    }
    pub(crate) fn owner(&self, unit: &'a UnitStorage) -> Option<&'a str> {
        unit.span
            .as_ref()
            .map(SpanStorage::artifact_id)
            .or_else(|| self.nullable_owners.get(&unit.id).map(String::as_str))
    }
    pub(crate) fn retained_bytes(&self) -> u64 {
        (self.ids.capacity() * size_of::<&UnitStorage>()
            + self.occurrences.capacity() * size_of::<(usize, &UnitStorage)>()
            + self.artifact_index.len() * 128) as u64
    }
    pub(crate) fn admit_dictionary(&self, dictionary: &[ArtifactStorage]) -> Result<()> {
        if dictionary.len() > self.artifacts.len() {
            return Err(Error::invalid(
                "disposition_owner",
                "artifact dictionary exceeds actual owner population",
            ));
        }
        let mut seen = BTreeSet::new();
        for artifact in dictionary {
            let actual = self
                .artifact_index
                .get(artifact.id())
                .map(|index| self.artifacts[*index])
                .ok_or_else(|| {
                    Error::invalid("disposition_owner", "unknown compact artifact owner")
                })?;
            if !seen.insert(artifact.id()) || !actual.with_view(|view| artifact.matches(view)) {
                return Err(Error::invalid(
                    "disposition_owner",
                    "duplicate or rebound compact artifact owner",
                ));
            }
        }
        Ok(())
    }
    /// Callers first admit the entire immutable dictionary; every queried
    /// occurrence is also checked before any infallible record iterator is used.
    pub(crate) fn occurrence(
        &self,
        dictionary: &[ArtifactStorage],
        version: &str,
        reference: regen_core::unit_identity::OccurrenceRef,
    ) -> Option<(usize, &'a UnitStorage)> {
        let artifact = dictionary.get(reference.owner)?;
        let owner = *self.artifact_index.get(artifact.id())?;
        let query = (owner, version, reference.universe, reference.occurrence);
        let index = self
            .occurrences
            .binary_search_by(|entry| key(*entry, &self.ids).cmp(&query))
            .ok()?;
        let position = self.occurrences[index].1;
        Some((position, self.ids[position]))
    }
}
fn key<'a>(
    (owner, position): (usize, usize),
    ids: &[&'a UnitStorage],
) -> (usize, &'a str, regen_core::contracts::Universe, u64) {
    let unit = ids[position];
    (
        owner,
        unit.universe_version.as_str(),
        unit.universe,
        unit.occurrence,
    )
}
