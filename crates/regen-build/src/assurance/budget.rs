// SPDX-License-Identifier: Apache-2.0
//! One finite budget for all invocations, including contextual comparisons.
//! CPU observation is self + reaped children, not hostile-descendant control.
use super::*;
use std::{
    cell::{Cell, RefCell},
    time::Instant,
};
pub(super) struct Budget {
    limits: Limits,
    start: Instant,
    cpu_start: Option<u64>,
    cpu_observed: Cell<Option<u64>>,
    calls: Cell<u64>,
    streams: Cell<u64>,
    maximum_calls: Cell<u64>,
    read_bytes: Cell<u64>,
    output_bytes: Cell<u64>,
    report_bytes: Cell<u64>,
    outputs: Cell<u64>,
    pub failures: RefCell<Vec<AcceptedArtifact>>,
}
impl Budget {
    pub fn new(limits: &Limits) -> Result<Self> {
        Ok(Self {
            limits: *limits,
            start: Instant::now(),
            cpu_start: cpu_micros()?,
            cpu_observed: Cell::new(None),
            calls: Cell::new(0),
            streams: Cell::new(0),
            maximum_calls: Cell::new(limits.dag_nodes),
            read_bytes: Cell::new(0),
            output_bytes: Cell::new(0),
            report_bytes: Cell::new(0),
            outputs: Cell::new(0),
            failures: RefCell::new(Vec::new()),
        })
    }
    pub fn reserve_calls(&self, maximum: u64) -> Result<()> {
        if maximum == 0 || maximum > self.limits.dag_nodes {
            return Err(Error::limit("whole experiment prebound invocation count"));
        }
        self.maximum_calls.set(maximum);
        Ok(())
    }
    pub fn expired(&self) -> bool {
        self.start.elapsed().as_millis() >= u128::from(self.limits.wall_ms)
    }
    pub fn check(&self, cancel: &dyn Cancellation) -> Result<()> {
        crate::check_cancel(cancel)?;
        if self.expired() {
            return Err(Error::new(
                Disposition::Timeout,
                "experiment_wall",
                "whole experiment wall deadline exceeded",
            ));
        }
        if let (Some(start), Some(now)) = (self.cpu_start, cpu_micros()?) {
            let used = now.saturating_sub(start);
            self.cpu_observed.set(Some(used));
            if used >= self.limits.cpu_ms.saturating_mul(1000) {
                return Err(Error::limit(
                    "whole experiment observed CPU: self + reaped children",
                ));
            }
        }
        Ok(())
    }
    pub fn begin(&self, limits: &Limits, input_streams: u64, framed: bool) -> Result<Limits> {
        if self.expired() {
            return Err(Error::new(
                Disposition::Timeout,
                "experiment_wall",
                "whole experiment wall deadline exceeded",
            ));
        }
        charge(
            &self.calls,
            1,
            self.maximum_calls.get(),
            "whole experiment invocation count",
        )?;
        charge(
            &self.streams,
            input_streams,
            self.limits.streams,
            "whole experiment opened streams",
        )?;
        let mut remaining = *limits;
        remaining.wall_ms = remaining.wall_ms.min(
            self.limits
                .wall_ms
                .saturating_sub(self.start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64),
        );
        if let (Some(start), Some(now)) = (self.cpu_start, cpu_micros()?) {
            let used = now.saturating_sub(start);
            self.cpu_observed.set(Some(used));
            remaining.cpu_ms = remaining
                .cpu_ms
                .min(self.limits.cpu_ms.saturating_sub(used.div_ceil(1000)));
        }
        remaining.output_bytes = remaining.output_bytes.min(
            self.limits
                .output_bytes
                .saturating_sub(self.output_bytes.get()),
        );
        remaining.report_bytes = remaining.report_bytes.min(
            self.limits
                .report_bytes
                .saturating_sub(self.report_bytes.get()),
        );
        remaining.outputs = remaining
            .outputs
            .min(self.limits.outputs.saturating_sub(self.outputs.get()));
        if framed {
            remaining.frames = remaining
                .frames
                .min(self.limits.frames / self.maximum_calls.get());
            if remaining.frames == 0 {
                return Err(Error::limit("whole experiment frame reservation"));
            }
        }
        if remaining.wall_ms == 0 || remaining.cpu_ms == 0 {
            return Err(Error::limit("whole experiment time budget exhausted"));
        }
        Ok(remaining)
    }
    pub fn read(&self, count: u64) -> std::result::Result<(), ReadError> {
        // A held input may be revisited by independently selected stages. The
        // logical inventory is separately limited to input_resource_bytes;
        // total read work is finite under the prebound DAG invocation ceiling.
        let maximum = self
            .limits
            .input_resource_bytes
            .checked_mul(self.limits.dag_nodes)
            .ok_or(ReadError::LimitExceeded)?;
        let next = self
            .read_bytes
            .get()
            .checked_add(count)
            .ok_or(ReadError::LimitExceeded)?;
        if next > maximum || self.expired() {
            return Err(ReadError::LimitExceeded);
        }
        self.read_bytes.set(next);
        Ok(())
    }
    pub fn report(&self, bytes: u64) -> Result<()> {
        charge(
            &self.report_bytes,
            bytes,
            self.limits.report_bytes,
            "whole experiment report/evidence bytes",
        )
    }
    pub fn evidence(&self, artifact: &AcceptedArtifact) -> Result<()> {
        self.report(artifact.metadata.len())
    }
    pub fn complete(&self, outputs: &[AcceptedArtifact]) -> Result<()> {
        charge(
            &self.outputs,
            outputs.len() as u64,
            self.limits.outputs,
            "whole experiment output count",
        )?;
        charge(
            &self.streams,
            outputs.len() as u64,
            self.limits.streams,
            "whole experiment opened streams",
        )?;
        for artifact in outputs {
            charge(
                &self.output_bytes,
                artifact.metadata.len(),
                self.limits.output_bytes,
                "whole experiment emitted bytes",
            )?;
            if artifact.kind == "report" {
                self.evidence(artifact)?;
            }
        }
        Ok(())
    }
    pub fn scope(&self) -> String {
        format!(
            "whole-experiment pre-final-report snapshot: calls={}; prebound_maximum_calls={}; charged_stream_handles={}; charged_reader_bytes={}; emitted_bytes={}; retained_report_bytes={}; wall_ms={}; observed_CPU_us={:?}; framed invocation allowance=selected_frames/prebound_maximum_calls; CPU observation={}; unrelated work can conservatively consume observed CPU; orphan descendants and aggregate hostile RSS/CPU enforcement are not covered",
            self.calls.get(),
            self.maximum_calls.get(),
            self.streams.get(),
            self.read_bytes.get(),
            self.output_bytes.get(),
            self.report_bytes.get(),
            self.start.elapsed().as_millis(),
            self.cpu_observed.get(),
            if self.cpu_start.is_some() {
                "self+reaped children, sequential owned execution"
            } else {
                "unavailable on this target"
            }
        )
    }
}
fn charge(counter: &Cell<u64>, amount: u64, maximum: u64, reason: &str) -> Result<()> {
    let next = counter
        .get()
        .checked_add(amount)
        .ok_or_else(|| Error::limit(reason))?;
    if next > maximum {
        return Err(Error::limit(reason));
    }
    counter.set(next);
    Ok(())
}
pub(super) struct Deadline<'a> {
    pub budget: &'a Budget,
    pub parent: &'a dyn Cancellation,
}
impl Cancellation for Deadline<'_> {
    fn is_cancelled(&self) -> bool {
        self.parent.is_cancelled() || self.budget.expired()
    }
}
pub(super) struct Reader<'a> {
    pub budget: &'a Budget,
    pub inner: &'a dyn ArtifactReader,
}
impl ArtifactReader for Reader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let n = self.inner.read_at(artifact, offset, buffer)?;
        self.budget.read(n as u64)?;
        Ok(n)
    }
}
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[expect(
    unsafe_code,
    reason = "J-PLATFORM: getrusage observes self and reaped children on 64-bit Linux"
)]
fn cpu_micros() -> Result<Option<u64>> {
    use std::ffi::{c_int, c_long};
    #[repr(C)]
    struct Time {
        seconds: c_long,
        micros: c_long,
    }
    #[repr(C)]
    struct Usage {
        user: Time,
        system: Time,
        counters: [c_long; 14],
    }
    unsafe extern "C" {
        fn getrusage(who: c_int, usage: *mut Usage) -> c_int;
    }
    let mut total = 0u64;
    for who in [0, -1] {
        let mut usage = Usage {
            user: Time {
                seconds: 0,
                micros: 0,
            },
            system: Time {
                seconds: 0,
                micros: 0,
            },
            counters: [0; 14],
        };
        // SAFETY: Linux getrusage writes exactly this initialized native long/timeval layout.
        if unsafe { getrusage(who, &mut usage) } != 0 {
            return Err(Error::new(
                Disposition::ProviderError,
                "cpu_observation",
                std::io::Error::last_os_error().to_string(),
            ));
        }
        for time in [usage.user, usage.system] {
            let seconds =
                u64::try_from(time.seconds).map_err(|_| Error::limit("CPU observation"))?;
            let micros = u64::try_from(time.micros).map_err(|_| Error::limit("CPU observation"))?;
            total = total
                .checked_add(
                    seconds
                        .checked_mul(1_000_000)
                        .and_then(|n| n.checked_add(micros))
                        .ok_or_else(|| Error::limit("CPU observation"))?,
                )
                .ok_or_else(|| Error::limit("CPU observation"))?;
        }
    }
    Ok(Some(total))
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn cpu_micros() -> Result<Option<u64>> {
    Ok(None)
}

#[cfg(all(test, target_os = "linux", target_pointer_width = "64"))]
#[test]
fn observed_cpu_time_is_monotonic() -> Result<()> {
    let first = cpu_micros()?;
    assert!(first.is_some() && first <= cpu_micros()?);
    Ok(())
}
