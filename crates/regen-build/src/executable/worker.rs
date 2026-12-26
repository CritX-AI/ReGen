// SPDX-License-Identifier: Apache-2.0
//! Invocation-scoped native workers. This is not an adapter protocol or registry.
//! Fixed launches use ordinary explicit registrations and the existing target
//! containment backend. Opened identities do not prove immutable loaded bytes.
use super::{LOAD_LIMITATION, Registration, RuntimeMember, open_runtime_members};
use regen_core::{Cancellation, Error, Result, contracts::*};
use serde::Serialize;
use std::{
    fs::File,
    time::{Duration, Instant},
};

#[derive(Debug, Serialize)]
pub struct RawCustodyObservation {
    pub registration_sha256: Vec<String>,
    pub opened_members: Vec<RuntimeMember>,
    pub effective_limits: Limits,
    pub isolation: &'static str,
    pub limitations: &'static str,
}
#[derive(Debug, Serialize)]
pub struct RawProcessObservation {
    pub worker: usize,
    /// Selected reservation bound; launch failure does not prove installation.
    pub address_space_bytes: Option<u64>,
    /// Selected native mechanism, never a memory-usage or RSS observation.
    pub native_memory_control: &'static str,
    pub input_bytes: u64,
    pub input_sha256: String,
    pub input_bytes_sent: u64,
    pub stdout_bytes: u64,
    pub stdout_sha256: String,
    pub stderr_bytes: u64,
    pub stderr_sha256: String,
    pub exit_code: Option<i32>,
    pub root_reaped: bool,
    pub stdout_eof: bool,
    pub stderr_eof: bool,
    pub termination_signal_accepted: bool,
    pub cancelled: bool,
    pub elapsed_ms: u64,
    pub completed: bool,
    pub failure_code: Option<&'static str>,
    /// Only rejected transport calls retain partial bytes here. Successful
    /// transport transfers its buffers to RawProcessResult without copying.
    pub partial_stdout: Vec<u8>,
    pub partial_stderr: Vec<u8>,
}
#[derive(Debug)]
pub struct RawProcessResult {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_code: Option<i32>,
    pub completed: bool,
}
pub struct RawInvocation<'a> {
    registrations: Vec<&'a Registration>,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    started: Instant,
    files: Vec<File>,
    custody: RawCustodyObservation,
    observations: Vec<RawProcessObservation>,
    failed: bool,
}
impl std::fmt::Debug for RawInvocation<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawInvocation")
            .field("registrations", &self.registrations.len())
            .field("files", &self.files.len())
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}
fn check(started: Instant, limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(Error::new(
            Disposition::Cancelled,
            "cancelled",
            "native worker invocation cancelled",
        ));
    }
    if started.elapsed() >= Duration::from_millis(limits.wall_ms) {
        return Err(Error::new(
            Disposition::Timeout,
            "worker_timeout",
            "native worker invocation deadline includes custody and all calls",
        ));
    }
    Ok(())
}
impl<'a> RawInvocation<'a> {
    pub fn open(
        registration: &'a Registration,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
    ) -> Result<Self> {
        Self::open_workers(&[registration], limits, cancel)
    }
    pub fn open_workers(
        registrations: &[&'a Registration],
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
    ) -> Result<Self> {
        let started = Instant::now();
        limits.validate()?;
        check(started, limits, cancel)?;
        if registrations.is_empty() || registrations.len() as u64 > limits.resources {
            return Err(Error::limit("native worker registration count"));
        }
        let mut registration_sha256 = Vec::with_capacity(registrations.len());
        for registration in registrations {
            check(started, limits, cancel)?;
            registration.validate(limits)?;
            registration_sha256.push(regen_core::sha256(&crate::bounded_json(
                registration,
                limits.control_bytes,
            )?));
        }
        let (files, opened_members) = open_runtime_members(
            registrations
                .iter()
                .flat_map(|registration| registration.members.iter()),
            limits,
            || check(started, limits, cancel),
        )?;
        check(started, limits, cancel)?;
        Ok(Self {
            registrations: registrations.to_vec(),
            limits,
            cancel,
            started,
            files,
            custody: RawCustodyObservation {
                registration_sha256,
                opened_members,
                effective_limits: *limits,
                isolation: super::ISOLATION,
                limitations: LOAD_LIMITATION,
            },
            observations: Vec::new(),
            failed: false,
        })
    }
    pub fn custody(&self) -> &RawCustodyObservation {
        &self.custody
    }
    pub fn observations(&self) -> &[RawProcessObservation] {
        &self.observations
    }
    fn reserve_observation(&mut self) -> Result<()> {
        let slot = size_of::<RawProcessObservation>() as u64;
        // Three fixed SHA-256 strings per observation, in addition to the
        // typed Vec slots. Partial buffers move here only on terminal failure
        // and are covered by the separately admitted raw-buffer allowance.
        let maximum = self.limits.memory_bytes / 16;
        let count = self
            .observations
            .len()
            .checked_add(1)
            .ok_or_else(|| Error::limit("native observation count"))?;
        let digests = (count as u64)
            .checked_mul(3 * 64)
            .ok_or_else(|| Error::limit("native observation identities"))?;
        let capacity = self.observations.capacity();
        if count > capacity {
            let ceiling = maximum / (slot + 3 * 64);
            let target = count.max(capacity.saturating_mul(2)).min(
                usize::try_from(ceiling)
                    .map_err(|_| Error::limit("native observation capacity"))?,
            );
            let peak = (capacity as u64)
                .checked_add(target as u64)
                .and_then(|slots| slots.checked_mul(slot))
                .and_then(|bytes| bytes.checked_add(digests));
            if target < count || peak.is_none_or(|bytes| bytes > maximum) {
                return Err(Error::limit("native observation retained metadata"));
            }
            self.observations
                .try_reserve_exact(target - self.observations.len())
                .map_err(|_| Error::limit("native observation allocation"))?;
        }
        if (self.observations.capacity() as u64)
            .checked_mul(slot)
            .and_then(|bytes| bytes.checked_add(digests))
            .is_none_or(|bytes| bytes > maximum)
        {
            return Err(Error::limit("native observation retained metadata"));
        }
        Ok(())
    }
    pub fn run(
        &mut self,
        input: &[u8],
        stdout_max: u64,
        stderr_max: u64,
    ) -> Result<RawProcessResult> {
        self.run_worker(0, input, stdout_max, stderr_max)
    }
    pub fn run_worker(
        &mut self,
        worker: usize,
        input: &[u8],
        stdout_max: u64,
        stderr_max: u64,
    ) -> Result<RawProcessResult> {
        if self.failed {
            return Err(Error::invalid(
                "worker_state",
                "native invocation already failed",
            ));
        }
        check(self.started, self.limits, self.cancel)?;
        let registration = *self.registrations.get(worker).ok_or_else(|| {
            Error::invalid(
                "worker_index",
                "worker is not in the admitted fixed launch set",
            )
        })?;
        if input.len() as u64 > self.limits.input_resource_bytes
            || input.len() as u64 > self.limits.stream_bytes
            || stdout_max > self.limits.stream_bytes.min(self.limits.output_bytes)
            || stderr_max > self.limits.stderr_bytes
            || stdout_max
                .checked_add(stderr_max)
                .is_none_or(|n| n > self.limits.memory_bytes / 4)
            || self.observations.len() as u64
                >= self.limits.frames.min(self.limits.report_bytes / 1024)
        {
            return Err(Error::limit("native worker buffers/call observations"));
        }
        self.reserve_observation()?;
        let mut observation = RawProcessObservation {
            worker,
            address_space_bytes: registration.address_space_bytes,
            native_memory_control: super::NATIVE_MEMORY_CONTROL,
            input_bytes: input.len() as u64,
            input_sha256: regen_core::sha256(input),
            input_bytes_sent: 0,
            stdout_bytes: 0,
            stdout_sha256: String::new(),
            stderr_bytes: 0,
            stderr_sha256: String::new(),
            exit_code: None,
            root_reaped: false,
            stdout_eof: false,
            stderr_eof: false,
            termination_signal_accepted: false,
            cancelled: false,
            elapsed_ms: 0,
            completed: false,
            failure_code: None,
            partial_stdout: Vec::new(),
            partial_stderr: Vec::new(),
        };
        let mut output = RawProcessResult {
            stdout: Vec::new(),
            stderr: Vec::new(),
            exit_code: None,
            completed: false,
        };
        let result = native::run(
            self,
            registration,
            input,
            stdout_max,
            stderr_max,
            &mut output,
            &mut observation,
        );
        observation.elapsed_ms = self.started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        observation.stdout_bytes = output.stdout.len() as u64;
        observation.stdout_sha256 = regen_core::sha256(&output.stdout);
        observation.stderr_bytes = output.stderr.len() as u64;
        observation.stderr_sha256 = regen_core::sha256(&output.stderr);
        observation.cancelled = self.cancel.is_cancelled();
        let result = if observation.cancelled {
            Err(Error::new(
                Disposition::Cancelled,
                "cancelled",
                "native worker invocation cancelled",
            ))
        } else {
            result
        };
        observation.completed = result.is_ok() && output.completed;
        observation.failure_code = result.as_ref().err().map(|error| error.code);
        if result.is_err() {
            self.failed = true;
            observation.partial_stdout = std::mem::take(&mut output.stdout);
            observation.partial_stderr = std::mem::take(&mut output.stderr);
        }
        self.observations.push(observation);
        result.map(|()| output)
    }
}

#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
))]
mod native {
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    use super::super::linux as platform;
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    use super::super::macos as platform;
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    use super::super::windows as platform;
    use super::*;
    #[cfg(windows)]
    use platform::AsRawFd;
    #[cfg(target_os = "macos")]
    use std::os::fd::AsRawFd;
    use std::{
        io::{self, Read, Write},
        process::{Child, ExitStatus},
    };

    fn io_error(error: io::Error) -> Error {
        Error::new(Disposition::ProviderError, "worker_io", error.to_string())
    }
    struct Guard {
        child: Child,
        grace: Duration,
        finished: bool,
    }
    impl Guard {
        fn stop(&mut self, observation: &mut RawProcessObservation) -> Result<Option<ExitStatus>> {
            observation.termination_signal_accepted |= platform::signal_group(&self.child, 15);
            let until = Instant::now();
            let mut exit = None;
            while until.elapsed() < self.grace {
                exit = self.child.try_wait().map_err(io_error)?;
                if exit.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            // Always terminate remaining descendants, even after the root exits.
            observation.termination_signal_accepted |= platform::signal_group(&self.child, 9);
            let until = Instant::now();
            while exit.is_none() && until.elapsed() < self.grace {
                exit = self.child.try_wait().map_err(io_error)?;
                if exit.is_none() {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            observation.root_reaped = exit.is_some();
            observation.exit_code = exit.and_then(|status| status.code());
            platform::finish(&self.child);
            self.finished = true;
            Ok(exit)
        }
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            if !self.finished {
                platform::signal_group(&self.child, 9);
                let until = Instant::now();
                while until.elapsed() < self.grace {
                    match self.child.try_wait() {
                        Ok(Some(_)) | Err(_) => break,
                        Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                    }
                }
                platform::finish(&self.child);
            }
        }
    }
    fn read_once(
        port: &mut impl Read,
        bytes: &mut Vec<u8>,
        maximum: u64,
        eof: &mut bool,
        buffer: &mut [u8],
    ) -> Result<()> {
        if *eof {
            return Ok(());
        }
        match port.read(buffer) {
            Ok(0) => *eof = true,
            Ok(n) => {
                let new = (bytes.len() as u64)
                    .checked_add(n as u64)
                    .ok_or_else(|| Error::limit("native worker output"))?;
                if new > maximum {
                    return Err(Error::limit("native worker output"));
                }
                if new > bytes.capacity() as u64 {
                    let capacity = new
                        .max((bytes.capacity() as u64).saturating_mul(2))
                        .min(maximum);
                    bytes
                        .try_reserve_exact(
                            usize::try_from(capacity)
                                .map_err(|_| Error::limit("native worker allocation"))?
                                - bytes.len(),
                        )
                        .map_err(|_| Error::limit("native worker allocation"))?;
                }
                bytes.extend_from_slice(&buffer[..n]);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(io_error(error)),
        }
        Ok(())
    }
    pub(super) fn run(
        session: &RawInvocation<'_>,
        registration: &Registration,
        input: &[u8],
        stdout_max: u64,
        stderr_max: u64,
        output: &mut RawProcessResult,
        observation: &mut RawProcessObservation,
    ) -> Result<()> {
        check(session.started, session.limits, session.cancel)?;
        let child = platform::launch(
            &registration.executable,
            &registration.argv,
            &session.files,
            #[cfg(target_os = "macos")]
            &session.custody.opened_members,
            session.limits,
            registration.address_space_bytes,
        )?;
        let mut child = Guard {
            child,
            grace: Duration::from_millis(session.limits.kill_grace_ms),
            finished: false,
        };
        let process = (|| -> Result<()> {
            let (stdin, mut stdout, mut stderr) = platform::pipes(&mut child.child)?;
            platform::nonblocking(&stdin)?;
            platform::nonblocking(&stdout)?;
            platform::nonblocking(&stderr)?;
            let mut stdin = Some(stdin);
            let mut buffer = [0u8; 65_536];
            loop {
                check(session.started, session.limits, session.cancel)?;
                read_once(
                    &mut stdout,
                    &mut output.stdout,
                    stdout_max,
                    &mut observation.stdout_eof,
                    &mut buffer,
                )?;
                read_once(
                    &mut stderr,
                    &mut output.stderr,
                    stderr_max,
                    &mut observation.stderr_eof,
                    &mut buffer[..4096],
                )?;
                if let Some(port) = stdin.as_mut() {
                    let at = observation.input_bytes_sent as usize;
                    if at < input.len() {
                        match port.write(&input[at..]) {
                            Ok(0) => {
                                stdin = None;
                            }
                            Ok(n) => observation.input_bytes_sent += n as u64,
                            Err(error)
                                if matches!(
                                    error.kind(),
                                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                                ) => {}
                            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                                stdin = None;
                            }
                            Err(error) => return Err(io_error(error)),
                        }
                    } else if platform::drained(port) {
                        stdin = None; // EOF is part of the worker request protocol.
                    }
                }
                if observation.stdout_eof
                    && observation.stderr_eof
                    && let Some(exit) = child.child.try_wait().map_err(io_error)?
                {
                    observation.root_reaped = true;
                    observation.exit_code = exit.code();
                    output.exit_code = exit.code();
                    output.completed =
                        exit.success() && observation.input_bytes_sent == input.len() as u64;
                    check(session.started, session.limits, session.cancel)?;
                    return Ok(());
                }
                #[cfg(target_os = "linux")]
                platform::wait(
                    (!observation.stdout_eof).then_some(&stdout),
                    (!observation.stderr_eof).then_some(&stderr),
                    stdin.as_ref(),
                )?;
                #[cfg(not(target_os = "linux"))]
                {
                    let mut fds = [
                        platform::PollFd {
                            fd: if observation.stdout_eof {
                                -1
                            } else {
                                stdout.as_raw_fd()
                            },
                            events: platform::IN,
                            revents: 0,
                        },
                        platform::PollFd {
                            fd: if observation.stderr_eof {
                                -1
                            } else {
                                stderr.as_raw_fd()
                            },
                            events: platform::IN,
                            revents: 0,
                        },
                        platform::PollFd {
                            fd: stdin.as_ref().map_or(-1, |port| port.as_raw_fd()),
                            events: platform::OUT,
                            revents: 0,
                        },
                    ];
                    platform::wait(&mut fds)?;
                }
            }
        })();
        let stopped = child.stop(observation);
        if let Ok(exit) = &stopped {
            output.exit_code = exit.and_then(|status| status.code());
        }
        process?;
        if stopped?.is_none() {
            return Err(Error::new(
                Disposition::ProviderError,
                "worker_reap",
                "native root was not reaped within the bounded termination grace",
            ));
        }
        Ok(())
    }
}
#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
)))]
mod native {
    use super::*;
    pub(super) fn run(
        _: &RawInvocation<'_>,
        _: &Registration,
        _: &[u8],
        _: u64,
        _: u64,
        _: &mut RawProcessResult,
        _: &mut RawProcessObservation,
    ) -> Result<()> {
        Err(Error::new(
            Disposition::Unsupported,
            "isolation_unavailable",
            "no native worker backend for selected target",
        ))
    }
}
