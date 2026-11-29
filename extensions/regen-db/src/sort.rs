// SPDX-License-Identifier: Apache-2.0
//! Caller-owned directory capability, extension-owned files only. No temp-dir,
//! environment, PATH, input-path or database discovery.
use crate::{Budget, Result, invalid, io, limit};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
struct OwnedRun {
    path: PathBuf,
    lease: regen_core::ByteLease,
}
pub struct Scratch {
    directory: PathBuf,
    files: Vec<OwnedRun>,
    next: u64,
    live: u64,
    custody: regen_core::ByteLedger,
}
impl Scratch {
    /// Creates a new directory; an existing directory (including a symlink)
    /// rejects. The caller must supply a private, stable parent directory.
    pub fn create(directory: impl AsRef<Path>) -> Result<Self> {
        Self::create_shared(
            directory,
            regen_core::ByteLedger::new(crate::Limits::default().spool_bytes),
        )
    }
    /// Use the caller's single logical envelope, including host-owned copies.
    pub fn create_shared(
        directory: impl AsRef<Path>,
        custody: regen_core::ByteLedger,
    ) -> Result<Self> {
        let directory = directory.as_ref().to_path_buf();
        std::fs::create_dir(&directory).map_err(io)?;
        Ok(Self {
            directory,
            files: Vec::new(),
            next: 0,
            live: 0,
            custody,
        })
    }
    fn new_file(&mut self) -> Result<(PathBuf, File)> {
        let lease = self.custody.reserve(0)?;
        let n = self.next;
        self.next = self.next.checked_add(1).ok_or_else(limit)?;
        let p = self.directory.join(format!("run-{n}.bin"));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&p)
            .map_err(io)?;
        self.files.push(OwnedRun {
            path: p.clone(),
            lease,
        });
        Ok((p, file))
    }
    #[cfg(feature = "source-extraction")]
    pub(crate) fn capture(&mut self, maximum: u64) -> Result<Captured> {
        let (_, file) = self.new_file()?;
        let owned = self
            .files
            .pop()
            .ok_or_else(|| invalid("inconsistent_snapshot", "missing capture custody"))?;
        Ok(Captured {
            owned: Some(owned),
            file: std::cell::RefCell::new(Some(file)),
            maximum,
            sealed: false,
        })
    }
    fn write(
        &mut self,
        path: &Path,
        file: &mut File,
        bytes: &[u8],
        budget: &Budget<'_>,
    ) -> Result<()> {
        budget.check()?;
        let n = self
            .live
            .checked_add(bytes.len() as u64)
            .ok_or_else(limit)?;
        if n > budget.limits.spool_bytes
            || self
                .custody
                .retained_bytes()?
                .checked_add(bytes.len() as u64)
                .ok_or_else(limit)?
                > budget.limits.spool_bytes
        {
            return Err(limit());
        }
        let owned = self
            .files
            .iter_mut()
            .find(|owned| owned.path == path)
            .ok_or_else(|| invalid("inconsistent_snapshot", "unowned sort run"))?;
        owned.lease.grow(bytes.len() as u64)?;
        self.live = n;
        // Charge the complete attempt, including a partially failing write.
        file.write_all(bytes).map_err(io)?;
        Ok(())
    }
    fn remove(&mut self, path: &Path) -> Result<()> {
        let index = self
            .files
            .iter()
            .position(|owned| owned.path == path)
            .ok_or_else(|| invalid("inconsistent_snapshot", "unowned sort run"))?;
        std::fs::remove_file(path).map_err(io)?;
        let owned = self.files.remove(index);
        self.live -= owned.lease.bytes();
        owned.lease.release();
        Ok(())
    }
    pub fn live_bytes(&self) -> u64 {
        self.live
    }
    fn cleanup(&mut self) -> Result<()> {
        let paths = std::mem::take(&mut self.files);
        let mut failure = None;
        for owned in paths {
            if let Err(error) = std::fs::remove_file(&owned.path) {
                self.files.push(owned);
                failure = Some(error);
            } else {
                self.live -= owned.lease.bytes();
                owned.lease.release();
            }
        }
        if let Some(error) = failure {
            return Err(io(error));
        }
        self.live = 0;
        Ok(())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.cleanup();
        let _ = std::fs::remove_dir(&self.directory);
    }
}

/// Invocation-local copy of actual normalized output. It shares the sort/host
/// byte ledger and releases custody only after closing and removing its file.
#[cfg(feature = "source-extraction")]
pub(crate) struct Captured {
    owned: Option<OwnedRun>,
    file: std::cell::RefCell<Option<File>>,
    maximum: u64,
    sealed: bool,
}
#[cfg(feature = "source-extraction")]
impl Captured {
    pub(crate) fn write(&mut self, bytes: &[u8], budget: &Budget<'_>) -> Result<()> {
        budget.check()?;
        if self.sealed {
            return Err(invalid("inconsistent_snapshot", "sealed normalized output"));
        }
        let owned = self
            .owned
            .as_mut()
            .ok_or_else(|| invalid("inconsistent_snapshot", "missing normalized output custody"))?;
        if owned
            .lease
            .bytes()
            .checked_add(bytes.len() as u64)
            .ok_or_else(limit)?
            > self.maximum
            || owned
                .lease
                .ledger()
                .retained_bytes()?
                .checked_add(bytes.len() as u64)
                .ok_or_else(limit)?
                > budget.limits.spool_bytes
        {
            return Err(limit());
        }
        owned.lease.grow(bytes.len() as u64)?;
        self.file
            .get_mut()
            .as_mut()
            .ok_or_else(|| invalid("inconsistent_snapshot", "closed normalized output"))?
            .write_all(bytes)
            .map_err(io)
    }
    pub(crate) fn seal(&mut self, length: u64) -> Result<()> {
        if self.sealed || self.owned.as_ref().map(|owned| owned.lease.bytes()) != Some(length) {
            return Err(invalid(
                "inconsistent_snapshot",
                "normalized output capture length differs",
            ));
        }
        self.sealed = true;
        Ok(())
    }
    pub(crate) fn read_at(
        &self,
        offset: u64,
        bytes: &mut [u8],
    ) -> std::result::Result<usize, regen_core::ReadError> {
        use regen_core::ReadError;
        if !self.sealed {
            return Err(ReadError::Unavailable);
        }
        let length = self
            .owned
            .as_ref()
            .ok_or(ReadError::Unavailable)?
            .lease
            .bytes();
        let remaining = length.checked_sub(offset).ok_or(ReadError::OutOfBounds)?;
        let count = bytes
            .len()
            .min(usize::try_from(remaining).unwrap_or(usize::MAX));
        let mut borrowed = self
            .file
            .try_borrow_mut()
            .map_err(|_| ReadError::Unavailable)?;
        let file = borrowed.as_mut().ok_or(ReadError::Unavailable)?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|_| ReadError::Unavailable)?;
        file.read(&mut bytes[..count])
            .map_err(|_| ReadError::Unavailable)
    }
}
#[cfg(feature = "source-extraction")]
impl Drop for Captured {
    fn drop(&mut self) {
        drop(self.file.get_mut().take());
        if let Some(owned) = self.owned.take() {
            if std::fs::remove_file(&owned.path).is_ok() {
                owned.lease.release();
            } else {
                owned.lease.ledger().poison();
            }
        }
    }
}
struct Run {
    path: PathBuf,
    file: File,
}
struct Head {
    run: Run,
    row: Option<Vec<u8>>,
}
fn next(run: &mut Run, budget: &Budget<'_>, occupied: u64) -> Result<Option<Vec<u8>>> {
    budget.check()?;
    let mut size = [0u8; 8];
    let n = run.file.read(&mut size[..1]).map_err(io)?;
    if n == 0 {
        return Ok(None);
    }
    run.file.read_exact(&mut size[1..]).map_err(io)?;
    let len = u64::from_be_bytes(size);
    if len == 0
        || len > budget.limits.encoded_row_bytes
        || occupied
            .checked_add(len)
            .and_then(|n| n.checked_add(4096))
            .is_none_or(|n| n > budget.working_bytes().unwrap_or(0))
    {
        return Err(limit());
    }
    let len = usize::try_from(len).map_err(|_| limit())?;
    let mut row = Vec::new();
    row.try_reserve_exact(len).map_err(|_| limit())?;
    row.resize(len, 0);
    run.file.read_exact(&mut row).map_err(io)?;
    Ok(Some(row))
}
fn write_run(scratch: &mut Scratch, rows: &mut Vec<Vec<u8>>, budget: &Budget<'_>) -> Result<Run> {
    rows.sort_unstable();
    let (path, mut file) = scratch.new_file()?;
    for row in rows.iter() {
        scratch.write(&path, &mut file, &(row.len() as u64).to_be_bytes(), budget)?;
        scratch.write(&path, &mut file, row, budget)?;
    }
    rows.clear();
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    Ok(Run { path, file })
}
fn merge(scratch: &mut Scratch, runs: Vec<Run>, budget: &Budget<'_>) -> Result<Run> {
    if runs.len() < 2 || runs.len() as u64 > budget.limits.sort_fan_in {
        return Err(limit());
    }
    let (path, mut file) = scratch.new_file()?;
    let mut heads = Vec::new();
    let mut occupied = 4096u64;
    for mut run in runs {
        let row = next(&mut run, budget, occupied)?;
        occupied = occupied
            .checked_add(row.as_ref().map_or(0, |r| r.capacity() as u64))
            .ok_or_else(limit)?;
        heads.push(Head { run, row });
    }
    loop {
        budget.check()?;
        let selected = heads
            .iter()
            .enumerate()
            .filter_map(|(i, h)| h.row.as_ref().map(|r| (i, r)))
            .min_by(|a, b| a.1.cmp(b.1))
            .map(|(i, _)| i);
        let Some(i) = selected else {
            break;
        };
        let row = heads[i]
            .row
            .take()
            .ok_or_else(|| invalid("inconsistent_snapshot", "missing merge head"))?;
        scratch.write(&path, &mut file, &(row.len() as u64).to_be_bytes(), budget)?;
        scratch.write(&path, &mut file, &row, budget)?;
        occupied = occupied
            .checked_sub(row.capacity() as u64)
            .ok_or_else(limit)?;
        drop(row);
        let row = next(&mut heads[i].run, budget, occupied)?;
        occupied = occupied
            .checked_add(row.as_ref().map_or(0, |r| r.capacity() as u64))
            .ok_or_else(limit)?;
        heads[i].row = row;
    }
    for head in heads {
        drop(head.run.file);
        scratch.remove(&head.run.path)?;
    }
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    Ok(Run { path, file })
}
/// Each producer result is one fully canonical encoded row, including LF.
/// All duplicates survive. Memory and spool failures reject, never change order.
pub fn external_sort(
    produce: impl FnMut() -> Result<Option<Vec<u8>>>,
    scratch: &mut Scratch,
    budget: &Budget<'_>,
    emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<u64> {
    if !scratch.files.is_empty() || scratch.live != 0 {
        return Err(invalid(
            "inconsistent_snapshot",
            "scratch contains incomplete prior output",
        ));
    }
    let result = sort_inner(produce, scratch, budget, emit);
    if result.is_err() {
        scratch.cleanup()?;
    }
    result
}
fn sort_inner(
    mut produce: impl FnMut() -> Result<Option<Vec<u8>>>,
    scratch: &mut Scratch,
    budget: &Budget<'_>,
    mut emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<u64> {
    let mut rows = Vec::new();
    let mut used = 0u64;
    let mut count = 0u64;
    let mut runs = Vec::new();
    while let Some(row) = produce()? {
        budget.check()?;
        count = count.checked_add(1).ok_or_else(limit)?;
        if count > budget.limits.rows {
            return Err(limit());
        }
        let cost = (row.capacity() as u64)
            .checked_add(std::mem::size_of::<Vec<u8>>() as u64)
            .ok_or_else(limit)?;
        if row.len() as u64 > budget.limits.encoded_row_bytes || cost > budget.limits.sort_run_bytes
        {
            return Err(limit());
        }
        if used
            .checked_add(cost)
            .is_none_or(|n| n > budget.limits.sort_run_bytes)
        {
            runs.push(write_run(scratch, &mut rows, budget)?);
            used = 0;
        }
        used = used.checked_add(cost).ok_or_else(limit)?;
        rows.try_reserve_exact(1).map_err(|_| limit())?;
        rows.push(row);
        // Bound open handles and run metadata too; reduce before another group.
        if runs.len() >= budget.limits.sort_fan_in as usize && runs.len() > 1 {
            let group = std::mem::take(&mut runs);
            runs.push(merge(scratch, group, budget)?);
        }
        if runs.len() == 1 && budget.limits.sort_fan_in < 2 {
            return Err(limit());
        }
    }
    if !rows.is_empty() {
        runs.push(write_run(scratch, &mut rows, budget)?);
    }
    drop(rows);
    while runs.len() > 1 {
        if budget.limits.sort_fan_in < 2 {
            return Err(limit());
        }
        let group = std::mem::take(&mut runs);
        runs.push(merge(scratch, group, budget)?);
    }
    if let Some(mut run) = runs.pop() {
        while let Some(row) = next(&mut run, budget, 0)? {
            emit(&row)?;
        }
        drop(run.file);
        scratch.remove(&run.path)?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{ByteLedger, NeverCancel};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fn scratch(custody: ByteLedger) -> Scratch {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&parent).unwrap();
        Scratch::create_shared(
            parent.join(format!(
                "custody-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            )),
            custody,
        )
        .unwrap()
    }
    fn budget() -> Budget<'static> {
        Budget::new(crate::Limits::default(), &NeverCancel).unwrap()
    }
    #[test]
    fn merger_charges_old_runs_and_full_new_attempt() {
        let custody = ByteLedger::new(39);
        let mut scratch = scratch(custody.clone());
        let budget = budget();
        let first = write_run(&mut scratch, &mut vec![b"a\n".to_vec()], &budget).unwrap();
        let second = write_run(&mut scratch, &mut vec![b"b\n".to_vec()], &budget).unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), 20);
        assert!(merge(&mut scratch, vec![first, second], &budget).is_err());
        assert_eq!(scratch.live_bytes(), 38);
        assert_eq!(custody.retained_bytes().unwrap(), 38);
        assert_eq!(
            scratch
                .files
                .iter()
                .map(|owned| std::fs::metadata(&owned.path).unwrap().len())
                .sum::<u64>(),
            38
        );
        scratch.cleanup().unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), 0);
    }
    #[test]
    fn attempted_failed_write_stays_charged_until_confirmed_removal() {
        let custody = ByteLedger::new(10);
        let mut scratch = scratch(custody.clone());
        let (path, writable) = scratch.new_file().unwrap();
        drop(writable);
        let mut readonly = File::open(&path).unwrap();
        assert!(
            scratch
                .write(&path, &mut readonly, b"attempt", &budget())
                .is_err()
        );
        assert_eq!(scratch.live_bytes(), 7);
        assert_eq!(custody.retained_bytes().unwrap(), 7);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        drop(readonly);
        scratch.remove(&path).unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), 0);
    }
    #[test]
    fn cleanup_failure_retains_residual_charge_and_drop_poisons_admission() {
        let custody = ByteLedger::new(20);
        let mut scratch = scratch(custody.clone());
        let (path, mut file) = scratch.new_file().unwrap();
        scratch
            .write(&path, &mut file, b"residual", &budget())
            .unwrap();
        drop(file);
        let retained = scratch.directory.join("unresolved");
        std::fs::rename(&path, &retained).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(scratch.cleanup().is_err());
        assert_eq!(scratch.live_bytes(), 8);
        assert_eq!(custody.retained_bytes().unwrap(), 8);
        let directory = scratch.directory.clone();
        drop(scratch);
        assert!(custody.reserve(1).is_err());
        assert_eq!(std::fs::metadata(&retained).unwrap().len(), 8);
        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn composed_payload_and_sort_reject_before_unreserved_run_bytes() {
        let custody = ByteLedger::new(15);
        let limits = regen_core::contracts::Limits::bounded();
        let store = regen_build::PayloadStore::memory_shared(&limits, custody.clone());
        let declaration = regen_build::DeclarationStorage::new(
            "output",
            "payload",
            "application/octet-stream",
            regen_core::BindingStorage::new("test.bytes/1", "1.0.0", "0".repeat(64)).unwrap(),
            32,
        )
        .unwrap();
        let declarations = [declaration];
        let mut sink =
            regen_build::StagingSink::with_store(&declarations, &limits, store.clone()).unwrap();
        use regen_core::OutputSink;
        let stream = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        sink.write(stream, b"123456").unwrap();
        let mut scratch = scratch(custody.clone());
        assert!(write_run(&mut scratch, &mut vec![b"a\n".to_vec()], &budget()).is_err());
        // The 8-byte header fits beside the 6-byte payload; the 2-byte row
        // rejects despite both local quotas independently admitting the run.
        assert_eq!(custody.retained_bytes().unwrap(), 14);
        assert_eq!(std::fs::metadata(&scratch.files[0].path).unwrap().len(), 8);
        scratch.cleanup().unwrap();
        drop(sink);
        drop(store);
        assert_eq!(custody.retained_bytes().unwrap(), 0);
    }
    #[cfg(feature = "source-extraction")]
    #[test]
    fn captured_output_shares_custody_and_releases_only_after_removal() {
        let custody = ByteLedger::new(20);
        let host = custody.reserve(6).unwrap();
        let mut scratch = scratch(custody.clone());
        let mut captured = scratch.capture(8).unwrap();
        let path = captured.owned.as_ref().unwrap().path.clone();
        let mut buffer = [0; 3];
        assert!(matches!(
            captured.read_at(0, &mut buffer),
            Err(regen_core::ReadError::Unavailable)
        ));
        captured.write(b"abcdefgh", &budget()).unwrap();
        captured.seal(8).unwrap();
        assert_eq!(captured.read_at(2, &mut buffer).unwrap(), 3);
        assert_eq!(&buffer, b"cde");
        assert_eq!(captured.read_at(8, &mut buffer).unwrap(), 0);
        assert!(matches!(
            captured.read_at(9, &mut buffer),
            Err(regen_core::ReadError::OutOfBounds)
        ));
        assert!(captured.write(b"x", &budget()).is_err());
        assert!(write_run(&mut scratch, &mut vec![b"x\n".to_vec()], &budget()).is_err());
        assert_eq!(custody.retained_bytes().unwrap(), 14);
        assert_eq!(std::fs::read(&path).unwrap(), b"abcdefgh");
        drop(captured);
        assert!(!path.exists());
        assert_eq!(custody.retained_bytes().unwrap(), 6);
        scratch.cleanup().unwrap();
        host.release();
        assert_eq!(custody.retained_bytes().unwrap(), 0);
    }
    #[cfg(feature = "source-extraction")]
    #[test]
    fn captured_failed_write_retains_attempt_until_owned_file_is_removed() {
        let custody = ByteLedger::new(10);
        let mut scratch = scratch(custody.clone());
        let mut captured = scratch.capture(10).unwrap();
        let path = captured.owned.as_ref().unwrap().path.clone();
        drop(captured.file.get_mut().take());
        *captured.file.get_mut() = Some(File::open(&path).unwrap());
        assert!(captured.write(b"attempt", &budget()).is_err());
        assert_eq!(custody.retained_bytes().unwrap(), 7);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        drop(captured);
        assert!(!path.exists());
        assert_eq!(custody.retained_bytes().unwrap(), 0);
    }
    #[cfg(feature = "source-extraction")]
    #[test]
    fn captured_cleanup_failure_keeps_residual_charge_and_poison() {
        let custody = ByteLedger::new(10);
        let mut scratch = scratch(custody.clone());
        let mut captured = scratch.capture(10).unwrap();
        let path = captured.owned.as_ref().unwrap().path.clone();
        captured.write(b"residual", &budget()).unwrap();
        let retained = scratch.directory.join("retained-capture");
        std::fs::rename(&path, &retained).unwrap();
        std::fs::create_dir(&path).unwrap();
        drop(captured);
        assert_eq!(custody.retained_bytes().unwrap(), 8);
        assert!(custody.reserve(1).is_err());
        assert_eq!(std::fs::read(&retained).unwrap(), b"residual");
        std::fs::remove_dir(path).unwrap();
        std::fs::remove_file(retained).unwrap();
    }
    #[cfg(feature = "source-extraction")]
    #[test]
    fn cancelled_capture_has_no_write_and_truncated_capture_cannot_pass_readback() {
        struct Cancel(std::sync::atomic::AtomicBool);
        impl regen_core::Cancellation for Cancel {
            fn is_cancelled(&self) -> bool {
                self.0.load(Ordering::SeqCst)
            }
        }
        let cancel = Cancel(std::sync::atomic::AtomicBool::new(false));
        let budget = Budget::new(crate::Limits::default(), &cancel).unwrap();
        let custody = ByteLedger::new(10);
        let mut scratch = scratch(custody.clone());
        let mut captured = scratch.capture(10).unwrap();
        cancel.0.store(true, Ordering::SeqCst);
        assert_eq!(
            captured.write(b"abc", &budget).unwrap_err().disposition,
            regen_core::contracts::Disposition::Cancelled
        );
        assert_eq!(custody.retained_bytes().unwrap(), 0);
        cancel.0.store(false, Ordering::SeqCst);
        captured.write(b"abc", &budget).unwrap();
        captured.seal(3).unwrap();
        let artifact = regen_core::ArtifactStorage::capture(
            "captured",
            "payload",
            "application/octet-stream",
            regen_core::BindingStorage::new("test.bytes/1", "1.0.0", "0".repeat(64)).unwrap(),
            b"abc",
        )
        .unwrap();
        struct Reader<'a> {
            captured: &'a Captured,
            artifact: &'a regen_core::ArtifactStorage,
        }
        impl regen_core::ArtifactReader for Reader<'_> {
            fn read_at(
                &self,
                a: &regen_core::contracts::ArtifactRef<'_>,
                offset: u64,
                bytes: &mut [u8],
            ) -> std::result::Result<usize, regen_core::ReadError> {
                if !self.artifact.matches(a) {
                    return Err(regen_core::ReadError::UnknownHandle);
                }
                self.captured.read_at(offset, bytes)
            }
        }
        let observed = artifact
            .with_view(|a| {
                crate::codec::read_artifact(
                    &Reader {
                        captured: &captured,
                        artifact: &artifact,
                    },
                    a,
                    &budget,
                    10,
                )
            })
            .unwrap();
        assert_eq!(observed, b"abc");
        captured
            .file
            .get_mut()
            .as_mut()
            .unwrap()
            .set_len(2)
            .unwrap();
        let error = artifact
            .with_view(|a| {
                crate::codec::read_artifact(
                    &Reader {
                        captured: &captured,
                        artifact: &artifact,
                    },
                    a,
                    &budget,
                    10,
                )
            })
            .unwrap_err();
        assert_eq!(error.code, "inconsistent_snapshot");
        drop(captured);
        assert_eq!(custody.retained_bytes().unwrap(), 0);
    }
}
