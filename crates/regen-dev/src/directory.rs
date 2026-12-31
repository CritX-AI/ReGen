// SPDX-License-Identifier: Apache-2.0
//! Optional native export for a separately configured external static server.
//! The server must deny everything except g/* declared resources and __regen
//! status/client, disable indexes, writes, normalization, symlinks and caching.
use crate::{Generation, Status, encode, watch::Publisher};
use regen_build::host::HostRoot;
use regen_core::{Error, NeverCancel, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

struct Exported {
    files: BTreeMap<String, (u64, String)>,
    bytes: u64,
}
impl Exported {
    fn matches(&self, generation: &Generation) -> bool {
        // The descriptor binds the complete inventory, routes and MIME metadata;
        // the sealed resource bytes were verified before this comparison.
        self.files.len() == generation.resources.len() + generation.files.len() + 1
            && self
                .files
                .get("descriptor.json")
                .is_some_and(|(length, digest)| {
                    *length == generation.descriptor.len() as u64
                        && digest == &generation.descriptor_sha256
                })
            && entries(generation).all(|(path, length, digest, _)| {
                self.files
                    .get(path)
                    .is_some_and(|(n, d)| *n == length && d == digest)
            })
    }
}
enum Source<'a> {
    Bytes(&'a [u8]),
    File(&'a crate::ServedFile),
}
fn entries(g: &Generation) -> impl Iterator<Item = (&str, u64, &str, Source<'_>)> {
    g.resources
        .iter()
        .map(|r| {
            (
                r.path.as_str(),
                r.bytes,
                r.sha256.as_str(),
                match &r.body {
                    crate::inventory::Content::Memory(bytes) => Source::Bytes(bytes),
                    crate::inventory::Content::Disk(file) => Source::File(file),
                },
            )
        })
        .chain(g.files.iter().map(|r| {
            (
                r.copied.path.as_str(),
                r.copied.bytes,
                r.copied.sha256.as_str(),
                Source::File(&r.file),
            )
        }))
}
pub struct DirectoryPublisher {
    root: PathBuf,
    host: HostRoot,
    generations: BTreeMap<String, Exported>,
    current: Option<String>,
    maximum_bytes: u64,
    retained: u64,
    unresolved: bool,
}
impl std::fmt::Debug for DirectoryPublisher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirectoryPublisher")
            .field("generations", &self.generations.len())
            .field("maximum_bytes", &self.maximum_bytes)
            .field("retained", &self.retained)
            .field("unresolved", &self.unresolved)
            .finish_non_exhaustive()
    }
}
impl DirectoryPublisher {
    /// Creates a NEW output-only directory. Never point an external server at
    /// the source/install root. The caller protects this directory from writes.
    pub fn create(root: &Path, maximum_bytes: u64) -> Result<Self> {
        if maximum_bytes == 0 || maximum_bytes > 512 * 1024 * 1024 {
            return Err(Error::limit("external disk quota"));
        }
        fs::create_dir(root).map_err(io_error)?;
        fs::create_dir(root.join("g")).map_err(io_error)?;
        fs::create_dir(root.join("__regen")).map_err(io_error)?;
        let root = fs::canonicalize(root).map_err(io_error)?;
        let host = HostRoot::authorize(&root)?;
        Ok(Self {
            root,
            host,
            generations: BTreeMap::new(),
            current: None,
            maximum_bytes,
            retained: 0,
            unresolved: false,
        })
    }
    fn regular_write(path: &Path, bytes: &[u8], mutated: &mut bool) -> Result<()> {
        Self::write_source(path, &Source::Bytes(bytes), mutated)
    }
    fn write_source(path: &Path, source: &Source<'_>, mutated: &mut bool) -> Result<()> {
        let previous = *mutated;
        *mutated = true;
        let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(file) => file,
            Err(error) => {
                // Restore only a known refusal of the exclusive create itself.
                // Unknown I/O outcomes conservatively retain possible effects.
                if creation_refused(&error) {
                    *mutated = previous;
                }
                return Err(io_error(error));
            }
        };
        match source {
            Source::Bytes(bytes) => file.write_all(bytes).map_err(io_error)?,
            Source::File(source) => {
                let mut buffer = [0; 16 * 1024];
                let mut offset = 0;
                while offset < source.total {
                    let n = usize::try_from(source.total - offset)
                        .unwrap_or(usize::MAX)
                        .min(buffer.len());
                    let bytes = buffer.split_at_mut(n).0;
                    source.read_exact_at(offset, bytes).map_err(io_error)?;
                    file.write_all(bytes).map_err(io_error)?;
                    offset += n as u64;
                }
            }
        }
        file.sync_all().map_err(io_error)
    }
    fn retire(&mut self, mutated: &mut bool) -> Result<()> {
        let retired: Vec<_> = self
            .generations
            .keys()
            .filter(|id| Some(id.as_str()) != self.current.as_deref())
            .cloned()
            .collect();
        for id in retired {
            let exported = &self.generations[&id];
            let root = self.root.join("g").join(&id);
            for directory in [&self.root, &self.root.join("g"), &root] {
                if !fs::symlink_metadata(directory)
                    .map_err(io_error)?
                    .file_type()
                    .is_dir()
                {
                    return Err(Error::invalid(
                        "view_export_changed",
                        "owned export directory changed",
                    ));
                }
            }
            let mut directories = BTreeSet::from([String::new()]);
            for path in exported.files.keys() {
                for (index, _) in path.match_indices('/') {
                    directories.insert(path[..index].to_owned());
                }
            }
            let mut pending = vec![String::new()];
            let mut seen_files = 0usize;
            let mut seen_directories = 0usize;
            while let Some(relative) = pending.pop() {
                seen_directories += 1;
                for entry in fs::read_dir(root.join(&relative)).map_err(io_error)? {
                    let entry = entry.map_err(io_error)?;
                    let name = entry.file_name().into_string().map_err(|_| {
                        Error::invalid("view_export_changed", "unrecognized export name")
                    })?;
                    let path = if relative.is_empty() {
                        name
                    } else {
                        format!("{relative}/{name}")
                    };
                    let metadata = fs::symlink_metadata(entry.path()).map_err(io_error)?;
                    if metadata.file_type().is_dir() && directories.contains(&path) {
                        pending.push(path);
                    } else if metadata.file_type().is_file() {
                        let (length, digest) = exported.files.get(&path).ok_or_else(|| {
                            Error::invalid("view_export_changed", "unexpected export file")
                        })?;
                        if metadata.len() != *length {
                            return Err(Error::invalid(
                                "view_export_changed",
                                "retired export length changed",
                            ));
                        }
                        // Reuse confined, fixed-buffer exact byte observation;
                        // this is file custody, not package qualification.
                        let observed = self.host.observe_package(
                            &format!("g/{id}/{path}"),
                            *length,
                            &NeverCancel,
                        )?;
                        if observed.sha256() != digest {
                            return Err(Error::invalid(
                                "view_export_changed",
                                "retired export bytes changed",
                            ));
                        }
                        seen_files += 1;
                    } else {
                        return Err(Error::invalid(
                            "view_export_changed",
                            "unexpected export directory or nonregular entry",
                        ));
                    }
                }
            }
            if seen_files != exported.files.len() || seen_directories != directories.len() {
                return Err(Error::invalid(
                    "view_export_changed",
                    "retired export inventory changed",
                ));
            }
            // Only exact tracked files and then empty tracked directories are
            // removed. No recursive deletion of unrecognized contents.
            // Deletion is an effect too: even a later deterministic refusal
            // cannot permit retry after this commit has started retiring bytes.
            *mutated = true;
            for path in exported.files.keys() {
                fs::remove_file(root.join(path)).map_err(io_error)?;
            }
            for path in directories.iter().rev() {
                fs::remove_dir(root.join(path)).map_err(io_error)?;
            }
            self.retained = self
                .retained
                .checked_sub(exported.bytes)
                .ok_or_else(|| Error::invalid("view_export", "retention accounting"))?;
            self.generations.remove(&id);
        }
        Ok(())
    }
    fn commit_inner(
        &mut self,
        status: &Status,
        generation: Option<&Generation>,
        mutated: &mut bool,
    ) -> Result<()> {
        if let Some(g) = generation {
            g.verify()?;
            if self
                .generations
                .get(&g.build_id)
                .is_some_and(|old| !old.matches(g))
            {
                return Err(Error::invalid(
                    "view_generation_reused",
                    "retained build identity changed",
                ));
            }
        }
        let bytes = encode(status)?;
        self.retire(mutated)?;
        let current = generation.map(|g| g.build_id.clone());
        if let Some(g) = generation
            && !self.generations.contains_key(&g.build_id)
        {
            let count =
                entries(g).try_fold(g.descriptor().len() as u64, |n, (_, length, _, _)| {
                    n.checked_add(length)
                        .ok_or_else(|| Error::limit("external bytes"))
                })?;
            let retained = self
                .retained
                .checked_add(count)
                .ok_or_else(|| Error::limit("external bytes"))?;
            if retained > self.maximum_bytes {
                return Err(Error::limit("external live-generation bytes"));
            }
            let mut files: BTreeMap<_, _> = entries(g)
                .map(|(path, length, digest, _)| (path.to_owned(), (length, digest.to_owned())))
                .collect();
            files.insert(
                "descriptor.json".into(),
                (g.descriptor().len() as u64, g.descriptor_sha256.clone()),
            );
            let dir = self
                .root
                .join("__regen")
                .join(format!("pending-{}", g.build_id));
            let previous = *mutated;
            *mutated = true;
            if let Err(error) = fs::create_dir(&dir) {
                if creation_refused(&error) {
                    *mutated = previous;
                }
                return Err(io_error(error));
            }
            // Charge only once creation succeeded. Any subsequent failure
            // holds the publisher, including partially written staging.
            self.retained = retained;
            for (relative, _, _, source) in entries(g) {
                let path = dir.join(relative);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).map_err(io_error)?;
                }
                Self::write_source(&path, &source, mutated)?;
            }
            Self::regular_write(&dir.join("descriptor.json"), g.descriptor(), mutated)?;
            fs::rename(&dir, self.root.join("g").join(&g.build_id)).map_err(io_error)?;
            self.generations.insert(
                g.build_id.clone(),
                Exported {
                    files,
                    bytes: count,
                },
            );
        }
        #[cfg(feature = "refresh")]
        if status.disposable && !self.root.join("__regen/client.js").exists() {
            Self::regular_write(
                &self.root.join("__regen/client.js"),
                include_bytes!("client.js"),
                mutated,
            )?;
        }
        let directory = self.root.join("__regen");
        if !fs::symlink_metadata(&directory)
            .map_err(io_error)?
            .file_type()
            .is_dir()
        {
            return Err(Error::invalid(
                "view_export",
                "publication directory changed",
            ));
        }
        let pending = directory.join("status.pending");
        Self::regular_write(&pending, &bytes, mutated)?;
        // Status is the final visibility commit. Retirement is deferred until
        // a subsequent commit; no fallible filesystem action follows this one.
        fs::rename(pending, directory.join("status.json")).map_err(io_error)?;
        self.current = current;
        Ok(())
    }
}
impl Publisher for DirectoryPublisher {
    fn commit(&mut self, status: &Status, generation: Option<&Generation>) -> Result<()> {
        if self.unresolved {
            return Err(Error::invalid(
                "view_export_uncertain",
                "native export reconciliation required",
            ));
        }
        let mut mutated = false;
        let result = self.commit_inner(status, generation, &mut mutated);
        if result.is_err() && mutated {
            self.unresolved = true;
        }
        result
    }
}
fn creation_refused(error: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    matches!(
        error.kind(),
        ErrorKind::AlreadyExists
            | ErrorKind::PermissionDenied
            | ErrorKind::NotFound
            | ErrorKind::NotADirectory
            | ErrorKind::InvalidInput
            | ErrorKind::ReadOnlyFilesystem
    )
}
fn io_error(_: std::io::Error) -> Error {
    Error::invalid("view_export", "external publication failed")
}
