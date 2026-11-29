// SPDX-License-Identifier: Apache-2.0
//! Shared exact-document loading and bounded model output emission.
use crate::{Declaration, Emitted, contracts::*, wire};
use regen_core::{ArtifactReader, Cancellation, Result};
use serde::Serialize;
pub(crate) fn load(
    d: &BoundDocument<'_>,
    expected: &regen_core::BindingStorage,
    reader: &dyn ArtifactReader,
    maximum: usize,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if d.schema.id.0 != expected.id()
        || d.schema.version.0 != expected.version()
        || d.schema.sha256.0 != expected.digest()
        || d.artifact.media_type != "application/json"
    {
        return Err(wire::mismatch());
    }
    crate::read_exact(
        d.artifact,
        reader,
        (maximum as u64)
            .min(limits.memory_bytes)
            .min(limits.stream_bytes),
        cancel,
    )
}
pub(crate) fn emit_document<T: Serialize>(
    d: &Declaration,
    schema: &regen_core::BindingStorage,
    value: &T,
    out: &mut Vec<Emitted>,
    budget: &mut OutputBudget<'_>,
) -> Result<wire::Document> {
    let output = budget.emit(d, value)?;
    let document = wire::Document {
        artifact: output.artifact.clone(),
        schema: schema.clone(),
    };
    out.push(output);
    Ok(document)
}
pub(crate) struct OutputBudget<'a> {
    limits: &'a Limits,
    total: u64,
    reports: u64,
    capacity: u64,
}
impl<'a> OutputBudget<'a> {
    pub(crate) fn new(limits: &'a Limits) -> Self {
        Self {
            limits,
            total: 0,
            reports: 0,
            capacity: 0,
        }
    }
    pub(crate) fn emit<T: Serialize>(
        &mut self,
        declaration: &Declaration,
        value: &T,
    ) -> Result<Emitted> {
        let report = declaration.kind == crate::DeclarationKind::Report;
        let mut maximum = declaration
            .maximum_bytes
            .min(self.limits.stream_bytes)
            .min(self.limits.output_bytes.saturating_sub(self.total))
            .min(crate::MAX_BUNDLE as u64);
        if report {
            maximum = maximum.min(self.limits.report_bytes.saturating_sub(self.reports));
        }
        let bytes = crate::json_bounded(
            value,
            maximum,
            self.limits.memory_bytes.saturating_sub(self.capacity),
        )?;
        let artifact = regen_core::ArtifactStorage::capture(
            &declaration.id,
            &declaration.role,
            &declaration.media_type,
            declaration.profile.clone(),
            &bytes,
        )?;
        self.total += bytes.len() as u64;
        self.capacity += bytes.capacity() as u64;
        if report {
            self.reports += bytes.len() as u64;
        }
        Ok(Emitted { artifact, bytes })
    }
}
