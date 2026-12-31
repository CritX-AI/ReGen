// SPDX-License-Identifier: Apache-2.0
// Test-process counters. Data: logical file bytes, excluding metadata and
// filesystem-internal I/O. Syncs: calls that returned success, by kind.
use std::cell::Cell;
thread_local! {
    static READ: Cell<u64> = const { Cell::new(0) };
    #[cfg(unix)]
    pub(super) static SPACE_OPENS: Cell<u64> = const { Cell::new(0) };
    pub(super) static WRITEBACK: Cell<u64> = const { Cell::new(0) };
    pub(super) static HASH_TIME: Cell<std::time::Duration> = const { Cell::new(std::time::Duration::ZERO) };
    pub(super) static READ_TIME: Cell<std::time::Duration> = const { Cell::new(std::time::Duration::ZERO) };
    pub(super) static STREAM_TIME: Cell<std::time::Duration> = const { Cell::new(std::time::Duration::ZERO) };
    pub(super) static ADVISE_TIME: Cell<std::time::Duration> = const { Cell::new(std::time::Duration::ZERO) };
    pub(super) static WRITE_TIME: Cell<std::time::Duration> = const { Cell::new(std::time::Duration::ZERO) };
    static HASH: Cell<u64> = const { Cell::new(0) };
    static WRITE: Cell<u64> = const { Cell::new(0) };
    static SYNC: Cell<u64> = const { Cell::new(0) };
    static FILE_SYNCS: Cell<u64> = const { Cell::new(0) };
    static DIRECTORY_SYNCS: Cell<u64> = const { Cell::new(0) };
    static FILESYSTEM_SYNCS: Cell<u64> = const { Cell::new(0) };
    static JOURNAL: Cell<u64> = const { Cell::new(0) };
    pub(super) static WRITE_FAULT: Cell<Option<std::io::ErrorKind>> = const { Cell::new(None) };
    pub(super) static SYNC_ERROR: Cell<bool> = const { Cell::new(false) };
    pub(super) static AFTER_ADOPT: Cell<Option<fn(&std::path::Path)>> = const { Cell::new(None) };
    pub(in crate::host) static SYNC_PATHS: std::cell::RefCell<Option<Vec<std::path::PathBuf>>> = const { std::cell::RefCell::new(None) };
    /// Runs inside installation readback, after the read and its metadata check.
    pub(in crate::host) static AFTER_READBACK: Cell<Option<fn(&std::path::Path)>> = const { Cell::new(None) };
}
pub(in crate::host) fn read(n: u64) {
    READ.set(READ.get() + n);
}
pub(in crate::host) fn hashed(n: u64) {
    HASH.set(HASH.get() + n);
}
pub(in crate::host) fn written(n: u64) {
    WRITE.set(WRITE.get() + n);
}
/// A content file sync: one call, its file's length.
pub(in crate::host) fn synced(n: u64) {
    SYNC.set(SYNC.get() + n);
    FILE_SYNCS.set(FILE_SYNCS.get() + 1);
}
/// A sync of private metadata (journal, ownership marker): one call, no content bytes.
pub(in crate::host) fn metadata_synced() {
    FILE_SYNCS.set(FILE_SYNCS.get() + 1);
}
pub(in crate::host) fn directory_synced() {
    DIRECTORY_SYNCS.set(DIRECTORY_SYNCS.get() + 1);
}
#[cfg(target_os = "linux")]
pub(in crate::host) fn filesystem_synced() {
    FILESYSTEM_SYNCS.set(FILESYSTEM_SYNCS.get() + 1);
}
pub(in crate::host) fn journal_written(n: u64) {
    JOURNAL.set(JOURNAL.get() + n);
}
/// Read, written, hashed and synced content bytes; file, directory and
/// filesystem sync calls; journal bytes written.
pub(super) fn counts() -> [u64; 8] {
    [
        READ.get(),
        WRITE.get(),
        HASH.get(),
        SYNC.get(),
        FILE_SYNCS.get(),
        DIRECTORY_SYNCS.get(),
        FILESYSTEM_SYNCS.get(),
        JOURNAL.get(),
    ]
}
