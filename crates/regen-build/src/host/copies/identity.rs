// SPDX-License-Identifier: Apache-2.0
use super::{io_error, stream};
use regen_core::{Cancellation, CopyBinding, Result};
use serde::{Deserialize, Serialize};
use std::{fs::File, path::Path};

/// Shared by copy installation and the input index. Only Linux Btrfs has been
/// exercised with same-length edits and nanosecond status-change timestamps.
/// Probe the actual open file: a nested mount need not match its parent.
#[must_use]
pub fn trusts_file_identity(file: &File) -> bool {
    #[cfg(target_os = "linux")]
    {
        const TESTED: &[i128] = &[0x9123_683e]; // BTRFS_SUPER_MAGIC
        rustix::fs::fstatfs(file).is_ok_and(|s| TESTED.contains(&i128::from(s.f_type)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = file;
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {
    #[serde(with = "super::super::entry_length")]
    device: u64,
    #[serde(with = "super::super::entry_length")]
    inode: u64,
    #[serde(with = "super::super::entry_length")]
    length: u64,
    #[serde(default)]
    modified_seconds: i64,
    #[serde(default)]
    modified_nanos: i64,
    seconds: i64,
    nanos: i64,
}
impl Identity {
    pub(in crate::host) fn read(file: &File) -> Result<Option<Self>> {
        Ok(Self::of(file, &file.metadata().map_err(io_error)?))
    }
    pub(in crate::host) fn at(path: &Path) -> Result<Option<Self>> {
        Self::read(&File::open(path).map_err(io_error)?)
    }
    /// The identity of `file` as `metadata` (taken from that open file) shows it.
    pub(crate) fn of(file: &File, metadata: &std::fs::Metadata) -> Option<Self> {
        if trusts_file_identity(file) {
            Self::observe(metadata)
        } else {
            None
        }
    }

    /// Check that reopening a private spool name reaches the file we closed.
    /// This does not authorize skipping content verification on an untested filesystem.
    pub(crate) fn observe(metadata: &std::fs::Metadata) -> Option<Self> {
        #[cfg(unix)]
        if metadata.is_file() {
            use std::os::unix::fs::MetadataExt;
            return Some(Self {
                device: metadata.dev(),
                inode: metadata.ino(),
                length: metadata.len(),
                modified_seconds: metadata.mtime(),
                modified_nanos: metadata.mtime_nsec(),
                seconds: metadata.ctime(),
                nanos: metadata.ctime_nsec(),
            });
        }
        let _ = metadata;
        None
    }

    /// Under exclusive custody rename can change ctime, but not the file or its contents.
    pub(in crate::host) fn same_renamed_file(self, after: Self) -> bool {
        Self {
            seconds: after.seconds,
            nanos: after.nanos,
            ..self
        } == after
    }
}

/// A receipt confirmed against the installed file.
pub(super) struct Confirmed {
    pub(super) copy: InstalledCopy,
    /// The stored identity matched: the same inode, unchanged since this
    /// program installed and synced it.
    pub(super) unchanged: bool,
}

/// Private previous-installation inventory. Never substitute this for an input binding.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstalledCopy {
    pub(in crate::host) binding: CopyBinding,
    pub(in crate::host) identity: Option<Identity>,
    #[serde(skip)]
    pub(in crate::host) witnessed: bool,
    #[serde(default)]
    pub(crate) generated: bool,
}
impl InstalledCopy {
    /// Binding established when the host verified these installed bytes.
    #[must_use]
    pub fn binding(&self) -> &CopyBinding {
        &self.binding
    }

    pub(crate) fn identity(&self) -> Option<Identity> {
        self.identity.filter(|_| self.generated && self.witnessed)
    }

    /// Confirm the receipt against the file at `path`. With `trust`, an exact
    /// identity match stands for the bytes; otherwise the file is read and hashed.
    pub(super) fn check(
        &self,
        path: &Path,
        buffer: &mut [u8],
        cancel: &dyn Cancellation,
        trust: bool,
    ) -> Result<Option<Confirmed>> {
        let mut file = File::open(path).map_err(io_error)?;
        let before = file.metadata().map_err(io_error)?;
        if !before.is_file() || before.len() != self.binding.length {
            return Ok(None);
        }
        let identity = Identity::of(&file, &before);
        let unchanged = self.witnessed && identity.is_some() && self.identity == identity;
        if trust && unchanged {
            return Ok(Some(Confirmed {
                copy: self.clone(),
                unchanged,
            }));
        }
        let digest = stream(
            &mut file,
            &mut std::io::sink(),
            buffer,
            before.len(),
            &self.binding.resource,
            cancel,
        )?;
        super::super::check_source(
            &self.binding.destination,
            &before,
            &file.metadata().map_err(io_error)?,
            "while verifying installed copy",
        )?;
        Ok((digest == self.binding.sha256).then(|| Confirmed {
            copy: Self {
                binding: self.binding.clone(),
                identity,
                witnessed: true,
                generated: false,
            },
            unchanged,
        }))
    }
}

/// File counts describe the installed tree's final verification, not planning probes.
#[derive(Default, Debug)]
pub struct CopyReport {
    pub read: u64,
    pub recognized: u64,
    /// Old copies left in the existing output or renamed into a new generation.
    pub kept: u64,
    pub renamed: u64,
    /// Files staged from a source or cache by each transfer method.
    pub cloned: u64,
    pub streamed: u64,
    pub installed: Vec<InstalledCopy>,
    /// Generated destinations, in the same witness inventory after the copies.
    pub generated: Vec<InstalledCopy>,
}
