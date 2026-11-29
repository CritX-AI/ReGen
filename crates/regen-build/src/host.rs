// SPDX-License-Identifier: Apache-2.0
//! Explicit host boundary. Component checks reject links and escapes, but std
//! path opens/renames are not descriptor-relative: a hostile concurrent writer
//! can replace ancestors between checks. Use an exclusively controlled root.
use crate::AcceptedGeneration;
use regen_core::{
    ArtifactReader, ArtifactStorage, Error, Result,
    contracts::{ArtifactRef, Limits},
    host_fs::{sync_directory, sync_file},
    portable_path,
};
use serde::{
    Deserialize, Serialize,
    de::{DeserializeSeed, MapAccess, SeqAccess, Visitor},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

pub const CAPTURE_LIMITATION: &str = "component checks and opened-file before/after metadata; descriptor-relative no-follow opens are not implemented; hostile concurrent ancestor/file replacement races are not excluded; exclusive root custody required";

/// Observe the installed file named by the OS for this process, not the launcher link.
///
/// # Errors
/// Returns an error if the executable cannot be located, resolved or captured within `maximum`.
pub fn observe_running_package(maximum: u64) -> Result<crate::PackageIdentity> {
    static EXECUTABLE: std::sync::LazyLock<Result<PathBuf>> =
        std::sync::LazyLock::new(|| resolve_executable(std::env::current_exe()));
    let executable = EXECUTABLE.as_ref().map_err(Clone::clone)?;
    let parent = executable
        .parent()
        .ok_or_else(|| Error::invalid("application_identity", "executable has no parent"))?;
    let name = executable
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::invalid("application_identity", "executable name is not UTF-8"))?;
    HostRoot::authorize(parent)?.observe_package(name, maximum, &regen_core::NeverCancel)
}

fn resolve_executable(launcher: std::io::Result<PathBuf>) -> Result<PathBuf> {
    launcher
        .and_then(|path| path.canonicalize())
        .map_err(|error| {
            Error::new(
                regen_core::contracts::Disposition::ProviderError,
                "application_identity",
                format!("the program's own location could not be established: {error}"),
            )
        })
}

pub fn validate_destinations(destinations: &[(String, String)]) -> Result<()> {
    if destinations.len() as u64 > Limits::bounded().outputs {
        return Err(Error::limit("destination count"));
    }
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for (id, path) in destinations {
        if !regen_core::valid_id(id) || !ids.insert(id) {
            return Err(Error::invalid(
                "destination",
                "invalid or duplicate destination artifact",
            ));
        }
        if !names.insert(destination_key(path)?) {
            return Err(Error::invalid(
                "target_collision",
                "case-insensitive target destination collision",
            ));
        }
    }
    for key in &names {
        for (at, _) in key.match_indices('/') {
            if names.contains(&key[..at]) {
                return Err(Error::invalid(
                    "target_collision",
                    "file/directory target collision",
                ));
            }
        }
    }
    Ok(())
}

fn destination_key(path: &str) -> Result<String> {
    if !portable_path(path) {
        return Err(Error::invalid(
            "destination",
            "invalid portable destination",
        ));
    }
    for part in path.split('/') {
        if part.ends_with('.') {
            return Err(Error::invalid(
                "target_collision",
                "trailing dots are ambiguous on selected portable targets",
            ));
        }
        reject_reserved_name(part)?;
    }
    Ok(path.to_ascii_lowercase())
}
fn reject_reserved_name(part: &str) -> Result<()> {
    let stem = part.split('.').next().unwrap_or(part);
    if ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|name| stem.eq_ignore_ascii_case(name))
        || (stem.len() == 4
            && stem.get(..3).is_some_and(|prefix| {
                prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT")
            })
            && (b'1'..=b'9').contains(&stem.as_bytes()[3]))
    {
        return Err(Error::invalid(
            "target_collision",
            "reserved portable target name",
        ));
    }
    Ok(())
}
fn validate_physical_path(relative: &str) -> Result<()> {
    if relative.is_empty()
        || relative.len() > 4096
        || relative
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return Err(Error::invalid(
            "host_path",
            "host path must be an unambiguous root-relative UTF8 name",
        ));
    }
    for part in relative.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with('.')
            || part.ends_with(' ')
        {
            return Err(Error::invalid(
                "host_path",
                "non-normal or ambiguous host component",
            ));
        }
        reject_reserved_name(part)?;
    }
    Ok(())
}

fn check_source(
    relative: &str,
    original: &fs::Metadata,
    current: &fs::Metadata,
    when: &str,
) -> Result<()> {
    #[cfg(unix)]
    let replaced = {
        use std::os::unix::fs::MetadataExt;
        original.dev() != current.dev() || original.ino() != current.ino()
    };
    #[cfg(not(unix))]
    let replaced = false;
    let change = if replaced || !current.is_file() {
        "was replaced"
    } else if current.len() > original.len() {
        "grew"
    } else if current.len() != original.len() || current.modified().ok() != original.modified().ok()
    {
        "was modified"
    } else {
        return Ok(());
    };
    Err(crate::changed_source(
        relative,
        format_args!("{change} {when}"),
    ))
}

type RecoveryCustody = std::sync::Mutex<BTreeMap<String, regen_core::ByteLease>>;
// Only explicitly authorized roots enter this process-local ownership table.
// Weak entries do not extend file authority or keep abandoned scopes reusable.
static ROOT_CUSTODY: std::sync::LazyLock<
    std::sync::Mutex<BTreeMap<PathBuf, std::sync::Weak<RecoveryCustody>>>,
> = std::sync::LazyLock::new(Default::default);
pub struct HostRoot {
    root: PathBuf,
    custody: std::sync::Arc<RecoveryCustody>,
}
impl HostRoot {
    pub fn authorize(root: &Path) -> Result<Self> {
        let root = fs::canonicalize(root).map_err(io_error)?;
        if !root.is_dir() {
            return Err(Error::invalid(
                "host_root",
                "authorized root must be an existing directory",
            ));
        }
        let mut roots = ROOT_CUSTODY
            .lock()
            .map_err(|_| Error::limit("poisoned root custody"))?;
        roots.retain(|_, custody| custody.strong_count() != 0);
        let custody = roots
            .get(&root)
            .and_then(std::sync::Weak::upgrade)
            .unwrap_or_else(|| {
                let custody = std::sync::Arc::new(RecoveryCustody::default());
                roots.insert(root.clone(), std::sync::Arc::downgrade(&custody));
                custody
            });
        Ok(Self { root, custody })
    }
    fn resolve(&self, relative: &str, missing: bool) -> Result<PathBuf> {
        validate_physical_path(relative)?;
        let mut path = self.root.clone();
        let mut absent = false;
        for component in Path::new(relative).components() {
            let Component::Normal(name) = component else {
                return Err(Error::invalid("host_path", "non-normal component"));
            };
            path.push(name);
            if !absent {
                match fs::symlink_metadata(&path) {
                    Ok(m) if m.file_type().is_symlink() => {
                        return Err(Error::invalid(
                            "symlink",
                            "host paths may not traverse symlinks",
                        ));
                    }
                    Ok(_) => (),
                    Err(e) if missing && e.kind() == std::io::ErrorKind::NotFound => absent = true,
                    Err(e) => return Err(io_error(e)),
                }
            }
        }
        Ok(path)
    }
    /// Resolved host path for directory identity checks, including an absent suffix.
    ///
    /// # Errors
    /// Returns an error for ambiguous paths, links or inaccessible components.
    #[cfg(unix)]
    pub fn comparison_path(&self, relative: &str) -> Result<PathBuf> {
        self.resolve(relative, true)
    }
    /// Long filesystem spelling for overlap checks, retaining any not-yet-created suffix.
    #[cfg(windows)]
    pub fn comparison_path(&self, relative: &str) -> Result<PathBuf> {
        let path = self.resolve(relative, true)?;
        for ancestor in path.ancestors() {
            match fs::canonicalize(ancestor) {
                Ok(mut long) => {
                    for part in path
                        .strip_prefix(ancestor)
                        .map_err(|_| Error::invalid("host_path", "invalid ancestor"))?
                        .components()
                    {
                        long.push(part);
                    }
                    return Ok(long);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(io_error(e)),
            }
        }
        Err(Error::invalid("host_path", "root no longer exists"))
    }
    pub fn capture(&self, relative: &str, maximum: u64) -> Result<Vec<u8>> {
        self.with_captured_file(relative, maximum, |file, length| {
            let mut bytes =
                vec![0; usize::try_from(length).map_err(|_| Error::limit("platform file length"))?];
            file.read_exact(&mut bytes).map_err(|error| {
                if error.kind() == std::io::ErrorKind::UnexpectedEof {
                    Error::invalid("host_type", format!("{relative}: file shorter than its reported length; copy it to a regular file"))
                } else {
                    io_error(error)
                }
            })?;
            let mut extra = [0u8; 1];
            if file.read(&mut extra).map_err(io_error)? != 0 {
                return Err(crate::changed_source(relative, "grew during capture"));
            }
            Ok(bytes)
        })
    }
    /// Stream package bytes under the same root custody checks as capture.
    /// This observes a file, not the actual loaded image or authenticated custody.
    pub fn observe_package(
        &self,
        relative: &str,
        maximum: u64,
        cancel: &dyn regen_core::Cancellation,
    ) -> Result<crate::PackageIdentity> {
        crate::check_cancel(cancel)?;
        self.with_captured_file(relative, maximum, |file, length| {
            crate::PackageIdentity::from_named_reader(file, length, maximum, cancel, relative)
        })
    }
    fn with_captured_file<T>(
        &self,
        relative: &str,
        maximum: u64,
        read: impl FnOnce(&mut File, u64) -> Result<T>,
    ) -> Result<T> {
        let path = self.resolve(relative, false)?;
        // A static FIFO must be rejected before open: opening it to inspect its
        // descriptor metadata can block forever. Concurrent replacement remains
        // outside the exclusive-root contract described above.
        let observed = fs::symlink_metadata(&path).map_err(io_error)?;
        if !observed.is_file() {
            return Err(Error::invalid(
                "host_type",
                "capture requires a regular file",
            ));
        }
        if observed.len() > maximum {
            return Err(Error::limit("host capture length"));
        }
        let mut file = File::open(&path).map_err(io_error)?;
        let before = file.metadata().map_err(io_error)?;
        check_source(relative, &observed, &before, "while opening")?;
        let value = read(&mut file, before.len());
        // On a short read, distinguish a concurrent write from a stable file
        // whose filesystem reports more bytes than can be read.
        if value.as_ref().is_err_and(|error| error.code != "host_type") {
            return value;
        }
        let after = file.metadata().map_err(io_error)?;
        let observed_after =
            fs::symlink_metadata(self.resolve(relative, false)?).map_err(io_error)?;
        check_source(relative, &before, &observed_after, "during capture")?;
        check_source(relative, &before, &after, "during capture")?;
        value
    }
    /// Held physical sources only; embedded schemas are never verification
    /// fallbacks. The consumer must read and hash the exact declared bytes.
    pub fn open_artifacts(
        &self,
        artifacts: &[&ArtifactRef<'_>],
        sources: &BTreeMap<String, String>,
        limits: &Limits,
    ) -> Result<OpenedReader> {
        self.open_sources(artifacts, sources, limits, false)
    }
    /// Held ingress for one subsequent evaluator snapshot, not a second owned
    /// copy of the whole input. Exact embedded build resources are allowed.
    pub fn open_build_inputs(
        &self,
        artifacts: &[&ArtifactRef<'_>],
        sources: &BTreeMap<String, String>,
        limits: &Limits,
    ) -> Result<OpenedReader> {
        self.open_sources(artifacts, sources, limits, true)
    }
    /// Open, or create, an explicitly named memo cache below this root.
    pub fn memo_store(&self, relative: &str) -> Result<crate::memo::MemoStore> {
        let path = self.resolve(relative, true)?;
        crate::memo::MemoStore::open(&path)
    }
    /// Create a new caller-named spool below the exclusively controlled root.
    pub fn payload_store(
        &self,
        relative_new_spool: &str,
        limits: &Limits,
    ) -> Result<crate::PayloadStore> {
        self.payload_store_shared(
            relative_new_spool,
            limits,
            regen_core::ByteLedger::new(limits.spool_bytes),
        )
    }
    /// Compose file payloads with sort/final-copy/install custody in one scope.
    pub fn payload_store_shared(
        &self,
        relative_new_spool: &str,
        limits: &Limits,
        custody: regen_core::ByteLedger,
    ) -> Result<crate::PayloadStore> {
        limits.validate()?;
        if self
            .custody
            .lock()
            .map_err(|_| Error::limit("poisoned installation custody"))?
            .values()
            .any(|lease| !lease.ledger().same_scope(&custody))
        {
            return Err(Error::invalid(
                "custody_scope",
                "unresolved installation belongs to another ledger",
            ));
        }
        let path = self.resolve(relative_new_spool, true)?;
        let parent = path
            .parent()
            .ok_or_else(|| Error::invalid("payload_store", "spool requires parent"))?;
        if !parent.is_dir() {
            return Err(Error::invalid(
                "payload_store",
                "spool parent must already exist",
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder.create(&path).map_err(io_error)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&path).map_err(io_error)?;
        Ok(crate::PayloadStore::file(path, limits, custody))
    }
    fn open_sources(
        &self,
        artifacts: &[&ArtifactRef<'_>],
        sources: &BTreeMap<String, String>,
        limits: &Limits,
        embedded_inputs: bool,
    ) -> Result<OpenedReader> {
        limits.validate()?;
        let mut entries = BTreeMap::new();
        let mut total = 0u64;
        for artifact in artifacts {
            regen_core::validate_artifact(artifact)?;
            if let Some((old, _)) = entries.get(artifact.id.0) {
                let old: &ArtifactStorage = old;
                if !old.matches(artifact) {
                    return Err(Error::invalid(
                        "source_conflict",
                        "conflicting experiment input binding",
                    ));
                }
                continue;
            }
            total = total
                .checked_add(artifact.bytes)
                .ok_or_else(|| Error::limit("experiment input sum"))?;
            if total > limits.input_resource_bytes
                || entries.len() as u64 >= limits.artifacts.saturating_add(limits.resources)
                || artifact.bytes > limits.stream_bytes
                || (entries.len() as u64 + 1).saturating_mul(4096) > limits.memory_bytes / 16
            {
                return Err(Error::limit("experiment input inventory"));
            }
            let opened = if let Some(relative) = sources.get(artifact.id.0) {
                let path = self.resolve(relative, false)?;
                let observed = fs::symlink_metadata(&path).map_err(io_error)?;
                if !observed.is_file() || observed.len() != artifact.bytes {
                    return Err(Error::invalid(
                        "source_type",
                        "experiment input must be an exact-length regular file",
                    ));
                }
                let file = File::open(&path).map_err(io_error)?;
                let before = file.metadata().map_err(io_error)?;
                check_source(relative, &observed, &before, "while opening")?;
                OpenedSource::File {
                    file: std::sync::Mutex::new(file),
                    length: before.len(),
                    modified: before.modified().ok(),
                }
            } else if embedded_inputs && artifact.sha256.0 == crate::COMMON_SCHEMA_SHA256 {
                OpenedSource::Embedded(regen_core::COMMON_SCHEMA_BYTES)
            } else if embedded_inputs && artifact.sha256.0 == crate::PROFILES_SHA256 {
                OpenedSource::Embedded(regen_core::PROFILES_BYTES)
            } else {
                return Err(Error::missing(format!(
                    "no explicit experiment source for {}",
                    artifact.id.0
                )));
            };
            entries.insert(
                artifact.id.0.to_owned(),
                (ArtifactStorage::from_view(artifact)?, opened),
            );
        }
        if sources.keys().any(|id| !entries.contains_key(id)) {
            return Err(Error::invalid(
                "undeclared_source",
                "source map contains an undeclared experiment artifact",
            ));
        }
        Ok(OpenedReader { entries })
    }
    fn layout(&self, output: &str) -> Result<Layout> {
        if !portable_path(output) {
            return Err(Error::invalid(
                "output",
                "output must be a portable root-relative name",
            ));
        }
        let output_path = self.resolve(output, true)?;
        let parent = output_path
            .parent()
            .ok_or_else(|| Error::invalid("output", "output has no parent"))?;
        if !parent.is_dir() {
            return Err(Error::invalid(
                "output_parent",
                "output parent must already exist",
            ));
        }
        let name = output_path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| Error::invalid("output", "invalid output name"))?;
        let prefix = output.rsplit_once('/').map_or("", |(p, _)| p);
        let relative = |name: String| {
            if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            }
        };
        let stage = relative(format!(".regen-stage-{name}"));
        let backup = relative(format!(".regen-old-{name}"));
        let journal = relative(format!(".regen-recovery-{name}.json"));
        Ok(Layout {
            output: output.into(),
            stage_path: self.resolve(&stage, true)?,
            backup_path: self.resolve(&backup, true)?,
            journal_path: self.resolve(&journal, true)?,
            stage,
            backup,
            journal,
            output_path,
        })
    }
    /// No rename of the previous output occurs until all candidate files, exact
    /// readback and durable bounded recovery metadata have succeeded.
    pub fn install(
        &self,
        generation: &AcceptedGeneration,
        destinations: &[(String, String)],
        output: &str,
        limits: &Limits,
    ) -> Result<InstallObservation> {
        self.install_with(generation, destinations, output, limits, &NoFault)
    }
    pub fn install_with(
        &self,
        generation: &AcceptedGeneration,
        destinations: &[(String, String)],
        output: &str,
        limits: &Limits,
        hooks: &dyn InstallHooks,
    ) -> Result<InstallObservation> {
        limits.validate()?;
        if destinations.len() as u64 > limits.outputs {
            return Err(Error::limit("installation file count"));
        }
        let mut destination_storage = 0u64;
        for (_, path) in destinations {
            charge_tree_entry(&mut destination_storage, path, limits)?;
        }
        validate_destinations(destinations)?;
        if destinations.len() != generation.outputs().len()
            || generation
                .outputs()
                .iter()
                .any(|a| !destinations.iter().any(|(id, _)| id == a.metadata.id()))
        {
            return Err(Error::invalid(
                "installation_inventory",
                "destinations must map every accepted output exactly once",
            ));
        }
        let layout = self.layout(output)?;
        if generation.outputs.iter().any(|artifact| {
            [
                &layout.output_path,
                &layout.stage_path,
                &layout.backup_path,
                &layout.journal_path,
            ]
            .iter()
            .any(|path| artifact.payload.overlaps(path))
        }) {
            return Err(Error::invalid(
                "payload_store",
                "payload custody and installation trees must be disjoint",
            ));
        }
        for p in [
            &layout.stage_path,
            &layout.backup_path,
            &layout.journal_path,
        ] {
            if fs::symlink_metadata(p).is_ok() {
                return Err(Error::invalid(
                    "recovery_required",
                    "retained installation state exists; inspect/recover/cleanup it first",
                ));
            }
        }
        let mut after = Vec::new();
        let mut total = 0u64;
        let mut tree_storage = 0u64;
        for (id, path) in destinations {
            let artifact = generation.get(id).ok_or_else(|| {
                Error::invalid(
                    "installation_inventory",
                    "destination is not in accepted generation",
                )
            })?;
            artifact.metadata.validate()?;
            total = total
                .checked_add(artifact.metadata.len())
                .ok_or_else(|| Error::limit("installation sum"))?;
            if total > limits.output_bytes {
                return Err(Error::limit("installation output bytes"));
            }
            charge_tree_entry(&mut tree_storage, path, limits)?;
            after.push(FileEntry {
                kind: EntryKind::File,
                path: path.clone(),
                artifact: Some(artifact.metadata.clone()),
                bytes: artifact.metadata.len(),
                sha256: artifact.metadata.digest().into(),
            });
        }
        add_parent_directories(&mut after, &mut tree_storage, limits)?;
        after.sort_by(|a, b| a.path.cmp(&b.path));
        validate_entries(&after, limits)?;
        let before = snapshot_optional(&layout.output_path, limits)?;
        // The previous output already holds exactly the accepted tree (every
        // path, length and digest just read back): no stage, swap or rewrite.
        if before
            .as_ref()
            .is_some_and(|old| entries_equal(old, &after))
        {
            sync_entries(&layout.output_path, &after)?;
            sync_parent(&layout.output_path)?;
            return Ok(InstallObservation {
                outcome: InstallOutcome::Unchanged,
                synchronized: true,
                cleanup_pending: false,
                recovery: None,
                error: None,
            });
        }
        let old_bytes = before
            .as_ref()
            .map_or(0, |v| v.iter().map(|e| e.bytes).sum::<u64>());
        if old_bytes
            .checked_add(total)
            .is_none_or(|n| n > limits.spool_bytes)
        {
            return Err(Error::limit("old/new installation spool bound"));
        }
        let journal = Journal {
            format: "regen.installation/2".into(),
            output: layout.output.clone(),
            stage: layout.stage.clone(),
            backup: layout.backup.clone(),
            before,
            after,
            phase: "prepared".into(),
        };
        let journal_bytes =
            crate::bounded_json(&journal, limits.report_bytes.min(limits.memory_bytes / 16))?;
        preflight_journal(&journal_bytes, limits)?;
        let reserved = old_bytes
            .checked_add(total)
            .and_then(|n| n.checked_add(journal_bytes.len() as u64))
            .ok_or_else(|| Error::limit("installation custody"))?;
        if reserved > limits.spool_bytes {
            return Err(Error::limit("installation custody"));
        }
        let mut custody = self
            .custody
            .lock()
            .map_err(|_| Error::limit("poisoned installation custody"))?;
        if custody.contains_key(output) {
            return Err(Error::invalid(
                "recovery_required",
                "installation custody remains unresolved",
            ));
        }
        if custody
            .values()
            .any(|lease| !lease.ledger().same_scope(generation.custody()))
        {
            return Err(Error::invalid(
                "custody_scope",
                "unresolved installation belongs to another ledger",
            ));
        }
        // Reserve the entire possible stage, old-tree backup transition and
        // immutable journal before any owned write/rename. Retain even uncertain
        // partial attempts until explicit successful Cleanup on this HostRoot.
        let lease = generation.custody().reserve(reserved)?;
        custody.insert(output.into(), lease);
        drop(custody);
        let mut moved = false;
        let work = (|| -> Result<()> {
            write_journal(&layout.journal_path, &journal_bytes, hooks)?;
            fs::create_dir(&layout.stage_path).map_err(io_error)?;
            for (id, path) in destinations {
                hooks.at(InstallPoint::BeforeStageFile).map_err(io_error)?;
                let target = layout.stage_path.join(path);
                let parent = target
                    .parent()
                    .ok_or_else(|| Error::invalid("stage", "missing staged parent"))?;
                fs::create_dir_all(parent).map_err(io_error)?;
                let mut file = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&target)
                    .map_err(io_error)?;
                let artifact = generation.get(id).expect("prevalidated destination");
                let mut offset = 0;
                let mut hash = regen_core::StreamHasher::default();
                let mut buffer = [0; crate::payload::CHUNK];
                while offset < artifact.metadata.len() {
                    let count =
                        (artifact.metadata.len() - offset).min(buffer.len() as u64) as usize;
                    let n = artifact
                        .read_at(offset, &mut buffer[..count])
                        .map_err(crate::payload::read_error)?;
                    if n == 0 || n > count {
                        return Err(Error::invalid("stage_stream", "held output ended early"));
                    }
                    file.write_all(&buffer[..n]).map_err(io_error)?;
                    hash.update(&buffer[..n]);
                    offset += n as u64;
                }
                if hash.finish() != artifact.metadata.digest() {
                    return Err(Error::invalid(
                        "changed_bytes",
                        "staged output differs from accepted bytes",
                    ));
                }
                file.sync_all().map_err(io_error)?;
            }
            sync_tree(&layout.stage_path, limits)?;
            verify_snapshot(&layout.stage_path, &journal.after, limits)?;
            hooks.at(InstallPoint::AfterStageSync).map_err(io_error)?;
            sync_parent(&layout.output_path)?;
            // Recheck every old byte immediately before commit. This is not CAS
            // against a malicious concurrent writer; exclusive custody is required.
            if snapshot_optional(&layout.output_path, limits)? != journal.before {
                return Err(Error::invalid(
                    "output_changed",
                    "existing output changed before commit",
                ));
            }
            self.resolve(output, true)?;
            if journal.before.is_some() {
                fs::rename(&layout.output_path, &layout.backup_path).map_err(io_error)?;
                moved = true;
            }
            hooks.at(InstallPoint::AfterOldRename).map_err(io_error)?;
            fs::rename(&layout.stage_path, &layout.output_path).map_err(io_error)?;
            moved = true;
            hooks.at(InstallPoint::AfterNewRename).map_err(io_error)?;
            hooks.at(InstallPoint::BeforeParentSync).map_err(io_error)?;
            sync_parent(&layout.output_path)?;
            hooks.at(InstallPoint::BeforeReadback).map_err(io_error)?;
            verify_snapshot(&layout.output_path, &journal.after, limits)?;
            sync_parent(&layout.output_path)?;
            hooks.at(InstallPoint::BeforeCleanup).map_err(io_error)?;
            if let Some(before) = &journal.before {
                remove_snapshot_tree(&layout.backup_path, before, limits)?;
            }
            sync_parent(&layout.output_path)?;
            Ok(())
        })();
        match work {
            Ok(()) => Ok(InstallObservation {
                outcome: InstallOutcome::New,
                synchronized: true,
                cleanup_pending: false,
                recovery: Some(layout.journal),
                error: None,
            }),
            Err(error) => Ok(InstallObservation {
                outcome: if moved {
                    InstallOutcome::Uncertain
                } else {
                    InstallOutcome::Old
                },
                synchronized: false,
                cleanup_pending: true,
                recovery: Some(layout.journal),
                error: Some(error.to_string()),
            }),
        }
    }
    /// Recovery never overwrites a divergent output. Observe is read-only;
    /// finishing/restoring are explicit host-authorized actions.
    pub fn recover(
        &self,
        output: &str,
        action: RecoveryAction,
        limits: &Limits,
    ) -> Result<InstallObservation> {
        let retained = self
            .custody
            .lock()
            .map_err(|_| Error::limit("poisoned installation custody"))?;
        let custody = retained
            .get(output)
            .or_else(|| retained.values().next())
            .map(|lease| lease.ledger().clone())
            .unwrap_or_else(|| regen_core::ByteLedger::new(limits.spool_bytes));
        drop(retained);
        self.recover_shared(output, action, limits, &custody)
    }
    /// Re-admit retained layout bytes when reopening/restarting recovery, using
    /// the same explicitly selected scope as other composed owners.
    pub fn recover_shared(
        &self,
        output: &str,
        action: RecoveryAction,
        limits: &Limits,
        custody: &regen_core::ByteLedger,
    ) -> Result<InstallObservation> {
        if self
            .custody
            .lock()
            .map_err(|_| Error::limit("poisoned installation custody"))?
            .values()
            .any(|lease| !lease.ledger().same_scope(custody))
        {
            return Err(Error::invalid(
                "custody_scope",
                "unresolved installation belongs to another ledger",
            ));
        }
        // Failed admission has no effects. Once admitted, all recovery effects
        // only move or remove charged bytes; errors retain the lease for an
        // explicit corrected action. Abandoning its last owner still poisons.
        self.recover_in_scope(output, action, limits, custody)
    }
    fn recover_in_scope(
        &self,
        output: &str,
        action: RecoveryAction,
        limits: &Limits,
        custody: &regen_core::ByteLedger,
    ) -> Result<InstallObservation> {
        limits.validate()?;
        let layout = self.layout(output)?;
        let bytes = self.capture(
            &layout.journal,
            limits.report_bytes.min(limits.memory_bytes / 16),
        )?;
        let journal = decode_journal(&bytes, limits)?;
        if journal.format != "regen.installation/2"
            || journal.phase != "prepared"
            || journal.output != layout.output
            || journal.stage != layout.stage
            || journal.backup != layout.backup
        {
            return Err(Error::invalid(
                "recovery_binding",
                "journal layout or fixed phase mismatch",
            ));
        }
        validate_entries(&journal.after, limits)?;
        if let Some(old) = &journal.before {
            validate_entries(old, limits)?;
        }
        let current = snapshot_optional(&layout.output_path, limits)?;
        let matches_new = current
            .as_ref()
            .is_some_and(|v| entries_equal(v, &journal.after));
        let matches_old = match (&current, &journal.before) {
            (None, None) => true,
            (Some(a), Some(b)) => entries_equal(a, b),
            _ => false,
        };
        let mut retained = self
            .custody
            .lock()
            .map_err(|_| Error::limit("poisoned installation custody"))?;
        if !retained.contains_key(output) {
            let mut owned_bytes = bytes.len() as u64;
            for path in [&layout.stage_path, &layout.backup_path] {
                if let Some(entries) = snapshot_optional(path, limits)? {
                    for entry in entries {
                        owned_bytes = owned_bytes
                            .checked_add(entry.bytes)
                            .ok_or_else(|| Error::limit("recovery custody"))?;
                    }
                }
            }
            // A renamed stage remains transient until durable Cleanup; an
            // unchanged old durable output is not a newly owned copy.
            if (matches_new || !matches_old)
                && let Some(entries) = &current
            {
                for entry in entries {
                    owned_bytes = owned_bytes
                        .checked_add(entry.bytes)
                        .ok_or_else(|| Error::limit("recovery custody"))?;
                }
            }
            if owned_bytes > limits.spool_bytes {
                return Err(Error::limit("recovery custody"));
            }
            let lease = custody.reserve(owned_bytes)?;
            retained.insert(output.into(), lease);
        }
        drop(retained);
        if action == RecoveryAction::Observe {
            return Ok(InstallObservation {
                outcome: if matches_new {
                    InstallOutcome::New
                } else if matches_old {
                    InstallOutcome::Old
                } else {
                    InstallOutcome::Uncertain
                },
                synchronized: false,
                cleanup_pending: true,
                recovery: Some(layout.journal),
                error: None,
            });
        }
        if action == RecoveryAction::RestoreOld {
            if !matches_old {
                if current.is_some() {
                    return Err(Error::invalid(
                        "recovery_conflict",
                        "refusing to overwrite present/divergent output",
                    ));
                }
                let old = journal
                    .before
                    .as_ref()
                    .ok_or_else(|| Error::invalid("recovery_old", "previous output was absent"))?;
                verify_snapshot(&layout.backup_path, old, limits)?;
                fs::rename(&layout.backup_path, &layout.output_path).map_err(io_error)?;
            }
        } else if action == RecoveryAction::FinishNew && !matches_new {
            if current.is_some() {
                return Err(Error::invalid(
                    "recovery_conflict",
                    "refusing to overwrite present/divergent output",
                ));
            }
            verify_snapshot(&layout.stage_path, &journal.after, limits)?;
            fs::rename(&layout.stage_path, &layout.output_path).map_err(io_error)?;
        } else if action == RecoveryAction::Cleanup && !matches_new && !matches_old {
            return Err(Error::invalid(
                "recovery_conflict",
                "cleanup requires an exact old or new output",
            ));
        }
        let desired_new = action == RecoveryAction::FinishNew
            || (action == RecoveryAction::Cleanup && matches_new);
        let sync_result = if layout.output_path.exists() {
            sync_tree(&layout.output_path, limits).and_then(|_| sync_parent(&layout.output_path))
        } else {
            sync_parent(&layout.output_path)
        };
        if let Err(e) = sync_result {
            return Ok(InstallObservation {
                outcome: InstallOutcome::Uncertain,
                synchronized: false,
                cleanup_pending: true,
                recovery: Some(layout.journal),
                error: Some(e.to_string()),
            });
        }
        if desired_new {
            verify_snapshot(&layout.output_path, &journal.after, limits)?;
        } else {
            let readback = snapshot_optional(&layout.output_path, limits)?;
            if !match (&readback, &journal.before) {
                (None, None) => true,
                (Some(a), Some(b)) => entries_equal(a, b),
                _ => false,
            } {
                return Err(Error::invalid(
                    "recovery_readback",
                    "old output readback mismatch",
                ));
            }
        }
        let mut journal_removed = false;
        let cleanup = (|| -> Result<()> {
            if layout.stage_path.exists() {
                remove_candidate_stage(&layout.stage_path, &journal.after, limits)?;
            }
            if layout.backup_path.exists() {
                let old = journal
                    .before
                    .as_ref()
                    .ok_or_else(|| Error::invalid("recovery_backup", "unexpected old backup"))?;
                remove_snapshot_tree(&layout.backup_path, old, limits)?;
            }
            if action == RecoveryAction::Cleanup {
                fs::remove_file(&layout.journal_path).map_err(io_error)?;
                journal_removed = true;
            }
            sync_parent(&layout.output_path)
        })();
        if journal_removed
            && cleanup.is_ok()
            && let Some(lease) = self
                .custody
                .lock()
                .map_err(|_| Error::limit("poisoned installation custody"))?
                .remove(output)
        {
            // Exact readback, cleanup and parent sync are the durable output
            // handoff: the installed tree is no longer transient custody.
            lease.release();
        }
        Ok(InstallObservation {
            outcome: if cleanup.is_err() {
                InstallOutcome::Uncertain
            } else if desired_new {
                InstallOutcome::New
            } else {
                InstallOutcome::Old
            },
            synchronized: cleanup.is_ok(),
            cleanup_pending: cleanup.is_err(),
            recovery: if journal_removed {
                None
            } else {
                Some(layout.journal)
            },
            error: cleanup.err().map(|e| {
                if journal_removed {
                    format!(
                        "recovery receipt removed but parent synchronization is unconfirmed: {e}"
                    )
                } else {
                    e.to_string()
                }
            }),
        })
    }
}

enum OpenedSource {
    File {
        file: std::sync::Mutex<File>,
        length: u64,
        modified: Option<std::time::SystemTime>,
    },
    Embedded(&'static [u8]),
}
pub struct OpenedReader {
    entries: BTreeMap<String, (ArtifactStorage, OpenedSource)>,
}
impl ArtifactReader for OpenedReader {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, regen_core::ReadError> {
        use regen_core::ReadError;
        use std::io::{Seek, SeekFrom};
        let (metadata, source) = self
            .entries
            .get(artifact.id.0)
            .ok_or(ReadError::UnknownHandle)?;
        if !metadata.matches(artifact) {
            return Err(ReadError::ChangedBytes);
        }
        if offset > artifact.bytes {
            return Err(ReadError::OutOfBounds);
        }
        let count = buffer.len().min((artifact.bytes - offset) as usize);
        match source {
            OpenedSource::Embedded(bytes) => {
                let bytes = bytes
                    .get(offset as usize..offset as usize + count)
                    .ok_or(ReadError::ChangedBytes)?;
                buffer[..count].copy_from_slice(bytes);
            }
            OpenedSource::File {
                file,
                length,
                modified,
            } => {
                let mut file = file.lock().map_err(|_| ReadError::Unavailable)?;
                let before = file.metadata().map_err(|_| ReadError::Unavailable)?;
                if !before.is_file()
                    || before.len() != *length
                    || before.modified().ok() != *modified
                {
                    return Err(ReadError::ChangedBytes);
                }
                file.seek(SeekFrom::Start(offset))
                    .map_err(|_| ReadError::Unavailable)?;
                file.read_exact(&mut buffer[..count])
                    .map_err(|_| ReadError::ChangedBytes)?;
                let after = file.metadata().map_err(|_| ReadError::Unavailable)?;
                if after.len() != *length || after.modified().ok() != *modified {
                    return Err(ReadError::ChangedBytes);
                }
            }
        }
        Ok(count)
    }
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstallOutcome {
    Old,
    New,
    Uncertain,
    /// The output already held exactly the accepted tree; nothing was written.
    Unchanged,
}
impl InstallOutcome {
    /// The output holds the accepted generation: newly installed or unchanged.
    pub fn holds_accepted(self) -> bool {
        matches!(self, Self::New | Self::Unchanged)
    }
}
#[derive(Debug, Serialize)]
pub struct InstallObservation {
    pub outcome: InstallOutcome,
    pub synchronized: bool,
    pub cleanup_pending: bool,
    pub recovery: Option<String>,
    pub error: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryAction {
    Observe,
    RestoreOld,
    FinishNew,
    Cleanup,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallPoint {
    AfterJournalCreate,
    BeforeStageFile,
    AfterStageSync,
    AfterOldRename,
    AfterNewRename,
    BeforeParentSync,
    BeforeReadback,
    BeforeCleanup,
}
pub trait InstallHooks {
    fn at(&self, point: InstallPoint) -> std::io::Result<()>;
}
pub struct NoFault;
impl InstallHooks for NoFault {
    fn at(&self, _: InstallPoint) -> std::io::Result<()> {
        Ok(())
    }
}
struct Layout {
    output: String,
    stage: String,
    backup: String,
    journal: String,
    output_path: PathBuf,
    stage_path: PathBuf,
    backup_path: PathBuf,
    journal_path: PathBuf,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum EntryKind {
    File,
    Directory,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileEntry {
    kind: EntryKind,
    path: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    artifact: Option<ArtifactStorage>,
    bytes: u64,
    sha256: String,
}
impl PartialEq for FileEntry {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.path == other.path
            && self.bytes == other.bytes
            && self.sha256 == other.sha256
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    format: String,
    output: String,
    stage: String,
    backup: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    before: Option<Vec<FileEntry>>,
    after: Vec<FileEntry>,
    phase: String,
}
fn io_error(e: std::io::Error) -> Error {
    Error::new(
        regen_core::contracts::Disposition::ProviderError,
        "host_io",
        e.to_string(),
    )
}
fn snapshot_optional(path: &Path, limits: &Limits) -> Result<Option<Vec<FileEntry>>> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(Some(snapshot(path, limits)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(e)),
    }
}
// Charge before growing retained collections. The conservative per-entry bound
// includes Vec growth, path/key copies, traversal storage and artifact metadata.
fn charge_tree_entry(storage: &mut u64, path: &str, limits: &Limits) -> Result<()> {
    if path.len() > 4096 {
        return Err(Error::limit("tree path bytes"));
    }
    *storage = storage
        .checked_add(8192 + path.len() as u64 * 16)
        .ok_or_else(|| Error::limit("tree metadata arithmetic"))?;
    if *storage > limits.memory_bytes / 8 {
        return Err(Error::limit("tree metadata storage"));
    }
    Ok(())
}
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
fn directory_entry(path: String) -> FileEntry {
    FileEntry {
        kind: EntryKind::Directory,
        path,
        artifact: None,
        bytes: 0,
        sha256: EMPTY_SHA256.into(),
    }
}
fn add_parent_directories(
    entries: &mut Vec<FileEntry>,
    storage: &mut u64,
    limits: &Limits,
) -> Result<()> {
    let files = entries.len();
    let mut directories = BTreeSet::new();
    for entry in entries.iter().take(files) {
        for (at, _) in entry.path.match_indices('/') {
            let directory = &entry.path[..at];
            if !directories.contains(directory) {
                charge_tree_entry(storage, directory, limits)?;
                if (files + directories.len()) as u64 >= limits.units {
                    return Err(Error::limit("installation tree entries"));
                }
                directories.insert(directory.to_owned());
            }
        }
    }
    entries.extend(directories.into_iter().map(directory_entry));
    Ok(())
}
fn snapshot(root: &Path, limits: &Limits) -> Result<Vec<FileEntry>> {
    if !fs::symlink_metadata(root).map_err(io_error)?.is_dir() {
        return Err(Error::invalid(
            "output_type",
            "output must be a real directory",
        ));
    }
    if (root.as_os_str().len() as u64)
        .saturating_mul(4)
        .saturating_add(8192)
        > limits.memory_bytes / 8
    {
        return Err(Error::limit("tree traversal storage"));
    }
    let buffer_len = usize::try_from((limits.memory_bytes / 16).min(65_536))
        .map_err(|_| Error::limit("readback buffer"))?;
    if buffer_len == 0 {
        return Err(Error::limit("readback buffer"));
    }
    let mut buffer = vec![0u8; buffer_len];
    let mut stack = vec![(String::new(), 0u64)];
    let mut result = Vec::new();
    let mut total = 0u64;
    let mut count = 0u64;
    let mut files = 0u64;
    let mut storage = 0u64;
    while let Some((prefix, depth)) = stack.pop() {
        if depth > limits.depth {
            return Err(Error::limit("installed directory depth"));
        }
        for entry in fs::read_dir(root.join(&prefix)).map_err(io_error)? {
            count = count
                .checked_add(1)
                .ok_or_else(|| Error::limit("tree entry count"))?;
            if count > limits.units {
                return Err(Error::limit("installed directory entries"));
            }
            let entry = entry.map_err(io_error)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| Error::invalid("output_name", "non-UTF8 installed name"))?;
            let path_len = prefix
                .len()
                .checked_add(name.len())
                .and_then(|n| n.checked_add(1))
                .ok_or_else(|| Error::limit("tree path arithmetic"))?;
            if path_len > 4097 {
                return Err(Error::limit("installed path length"));
            }
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            charge_tree_entry(&mut storage, &relative, limits)?;
            if !portable_path(&relative) {
                return Err(Error::invalid("output_name", "nonportable installed name"));
            }
            let metadata = fs::symlink_metadata(entry.path()).map_err(io_error)?;
            if metadata.file_type().is_symlink() {
                return Err(Error::invalid(
                    "symlink",
                    "installed tree contains a symlink",
                ));
            }
            if metadata.is_dir() {
                if depth >= limits.depth {
                    return Err(Error::limit("installed directory depth"));
                }
                stack.push((relative.clone(), depth + 1));
                result.push(directory_entry(relative));
            } else if metadata.is_file() {
                files += 1;
                if files > limits.outputs {
                    return Err(Error::limit("installed file count"));
                }
                total = total
                    .checked_add(metadata.len())
                    .ok_or_else(|| Error::limit("installed file sum"))?;
                if total > limits.output_bytes || metadata.len() > limits.stream_bytes {
                    return Err(Error::limit("installed file bytes"));
                }
                let mut file = File::open(entry.path()).map_err(io_error)?;
                let opened = file.metadata().map_err(io_error)?;
                if !opened.is_file()
                    || opened.len() != metadata.len()
                    || opened.modified().ok() != metadata.modified().ok()
                {
                    return Err(Error::invalid(
                        "changed_output",
                        "installed file changed before readback",
                    ));
                }
                let mut hash = regen_core::StreamHasher::new();
                let mut length = 0u64;
                loop {
                    let n = file.read(&mut buffer).map_err(io_error)?;
                    if n == 0 {
                        break;
                    }
                    length = length
                        .checked_add(n as u64)
                        .ok_or_else(|| Error::limit("readback length"))?;
                    if length > metadata.len() {
                        return Err(Error::invalid("changed_output", "installed file grew"));
                    }
                    hash.update(&buffer[..n]);
                }
                let after = file.metadata().map_err(io_error)?;
                if length != metadata.len()
                    || after.len() != length
                    || after.modified().ok() != opened.modified().ok()
                {
                    return Err(Error::invalid(
                        "changed_output",
                        "installed file changed during readback",
                    ));
                }
                result.push(FileEntry {
                    kind: EntryKind::File,
                    path: relative,
                    artifact: None,
                    bytes: length,
                    sha256: hash.finish(),
                });
            } else {
                return Err(Error::invalid(
                    "output_type",
                    "special files are not admitted",
                ));
            }
        }
    }
    result.sort_by(|a, b| a.path.cmp(&b.path));
    validate_entries(&result, limits)?;
    Ok(result)
}
fn entries_equal(a: &[FileEntry], b: &[FileEntry]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a == b)
}
fn validate_entries(entries: &[FileEntry], limits: &Limits) -> Result<()> {
    if entries.len() as u64 > limits.units {
        return Err(Error::limit("recovery tree count"));
    }
    let mut names = BTreeMap::new();
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut storage = 0u64;
    let mut previous: Option<&str> = None;
    for e in entries {
        charge_tree_entry(&mut storage, &e.path, limits)?;
        if previous.is_some_and(|p| p >= e.path.as_str()) {
            return Err(Error::invalid(
                "recovery_inventory",
                "tree entries must be uniquely sorted",
            ));
        }
        previous = Some(&e.path);
        if names.insert(destination_key(&e.path)?, e).is_some() {
            return Err(Error::invalid(
                "target_collision",
                "case-insensitive tree collision",
            ));
        }
        let depth = e.path.bytes().filter(|b| *b == b'/').count() as u64
            + u64::from(e.kind == EntryKind::Directory);
        if depth > limits.depth {
            return Err(Error::limit("recovery tree depth"));
        }
        if e.kind == EntryKind::Directory {
            if e.artifact.is_some() || e.bytes != 0 || e.sha256 != EMPTY_SHA256 {
                return Err(Error::invalid(
                    "recovery_directory",
                    "invalid directory identity",
                ));
            }
        } else {
            files += 1;
            if files > limits.outputs {
                return Err(Error::limit("recovery file count"));
            }
            if !regen_core::valid_digest(&e.sha256) || e.bytes > limits.stream_bytes {
                return Err(Error::invalid("recovery_inventory", "invalid file binding"));
            }
            bytes = bytes
                .checked_add(e.bytes)
                .ok_or_else(|| Error::limit("recovery inventory bytes"))?;
            if let Some(a) = &e.artifact {
                a.validate()?;
                if a.len() != e.bytes || a.digest() != e.sha256 {
                    return Err(Error::invalid(
                        "recovery_artifact",
                        "recovery metadata differs from file binding",
                    ));
                }
            }
        }
    }
    for (key, e) in &names {
        for (at, _) in key.match_indices('/') {
            let parent = names.get(&key[..at]).ok_or_else(|| {
                Error::invalid("recovery_directory", "missing parent directory identity")
            })?;
            if parent.kind != EntryKind::Directory || parent.path.as_str() != &e.path[..at] {
                return Err(Error::invalid(
                    "recovery_directory",
                    "file/directory or parent spelling conflict",
                ));
            }
        }
    }
    if bytes > limits.output_bytes {
        return Err(Error::limit("recovery output bytes"));
    }
    Ok(())
}
fn verify_snapshot(root: &Path, expected: &[FileEntry], limits: &Limits) -> Result<()> {
    if !entries_equal(&snapshot(root, limits)?, expected) {
        return Err(Error::invalid(
            "inventory_readback",
            "installed tree does not match the complete inventory",
        ));
    }
    Ok(())
}
fn sync_parent(path: &Path) -> Result<()> {
    sync_directory(
        path.parent()
            .ok_or_else(|| Error::invalid("parent", "missing directory parent"))?,
    )
    .map_err(io_error)
}
fn sync_tree(root: &Path, limits: &Limits) -> Result<()> {
    // The bounded complete snapshot is also the traversal plan. Never perform a
    // second unconstrained directory enumeration just to find directories.
    sync_entries(root, &snapshot(root, limits)?)
}
fn sync_entries(root: &Path, entries: &[FileEntry]) -> Result<()> {
    for entry in entries.iter().filter(|e| e.kind == EntryKind::File) {
        sync_file(&root.join(&entry.path)).map_err(io_error)?;
    }
    for entry in entries
        .iter()
        .rev()
        .filter(|e| e.kind == EntryKind::Directory)
    {
        sync_directory(&root.join(&entry.path)).map_err(io_error)?;
    }
    sync_directory(root).map_err(io_error)
}
fn write_journal(path: &Path, bytes: &[u8], hooks: &dyn InstallHooks) -> Result<()> {
    // Immutable initial metadata always binds both possible complete trees.
    // No in-place phase update can destroy the recovery inventory.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error)?;
    hooks
        .at(InstallPoint::AfterJournalCreate)
        .map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    file.sync_all().map_err(io_error)?;
    sync_parent(path)
}
fn remove_snapshot_tree(root: &Path, expected: &[FileEntry], limits: &Limits) -> Result<()> {
    verify_snapshot(root, expected, limits)?;
    fs::remove_dir_all(root).map_err(io_error)
}
fn remove_candidate_stage(root: &Path, expected: &[FileEntry], limits: &Limits) -> Result<()> {
    // A shorter file is not proof of a candidate-owned partial write. Only the
    // exact complete tree is authorized for deletion; unresolved partial stages
    // remain explicit conflicts, including directories absent from the journal.
    if !entries_equal(&snapshot(root, limits)?, expected) {
        return Err(Error::invalid(
            "stage_conflict",
            "staged tree identity is unresolved; refusing to delete divergent or partial content",
        ));
    }
    fs::remove_dir_all(root).map_err(io_error)
}

// This is a bounded metadata scan, not a format-provider value parser. It
// retains no JSON tree. Charge tokens and decoded strings before the second,
// typed pass can allocate journals, arrays or owned strings. Derived metadata
// decoders reject duplicate, unknown and missing fields at every object level.
struct MetadataBudget {
    remaining: u64,
    units: u64,
    maximum_units: u64,
    maximum_depth: u64,
    exceeded: bool,
}
impl MetadataBudget {
    fn charge<E: serde::de::Error>(&mut self, bytes: u64) -> std::result::Result<(), E> {
        let Some(remaining) = self.remaining.checked_sub(bytes) else {
            self.exceeded = true;
            return Err(E::custom("recovery metadata storage limit"));
        };
        self.remaining = remaining;
        Ok(())
    }
}
struct MetadataSeed<'a> {
    budget: &'a mut MetadataBudget,
    depth: u64,
}
impl<'de> DeserializeSeed<'de> for MetadataSeed<'_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<(), D::Error> {
        if self.depth > self.budget.maximum_depth {
            self.budget.exceeded = true;
            return Err(<D::Error as serde::de::Error>::custom(
                "recovery metadata depth limit",
            ));
        }
        // The selected maximum is at most one million, so checking before the
        // increment also excludes arithmetic overflow without an untyped error.
        if self.budget.units >= self.budget.maximum_units {
            self.budget.exceeded = true;
            return Err(<D::Error as serde::de::Error>::custom(
                "recovery metadata unit limit",
            ));
        }
        self.budget.units += 1;
        self.budget.charge::<D::Error>(256)?;
        deserializer.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for MetadataSeed<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("bounded installation metadata")
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> std::result::Result<(), E> {
        Ok(())
    }
    fn visit_str<E: serde::de::Error>(self, value: &str) -> std::result::Result<(), E> {
        self.budget.charge::<E>(
            (value.len() as u64)
                .checked_mul(4)
                .ok_or_else(|| E::custom("recovery string length overflow"))?,
        )
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> std::result::Result<(), A::Error> {
        // Only the root's before/after inventories are arrays. In particular,
        // reject serde's positional-array representation of metadata structs.
        if self.depth != 1 {
            return Err(<A::Error as serde::de::Error>::custom(
                "recovery arrays are only valid for root inventories",
            ));
        }
        while sequence
            .next_element_seed(MetadataSeed {
                budget: &mut *self.budget,
                depth: self.depth + 1,
            })?
            .is_some()
        {}
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<(), A::Error> {
        while map
            .next_key_seed(MetadataSeed {
                budget: &mut *self.budget,
                depth: self.depth + 1,
            })?
            .is_some()
        {
            map.next_value_seed(MetadataSeed {
                budget: &mut *self.budget,
                depth: self.depth + 1,
            })?;
        }
        Ok(())
    }
}
fn preflight_journal(bytes: &[u8], limits: &Limits) -> Result<()> {
    if bytes.len() as u64 > limits.report_bytes.min(limits.memory_bytes / 16) {
        return Err(Error::limit("recovery metadata source storage"));
    }
    let mut budget = MetadataBudget {
        remaining: limits.memory_bytes / 4,
        units: 0,
        maximum_units: limits.units,
        maximum_depth: limits.depth,
        exceeded: false,
    };
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let scan = MetadataSeed {
        budget: &mut budget,
        depth: 0,
    }
    .deserialize(&mut decoder);
    scan.map_err(|e| {
        if budget.exceeded {
            Error::limit("recovery metadata storage, depth or units")
        } else {
            Error::invalid("recovery_metadata", e.to_string())
        }
    })?;
    decoder
        .end()
        .map_err(|e| Error::invalid("recovery_metadata", e.to_string()))
}
fn decode_journal(bytes: &[u8], limits: &Limits) -> Result<Journal> {
    preflight_journal(bytes, limits)?;
    serde_json::from_slice(bytes).map_err(|e| Error::invalid("recovery_metadata", e.to_string()))
}

#[cfg(unix)]
#[test]
fn launcher_links_observe_the_final_file() -> std::result::Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::symlink;

    let dir = std::env::temp_dir().join(format!("regen-launcher-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let real = dir.join("version-2");
    fs::write(&real, b"installed package")?;
    symlink(&real, dir.join("direct"))?;
    symlink("version-2", dir.join("relative"))?;
    symlink("relative", dir.join("chain"))?;
    symlink("missing", dir.join("dangling"))?;
    let expected = real.canonicalize()?;
    for name in ["direct", "relative", "chain"] {
        assert_eq!(resolve_executable(Ok(dir.join(name)))?, expected);
    }
    let error = resolve_executable(Ok(dir.join("dangling")))
        .err()
        .ok_or("dangling launcher was accepted")?;
    assert_eq!(error.code, "application_identity");
    assert!(error.message.contains("program's own location"));
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn observing_the_running_package_respects_the_callers_byte_limit() {
    assert!(matches!(
        observe_running_package(0),
        Err(error) if error.disposition == regen_core::contracts::Disposition::LimitExceeded
    ));
}
