// SPDX-License-Identifier: Apache-2.0
use crate::Budget;
use regen_core::{
    OutputSink, SinkError, StreamHandle,
    contracts::{Diagnostic, OutputDeclaration},
};
/// Enforces effective DB output/frame/count/diagnostic bounds independently of
/// host buffering. The ordinary host still owns quarantine and installation.
pub(crate) struct BoundedSink<'a, 'b> {
    inner: &'a mut dyn OutputSink,
    budget: &'a Budget<'b>,
    streams: Vec<(StreamHandle, u64, bool)>,
    bytes: u64,
    diagnostics: u64,
}
impl<'a, 'b> BoundedSink<'a, 'b> {
    pub fn new(inner: &'a mut dyn OutputSink, budget: &'a Budget<'b>) -> Self {
        Self {
            inner,
            budget,
            streams: Vec::new(),
            bytes: 0,
            diagnostics: 0,
        }
    }
    fn check(&self) -> std::result::Result<(), SinkError> {
        self.budget.check().map_err(|e| {
            if e.disposition == regen_core::contracts::Disposition::Cancelled {
                SinkError::Cancelled
            } else {
                SinkError::LimitExceeded
            }
        })
    }
}
impl OutputSink for BoundedSink<'_, '_> {
    fn begin(&mut self, d: &OutputDeclaration<'_>) -> std::result::Result<StreamHandle, SinkError> {
        self.check()?;
        if self.streams.len() as u64 >= self.budget.limits.artifacts
            || d.maximum_bytes > self.budget.limits.output_bytes
        {
            return Err(SinkError::LimitExceeded);
        }
        self.streams
            .try_reserve_exact(1)
            .map_err(|_| SinkError::LimitExceeded)?;
        let h = self.inner.begin(d)?;
        if self.streams.iter().any(|(id, _, _)| *id == h) {
            return Err(SinkError::InvalidState);
        }
        self.streams.push((h, d.maximum_bytes, false));
        Ok(h)
    }
    fn write(&mut self, h: StreamHandle, bytes: &[u8]) -> std::result::Result<(), SinkError> {
        self.check()?;
        if bytes.len() as u64 > self.budget.limits.frame_bytes {
            return Err(SinkError::LimitExceeded);
        }
        let total = self
            .bytes
            .checked_add(bytes.len() as u64)
            .ok_or(SinkError::LimitExceeded)?;
        if total > self.budget.limits.output_bytes {
            return Err(SinkError::LimitExceeded);
        }
        let (_, remaining, ended) = self
            .streams
            .iter_mut()
            .find(|(id, _, _)| *id == h)
            .ok_or(SinkError::InvalidState)?;
        if *ended {
            return Err(SinkError::InvalidState);
        }
        let next = remaining
            .checked_sub(bytes.len() as u64)
            .ok_or(SinkError::LimitExceeded)?;
        self.inner.write(h, bytes)?;
        *remaining = next;
        self.bytes = total;
        Ok(())
    }
    fn end(&mut self, h: StreamHandle) -> std::result::Result<(), SinkError> {
        self.check()?;
        let (_, _, ended) = self
            .streams
            .iter_mut()
            .find(|(id, _, _)| *id == h)
            .ok_or(SinkError::InvalidState)?;
        if *ended {
            return Err(SinkError::InvalidState);
        }
        self.inner.end(h)?;
        *ended = true;
        Ok(())
    }
    fn diagnostic(&mut self, d: &Diagnostic<'_>) -> std::result::Result<(), SinkError> {
        self.check()?;
        if self.diagnostics >= self.budget.limits.diagnostics {
            return Err(SinkError::LimitExceeded);
        }
        self.inner.diagnostic(d)?;
        self.diagnostics += 1;
        Ok(())
    }
}
