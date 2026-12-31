// SPDX-License-Identifier: Apache-2.0
use crate::{Generation, Installation, Installed, Outcome, Route, Status, View};
use regen_build::{
    AcceptedGeneration,
    host::{HostRoot, InstallOutcome, RecoveryAction},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits, sha256};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Default)]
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
/// The most source files one watch observes. A build still admits only what its
/// own limits allow; this bounds the cheap metadata poll between builds.
pub const MAX_SOURCES: usize = 4096;
/// How often an idle watch reads and hashes every source even when no file's
/// metadata changed, for filesystems whose timestamps miss an edit.
pub const FULL_CHECK: Duration = Duration::from_secs(2);
/// A file changed this recently may change again within the same timestamp
/// tick, so its metadata alone cannot show that it stayed unchanged.
pub(crate) const RACY: Duration = Duration::from_millis(20);

#[derive(Clone, Debug)]
pub struct Sources {
    pub paths: Vec<String>,
    /// Bytes one capture of every source may hold, as the build's own limits admit.
    pub maximum_bytes: u64,
}
#[derive(Clone, Debug)]
pub struct CapturedSource {
    pub path: String,
    pub bytes: Arc<[u8]>,
    pub sha256: String,
}
/// What one metadata read shows of a source: enough to notice an edit without
/// reading the file. It triggers a capture and never replaces one: every build
/// reads and hashes the bytes it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    length: u64,
    modified: Option<SystemTime>,
    change_or_creation: Option<SystemTime>,
    identity: (u64, u64),
}
/// The signatures of a source set, and whether each was older than the racy
/// window when it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signatures {
    rows: Vec<Option<Signature>>,
    settled: bool,
}
impl Signatures {
    /// Whether this observation shows exactly the files an earlier settled one did.
    #[must_use]
    pub fn unchanged_since(&self, earlier: &Self) -> bool {
        earlier.settled && self.settled && self.rows == earlier.rows
    }

    fn read(host: &HostRoot, paths: &[String], maximum: usize) -> Self {
        if paths.len() > maximum {
            return Self {
                rows: Vec::new(),
                settled: false,
            };
        }
        let now = SystemTime::now();
        let rows: Vec<_> = paths.iter().map(|p| signature(host, p)).collect();
        let settled = rows.iter().flatten().all(|row| {
            [row.modified, row.change_or_creation]
                .into_iter()
                .all(|time| time.is_some_and(|t| t + RACY < now))
        });
        Self { rows, settled }
    }
}
fn signature(host: &HostRoot, path: &str) -> Option<Signature> {
    let physical = host.comparison_path(path).ok()?;
    let metadata = std::fs::symlink_metadata(physical).ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    let (change_or_creation, identity) = {
        use std::os::unix::fs::MetadataExt;
        (
            u64::try_from(metadata.ctime())
                .ok()
                .zip(u32::try_from(metadata.ctime_nsec()).ok())
                .map(|(seconds, nanos)| UNIX_EPOCH + Duration::new(seconds, nanos)),
            (metadata.dev(), metadata.ino()),
        )
    };
    #[cfg(not(unix))]
    let (change_or_creation, identity) = (metadata.created().ok(), (0, 0));
    Some(Signature {
        length: metadata.len(),
        modified: metadata.modified().ok(),
        change_or_creation,
        identity,
    })
}
impl Sources {
    /// One metadata read of every source through the host's path checks. A
    /// missing or unreadable file is recorded as absent, not as an error.
    /// Above [`MAX_SOURCES`], no files are read and the observation never
    /// establishes that the sources are unchanged.
    #[must_use]
    pub fn signatures(&self, host: &HostRoot) -> Signatures {
        Signatures::read(host, &self.paths, MAX_SOURCES)
    }
    fn validate_count(&self) -> Result<()> {
        if self.paths.is_empty() || self.paths.len() > MAX_SOURCES {
            return Err(Error::limit(format!(
                "watched sources: observed {}, allowed 1 through {MAX_SOURCES}; select a smaller set or build with regen run instead of preview",
                self.paths.len()
            )));
        }
        Ok(())
    }
    pub fn capture(&self, host: &HostRoot) -> Result<Vec<CapturedSource>> {
        self.validate_count()?;
        if self.maximum_bytes == 0 {
            return Err(Error::limit(
                "watched source bytes: zero allowed; supply a positive capture budget",
            ));
        }
        let mut unique = BTreeSet::new();
        let mut remaining = self.maximum_bytes;
        self.paths
            .iter()
            .map(|path| {
                if !unique.insert(path) {
                    return Err(Error::invalid("view_sources", "duplicate source"));
                }
                let bytes = host.capture(path, remaining).map_err(|mut error| {
                    error.message = format!("{path}: {}", error.message);
                    error
                })?;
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
impl std::fmt::Debug for Built {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Built")
            .field("provider_diagnostics", &self.provider_diagnostics)
            .finish_non_exhaustive()
    }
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
    /// Whether this build kept readable source instead of compacting it.
    fn skips_compaction(&self) -> bool {
        false
    }
    /// Refresh an explicitly declared configuration closure before capture.
    /// Errors keep the previous published generation; no discovery is implied.
    fn sources(&mut self, _host: &HostRoot, current: &Sources) -> Result<Sources> {
        Ok(current.clone())
    }
    /// Whether the last source selection observed changes in separately authorized roots.
    fn additional_inputs_changed(&self) -> bool {
        false
    }
    /// Configuration-driven builders may replace the complete output route set.
    fn routes(&self) -> Option<Vec<Route>> {
        None
    }
    /// Whether generated products above the held-memory share may be served from disk.
    fn disk_pages(&self) -> bool {
        false
    }
    fn build(
        &mut self,
        sources: &[CapturedSource],
        attempt_id: &str,
        cancellation: &dyn Cancellation,
    ) -> std::result::Result<Built, regen_build::EvaluationFailure>;
    /// Install an accepted generation into the watch's own slot. A builder whose
    /// command installs through another path (staged copies, for example)
    /// overrides this, so the preview installs as that command does.
    ///
    /// # Errors
    /// Returns the installation's refusal or failure; the watch reports it as uncertain.
    fn install(
        &mut self,
        host: &HostRoot,
        generation: &AcceptedGeneration,
        destinations: &[(String, String)],
        output: &str,
        limits: &Limits,
    ) -> Result<regen_build::host::InstallObservation> {
        host.install(generation, destinations, output, limits)
    }
    /// Sources the build copies instead of capturing. The watch polls their
    /// metadata and streams a hash where file identity is not trusted.
    /// A watch admits at most [`crate::MAX_COPIES`] copied sources.
    fn copied_sources(&self) -> Vec<String> {
        Vec::new()
    }
    /// Bypass cached copy identities for the next build. Builders without such
    /// a cache need no action.
    fn verify_copies(&mut self) {}
    /// The files the last installation copied, served from the installation.
    fn copies(&self) -> Vec<crate::Copied> {
        Vec::new()
    }
    /// Whether the last installation already completed its own cleanup.
    fn installed_clean(&self) -> bool {
        false
    }
}
/// Acknowledgement means the complete exact descriptor/status/resources were
/// committed under the selected publication contract. Any error is uncertain.
pub trait Publisher {
    fn commit(&mut self, status: &Status, generation: Option<&Generation>) -> Result<()>;
}
#[derive(Debug)]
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
    /// Metadata of the sources when they were last captured or found unavailable.
    signatures: Option<Signatures>,
    /// When every source was last read and hashed, or found unavailable.
    verified: Option<Instant>,
    /// Retry a failed capture on a metadata change or at the periodic check.
    unavailable: bool,
    /// Copied sources are never captured into memory.
    copied: Vec<String>,
    copied_signatures: Option<Signatures>,
    copied_checks: Vec<Option<String>>,
    copies_checked: Option<Instant>,
    copies_need_verification: bool,
    #[cfg(test)]
    copy_probe: Option<(Signatures, bool)>,
}
impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch")
            .field("pending", &self.pending)
            .field("selected_sources", &self.sources.paths.len())
            .field("copied_sources", &self.copied.len())
            .finish_non_exhaustive()
    }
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
            signatures: None,
            verified: None,
            unavailable: false,
            copied: Vec::new(),
            copied_signatures: None,
            copied_checks: Vec::new(),
            copies_checked: None,
            copies_need_verification: false,
            #[cfg(test)]
            copy_probe: None,
        })
    }
    /// Metadata of the copied sources.
    fn copied_now(&self) -> Signatures {
        #[cfg(test)]
        if !self.copied.is_empty()
            && let Some((signatures, _)) = &self.copy_probe
        {
            return signatures.clone();
        }
        Signatures::read(&self.host, &self.copied, crate::MAX_COPIES)
    }
    /// Whether nothing needs reading: no rebuild is pending, no source's metadata
    /// changed since its settled observation, and the periodic byte check is not due.
    fn quiet(&self, current: &Signatures) -> bool {
        let Some(earlier) = self.signatures.as_ref().filter(|_| !self.pending) else {
            return false;
        };
        let recent = self.verified.is_some_and(|t| t.elapsed() < FULL_CHECK);
        if self.unavailable {
            return current.rows == earlier.rows && recent;
        }
        current.unchanged_since(earlier) && recent
    }
    /// Whether the sources still hold the captured bytes: metadata first, and the
    /// bytes themselves only when the metadata cannot show it.
    fn still(&self, captured: &Signatures, before: &[String]) -> bool {
        // Creation time can settle an idle Windows poll, but it does not
        // establish that an in-place edit did not occur during the build.
        (cfg!(unix)
            && self
                .sources
                .signatures(&self.host)
                .unchanged_since(captured))
            || self.sources.observe(&self.host).ok().as_deref() == Some(before)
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
        // A metadata read of every source is cheap; bytes are read only after a
        // change, while a rebuild is pending, or at the periodic full check.
        let mut signatures = self.sources.signatures(&self.host);
        let mut copied_signatures = self.copied_now();
        // Equal rows from a racy observation can't rule out a same-tick
        // overwrite. Rebuild once they settle, without trusting cached copies.
        if let Some(earlier) = &self.copied_signatures {
            let settled_from_racy = !earlier.settled && copied_signatures.settled;
            self.pending |= earlier.rows != copied_signatures.rows || settled_from_racy;
            self.copies_need_verification |= settled_from_racy;
        }
        self.copies_need_verification |= !copied_signatures.settled;
        if self.quiet(&signatures) {
            return Ok(Tick {
                changed: false,
                provider_diagnostics: regen_build::ProviderDiagnostics::default(),
            });
        }
        let selection = builder.sources(&self.host, &self.sources);
        let diagnostic = if selection.is_err() {
            "configuration_unavailable"
        } else {
            "source_unavailable"
        };
        let capture = selection.and_then(|sources| {
            // Keep polling the previous selection if either new list is too large.
            sources.validate_count()?;
            let copied = builder.copied_sources();
            crate::inventory::validate_copy_count(copied.len())?;
            self.pending |= builder.additional_inputs_changed();
            if sources.paths != self.sources.paths {
                self.pending = true;
                signatures = sources.signatures(&self.host);
            }
            self.sources = sources;
            if copied != self.copied {
                self.pending = true;
                self.copied = copied;
                copied_signatures = self.copied_now();
                self.copies_need_verification |= !copied_signatures.settled;
            }
            // Where metadata cannot establish freshness, check the bytes on
            // the same periodic schedule as parsed inputs, not every poll.
            if self.pending
                || self
                    .copies_checked
                    .is_none_or(|t| t.elapsed() >= FULL_CHECK)
            {
                self.copies_checked = Some(Instant::now());
                let trusts_identity = regen_build::host::trusts_file_identity;
                #[cfg(test)]
                let trusts_identity = |file: &std::fs::File| {
                    self.copy_probe
                        .as_ref()
                        .map_or_else(|| trusts_identity(file), |(_, trusted)| *trusted)
                };
                let checks = self
                    .copied
                    .iter()
                    .map(|name| -> Result<_> {
                        if copied_signatures.settled
                            && trusts_identity(&self.host.open_regular_no_follow(Path::new(name))?)
                        {
                            return Ok(None);
                        }
                        self.host
                            .hash_input(name, cancellation)
                            .map(|(_, digest, _)| Some(digest))
                    })
                    .collect::<Result<Vec<_>>>();
                match checks {
                    Ok(checks) => {
                        let changed = checks.iter().enumerate().any(|(i, check)| {
                            check.is_some() && self.copied_checks.get(i) != Some(check)
                        });
                        self.pending |= changed;
                        self.copies_need_verification |= changed;
                        self.copied_checks = checks;
                    }
                    // Let the ordinary build report the failing copy and its cause.
                    Err(_) => self.pending = true,
                }
            }
            self.sources.capture(&self.host)
        });
        self.copied_signatures = Some(copied_signatures);
        self.verified = Some(Instant::now());
        let captured = match capture {
            Ok(value) => value,
            Err(error) => {
                // Retry a failed selection or capture on a change or at the periodic check.
                self.signatures = Some(signatures);
                self.pending = false;
                self.unavailable = true;
                self.transition(Outcome::Failed, diagnostic, false, publisher)?;
                return Err(error.into());
            }
        };
        let captured_signatures = signatures.clone();
        self.signatures = Some(signatures);
        let retry = std::mem::take(&mut self.unavailable);
        let before: Vec<_> = captured
            .iter()
            .map(|source| source.sha256.clone())
            .collect();
        if !self.pending && !retry && self.observed.as_ref() == Some(&before) {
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
            let captured_signatures = &captured_signatures;
            let host = &self.host;
            let sources = &self.sources;
            let interval = self.interval;
            scope.spawn(move || {
                loop {
                    match stopped.recv_timeout(interval) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    // Metadata shows an edit without reading the sources; a racy
                    // observation falls back to the bytes.
                    let current = sources.signatures(host);
                    if cancellation.is_cancelled()
                        || (current.rows != captured_signatures.rows
                            || !captured_signatures.settled)
                            && sources.observe(host).as_ref().ok() != Some(before)
                    {
                        dirty.store(true, Ordering::Release);
                        token.cancel();
                    }
                }
            });
            if self.copies_need_verification {
                builder.verify_copies();
            }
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
        if dirty.load(Ordering::Acquire) || !self.still(&captured_signatures, &before) {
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
            let spill = builder.disk_pages();
            if !spill && bytes > (self.limits.memory_bytes / 8).min(crate::MAX_GENERATION_BYTES) {
                self.transition(Outcome::Failed, "installation_quota", false, publisher)?;
                return Err(Error::limit("selected live generation bytes"));
            }
            let destinations: Vec<_> = self
                .routes
                .iter()
                .map(|r| (r.artifact_id.clone(), r.destination.clone()))
                .collect();
            let plan = match crate::inventory::Plan::new(
                &attempt_id,
                &generation,
                &self.routes,
                builder.copies().into(),
                cancellation,
            ) {
                Ok(plan) => plan,
                Err(error) => {
                    self.transition(Outcome::Failed, "invalid_routes", false, publisher)?;
                    return Err(error);
                }
            };
            // The browser generation ID is independent of this owned physical slot.
            // Held last-good bytes survive replacement; no per-attempt archive grows.
            let output = format!("{}/current", self.output_prefix);
            let admitted = (|| {
                let receipt = builder.install(
                    &self.host,
                    &generation,
                    &destinations,
                    &output,
                    &self.limits,
                )?;
                let previous = self
                    .view
                    .state
                    .lock()
                    .map_err(|_| Error::invalid("view_lock", "view unavailable"))?
                    .generation
                    .clone();
                let admitted = plan.admit(
                    Installation {
                        host: &self.host,
                        output: &output,
                        receipt: &receipt,
                    },
                    self.limits.memory_bytes / 8,
                    spill,
                    previous.as_deref(),
                    cancellation,
                )?;
                // An unchanged installation wrote nothing and left no journal; an
                // installation with copies cleaned up under its own lock.
                if receipt.outcome == InstallOutcome::Unchanged || builder.installed_clean() {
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
            if cancellation.is_cancelled() || !self.still(&captured_signatures, &before) {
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
            status.diagnostic = if builder.skips_compaction() {
                "installed_without_compaction"
            } else {
                "installed"
            };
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
            self.copies_need_verification = false;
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
