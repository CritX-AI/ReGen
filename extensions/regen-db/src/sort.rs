// SPDX-License-Identifier: Apache-2.0
//! Caller-owned directory capability, extension-owned files only. No temp-dir,
//! environment, PATH, input-path or database discovery.
use crate::{Budget, Result, invalid, io, limit};
use std::{
    fs::{File, OpenOptions},
    io::{BufReader, BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
};
/// What a sort refusal names, so a caller can tell the row, the memory and the disk apart.
pub const SORT_ROW: &str = "DB bounded capacity exhausted; no truncation: sorted row length";
pub const SORT_RUN: &str = "DB bounded capacity exhausted; no truncation: sort run memory";
pub const SORT_MERGE: &str = "DB bounded capacity exhausted; no truncation: sort merge memory";
pub const SORT_SPOOL: &str = "DB bounded capacity exhausted; no truncation: sort spool";
fn sort_limit(what: &'static str) -> regen_core::Error {
    regen_core::Error::new(
        regen_core::contracts::Disposition::LimitExceeded,
        "limit_exceeded",
        what,
    )
}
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
impl std::fmt::Debug for Scratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scratch")
            .field("files", &self.files.len())
            .field("live", &self.live)
            .finish_non_exhaustive()
    }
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
    /// Creates a new directory with a unique name under `parent`, which the caller names (a
    /// command names the system's temporary directory). On Unix the directory and its files
    /// are owner-only; elsewhere they have the access rules of `parent`. An existing name is
    /// never reused.
    ///
    /// # Errors
    /// Refuses when no unused name can be created.
    pub fn create_private(parent: &Path, prefix: &str, spool_bytes: u64) -> Result<Self> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut last = None;
        for n in 0..64u32 {
            let directory = parent.join(format!("{prefix}-{}-{stamp}-{n}", std::process::id()));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            match builder.create(&directory) {
                Ok(()) => {
                    // The mode is set again so a umask cannot widen or narrow it. If that
                    // fails, the new directory is removed and the refusal names it.
                    #[cfg(unix)]
                    if let Err(e) = std::fs::set_permissions(
                        &directory,
                        std::os::unix::fs::PermissionsExt::from_mode(0o700),
                    ) {
                        let removed = std::fs::remove_dir(&directory).is_ok();
                        return Err(invalid(
                            "sort_directory",
                            format!(
                                "the sort directory {} could not be made private ({e}){}",
                                directory.display(),
                                if removed {
                                    " and was removed"
                                } else {
                                    "; remove it"
                                }
                            ),
                        ));
                    }
                    return Ok(Self {
                        directory,
                        files: Vec::new(),
                        next: 0,
                        live: 0,
                        custody: regen_core::ByteLedger::new(spool_bytes),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => return Err(io(e)),
            }
        }
        Err(io(last.unwrap_or_else(|| {
            std::io::ErrorKind::AlreadyExists.into()
        })))
    }
    /// The directory the runs are written to.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    /// Remove every run and the directory, and say whether that failed.
    ///
    /// # Errors
    /// Returns the failure to remove a run or the directory.
    pub fn close(mut self) -> Result<()> {
        self.cleanup()?;
        std::fs::remove_dir(&self.directory).map_err(io)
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
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&p).map_err(io)?;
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
        file: &mut impl Write,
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
            return Err(sort_limit(SORT_SPOOL));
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
        file.seek(std::io::SeekFrom::Start(offset))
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
#[derive(Debug)]
struct Run {
    path: PathBuf,
    file: BufReader<File>,
    /// Bytes a row of this run may exceed `encoded_row_bytes` by: its sorter's key prefix.
    extra: u64,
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
    if len == 0 || len > budget.limits.encoded_row_bytes.saturating_add(run.extra) {
        return Err(sort_limit(SORT_ROW));
    }
    if occupied
        .checked_add(len)
        .and_then(|n| n.checked_add(4096))
        .is_none_or(|n| n > budget.working_bytes().unwrap_or(0))
    {
        return Err(sort_limit(SORT_MERGE));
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
    let mut out = BufWriter::with_capacity(64 * 1024, &mut file);
    for row in rows.iter() {
        scratch.write(&path, &mut out, &(row.len() as u64).to_be_bytes(), budget)?;
        scratch.write(&path, &mut out, row, budget)?;
    }
    out.flush().map_err(io)?;
    drop(out);
    rows.clear();
    file.rewind().map_err(io)?;
    Ok(Run {
        path,
        file: BufReader::new(file),
        extra: 0,
    })
}
fn merge(scratch: &mut Scratch, runs: Vec<Run>, budget: &Budget<'_>) -> Result<Run> {
    if runs.len() < 2 || runs.len() as u64 > budget.limits.sort_fan_in {
        return Err(limit());
    }
    let extra = runs.iter().map(|run| run.extra).max().unwrap_or(0);
    let (path, mut file) = scratch.new_file()?;
    let mut out = BufWriter::with_capacity(64 * 1024, &mut file);
    merge_rows(scratch, runs, budget, |scratch, row| {
        scratch.write(&path, &mut out, &(row.len() as u64).to_be_bytes(), budget)?;
        scratch.write(&path, &mut out, row, budget)
    })?;
    out.flush().map_err(io)?;
    drop(out);
    file.rewind().map_err(io)?;
    Ok(Run {
        path,
        file: BufReader::new(file),
        extra,
    })
}

fn merge_rows(
    scratch: &mut Scratch,
    runs: Vec<Run>,
    budget: &Budget<'_>,
    mut emit: impl FnMut(&mut Scratch, &[u8]) -> Result<()>,
) -> Result<()> {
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
        let head = heads.get_mut(i).ok_or_else(limit)?;
        let row = head
            .row
            .take()
            .ok_or_else(|| invalid("inconsistent_snapshot", "missing merge head"))?;
        emit(scratch, &row)?;
        occupied = occupied
            .checked_sub(row.capacity() as u64)
            .ok_or_else(limit)?;
        drop(row);
        let row = next(&mut head.run, budget, occupied)?;
        occupied = occupied
            .checked_add(row.as_ref().map_or(0, |r| r.capacity() as u64))
            .ok_or_else(limit)?;
        head.row = row;
    }
    for head in heads {
        drop(head.run.file);
        scratch.remove(&head.run.path)?;
    }
    Ok(())
}
/// Each producer result is one fully canonical encoded row, including LF.
/// All duplicates survive. Memory and spool failures reject, never change order.
///
/// # Errors
/// Refuses an overlong row, an exhausted spool, a failed run and the producer's or
/// emitter's error.
pub fn external_sort(
    mut produce: impl FnMut() -> Result<Option<Vec<u8>>>,
    scratch: &mut Scratch,
    budget: &Budget<'_>,
    emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<u64> {
    let mut sorter = Sorter::spilling(scratch, budget)?;
    while let Some(row) = produce()? {
        sorter.push(row)?;
    }
    sorter.finish(emit)
}
/// [`external_sort`] with the rows pushed one at a time. Spilling, it keeps at most
/// `sort_run_bytes` of rows in memory and writes sorted runs into its scratch directory;
/// in memory, it keeps every row and refuses past its fixed allowance. A failure removes
/// the runs it wrote.
pub struct Sorter<'s, 'b, 'c> {
    scratch: Option<&'s mut Scratch>,
    budget: &'b Budget<'c>,
    memory: u64,
    rows: Vec<Vec<u8>>,
    used: u64,
    count: u64,
    runs: Vec<Run>,
    extra: u64,
}
impl std::fmt::Debug for Sorter<'_, '_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sorter")
            .field("spills", &self.scratch.is_some())
            .field("rows", &self.count)
            .field("runs", &self.runs.len())
            .finish_non_exhaustive()
    }
}
impl<'s, 'b, 'c> Sorter<'s, 'b, 'c> {
    /// Sort through `scratch`, which must hold no earlier output.
    ///
    /// # Errors
    /// Refuses a scratch directory with files of an earlier sort.
    pub fn spilling(scratch: &'s mut Scratch, budget: &'b Budget<'c>) -> Result<Self> {
        if !scratch.files.is_empty() || scratch.live != 0 {
            return Err(invalid(
                "inconsistent_snapshot",
                "scratch contains incomplete prior output",
            ));
        }
        Ok(Self {
            scratch: Some(scratch),
            budget,
            memory: budget.limits.sort_run_bytes,
            rows: Vec::new(),
            used: 0,
            count: 0,
            runs: Vec::new(),
            extra: 0,
        })
    }
    /// Sort in memory, admitting at most `allowance` bytes of rows; nothing is written.
    #[must_use]
    pub fn in_memory(budget: &'b Budget<'c>, allowance: u64) -> Self {
        Self {
            scratch: None,
            budget,
            memory: allowance,
            rows: Vec::new(),
            used: 0,
            count: 0,
            runs: Vec::new(),
            extra: 0,
        }
    }
    /// Admit keys up to `bytes` longer than a row: a caller that prefixes each row with a
    /// key of its own budgets that key apart from the row's `encoded_row_bytes`.
    #[must_use]
    pub const fn with_key_prefix(mut self, bytes: u64) -> Self {
        self.extra = bytes;
        self
    }
    /// The bytes of rows kept in memory at once.
    #[must_use]
    pub const fn allowance(&self) -> u64 {
        self.memory
    }
    /// Whether rows that exceed the allowance are written to scratch runs.
    #[must_use]
    pub const fn spills(&self) -> bool {
        self.scratch.is_some()
    }
    /// Admit one row, charging it before it is kept.
    ///
    /// # Errors
    /// Refuses an overlong row, an exhausted allowance without scratch, or a failed run.
    pub fn push(&mut self, row: Vec<u8>) -> Result<()> {
        let result = self.push_inner(row);
        if result.is_err() {
            self.abandon();
        }
        result
    }
    fn push_inner(&mut self, row: Vec<u8>) -> Result<()> {
        let budget = self.budget;
        budget.check()?;
        self.count = self.count.checked_add(1).ok_or_else(limit)?;
        if self.count > budget.limits.rows {
            return Err(limit());
        }
        let cost = (row.capacity() as u64)
            .checked_add(size_of::<Vec<u8>>() as u64)
            .ok_or_else(limit)?;
        if row.len() as u64 > budget.limits.encoded_row_bytes.saturating_add(self.extra) {
            return Err(sort_limit(SORT_ROW));
        }
        if cost > self.memory {
            return Err(sort_limit(SORT_RUN));
        }
        if self.used.checked_add(cost).is_none_or(|n| n > self.memory) {
            let Some(scratch) = self.scratch.as_deref_mut() else {
                return Err(sort_limit(SORT_RUN));
            };
            let mut run = write_run(scratch, &mut self.rows, budget)?;
            run.extra = self.extra;
            self.runs.push(run);
            self.used = 0;
        }
        self.used = self.used.checked_add(cost).ok_or_else(limit)?;
        self.rows.try_reserve_exact(1).map_err(|_reserve| limit())?;
        self.rows.push(row);
        if let Some(scratch) = self.scratch.as_deref_mut() {
            // Bound open handles and run metadata too; reduce before another group.
            if self.runs.len() as u64 >= budget.limits.sort_fan_in && self.runs.len() > 1 {
                let group = std::mem::take(&mut self.runs);
                self.runs.push(merge(scratch, group, budget)?);
            }
            if self.runs.len() == 1 && budget.limits.sort_fan_in < 2 {
                return Err(limit());
            }
        }
        Ok(())
    }
    fn abandon(&mut self) {
        self.rows = Vec::new();
        self.runs.clear();
        if let Some(scratch) = self.scratch.as_deref_mut() {
            let _ = scratch.cleanup();
        }
    }
    /// Shorten the prefix of each row in place, then sort under the new keys.
    /// Replay spilled rows one at a time through the same run allowance and
    /// scratch ledger. Each old run stays charged until its file is removed.
    #[cfg(any(feature = "sql-pg", feature = "sql-sqlite"))]
    pub(crate) fn rekey(&mut self, edit: impl Fn(&mut Vec<u8>) -> Result<()>) -> Result<()> {
        let result = (|| {
            for row in &mut self.rows {
                self.budget.check()?;
                edit(row)?;
            }
            self.count = self.rows.len() as u64;
            for mut run in std::mem::take(&mut self.runs) {
                while let Some(mut row) = next(&mut run, self.budget, 0)? {
                    edit(&mut row)?;
                    self.push_inner(row)?;
                }
                drop(run.file);
                self.scratch
                    .as_deref_mut()
                    .ok_or_else(limit)?
                    .remove(&run.path)?;
            }
            Ok(())
        })();
        if result.is_err() {
            self.abandon();
        }
        result
    }
    /// Emit every admitted row in byte order, duplicates included, and return their count.
    ///
    /// # Errors
    /// Refuses a failed merge or read, or the emitter's error.
    pub fn finish(mut self, emit: impl FnMut(&[u8]) -> Result<()>) -> Result<u64> {
        let result = self.finish_inner(emit);
        if result.is_err() {
            self.abandon();
        }
        result
    }
    fn finish_inner(&mut self, mut emit: impl FnMut(&[u8]) -> Result<()>) -> Result<u64> {
        let budget = self.budget;
        // Rows that never filled a run are sorted where they are: writing them to one run and reading it
        // back would give the same order.
        let Some(scratch) = self
            .scratch
            .as_deref_mut()
            .filter(|_| !self.runs.is_empty())
        else {
            self.rows.sort_unstable();
            for row in std::mem::take(&mut self.rows) {
                budget.check()?;
                emit(&row)?;
            }
            return Ok(self.count);
        };
        if !self.rows.is_empty() {
            self.runs.push(write_run(scratch, &mut self.rows, budget)?);
        }
        for run in &mut self.runs {
            run.extra = self.extra;
        }
        self.rows = Vec::new();
        // Stream the final merge directly into the consumer. Its output is
        // already staged by the host and needs no additional scratch copy.
        if self.runs.len() as u64 > budget.limits.sort_fan_in {
            return Err(limit());
        }
        merge_rows(scratch, std::mem::take(&mut self.runs), budget, |_, row| {
            emit(row)
        })?;
        Ok(self.count)
    }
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

#[cfg(test)]
mod sorter_tests {
    use super::*;
    /// Pushed rows come back in byte order, duplicates kept, from memory and from runs alike;
    /// a sorter without scratch refuses past its allowance.
    #[test]
    fn pushed_rows_come_back_in_order() -> Result<()> {
        let limits = crate::Limits {
            sort_run_bytes: 256,
            ..crate::Limits::default()
        };
        let b = Budget::new(limits, &regen_core::NeverCancel)?;
        let rows: Vec<Vec<u8>> = (0..64u8)
            .rev()
            .chain(0..8)
            .map(|n| vec![n, b'\n'])
            .collect();
        let mut expected = rows.clone();
        expected.sort();
        let mut scratch =
            Scratch::create_private(&std::env::temp_dir(), "regen-sort-unit", 1 << 20)?;
        let directory = scratch.directory().to_path_buf();
        for spill in [true, false] {
            let mut sorter = if spill {
                Sorter::spilling(&mut scratch, &b)?
            } else {
                Sorter::in_memory(&b, 1 << 20)
            };
            assert_eq!(sorter.spills(), spill);
            assert!(sorter.allowance() > 0);
            for row in &rows {
                sorter.push(row.clone())?;
            }
            let mut out = vec![];
            sorter.finish(|row| {
                out.push(row.to_vec());
                Ok(())
            })?;
            assert_eq!(out, expected);
        }
        scratch.close()?;
        assert!(!directory.exists());
        let mut small = Sorter::in_memory(&b, 64);
        let refused = rows
            .iter()
            .try_for_each(|row| small.push(row.clone()))
            .err()
            .ok_or_else(limit)?;
        assert_eq!(refused.message, SORT_RUN);
        Ok(())
    }
    /// Each sort directory is new, owner-only and removed by `close`, which reports a run it
    /// could not remove; files in it are owner-only too.
    #[test]
    fn private_directories_are_unique_owner_only_and_closed() -> Result<()> {
        let parent = std::env::temp_dir();
        let mut first = Scratch::create_private(&parent, "regen-sort-unit", 1 << 20)?;
        let second = Scratch::create_private(&parent, "regen-sort-unit", 1 << 20)?;
        assert_ne!(first.directory(), second.directory());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |p: &Path| std::fs::metadata(p).map(|m| m.permissions().mode() & 0o777);
            assert_eq!(mode(first.directory()).map_err(io)?, 0o700);
            let (path, file) = first.new_file()?;
            drop(file);
            assert_eq!(mode(&path).map_err(io)?, 0o600);
        }
        let (directory, kept) = (
            first.directory().to_path_buf(),
            second.directory().to_path_buf(),
        );
        first.close()?;
        assert!(!directory.exists());
        // A run replaced by a directory cannot be removed: close says so.
        let mut third = Scratch::create_private(&parent, "regen-sort-unit", 1 << 20)?;
        let (path, file) = third.new_file()?;
        drop(file);
        std::fs::remove_file(&path).map_err(io)?;
        std::fs::create_dir(&path).map_err(io)?;
        let blocked = third.directory().to_path_buf();
        assert!(third.close().is_err());
        std::fs::remove_dir(&path).map_err(io)?;
        std::fs::remove_dir(&blocked).map_err(io)?;
        second.close()?;
        assert!(!kept.exists());
        Ok(())
    }
    /// A key prefix budgeted apart from the row: a row of exactly the row limit with its
    /// prefix is admitted, one byte more is refused as a row.
    #[test]
    fn key_prefix_is_budgeted_apart_from_the_row() -> Result<()> {
        let limits = crate::Limits {
            encoded_row_bytes: 16,
            ..crate::Limits::default()
        };
        let b = Budget::new(limits, &regen_core::NeverCancel)?;
        let mut sorter = Sorter::in_memory(&b, 1 << 20).with_key_prefix(4);
        sorter.push(vec![b'k'; 20])?;
        assert_eq!(
            sorter.push(vec![b'k'; 21]).err().ok_or_else(limit)?.message,
            SORT_ROW
        );
        // Spilled and merged, such rows are read back from their runs.
        let small = crate::Limits {
            encoded_row_bytes: 16,
            sort_run_bytes: 256,
            sort_fan_in: 2,
            ..crate::Limits::default()
        };
        let b = Budget::new(small, &regen_core::NeverCancel)?;
        let mut scratch =
            Scratch::create_private(&std::env::temp_dir(), "regen-sort-unit", 1 << 20)?;
        let mut sorter = Sorter::spilling(&mut scratch, &b)?.with_key_prefix(4);
        for n in (0..32u8).rev() {
            let mut row = vec![b'k'; 19];
            row.push(n);
            sorter.push(row)?;
        }
        assert!(sorter.spills());
        let mut count = 0;
        sorter.finish(|row| {
            assert_eq!(row.len(), 20);
            count += 1;
            Ok(())
        })?;
        assert_eq!(count, 32);
        scratch.close()?;
        Ok(())
    }
}
