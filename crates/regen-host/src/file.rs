// SPDX-License-Identifier: Apache-2.0
//! Cooperating-writer, exclusive-root custody. Not protection against hostile directory races.
use crate::{
    Limits,
    backend::{BackendResult, Failure, Store, io},
    storage::{self, Stored},
    time::Budget,
};
use regen_core::{Error, Result};
use regen_state::store::{Backend, Head, Phase};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub trait Faults: Send + Sync {
    fn before(&self, phase: Phase) -> Result<()>;
}
#[derive(Debug)]
pub struct NoFaults;
impl Faults for NoFaults {
    fn before(&self, _: Phase) -> Result<()> {
        Ok(())
    }
}
#[derive(Clone)]
pub struct Root {
    path: PathBuf,
}
impl std::fmt::Debug for Root {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Root").finish_non_exhaustive()
    }
}
impl Root {
    /// Explicit caller authority over an existing exclusive root. No ambient temporary directory.
    pub fn authorize(path: &Path) -> Result<Self> {
        let path = fs::canonicalize(path).map_err(io)?;
        if !fs::symlink_metadata(&path).map_err(io)?.is_dir() {
            return Err(Error::invalid("store_root", "existing directory required"));
        }
        Ok(Self { path })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub(crate) fn child(&self, name: &str, missing: bool) -> Result<PathBuf> {
        if name.is_empty()
            || name.len() > 128
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
            || name == "."
            || name == ".."
        {
            return Err(Error::invalid(
                "store_path",
                "one fixed portable file name required",
            ));
        }
        if !fs::symlink_metadata(&self.path).map_err(io)?.is_dir()
            || fs::canonicalize(&self.path).map_err(io)? != self.path
        {
            return Err(Error::invalid("store_root", "root custody changed"));
        }
        let path = self.path.join(name);
        match fs::symlink_metadata(&path) {
            Ok(m) if !m.is_file() => Err(Error::invalid(
                "store_type",
                "symlink/nonregular store file rejected",
            )),
            Ok(_) => Ok(path),
            Err(e) if missing && e.kind() == std::io::ErrorKind::NotFound => Ok(path),
            Err(e) => Err(io(e)),
        }
    }
    pub(crate) fn lock(&self, budget: &Budget<'_>) -> BackendResult<File> {
        let path = self.child(".regen-store.lock", true)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(path).map_err(io)?;
        loop {
            budget
                .lock_check()
                .map_err(|e| Failure::uncertain(Phase::Lock, e))?;
            match lock.try_lock() {
                Ok(()) => return Ok(lock),
                Err(fs::TryLockError::WouldBlock) => {
                    std::thread::sleep(std::time::Duration::from_millis(2))
                }
                Err(fs::TryLockError::Error(e)) => {
                    return Err(Failure::uncertain(Phase::Lock, io(e)));
                }
            }
        }
    }
    pub(crate) fn select(&self, kind: Backend, budget: &Budget<'_>) -> Result<()> {
        let selected = serde_json::to_vec(&kind).map_err(regen_state::wire::json_error)?;
        let path = self.child(".regen-store.selection", true)?;
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                if capture(&path, 128, budget)? != selected {
                    return Err(Error::invalid(
                        "backend_selection",
                        "root already selects a different authoritative backend",
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut file = exclusive(&path)?;
                file.write_all(&selected).map_err(io)?;
                file.sync_all().map_err(io)?;
                self.sync()?;
            }
            Err(e) => return Err(io(e)),
        }
        Ok(())
    }
    pub(crate) fn sync(&self) -> Result<()> {
        regen_core::host_fs::sync_directory(&self.path).map_err(io)
    }
}
pub(crate) fn exclusive(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(io)
}
fn same(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if a.dev() != b.dev() || a.ino() != b.ino() {
            return false;
        }
    }
    a.is_file() && b.is_file() && a.len() == b.len() && a.modified().ok() == b.modified().ok()
}
pub(crate) fn capture(path: &Path, maximum: usize, budget: &Budget<'_>) -> Result<Vec<u8>> {
    budget.check()?;
    let before = fs::symlink_metadata(path).map_err(io)?;
    if !before.is_file() || before.len() > maximum as u64 {
        return Err(Error::invalid(
            "corrupt_state",
            "nonregular or oversized store file",
        ));
    }
    let mut file = File::open(path).map_err(io)?;
    if !same(&before, &file.metadata().map_err(io)?) {
        return Err(Error::invalid(
            "store_custody",
            "store changed before capture",
        ));
    }
    let mut bytes = vec![0; before.len() as usize];
    for chunk in bytes.chunks_mut(8192) {
        budget.check()?;
        file.read_exact(chunk).map_err(io)?;
    }
    let mut extra = [0; 1];
    if file.read(&mut extra).map_err(io)? != 0
        || !same(&before, &file.metadata().map_err(io)?)
        || !same(&before, &fs::symlink_metadata(path).map_err(io)?)
    {
        return Err(Error::invalid(
            "store_custody",
            "store changed during capture",
        ));
    }
    budget.check()?;
    Ok(bytes)
}
#[derive(Clone, Debug, Copy)]
pub enum Format {
    Json,
    #[cfg(feature = "yaml")]
    Yaml,
}
impl Format {
    pub fn kind(self) -> Backend {
        match self {
            Self::Json => Backend::JsonFile,
            #[cfg(feature = "yaml")]
            Self::Yaml => Backend::YamlFile,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Json => "current.json",
            #[cfg(feature = "yaml")]
            Self::Yaml => "current.yaml",
        }
    }
    fn encode(self, s: &Stored, l: &Limits) -> Result<Vec<u8>> {
        match self {
            Self::Json => storage::encode_json(s, l),
            #[cfg(feature = "yaml")]
            Self::Yaml => storage::encode_yaml(s, l),
        }
    }
    fn decode(self, b: &[u8], l: &Limits, t: &Budget<'_>) -> Result<Stored> {
        match self {
            Self::Json => storage::decode_json(b, l, t),
            #[cfg(feature = "yaml")]
            Self::Yaml => storage::decode_yaml(b, l, t),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    pub request: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub prior: Option<Head>,
    pub candidate: Head,
    pub phase: Phase,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub receipt: Option<regen_state::store::MutationReceipt>,
}
impl Pending {
    pub(crate) fn writer(&mut self, limits: &Limits) -> Result<storage::BoundedWriter> {
        let mut writer = storage::BoundedWriter::new(limits.envelope_bytes);
        // Admit the longest phase before creating or truncating a marker. Later
        // updates reuse this buffer and cannot grow beyond the selected bound.
        let phase = self.phase;
        self.phase = Phase::DirectorySync;
        let admitted = writer.json(self);
        self.phase = phase;
        admitted?;
        Ok(writer)
    }
    pub(crate) fn write(
        &self,
        marker: &mut File,
        writer: &mut storage::BoundedWriter,
    ) -> Result<()> {
        use std::io::{Seek, SeekFrom};
        writer.json(self)?;
        marker.seek(SeekFrom::Start(0)).map_err(io)?;
        marker.set_len(0).map_err(io)?;
        marker.write_all(&writer.bytes).map_err(io)?;
        marker.sync_all().map_err(io)
    }
    pub(crate) fn bind(&self, current: Option<&Stored>, candidate: &Stored) -> Result<()> {
        use regen_state::store::{MutationDisposition, RejectionCode};
        let current = current
            .ok_or_else(|| Error::invalid("recovery_conflict", "initialized prior required"))?;
        let original = self.receipt.as_ref().ok_or_else(|| {
            Error::invalid(
                "recovery_conflict",
                "administrative uncertainty is not a mutation request",
            )
        })?;
        let recovered =
            candidate.envelope.receipts.last().ok_or_else(|| {
                Error::invalid("recovery_conflict", "missing reconciliation receipt")
            })?;
        if self.prior.as_ref() != Some(&current.envelope.head)
            || current.envelope.head == self.candidate
            || candidate.envelope.head.state_sha256 != current.envelope.head.state_sha256
            || candidate.envelope.head.revision != current.envelope.head.revision
            || recovered.request_id != original.request_id
            || recovered.request_sha256 != original.request_sha256
            || recovered.actor_binding != original.actor_binding
            || recovered.session_binding != original.session_binding
            || recovered.expected_head != original.expected_head
            || !matches!(&recovered.disposition,MutationDisposition::Rejected(r) if r.code==RejectionCode::ReconciliationRequired)
        {
            return Err(Error::invalid(
                "recovery_conflict",
                "same authenticated request, unchanged prior and non-executing reconciliation receipt required",
            ));
        }
        Ok(())
    }
}
pub struct FileStore<F = NoFaults> {
    root: Root,
    format: Format,
    faults: F,
}
impl<F> std::fmt::Debug for FileStore<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileStore")
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}
impl FileStore {
    pub fn new(root: Root, format: Format) -> Self {
        Self {
            root,
            format,
            faults: NoFaults,
        }
    }
}
impl<F: Faults> FileStore<F> {
    pub fn with_faults(root: Root, format: Format, faults: F) -> Self {
        Self {
            root,
            format,
            faults,
        }
    }
    fn load(&self, limits: &Limits, budget: &Budget<'_>) -> Result<Option<Stored>> {
        let path = self.root.child(self.format.name(), true)?;
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                let bytes = capture(&path, limits.envelope_bytes, budget)?;
                let stored = self.format.decode(&bytes, limits, budget)?;
                if stored.envelope.backend != self.kind() {
                    return Err(Error::invalid(
                        "backend_selection",
                        "persisted backend differs",
                    ));
                }
                Ok(Some(stored))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(e)),
        }
    }
    fn pending(&self, limits: &Limits, budget: &Budget<'_>) -> Result<Option<Pending>> {
        let path = self.root.child(".regen-store.pending", true)?;
        match fs::symlink_metadata(&path) {
            Ok(_) => Ok(Some(regen_state::wire::decode_storage_limited(
                &capture(&path, limits.envelope_bytes, budget)?,
                &limits.model_limits(),
                budget,
            )?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(e)),
        }
    }
    /// Administrative-only pre-install abort. Mutations require Host::resolve_uninstalled,
    /// which retains a reconciliation receipt so the original live request cannot execute.
    pub fn abort_administrative(
        &self,
        locator: &str,
        expected: Option<&Head>,
        quiescent: bool,
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> BackendResult<()> {
        if !quiescent {
            return Err(
                Error::invalid("quiescence_required", "explicit quiescence required").into(),
            );
        }
        let _lock = self.root.lock(budget)?;
        let pending = self
            .pending(limits, budget)?
            .ok_or_else(|| Error::invalid("recovery_required", "no pending candidate"))?;
        let current = self.load(limits, budget)?;
        if pending.receipt.is_some()
            || !matches!(locator, "initialize" | "import")
            || pending.request != locator
            || current.as_ref().map(|s| &s.envelope.head) != expected
            || pending.prior.as_ref() != expected
            || current
                .as_ref()
                .is_some_and(|s| s.envelope.head == pending.candidate)
        {
            return Err(Error::invalid(
                "recovery_conflict",
                "administrative request and exact unchanged prior required",
            )
            .into());
        }
        self.cleanup(budget)
            .map_err(|e| Failure::uncertain(Phase::Cleanup, e))
    }
    fn cleanup(&self, budget: &Budget<'_>) -> Result<()> {
        budget.check()?;
        self.faults.before(Phase::Cleanup)?;
        for name in [
            ".regen-store.candidate",
            ".regen-store.recovery",
            ".regen-store.pending",
        ] {
            let path = self.root.child(name, true)?;
            match fs::remove_file(path) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(io(e)),
            }
        }
        self.root.sync()
    }
}
impl<F: Faults> Store for FileStore<F> {
    fn kind(&self) -> Backend {
        self.format.kind()
    }
    fn transaction<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_install: &dyn Fn() -> Result<()>,
        f: impl FnOnce(Option<&Stored>) -> Result<(Option<Stored>, T)>,
    ) -> BackendResult<T> {
        self.faults
            .before(Phase::Lock)
            .map_err(|e| Failure::uncertain(Phase::Lock, e))?;
        let _lock = self.root.lock(budget)?;
        self.root.select(self.kind(), budget)?;
        if let Some(p) = self.pending(limits, budget)? {
            return Err(Failure::pending(
                p,
                Error::invalid(
                    "reconciliation_required",
                    "pending candidate; query the same request",
                ),
            ));
        }
        if fs::symlink_metadata(self.root.child(".regen-store.candidate", true)?).is_ok() {
            return Err(Error::invalid(
                "recovery_required",
                "orphan candidate; explicit recovery required",
            )
            .into());
        }
        let current = self.load(limits, budget)?;
        let (candidate, value) = f(current.as_ref())?;
        let Some(candidate) = candidate else {
            return Ok(value);
        };
        candidate.validate(limits, budget)?;
        if candidate.envelope.backend != self.kind() {
            return Err(Error::invalid("backend_selection", "wrong candidate backend").into());
        }
        let bytes = self.format.encode(&candidate, limits)?;
        budget.check()?;
        let mut pending = Pending {
            request: locator.into(),
            prior: current.as_ref().map(|s| s.envelope.head.clone()),
            candidate: candidate.envelope.head.clone(),
            phase: Phase::Sync,
            receipt: candidate
                .envelope
                .receipts
                .iter()
                .find(|r| r.request_id == locator)
                .cloned(),
        };
        let mut marker_bytes = pending.writer(limits)?;
        let pending_path = self.root.child(".regen-store.pending", true)?;
        let stage_path = self.root.child(".regen-store.candidate", true)?;
        let destination = self.root.child(self.format.name(), true)?;
        let mut marker = exclusive(&pending_path)?;
        let mut phase = Phase::Sync;
        let result = (|| -> Result<()> {
            let mut update =
                |marker: &mut File, pending: &Pending| pending.write(marker, &mut marker_bytes);
            update(&mut marker, &pending)?;
            self.root.sync()?;
            let mut stage = exclusive(&stage_path)?;
            for chunk in bytes.chunks(8192) {
                budget.check()?;
                stage.write_all(chunk).map_err(io)?;
            }
            self.faults.before(Phase::Sync)?;
            budget.check()?;
            stage.sync_all().map_err(io)?;
            drop(stage);
            phase = Phase::Replace;
            pending.phase = phase;
            update(&mut marker, &pending)?;
            self.faults.before(phase)?;
            budget.check()?;
            before_install()?;
            budget.check()?;
            fs::rename(&stage_path, &destination).map_err(io)?;
            phase = Phase::DirectorySync;
            pending.phase = phase;
            update(&mut marker, &pending)?;
            self.faults.before(phase)?;
            budget.check()?;
            self.root.sync()?;
            phase = Phase::Readback;
            pending.phase = phase;
            update(&mut marker, &pending)?;
            self.faults.before(phase)?;
            if capture(&destination, limits.envelope_bytes, budget)? != bytes {
                return Err(Error::invalid(
                    "readback",
                    "installed store bytes differ from candidate",
                ));
            }
            phase = Phase::Cleanup;
            pending.phase = phase;
            update(&mut marker, &pending)?;
            drop(marker);
            self.cleanup(budget)
        })();
        result.map_err(|e| {
            pending.phase = phase;
            Failure::pending(pending, e)
        })?;
        Ok(value)
    }
    fn reconcile<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_cleanup: &dyn Fn() -> Result<()>,
        observe: impl FnOnce(Option<&Stored>, Option<&Pending>) -> Result<T>,
    ) -> BackendResult<T> {
        let _lock = self.root.lock(budget)?;
        self.root.select(self.kind(), budget)?;
        let current = self.load(limits, budget)?;
        let pending = self.pending(limits, budget)?;
        let observed = observe(current.as_ref(), pending.as_ref())?;
        if let Some(p) = pending
            && p.request == locator
        {
            if current
                .as_ref()
                .is_some_and(|s| s.envelope.head == p.candidate)
            {
                before_cleanup()?;
                budget.check()?;
                self.root
                    .sync()
                    .map_err(|e| Failure::uncertain(Phase::DirectorySync, e))?;
                before_cleanup()?;
                budget.check()?;
                self.cleanup(budget)
                    .map_err(|e| Failure::uncertain(Phase::Cleanup, e))?;
            } else {
                return Err(Failure::pending(
                    p,
                    Error::invalid(
                        "reconciliation_required",
                        "candidate not observed; explicit quiescent recovery required",
                    ),
                ));
            }
        }
        Ok(observed)
    }
    fn recover<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_install: &dyn Fn() -> Result<()>,
        f: impl FnOnce(Option<&Stored>) -> Result<(Stored, T)>,
    ) -> BackendResult<T> {
        let _lock = self.root.lock(budget)?;
        self.root.select(self.kind(), budget)?;
        let original = self
            .pending(limits, budget)?
            .ok_or_else(|| Error::invalid("recovery_required", "no pending mutation"))?;
        if original.request != locator {
            return Err(Failure::pending(
                original,
                Error::invalid("reconciliation_required", "original request required"),
            ));
        }
        let current = self.load(limits, budget)?;
        let (candidate, value) = f(current.as_ref())?;
        original.bind(current.as_ref(), &candidate)?;
        candidate.validate(limits, budget)?;
        if candidate.envelope.backend != self.kind() {
            return Err(Error::invalid("backend_selection", "recovery backend differs").into());
        }
        let recovery_path = self.root.child(".regen-store.recovery", true)?;
        match fs::symlink_metadata(&recovery_path) {
            Ok(_) => {
                let staged = self.format.decode(
                    &capture(&recovery_path, limits.envelope_bytes, budget)?,
                    limits,
                    budget,
                )?;
                if staged.envelope.head != original.candidate {
                    return Err(Error::invalid(
                        "recovery_conflict",
                        "existing recovery candidate differs",
                    )
                    .into());
                }
                original.bind(current.as_ref(), &staged)?;
                fs::remove_file(&recovery_path).map_err(io)?;
                self.root.sync()?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(io(e).into()),
        }
        let bytes = self.format.encode(&candidate, limits)?;
        let path = self.root.child(".regen-store.recovery", true)?;
        let mut p = Pending {
            request: locator.into(),
            prior: original.prior,
            candidate: candidate.envelope.head.clone(),
            phase: Phase::Sync,
            receipt: candidate.envelope.receipts.last().cloned(),
        };
        let mut marker_bytes = p.writer(limits)?;
        let mut phase = Phase::Sync;
        let result = (|| -> Result<()> {
            let mut stage = exclusive(&path)?;
            for chunk in bytes.chunks(8192) {
                budget.check()?;
                stage.write_all(chunk).map_err(io)?;
            }
            self.faults.before(phase)?;
            stage.sync_all().map_err(io)?;
            drop(stage);
            let mut marker = OpenOptions::new()
                .write(true)
                .open(self.root.child(".regen-store.pending", false)?)
                .map_err(io)?;
            let mut update =
                |marker: &mut File, pending: &Pending| pending.write(marker, &mut marker_bytes);
            phase = Phase::Replace;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            budget.check()?;
            before_install()?;
            budget.check()?;
            let destination = self.root.child(self.format.name(), false)?;
            fs::rename(&path, &destination).map_err(io)?;
            phase = Phase::DirectorySync;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            budget.check()?;
            self.root.sync()?;
            phase = Phase::Readback;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            if capture(&destination, limits.envelope_bytes, budget)? != bytes {
                return Err(Error::invalid(
                    "readback",
                    "reconciliation candidate differs",
                ));
            }
            phase = Phase::Cleanup;
            p.phase = phase;
            update(&mut marker, &p)?;
            drop(marker);
            self.cleanup(budget)
        })();
        result.map_err(|e| {
            p.phase = phase;
            Failure::pending(p, e)
        })?;
        Ok(value)
    }
}
