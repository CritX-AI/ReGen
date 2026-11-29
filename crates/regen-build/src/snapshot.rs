// SPDX-License-Identifier: Apache-2.0
//! One immutable input snapshot representation for ordinary and assurance work.
use crate::{PayloadStore, payload::Payload};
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
            if total > limits.input_resource_bytes
                || (!store.is_file_backed() && total > limits.memory_bytes / 8)
                || entries.len() as u64 >= limits.artifacts.saturating_add(limits.resources)
                || (entries.len() as u64 + 1).saturating_mul(4096) > limits.memory_bytes / 16
            {
                return Err(Error::limit("input snapshot custody"));
            }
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
