// SPDX-License-Identifier: Apache-2.0
//! Unchanged inputs recognized without reading them. A private index keeps,
//! per source file, its length, modification and status-change times in
//! nanoseconds, inode and device beside its digest. A file is taken as
//! unchanged only where `trusts_file_identity` holds for the opened file, its
//! signature is equal and both of its times are older than the index's own
//! write; every other file is read and hashed. A missing or unreadable index
//! means every file is read: never a refusal.
use super::{CaptureLength, HostRoot, copies, io_error, sync_parent, trusts_file_identity};
use regen_core::{Cancellation, Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

/// What a trusted filesystem says about one opened input file. Taken only on
/// a filesystem where `trusts_file_identity` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputSignature {
    #[serde(with = "super::entry_length")]
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
    #[serde(with = "super::entry_length")]
    inode: u64,
    #[serde(with = "super::entry_length")]
    device: u64,
}
impl InputSignature {
    /// The signature of `file` as `metadata` (taken from it) shows it, where
    /// the file's filesystem is trusted.
    #[must_use]
    pub fn of(file: &File, metadata: &fs::Metadata) -> Option<Self> {
        #[cfg(unix)]
        if metadata.is_file() && trusts_file_identity(file) {
            use std::os::unix::fs::MetadataExt;
            return Some(Self {
                length: metadata.len(),
                modified: (metadata.mtime(), metadata.mtime_nsec()),
                changed: (metadata.ctime(), metadata.ctime_nsec()),
                inode: metadata.ino(),
                device: metadata.dev(),
            });
        }
        let _ = (file, metadata);
        None
    }
    /// Whether `after` is the same trusted file after a rename that updated
    /// `ctime` without changing device, inode, length or modification time.
    #[must_use]
    pub fn same_renamed_file(self, after: Self) -> bool {
        Self {
            changed: after.changed,
            ..self
        } == after
    }
    /// Both times strictly before `written`.
    fn older_than(&self, written: (i64, i64)) -> bool {
        self.modified < written && self.changed < written
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    signature: InputSignature,
    sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    format: String,
    entries: BTreeMap<String, Entry>,
}
const FORMAT: &str = "regen.input-index/1";

/// The private input index of one output, keyed by root-relative source path.
#[derive(Debug, Default)]
pub struct InputIndex {
    entries: BTreeMap<String, Entry>,
    /// Modification time of the index file when it was loaded.
    written: Option<(i64, i64)>,
}

impl InputIndex {
    /// An index that takes no file by signature.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }
    /// Entries loaded from the index.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Record the digest of a source whose signature was taken while its
    /// bytes were read. A source without a signature is forgotten.
    pub fn record(&mut self, source: &str, signature: Option<InputSignature>, sha256: &str) {
        match signature {
            Some(signature) => {
                self.entries.insert(
                    source.to_owned(),
                    Entry {
                        signature,
                        sha256: sha256.to_owned(),
                    },
                );
            }
            None => {
                self.entries.remove(source);
            }
        }
    }
    /// Keep only the named sources.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.entries.retain(|source, _| keep(source));
    }
}

impl HostRoot {
    /// Load the index at root-relative `relative`. A missing, unreadable,
    /// oversized or malformed index is empty: every input is then read.
    #[must_use]
    pub fn load_input_index(&self, relative: &str, maximum: u64) -> InputIndex {
        self.load_index_at(relative, maximum, std::time::SystemTime::now())
    }

    fn load_index_at(
        &self,
        relative: &str,
        maximum: u64,
        now: std::time::SystemTime,
    ) -> InputIndex {
        self.with_captured_file(
            relative,
            CaptureLength::AtMost(maximum),
            File::options().read(true),
            |file, length| {
                let metadata = file.metadata().map_err(io_error)?;
                if !metadata.modified().is_ok_and(|t| t <= now) || !trusts_file_identity(file) {
                    return Ok(InputIndex::empty());
                }
                let mut bytes = vec![
                    0;
                    usize::try_from(length).map_err(|error| Error::limit(
                        format!("index length: {error}")
                    ))?
                ];
                file.read_exact(&mut bytes).map_err(io_error)?;
                if !local_stamp_matches(file, &metadata, &bytes) {
                    return Ok(InputIndex::empty());
                }
                let stored: Stored = serde_json::from_slice(&bytes)
                    .map_err(|e| Error::invalid("input_index", e.to_string()))?;
                #[cfg(unix)]
                let written = {
                    use std::os::unix::fs::MetadataExt;
                    (metadata.mtime(), metadata.mtime_nsec())
                };
                #[cfg(not(unix))]
                let written = (0, 0);
                Ok(if stored.format == FORMAT {
                    InputIndex {
                        entries: stored.entries,
                        written: Some(written),
                    }
                } else {
                    InputIndex::empty()
                })
            },
        )
        .unwrap_or_default()
    }

    /// The length and digest the index holds for `source`, when the opened
    /// file's filesystem is trusted, its signature equals the stored one and
    /// both of its times are older than the index's write. `None`: read it.
    ///
    /// # Errors
    /// Refuses an ambiguous path or a link in it.
    pub fn indexed_input(&self, index: &InputIndex, source: &str) -> Result<Option<(u64, String)>> {
        let (Some(entry), Some(written)) = (index.entries.get(source), index.written) else {
            return Ok(None);
        };
        let path = self.resolve(source, false)?;
        // Never open a FIFO or device here: only a regular file has a signature.
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() => (),
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_error(e)),
        }
        let file = File::open(&path).map_err(io_error)?;
        let metadata = file.metadata().map_err(io_error)?;
        Ok(InputSignature::of(&file, &metadata)
            .filter(|s| *s == entry.signature && s.older_than(written))
            .map(|s| (s.length, entry.sha256.clone())))
    }

    /// Read and hash one input file: its length, SHA-256 and, where its
    /// filesystem is trusted, the signature taken while it was read.
    ///
    /// # Errors
    /// Refuses a changed source, cancellation and I/O errors.
    pub fn hash_input(
        &self,
        relative: &str,
        cancel: &dyn Cancellation,
    ) -> Result<(u64, String, Option<InputSignature>)> {
        let mut buffer = vec![0; crate::payload::CHUNK];
        self.with_captured_file(
            relative,
            CaptureLength::AtMost(u64::MAX),
            File::options().read(true),
            |file, length| {
                let signature = InputSignature::of(file, &file.metadata().map_err(io_error)?);
                let digest = copies::stream(
                    file,
                    &mut std::io::sink(),
                    &mut buffer,
                    length,
                    relative,
                    cancel,
                )?;
                Ok((length, digest, signature))
            },
        )
    }

    /// Write the index to root-relative `relative` (its directory is created
    /// private), replacing the previous one in one rename.
    ///
    /// # Errors
    /// Returns path and I/O errors; the previous index then stays as it was.
    pub fn save_input_index(&self, relative: &str, index: &InputIndex) -> Result<()> {
        let stored = Stored {
            format: FORMAT.into(),
            entries: index.entries.clone(),
        };
        let bytes = serde_json::to_vec(&stored)
            .map_err(|e| Error::invalid("input_index", e.to_string()))?;
        self.replace_private(relative, &bytes, true)
    }

    /// Replace root-relative `relative` with `bytes` in one rename, creating
    /// its directories private to the owner.
    ///
    /// # Errors
    /// Returns path and I/O errors; the previous file then stays as it was.
    pub fn write_private(&self, relative: &str, bytes: &[u8]) -> Result<()> {
        self.replace_private(relative, bytes, false)
    }

    fn replace_private(&self, relative: &str, bytes: &[u8], index: bool) -> Result<()> {
        let path = self.resolve(relative, true)?;
        let parent = path
            .parent()
            .ok_or_else(|| Error::invalid("private_state", "missing parent"))?;
        private_dirs(parent)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| Error::invalid("private_state", "invalid file name"))?;
        let temporary = parent.join(format!(".{name}.{}.next", std::process::id()));
        let mut file = File::create_new(&temporary).map_err(io_error)?;
        let written = (|| -> std::io::Result<()> {
            file.write_all(bytes)?;
            if index {
                stamp_index(&file, bytes);
            }
            file.sync_all()
        })();
        drop(file);
        if let Err(error) = written.and_then(|()| fs::rename(&temporary, &path)) {
            let _ = fs::remove_file(&temporary);
            return Err(io_error(error));
        }
        sync_parent(&path)
    }

    /// Remove root-relative `relative` if it is a regular file.
    ///
    /// # Errors
    /// Returns path and I/O errors.
    pub fn remove_private(&self, relative: &str) -> Result<()> {
        let path = self.resolve(relative, true)?;
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() => fs::remove_file(&path).map_err(io_error),
            Ok(_) => Err(Error::invalid(
                "private_state",
                format!("{relative} is not a regular file"),
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_error(e)),
        }
    }
}

// The attribute ties the exact JSON to its writer's boot and local inode.
// Copying the JSON (even with its attributes) or editing it invalidates it.
#[cfg(target_os = "linux")]
const INDEX_STAMP: &str = "user.regen.input-index";

#[cfg(target_os = "linux")]
fn local_stamp(m: &fs::Metadata, bytes: &[u8]) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(regen_core::sha256(
        format!(
            "regen.input-index/2\n{boot}{}:{}:{}:{}:{}",
            m.dev(),
            m.ino(),
            m.mtime(),
            m.mtime_nsec(),
            regen_core::sha256(bytes)
        )
        .as_bytes(),
    ))
}

fn stamp_index(file: &File, bytes: &[u8]) {
    #[cfg(target_os = "linux")]
    if let Some(stamp) = file.metadata().ok().and_then(|m| local_stamp(&m, bytes)) {
        let _ = rustix::fs::fsetxattr(
            file,
            INDEX_STAMP,
            stamp.as_bytes(),
            rustix::fs::XattrFlags::empty(),
        );
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (file, bytes);
}

fn local_stamp_matches(file: &File, m: &fs::Metadata, bytes: &[u8]) -> bool {
    #[cfg(target_os = "linux")]
    {
        let mut stored = [0; 64];
        rustix::fs::fgetxattr(file, INDEX_STAMP, &mut stored[..]) == Ok(stored.len())
            && local_stamp(m, bytes).is_some_and(|s| s.as_bytes() == stored)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (file, m, bytes);
        false
    }
}

fn private_dirs(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path).map_err(io_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    type Test = std::result::Result<(), Box<dyn std::error::Error>>;

    struct Directory(std::path::PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    /// The temporary directory, then each directory in `REGEN_IDENTITY_TEST_ROOTS`.
    fn roots() -> Vec<std::path::PathBuf> {
        let mut roots = vec![std::env::temp_dir()];
        if let Some(extra) = std::env::var_os("REGEN_IDENTITY_TEST_ROOTS") {
            roots.extend(std::env::split_paths(&extra));
        }
        roots
    }
    fn directory(root: &Path, name: &str) -> Directory {
        let path = root.join(format!(
            "regen-input-index-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir(&path).unwrap();
        Directory(path)
    }
    fn trusted(path: &Path) -> bool {
        trusts_file_identity(&File::open(path).unwrap())
    }

    #[test]
    fn an_unchanged_source_is_taken_by_signature_only_where_identity_is_trusted() -> Test {
        for base in roots() {
            let dir = directory(&base, "taken");
            fs::write(dir.0.join("movie.mp4"), b"frames")?;
            let root = HostRoot::authorize(&dir.0)?;
            let (length, digest, signature) =
                root.hash_input("movie.mp4", &regen_core::NeverCancel)?;
            assert_eq!(
                (length, digest.as_str()),
                (6, regen_core::sha256(b"frames").as_str())
            );
            let mut index = InputIndex::empty();
            index.record("movie.mp4", signature, &digest);
            std::thread::sleep(std::time::Duration::from_millis(20));
            root.save_input_index(".regen/cache/site/out/inputs.json", &index)?;
            let loaded = root.load_input_index(".regen/cache/site/out/inputs.json", 1 << 20);
            let taken = root.indexed_input(&loaded, "movie.mp4")?;
            if trusted(&dir.0.join("movie.mp4")) {
                assert_eq!(taken, Some((6, digest.clone())));
            } else {
                // Outside the tested filesystems every input is read and hashed.
                assert!(signature.is_none());
                assert_eq!(taken, None);
            }
        }
        Ok(())
    }

    #[test]
    fn a_same_length_edit_with_a_restored_modification_time_is_read() -> Test {
        for base in roots() {
            let dir = directory(&base, "edit");
            let path = dir.0.join("data.bin");
            fs::write(&path, b"aaaa")?;
            let modified = fs::metadata(&path)?.modified()?;
            let root = HostRoot::authorize(&dir.0)?;
            let (_, digest, signature) = root.hash_input("data.bin", &regen_core::NeverCancel)?;
            let mut index = InputIndex::empty();
            index.record("data.bin", signature, &digest);
            std::thread::sleep(std::time::Duration::from_millis(20));
            root.save_input_index(".regen/i.json", &index)?;
            std::thread::sleep(std::time::Duration::from_millis(20));
            fs::write(&path, b"bbbb")?;
            File::options()
                .write(true)
                .open(&path)?
                .set_modified(modified)?;
            let loaded = root.load_input_index(".regen/i.json", 1 << 20);
            assert_eq!(root.indexed_input(&loaded, "data.bin")?, None);
        }
        Ok(())
    }

    #[test]
    fn a_source_changed_after_the_index_was_written_is_read() -> Test {
        for base in roots() {
            let dir = directory(&base, "young");
            let path = dir.0.join("data.bin");
            fs::write(&path, b"aaaa")?;
            let root = HostRoot::authorize(&dir.0)?;
            let (_, digest, signature) = root.hash_input("data.bin", &regen_core::NeverCancel)?;
            let mut index = InputIndex::empty();
            index.record("data.bin", signature, &digest);
            root.save_input_index(".regen/i.json", &index)?;
            // A file not older than the index's own write is never taken.
            let mut loaded = root.load_input_index(".regen/i.json", 1 << 20);
            if let Some(entry) = loaded.entries.get("data.bin") {
                loaded.written = Some(entry.signature.changed);
            }
            assert_eq!(root.indexed_input(&loaded, "data.bin")?, None);
        }
        Ok(())
    }

    #[test]
    fn custody_a_copied_index_is_not_a_local_witness() -> Test {
        for base in roots() {
            let dir = directory(&base, "foreign");
            let source = dir.0.join("source");
            fs::write(&source, b"a")?;
            let root = HostRoot::authorize(&dir.0)?;
            let (_, digest, signature) = root.hash_input("source", &regen_core::NeverCancel)?;
            let mut index = InputIndex::empty();
            index.record("source", signature, &digest);
            std::thread::sleep(std::time::Duration::from_millis(20));
            root.save_input_index(".regen/index", &index)?;
            let local = root.load_input_index(".regen/index", 1 << 20);
            assert_eq!(
                root.indexed_input(&local, "source")?.is_some(),
                trusted(&source)
            );
            let original = dir.0.join(".regen/index");
            let copy = dir.0.join(".regen/copy");
            fs::copy(&original, &copy)?;
            #[cfg(target_os = "linux")]
            if trusted(&source) {
                let original = File::open(original)?;
                let copy = File::options().write(true).open(copy)?;
                copy.set_modified(original.metadata()?.modified()?)?;
                let mut stamp = [0; 64];
                assert_eq!(
                    rustix::fs::fgetxattr(&original, INDEX_STAMP, &mut stamp[..])?,
                    64
                );
                rustix::fs::fsetxattr(&copy, INDEX_STAMP, &stamp, rustix::fs::XattrFlags::empty())?;
            }
            let copied = root.load_input_index(".regen/copy", 1 << 20);
            assert!(root.indexed_input(&copied, "source")?.is_none());
            let rolled_back = root.load_index_at(".regen/index", 1 << 20, std::time::UNIX_EPOCH);
            assert!(root.indexed_input(&rolled_back, "source")?.is_none());
            fs::write(dir.0.join("replacement"), b"b")?;
            fs::rename(dir.0.join("replacement"), source)?;
            assert!(root.indexed_input(&local, "source")?.is_none());
        }
        Ok(())
    }

    #[test]
    fn a_deleted_or_damaged_index_reads_everything_and_never_refuses() -> Test {
        let dir = directory(&std::env::temp_dir(), "damaged");
        fs::write(dir.0.join("a.txt"), b"a")?;
        let root = HostRoot::authorize(&dir.0)?;
        let missing = root.load_input_index(".regen/inputs.json", 1 << 20);
        assert!(missing.is_empty());
        assert_eq!(root.indexed_input(&missing, "a.txt")?, None);
        fs::create_dir(dir.0.join(".regen"))?;
        fs::write(dir.0.join(".regen/inputs.json"), b"{not json")?;
        let damaged = root.load_input_index(".regen/inputs.json", 1 << 20);
        assert!(damaged.is_empty());
        Ok(())
    }
}
