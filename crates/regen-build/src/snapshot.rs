// SPDX-License-Identifier: Apache-2.0
//! One immutable input snapshot representation for ordinary and assurance work.
use crate::{PayloadStore, payload::Payload};
use regen_core::site_accounting::{self as accounting, admit_count};
use regen_core::{
    ArtifactReader, ArtifactStorage, Cancellation, Error, ReadError, Result, contracts::*,
};
use std::collections::BTreeMap;

pub(crate) struct Snapshot {
    pub(crate) entries: BTreeMap<String, (ArtifactStorage, Payload)>,
}
impl Snapshot {
    pub(crate) fn capture(
        artifacts: &[&ArtifactRef<'_>],
        reader: &dyn ArtifactReader,
        store: &PayloadStore,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let mut entries: BTreeMap<String, (ArtifactStorage, Payload)> = BTreeMap::new();
        let mut total = 0u64;
        let mut metadata = 0u64;
        for artifact in artifacts {
            crate::check_cancel(cancel)?;
            regen_core::validate_artifact(artifact)?;
            if let Some((old, _)) = entries.get(artifact.id.0) {
                if !old.matches(artifact) {
                    return Err(Error::invalid(
                        "artifact_conflict",
                        "same artifact ID has inconsistent bindings",
                    ));
                }
                continue;
            }
            total = total
                .checked_add(artifact.bytes)
                .ok_or_else(|| Error::limit("input snapshot bytes"))?;
            admit_count("input snapshot payload bytes", total, limits, |candidate| {
                if store.is_file_backed() {
                    candidate.input_resource_bytes
                } else {
                    candidate
                        .input_resource_bytes
                        .min(candidate.memory_bytes / 8)
                }
            })?;
            admit_count(
                "captured snapshot artifacts",
                entries.len() as u64 + 1,
                limits,
                |candidate| candidate.artifacts.saturating_add(candidate.resources),
            )?;
            let strings = accounting::artifact_strings(artifact) + artifact.id.0.len() as u64;
            metadata = metadata.saturating_add(accounting::snapshot_entry_charge(
                size_of::<(String, ArtifactStorage)>() as u64,
                strings,
            ));
            admit_count(
                "input snapshot metadata bytes",
                metadata,
                limits,
                accounting::snapshot_share,
            )?;
            let payload = store.capture(reader, artifact, limits, cancel)?;
            entries.insert(
                artifact.id.0.to_owned(),
                (ArtifactStorage::from_view(artifact)?, payload),
            );
        }
        Ok(Self { entries })
    }
    pub(crate) fn metadata(&self, id: &str) -> Result<&ArtifactStorage> {
        self.entries
            .get(id)
            .map(|(a, _)| a)
            .ok_or_else(|| Error::missing("frozen artifact unavailable"))
    }
    pub(crate) fn read_bytes(
        &self,
        id: &str,
        maximum: u64,
        cancel: &dyn Cancellation,
    ) -> Result<std::borrow::Cow<'_, [u8]>> {
        self.entries
            .get(id)
            .ok_or_else(|| Error::missing("frozen artifact unavailable"))?
            .1
            .read_bytes(maximum, cancel)
    }
}
impl ArtifactReader for Snapshot {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let (metadata, payload) = self
            .entries
            .get(artifact.id.0)
            .ok_or(ReadError::UnknownHandle)?;
        if !metadata.matches(artifact) {
            return Err(ReadError::ChangedBytes);
        }
        payload.read_at(offset, buffer)
    }
}
