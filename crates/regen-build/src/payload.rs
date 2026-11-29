// SPDX-License-Identifier: Apache-2.0
//! Owned cooperative payload custody; no mmap, path discovery or digest imports.
use regen_core::{
    ArtifactReader, ByteLease, ByteLedger, Cancellation, Error, ReadError, Result, StreamHasher,
    contracts::*,
};
use std::{
    borrow::Cow,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub(crate) const CHUNK: usize = 65_536;
/// The capacity up to which an in-memory payload buffer grows by doubling.
const DOUBLING_BYTES: u64 = 1 << 20;
/// The capacity a full in-memory buffer of `held` bytes grows to. Doubling a large buffer charges up to twice
/// its bytes against the shared quarter of the accounted memory; above [`DOUBLING_BYTES`] a buffer grows by an
/// eighth (at least by that size), so a large report is held in little more than its length.
pub(crate) fn grown(held: u64) -> u64 {
    if held < DOUBLING_BYTES {
        held.saturating_mul(2)
    } else {
        held.saturating_add((held / 8).max(DOUBLING_BYTES))
    }
}
#[derive(Debug, Default)]
struct Usage {
    bytes: u64,
    memory: u64,
    files: u64,
    next: u64,
}
#[derive(Debug)]
struct Store {
    directory: Option<PathBuf>,
    limits: Limits,
    usage: Mutex<Usage>,
    custody: ByteLedger,
}
impl Drop for Store {
    fn drop(&mut self) {
        if let Some(path) = &self.directory {
            let _ = std::fs::remove_dir(path);
        }
    }
}
/// Explicit caller-selected storage shared by snapshots, evidence and outputs.
/// Independent constructors create independent scopes; composed callers select
/// one ledger with `memory_shared` or the host's `payload_store_shared`.
#[derive(Clone, Debug)]
pub struct PayloadStore {
    inner: Arc<Store>,
}
impl Default for PayloadStore {
    fn default() -> Self {
        Self::memory()
    }
}
impl PayloadStore {
    pub fn memory() -> Self {
        Self::memory_bounded(&Limits::bounded())
    }
    pub(crate) fn memory_bounded(limits: &Limits) -> Self {
        Self::memory_shared(limits, ByteLedger::new(limits.spool_bytes))
    }
    pub fn memory_shared(limits: &Limits, custody: ByteLedger) -> Self {
        Self {
            inner: Arc::new(Store {
                directory: None,
                limits: *limits,
                usage: Mutex::new(Usage::default()),
                custody,
            }),
        }
    }
    pub(crate) fn file(directory: PathBuf, limits: &Limits, custody: ByteLedger) -> Self {
        Self {
            inner: Arc::new(Store {
                directory: Some(directory),
                limits: *limits,
                usage: Mutex::new(Usage::default()),
                custody,
            }),
        }
    }
    pub fn is_file_backed(&self) -> bool {
        self.inner.directory.is_some()
    }
    pub fn custody(&self) -> &ByteLedger {
        &self.inner.custody
    }
    /// Charged live payload bytes, including attempted partial failing writes.
    /// `custody().retained_bytes()` includes the other composed owners as well.
    pub fn retained_bytes(&self) -> Result<u64> {
        Ok(self.lock()?.bytes)
    }
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Usage>> {
        self.inner
            .usage
            .lock()
            .map_err(|_| Error::invalid("payload_store", "poisoned payload quota"))
    }
    pub(crate) fn begin(&self, limits: &Limits) -> Result<Writer> {
        let lease = self.inner.custody.reserve(0)?;
        let mut usage = self.lock()?;
        let maximum = self
            .inner
            .limits
            .artifacts
            .saturating_add(self.inner.limits.resources)
            .saturating_add(self.inner.limits.streams);
        if usage.files >= maximum
            || (usage.files + 1).saturating_mul(4096)
                > self.inner.limits.memory_bytes.min(limits.memory_bytes) / 16
        {
            return Err(Error::limit("payload handles/metadata"));
        }
        let identity = usage
            .next
            .checked_add(1)
            .ok_or_else(|| Error::limit("payload identities"))?;
        usage.next = identity;
        let backing = if let Some(directory) = &self.inner.directory {
            let path = directory.join(format!("payload-{identity}"));
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let file = options.open(&path).map_err(io_error)?;
            Backing::File {
                file: Mutex::new(Some(file)),
                path: Some(path),
            }
        } else {
            Backing::Memory(Vec::new())
        };
        usage.files += 1;
        drop(usage);
        let mut writer = Writer {
            payload: Payload {
                backing,
                store: Some(self.clone()),
                lease: Some(lease),
                length: 0,
                charged: 0,
                memory: 0,
                materialize_maximum: limits.memory_bytes / 8,
            },
            hash: StreamHasher::default(),
            spool_maximum: limits.spool_bytes,
            memory_maximum: limits.memory_bytes / 4,
        };
        #[cfg(unix)]
        if let Backing::File { path, .. } = &mut writer.payload.backing {
            // Custody/accounting already exist: a failed unlink drops the owner,
            // closes the held descriptor and cleans only its own named file.
            std::fs::remove_file(path.as_ref().expect("new owned spool path")).map_err(io_error)?;
            *path = None;
        }
        Ok(writer)
    }
    pub(crate) fn capture(
        &self,
        reader: &dyn ArtifactReader,
        artifact: &ArtifactRef<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Payload> {
        regen_core::validate_artifact(artifact)?;
        if artifact.bytes > limits.stream_bytes {
            return Err(Error::limit("payload input stream"));
        }
        let mut writer = self.begin(limits)?;
        let mut buffer = [0u8; CHUNK];
        let mut offset = 0;
        while offset < artifact.bytes {
            crate::check_cancel(cancel)?;
            let count = (artifact.bytes - offset).min(CHUNK as u64) as usize;
            let n = reader
                .read_at(artifact, offset, &mut buffer[..count])
                .map_err(read_error)?;
            if n == 0 || n > count {
                return Err(Error::invalid(
                    "source_stream",
                    "source ended early or over-read",
                ));
            }
            writer.write(&buffer[..n], limits.stream_bytes)?;
            offset += n as u64;
        }
        crate::check_cancel(cancel)?;
        match reader.read_at(artifact, offset, &mut buffer[..1]) {
            Ok(0) => (),
            Ok(_) => {
                return Err(Error::invalid(
                    "source_stream",
                    "source exceeds declared length",
                ));
            }
            Err(e) => return Err(read_error(e)),
        }
        let (payload, digest) = writer.finish()?;
        if digest != artifact.sha256.0 {
            return Err(Error::invalid(
                "source_digest",
                "captured source/resource differs from binding",
            ));
        }
        Ok(payload)
    }
}
#[derive(Debug)]
enum Backing {
    Memory(Vec<u8>),
    File {
        file: Mutex<Option<File>>,
        path: Option<PathBuf>,
    },
}
#[derive(Debug)]
pub(crate) struct Payload {
    backing: Backing,
    store: Option<PayloadStore>,
    lease: Option<ByteLease>,
    length: u64,
    charged: u64,
    memory: u64,
    materialize_maximum: u64,
}
impl Drop for Payload {
    fn drop(&mut self) {
        let removed = if let Backing::File { file, path } = &mut self.backing {
            // A poisoned descriptor lock or failed unlink is uncertain custody.
            let closed = if let Ok(slot) = file.get_mut() {
                drop(slot.take());
                true
            } else {
                false
            };
            closed
                && path
                    .as_ref()
                    .is_none_or(|path| std::fs::remove_file(path).is_ok())
        } else {
            if let Backing::Memory(bytes) = &mut self.backing {
                drop(std::mem::take(bytes));
            }
            true
        };
        if removed {
            if let Some(lease) = self.lease.take() {
                lease.release();
            }
            if let Some(store) = &self.store
                && let Ok(mut usage) = store.inner.usage.lock()
            {
                usage.bytes -= self.charged;
                usage.memory -= self.memory;
                usage.files -= 1;
            }
        } else if let Some(store) = &self.store {
            // Empty files still own a handle/path; byte-only lease drop cannot
            // signal their failed cleanup.
            store.custody().poison();
        }
    }
}
impl Payload {
    /// Adopt bounded host evidence into the caller-selected custody scope.
    pub(crate) fn evidence(bytes: Vec<u8>, store: &PayloadStore) -> Result<Self> {
        let length = bytes.len() as u64;
        let mut usage = store.lock()?;
        let total = usage
            .bytes
            .checked_add(length)
            .ok_or_else(|| Error::limit("evidence spool"))?;
        let memory = usage
            .memory
            .checked_add(bytes.capacity() as u64)
            .ok_or_else(|| Error::limit("evidence capacity"))?;
        let files = usage
            .files
            .checked_add(1)
            .ok_or_else(|| Error::limit("evidence handles"))?;
        let maximum = store
            .inner
            .limits
            .artifacts
            .saturating_add(store.inner.limits.resources)
            .saturating_add(store.inner.limits.streams);
        if files > maximum || files.saturating_mul(4096) > store.inner.limits.memory_bytes / 16 {
            return Err(Error::limit("evidence handles/metadata"));
        }
        if memory > store.inner.limits.memory_bytes / 4 {
            return Err(Error::limit("shared evidence memory"));
        }
        if total > store.inner.limits.spool_bytes {
            return Err(Error::limit("evidence spool"));
        }
        let lease = store.custody().reserve(length)?;
        usage.bytes = total;
        usage.files = files;
        usage.memory = memory;
        drop(usage);
        Ok(Self {
            length,
            charged: length,
            memory: bytes.capacity() as u64,
            backing: Backing::Memory(bytes),
            store: Some(store.clone()),
            lease: Some(lease),
            materialize_maximum: 0,
        })
    }
    pub(crate) fn len(&self) -> u64 {
        self.length
    }
    pub(crate) fn capacity(&self) -> u64 {
        self.memory
    }
    pub(crate) fn overlaps(&self, path: &std::path::Path) -> bool {
        self.store
            .as_ref()
            .and_then(|store| store.inner.directory.as_ref())
            .is_some_and(|directory| directory.starts_with(path) || path.starts_with(directory))
    }
    pub(crate) fn read_at(
        &self,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        if offset > self.length {
            return Err(ReadError::OutOfBounds);
        }
        let count = (self.length - offset).min(buffer.len() as u64) as usize;
        match &self.backing {
            Backing::Memory(bytes) => {
                buffer[..count].copy_from_slice(&bytes[offset as usize..offset as usize + count])
            }
            Backing::File { file, .. } => {
                let mut guard = file.lock().map_err(|_| ReadError::Unavailable)?;
                let file = guard.as_mut().ok_or(ReadError::Unavailable)?;
                if file.metadata().map_err(|_| ReadError::Unavailable)?.len() != self.length {
                    return Err(ReadError::ChangedBytes);
                }
                file.seek(SeekFrom::Start(offset))
                    .map_err(|_| ReadError::Unavailable)?;
                file.read_exact(&mut buffer[..count])
                    .map_err(|_| ReadError::ChangedBytes)?;
            }
        }
        Ok(count)
    }
    pub(crate) fn read_bytes(
        &self,
        maximum: u64,
        cancel: &dyn Cancellation,
    ) -> Result<Cow<'_, [u8]>> {
        crate::check_cancel(cancel)?;
        if self.length > maximum {
            return Err(Error::limit("payload materialization length"));
        }
        if let Backing::Memory(bytes) = &self.backing {
            return Ok(Cow::Borrowed(bytes));
        }
        if self.length > self.materialize_maximum {
            return Err(Error::limit("payload materialization memory"));
        }
        let length =
            usize::try_from(self.length).map_err(|_| Error::limit("payload platform length"))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| Error::limit("payload materialization"))?;
        if bytes.capacity() as u64 > self.materialize_maximum {
            return Err(Error::limit("payload materialization capacity"));
        }
        bytes.resize(length, 0);
        let mut offset = 0;
        while offset < length {
            crate::check_cancel(cancel)?;
            let end = length.min(offset.saturating_add(CHUNK));
            let n = self
                .read_at(offset as u64, &mut bytes[offset..end])
                .map_err(read_error)?;
            if n == 0 {
                return Err(Error::invalid("payload_stream", "held payload ended early"));
            }
            offset += n;
        }
        crate::check_cancel(cancel)?;
        Ok(Cow::Owned(bytes))
    }
}
pub(crate) struct Writer {
    payload: Payload,
    hash: StreamHasher,
    spool_maximum: u64,
    memory_maximum: u64,
}
impl Writer {
    pub(crate) fn len(&self) -> u64 {
        self.payload.length
    }
    pub(crate) fn capacity(&self) -> u64 {
        self.payload.memory
    }
    pub(crate) fn write(&mut self, bytes: &[u8], maximum: u64) -> Result<()> {
        let next = self
            .payload
            .length
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| Error::limit("payload stream"))?;
        if next > maximum {
            return Err(Error::limit("payload stream"));
        }
        let store = self
            .payload
            .store
            .as_ref()
            .ok_or_else(|| Error::invalid("payload_store", "writer lacks custody"))?;
        let mut usage = store.lock()?;
        let total = usage
            .bytes
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| Error::limit("payload spool"))?;
        if total > store.inner.limits.spool_bytes.min(self.spool_maximum) {
            return Err(Error::limit("shared payload spool"));
        }
        self.payload
            .lease
            .as_mut()
            .ok_or_else(|| Error::invalid("payload_store", "writer lacks reservation"))?
            .grow(bytes.len() as u64)?;
        // Charge the full attempted append before I/O; even a partial failing
        // write remains reserved until the poisoned owner is dropped.
        usage.bytes = total;
        self.payload.charged += bytes.len() as u64;
        match &mut self.payload.backing {
            Backing::Memory(buffer) => {
                if next > buffer.capacity() as u64 {
                    let capacity = next.max(grown(buffer.capacity() as u64)).min(maximum);
                    let peak = usage
                        .memory
                        .checked_add(capacity)
                        .ok_or_else(|| Error::limit("payload capacity"))?;
                    if peak > (store.inner.limits.memory_bytes / 4).min(self.memory_maximum) {
                        return Err(Error::limit("shared payload memory"));
                    }
                    let size = usize::try_from(capacity)
                        .map_err(|_| Error::limit("payload platform capacity"))?;
                    buffer
                        .try_reserve_exact(size - buffer.len())
                        .map_err(|_| Error::limit("payload allocation"))?;
                    let actual = buffer.capacity() as u64;
                    let peak_exceeded = usage.memory.checked_add(actual).is_none_or(|n| {
                        n > (store.inner.limits.memory_bytes / 4).min(self.memory_maximum)
                    });
                    usage.memory = usage.memory - self.payload.memory + actual;
                    self.payload.memory = actual;
                    if peak_exceeded {
                        return Err(Error::limit("payload allocation capacity"));
                    }
                }
                buffer.extend_from_slice(bytes);
            }
            Backing::File { file, .. } => {
                let guard = file
                    .get_mut()
                    .map_err(|_| Error::invalid("payload_file", "poisoned spool"))?;
                let file = guard
                    .as_mut()
                    .ok_or_else(|| Error::invalid("payload_file", "closed spool"))?;
                file.seek(SeekFrom::Start(self.payload.length))
                    .map_err(io_error)?;
                file.write_all(bytes).map_err(io_error)?;
            }
        }
        self.payload.length = next;
        self.hash.update(bytes);
        Ok(())
    }
    pub(crate) fn finish(self) -> Result<(Payload, String)> {
        if let Backing::File { file, .. } = &self.payload.backing {
            let guard = file
                .lock()
                .map_err(|_| Error::invalid("payload_file", "poisoned spool"))?;
            if guard
                .as_ref()
                .ok_or_else(|| Error::invalid("payload_file", "closed spool"))?
                .metadata()
                .map_err(io_error)?
                .len()
                != self.payload.length
            {
                return Err(Error::invalid("payload_file", "spool length changed"));
            }
        }
        Ok((self.payload, self.hash.finish()))
    }
}
pub(crate) fn read_error(error: ReadError) -> Error {
    match error {
        ReadError::Cancelled => Error::new(
            Disposition::Cancelled,
            "cancelled",
            "payload read cancelled",
        ),
        ReadError::LimitExceeded => Error::limit("payload reader"),
        _ => Error::invalid("payload_stream", format!("payload read failed: {error:?}")),
    }
}
fn io_error(error: std::io::Error) -> Error {
    Error::new(Disposition::ProviderError, "payload_io", error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeclarationStorage, StagingSink, host::HostRoot};
    use regen_core::{ArtifactStorage, BindingStorage, NeverCancel, OutputSink};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "regen-payload-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn root(&self) -> HostRoot {
            HostRoot::authorize(&self.0).unwrap()
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn limits() -> Limits {
        let mut limits = Limits::bounded();
        limits.memory_bytes = 8 << 20;
        limits.spool_bytes = 32 << 20;
        limits
    }
    fn declaration(id: &str) -> DeclarationStorage {
        DeclarationStorage::new(
            id,
            "payload",
            "application/octet-stream",
            BindingStorage::new("fixture.payload/1", "1.0.0", "0".repeat(64)).unwrap(),
            16 << 20,
        )
        .unwrap()
    }
    #[test]
    fn interleaved_file_streams_exceed_memory_mode_without_materialization() {
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let store = root.payload_store("selected-spool", &limits).unwrap();
        assert!(root.payload_store("selected-spool", &limits).is_err());
        let declarations = [declaration("left"), declaration("right")];
        let mut sink = StagingSink::with_store(&declarations, &limits, store.clone()).unwrap();
        let left = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        let right = declarations[1].with_view(|d| sink.begin(d)).unwrap();
        let bytes = [0x95; CHUNK];
        for _ in 0..64 {
            sink.write(left, &bytes).unwrap();
            sink.write(right, &bytes).unwrap();
        }
        sink.end(right).unwrap();
        sink.end(left).unwrap();
        let generation = sink.finish("file-backed").unwrap();
        assert_eq!(store.retained_bytes().unwrap(), 8 << 20);
        assert!(directory.0.join("selected-spool").is_dir());
        for artifact in generation.outputs() {
            assert!(artifact.read_bytes(16 << 20, &NeverCancel).is_err());
            assert!(artifact.read_bytes(1, &NeverCancel).is_err());
            let mut buffer = [0; CHUNK];
            for offset in (0..artifact.metadata.len()).step_by(CHUNK) {
                assert_eq!(artifact.read_at(offset, &mut buffer).unwrap(), CHUNK);
                assert_eq!(buffer, bytes);
            }
            assert_eq!(
                artifact
                    .read_at(artifact.metadata.len(), &mut buffer)
                    .unwrap(),
                0
            );
            assert!(
                artifact
                    .read_at(artifact.metadata.len() + 1, &mut buffer)
                    .is_err()
            );
            artifact.verify(&NeverCancel).unwrap();
        }
        #[cfg(feature = "json")]
        {
            let inventory = generation.inventory_json().unwrap();
            let verified = crate::verify_inventory_json(&inventory, &generation, &limits).unwrap();
            assert_eq!(verified.total_bytes, 8 << 20);
        }
        drop(generation);
        assert_eq!(store.retained_bytes().unwrap(), 0);
        drop(store);
        assert!(!directory.0.join("selected-spool").exists());
    }
    #[test]
    fn aggregate_spool_rejection_poisons_and_releases_partial_custody() {
        let directory = Directory::new();
        let mut limits = limits();
        limits.spool_bytes = CHUNK as u64;
        let store = directory.root().payload_store("quota", &limits).unwrap();
        let declarations = [declaration("one")];
        let mut sink = StagingSink::with_store(&declarations, &limits, store.clone()).unwrap();
        let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        sink.write(stream, &[3; CHUNK]).unwrap();
        assert!(sink.write(stream, &[4]).is_err());
        assert!(sink.end(stream).is_err());
        assert!(sink.finish("rejected").is_err());
        assert_eq!(store.retained_bytes().unwrap(), 0);
    }
    #[test]
    fn held_file_io_failure_never_accepts_partial_payload() {
        let directory = Directory::new();
        let limits = limits();
        let store = directory
            .root()
            .payload_store("io-failure", &limits)
            .unwrap();
        let declarations = [declaration("one")];
        let mut sink = StagingSink::with_store(&declarations, &limits, store.clone()).unwrap();
        let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        sink.write(stream, b"observed prefix").unwrap();
        if let Backing::File { file, .. } = &sink.streams[0].payload.payload.backing {
            drop(file.lock().unwrap().take());
        } else {
            panic!("explicit file mode must hold a file");
        }
        assert!(sink.write(stream, b"later bytes").is_err());
        assert!(sink.end(stream).is_err());
        assert!(sink.finish("io-rejected").is_err());
        assert_eq!(store.retained_bytes().unwrap(), 0);
    }
    #[test]
    fn evidence_and_cloned_store_handles_use_one_envelope() {
        let limits = limits();
        let custody = ByteLedger::new(10);
        let store = PayloadStore::memory_shared(&limits, custody.clone());
        let shared = store.clone();
        let mut writer = store.begin(&limits).unwrap();
        writer.write(b"123456", 10).unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), 6);
        assert!(Payload::evidence(b"12345".to_vec(), &shared).is_err());
        let evidence = Payload::evidence(b"1234".to_vec(), &shared).unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), 10);
        drop(writer);
        assert_eq!(custody.retained_bytes().unwrap(), 4);
        drop(evidence);
        assert_eq!(custody.retained_bytes().unwrap(), 0);
    }
    #[test]
    fn uncertain_payload_cleanup_keeps_charge_and_poisons_scope() {
        let directory = Directory::new();
        let limits = limits();
        let custody = ByteLedger::new(32);
        let store = PayloadStore::memory_shared(&limits, custody.clone());
        let mut writer = store.begin(&limits).unwrap();
        let path = directory.0.join("named-payload");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        writer.payload.backing = Backing::File {
            file: Mutex::new(Some(file)),
            path: Some(path.clone()),
        };
        writer.write(b"owned bytes", 32).unwrap();
        let retained = directory.0.join("unresolved-payload");
        std::fs::rename(&path, &retained).unwrap();
        std::fs::create_dir(&path).unwrap();
        drop(writer);
        assert_eq!(custody.retained_bytes().unwrap(), 11);
        assert_eq!(std::fs::metadata(retained).unwrap().len(), 11);
        assert!(custody.reserve(1).is_err());
    }
    #[test]
    fn install_rejects_combined_peak_before_journal_or_stage_writes() {
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let custody = ByteLedger::new(3000);
        let store = PayloadStore::memory_shared(&limits, custody.clone());
        let declarations = [declaration("one")];
        let mut sink = StagingSink::with_store(&declarations, &limits, store).unwrap();
        let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        sink.write(stream, &[7; 2000]).unwrap();
        sink.end(stream).unwrap();
        let generation = sink.finish("install-overlap").unwrap();
        assert!(
            root.install(
                &generation,
                &[("one".into(), "one.bin".into())],
                "out",
                &limits
            )
            .is_err()
        );
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
        assert!(!directory.0.join(".regen-stage-out").exists());
        assert_eq!(custody.retained_bytes().unwrap(), 2000);
    }
    #[test]
    fn install_custody_releases_only_after_explicit_durable_cleanup() {
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let store = PayloadStore::memory_shared(&limits, ByteLedger::new(1 << 20));
        let custody = store.custody().clone();
        let declarations = [declaration("one")];
        let mut sink = StagingSink::with_store(&declarations, &limits, store).unwrap();
        let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        sink.write(stream, b"new").unwrap();
        sink.end(stream).unwrap();
        let generation = sink.finish("durable").unwrap();
        std::fs::create_dir(directory.0.join("out")).unwrap();
        std::fs::write(directory.0.join("out/old"), b"old-data").unwrap();
        let observation = root
            .install(
                &generation,
                &[("one".into(), "one.bin".into())],
                "out",
                &limits,
            )
            .unwrap();
        assert!(observation.synchronized);
        let journal = std::fs::metadata(directory.0.join(".regen-recovery-out.json"))
            .unwrap()
            .len();
        assert_eq!(custody.retained_bytes().unwrap(), 3 + 3 + 8 + journal);
        root.recover("out", crate::host::RecoveryAction::Observe, &limits)
            .unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), 3 + 3 + 8 + journal);
        let cleaned = root
            .recover("out", crate::host::RecoveryAction::Cleanup, &limits)
            .unwrap();
        assert!(cleaned.synchronized);
        assert!(cleaned.recovery.is_none());
        assert_eq!(custody.retained_bytes().unwrap(), 3);
        drop(generation);
        assert_eq!(custody.retained_bytes().unwrap(), 0);
        assert_eq!(
            std::fs::read(directory.0.join("out/one.bin")).unwrap(),
            b"new"
        );
    }
    #[test]
    fn interrupted_install_retains_reservation_and_abandonment_poisons_scope() {
        struct Interrupt;
        impl crate::host::InstallHooks for Interrupt {
            fn at(&self, point: crate::host::InstallPoint) -> std::io::Result<()> {
                if point == crate::host::InstallPoint::BeforeStageFile {
                    Err(std::io::Error::other("cancelled staging attempt"))
                } else {
                    Ok(())
                }
            }
        }
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let custody = ByteLedger::new(1 << 20);
        let store = PayloadStore::memory_shared(&limits, custody.clone());
        let declarations = [declaration("one")];
        let mut sink = StagingSink::with_store(&declarations, &limits, store).unwrap();
        let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        sink.write(stream, b"new").unwrap();
        sink.end(stream).unwrap();
        let generation = sink.finish("interrupted").unwrap();
        let observation = root
            .install_with(
                &generation,
                &[("one".into(), "one.bin".into())],
                "out",
                &limits,
                &Interrupt,
            )
            .unwrap();
        assert!(observation.cleanup_pending);
        let journal = std::fs::metadata(directory.0.join(".regen-recovery-out.json"))
            .unwrap()
            .len();
        assert_eq!(custody.retained_bytes().unwrap(), 3 + 3 + journal);
        drop(generation);
        assert_eq!(custody.retained_bytes().unwrap(), 3 + journal);
        assert!(directory.0.join(".regen-stage-out").exists());
        drop(root);
        assert_eq!(custody.retained_bytes().unwrap(), 3 + journal);
        assert!(custody.reserve(1).is_err());
    }
    #[test]
    fn fresh_recovery_admits_stage_backup_and_journal_before_effects() {
        struct StopAfterBackup;
        impl crate::host::InstallHooks for StopAfterBackup {
            fn at(&self, point: crate::host::InstallPoint) -> std::io::Result<()> {
                if point == crate::host::InstallPoint::AfterOldRename {
                    Err(std::io::Error::other("interrupted after backup transition"))
                } else {
                    Ok(())
                }
            }
        }
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let old_scope = ByteLedger::new(1 << 20);
        let store = PayloadStore::memory_shared(&limits, old_scope.clone());
        let declarations = [declaration("one")];
        let mut sink = StagingSink::with_store(&declarations, &limits, store).unwrap();
        let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        sink.write(stream, b"new").unwrap();
        sink.end(stream).unwrap();
        let generation = sink.finish("reopened").unwrap();
        std::fs::create_dir(directory.0.join("out")).unwrap();
        std::fs::write(directory.0.join("out/old"), b"old-data").unwrap();
        let observation = root
            .install_with(
                &generation,
                &[("one".into(), "one.bin".into())],
                "out",
                &limits,
                &StopAfterBackup,
            )
            .unwrap();
        assert!(observation.cleanup_pending);
        let journal = std::fs::metadata(directory.0.join(".regen-recovery-out.json"))
            .unwrap()
            .len();
        drop(generation);
        drop(root);
        assert!(old_scope.reserve(1).is_err());
        let reopened = directory.root();
        let too_small = ByteLedger::new(journal + 10);
        assert!(
            reopened
                .recover_shared(
                    "out",
                    crate::host::RecoveryAction::FinishNew,
                    &limits,
                    &too_small
                )
                .is_err()
        );
        assert!(!directory.0.join("out").exists());
        assert_eq!(
            std::fs::read(directory.0.join(".regen-old-out/old")).unwrap(),
            b"old-data"
        );
        assert_eq!(
            std::fs::read(directory.0.join(".regen-stage-out/one.bin")).unwrap(),
            b"new"
        );
        let custody = ByteLedger::new(1 << 20);
        let observed = reopened
            .recover_shared(
                "out",
                crate::host::RecoveryAction::Observe,
                &limits,
                &custody,
            )
            .unwrap();
        assert!(observed.cleanup_pending);
        assert_eq!(custody.retained_bytes().unwrap(), journal + 11);
        let another_handle = directory.root();
        another_handle
            .recover_shared(
                "out",
                crate::host::RecoveryAction::Observe,
                &limits,
                &custody,
            )
            .unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), journal + 11);
        let wrong_scope = ByteLedger::new(1 << 20);
        assert!(
            another_handle
                .recover_shared(
                    "out",
                    crate::host::RecoveryAction::FinishNew,
                    &limits,
                    &wrong_scope
                )
                .is_err()
        );
        assert_eq!(wrong_scope.retained_bytes().unwrap(), 0);
        reopened
            .recover_shared(
                "out",
                crate::host::RecoveryAction::FinishNew,
                &limits,
                &custody,
            )
            .unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), journal + 11);
        let cleaned = another_handle
            .recover_shared(
                "out",
                crate::host::RecoveryAction::Cleanup,
                &limits,
                &custody,
            )
            .unwrap();
        assert!(cleaned.synchronized);
        assert_eq!(custody.retained_bytes().unwrap(), 0);
        assert_eq!(
            std::fs::read(directory.0.join("out/one.bin")).unwrap(),
            b"new"
        );
    }
    #[test]
    fn review_custody_missing_recovery_does_not_poison_unrelated_payloads() {
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let custody = ByteLedger::new(limits.spool_bytes);
        let store = PayloadStore::memory_shared(&limits, custody.clone());
        assert!(
            root.recover_shared(
                "out",
                crate::host::RecoveryAction::Observe,
                &limits,
                &custody
            )
            .is_err()
        );
        let mut writer = store.begin(&limits).unwrap();
        writer
            .write(b"valid after read-only absence", 1024)
            .unwrap();
        let (payload, _) = writer.finish().unwrap();
        assert_eq!(
            payload.read_bytes(1024, &NeverCancel).unwrap().as_ref(),
            b"valid after read-only absence"
        );
    }
    #[test]
    fn review_custody_evidence_enforces_aggregate_resident_capacity() {
        let limits = limits();
        let store = PayloadStore::memory_bounded(&limits);
        let admitted =
            Payload::evidence(vec![1; (limits.memory_bytes / 4) as usize], &store).unwrap();
        assert!(Payload::evidence(vec![2], &store).is_err());
        assert_eq!(store.retained_bytes().unwrap(), limits.memory_bytes / 4);
        drop(admitted);
        let later = Payload::evidence(vec![3], &store).unwrap();
        assert_eq!(later.read_bytes(1, &NeverCancel).unwrap().as_ref(), b"\x03");
    }
    #[test]
    fn review_custody_evidence_enforces_shared_handle_ceiling() {
        let mut limits = limits();
        limits.artifacts = 1;
        limits.resources = 1;
        limits.streams = 1;
        let store = PayloadStore::memory_bounded(&limits);
        let held = (0..3)
            .map(|_| Payload::evidence(Vec::new(), &store).unwrap())
            .collect::<Vec<_>>();
        assert!(Payload::evidence(Vec::new(), &store).is_err());
        drop(held);
        let mut writer = store.begin(&limits).unwrap();
        writer.write(b"after release", 1024).unwrap();
        let (payload, _) = writer.finish().unwrap();
        assert_eq!(
            payload.read_bytes(1024, &NeverCancel).unwrap().as_ref(),
            b"after release"
        );
    }
    #[test]
    fn review_custody_empty_cleanup_failure_blocks_new_admission() {
        let directory = Directory::new();
        let limits = limits();
        let custody = ByteLedger::new(32);
        let store = PayloadStore::memory_shared(&limits, custody.clone());
        let mut writer = store.begin(&limits).unwrap();
        let path = directory.0.join("empty-owned-payload");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        writer.payload.backing = Backing::File {
            file: Mutex::new(Some(file)),
            path: Some(path.clone()),
        };
        std::fs::rename(&path, directory.0.join("retained-empty-payload")).unwrap();
        std::fs::create_dir(&path).unwrap();
        drop(writer);
        assert_eq!(custody.retained_bytes().unwrap(), 0);
        assert!(
            custody.reserve(1).is_err(),
            "unresolved empty-file custody must still fail closed"
        );
    }
    #[test]
    fn review_custody_partial_journal_returns_explicit_recovery_observation() {
        struct StopAfterJournalCreate;
        impl crate::host::InstallHooks for StopAfterJournalCreate {
            fn at(&self, point: crate::host::InstallPoint) -> std::io::Result<()> {
                if point == crate::host::InstallPoint::AfterJournalCreate {
                    Err(std::io::Error::other("interrupted initial journal write"))
                } else {
                    Ok(())
                }
            }
        }
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let store = PayloadStore::memory_bounded(&limits);
        let custody = store.custody().clone();
        let declarations = [declaration("one")];
        let mut sink = StagingSink::with_store(&declarations, &limits, store).unwrap();
        let stream = declarations[0]
            .with_view(|declaration| sink.begin(declaration))
            .unwrap();
        sink.write(stream, b"new").unwrap();
        sink.end(stream).unwrap();
        let generation = sink.finish("journal-fault").unwrap();
        let observation = root
            .install_with(
                &generation,
                &[("one".into(), "one.bin".into())],
                "out",
                &limits,
                &StopAfterJournalCreate,
            )
            .unwrap();
        assert!(!observation.synchronized);
        assert!(observation.cleanup_pending);
        assert_eq!(
            observation.recovery.as_deref(),
            Some(".regen-recovery-out.json")
        );
        assert!(observation.error.is_some());
        assert_eq!(
            std::fs::read(directory.0.join(".regen-recovery-out.json")).unwrap(),
            b""
        );
        assert!(!directory.0.join(".regen-stage-out").exists());
        drop(generation);
        drop(root);
        assert!(custody.reserve(1).is_err());
    }
    fn source(directory: &Directory) -> ArtifactStorage {
        let mut file = File::create(directory.0.join("source")).unwrap();
        let mut hash = StreamHasher::default();
        let bytes = [0x71; CHUNK];
        for _ in 0..32 {
            file.write_all(&bytes).unwrap();
            hash.update(&bytes);
        }
        let digest = hash.finish();
        let profile = BindingStorage::new("fixture.payload/1", "1.0.0", "0".repeat(64)).unwrap();
        profile
            .with_view(|profile| {
                ArtifactStorage::from_view(&ArtifactRef {
                    id: &Id("source"),
                    role: &Id("input"),
                    media_type: "application/octet-stream",
                    profile,
                    bytes: (32 * CHUNK) as u64,
                    sha256: &Digest(&digest),
                    display_name: Some("Source description"),
                })
            })
            .unwrap()
    }
    #[test]
    fn held_ingress_freezes_once_and_survives_later_source_changes() {
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let metadata = source(&directory);
        let store = root.payload_store("snapshot", &limits).unwrap();
        metadata.with_view(|artifact| {
            let sources = std::collections::BTreeMap::from([("source".into(), "source".into())]);
            let ingress = root
                .open_build_inputs(&[artifact], &sources, &limits)
                .unwrap();
            let frozen = crate::snapshot::Snapshot::capture(
                &[artifact],
                &ingress,
                &store,
                &limits,
                &NeverCancel,
            )
            .unwrap();
            std::fs::write(directory.0.join("source"), b"changed").unwrap();
            let mut bytes = [0; CHUNK];
            assert!(ingress.read_at(artifact, 0, &mut bytes).is_err());
            assert_eq!(frozen.read_at(artifact, 0, &mut bytes).unwrap(), CHUNK);
            assert!(bytes.iter().all(|b| *b == 0x71));
            assert!(
                frozen
                    .read_bytes("source", limits.stream_bytes, &NeverCancel)
                    .is_err()
            );
        });
        assert_eq!(store.retained_bytes().unwrap(), 0);
    }
    #[test]
    fn cancellation_during_freeze_releases_partial_file() {
        struct Cancel(AtomicU64);
        impl Cancellation for Cancel {
            fn is_cancelled(&self) -> bool {
                self.0.fetch_add(1, Ordering::Relaxed) >= 4
            }
        }
        let directory = Directory::new();
        let root = directory.root();
        let limits = limits();
        let metadata = source(&directory);
        let store = root.payload_store("cancelled", &limits).unwrap();
        metadata.with_view(|artifact| {
            let sources = std::collections::BTreeMap::from([("source".into(), "source".into())]);
            let ingress = root
                .open_build_inputs(&[artifact], &sources, &limits)
                .unwrap();
            let error = store
                .capture(&ingress, artifact, &limits, &Cancel(AtomicU64::new(0)))
                .unwrap_err();
            assert_eq!(error.disposition, Disposition::Cancelled);
        });
        assert_eq!(store.retained_bytes().unwrap(), 0);
    }
}
