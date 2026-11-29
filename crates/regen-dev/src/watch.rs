// SPDX-License-Identifier: Apache-2.0
use crate::{Generation, Installation, Installed, Outcome, Route, Status, View};
use regen_build::{
    AcceptedGeneration,
    host::{HostRoot, InstallOutcome, RecoveryAction},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits, sha256};
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
}
impl Cancellation for Cancel {
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
#[derive(Clone, Debug)]
pub struct Sources {
    pub paths: Vec<String>,
    pub maximum_bytes: u64,
}
#[derive(Clone, Debug)]
pub struct CapturedSource {
    pub path: String,
    pub bytes: Arc<[u8]>,
    pub sha256: String,
}
impl Sources {
    pub fn capture(&self, host: &HostRoot) -> Result<Vec<CapturedSource>> {
        if self.paths.is_empty()
            || self.paths.len() > 256
            || self.maximum_bytes == 0
            || self.maximum_bytes > 16 * 1024 * 1024
        {
            return Err(Error::limit("explicit source inventory"));
        }
        let mut unique = BTreeSet::new();
        let mut remaining = self.maximum_bytes;
        self.paths
            .iter()
            .map(|path| {
                if !unique.insert(path) {
                    return Err(Error::invalid("view_sources", "duplicate source"));
                }
                let bytes = host.capture(path, remaining)?;
                remaining = remaining
                    .checked_sub(bytes.len() as u64)
                    .ok_or_else(|| Error::limit("source bytes"))?;
                Ok(CapturedSource {
                    path: path.clone(),
                    sha256: sha256(&bytes),
                    bytes: bytes.into(),
                })
            })
            .collect()
    }
    pub fn observe(&self, host: &HostRoot) -> Result<Vec<String>> {
        Ok(self
            .capture(host)?
            .into_iter()
            .map(|source| source.sha256)
            .collect())
    }
}
/// Native build result; observations are not publicly served status fields.
pub struct Built {
    pub generation: AcceptedGeneration,
    pub provider_diagnostics: regen_build::ProviderDiagnostics,
}
/// One bounded native tick observation, owned by the caller without an
/// acknowledgement gate, mutable side slot, or cross-tick retention.
#[derive(Debug)]
pub struct Tick {
    pub changed: bool,
    pub provider_diagnostics: regen_build::ProviderDiagnostics,
}
/// Trusted in-process code, not a sandbox. Must honor cancellation promptly;
/// there is no safe forced termination of arbitrary native callback code.
pub trait Builder {
    /// Refresh an explicitly declared configuration closure before capture.
    /// Errors keep the previous published generation; no discovery is implied.
    fn sources(&mut self, _host: &HostRoot, current: &Sources) -> Result<Sources> {
        Ok(current.clone())
    }
    /// Configuration-driven builders may replace the complete output route set.
    fn routes(&self) -> Option<Vec<Route>> {
        None
    }
    fn build(
        &mut self,
        sources: &[CapturedSource],
        attempt_id: &str,
        cancellation: &dyn Cancellation,
    ) -> std::result::Result<Built, regen_build::EvaluationFailure>;
}
/// Acknowledgement means the complete exact descriptor/status/resources were
/// committed under the selected publication contract. Any error is uncertain.
pub trait Publisher {
    fn commit(&mut self, status: &Status, generation: Option<&Generation>) -> Result<()>;
}
pub struct MemoryPublisher;
impl Publisher for MemoryPublisher {
    fn commit(&mut self, _: &Status, generation: Option<&Generation>) -> Result<()> {
        if let Some(g) = generation {
            g.verify()?;
        }
        Ok(())
    }
}
pub struct Watch {
    pub view: View,
    host: Arc<HostRoot>,
    sources: Sources,
    routes: Vec<Route>,
    output_prefix: String,
    limits: Limits,
    interval: Duration,
    observed: Option<Vec<String>>,
    pending: bool,
}
impl Watch {
    pub fn new(
        view: View,
        host: Arc<HostRoot>,
        sources: Sources,
        routes: Vec<Route>,
        output_prefix: &str,
        interval: Duration,
        limits: Limits,
    ) -> Result<Self> {
        limits.validate()?;
        if !regen_core::portable_path(output_prefix)
            || interval < Duration::from_millis(25)
            || interval > Duration::from_secs(60)
        {
            return Err(Error::invalid(
                "view_watch",
                "invalid output prefix or polling interval",
            ));
        }
        crate::inventory::validate_routes(&routes)?;
        sources.observe(&host)?;
        {
            let mut state = view
                .state
                .lock()
                .map_err(|_| Error::invalid("view_lock", "status unavailable"))?;
            if state.watch_attached {
                return Err(Error::invalid(
                    "view_writer",
                    "one native watcher per launch view",
                ));
            }
            state.watch_attached = true;
        }
        Ok(Self {
            view,
            host,
            sources,
            routes,
            output_prefix: output_prefix.into(),
            limits,
            interval,
            observed: None,
            pending: true,
        })
    }
    fn transition(
        &self,
        outcome: Outcome,
        diagnostic: &'static str,
        attempt: bool,
        publisher: &mut dyn Publisher,
    ) -> Result<()> {
        let (mut status, generation) = {
            let state = self
                .view
                .state
                .lock()
                .map_err(|_| Error::invalid("view_lock", "status unavailable"))?;
            (state.status.clone(), state.generation.clone())
        };
        status.event_sequence = status
            .event_sequence
            .checked_add(1)
            .ok_or_else(|| Error::limit("event counter exhausted; new epoch required"))?;
        if attempt {
            status.attempt_sequence = status
                .attempt_sequence
                .checked_add(1)
                .ok_or_else(|| Error::limit("attempt counter exhausted; new epoch required"))?;
        }
        status.latest_attempt = outcome;
        status.diagnostic = diagnostic;
        if publisher.commit(&status, generation.as_deref()).is_err() {
            status.latest_attempt = Outcome::Uncertain;
            status.diagnostic = "publication_uncertain";
            self.view
                .state
                .lock()
                .map_err(|_| Error::invalid("view_lock", "status unavailable"))?
                .status = status;
            return Err(Error::invalid("view_publication", "publication uncertain"));
        }
        self.view
            .state
            .lock()
            .map_err(|_| Error::invalid("view_lock", "status unavailable"))?
            .status = status;
        Ok(())
    }
    /// At most one build and one dirty bit: no queued builds or unbounded event
    /// history. False means unchanged; obsolete work schedules the next tick.
    pub fn tick(
        &mut self,
        builder: &mut dyn Builder,
        publisher: &mut dyn Publisher,
        cancellation: &Cancel,
    ) -> std::result::Result<Tick, regen_build::EvaluationFailure> {
        if cancellation.is_cancelled() {
            self.transition(Outcome::Cancelled, "cancelled", false, publisher)?;
            return Err(Error::new(
                regen_core::contracts::Disposition::Cancelled,
                "view_cancelled",
                "cancelled",
            )
            .into());
        }
        match builder.sources(&self.host, &self.sources) {
            Ok(sources) => {
                if sources.paths != self.sources.paths {
                    self.pending = true;
                }
                self.sources = sources;
            }
            Err(error) => {
                self.pending = true;
                self.transition(
                    Outcome::Failed,
                    "configuration_unavailable",
                    false,
                    publisher,
                )?;
                return Err(error.into());
            }
        }
        let captured = match self.sources.capture(&self.host) {
            Ok(value) => value,
            Err(error) => {
                self.pending = true;
                self.transition(Outcome::Failed, "source_unavailable", false, publisher)?;
                if error.code == "changed_source" {
                    return Err(error.into());
                }
                return Err(Error::invalid("view_sources", "source unavailable").into());
            }
        };
        let before: Vec<_> = captured
            .iter()
            .map(|source| source.sha256.clone())
            .collect();
        if !self.pending && self.observed.as_ref() == Some(&before) {
            return Ok(Tick {
                changed: false,
                provider_diagnostics: Default::default(),
            });
        }
        self.pending = false;
        self.observed = Some(before.clone());
        self.view
            .state
            .lock()
            .map_err(|_| Error::invalid("view_lock", "status unavailable"))?
            .status
            .source_sha256 = before.clone();
        self.transition(Outcome::Started, "building", true, publisher)?;
        let status = self.view.status()?;
        let attempt_id = format!("{}-{}", status.build_epoch, status.attempt_sequence);
        if !regen_core::valid_id(&attempt_id) {
            return Err(
                Error::invalid("view_epoch", "epoch leaves no room for attempt identity").into(),
            );
        }
        let dirty = Arc::new(AtomicBool::new(false));
        let attempt_cancel = Cancel::default();
        let (stop, stopped) = mpsc::sync_channel::<()>(1);
        let built = std::thread::scope(|scope| {
            let dirty = dirty.clone();
            let token = attempt_cancel.clone();
            let before = &before;
            let host = &self.host;
            let sources = &self.sources;
            let interval = self.interval;
            scope.spawn(move || {
                loop {
                    match stopped.recv_timeout(interval) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    if cancellation.is_cancelled()
                        || sources.observe(host).as_ref().ok() != Some(before)
                    {
                        dirty.store(true, Ordering::Release);
                        token.cancel();
                    }
                }
            });
            let result = builder.build(&captured, &attempt_id, &attempt_cancel);
            let _ = stop.send(());
            result
        });
        if cancellation.is_cancelled() {
            self.pending = true;
            self.transition(Outcome::Cancelled, "cancelled", false, publisher)
                .map_err(|error| regen_build::EvaluationFailure {
                    error,
                    provider_diagnostics: match &built {
                        Ok(built) => built.provider_diagnostics.clone(),
                        Err(failure) => failure.provider_diagnostics.clone(),
                    },
                })?;
            return match built {
                Err(failure) => Err(failure),
                Ok(built) => Err(regen_build::EvaluationFailure {
                    error: Error::new(
                        regen_core::contracts::Disposition::Cancelled,
                        "view_cancelled",
                        "cancelled",
                    ),
                    provider_diagnostics: built.provider_diagnostics,
                }),
            };
        }
        if dirty.load(Ordering::Acquire)
            || self.sources.observe(&self.host).ok().as_ref() != Some(&before)
        {
            self.pending = true;
            self.transition(Outcome::Obsolete, "source_changed", false, publisher)
                .map_err(|error| regen_build::EvaluationFailure {
                    error,
                    provider_diagnostics: match &built {
                        Ok(built) => built.provider_diagnostics.clone(),
                        Err(failure) => failure.provider_diagnostics.clone(),
                    },
                })?;
            return built.map(|built| Tick {
                changed: true,
                provider_diagnostics: built.provider_diagnostics,
            });
        }
        let Built {
            generation,
            provider_diagnostics,
        } = match built {
            Ok(g) => g,
            Err(failure) => {
                self.transition(Outcome::Failed, "build_failed", false, publisher)
                    .map_err(|error| regen_build::EvaluationFailure {
                        error,
                        provider_diagnostics: failure.provider_diagnostics.clone(),
                    })?;
                return Err(failure);
            }
        };
        if let Some(routes) = builder.routes() {
            if let Err(error) = crate::inventory::validate_routes(&routes) {
                self.transition(Outcome::Failed, "invalid_routes", false, publisher)?;
                return Err(error.into());
            }
            self.routes = routes;
        }
        let result = (|| -> Result<bool> {
            let bytes = generation.outputs().iter().try_fold(0u64, |sum, a| {
                sum.checked_add(a.metadata.len())
                    .ok_or_else(|| Error::limit("view installation bytes"))
            })?;
            if bytes > (self.limits.memory_bytes / 8).min(crate::MAX_GENERATION_BYTES) {
                self.transition(Outcome::Failed, "installation_quota", false, publisher)?;
                return Err(Error::limit("selected live generation bytes"));
            }
            let destinations: Vec<_> = self
                .routes
                .iter()
                .map(|r| (r.artifact_id.clone(), r.destination.clone()))
                .collect();
            // The browser generation ID is independent of this owned physical slot.
            // Held last-good bytes survive replacement; no per-attempt archive grows.
            let output = format!("{}/current", self.output_prefix);
            let admitted = (|| {
                let receipt =
                    self.host
                        .install(&generation, &destinations, &output, &self.limits)?;
                let admitted = Generation::admit(
                    &attempt_id,
                    &generation,
                    &self.routes,
                    Installation {
                        host: &self.host,
                        output: &output,
                        receipt: &receipt,
                    },
                    self.limits.memory_bytes / 8,
                    cancellation,
                )?;
                // An unchanged installation wrote nothing and left no journal.
                if receipt.outcome == InstallOutcome::Unchanged {
                    return Ok(admitted);
                }
                let cleanup = self
                    .host
                    .recover(&output, RecoveryAction::Cleanup, &self.limits)?;
                if cleanup.outcome != InstallOutcome::New
                    || !cleanup.synchronized
                    || cleanup.cleanup_pending
                {
                    return Err(Error::invalid(
                        "view_cleanup",
                        "owned installation cleanup is uncertain",
                    ));
                }
                Ok(admitted)
            })();
            let admitted = match admitted {
                Ok(g) => g,
                Err(error) => {
                    self.transition(
                        Outcome::Uncertain,
                        "installation_not_admitted",
                        false,
                        publisher,
                    )?;
                    return Err(error);
                }
            };
            if cancellation.is_cancelled()
                || self.sources.observe(&self.host).ok().as_ref() != Some(&before)
            {
                self.pending = true;
                self.transition(
                    if cancellation.is_cancelled() {
                        Outcome::Cancelled
                    } else {
                        Outcome::Obsolete
                    },
                    "not_published",
                    false,
                    publisher,
                )?;
                return Ok(true);
            }
            let mut status = self.view.status()?;
            let previous_installed = status.last_installed.clone();
            status.event_sequence = status
                .event_sequence
                .checked_add(1)
                .ok_or_else(|| Error::limit("event counter exhausted"))?;
            status.latest_attempt = Outcome::Installed;
            status.diagnostic = "installed";
            let entry = admitted
                .resources
                .iter()
                .find(|r| r.path == "index.html")
                .unwrap_or(&admitted.resources[0]);
            status.last_installed = Some(Installed {
                build_id: admitted.build_id.clone(),
                descriptor_sha256: admitted.descriptor_sha256.clone(),
                inventory_sha256: admitted.inventory_sha256.clone(),
                entry: format!("/g/{}/{}", admitted.build_id, entry.path),
                source_sha256: before,
            });
            if publisher.commit(&status, Some(&admitted)).is_err() {
                status.latest_attempt = Outcome::Uncertain;
                status.diagnostic = "publication_uncertain";
                status.last_installed = previous_installed;
                self.view
                    .state
                    .lock()
                    .map_err(|_| Error::invalid("view_lock", "status unavailable"))?
                    .status = status;
                return Err(Error::invalid(
                    "view_publication",
                    "publication uncertain; last-good retained",
                ));
            }
            let mut state = self
                .view
                .state
                .lock()
                .map_err(|_| Error::invalid("view_lock", "status unavailable"))?;
            state.status = status;
            state.generation = Some(Arc::new(admitted));
            Ok(true)
        })();
        match result {
            Ok(changed) => Ok(Tick {
                changed,
                provider_diagnostics,
            }),
            Err(error) => Err(regen_build::EvaluationFailure {
                error,
                provider_diagnostics,
            }),
        }
    }
    pub fn interval(&self) -> Duration {
        self.interval
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
