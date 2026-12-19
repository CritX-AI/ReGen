// SPDX-License-Identifier: Apache-2.0
//! Native observations, not primary outputs, frozen Reports, or assurance claims.
use crate::{ProviderRegistry, Registration, StagingSink, bounded_json};
use regen_core::{Error, Result, SinkError, contracts::*};
use serde::{Serialize, Serializer};
use serde_json::value::RawValue;
use std::{cell::RefCell, mem::size_of, ops::Range, rc::Rc};

/// Lossless native failure. Rejection before provider invocation carries an
/// explicitly empty inventory. No implicit conversion discards observations.
#[derive(Debug)]
pub struct EvaluationFailure {
    pub error: Error,
    pub provider_diagnostics: ProviderDiagnostics,
}
impl From<Error> for EvaluationFailure {
    fn from(error: Error) -> Self {
        Self {
            error,
            provider_diagnostics: ProviderDiagnostics::default(),
        }
    }
}
impl std::fmt::Display for EvaluationFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.error, formatter)
    }
}
impl std::error::Error for EvaluationFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

#[derive(Debug, Serialize)]
pub struct ProviderDiagnosticObservation {
    pub request_id: String,
    pub node_id: String,
    pub operation: Box<RawValue>,
    /// Actual common invocation bytes, or the fully written executable INVOKE
    /// object. None means no bounded actual identity was available.
    pub invocation_sha256: Option<String>,
    pub invocation_identity: &'static str,
    pub stage: &'static str,
    /// Host stage, independent of each provider diagnostic's original phase.
    pub phase: DiagnosticPhase,
    pub disposition: Disposition,
    /// Host sink rejection takes precedence without rewriting provider truth.
    pub effective_disposition: Disposition,
    pub sink_rejection: Option<&'static str>,
    /// Complete admitted prefix in provider emission order. Rejected records
    /// never enter this array; sink_rejection distinguishes that failure.
    pub diagnostics: Vec<Box<RawValue>>,
}

#[derive(Debug, Default)]
pub(crate) struct Retention {
    records: Vec<ProviderDiagnosticObservation>,
    count: u64,
    bytes: u64,
    memory: u64,
}

/// A fixed range of native invocation observations. Later registry calls cannot
/// change its membership; taking registry observations moves custody, not bytes.
#[derive(Clone, Default)]
pub struct ProviderDiagnostics(Option<Rc<Snapshot>>);

struct Snapshot {
    retention: Rc<RefCell<Retention>>,
    range: Range<usize>,
}
impl From<ProviderDiagnosticObservation> for ProviderDiagnostics {
    fn from(observation: ProviderDiagnosticObservation) -> Self {
        let retention = Rc::new(RefCell::new(Retention {
            records: vec![observation],
            ..Retention::default()
        }));
        snapshot(&retention, 0)
    }
}
impl ProviderDiagnostics {
    pub fn with_records<T>(
        &self,
        use_records: impl FnOnce(&[ProviderDiagnosticObservation]) -> T,
    ) -> T {
        match &self.0 {
            Some(snapshot) => {
                // Retention only appends, so both offsets captured by snapshot remain valid.
                let retention = snapshot.retention.borrow();
                let (prefix, _) = retention.records.split_at(snapshot.range.end);
                let (_, records) = prefix.split_at(snapshot.range.start);
                use_records(records)
            }
            None => use_records(&[]),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }
    pub fn report_json(&self, maximum: u64) -> Result<Vec<u8>> {
        bounded_json(self, maximum)
    }
}
impl std::fmt::Debug for ProviderDiagnostics {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.with_records(|records| formatter.debug_list().entries(records).finish())
    }
}
impl Serialize for ProviderDiagnostics {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.with_records(|records| records.serialize(serializer))
    }
}
impl ProviderRegistry<'_> {
    /// Inspect unconsumed diagnostic/failure observations, not silent success telemetry.
    pub fn provider_diagnostics(&self) -> ProviderDiagnostics {
        snapshot(&self.diagnostics.borrow(), 0)
    }
    /// Move all unconsumed observations out of the registry. A caller retaining
    /// the returned handle owns that storage; future invocations use a new pool.
    pub fn take_provider_diagnostics(&self) -> ProviderDiagnostics {
        let snapshot = self.provider_diagnostics();
        self.diagnostics
            .replace(Rc::new(RefCell::new(Retention::default())));
        snapshot
    }
}

pub(crate) fn snapshot(retention: &Rc<RefCell<Retention>>, start: usize) -> ProviderDiagnostics {
    let range = start..len(retention);
    if range.is_empty() {
        return ProviderDiagnostics::default();
    }
    ProviderDiagnostics(Some(Rc::new(Snapshot {
        retention: retention.clone(),
        range,
    })))
}
pub(crate) fn len(retention: &Rc<RefCell<Retention>>) -> usize {
    retention.borrow().records.len()
}

/// Count exact common Serialize bytes without allocating or copying content.
pub(crate) fn serialized_len<T: Serialize>(value: &T, maximum: u64) -> Result<u64> {
    struct Count {
        bytes: u64,
        maximum: u64,
    }
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let total = self.bytes.saturating_add(bytes.len() as u64);
            if total > self.maximum {
                return Err(std::io::Error::other(format!(
                    "observed {total}, allowed {}",
                    self.maximum
                )));
            }
            self.bytes = total;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count { bytes: 0, maximum };
    serde_json::to_writer(&mut count, value).map_err(|error| {
        if error.is_io() {
            Error::limit(error.to_string())
        } else {
            Error::invalid("report", error.to_string())
        }
    })?;
    Ok(count.bytes)
}
fn invocation_digest(invocation: &Invocation<'_>, maximum: u64) -> Result<String> {
    struct Hash {
        bytes: u64,
        maximum: u64,
        hash: regen_core::StreamHasher,
    }
    impl std::io::Write for Hash {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let total = self
                .bytes
                .checked_add(bytes.len() as u64)
                .filter(|total| *total <= self.maximum)
                .ok_or_else(|| std::io::Error::other("diagnostic invocation bytes"))?;
            self.hash.update(bytes);
            self.bytes = total;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = Hash {
        bytes: 0,
        maximum,
        hash: regen_core::StreamHasher::new(),
    };
    serde_json::to_writer(&mut writer, invocation)
        .map_err(|_| Error::limit("diagnostic invocation bytes"))?;
    Ok(writer.hash.finish())
}
fn raw<T: Serialize>(value: &T, maximum: u64) -> Result<Box<RawValue>> {
    let bytes = bounded_json(value, maximum)?;
    RawValue::from_string(
        String::from_utf8(bytes)
            .map_err(|_| Error::invalid("diagnostic_encoding", "invalid diagnostic encoding"))?,
    )
    .map_err(|error| Error::invalid("diagnostic_encoding", error.to_string()))
}
fn rejection(error: SinkError) -> &'static str {
    match error {
        SinkError::LimitExceeded => "limit_exceeded",
        SinkError::Cancelled => "cancelled",
        _ => "protocol_error",
    }
}
fn sink_failure(error: SinkError) -> Error {
    match error {
        SinkError::LimitExceeded => Error::limit("provider sink acceptance"),
        SinkError::Cancelled => Error::new(
            Disposition::Cancelled,
            "cancelled",
            "provider sink cancelled",
        ),
        _ => Error::new(
            Disposition::ProtocolError,
            "protocol_error",
            "provider violated sink acceptance",
        ),
    }
}

pub(crate) fn actual_invocation_identity(
    registration: &Registration<'_>,
    invocation: &Invocation<'_>,
) -> (Option<String>, &'static str) {
    #[cfg(feature = "executable")]
    if let Some(provider) = registration.executable {
        let observation = provider.observation();
        return match observation
            .as_ref()
            .and_then(|value| value.invocation_sha256.as_ref())
        {
            Some(digest) => (Some(digest.clone()), "executable_invoke_written"),
            None => (None, "actual_invocation_unavailable"),
        };
    }
    let _ = registration;
    match invocation_digest(invocation, invocation.limits.control_bytes) {
        Ok(digest) => (Some(digest), "compiled_common_serialize"),
        Err(_) => (None, "actual_invocation_unavailable"),
    }
}

pub(crate) fn invoke(
    registry: &ProviderRegistry<'_>,
    registration: &Registration<'_>,
    node_id: &str,
    context: &regen_core::InvocationContext<'_>,
    (stage, phase): (&'static str, DiagnosticPhase),
    aggregate: &Limits,
    sink: &mut StagingSink<'_>,
) -> Result<Disposition> {
    if let Err(error) = crate::check_cancel(context.cancellation) {
        // No dispatch occurred: do not let observer/CLI failure handling attach
        // the preceding invocation's native records to this cancelled attempt.
        #[cfg(feature = "executable")]
        if let Some(provider) = registration.executable {
            provider.clear_observations();
        }
        return Err(error);
    }
    let pool = registry.diagnostics.borrow().clone();
    let retained = pool.borrow();
    let memory_maximum = aggregate.memory_bytes / 8;
    let maximum = aggregate.report_bytes.min(memory_maximum);
    let remaining = maximum.saturating_sub(retained.bytes);
    // Reserve enough for the complete binding before admitting any diagnostic,
    // but do not allocate, retain, hash, or reject a successful silent call.
    let operation_bytes = serialized_len(context.invocation.operation, remaining).ok();
    let binding_bytes = operation_bytes.map(|bytes| {
        bytes
            .saturating_add(6 * (context.invocation.request_id.0.len() + node_id.len()) as u64)
            .saturating_add(1024)
    });
    let memory = binding_bytes.map(|bytes| {
        bytes
            .saturating_mul(4)
            .saturating_add(8 * size_of::<ProviderDiagnosticObservation>() as u64)
    });
    let binding_fits = binding_bytes.is_some_and(|bytes| bytes <= remaining)
        && memory.is_some_and(|bytes| retained.memory.saturating_add(bytes) <= memory_maximum);
    sink.diagnostic_maximum = sink
        .diagnostic_maximum
        .min(aggregate.diagnostics.saturating_sub(retained.count));
    sink.diagnostic_byte_maximum = sink.diagnostic_byte_maximum.min(if binding_fits {
        remaining - binding_bytes.unwrap()
    } else {
        0
    });
    sink.diagnostic_memory_maximum = sink.diagnostic_memory_maximum.min(if binding_fits {
        memory_maximum - retained.memory - memory.unwrap()
    } else {
        0
    });
    drop(retained);
    #[cfg(feature = "executable")]
    let result = if let Some(executable) = registration.executable {
        executable.invoke_checked(context, sink)
    } else {
        Ok(registration.provider.invoke(context, sink))
    };
    #[cfg(not(feature = "executable"))]
    let result: Result<Disposition> = Ok(registration.provider.invoke(context, sink));
    let disposition = result
        .as_ref()
        .copied()
        .unwrap_or_else(|error| error.disposition);
    let host_failure = sink.failure.map(|error| {
        sink.failure_detail
            .take()
            .unwrap_or_else(|| sink_failure(error))
            .in_phase(phase)
    });
    if disposition == Disposition::Completed && sink.diagnostics == 0 && host_failure.is_none() {
        return Ok(disposition);
    }
    // If the binding cannot fit, no diagnostic could have been admitted above.
    // Previously retained records stay intact; this is a truthful retention
    // failure, never a lossy successful return.
    if !binding_fits {
        return result.and_then(|_| {
            Err(Error::limit("aggregate diagnostic observation storage").in_phase(phase))
        });
    }
    let operation = raw(context.invocation.operation, operation_bytes.unwrap())?;
    let (invocation_sha256, invocation_identity) =
        actual_invocation_identity(registration, context.invocation);
    let mut retained = pool.borrow_mut();
    retained.count += sink.diagnostics;
    retained.bytes += binding_bytes.unwrap() + sink.diagnostic_bytes;
    retained.memory += memory.unwrap() + sink.diagnostic_memory;
    retained.records.push(ProviderDiagnosticObservation {
        request_id: context.invocation.request_id.0.into(),
        node_id: node_id.into(),
        operation,
        invocation_sha256,
        invocation_identity,
        stage,
        phase,
        disposition,
        effective_disposition: host_failure
            .as_ref()
            .map_or(disposition, |error| error.disposition),
        sink_rejection: sink.failure.map(rejection),
        diagnostics: std::mem::take(&mut sink.retained_diagnostics),
    });
    drop(retained);
    if let Some(error) = host_failure {
        return Err(error);
    }
    result
}

/// Typed borrowed values already enforce enums and shape. Validate the frozen
/// common Diagnostic/Span/UnitRef scalar and population semantics before encoding.
fn validate(diagnostic: &Diagnostic<'_>) -> std::result::Result<(), SinkError> {
    fn text(text: &str) -> bool {
        text.chars().take(16_385).count() <= 16_384
    }
    fn span(span: &Span<'_>) -> bool {
        regen_core::valid_id(span.artifact_id.0)
            && regen_core::valid_digest(span.sha256.0)
            && span.start <= span.end
            && span.end <= 2_147_483_648
    }
    if !regen_core::valid_id(diagnostic.code.0)
        || !text(diagnostic.message.0)
        || diagnostic.related_ids.len() > 128
        || diagnostic.spans.len() > 128
        || diagnostic.units.len() > 128
    {
        return Err(SinkError::InvalidState);
    }
    for (index, id) in diagnostic.related_ids.iter().enumerate() {
        if !regen_core::valid_id(id.0)
            || diagnostic.related_ids[..index]
                .iter()
                .any(|other| other.0 == id.0)
        {
            return Err(SinkError::InvalidState);
        }
    }
    if diagnostic.spans.iter().any(|value| !span(value))
        || diagnostic.units.iter().any(|unit| {
            !regen_core::valid_id(unit.id.0)
                || !regen_core::valid_version(unit.universe_version.0)
                || unit.occurrence.0 > 9_007_199_254_740_991
                || unit.path.len() > 64
                || unit.path.iter().any(|part| !text(part.0))
                || unit.span.is_some_and(|value| !span(value))
        })
    {
        return Err(SinkError::InvalidState);
    }
    Ok(())
}
pub(crate) fn admit(
    sink: &mut StagingSink<'_>,
    diagnostic: &Diagnostic<'_>,
) -> std::result::Result<(), SinkError> {
    validate(diagnostic)?;
    if sink.diagnostics >= sink.diagnostic_maximum {
        return Err(SinkError::LimitExceeded);
    }
    let remaining = sink
        .diagnostic_byte_maximum
        .checked_sub(sink.diagnostic_bytes)
        .ok_or(SinkError::LimitExceeded)?;
    let bytes = serialized_len(diagnostic, remaining.saturating_sub(1))
        .map_err(|_| SinkError::LimitExceeded)?;
    if remaining == 0 {
        return Err(SinkError::LimitExceeded);
    }
    // Raw JSON has no decoded tree. Charge bytes and container growth before
    // either allocation; no content is truncated or selected by severity.
    let memory = bytes
        .saturating_mul(4)
        .saturating_add(8 * size_of::<Box<RawValue>>() as u64);
    if sink.diagnostic_memory.saturating_add(memory) > sink.diagnostic_memory_maximum {
        return Err(SinkError::LimitExceeded);
    }
    let value = raw(diagnostic, bytes).map_err(|error| crate::payload_sink_error(&error))?;
    sink.retained_diagnostics.push(value);
    sink.diagnostics += 1;
    sink.diagnostic_bytes += bytes + 1; // Array separator, including the first slot.
    sink.diagnostic_memory += memory;
    Ok(())
}
