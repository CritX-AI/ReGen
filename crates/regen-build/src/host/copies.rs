// SPDX-License-Identifier: Apache-2.0
use super::{CaptureLength, HostRoot, InstallHooks, InstallObservation, destination_key, io_error};
use crate::AcceptedGeneration;
use regen_core::site_accounting::{self as accounting, admit_count};
use regen_core::{Cancellation, CopyBinding, Error, OutputSink, Result, contracts::Limits};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
mod identity;
#[cfg(test)]
pub(super) mod meter;
mod output;
mod pipeline;
mod platform;
pub(crate) use identity::Identity;
pub use identity::{CopyReport, InstalledCopy, trusts_file_identity};
pub(super) use platform::{FILESYSTEM_SYNC_FILES, available, stream_available};

/// How a private object was isolated from the installed tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReuseMethod {
    Cloned,
    Streamed,
}

/// Caller-owned private staging area on the output filesystem, under exclusive root custody.
/// A staged file does not belong to the installation until journaled adoption.
pub struct CopyStage<'a> {
    root: &'a HostRoot,
    bindings: Vec<CopyBinding>,
    witnessed_pages: Vec<InstalledCopy>,
    #[cfg(target_os = "linux")]
    derivations: Option<[u8; 32]>,
    failed: bool,
    slots: Vec<Slot>,
    reused: BTreeSet<String>,
    controls: usize,
    pub(super) full: bool,
    output: String,
    workspace: String,
    directory: PathBuf,
    limits: Limits,
    metadata_bytes: u64,
    available: Option<u64>,
    buffer: Vec<u8>,
    /// Opened before any slot is written, so that a filesystem-wide sync
    /// reports every writeback error since (see `platform::filesystem_sync`).
    filesystem: Option<File>,
    // Keep a cooperating second builder from reclaiming a live workspace.
    lock: CopyLock,
}

pub(super) struct Slot {
    pub(super) identity: Option<Identity>,
    pub(super) installed: Option<InstalledCopy>,
    method: Option<ReuseMethod>,
    pub(super) control: bool,
    /// An installed file whose stored identity matched: its data were synced
    /// when this program installed it and have not changed since.
    pub(super) unchanged: bool,
}

impl std::fmt::Debug for CopyStage<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CopyStage")
            .field("output", &self.output)
            .field("files", &self.bindings.len())
            .finish_non_exhaustive()
    }
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[cfg(target_os = "linux")]
const RECEIPT_STAMP: &str = "user.regen.verified-copies";

#[cfg(target_os = "linux")]
fn receipt_digest<'a>(
    receipts: impl Iterator<Item = &'a InstalledCopy>,
    derivations: Option<[u8; 32]>,
) -> Option<[u8; 32]> {
    let mut hash = regen_core::StreamHasher::new();
    hash.update(b"regen.installed-witness/1\n");
    hash.update(&fs::read("/proc/sys/kernel/random/boot_id").ok()?);
    let mut bytes = Vec::new();
    for receipt in receipts {
        bytes.clear();
        serde_json::to_writer(&mut bytes, receipt).ok()?;
        hash.update(&(bytes.len() as u64).to_be_bytes());
        hash.update(&bytes);
    }
    if let Some(derivations) = derivations {
        hash.update(b"regen.copy-derivations/1\n");
        hash.update(&derivations);
    }
    Some(hash.finish_bytes())
}

const OWNER: &[u8] = b"regen.copy-workspace/1\n";
const DIRECTORY_MARKER: &str = ".owner";
const LOCK_FILE: &str = ".copies.lock";

fn copy_lock_relative(output: &str) -> String {
    format!(".regen/locks/copies/{output}/{LOCK_FILE}")
}

pub(super) fn clean_slots(directory: &Path, limits: &Limits) -> Result<()> {
    let marker = directory.join(DIRECTORY_MARKER);
    if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == OWNER.len() as u64)
        || !File::open(&marker).is_ok_and(|mut f| {
            let mut value = [0; OWNER.len()];
            f.read_exact(&mut value).is_ok() && value == OWNER
        })
    {
        return Err(Error::invalid(
            "copy_stage",
            format!(
                "unowned copy workspace {}; move it aside",
                directory.display()
            ),
        ));
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let name = entry.file_name();
        if name == DIRECTORY_MARKER {
            continue;
        }
        // Include unfinished executable streams and one pending journal.
        admit_count(
            "private copy workspace files",
            paths.len() as u64 + 1,
            limits,
            |candidate| {
                accounting::copy_count(candidate)
                    .saturating_add(accounting::control_count(candidate))
                    .saturating_add(candidate.open_streams)
                    .saturating_add(1)
            },
        )?;
        if !entry.file_type().map_err(io_error)?.is_file()
            || !name.to_str().is_some_and(|s| {
                // `.journal`: a pending journal an earlier version may have left.
                let slot = s.strip_suffix(output::PARTIAL_SUFFIX).unwrap_or(s);
                s == ".journal" || slot.parse::<usize>().is_ok_and(|n| n.to_string() == slot)
            })
        {
            return Err(Error::invalid(
                "copy_stage",
                "unexpected contents in private copy workspace",
            ));
        }
        paths.push(name);
    }
    for path in paths {
        fs::remove_file(directory.join(path)).map_err(io_error)?;
    }
    Ok(())
}

impl HostRoot {
    /// Begin a bounded set of copies for this output, not a payload or evidence spool.
    ///
    /// # Errors
    /// Refuses an invalid or inaccessible root-relative output or unresolved stage.
    pub fn stage_copies(&self, output: &str, limits: &Limits) -> Result<CopyStage<'_>> {
        self.stage_copy_workspace(output, None, limits)
    }

    fn stage_copy_workspace(
        &self,
        output: &str,
        source: Option<&str>,
        limits: &Limits,
    ) -> Result<CopyStage<'_>> {
        limits.validate()?;
        let layout = self.layout(output)?;
        let space = if let Some(source) = source {
            require_disjoint(self, &layout, source)?;
            layout.require_clear()?;
            let space = super::StreamSpace::for_output(&layout, stream_available)?;
            space.check(1)?;
            Some(space)
        } else {
            None
        };
        let staging_io = |error| {
            if let Some(space) = space {
                space.io_error(&error, 1)
            } else {
                io_error(error)
            }
        };
        let workspace = format!("{}.copies", layout.stage);
        let directory = self.resolve(&workspace, true)?;
        // Never create a lock to claim a workspace we did not create.
        let create = !directory.try_exists().map_err(staging_io)?;
        let lock = self
            .open_copy_lock(&layout, create, staging_io)?
            .ok_or_else(|| Error::invalid("copy_stage", "unowned copy workspace exists"))?;
        match private_dir(&directory) {
            Ok(()) => {
                let marker = directory.join(DIRECTORY_MARKER);
                let owned = (|| {
                    let mut file = File::create_new(&marker).map_err(staging_io)?;
                    file.write_all(OWNER)
                        .and_then(|()| file.sync_all())
                        .map_err(staging_io)?;
                    drop(file);
                    super::sync_dir(&directory)
                })();
                if owned.is_err() {
                    let _ = fs::remove_file(marker);
                    let _ = fs::remove_dir(&directory);
                }
                owned?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                clean_slots(&directory, limits)?;
            }
            Err(e) => return Err(staging_io(e)),
        }
        let filesystem = (limits.open_streams >= 4)
            .then(|| platform::filesystem_sync_handle(&directory))
            .flatten();
        Ok(CopyStage {
            root: self,
            bindings: Vec::new(),
            #[cfg(target_os = "linux")]
            derivations: None,
            witnessed_pages: Vec::new(),
            slots: Vec::new(),
            reused: BTreeSet::new(),
            controls: 0,
            full: false,
            failed: false,
            workspace,
            directory,
            output: output.into(),
            limits: *limits,
            metadata_bytes: 0,
            available: None,
            buffer: vec![0; crate::payload::CHUNK],
            filesystem,
            lock,
        })
    }

    /// Begin a copy workspace without reclaiming any path that contains the source.
    ///
    /// # Errors
    /// Refuses sources overlapping the installation and the same failures as `stage_copies`.
    pub fn stage_copies_from(
        &self,
        output: &str,
        source: &str,
        limits: &Limits,
    ) -> Result<CopyStage<'_>> {
        self.stage_copy_workspace(output, Some(source), limits)
    }
}

fn require_disjoint(root: &HostRoot, layout: &super::Layout, source: &str) -> Result<()> {
    let candidate = root.comparison_path(source)?;
    for reserved in [
        &layout.output,
        &layout.stage,
        &layout.backup,
        &layout.journal,
        &format!("{}.copies", layout.stage),
        &format!("{}.copies.lock", layout.stage),
        &format!("{}.pages", layout.stage),
        &copy_lock_relative(&layout.output),
    ] {
        let path = root.comparison_path(reserved)?;
        if candidate.starts_with(&path) || path.starts_with(&candidate) {
            return Err(Error::invalid(
                "copy_stage",
                format!("{source} overlaps installation path {reserved}"),
            ));
        }
    }
    Ok(())
}

pub(super) struct CopyLock(File);
impl Drop for CopyLock {
    fn drop(&mut self) {
        // A fork in another thread may still hold a duplicate until exec.
        // Release ownership explicitly instead of waiting for its descriptor close.
        let _ = self.0.unlock();
    }
}

fn claim_lock(mut lock: File, fresh: bool, output: &str, lock_path: &Path) -> Result<CopyLock> {
    lock.try_lock().map_err(|e| {
        Error::invalid(
            "copy_stage",
            format!("{output}: copy workspace unavailable: {e}"),
        )
    })?;
    if fresh {
        lock.write_all(OWNER)
            .and_then(|()| lock.sync_all())
            .map_err(io_error)?;
        #[cfg(test)]
        meter::metadata_synced();
        super::sync_parent(lock_path)?;
    } else {
        let mut marker = [0; OWNER.len()];
        if lock.metadata().map_err(io_error)?.len() != OWNER.len() as u64
            || lock.read_exact(&mut marker).is_err()
            || marker != OWNER
        {
            return Err(Error::invalid(
                "copy_stage",
                "unrecognized copy workspace ownership marker",
            ));
        }
    }
    Ok(CopyLock(lock))
}

impl HostRoot {
    pub(super) fn remove_copy_workspace(
        &self,
        layout: &super::Layout,
        lock: Option<&CopyLock>,
        limits: &Limits,
    ) -> Result<bool> {
        let workspace = self.resolve(&format!("{}.copies", layout.stage), true)?;
        if !workspace.try_exists().map_err(io_error)? {
            return Ok(false);
        }
        if lock.is_none() {
            return Err(Error::invalid(
                "copy_stage",
                "unowned copy workspace exists",
            ));
        }
        clean_slots(&workspace, limits)?;
        fs::remove_file(workspace.join(DIRECTORY_MARKER)).map_err(io_error)?;
        fs::remove_dir(&workspace).map_err(io_error)?;
        super::sync_parent(&workspace)?;
        Ok(true)
    }

    pub(super) fn existing_copy_lock(&self, layout: &super::Layout) -> Result<Option<CopyLock>> {
        self.open_copy_lock(layout, false, io_error)
    }

    fn open_copy_lock(
        &self,
        layout: &super::Layout,
        create: bool,
        staging_io: impl Fn(std::io::Error) -> Error,
    ) -> Result<Option<CopyLock>> {
        use std::io::ErrorKind;

        let path = self.resolve(&copy_lock_relative(&layout.output), true)?;
        let fresh = match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => false,
            Ok(_) => {
                return Err(Error::invalid(
                    "copy_stage",
                    "copy lock path is not a regular file",
                ));
            }
            Err(e) if e.kind() == ErrorKind::NotFound && !create => return Ok(None),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let mut dir = self.root.clone();
                for part in [".regen", "locks", "copies"]
                    .into_iter()
                    .chain(layout.output.split('/'))
                {
                    dir.push(part);
                    match private_dir(&dir) {
                        Ok(()) => super::sync_parent(&dir)?,
                        Err(e) if e.kind() == ErrorKind::AlreadyExists && dir.is_dir() => (),
                        Err(e) => return Err(staging_io(e)),
                    }
                }
                true
            }
            Err(e) => return Err(staging_io(e)),
        };
        let mut options = File::options();
        options.read(true).write(true).create_new(fresh);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(&path).map_err(staging_io)?;
        claim_lock(lock, fresh, &layout.output, &path).map(Some)
    }
}

impl CopyStage<'_> {
    /// Stream one helper invocation's declared data outputs into private disk slots.
    /// `paths` maps declaration IDs to caller-planned `(resource, destination)` pairs.
    /// An ended stream adds a binding. A sink error or dropping with an unfinished
    /// stream rolls back this invocation and prevents installation of the stage.
    /// Use the staged results only after the invocation completes successfully.
    pub fn output_sink<'a>(
        &'a mut self,
        paths: &'a std::collections::BTreeMap<&'a str, (&'a str, &'a str)>,
        cancel: &'a dyn Cancellation,
    ) -> impl OutputSink + 'a {
        output::CopyOutputSink::new(self, paths, cancel)
    }

    /// Stage an opaque producer in place, without evaluator byte limits.
    ///
    /// # Errors
    /// Refuses source errors, cancellation, path/handle exhaustion and filesystem errors.
    pub fn stage_stream(
        &mut self,
        resource: &str,
        destination: &str,
        expected_length: Option<u64>,
        cancel: &dyn Cancellation,
        produce: impl FnOnce(&mut dyn Write) -> Result<()>,
    ) -> Result<CopyBinding> {
        self.stage_stream_inner(
            resource,
            destination,
            expected_length,
            cancel,
            produce,
            false,
        )
    }

    /// Stage a host-generated auxiliary file without consuming a user copy slot.
    ///
    /// # Errors
    /// Refuses excess controls, invalid destinations and staging failures.
    pub fn stage_control_bytes(
        &mut self,
        destination: &str,
        bytes: &[u8],
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        admit_count(
            "generated control bytes",
            bytes.len() as u64,
            &self.limits,
            accounting::configuration_bytes,
        )?;
        self.stage_stream_inner(
            destination,
            destination,
            Some(bytes.len() as u64),
            cancel,
            |writer| writer.write_all(bytes).map_err(io_error),
            true,
        )?;
        self.controls += 1;
        Ok(())
    }

    fn stage_stream_inner(
        &mut self,
        resource: &str,
        destination: &str,
        expected_length: Option<u64>,
        cancel: &dyn Cancellation,
        produce: impl FnOnce(&mut dyn Write) -> Result<()>,
        control: bool,
    ) -> Result<CopyBinding> {
        let result = (|| {
            crate::check_cancel(cancel)?;
            let (index, metadata) = self.admit(resource, destination, control, 1)?;
            let space = super::StreamSpace {
                output: destination,
                directory: &self.directory,
                file: None,
                available: stream_available,
            };
            space.check(expected_length.unwrap_or(1).max(1))?;
            let path = self.slot(index);
            let file = File::create_new(&path).map_err(|error| space.io_error(&error, 1))?;
            let staged = (|| {
                let (length, digest) = space.convert(&file, &self.limits, cancel, produce)??;
                if expected_length.is_some_and(|expected| expected != length)
                    || file.metadata().map_err(io_error)?.len() != length
                {
                    return Err(crate::changed_source(
                        resource,
                        "length changed during staging",
                    ));
                }
                let identity = Identity::read(&file)?;
                let binding =
                    CopyBinding::new(destination.into(), length, digest, resource.into())?;
                self.bindings.push(binding.clone());
                self.slots.push(Slot {
                    identity,
                    installed: None,
                    method: Some(ReuseMethod::Streamed),
                    control,
                    unchanged: false,
                });
                self.metadata_bytes = metadata;
                Ok(binding)
            })();
            drop(file);
            if staged.is_err() {
                let _ = fs::remove_file(path);
            }
            staged
        })();
        result.inspect_err(|_| self.failed = true)
    }

    /// Install a complete opaque tree and recheck its source just before publication.
    ///
    /// # Errors
    /// Refuses incomplete staging, source changes and the same failures as `install`.
    pub fn install_streams(
        self,
        cancel: &dyn Cancellation,
        hooks: &dyn InstallHooks,
        verify_source: &dyn Fn() -> Result<()>,
    ) -> Result<InstallObservation> {
        self.require_complete()?;
        let generation = AcceptedGeneration::new(
            String::new(),
            Vec::new(),
            self.limits.report_bytes,
            regen_core::ByteLedger::new(self.limits.spool_bytes),
        );
        self.root.install_combined(
            super::Install {
                generation: &generation,
                destinations: &[],
                output: &self.output,
                limits: &self.limits,
                hooks,
                staged: Some(&self),
                previous: &[],
                cancel,
                verify_source: Some(verify_source),
            },
            None,
        )
    }

    /// Stage a declared regular file through the authorized root. Hash the private
    /// clone, or hash the bytes while streaming if the file cannot be cloned.
    ///
    /// # Errors
    /// Refuses changes, cancellation, path/handle exhaustion and filesystem errors.
    pub fn stage_file(
        &mut self,
        source: &str,
        resource: &str,
        destination: &str,
        cancel: &dyn Cancellation,
    ) -> Result<&CopyBinding> {
        self.stage_file_observed(source, resource, destination, cancel)
            .map(|(binding, _)| binding)
    }

    /// As `stage_file`, also returning the source's signature as it was while
    /// its bytes were staged, where its filesystem is trusted: what the input
    /// index keeps for it.
    ///
    /// # Errors
    /// As `stage_file`.
    pub fn stage_file_observed(
        &mut self,
        source: &str,
        resource: &str,
        destination: &str,
        cancel: &dyn Cancellation,
    ) -> Result<(&CopyBinding, Option<super::InputSignature>)> {
        let (index, _, signature) = self
            .stage(source, resource, destination, None, cancel)
            .inspect_err(|_| self.failed = true)?;
        let binding = self
            .bindings
            .get(index)
            .ok_or_else(|| Error::invalid("copy_stage", "missing staged binding"))?;
        Ok((binding, signature))
    }

    /// Stage the object named by lowercase digest under a caller-named private directory.
    /// Hash the isolated object before adoption; never install a writable alias to the cache.
    ///
    /// # Errors
    /// Refuses invalid bindings, absent, changed or divergent objects and I/O errors.
    pub fn stage_object(
        &mut self,
        directory: &str,
        binding: &CopyBinding,
        cancel: &dyn Cancellation,
    ) -> Result<ReuseMethod> {
        binding.validate()?;
        self.disjoint(directory)?;
        let source = format!("{directory}/{}", binding.sha256);
        self.stage(
            &source,
            &binding.resource,
            &binding.destination,
            Some(binding),
            cancel,
        )
        .map(|(_, method, _)| method)
    }

    /// Stage generated products beside this output. Only witnessed receipts
    /// from this installation can supply existing bytes at the artifact-only level.
    /// # Errors
    /// Refuses an inaccessible or conflicting page staging area.
    pub fn generated_store(
        &mut self,
        limits: &Limits,
        custody: regen_core::ByteLedger,
    ) -> Result<Option<crate::PayloadStore>> {
        let Some(store) = self.root.page_store(&self.output, limits, custody)? else {
            return Ok(None);
        };
        if !self.full {
            for receipt in self.witnessed_pages.drain(..) {
                if let Ok(path) = self.root.resolve(
                    &format!("{}/{}", self.output, receipt.binding.destination),
                    false,
                ) {
                    store.register_generated(path, receipt)?;
                }
            }
        }
        Ok(Some(store))
    }

    pub(super) fn record(
        &self,
        tree: &[super::FileEntry],
        hits: u64,
        unchanged: bool,
        destinations: &[(String, String)],
    ) -> CopyReport {
        let files = tree
            .iter()
            .filter(|e| e.kind == super::EntryKind::File)
            .count() as u64;
        let mut installed = Vec::new();
        let mut generated = Vec::new();
        for (binding, slot) in self.bindings.iter().zip(&self.slots) {
            let identity = tree
                .binary_search_by(|e| e.path.cmp(&binding.destination))
                .ok()
                .and_then(|i| tree.get(i)?.identity);
            if !slot.control || identity.is_some() {
                let receipt = InstalledCopy {
                    binding: binding.clone(),
                    witnessed: true,
                    generated: slot.control,
                    identity,
                };
                if slot.control {
                    generated.push(receipt);
                } else {
                    installed.push(receipt);
                }
            }
        }
        generated.extend(destinations.iter().filter_map(|(_, path)| {
            let entry = tree.get(tree.binary_search_by(|e| e.path.cmp(path)).ok()?)?;
            let identity = entry.identity?;
            Some(InstalledCopy {
                binding: CopyBinding::new(
                    path.clone(),
                    entry.bytes,
                    entry.sha256.clone(),
                    path.clone(),
                )
                .ok()?,
                identity: Some(identity),
                witnessed: true,
                generated: true,
            })
        }));
        #[cfg(target_os = "linux")]
        if let Some(digest) = receipt_digest(installed.iter().chain(&generated), self.derivations) {
            let _ = rustix::fs::fsetxattr(
                &self.lock.0,
                RECEIPT_STAMP,
                &digest,
                rustix::fs::XattrFlags::empty(),
            );
        }
        CopyReport {
            read: files - hits,
            recognized: hits,
            kept: if unchanged {
                self.copy_count() as u64
            } else {
                0
            },
            renamed: if unchanged {
                0
            } else {
                self.slots.iter().filter(|s| s.installed.is_some()).count() as u64
            },
            cloned: self
                .slots
                .iter()
                .filter(|s| !s.control && s.method == Some(ReuseMethod::Cloned))
                .count() as u64,
            streamed: self
                .slots
                .iter()
                .filter(|s| !s.control && s.method == Some(ReuseMethod::Streamed))
                .count() as u64,
            installed,
            generated,
        }
    }

    /// Restore the identity shortcut only for the complete, ordered inventory
    /// witnessed on the output's lock inode by a synchronized installation.
    pub fn witness_inventory<'a>(&mut self, receipts: impl Iterator<Item = &'a mut InstalledCopy>) {
        self.witness_inventory_with_derivations(receipts, None);
    }

    /// Also verify the supplied digest of the installed derivation receipts.
    /// A mismatch grants neither the identity nor the derivation shortcut.
    pub fn witness_inventory_with_derivations<'a>(
        &mut self,
        receipts: impl Iterator<Item = &'a mut InstalledCopy>,
        derivations: Option<[u8; 32]>,
    ) -> bool {
        self.witnessed_pages.clear();
        #[cfg(target_os = "linux")]
        {
            let mut stored = [0; 32];
            let stored_witness =
                rustix::fs::fgetxattr(&self.lock.0, RECEIPT_STAMP, &mut stored[..]) == Ok(32);
            let receipts: Vec<_> = receipts.collect();
            let valid = stored_witness
                && receipt_digest(receipts.iter().map(|r| &**r), derivations) == Some(stored);
            for receipt in receipts {
                receipt.witnessed = valid;
                if receipt.identity().is_some() && !self.full {
                    self.witnessed_pages.push(receipt.clone());
                }
            }
            valid
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _held = (&self.lock, derivations);
            for receipt in receipts {
                receipt.witnessed = false;
            }
            false
        }
    }

    /// Include the caller's checked derivation manifest in the next inventory
    /// witness, when the installation records its verified files.
    pub fn bind_derivations(&mut self, digest: [u8; 32]) {
        #[cfg(target_os = "linux")]
        {
            self.derivations = Some(digest);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = digest;
    }

    fn disjoint(&self, source: &str) -> Result<()> {
        require_disjoint(self.root, &self.root.layout(&self.output)?, source)
    }

    /// Reuse a previously installed inode. False means stage the declared source
    /// instead: the installed bytes are missing or no longer match the binding.
    ///
    /// # Errors
    /// Returns path, custody, cancellation and I/O errors.
    pub fn stage_installed(
        &mut self,
        old: &InstalledCopy,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        old.binding.validate()?;
        if old.generated {
            return Ok(false);
        }
        crate::check_cancel(cancel)?;
        let (_, metadata) =
            self.admit(&old.binding.resource, &old.binding.destination, false, 1)?;
        if self.reused.contains(&old.binding.destination) {
            return Ok(false);
        }
        let path = self.root.resolve(
            &format!("{}/{}", self.output, old.binding.destination),
            true,
        )?;
        // Never open anything but a regular file here: a FIFO would block the
        // open, and a link would be followed to a file outside the output.
        let observed = match fs::symlink_metadata(&path) {
            Ok(observed) if observed.is_file() => observed,
            Ok(_) => return Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(io_error(e)),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if observed.dev() != self.directory.metadata().map_err(io_error)?.dev()
                || observed.nlink() != 1
            {
                return Ok(false);
            }
        }
        #[cfg(not(unix))]
        let _ = observed;
        // Full verification trusts no stored identity: a copy whose storage
        // returns other bytes is not reused, and the declared source is staged.
        let Some(verified) = old.check(&path, &mut self.buffer, cancel, !self.full)? else {
            return Ok(false);
        };
        self.slots.push(Slot {
            identity: verified.copy.identity,
            installed: Some(verified.copy),
            method: None,
            control: false,
            unchanged: verified.unchanged,
        });
        self.reused.insert(old.binding.destination.clone());
        self.bindings.push(old.binding.clone());
        self.metadata_bytes = metadata;
        Ok(true)
    }

    /// Stage a derived set only if every installed member can be reused. No
    /// file is moved until installation, so a miss can discard the whole set.
    ///
    /// # Errors
    /// Returns the same custody and cancellation errors as [`Self::stage_installed`].
    pub fn stage_installed_set<'a>(
        &mut self,
        copies: impl IntoIterator<Item = &'a InstalledCopy>,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        let start = self.bindings.len();
        let metadata = self.metadata_bytes;
        for copy in copies {
            match self.stage_installed(copy, cancel) {
                Ok(true) => {}
                other => {
                    for binding in &self.bindings[start..] {
                        self.reused.remove(&binding.destination);
                    }
                    self.bindings.truncate(start);
                    self.slots.truncate(start);
                    self.metadata_bytes = metadata;
                    return other;
                }
            }
        }
        Ok(true)
    }

    pub(super) fn slots(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter()
    }

    pub(super) fn group_sync_available(&self, stage: &Path) -> Result<bool> {
        #[cfg(target_os = "linux")]
        if let Some(handle) = &self.filesystem {
            use std::os::unix::fs::MetadataExt;
            return Ok(handle.metadata().map_err(io_error)?.dev()
                == stage.metadata().map_err(io_error)?.dev());
        }
        let _ = stage;
        Ok(false)
    }

    /// One filesystem-wide sync for the stage, where `platform` finds it sound
    /// and the stage lies on the same filesystem as the workspace.
    pub(super) fn filesystem_sync(&self, stage: &Path) -> Result<bool> {
        platform::filesystem_sync(self.filesystem.as_ref(), stage).map_err(io_error)
    }

    /// Rename a staged or installed file into the stage. The byte check is
    /// skipped where the next step reads the same file: a fresh slot whose
    /// identity cannot be taken is read by the stage verification that follows.
    /// Returns the target's identity, and whether the file is the one this
    /// program installed and synced, unchanged since (no data sync needed).
    pub(super) fn adopt(
        &self,
        index: usize,
        target: &Path,
        backup: &Path,
        cancel: &dyn Cancellation,
        renames: &mut super::Renames,
    ) -> Result<(Option<Identity>, bool)> {
        let slot = self
            .slots
            .get(index)
            .ok_or_else(|| Error::invalid("copy_stage", "missing staged file"))?;
        let binding = self
            .bindings
            .get(index)
            .ok_or_else(|| Error::invalid("copy_stage", "missing staged binding"))?;
        let source = if let Some(old) = &slot.installed {
            backup.join(&old.binding.destination)
        } else {
            self.slot(index)
        };
        let current = Identity::at(&source)?;
        let unchanged = current.is_some() && current == slot.identity;
        if !unchanged && (slot.installed.is_some() || current.is_some()) {
            let expected = InstalledCopy {
                binding: binding.clone(),
                identity: None,
                witnessed: false,
                generated: false,
            };
            if expected
                .check(&source, &mut vec![0; crate::payload::CHUNK], cancel, false)?
                .is_none()
            {
                return Err(crate::changed_source(
                    &binding.destination,
                    "changed before adoption",
                ));
            }
        }
        renames.rename(&source, target)?;
        #[cfg(test)]
        if let Some(after_rename) = meter::AFTER_ADOPT.take() {
            after_rename(target);
        }
        let after = Identity::at(target)?;
        if unchanged
            && current
                .zip(after)
                .is_some_and(|(a, b)| a.same_renamed_file(b))
        {
            return Ok((after, slot.unchanged));
        }
        // An unexpected identity change needs a new byte binding.
        if after.is_some() {
            let expected = InstalledCopy {
                binding: binding.clone(),
                identity: None,
                witnessed: false,
                generated: false,
            };
            let verified = expected
                .check(target, &mut vec![0; crate::payload::CHUNK], cancel, false)?
                .ok_or_else(|| {
                    crate::changed_source(&binding.destination, "changed during adoption")
                })?;
            return Ok((verified.copy.identity, false));
        }
        Ok((None, false))
    }

    fn stage(
        &mut self,
        source: &str,
        resource: &str,
        destination: &str,
        expected: Option<&CopyBinding>,
        cancel: &dyn Cancellation,
    ) -> Result<(usize, ReuseMethod, Option<super::InputSignature>)> {
        crate::check_cancel(cancel)?;
        let (index, metadata) = self.admit(resource, destination, false, 2)?;
        self.disjoint(source)?;
        let target = self.slot(index);
        let limit = CaptureLength::AtMost(u64::MAX);
        let result =
            self.root
                .with_captured_file(source, limit, &copy_read_options(), |file, length| {
                    // The source as it is while its bytes are staged; the
                    // capture's before and after checks keep it so.
                    let signature = super::InputSignature::of(file, &file.metadata().map_err(io_error)?);
                    if expected.is_some_and(|b| b.length != length) {
                        return Err(crate::changed_source(
                            resource,
                            "differs from cached length",
                        ));
                    }
                    let (digest, method, identity) = self.transfer(file,&target,length,resource,destination,cancel)
                        .map_err(|error| {
                            if error.code != "copy_disk_full" { return error; }
                            self.available = None;
                            let available = platform::available(&self.directory).map_or_else(|_| "unavailable".into(), |n| n.to_string());
                            Error::limit(format!("{destination}: copy staging: free disk bytes: could not write {length} bytes (filesystem reports {available} available); free space or quota on the output filesystem"))
                        })?;
                    if expected.is_some_and(|b| b.sha256 != digest) { return Err(crate::changed_source(resource,"differs from cached digest")); }
                    Ok((CopyBinding::new(destination.into(),length,digest,resource.into())?,method,identity,signature))
                });
        let (binding, method, identity, signature) = result.inspect_err(|_| {
            let _ = fs::remove_file(&target);
        })?;
        self.bindings.push(binding);
        self.slots.push(Slot {
            identity,
            installed: None,
            method: Some(method),
            control: false,
            unchanged: false,
        });
        self.metadata_bytes = metadata;
        Ok((index, method, signature))
    }

    fn transfer(
        &mut self,
        file: &mut File,
        target: &Path,
        length: u64,
        resource: &str,
        destination: &str,
        cancel: &dyn Cancellation,
    ) -> Result<(String, ReuseMethod, Option<Identity>)> {
        #[cfg(test)]
        let clone_allowed = meter::WRITE_FAULT.get().is_none();
        #[cfg(not(test))]
        let clone_allowed = true;
        if length != 0
            && clone_allowed
            && platform::try_clone(file, target).map_err(|e| copy_io(&e, destination))?
        {
            let mut clone = File::open(target).map_err(io_error)?;
            let before = clone.metadata().map_err(io_error)?;
            let identity = Identity::read(&clone)?;
            let digest = stream(
                &mut clone,
                &mut std::io::sink(),
                &mut self.buffer,
                length,
                resource,
                cancel,
            )?;
            super::check_source(
                resource,
                &before,
                &clone.metadata().map_err(io_error)?,
                "while hashing clone",
            )?;
            return Ok((digest, ReuseMethod::Cloned, identity));
        }
        let available = self
            .available
            .filter(|n| *n >= length)
            .or_else(|| platform::available(&self.directory).ok());
        if let Some(available) = available.filter(|n| *n < length) {
            return Err(super::quantity(
                destination,
                "copy staging",
                "free disk bytes",
                length,
                available,
                "free space on the output filesystem",
            ));
        }
        let out = File::create_new(target).map_err(|e| copy_io(&e, destination))?;
        let digest = stream(
            file,
            &mut platform::stream_writer(&out),
            &mut self.buffer,
            length,
            resource,
            cancel,
        )?;
        #[cfg(test)]
        if meter::SYNC_ERROR.get() {
            return Err(io_error(std::io::Error::other("stream file sync failed")));
        }
        out.sync_all().map_err(|e| copy_io(&e, destination))?;
        #[cfg(test)]
        meter::synced(length);
        #[cfg(test)]
        meter::written(length);
        self.available = available.map(|n| n - length);
        Ok((digest, ReuseMethod::Streamed, Identity::read(&out)?))
    }

    fn admit(
        &self,
        resource: &str,
        destination: &str,
        control: bool,
        needed_streams: u64,
    ) -> Result<(usize, u64)> {
        destination_key(destination)?;
        if !regen_core::portable_path(resource) {
            return Err(Error::invalid(
                "copy_binding",
                "invalid logical resource name",
            ));
        }
        let index = self.bindings.len();
        if control {
            admit_count(
                "generated controls",
                self.controls as u64 + 1,
                &self.limits,
                accounting::control_count,
            )?;
        } else {
            admit_count(
                "copied files",
                self.copy_count() as u64 + 1,
                &self.limits,
                accounting::copy_count,
            )?;
        }
        if self.remaining_limits().open_streams < needed_streams {
            return Err(super::quantity(
                destination,
                "copy staging",
                "open_streams",
                self.retained_handles().saturating_add(needed_streams),
                self.limits.open_streams,
                if needed_streams >= 2 {
                    "allow the workspace lock, source and destination handles"
                } else {
                    "allow the workspace lock and destination stream handles"
                },
            ));
        }
        let mut metadata = self.metadata_bytes;
        self.charge_metadata(&mut metadata, resource, destination)?;
        Ok((index, metadata))
    }

    fn retained_handles(&self) -> u64 {
        1 + u64::from(self.filesystem.is_some())
    }

    pub(super) fn copy_count(&self) -> usize {
        self.bindings.len() - self.controls
    }

    fn charge_metadata(&self, total: &mut u64, resource: &str, destination: &str) -> Result<()> {
        *total = total.saturating_add(copy_stage_cost(resource, destination));
        admit_count(
            "copy staging metadata bytes",
            *total,
            &self.limits,
            accounting::copy_receipt_share,
        )
    }

    pub(super) fn slot(&self, index: usize) -> PathBuf {
        self.directory.join(index.to_string())
    }

    /// Inventory in staging order; index identifies a staged file independently of its name.
    #[must_use]
    pub fn bindings(&self) -> &[CopyBinding] {
        &self.bindings
    }

    /// Read exactly the bytes bound to a staged file, including an installed
    /// inode staged for reuse. Never return bytes from a changed binding.
    ///
    /// # Errors
    /// Refuses an unknown slot, excess length, changed bytes or filesystem errors.
    pub fn read_slot(&self, index: usize, maximum: u64) -> Result<Vec<u8>> {
        let slot = self
            .slots
            .get(index)
            .ok_or_else(|| Error::invalid("copy_stage", "unknown staged index"))?;
        let binding = self
            .bindings
            .get(index)
            .ok_or_else(|| Error::invalid("copy_stage", "missing staged binding"))?;
        let path = match &slot.installed {
            Some(old) => format!("{}/{}", self.output, old.binding.destination),
            None => format!("{}/{index}", self.workspace),
        };
        let bytes = self.root.capture(&path, maximum.min(binding.length))?;
        if bytes.len() as u64 != binding.length || regen_core::sha256(&bytes) != binding.sha256 {
            return Err(crate::changed_source(
                &binding.destination,
                "differs from its staged binding",
            ));
        }
        Ok(bytes)
    }

    /// Replace a staged file with checked bytes at the same resource and
    /// destination. The installed inode, if any, stays untouched.
    ///
    /// # Errors
    /// Refuses an unknown slot, growth, cancellation or filesystem errors.
    pub fn replace_slot(
        &mut self,
        index: usize,
        bytes: &[u8],
        cancel: &dyn Cancellation,
    ) -> Result<&CopyBinding> {
        let target = self.slot(index);
        let binding = self
            .bindings
            .get_mut(index)
            .ok_or_else(|| Error::invalid("copy_stage", "unknown staged index"))?;
        let slot = self
            .slots
            .get_mut(index)
            .ok_or_else(|| Error::invalid("copy_stage", "missing staged slot"))?;
        let length = bytes.len() as u64;
        if length > binding.length {
            return Err(Error::invalid(
                "copy_stage",
                "replacement exceeds staged length",
            ));
        }
        let partial = self
            .directory
            .join(format!("{index}{}", output::PARTIAL_SUFFIX));
        crate::check_cancel(cancel)?;
        let mut file = File::create_new(&partial).map_err(|e| copy_io(&e, &binding.destination))?;
        let staged = (|| {
            let mut hash = regen_core::StreamHasher::new();
            for chunk in bytes.chunks(crate::payload::CHUNK) {
                crate::check_cancel(cancel)?;
                file.write_all(chunk)
                    .map_err(|e| copy_io(&e, &binding.destination))?;
                hash.update(chunk);
            }
            file.sync_all()
                .map_err(|e| copy_io(&e, &binding.destination))?;
            crate::check_cancel(cancel)?;
            fs::rename(&partial, target).map_err(|e| copy_io(&e, &binding.destination))?;
            let identity = Identity::read(&file).inspect_err(|_| self.failed = true)?;
            Ok((hash.finish(), identity))
        })();
        drop(file);
        let (sha256, identity) = staged.inspect_err(|_| {
            let _ = fs::remove_file(&partial);
        })?;
        self.available = None;
        #[cfg(test)]
        {
            meter::written(length);
            meter::synced(length);
        }
        binding.length = length;
        binding.sha256 = sha256;
        if let Some(old) = &slot.installed {
            self.reused.remove(&old.binding.destination);
        }
        *slot = Slot {
            identity,
            installed: None,
            method: Some(ReuseMethod::Streamed),
            control: slot.control,
            unchanged: false,
        };
        Ok(binding)
    }

    /// Select a final portable path after computing a digest-based layout.
    ///
    /// # Errors
    /// Refuses an unknown index or invalid destination.
    pub fn retarget(&mut self, index: usize, destination: &str) -> Result<()> {
        destination_key(destination)?;
        let binding = self
            .bindings
            .get_mut(index)
            .ok_or_else(|| Error::invalid("copy_stage", "unknown staged index"))?;
        // Only the staged and eventual report bindings take the new name.
        // The reused receipt and its lookup key still own the original name.
        let metadata = self.metadata_bytes - 2 * binding.destination.len() as u64
            + 2 * destination.len() as u64;
        admit_count(
            "copy staging metadata bytes",
            metadata,
            &self.limits,
            accounting::copy_receipt_share,
        )?;
        binding.destination = destination.into();
        self.metadata_bytes = metadata;
        Ok(())
    }

    /// Limits for generated work while this stage owns the workspace lock.
    #[must_use]
    pub fn remaining_limits(&self) -> Limits {
        Limits {
            open_streams: self
                .limits
                .open_streams
                .saturating_sub(self.retained_handles()),
            ..self.limits
        }
    }

    /// Verify installed bytes on readback. Switching after accepting an installed
    /// file invalidates the stage: its reuse decision was made in the other mode.
    /// # Errors
    /// Refuses a mode change after an installed file was admitted for reuse.
    pub fn verify_all(&mut self) -> Result<()> {
        if !self.full && self.slots.iter().any(|slot| slot.installed.is_some()) {
            self.failed = true;
            return Err(Error::invalid(
                "copy_stage",
                "choose full verification before reusing installed files; stage the files again",
            ));
        }
        self.full = true;
        Ok(())
    }

    /// Install and release the verified transaction under this stage's lock.
    /// Persist the returned private inventory only after a synchronized success.
    ///
    /// # Errors
    /// Returns the same admission and installation errors as `install`.
    pub fn install_and_clean(
        self,
        generation: &AcceptedGeneration,
        destinations: &[(String, String)],
        previous: &[CopyBinding],
        cancel: &dyn Cancellation,
        hooks: &dyn InstallHooks,
    ) -> Result<(InstallObservation, CopyReport)> {
        let mut report = CopyReport::default();
        let observation = self.install_inner(
            generation,
            destinations,
            previous,
            cancel,
            hooks,
            Some(&mut report),
        )?;
        Ok((observation, report))
    }

    /// Consume the stage and publish copies together with generated outputs. `previous`
    /// identifies prior opaque files; no prior binding substitutes for byte readback.
    /// The existing recovery API and installation outcomes apply to the combined tree.
    ///
    /// # Errors
    /// Refuses invalid planning, collisions, cancellation and admission failures.
    pub fn install(
        self,
        generation: &AcceptedGeneration,
        destinations: &[(String, String)],
        previous: &[CopyBinding],
        cancel: &dyn Cancellation,
        hooks: &dyn InstallHooks,
    ) -> Result<InstallObservation> {
        self.install_inner(generation, destinations, previous, cancel, hooks, None)
    }
    fn install_inner(
        &self,
        generation: &AcceptedGeneration,
        destinations: &[(String, String)],
        previous: &[CopyBinding],
        cancel: &dyn Cancellation,
        hooks: &dyn InstallHooks,
        report: Option<&mut CopyReport>,
    ) -> Result<InstallObservation> {
        self.require_complete()?;
        self.root.install_combined(
            super::Install {
                generation,
                destinations,
                output: &self.output,
                limits: &self.limits,
                hooks,
                staged: Some(self),
                previous,
                cancel,
                verify_source: None,
            },
            report,
        )
    }

    fn require_complete(&self) -> Result<()> {
        if self.failed {
            return Err(Error::invalid(
                "copy_stage",
                "cannot install an incomplete copy set; stage the files again",
            ));
        }
        Ok(())
    }
}

fn copy_stage_cost(resource: &str, destination: &str) -> u64 {
    // Stage binding and slot (including optional old receipt), the report's
    // receipt, and the reuse index's owned destination key. Reserve the unused
    // slots in the three growing vectors as well.
    accounting::copy_receipt_charge(
        2 * (size_of::<CopyBinding>() + size_of::<Slot>() + size_of::<InstalledCopy>()) as u64,
        (3 * (resource.len() + destination.len() + 64) + destination.len()) as u64,
    )
}

impl Drop for CopyStage<'_> {
    fn drop(&mut self) {
        // The lock file is persistent: unlinking a locked inode permits split ownership.
        for index in 0..self.bindings.len() {
            let _ = fs::remove_file(self.slot(index));
        }
        let _ = fs::remove_file(self.directory.join(DIRECTORY_MARKER));
        let _ = fs::remove_dir(&self.directory);
    }
}

fn copy_io(e: &std::io::Error, resource: &str) -> Error {
    let code = if disk_full(e.kind()) {
        "copy_disk_full"
    } else {
        "host_io"
    };
    Error::new(
        regen_core::contracts::Disposition::ProviderError,
        code,
        format!("{resource}: copy staging write: {e}"),
    )
}

fn disk_full(kind: std::io::ErrorKind) -> bool {
    matches!(
        kind,
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded
    )
}

/// From this length on, reading and hashing overlap on two threads; below it
/// the second thread costs more than it saves.
const OVERLAPPED: u64 = 1024 * 1024;

pub(super) fn stream(
    source: &mut File,
    target: &mut impl Write,
    buffer: &mut [u8],
    length: u64,
    resource: &str,
    cancel: &dyn Cancellation,
) -> Result<String> {
    #[cfg(test)]
    let stream_start = std::time::Instant::now();
    let mut written = 0u64;
    #[cfg(target_os = "linux")]
    if length >= 8 * 1024 * 1024 {
        let _ = rustix::fs::fadvise(&*source, 0, None, rustix::fs::Advice::Sequential);
    }
    #[cfg(test)]
    meter::ADVISE_TIME.set(meter::ADVISE_TIME.get() + stream_start.elapsed());
    let mut next = |buffer: &mut [u8]| -> Result<usize> {
        crate::check_cancel(cancel)?;
        #[cfg(test)]
        let read_start = std::time::Instant::now();
        let n = loop {
            match source.read(buffer) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => (),
                other => break other.map_err(io_error)?,
            }
        };
        #[cfg(test)]
        {
            meter::read(n as u64);
            meter::READ_TIME.set(meter::READ_TIME.get() + read_start.elapsed());
        }
        if n == 0 {
            return Ok(0);
        }
        written = written
            .checked_add(n as u64)
            .filter(|n| *n <= length)
            .ok_or_else(|| crate::changed_source(resource, "grew during copy"))?;
        let chunk = buffer
            .get(..n)
            .ok_or_else(|| Error::invalid("copy_stage", "invalid read count"))?;
        #[cfg(test)]
        let fault = meter::WRITE_FAULT.take();
        #[cfg(not(test))]
        let fault: Option<std::io::ErrorKind> = None;
        #[cfg(test)]
        let write_start = std::time::Instant::now();
        fault
            .map_or_else(|| target.write_all(chunk), |kind| Err(kind.into()))
            .map_err(|e| copy_io(&e, resource))?;
        #[cfg(test)]
        meter::WRITE_TIME.set(meter::WRITE_TIME.get() + write_start.elapsed());
        Ok(n)
    };
    let digest = if length >= OVERLAPPED {
        pipeline::large(buffer, &mut next, length)?
    } else {
        pipeline::serial(buffer, &mut next)?
    };
    #[cfg(test)]
    meter::STREAM_TIME.set(meter::STREAM_TIME.get() + stream_start.elapsed());
    if written != length {
        return Err(crate::changed_source(
            resource,
            format_args!("copy ended at {written} of {length} bytes"),
        ));
    }
    Ok(digest)
}

fn copy_read_options() -> fs::OpenOptions {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Deny mutation and replacement while hashing. Windows write times can
        // remain unchanged until a writer closes its handle.
        options.share_mode(1);
    }
    options
}

#[cfg(test)]
mod accounting_tests;
#[cfg(test)]
mod install_tests;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_never_produces_a_digest()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("injected writer failure"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut file = File::open(std::env::current_exe()?)?;
        let length = file.metadata()?.len();
        let error = stream(
            &mut file,
            &mut Broken,
            &mut [0; 128],
            length,
            "movie",
            &regen_core::NeverCancel,
        )
        .err()
        .ok_or("accepted failed writer")?;
        assert!(
            error
                .message
                .contains("movie: copy staging write: injected writer failure")
        );
        Ok(())
    }
}
