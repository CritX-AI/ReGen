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
    site_accounting::{self as accounting, admit_count},
};
use serde::{
    Deserialize, Serialize,
    de::{DeserializeSeed, MapAccess, SeqAccess, Visitor},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{BufWriter, Read, Write},
    path::{Component, Path, PathBuf},
};
mod copies;
mod inputs;
mod moves;
mod pages;
use copies::Identity;
pub(crate) use copies::Identity as FileIdentity;
pub use copies::{CopyReport, CopyStage, InstalledCopy, ReuseMethod, trusts_file_identity};
pub use inputs::{InputIndex, InputSignature};
pub use pages::PageStaging;
use regen_core::{Cancellation, CopyBinding, NeverCancel};

fn quantity(
    path: &str,
    phase: &str,
    name: &str,
    observed: u64,
    allowed: u64,
    remedy: &str,
) -> Error {
    Error::limit(format!(
        "{path}: {phase}: {name}: observed {observed}, allowed {allowed}; {remedy}"
    ))
}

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
    HostRoot::authorize(parent)?.observe_package(name, maximum, &NeverCancel)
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
    let largest = regen_core::capacity::SiteCapacity::LARGEST.limits();
    admit_count(
        "generated destinations",
        destinations.len() as u64,
        &largest,
        |limits| limits.outputs,
    )?;
    let mut names = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for (id, path) in destinations {
        if !regen_core::valid_id(id) || !ids.insert(id) {
            return Err(Error::invalid(
                "destination",
                "invalid or duplicate destination artifact",
            ));
        }
        if let Some(first) = names.insert(destination_key(path)?, path) {
            return Err(Error::invalid(
                "target_collision",
                format!("case-insensitive target destination collision: {first} and {path}"),
            ));
        }
    }
    for (key, path) in &names {
        for (at, _) in key.match_indices('/') {
            if let Some(first) = names.get(&key[..at]) {
                return Err(Error::invalid(
                    "target_collision",
                    format!("file/directory target collision: {first} and {path}"),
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
fn validate_physical_path(relative: &str, native_source: bool) -> Result<()> {
    if relative.is_empty()
        || relative.len() as u64 > accounting::MAX_PATH_BYTES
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
        if !native_source {
            reject_reserved_name(part)?;
        }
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
    #[cfg(unix)]
    let status_changed = {
        use std::os::unix::fs::MetadataExt;
        (original.ctime(), original.ctime_nsec()) != (current.ctime(), current.ctime_nsec())
    };
    #[cfg(not(unix))]
    let status_changed = false;
    let change = if replaced || !current.is_file() {
        "was replaced"
    } else if current.len() > original.len() {
        "grew"
    } else if status_changed
        || current.len() != original.len()
        || current.modified().ok() != original.modified().ok()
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

#[derive(Clone, Copy)]
enum CaptureLength {
    AtMost(u64),
    #[cfg(feature = "json")]
    Exact(u64),
}

fn require_exact_source(metadata: &fs::Metadata, length: u64) -> Result<()> {
    if !metadata.is_file() || metadata.len() != length {
        return Err(Error::invalid(
            "source_type",
            "experiment input must be an exact-length regular file",
        ));
    }
    Ok(())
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
    /// Open a regular file beneath this root without following links.
    /// # Errors
    /// Refuses non-relative paths, links, special files and inaccessible components.
    pub fn open_regular_no_follow(&self, relative: &Path) -> Result<File> {
        let name = relative
            .to_str()
            .ok_or_else(|| Error::invalid("host_path", "expected a UTF-8 relative path"))?;
        #[cfg(windows)]
        let native = name.replace('\\', "/");
        #[cfg(windows)]
        let name = native.as_str();
        validate_physical_path(name, cfg!(unix))?;
        #[cfg(unix)]
        let file = {
            use rustix::fs::{Mode, OFlags, open, openat};
            let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            let mut fd = open(&self.root, flags | OFlags::DIRECTORY, Mode::empty())
                .map_err(|error| io_error(error.into()))?;
            let mut parts = name.split('/').peekable();
            while let Some(part) = parts.next() {
                let flags = if parts.peek().is_some() {
                    flags | OFlags::DIRECTORY
                } else {
                    flags
                };
                fd = openat(&fd, part, flags, Mode::empty())
                    .map_err(|error| io_error(error.into()))?;
            }
            File::from(fd)
        };
        #[cfg(not(unix))]
        let file = {
            let path = self.resolve(name, false)?;
            let observed = fs::symlink_metadata(&path).map_err(io_error)?;
            if !observed.is_file() {
                return Err(Error::invalid("host_type", "expected a regular file"));
            }
            let mut options = File::options();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
            }
            let file = options.open(path).map_err(io_error)?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if file.metadata().map_err(io_error)?.file_attributes() & 0x400 != 0 {
                    return Err(Error::invalid(
                        "symlink",
                        "host paths may not traverse reparse points",
                    ));
                }
            }
            check_source(
                name,
                &observed,
                &file.metadata().map_err(io_error)?,
                "while opening",
            )?;
            file
        };
        if !file.metadata().map_err(io_error)?.is_file() {
            return Err(Error::invalid("host_type", "expected a regular file"));
        }
        Ok(file)
    }
    /// Recheck a streamed source against the metadata from its initial open.
    ///
    /// # Errors
    /// Refuses a source whose path, opened identity or metadata changed.
    pub fn verify_read(&self, relative: &Path, file: &File, original: &fs::Metadata) -> Result<()> {
        let name = relative
            .to_str()
            .ok_or_else(|| Error::invalid("host_path", "expected a UTF-8 relative path"))?;
        check_source(
            name,
            original,
            &file.metadata().map_err(io_error)?,
            "during capture",
        )?;
        let current = self.open_regular_no_follow(relative).map_err(|error| {
            crate::changed_source(
                name,
                format_args!("became unavailable during capture: {error}"),
            )
        })?;
        check_source(
            name,
            original,
            &current.metadata().map_err(io_error)?,
            "during capture",
        )
    }
    fn resolve(&self, relative: &str, missing: bool) -> Result<PathBuf> {
        self.resolve_path(relative, missing, false)
    }

    fn resolve_path(&self, relative: &str, missing: bool, native_source: bool) -> Result<PathBuf> {
        validate_physical_path(relative, native_source)?;
        let mut path = self.root.clone();
        let mut absent = false;
        for component in Path::new(relative).components() {
            let Component::Normal(name) = component else {
                return Err(Error::invalid("host_path", "non-normal component"));
            };
            path.push(name);
            if !absent {
                match fs::symlink_metadata(&path) {
                    #[cfg(windows)]
                    Ok(m)
                        if std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0 =>
                    {
                        return Err(Error::invalid(
                            "symlink",
                            "host paths may not traverse reparse points",
                        ));
                    }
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
        // Unix sources can use device spellings that remain reserved for portable outputs.
        self.resolve_path(relative, true, true)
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
        self.with_captured_file(
            relative,
            CaptureLength::AtMost(maximum),
            File::options().read(true),
            |file, length| {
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
            },
        )
    }
    /// Stream package bytes under the same root custody checks as capture.
    /// This observes a file, not the actual loaded image or authenticated custody.
    ///
    /// # Errors
    /// Refuses cancellation, changed or oversized sources and filesystem errors.
    pub fn observe_package(
        &self,
        relative: &str,
        maximum: u64,
        cancel: &dyn Cancellation,
    ) -> Result<crate::PackageIdentity> {
        crate::check_cancel(cancel)?;
        self.with_captured_file(
            relative,
            CaptureLength::AtMost(maximum),
            File::options().read(true),
            |file, length| {
                crate::PackageIdentity::from_named_reader(file, length, maximum, cancel, relative)
            },
        )
    }
    fn with_captured_file<T>(
        &self,
        relative: &str,
        length: CaptureLength,
        options: &OpenOptions,
        read: impl FnOnce(&mut File, u64) -> Result<T>,
    ) -> Result<T> {
        let path = self.resolve_path(relative, false, cfg!(unix))?;
        // A static FIFO must be rejected before open: opening it to inspect its
        // descriptor metadata can block forever. Concurrent replacement remains
        // outside the exclusive-root contract described above.
        let observed = fs::symlink_metadata(&path).map_err(io_error)?;
        match length {
            #[cfg(feature = "json")]
            CaptureLength::Exact(expected) => require_exact_source(&observed, expected)?,
            CaptureLength::AtMost(maximum) => {
                if !observed.is_file() {
                    return Err(Error::invalid(
                        "host_type",
                        "capture requires a regular file",
                    ));
                }
                if observed.len() > maximum {
                    return Err(quantity(
                        relative,
                        "input capture",
                        "host capture length",
                        observed.len(),
                        maximum,
                        "reduce the input file size",
                    ));
                }
            }
        }
        let mut file = options.open(&path).map_err(io_error)?;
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
            fs::symlink_metadata(self.resolve_path(relative, false, cfg!(unix))?)
                .map_err(io_error)?;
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
    /// Verify the supplied inventory against explicit root-relative sources,
    /// opening and hashing one file at a time.
    ///
    /// # Errors
    /// Refuses malformed inventories, missing or extra bindings, changed files,
    /// and bytes that do not match an inventory entry.
    #[cfg(feature = "json")]
    pub fn verify_inventory(
        &self,
        bytes: &[u8],
        sources: &BTreeMap<String, String>,
        limits: &Limits,
    ) -> Result<crate::InventoryVerification> {
        let verified = crate::verify_inventory_with(bytes, limits, |artifact, buffer| {
            let path = sources.get(artifact.id.0).ok_or_else(|| {
                Error::missing(format!(
                    "no explicit experiment source for {}",
                    artifact.id.0
                ))
            })?;
            self.with_captured_file(
                path,
                CaptureLength::Exact(artifact.bytes),
                File::options().read(true),
                |file, length| {
                    let digest = copies::stream(
                        file,
                        &mut std::io::sink(),
                        buffer,
                        length,
                        path,
                        &NeverCancel,
                    )?;
                    if digest != artifact.sha256.0 {
                        return Err(crate::inventory_digest_error());
                    }
                    Ok(())
                },
            )
        })?;
        if sources.len() != verified.artifacts.len() {
            return Err(Error::invalid(
                "undeclared_source",
                "source map contains an undeclared experiment artifact",
            ));
        }
        Ok(verified)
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
        let mut metadata = 0u64;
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
            let count = entries.len() as u64 + 1;
            metadata = metadata.saturating_add(accounting::snapshot_entry_charge(
                size_of::<(String, ArtifactStorage, OpenedSource)>() as u64,
                accounting::artifact_strings(artifact) + artifact.id.0.len() as u64,
            ));
            for (name, observed, allowed) in [
                ("input_resource_bytes", total, limits.input_resource_bytes),
                (
                    "artifacts + resources",
                    count,
                    limits.artifacts.saturating_add(limits.resources),
                ),
                ("stream_bytes", artifact.bytes, limits.stream_bytes),
                (
                    "input inventory memory bytes",
                    metadata,
                    accounting::snapshot_share(limits),
                ),
            ] {
                if observed > allowed {
                    return Err(quantity(
                        artifact.id.0,
                        "parsed input admission",
                        name,
                        observed,
                        allowed,
                        "reduce the parsed input set",
                    ));
                }
            }
            let opened = if let Some(relative) = sources.get(artifact.id.0) {
                let path = self.resolve(relative, false)?;
                let observed = fs::symlink_metadata(&path).map_err(io_error)?;
                require_exact_source(&observed, artifact.bytes)?;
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
            } else if embedded_inputs
                && artifact.sha256.0 == regen_core::CommonContract::V2.digest()
            {
                OpenedSource::Embedded(regen_core::COMMON_SCHEMA_V2_BYTES)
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
        if output
            .split('/')
            .next()
            .is_some_and(|part| part.eq_ignore_ascii_case(".regen"))
        {
            return Err(Error::invalid("output", "choose an output outside .regen"));
        }
        if output.split('/').any(|part| {
            let part = part.to_ascii_lowercase();
            [".regen-stage-", ".regen-old-", ".regen-recovery-"]
                .iter()
                .any(|prefix| part.starts_with(prefix))
        }) {
            return Err(Error::invalid(
                "output",
                "choose an output outside ReGen staging and recovery paths",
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
        if output
            .split('/')
            .any(|part| part.eq_ignore_ascii_case(".copies.lock"))
            || [".copies", ".copies.lock", ".pages"]
                .iter()
                .any(|suffix| name.to_ascii_lowercase().ends_with(suffix))
        {
            return Err(Error::invalid(
                "output",
                "choose an output name not ending in .copies, .copies.lock or .pages",
            ));
        }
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
        self.install_combined(
            Install {
                generation,
                destinations,
                output,
                limits,
                hooks,
                staged: None,
                previous: &[],
                cancel: &NeverCancel,
                verify_source: None,
            },
            None,
        )
    }

    /// Convert into a buffered private file and install the single destination under the output lock.
    /// The file is limited by the output filesystem, not the evaluator's byte spool.
    /// A successful install closes its recovery journal after verifying the installed bytes.
    ///
    /// # Errors
    /// An inner error is the converter's refusal; an outer error is a host admission or staging
    /// failure. Once publication starts, its observation records any failure and recovery state.
    pub fn install_stream(
        &self,
        output: &str,
        destination: &str,
        limits: &Limits,
        hooks: &dyn InstallHooks,
        cancel: &dyn Cancellation,
        convert: impl FnOnce(&mut dyn Write) -> Result<()>,
    ) -> Result<Result<(InstallObservation, String, u64)>> {
        self.install_stream_with_space(
            output,
            destination,
            limits,
            (hooks, cancel, true),
            convert,
            copies::stream_available,
        )
    }

    /// Stage an already converted tree directly in its journaled installation directory.
    /// No working directory is needed while a tree reader or SQL sorter is still running.
    /// A successful install closes its recovery journal after verifying the installed bytes.
    ///
    /// # Errors
    /// Refuses an invalid destination, insufficient space, cancellation or an unavailable installation.
    pub fn install_converted(
        &self,
        output: &str,
        destination: &str,
        bytes: &[u8],
        limits: &Limits,
        hooks: &dyn InstallHooks,
        cancel: &dyn Cancellation,
    ) -> Result<Result<(InstallObservation, String, u64)>> {
        self.install_converted_with_space(
            output,
            destination,
            bytes,
            limits,
            (hooks, cancel),
            copies::stream_available,
        )
    }

    fn install_converted_with_space(
        &self,
        output: &str,
        destination: &str,
        bytes: &[u8],
        limits: &Limits,
        (hooks, cancel): (&dyn InstallHooks, &dyn Cancellation),
        available: SpaceQuery,
    ) -> Result<Result<(InstallObservation, String, u64)>> {
        limits.validate()?;
        destination_key(destination)?;
        let layout = self.layout(output)?;
        let _lock = self.existing_copy_lock(&layout)?;
        layout.require_clear()?;
        let space = StreamSpace::for_output(&layout, available)?;
        let length = bytes.len() as u64;
        let binding = CopyBinding::new(
            destination.into(),
            length,
            regen_core::sha256(bytes),
            destination.into(),
        )?;
        StreamCandidate {
            body: StreamBody::Converted(bytes),
            binding: &binding,
            limits,
            hooks,
            cancel,
            space,
            clean: true,
        }
        .install(self, &layout)
    }

    fn install_stream_with_space(
        &self,
        output: &str,
        destination: &str,
        limits: &Limits,
        (hooks, cancel, clean): (&dyn InstallHooks, &dyn Cancellation, bool),
        convert: impl FnOnce(&mut dyn Write) -> Result<()>,
        available: SpaceQuery,
    ) -> Result<Result<(InstallObservation, String, u64)>> {
        if let Err(error) = crate::check_cancel(cancel) {
            return Ok(Err(error));
        }
        limits.validate()?;
        destination_key(destination)?;
        let layout = self.layout(output)?;
        layout.require_clear()?;
        let space = StreamSpace::for_output(&layout, available)?;
        space.check(1)?;
        let workspace = self.stage_copies(output, limits)?;
        layout.require_clear()?;
        let slot = workspace.slot(0);
        let file = File::create_new(&slot).map_err(|e| space.io_error(&e, 1))?;
        let work = (|| {
            let (length, digest) = match space.convert(&file, limits, cancel, convert)? {
                Ok(product) => product,
                Err(error) => return Ok(Err(error)),
            };
            // Windows can deny the stage directory rename while a child is open.
            // Close the synced writer before sampling its final last-write time.
            let file = (!cfg!(windows)).then_some(file);
            let metadata = stream_metadata(&slot, file.as_ref())?;
            if !metadata.is_file() || metadata.len() != length {
                return Err(crate::changed_source(destination, "changed during staging"));
            }
            // This binding is only for installation of bytes, not a provider artifact.
            let binding = CopyBinding::new(destination.into(), length, digest, destination.into())?;
            StreamCandidate {
                body: StreamBody::Staged(&slot, file.as_ref(), &metadata),
                binding: &binding,
                limits,
                hooks,
                cancel,
                space,
                clean,
            }
            .install(self, &layout)
        })();
        match fs::remove_file(slot) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(io_error(error)),
        }
        work
    }

    fn finish_verified(&self, layout: &Layout) -> Result<()> {
        let mut custody = self
            .custody
            .lock()
            .map_err(|e| Error::limit(format!("poisoned installation custody: {e}")))?;
        fs::remove_file(&layout.journal_path).map_err(io_error)?;
        sync_parent(&layout.output_path).map_err(|e| {
            Error::invalid(
                "receipt_removed",
                format!("recovery receipt removed but parent synchronization is unconfirmed: {e}"),
            )
        })?;
        if let Some(lease) = custody.remove(&layout.output) {
            lease.release();
        }
        Ok(())
    }

    fn install_combined(
        &self,
        request: Install<'_>,
        report: Option<&mut CopyReport>,
    ) -> Result<InstallObservation> {
        let Install {
            generation,
            output,
            limits,
            staged,
            previous,
            cancel,
            ..
        } = request;
        crate::check_cancel(cancel)?;
        limits.validate()?;
        let copies = staged.map_or(&[][..], CopyStage::bindings);
        admit_count(
            "generated destinations",
            request.destinations.len() as u64,
            limits,
            |candidate| candidate.outputs,
        )?;
        admit_count(
            "copied files",
            staged.map_or(0, CopyStage::copy_count).max(previous.len()) as u64,
            limits,
            accounting::copy_count,
        )?;
        admit_installed_files(
            (request.destinations.len() + copies.len()).max(previous.len()) as u64,
            limits,
        )?;
        let layout = self.install_layout(output, generation)?;
        let _copy_lock = if staged.is_none() {
            self.existing_copy_lock(&layout)?
        } else {
            None
        };
        let (after, total) = request.entries(copies)?;
        let old_copies = request.previous_index()?;
        let before = snapshot_optional(&layout.output_path, limits, &old_copies, cancel)
            .map_err(|e| existing_output_limit(e, output))?;
        // The previous output already holds exactly the accepted tree (every
        // path, length and digest just read back): no stage, swap or rewrite.
        if let Some(tree) = before.as_ref().filter(|old| entries_equal(old, &after)) {
            if let Some(verify_source) = request.verify_source {
                verify_source()?;
            }
            sync_except(&layout.output_path, tree, |e| {
                old_copies.pages.contains_key(e.path.as_str())
                    || old_copies
                        .trusted
                        .get(e.path.as_str())
                        .is_some_and(|(_, id, durable)| *durable && e.identity == Some(*id))
            })?;
            sync_parent(&layout.output_path)?;
            if let (Some(stage), Some(report)) = (staged, report) {
                *report = stage.record(tree, old_copies.hits.get(), true, request.destinations);
            }
            return Ok(InstallObservation::unchanged());
        }
        let journal = Journal {
            format: if staged.is_none() {
                "regen.installation/2"
            } else {
                "regen.installation/4"
            }
            .into(),
            output: layout.output.clone(),
            stage: layout.stage.clone(),
            backup: layout.backup.clone(),
            before,
            after,
            phase: "prepared".into(),
            moves: staged
                .into_iter()
                .flat_map(|stage| stage.bindings().iter().zip(stage.slots()))
                .filter_map(|(b, s)| {
                    Some((
                        b.destination.clone(),
                        s.installed.as_ref()?.binding.destination.clone(),
                    ))
                })
                .chain(
                    request
                        .kept_pages()
                        .map(|(path, _, _)| (path.to_owned(), path.to_owned())),
                )
                .collect(),
        };
        journal.validate_moves()?;
        let journal_bytes = crate::bounded_json(&journal, accounting::journal_bytes(limits))?;
        preflight_journal(&journal_bytes, limits)?;
        if request.verify_source.is_some() {
            StreamSpace::for_output(&layout, copies::stream_available)?
                .check(journal_bytes.len() as u64)?;
        }
        let reserved = journal.reservation(total, journal_bytes.len(), limits)?;
        self.reserve_install(output, generation.custody(), reserved)?;
        Ok(InstallCandidate::Generated(request).publish(
            self,
            &layout,
            &journal,
            &journal_bytes,
            report,
        ))
    }

    fn reserve_install(
        &self,
        output: &str,
        ledger: &regen_core::ByteLedger,
        reserved: u64,
    ) -> Result<()> {
        let mut custody = self
            .custody
            .lock()
            .map_err(|error| Error::limit(format!("poisoned installation custody: {error}")))?;
        if custody.contains_key(output) {
            return Err(Error::invalid(
                "recovery_required",
                "installation custody remains unresolved",
            ));
        }
        if custody
            .values()
            .any(|lease| !lease.ledger().same_scope(ledger))
        {
            return Err(Error::invalid(
                "custody_scope",
                "unresolved installation belongs to another ledger",
            ));
        }
        // Reserve the entire possible stage, old-tree backup transition and
        // immutable journal before any owned write/rename. Retain even uncertain
        // partial attempts until explicit successful Cleanup on this HostRoot.
        let lease = ledger.reserve(reserved)?;
        custody.insert(output.into(), lease);
        Ok(())
    }

    fn install_layout(&self, output: &str, generation: &AcceptedGeneration) -> Result<Layout> {
        let layout = self.layout(output)?;
        let reserved = [
            &layout.output_path,
            &layout.stage_path,
            &layout.backup_path,
            &layout.journal_path,
        ];
        if generation
            .outputs
            .iter()
            .any(|a| reserved.iter().any(|path| a.payload.overlaps(path)))
        {
            return Err(Error::invalid(
                "payload_store",
                "payload custody and installation trees must be disjoint",
            ));
        }
        layout.require_clear()?;
        Ok(layout)
    }
}

type SpaceQuery = fn(&Path, Option<&File>) -> std::io::Result<u64>;

#[derive(Clone, Copy)]
struct StreamSpace<'a> {
    output: &'a str,
    directory: &'a Path,
    file: Option<&'a File>,
    available: SpaceQuery,
}

// The journal binds the converted bytes as a copy, not a byte-limited evaluator artifact.
fn stream_entries(binding: &CopyBinding, limits: &Limits) -> Result<Vec<FileEntry>> {
    let mut storage = 0;
    charge_tree_entry(
        &mut storage,
        &binding.destination,
        copy_tree_strings(binding),
        limits,
    )?;
    let mut entries = vec![FileEntry {
        kind: EntryKind::File,
        path: binding.destination.clone(),
        artifact: None,
        copy: Some(binding.clone()),
        identity: None,
        bytes: binding.length,
        sha256: binding.sha256.clone(),
    }];
    add_parent_directories(&mut entries, &mut storage, limits)?;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    validate_entries(&entries, limits)?;
    Ok(entries)
}

impl<'a> StreamSpace<'a> {
    fn for_output(layout: &'a Layout, available: SpaceQuery) -> Result<Self> {
        Ok(Self {
            output: &layout.output,
            file: None,
            directory: layout
                .output_path
                .parent()
                .ok_or_else(|| Error::invalid("output", "output has no parent"))?,
            available,
        })
    }

    fn convert(
        self,
        file: &File,
        limits: &Limits,
        cancel: &dyn Cancellation,
        convert: impl FnOnce(&mut dyn Write) -> Result<()>,
    ) -> Result<Result<(u64, String)>> {
        let space = StreamSpace {
            file: Some(file),
            ..self
        };
        let mut writer = BufWriter::with_capacity(
            (limits.memory_bytes / 16).min(crate::payload::CHUNK as u64) as usize,
            StreamWriter {
                file,
                space,
                cancel,
                hash: regen_core::StreamHasher::new(),
                length: 0,
                remaining: 0,
                refresh_at: 0,
                failure: None,
            },
        );
        let converted = convert(&mut writer).and_then(|()| crate::check_cancel(cancel));
        let flushed = if converted.is_ok() && writer.get_ref().failure.is_none() {
            writer.flush()
        } else {
            Ok(())
        };
        // BufWriter's Drop would try to write even after conversion refused.
        let (writer, _) = writer.into_parts();
        if let Some(error) = writer.failure {
            if error.disposition == regen_core::contracts::Disposition::Cancelled {
                return Ok(Err(error));
            }
            return Err(error);
        }
        flushed.map_err(io_error)?;
        if let Err(error) = converted {
            return Ok(Err(error));
        }
        file.sync_all()
            .map_err(|e| space.io_error(&e, writer.length.max(1)))?;
        Ok(Ok((writer.length, writer.hash.finish())))
    }

    fn check(&self, needed: u64) -> Result<u64> {
        let available = (self.available)(self.directory, self.file).map_err(io_error)?;
        if available < needed {
            return Err(self.full(needed, Some(available)));
        }
        Ok(available)
    }

    fn full(&self, needed: u64, available: Option<u64>) -> Error {
        let available = available.map_or_else(
            || "available bytes unknown".into(),
            |bytes| format!("available {bytes} bytes"),
        );
        Error::new(
            regen_core::contracts::Disposition::LimitExceeded,
            "output_disk_space",
            format!(
                "{}: output staging: free disk bytes: needed {needed} bytes, {available}; free space or quota on the output filesystem",
                self.output,
            ),
        )
    }

    fn io_error(&self, error: &std::io::Error, needed: u64) -> Error {
        if matches!(
            error.kind(),
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded
        ) {
            return self.full(needed, (self.available)(self.directory, self.file).ok());
        }
        Error::new(
            regen_core::contracts::Disposition::ProviderError,
            "host_io",
            error.to_string(),
        )
    }
}

struct StreamWriter<'a> {
    file: &'a File,
    space: StreamSpace<'a>,
    cancel: &'a dyn Cancellation,
    hash: regen_core::StreamHasher,
    length: u64,
    remaining: u64,
    refresh_at: u64,
    failure: Option<Error>,
}

impl StreamWriter<'_> {
    fn fail(&mut self, error: Error) -> std::io::Error {
        let message = error.to_string();
        self.failure = Some(error);
        std::io::Error::other(message)
    }
}

impl Write for StreamWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.failure.is_some() {
            return Err(std::io::Error::other("staging writer has failed"));
        }
        if let Err(error) = crate::check_cancel(self.cancel) {
            return Err(self.fail(error));
        }
        let needed = bytes.len() as u64;
        if needed > self.remaining || self.length.saturating_add(needed) > self.refresh_at {
            match self.space.check(needed) {
                Ok(available) => {
                    self.remaining = available;
                    self.refresh_at = self.length.saturating_add(needed.max(8 * 1024 * 1024));
                }
                Err(error) => return Err(self.fail(error)),
            }
        }
        let written = match self.file.write(bytes) {
            Ok(written) => written,
            Err(error) => {
                if error.kind() != std::io::ErrorKind::Interrupted {
                    self.failure = Some(self.space.io_error(&error, needed));
                }
                return Err(error);
            }
        };
        self.hash.update(bytes.split_at(written).0);
        self.length += written as u64;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn stream_metadata(path: &Path, file: Option<&File>) -> Result<fs::Metadata> {
    file.map_or_else(|| fs::symlink_metadata(path), File::metadata)
        .map_err(io_error)
}

enum StreamBody<'a> {
    Staged(&'a Path, Option<&'a File>, &'a fs::Metadata),
    Converted(&'a [u8]),
}

struct StreamCandidate<'a> {
    body: StreamBody<'a>,
    binding: &'a CopyBinding,
    limits: &'a Limits,
    hooks: &'a dyn InstallHooks,
    cancel: &'a dyn Cancellation,
    space: StreamSpace<'a>,
    clean: bool,
}

impl<'a> StreamCandidate<'a> {
    fn install(
        self,
        root: &HostRoot,
        layout: &Layout,
    ) -> Result<Result<(InstallObservation, String, u64)>> {
        let Self {
            binding,
            limits,
            cancel,
            space,
            ..
        } = self;
        let mut old = CopyIndex {
            old: true,
            unknown_old: true,
            ..CopyIndex::default()
        };
        old.insert(binding);
        let before = match snapshot_optional(&layout.output_path, limits, &old, cancel) {
            Err(error) if error.disposition == regen_core::contracts::Disposition::Cancelled => {
                return Ok(Err(error));
            }
            result => result.map_err(|e| existing_output_limit(e, &layout.output))?,
        };
        let after = stream_entries(binding, limits)?;
        if let Err(error) = crate::check_cancel(cancel) {
            return Ok(Err(error));
        }
        let observation = if let Some(tree) =
            before.as_ref().filter(|tree| entries_equal(tree, &after))
        {
            sync_entries(&layout.output_path, tree)?;
            sync_parent(&layout.output_path)?;
            InstallObservation::unchanged()
        } else {
            let journal = Journal {
                format: "regen.installation/4".into(),
                output: layout.output.clone(),
                stage: layout.stage.clone(),
                backup: layout.backup.clone(),
                before,
                after,
                phase: "prepared".into(),
                moves: BTreeMap::new(),
            };
            let journal_bytes = crate::bounded_json(&journal, accounting::journal_bytes(limits))?;
            preflight_journal(&journal_bytes, limits)?;
            let data_bytes = match self.body {
                StreamBody::Converted(_) => binding.length,
                StreamBody::Staged(..) => 0,
            };
            space.check(data_bytes.saturating_add(journal_bytes.len() as u64))?;
            let reserved = journal.reservation(0, journal_bytes.len(), limits)?;
            root.reserve_install(
                &layout.output,
                &regen_core::ByteLedger::new(limits.spool_bytes),
                reserved,
            )?;
            InstallCandidate::Streamed(self).publish(root, layout, &journal, &journal_bytes, None)
        };
        Ok(Ok((observation, binding.sha256.clone(), binding.length)))
    }

    fn stage(
        &self,
        layout: &Layout,
        journal: &Journal,
        index: &mut CopyIndex<'a>,
    ) -> Result<fs::Metadata> {
        let disk_error = |e| self.space.io_error(&e, 1);
        self.hooks
            .at(InstallPoint::BeforeStageFile)
            .map_err(disk_error)?;
        fs::create_dir(&layout.stage_path).map_err(disk_error)?;
        let target = layout.stage_path.join(&self.binding.destination);
        let parent = target
            .parent()
            .ok_or_else(|| Error::invalid("copy_stage", "missing parent"))?;
        fs::create_dir_all(parent).map_err(disk_error)?;
        let created;
        let file = match self.body {
            StreamBody::Staged(slot, file, metadata) => {
                self.check(slot, metadata, "before stage adoption")?;
                fs::rename(slot, &target).map_err(disk_error)?;
                file
            }
            StreamBody::Converted(bytes) => {
                self.space.check(self.binding.length)?;
                created = File::create_new(&target).map_err(disk_error)?;
                let mut out = &created;
                let write = out.write_all(bytes).and_then(|()| created.sync_all());
                if let Err(error) = write {
                    drop(created);
                    fs::remove_file(&target).map_err(disk_error)?;
                    return Err(self.space.io_error(&error, self.binding.length));
                }
                Some(&created)
            }
        };
        let adopted = stream_metadata(&target, file)?;
        sync_except(&layout.stage_path, &journal.after, |_| true)?;
        self.hooks
            .at(InstallPoint::AfterStageSync)
            .map_err(io_error)?;
        self.check(&target, &adopted, "before installation")?;
        if let Some(identity) = file.and_then(|handle| Identity::of(handle, &adopted)) {
            index.trust(self.binding, identity, true);
        }
        verify_index(
            &layout.stage_path,
            &journal.after,
            index,
            self.limits,
            self.cancel,
        )?;
        // Final readback verifies the installed digest, even where an
        // identity match sufficed for the still-private stage.
        index.trusted.clear();
        sync_parent(&layout.output_path)?;
        Ok(adopted)
    }

    fn check(&self, path: &Path, expected: &fs::Metadata, when: &str) -> Result<()> {
        check_source(
            &self.binding.destination,
            expected,
            &fs::symlink_metadata(path).map_err(io_error)?,
            when,
        )
    }
}

enum InstallCandidate<'a> {
    Generated(Install<'a>),
    Streamed(StreamCandidate<'a>),
}

#[derive(Clone, Copy)]
struct Install<'a> {
    generation: &'a AcceptedGeneration,
    destinations: &'a [(String, String)],
    output: &'a str,
    limits: &'a Limits,
    hooks: &'a dyn InstallHooks,
    staged: Option<&'a CopyStage<'a>>,
    previous: &'a [CopyBinding],
    cancel: &'a dyn Cancellation,
    verify_source: Option<&'a dyn Fn() -> Result<()>>,
}

impl<'a> Install<'a> {
    fn kept_pages(&self) -> impl Iterator<Item = (&'a str, &'a str, Identity)> + '_ {
        self.destinations.iter().filter_map(|(id, path)| {
            let artifact = self.generation.get(id)?;
            let receipt = artifact.payload.retained.as_ref()?;
            Some((
                path.as_str(),
                artifact.metadata.digest(),
                receipt.identity()?,
            ))
        })
    }
    fn previous_index(&self) -> Result<CopyIndex<'a>> {
        let Self {
            staged, previous, ..
        } = *self;
        let mut old_copies = CopyIndex::default();
        for binding in previous {
            binding.validate()?;
            old_copies.insert(binding);
        }
        if let Some(stage) = staged {
            old_copies.observe_generated = true;
            old_copies.unknown_old = previous.is_empty();
            old_copies.old = true;
            for (path, digest, identity) in self.kept_pages() {
                old_copies.pages.insert(path, (digest, identity));
            }
            for (binding, slot) in stage.bindings().iter().zip(stage.slots()) {
                if self.verify_source.is_some() || slot.control {
                    old_copies.insert(binding);
                }
            }
            if old_copies.unknown_old && stage.copy_count() == 0 {
                for (id, path) in self.destinations {
                    if let Some(product) = self.generation.get(id) {
                        old_copies.generated.insert(path, product.metadata.len());
                    }
                }
            }
            for slot in stage.slots() {
                let Some(old) = &slot.installed else { continue };
                old_copies.insert(&old.binding);
                if !stage.full
                    && let Some(id) = old.identity
                {
                    old_copies.trust(&old.binding, id, slot.unchanged);
                }
            }
        }
        Ok(old_copies)
    }

    fn entries(&self, copies: &[CopyBinding]) -> Result<(Vec<FileEntry>, u64)> {
        let Self {
            generation,
            destinations,
            limits,
            ..
        } = *self;
        let mut destination_storage = 0;
        for (_, path) in destinations {
            charge_tree_entry(&mut destination_storage, path, path.len() as u64, limits)?;
        }
        validate_destinations(destinations)?;
        if destinations.len() != generation.outputs().len() {
            return Err(Error::invalid(
                "installation_inventory",
                "destinations must map every accepted output exactly once",
            ));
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
                return Err(quantity(
                    path,
                    "installation planning",
                    "output_bytes",
                    total,
                    limits.output_bytes,
                    "reduce generated output",
                ));
            }
            if artifact.payload.retained.as_ref().is_some_and(|receipt| {
                self.staged.is_none_or(|stage| stage.full) || receipt.binding().destination != *path
            }) {
                return Err(Error::invalid(
                    "output_changed",
                    "retained product requires its original non-verifying installation",
                ));
            }
            charge_tree_entry(
                &mut tree_storage,
                path,
                artifact_tree_strings(&artifact.metadata),
                limits,
            )?;
            after.push(FileEntry {
                kind: EntryKind::File,
                path: path.clone(),
                artifact: Some(artifact.metadata.clone()),
                copy: None,
                identity: artifact
                    .payload
                    .retained
                    .as_ref()
                    .and_then(InstalledCopy::identity),
                bytes: artifact.metadata.len(),
                sha256: artifact.metadata.digest().into(),
            });
        }
        for (index, binding) in copies.iter().enumerate() {
            binding.validate()?;
            charge_tree_entry(
                &mut tree_storage,
                &binding.destination,
                copy_tree_strings(binding),
                limits,
            )?;
            after.push(FileEntry {
                kind: EntryKind::File,
                path: binding.destination.clone(),
                bytes: binding.length,
                sha256: binding.sha256.clone(),
                artifact: None,
                copy: Some(binding.clone()),
                identity: self
                    .staged
                    .and_then(|stage| stage.slots().nth(index)?.identity),
            });
        }
        add_parent_directories(&mut after, &mut tree_storage, limits)?;
        after.sort_by(|a, b| a.path.cmp(&b.path));
        validate_entries(&after, limits)?;
        Ok((after, total))
    }

    fn stage_new(&self, layout: &Layout, journal: &Journal) -> Result<CopyIndex<'a>> {
        let Self {
            generation,
            destinations,
            limits,
            hooks,
            staged,
            cancel,
            ..
        } = *self;
        let mut new_index = CopyIndex::default();
        if let Some(stage) = staged {
            for binding in stage.bindings() {
                new_index.insert(binding);
            }
        }
        fs::create_dir(&layout.stage_path).map_err(io_error)?;
        let mut renames = Renames::default();
        let many_files = journal
            .after
            .iter()
            .filter(|e| e.kind == EntryKind::File && !journal.moves.contains_key(&e.path))
            .nth(copies::FILESYSTEM_SYNC_FILES - 1)
            .is_some();
        let group = match staged {
            Some(stage) if many_files && stage.group_sync_available(&layout.stage_path)? => {
                Some(stage)
            }
            _ => None,
        };
        stage_generated(
            &layout.stage_path,
            generation,
            destinations,
            hooks,
            cancel,
            &mut renames,
            group.is_none(),
        )?;
        if let Some(stage) = staged {
            for (index, (binding, slot)) in stage.bindings().iter().zip(stage.slots()).enumerate() {
                crate::check_cancel(cancel)?;
                hooks.at(InstallPoint::BeforeStageFile).map_err(io_error)?;
                let target = layout.stage_path.join(&binding.destination);
                fs::create_dir_all(
                    target
                        .parent()
                        .ok_or_else(|| Error::invalid("copy_stage", "missing parent"))?,
                )
                .map_err(io_error)?;
                if slot.installed.is_none()
                    && let (Some(id), _) =
                        stage.adopt(index, &target, &layout.backup_path, cancel, &mut renames)?
                {
                    new_index.trust(binding, id, false);
                }
            }
            hooks
                .at(InstallPoint::BeforeAdoptionSync)
                .map_err(io_error)?;
        }
        // Reads every staged file this process cannot recognize by identity.
        let ready = moves::verify_remaining(
            &layout.stage_path,
            &journal.after,
            &new_index,
            limits,
            cancel,
            |p| journal.moves.contains_key(p),
        )?;
        // Durable before the old output is renamed: every staged byte and name.
        let synchronized = if let Some(group) = group {
            if !group.filesystem_sync(&layout.stage_path)? {
                return Err(Error::invalid(
                    "output_changed",
                    "staging filesystem changed before synchronization",
                ));
            }
            true
        } else if let Some(stage) = staged
            && renames.many_stage_directories(&layout.stage_path, &ready)
        {
            stage.filesystem_sync(&layout.stage_path)?
        } else {
            false
        };
        if !synchronized {
            renames.sync(|d| d.starts_with(&layout.stage_path))?;
            sync_except(&layout.stage_path, &ready, |e| {
                !new_index.hints.contains_key(e.path.as_str())
            })?;
        }
        hooks.at(InstallPoint::AfterStageSync).map_err(io_error)?;
        // Check the synchronized candidate at the commit boundary as well:
        // writers do not participate in the installer's advisory lock.
        moves::verify_remaining(
            &layout.stage_path,
            &journal.after,
            &new_index,
            limits,
            cancel,
            |p| journal.moves.contains_key(p),
        )?;
        sync_parent(&layout.output_path)?;
        Ok(new_index)
    }
    /// Move each reused file from the renamed old output into the stage. Its
    /// data were synced when this program installed it; a file that cannot be
    /// shown unchanged since is synced again. The parents of all moves are
    /// synced once, after the last rename and before the stage is renamed.
    fn move_old(&self, layout: &Layout, new_index: &mut CopyIndex<'a>) -> Result<()> {
        let Self {
            hooks,
            staged,
            cancel,
            ..
        } = *self;
        if let Some(stage) = staged {
            let mut renames = Renames::default();
            for (i, (binding, slot)) in stage.bindings().iter().zip(stage.slots()).enumerate() {
                if slot.installed.is_none() {
                    continue;
                }
                hooks.at(InstallPoint::BeforeStageFile).map_err(io_error)?;
                let target = layout.stage_path.join(&binding.destination);
                let (id, durable) =
                    stage.adopt(i, &target, &layout.backup_path, cancel, &mut renames)?;
                if let Some(id) = id {
                    new_index.trust(binding, id, durable);
                }
                if !durable {
                    sync_content(&target, binding.length)?;
                }
            }
            for (path, digest, expected) in self.kept_pages() {
                let source = layout.backup_path.join(path);
                let target = layout.stage_path.join(path);
                let changed = || {
                    Error::invalid(
                        "output_changed",
                        format!("{path}: installed page changed during adoption; build again"),
                    )
                };
                if Identity::at(&source)? != Some(expected) {
                    return Err(changed());
                }
                renames.rename(&source, &target)?;
                let after = Identity::at(&target)?
                    .filter(|id| expected.same_renamed_file(*id))
                    .ok_or_else(changed)?;
                new_index.pages.insert(path, (digest, after));
            }
            hooks
                .at(InstallPoint::BeforeAdoptionSync)
                .map_err(io_error)?;
            if renames.0.len() < copies::FILESYSTEM_SYNC_FILES
                || !stage.filesystem_sync(&layout.stage_path)?
            {
                renames.sync(|_| false)?;
            }
        }
        Ok(())
    }
}

impl InstallCandidate<'_> {
    fn stage_candidate(
        &self,
        layout: &Layout,
        journal: &Journal,
        bytes: &[u8],
        hooks: &dyn InstallHooks,
    ) -> Result<(CopyIndex<'_>, Option<fs::Metadata>)> {
        match self {
            Self::Generated(request) => {
                if request.verify_source.is_some() {
                    let space = StreamSpace::for_output(layout, copies::stream_available)?;
                    write_journal_with(&layout.journal_path, bytes, hooks, |e| {
                        space.io_error(&e, bytes.len() as u64)
                    })?;
                } else {
                    write_journal(&layout.journal_path, bytes, hooks)?;
                }
                Ok((request.stage_new(layout, journal)?, None))
            }
            Self::Streamed(stream) => {
                write_journal_with(&layout.journal_path, bytes, hooks, |e| {
                    stream.space.io_error(&e, bytes.len() as u64)
                })?;
                let mut index = CopyIndex::default();
                index.insert(stream.binding);
                let adopted = stream.stage(layout, journal, &mut index)?;
                Ok((index, Some(adopted)))
            }
        }
    }

    fn old_index<'a>(&'a self, before: &'a [FileEntry]) -> CopyIndex<'a> {
        let mut index = CopyIndex::from_entries(before);
        if let Self::Generated(request) = self {
            for (path, digest, identity) in request.kept_pages() {
                index.pages.insert(path, (digest, identity));
            }
        }
        for e in before {
            if let (Some(binding), Some(id)) = (&e.copy, e.identity) {
                index.trust(binding, id, false);
            }
        }
        index
    }

    fn prepare_readback(&self, index: &mut CopyIndex<'_>) {
        if let Self::Generated(request) = self {
            if request.staged.is_some_and(|s| s.full) {
                index.pages.clear();
                index.trusted.clear();
            }
            index.observe_generated = request.staged.is_some();
        }
        index.hits.set(0);
    }

    fn publish(
        &self,
        root: &HostRoot,
        layout: &Layout,
        journal: &Journal,
        journal_bytes: &[u8],
        report: Option<&mut CopyReport>,
    ) -> InstallObservation {
        let (limits, hooks, cancel) = match self {
            Self::Generated(request) => (request.limits, request.hooks, request.cancel),
            Self::Streamed(stream) => (stream.limits, stream.hooks, stream.cancel),
        };
        let mut moved = false;
        let verify_source = match self {
            Self::Generated(request) => request.verify_source,
            Self::Streamed(_) => None,
        };
        let finish = report.is_some()
            || matches!(self, Self::Streamed(stream) if stream.clean)
            || verify_source.is_some();
        let work = (|| -> Result<()> {
            let old_index = self.old_index(journal.before.as_deref().unwrap_or_default());
            let (mut new_index, adopted) =
                self.stage_candidate(layout, journal, journal_bytes, hooks)?;
            // Recheck every old byte immediately before commit. This is not CAS
            // against a malicious concurrent writer; exclusive custody is required.
            if snapshot_optional(&layout.output_path, limits, &old_index, cancel)? != journal.before
            {
                return Err(Error::invalid(
                    "output_changed",
                    "existing output changed before commit",
                ));
            }
            crate::check_cancel(cancel)?;
            root.resolve(&layout.output, true)?;
            if let Some(verify_source) = verify_source {
                verify_source()?;
            }
            if journal.before.is_some() {
                fs::rename(&layout.output_path, &layout.backup_path).map_err(io_error)?;
                moved = true;
            }
            if !journal.moves.is_empty() {
                sync_parent(&layout.backup_path)?;
            }
            hooks.at(InstallPoint::AfterOldRename).map_err(io_error)?;
            if let Self::Generated(request) = self {
                request.move_old(layout, &mut new_index)?;
            }
            hooks.at(InstallPoint::BeforeNewRename).map_err(io_error)?;
            #[cfg(target_os = "linux")]
            let candidate = if journal.before.is_some() {
                Some(File::open(&layout.stage_path).map_err(io_error)?)
            } else {
                None
            };
            fs::rename(&layout.stage_path, &layout.output_path).map_err(io_error)?;
            moved = true;
            hooks.at(InstallPoint::AfterNewRename).map_err(io_error)?;
            hooks.at(InstallPoint::BeforeParentSync).map_err(io_error)?;
            sync_parent(&layout.output_path)?;
            hooks.at(InstallPoint::BeforeReadback).map_err(io_error)?;
            self.prepare_readback(&mut new_index);
            let readback = verify_index(
                &layout.output_path,
                &journal.after,
                &new_index,
                limits,
                &NeverCancel,
            )
            .and_then(|entries| {
                if let (Self::Streamed(stream), Some(expected)) = (self, adopted.as_ref()) {
                    stream.check(
                        &layout.output_path.join(&stream.binding.destination),
                        expected,
                        "during installation readback",
                    )?;
                }
                Ok(entries)
            });
            #[cfg(target_os = "linux")]
            if readback.is_err()
                && let (Some(candidate), Some(old)) = (candidate, &journal.before)
            {
                moved = !rollback_candidate(&candidate, layout, journal, old, limits)?;
            }
            let installed = readback?;
            sync_parent(&layout.output_path)?;
            hooks.at(InstallPoint::BeforeCleanup).map_err(io_error)?;
            if journal.before.is_some() {
                journal.remaining_backup(layout, &old_index, limits)?;
            }
            sync_parent(&layout.output_path)?;
            if finish {
                root.finish_verified(layout)?;
            }
            if let Self::Generated(request) = self
                && let (Some(stage), Some(report)) = (request.staged, report)
            {
                *report = stage.record(
                    &installed,
                    new_index.hits.get(),
                    false,
                    request.destinations,
                );
            }
            Ok(())
        })();
        InstallObservation::published(&work, moved, finish, &layout.journal)
    }
}

fn stage_generated(
    directory: &Path,
    generation: &AcceptedGeneration,
    destinations: &[(String, String)],
    hooks: &dyn InstallHooks,
    cancel: &dyn Cancellation,
    renames: &mut Renames,
    sync_files: bool,
) -> Result<()> {
    if destinations.is_empty() {
        return Ok(());
    }
    let mut buffer = vec![0; crate::payload::CHUNK];
    for (id, path) in destinations {
        hooks.at(InstallPoint::BeforeStageFile).map_err(io_error)?;
        let target = directory.join(path);
        fs::create_dir_all(
            target
                .parent()
                .ok_or_else(|| Error::invalid("stage", "missing staged parent"))?,
        )
        .map_err(io_error)?;
        let artifact = generation
            .get(id)
            .ok_or_else(|| Error::invalid("installation_inventory", "missing accepted output"))?;
        if artifact.payload.retained.is_some() {
            continue;
        }
        // A product staged as it was accepted is adopted by rename, after the
        // check a staged copy gets: its identity where identity is trusted,
        // its bytes elsewhere. Any difference refuses the installation here,
        // before the old output is replaced.
        if let Some((staged, identity)) = artifact.payload.staged() {
            pages::verify_staged(
                staged,
                identity,
                &artifact.metadata,
                path,
                &mut buffer,
                sync_files,
                cancel,
            )?;
            renames.parents(staged, &target)?;
            artifact.payload.adopt(&target)?;
            #[cfg(test)]
            if sync_files {
                copies::meter::synced(artifact.metadata.len());
            }
            continue;
        }
        let mut file = File::create_new(target).map_err(io_error)?;
        let mut offset = 0;
        let mut hash = regen_core::StreamHasher::default();
        while offset < artifact.metadata.len() {
            crate::check_cancel(cancel)?;
            let n = artifact
                .read_at(offset, &mut buffer)
                .map_err(crate::payload::read_error)?;
            let chunk = buffer
                .get(..n)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Error::invalid("stage_stream", "held output ended early"))?;
            file.write_all(chunk).map_err(io_error)?;
            hash.update(chunk);
            #[cfg(test)]
            {
                copies::meter::read(n as u64);
                copies::meter::hashed(n as u64);
                copies::meter::written(n as u64);
            }
            offset += n as u64;
        }
        if hash.finish() != artifact.metadata.digest() {
            return Err(Error::invalid(
                "changed_bytes",
                "staged output differs from accepted bytes",
            ));
        }
        if sync_files {
            file.sync_all().map_err(io_error)?;
            #[cfg(test)]
            copies::meter::synced(artifact.metadata.len());
        }
    }
    Ok(())
}

/// Renames of copies whose parent directories are synced once, after the
/// whole group, instead of twice per rename.
#[derive(Default)]
struct Renames(BTreeSet<PathBuf>);
impl Renames {
    fn rename(&mut self, from: &Path, to: &Path) -> Result<()> {
        fs::rename(from, to).map_err(io_error)?;
        self.parents(from, to)
    }

    fn parents(&mut self, from: &Path, to: &Path) -> Result<()> {
        for path in [from, to] {
            self.0.insert(
                path.parent()
                    .ok_or_else(|| Error::invalid("parent", "missing directory parent"))?
                    .to_path_buf(),
            );
        }
        Ok(())
    }
    fn many_stage_directories(&self, root: &Path, entries: &[FileEntry]) -> bool {
        // The root, its directory entries, and slot parents outside the stage
        // are disjoint sets of directories the fallback would synchronize.
        let threshold = copies::FILESYSTEM_SYNC_FILES;
        let inside = 1 + entries
            .iter()
            .filter(|e| e.kind == EntryKind::Directory)
            .take(threshold - 1)
            .count();
        inside >= threshold
            || self
                .0
                .iter()
                .filter(|p| !p.starts_with(root))
                .nth(threshold - inside - 1)
                .is_some()
    }

    /// Sync each distinct parent once, except those a later sync covers.
    fn sync(self, covered: impl Fn(&Path) -> bool) -> Result<()> {
        for directory in self.0.iter().filter(|d| !covered(d)) {
            sync_dir(directory)?;
        }
        Ok(())
    }
}

impl HostRoot {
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
        let copy_lock = self.existing_copy_lock(&layout)?;
        if action == RecoveryAction::Cleanup
            && copy_lock.is_some()
            && !layout.journal_path.try_exists().map_err(io_error)?
            && !layout.stage_path.try_exists().map_err(io_error)?
            && !layout.backup_path.try_exists().map_err(io_error)?
            && !self
                .custody
                .lock()
                .map_err(|e| Error::limit(format!("poisoned installation custody: {e}")))?
                .contains_key(output)
            && self.remove_copy_workspace(&layout, copy_lock.as_ref(), limits)?
        {
            // Only private, unadopted slots existed. No installed tree was verified.
            return Ok(InstallObservation {
                outcome: InstallOutcome::Old,
                synchronized: false,
                cleanup_pending: false,
                recovery: None,
                error: None,
            });
        }
        let bytes = self.capture(&layout.journal, accounting::journal_bytes(limits))?;
        let journal = decode_journal(&bytes, limits)?;
        let legacy = journal.format == "regen.installation/2";
        if (!legacy
            && !matches!(
                journal.format.as_str(),
                "regen.installation/3" | "regen.installation/4"
            ))
            || (legacy
                && journal
                    .after
                    .iter()
                    .chain(journal.before.iter().flatten())
                    .any(|e| e.copy.is_some()))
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
        journal.validate_moves()?;
        if let Some(old) = &journal.before {
            validate_entries(old, limits)?;
        }
        let new_copies = CopyIndex::from_entries(&journal.after);
        let old_copies = CopyIndex::from_entries(journal.before.as_deref().unwrap_or_default());
        let mut possible = CopyIndex::from_entries(&journal.after);
        for binding in journal
            .before
            .iter()
            .flatten()
            .filter_map(|e| e.copy.as_ref())
        {
            possible.insert(binding);
        }
        possible.opaque.clone_from(&old_copies.opaque);
        for e in &journal.after {
            if e.artifact.is_some() {
                possible.generated.insert(&e.path, e.bytes);
            }
        }
        let current = snapshot_optional(&layout.output_path, limits, &possible, &NeverCancel)?;
        let matches_new = current
            .as_ref()
            .is_some_and(|v| entries_equal(v, &journal.after));
        // An opaque path match cannot identify the old tree: not while the
        // backup exists (it would authorize deleting the backup), and not when
        // the output matches the new tree (the old one was already removed).
        let backup_exists = layout.backup_path.try_exists().map_err(io_error)?;
        let opaque_old = !old_copies.opaque.is_empty();
        let before_swap = opaque_old
            && matches_new
            && !backup_exists
            && snapshot_optional(&layout.stage_path, limits, &new_copies, &NeverCancel)?
                .is_some_and(|v| entries_equal(&v, &journal.after));
        let matches_new = matches_new && !before_swap;
        let matches_old = !(opaque_old && (backup_exists || matches_new))
            && match (&current, &journal.before) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    a.len() == b.len()
                        && a.iter().zip(b).all(|(x, y)| {
                            x == y
                                || (y.kind == EntryKind::Opaque
                                    && x.kind != EntryKind::Directory
                                    && x.path == y.path)
                        })
                }
                _ => false,
            };
        let mut retained = self
            .custody
            .lock()
            .map_err(|_| Error::limit("poisoned installation custody"))?;
        if !retained.contains_key(output) {
            let mut owned_bytes = bytes.len() as u64;
            for (path, copies) in [
                (&layout.stage_path, &new_copies),
                (&layout.backup_path, &old_copies),
            ] {
                if let Some(entries) = snapshot_optional(path, limits, copies, &NeverCancel)? {
                    for entry in entries {
                        owned_bytes = owned_bytes
                            .checked_add(entry.charged())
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
                        .checked_add(entry.charged())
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
                if matches_new && !backup_exists && journal.before.is_some() {
                    return Err(Error::invalid(
                        "recovery_conflict",
                        "no verified backup of the previous output remains; the output matches the new generation; finish or clean up instead",
                    ));
                }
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
                journal.recover_moves(&layout, limits, false)?;
                verify_snapshot(&layout.backup_path, old, limits, &NeverCancel)?;
                sync_entries(&layout.backup_path, old)?;
                fs::rename(&layout.backup_path, &layout.output_path).map_err(io_error)?;
            }
        } else if action == RecoveryAction::FinishNew && !matches_new {
            if current.is_some() {
                return Err(Error::invalid(
                    "recovery_conflict",
                    "refusing to overwrite present/divergent output",
                ));
            }
            journal.recover_moves(&layout, limits, true)?;
            verify_snapshot(&layout.stage_path, &journal.after, limits, &NeverCancel)?;
            sync_entries(&layout.stage_path, &journal.after)?;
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
            let entries = if desired_new {
                &journal.after[..]
            } else {
                journal.before.as_deref().unwrap_or_default()
            };
            sync_entries(&layout.output_path, entries)
                .and_then(|()| sync_parent(&layout.output_path))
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
            verify_snapshot(&layout.output_path, &journal.after, limits, &NeverCancel)?;
        } else {
            let readback =
                snapshot_optional(&layout.output_path, limits, &old_copies, &NeverCancel)?;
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
                if desired_new {
                    journal.remaining_backup(&layout, &old_copies, limits)?;
                } else {
                    remove_snapshot_tree(&layout.backup_path, old, limits)?;
                }
            }
            if action == RecoveryAction::Cleanup {
                self.remove_copy_workspace(&layout, copy_lock.as_ref(), limits)?;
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
impl InstallObservation {
    fn unchanged() -> Self {
        Self {
            outcome: InstallOutcome::Unchanged,
            synchronized: true,
            cleanup_pending: false,
            recovery: None,
            error: None,
        }
    }

    fn published(work: &Result<()>, moved: bool, cleaned: bool, journal: &str) -> Self {
        let error = work.as_ref().err();
        let outcome = match (error, moved) {
            (None, _) => InstallOutcome::New,
            (Some(_), true) => InstallOutcome::Uncertain,
            (Some(_), false) => InstallOutcome::Old,
        };
        let retained = error.map_or(!cleaned, |e| e.code != "receipt_removed");
        Self {
            outcome,
            synchronized: error.is_none(),
            cleanup_pending: error.is_some(),
            recovery: retained.then(|| journal.into()),
            error: error.map(ToString::to_string),
        }
    }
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
    /// After a group of copies was renamed into the stage (the fresh ones
    /// before the stage sync, the reused ones after the old output's rename),
    /// before the directories of that group are synced.
    BeforeAdoptionSync,
    /// Reused moves and both sets of parent directories are durable.
    BeforeNewRename,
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
impl Layout {
    fn require_clear(&self) -> Result<()> {
        for path in [&self.stage_path, &self.backup_path, &self.journal_path] {
            if path.try_exists().map_err(io_error)? {
                return Err(Error::invalid(
                    "recovery_required",
                    "retained installation state exists; inspect/recover/cleanup it first",
                ));
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum EntryKind {
    File,
    Directory,
    Opaque,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileEntry {
    kind: EntryKind,
    path: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    artifact: Option<ArtifactStorage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy: Option<CopyBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<Identity>,
    #[serde(with = "entry_length")]
    bytes: u64,
    sha256: String,
}
// Legacy installation entries use JSON numbers. Outside the exact JSON integer
// range even the readback length beside a copy binding must survive a round trip.
mod entry_length {
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _};
    const EXACT: u64 = (1 << 53) - 1;
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde field serializer signature"
    )]
    pub(super) fn serialize<S: Serializer>(value: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        if *value <= EXACT {
            serializer.serialize_u64(*value)
        } else {
            serializer.collect_str(value)
        }
    }
    pub(super) fn deserialize<'de, D: Deserializer<'de>>(decoder: D) -> Result<u64, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Length {
            Number(u64),
            Wide(String),
        }
        match Length::deserialize(decoder)? {
            Length::Number(n) if n <= EXACT => Ok(n),
            Length::Wide(s)
                if s.as_bytes()
                    .first()
                    .is_some_and(|b| matches!(b, b'1'..=b'9')) =>
            {
                s.parse::<u64>()
                    .ok()
                    .filter(|n| *n > EXACT)
                    .ok_or_else(|| D::Error::custom("invalid wide length"))
            }
            _ => Err(D::Error::custom("noncanonical entry length")),
        }
    }
}
impl FileEntry {
    fn charged(&self) -> u64 {
        if self.copy.is_some() { 0 } else { self.bytes }
    }
}

#[derive(Default)]
struct CopyIndex<'a> {
    hints: BTreeMap<&'a str, Vec<&'a CopyBinding>>,
    trusted: BTreeMap<&'a str, (&'a CopyBinding, Identity, bool)>,
    pages: BTreeMap<&'a str, (&'a str, Identity)>,
    opaque: BTreeSet<&'a str>,
    generated: BTreeMap<&'a str, u64>,
    unknown_old: bool,
    observe_generated: bool,
    old: bool,
    hits: std::cell::Cell<u64>,
}
impl<'a> CopyIndex<'a> {
    fn insert(&mut self, binding: &'a CopyBinding) {
        self.hints
            .entry(&binding.destination)
            .or_default()
            .push(binding);
    }
    fn trust(&mut self, binding: &'a CopyBinding, id: Identity, durable: bool) {
        self.trusted
            .insert(&binding.destination, (binding, id, durable));
    }
    fn from_entries(entries: &'a [FileEntry]) -> Self {
        let mut index = Self::default();
        for copy in entries.iter().filter_map(|e| e.copy.as_ref()) {
            index.insert(copy);
        }
        index.opaque.extend(
            entries
                .iter()
                .filter(|e| e.kind == EntryKind::Opaque)
                .map(|e| e.path.as_str()),
        );
        index
    }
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    moves: BTreeMap<String, String>,
}
fn io_error(e: std::io::Error) -> Error {
    Error::new(
        regen_core::contracts::Disposition::ProviderError,
        "host_io",
        e.to_string(),
    )
}
fn snapshot_optional(
    path: &Path,
    limits: &Limits,
    copies: &CopyIndex<'_>,
    cancel: &dyn Cancellation,
) -> Result<Option<Vec<FileEntry>>> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(Some(snapshot(path, limits, copies, cancel)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(e)),
    }
}
// FileEntry's inline storage includes both optional binding representations.
// Charge a second slot for amortized Vec growth, plus the separately owned
// digest, case-folded collision key and variable binding strings.
fn tree_entry_cost(path: &str, binding_strings: u64) -> u64 {
    accounting::tree_entry_charge(
        2 * size_of::<FileEntry>() as u64,
        2 * path.len() as u64 + 64 + binding_strings,
    )
}

fn copy_tree_strings(binding: &CopyBinding) -> u64 {
    (binding.destination.len() + binding.resource.len() + binding.sha256.len()) as u64
}

fn artifact_tree_strings(metadata: &ArtifactStorage) -> u64 {
    metadata.with_view(accounting::artifact_strings)
}

fn entry_binding_strings(entry: &FileEntry) -> u64 {
    entry.copy.as_ref().map_or_else(
        || entry.artifact.as_ref().map_or(0, artifact_tree_strings),
        copy_tree_strings,
    )
}

fn charge_tree_entry(storage: &mut u64, path: &str, strings: u64, limits: &Limits) -> Result<()> {
    if path.len() as u64 > accounting::MAX_PATH_BYTES {
        return Err(quantity(
            path,
            "tree inventory",
            "path bytes",
            path.len() as u64,
            accounting::MAX_PATH_BYTES,
            "shorten the destination path",
        ));
    }
    *storage = storage.saturating_add(tree_entry_cost(path, strings));
    if *storage > accounting::tree_share(limits) {
        return Err(accounting::limit_error(
            "installed tree metadata bytes",
            *storage,
            accounting::tree_share(limits),
            limits,
            |candidate| *storage <= accounting::tree_share(candidate),
        ));
    }
    Ok(())
}
/// A ceiling met while walking the existing output is not about the project's
/// destinations: the one remedy is to set that directory aside.
fn existing_output_limit(error: Error, output: &str) -> Error {
    if error.disposition != regen_core::contracts::Disposition::LimitExceeded {
        return error;
    }
    let found = error
        .message
        .split_once("; ")
        .map_or(error.message.as_str(), |(found, _)| found);
    Error::limit(format!(
        "existing output {output}: {found}; move or delete the output directory {output} to rebuild from scratch"
    ))
}
fn admit_installed_files(count: u64, limits: &Limits) -> Result<()> {
    admit_count(
        "installed files",
        count,
        limits,
        accounting::installed_count,
    )
}
fn tree_count(path: &str, name: &str, count: u64, limit: u64) -> Result<()> {
    if count > limit {
        return Err(quantity(
            path,
            "tree inventory",
            name,
            count,
            limit,
            "reduce the number or nesting of destination paths",
        ));
    }
    Ok(())
}
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
fn directory_entry(path: String) -> FileEntry {
    FileEntry {
        kind: EntryKind::Directory,
        path,
        artifact: None,
        copy: None,
        identity: None,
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
                charge_tree_entry(storage, directory, 0, limits)?;
                tree_count(
                    directory,
                    "units",
                    (files + directories.len()) as u64 + 1,
                    limits.units,
                )?;
                directories.insert(directory.to_owned());
            }
        }
    }
    entries.extend(directories.into_iter().map(directory_entry));
    Ok(())
}
fn snapshot(
    root: &Path,
    limits: &Limits,
    copies: &CopyIndex<'_>,
    cancel: &dyn Cancellation,
) -> Result<Vec<FileEntry>> {
    if !fs::symlink_metadata(root).map_err(io_error)?.is_dir() {
        return Err(Error::invalid(
            "output_type",
            "output must be a real directory",
        ));
    }
    admit_count(
        "tree traversal root path bytes",
        root.as_os_str().len() as u64,
        limits,
        accounting::tree_share,
    )?;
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
            tree_count(&prefix, "directory depth", depth, limits.depth)?;
        }
        for entry in fs::read_dir(root.join(&prefix)).map_err(io_error)? {
            count += 1;
            admit_count("installed directory entries", count, limits, |candidate| {
                candidate.units
            })?;
            let entry = entry.map_err(io_error)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| Error::invalid("output_name", "non-UTF8 installed name"))?;
            let path_len = prefix.len() + name.len() + usize::from(!prefix.is_empty());
            if path_len as u64 > accounting::MAX_PATH_BYTES {
                return Err(quantity(
                    &name,
                    "installed tree",
                    "path bytes",
                    path_len as u64,
                    accounting::MAX_PATH_BYTES,
                    "shorten the destination path",
                ));
            }
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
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
                tree_count(&relative, "depth", depth + 1, limits.depth)?;
                charge_tree_entry(&mut storage, &relative, 0, limits)?;
                stack.push((relative.clone(), depth + 1));
                result.push(directory_entry(relative));
            } else if metadata.is_file() {
                files += 1;
                admit_installed_files(files, limits)?;
                let entry = snapshot_file(
                    &entry.path(),
                    relative,
                    &metadata,
                    copies,
                    limits,
                    &mut total,
                    (&mut buffer, cancel),
                )?;
                charge_tree_entry(
                    &mut storage,
                    &entry.path,
                    entry_binding_strings(&entry),
                    limits,
                )?;
                result.push(entry);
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
fn read_output(
    path: &Path,
    relative: &str,
    metadata: &fs::Metadata,
    buffer: &mut [u8],
    cancel: &dyn Cancellation,
) -> Result<(File, fs::Metadata, String)> {
    let mut file = File::open(path).map_err(io_error)?;
    check_source(
        relative,
        metadata,
        &file.metadata().map_err(io_error)?,
        "before installation readback",
    )?;
    let mut hash = regen_core::StreamHasher::new();
    let mut length = 0u64;
    loop {
        crate::check_cancel(cancel)?;
        let n = file.read(buffer).map_err(io_error)?;
        #[cfg(test)]
        copies::meter::read(n as u64);
        if n == 0 {
            break;
        }
        length = length
            .checked_add(n as u64)
            .filter(|n| *n <= metadata.len())
            .ok_or_else(|| Error::invalid("changed_output", "installed file grew"))?;
        hash.update(
            buffer
                .get(..n)
                .ok_or_else(|| Error::invalid("changed_output", "invalid readback count"))?,
        );
    }
    // The identity recorded for these bytes is taken from this metadata, the
    // state just compared with the one before the read, not from a later stat.
    let after = file.metadata().map_err(io_error)?;
    check_source(relative, metadata, &after, "during installation readback")?;
    if length != metadata.len() {
        return Err(Error::invalid("changed_output", "installed file shortened"));
    }
    #[cfg(test)]
    {
        copies::meter::hashed(length);
        if let Some(hook) = copies::meter::AFTER_READBACK.get() {
            hook(path);
        }
    }
    let digest = hash.finish();
    Ok((file, after, digest))
}

#[cfg(target_os = "linux")]
fn rollback_candidate(
    candidate: &File,
    layout: &Layout,
    journal: &Journal,
    old: &[FileEntry],
    limits: &Limits,
) -> Result<bool> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use std::os::unix::fs::MetadataExt;
    let expected = candidate.metadata().map_err(io_error)?;
    let current = fs::symlink_metadata(&layout.output_path).map_err(io_error)?;
    if (expected.dev(), expected.ino()) != (current.dev(), current.ino()) {
        return Ok(false);
    }
    journal.return_installed_moves(layout, limits)?;
    verify_snapshot(&layout.backup_path, old, limits, &NeverCancel)?;
    renameat_with(
        CWD,
        &layout.backup_path,
        CWD,
        &layout.output_path,
        RenameFlags::EXCHANGE,
    )
    .map_err(|error| io_error(error.into()))?;
    // Nothing under the backup name may outlive rollback except the old tree.
    for sequence in 0_u64.. {
        let inspection = layout
            .journal_path
            .with_extension(format!("divergent-{}-{sequence}", std::process::id()));
        match renameat_with(
            CWD,
            &layout.backup_path,
            CWD,
            inspection,
            RenameFlags::NOREPLACE,
        ) {
            Ok(()) => break,
            Err(rustix::io::Errno::EXIST) => (),
            Err(error) => return Err(io_error(error.into())),
        }
    }
    sync_parent(&layout.output_path)?;
    Ok(true)
}

fn opaque_entry(path: String) -> FileEntry {
    FileEntry {
        path,
        kind: EntryKind::Opaque,
        bytes: 0,
        sha256: String::new(),
        artifact: None,
        copy: None,
        identity: None,
    }
}

fn snapshot_file(
    path: &Path,
    relative: String,
    metadata: &fs::Metadata,
    index: &CopyIndex<'_>,
    limits: &Limits,
    total: &mut u64,
    read: (&mut [u8], &dyn Cancellation),
) -> Result<FileEntry> {
    let (buffer, cancel) = read;
    let hints = index.hints.get(relative.as_str());
    if (index.unknown_old || index.opaque.contains(relative.as_str()))
        && !index.pages.contains_key(relative.as_str())
        && !hints.is_some_and(|v| v.iter().any(|b| b.length == metadata.len()))
        && index.generated.get(relative.as_str()) != Some(&metadata.len())
    {
        return Ok(opaque_entry(relative));
    }
    if let Some((binding, expected, _)) = index.trusted.get(relative.as_str())
        && Identity::at(path)? == Some(*expected)
    {
        crate::check_cancel(cancel)?;
        index.hits.set(index.hits.get() + 1);
        return Ok(FileEntry {
            path: relative,
            kind: EntryKind::File,
            bytes: binding.length,
            sha256: binding.sha256.clone(),
            artifact: None,
            copy: Some((*binding).clone()),
            identity: Some(*expected),
        });
    }
    let is_copy = hints.is_some_and(|v| index.old || v.iter().any(|b| b.length == metadata.len()));
    if !is_copy {
        *total = total.saturating_add(metadata.len());
        for (name, observed, allowed) in [
            ("stream_bytes", metadata.len(), limits.stream_bytes),
            ("output_bytes", *total, limits.output_bytes),
        ] {
            if observed > allowed {
                return Err(quantity(
                    &relative,
                    "installation readback",
                    name,
                    observed,
                    allowed,
                    "reduce generated output or move the output directory to rebuild",
                ));
            }
        }
    }
    if let Some(&(digest, expected)) = index.pages.get(relative.as_str()) {
        if Identity::at(path)? != Some(expected) {
            return Err(Error::invalid(
                "output_changed",
                format!("{relative}: installed page changed; build again"),
            ));
        }
        index.hits.set(index.hits.get() + 1);
        return Ok(FileEntry {
            path: relative,
            kind: EntryKind::File,
            bytes: metadata.len(),
            sha256: digest.into(),
            artifact: None,
            copy: None,
            identity: Some(expected),
        });
    }
    let (file, after, digest) = read_output(path, &relative, metadata, buffer, cancel)?;
    let length = after.len();
    let mut copy = hints
        .and_then(|v| v.iter().find(|b| b.length == length && b.sha256 == digest))
        .map(|b| (*b).clone());
    if copy.is_none() && hints.is_some() && index.opaque.contains(relative.as_str()) {
        return Ok(opaque_entry(relative));
    }
    if index.old
        && copy.is_none()
        && let Some(old) = hints.and_then(|v| v.first())
    {
        copy = Some(CopyBinding::new(
            relative.clone(),
            length,
            digest.clone(),
            old.resource.clone(),
        )?);
    }
    Ok(FileEntry {
        kind: EntryKind::File,
        path: relative,
        artifact: None,
        identity: if copy.is_some() || index.observe_generated {
            Identity::of(&file, &after)
        } else {
            None
        },
        copy,
        bytes: length,
        sha256: digest,
    })
}
fn entries_equal(a: &[FileEntry], b: &[FileEntry]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a == b)
}
impl Journal {
    fn reservation(&self, total: u64, journal_len: usize, limits: &Limits) -> Result<u64> {
        let output = &self.output;
        let before = &self.before;
        let old_bytes = before
            .as_ref()
            .map_or(0, |v| v.iter().map(FileEntry::charged).sum::<u64>());
        if old_bytes
            .checked_add(total)
            .is_none_or(|n| n > limits.spool_bytes)
        {
            return Err(quantity(
                output,
                "installation",
                "old/new installation spool bound",
                old_bytes.saturating_add(total),
                limits.spool_bytes,
                "reduce generated output or move the old output directory to rebuild",
            ));
        }
        let size = journal_len as u64;
        let reserved = old_bytes
            .checked_add(total)
            .and_then(|n| n.checked_add(size))
            .ok_or_else(|| Error::limit("installation custody"))?;
        if reserved > limits.spool_bytes {
            return Err(quantity(
                output,
                "installation",
                "installation custody",
                reserved,
                limits.spool_bytes,
                "reduce generated output or the number of destinations",
            ));
        }
        Ok(reserved)
    }
}

fn validate_entries(entries: &[FileEntry], limits: &Limits) -> Result<()> {
    admit_count(
        "recovery tree entries",
        entries.len() as u64,
        limits,
        |candidate| candidate.units,
    )?;
    let mut names = BTreeMap::new();
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut storage = 0u64;
    let mut previous: Option<&str> = None;
    for e in entries {
        charge_tree_entry(&mut storage, &e.path, entry_binding_strings(e), limits)?;
        if let Some(p) = previous.filter(|p| *p >= e.path.as_str()) {
            return Err(Error::invalid(
                "recovery_inventory",
                format!(
                    "tree destinations are duplicated or out of order: {p} and {}",
                    e.path
                ),
            ));
        }
        previous = Some(&e.path);
        if let Some(other) = names.insert(destination_key(&e.path)?, e) {
            return Err(Error::invalid(
                "target_collision",
                format!(
                    "case-insensitive tree collision: {} and {}",
                    other.path, e.path
                ),
            ));
        }
        let depth = e.path.bytes().filter(|b| *b == b'/').count() as u64
            + u64::from(e.kind == EntryKind::Directory);
        tree_count(&e.path, "depth", depth, limits.depth)?;
        if e.kind == EntryKind::Directory {
            if e.copy.is_some() || e.artifact.is_some() || e.bytes != 0 || e.sha256 != EMPTY_SHA256
            {
                return Err(Error::invalid(
                    "recovery_directory",
                    "invalid directory identity",
                ));
            }
        } else {
            files += 1;
            admit_installed_files(files, limits)?;
            if e.kind == EntryKind::Opaque {
                if e.copy.is_some()
                    || e.artifact.is_some()
                    || e.identity.is_some()
                    || e.bytes != 0
                    || !e.sha256.is_empty()
                {
                    return Err(Error::invalid(
                        "recovery_inventory",
                        "opaque old entry must contain only its path",
                    ));
                }
                continue;
            }
            if let Some(copy) = &e.copy {
                copy.validate()?;
                if e.artifact.is_some()
                    || copy.length != e.bytes
                    || copy.sha256 != e.sha256
                    || copy.destination != e.path
                {
                    return Err(Error::invalid(
                        "copy_binding",
                        "journal copy identity differs from entry",
                    ));
                }
                continue;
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
    validate_parents(&names)?;
    if bytes > limits.output_bytes {
        return Err(Error::limit("recovery output bytes"));
    }
    Ok(())
}
fn validate_parents(names: &BTreeMap<String, &FileEntry>) -> Result<()> {
    for (key, e) in names {
        for (at, _) in key.match_indices('/') {
            let parent = names.get(&key[..at]).ok_or_else(|| {
                Error::invalid("recovery_directory", "missing parent directory identity")
            })?;
            if parent.kind != EntryKind::Directory || parent.path.as_str() != &e.path[..at] {
                return Err(Error::invalid(
                    "recovery_directory",
                    format!(
                        "file/directory or parent spelling conflict: {} and {}",
                        parent.path, e.path
                    ),
                ));
            }
        }
    }
    Ok(())
}
fn verify_snapshot(
    root: &Path,
    expected: &[FileEntry],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    verify_index(
        root,
        expected,
        &CopyIndex::from_entries(expected),
        limits,
        cancel,
    )
    .map(drop)
}
fn verify_index(
    root: &Path,
    expected: &[FileEntry],
    index: &CopyIndex<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<FileEntry>> {
    let tree = snapshot(root, limits, index, cancel)?;
    if !entries_equal(&tree, expected) {
        return Err(Error::invalid(
            "inventory_readback",
            "installed tree does not match the complete inventory",
        ));
    }
    Ok(tree)
}
fn sync_dir(path: &Path) -> Result<()> {
    sync_directory(path).map_err(io_error)?;
    #[cfg(test)]
    copies::meter::directory_synced();
    #[cfg(test)]
    copies::meter::SYNC_PATHS.with_borrow_mut(|log| {
        if let Some(paths) = log {
            paths.push(path.to_owned());
        }
    });
    Ok(())
}
fn sync_parent(path: &Path) -> Result<()> {
    sync_dir(
        path.parent()
            .ok_or_else(|| Error::invalid("parent", "missing directory parent"))?,
    )
}
fn sync_content(path: &Path, length: u64) -> Result<()> {
    sync_file(path).map_err(io_error)?;
    #[cfg(test)]
    copies::meter::synced(length);
    #[cfg(not(test))]
    let _ = length;
    Ok(())
}
fn sync_entries(root: &Path, entries: &[FileEntry]) -> Result<()> {
    sync_except(root, entries, |_| false)
}
fn sync_except(
    root: &Path,
    entries: &[FileEntry],
    skip: impl Fn(&FileEntry) -> bool,
) -> Result<()> {
    for entry in entries
        .iter()
        .filter(|e| e.kind != EntryKind::Directory && !skip(e))
    {
        sync_content(&root.join(&entry.path), entry.bytes)?;
    }
    for entry in entries
        .iter()
        .rev()
        .filter(|e| e.kind == EntryKind::Directory)
    {
        sync_dir(&root.join(&entry.path))?;
    }
    sync_dir(root)
}
fn write_journal(path: &Path, bytes: &[u8], hooks: &dyn InstallHooks) -> Result<()> {
    write_journal_with(path, bytes, hooks, io_error)
}

fn write_journal_with(
    path: &Path,
    bytes: &[u8],
    hooks: &dyn InstallHooks,
    map: impl Fn(std::io::Error) -> Error,
) -> Result<()> {
    // Immutable initial metadata always binds both possible complete trees.
    // No in-place phase update can destroy the recovery inventory.
    prepare_journal(path, |file| file.write_all(bytes)).map_err(&map)?;
    #[cfg(test)]
    {
        copies::meter::journal_written(bytes.len() as u64);
        copies::meter::metadata_synced();
    }
    sync_parent(path)?;
    hooks.at(InstallPoint::AfterJournalCreate).map_err(map)
}
fn prepare_journal(
    path: &Path,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let pending = path.with_extension(format!("{}.pending", std::process::id()));
    let mut file = File::create_new(&pending)?;
    let prepared = write(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let prepared =
        prepared.and_then(|()| publish_journal(&pending, path, fs::hard_link(&pending, path)));
    match prepared {
        Ok(true) => fs::remove_file(&pending)?,
        Ok(false) => (),
        Err(error) => {
            fs::remove_file(&pending)?;
            return Err(error);
        }
    }
    Ok(())
}
fn publish_journal(
    pending: &Path,
    path: &Path,
    linked: std::io::Result<()>,
) -> std::io::Result<bool> {
    #[cfg(not(target_os = "linux"))]
    let _ = (pending, path);
    // Never replace another installer's journal. Some Linux filesystems can
    // rename without replacement but do not implement hard links.
    match linked {
        Ok(()) => Ok(true),
        #[cfg(target_os = "linux")]
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::Unsupported | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            rustix::fs::renameat_with(
                rustix::fs::CWD,
                pending,
                rustix::fs::CWD,
                path,
                rustix::fs::RenameFlags::NOREPLACE,
            )
            .map(|()| false)
            .map_err(Into::into)
        }
        Err(e) => Err(e),
    }
}
fn remove_snapshot_tree(root: &Path, expected: &[FileEntry], limits: &Limits) -> Result<()> {
    verify_snapshot(root, expected, limits, &NeverCancel)?;
    fs::remove_dir_all(root).map_err(io_error)
}
fn remove_candidate_stage(root: &Path, expected: &[FileEntry], limits: &Limits) -> Result<()> {
    // Adoption is a rename, of copies and of pages staged as they were
    // accepted: a file not adopted yet (and its not-yet-created parents) is
    // absent, never verified. No partial or divergent present file is removable.
    let actual = snapshot(
        root,
        limits,
        &CopyIndex::from_entries(expected),
        &NeverCancel,
    )?;
    let removable = entries_equal(&actual, expected)
        || actual.iter().all(|e| {
            expected
                .binary_search_by(|x| x.path.cmp(&e.path))
                .is_ok_and(|i| expected.get(i) == Some(e))
        });
    if !removable {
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
    charged: u64,
    maximum_bytes: u64,
    units: u64,
    maximum_units: u64,
    maximum_depth: u64,
    unit_charge: u64,
    exceeded: Option<(&'static str, u64, u64)>,
}
impl MetadataBudget {
    fn charge<E: serde::de::Error>(&mut self, bytes: u64) -> std::result::Result<(), E> {
        self.charged = self.charged.saturating_add(bytes);
        if self.charged > self.maximum_bytes {
            self.exceeded = Some((
                "recovery metadata storage bytes",
                self.charged,
                self.maximum_bytes,
            ));
            return Err(E::custom("recovery metadata storage limit"));
        }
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
            self.budget.exceeded = Some((
                "recovery metadata depth",
                self.depth,
                self.budget.maximum_depth,
            ));
            return Err(<D::Error as serde::de::Error>::custom(
                "recovery metadata depth limit",
            ));
        }
        if self.budget.units >= self.budget.maximum_units {
            self.budget.exceeded = Some((
                "recovery metadata units",
                self.budget.units + 1,
                self.budget.maximum_units,
            ));
            return Err(<D::Error as serde::de::Error>::custom(
                "recovery metadata unit limit",
            ));
        }
        self.budget.units += 1;
        self.budget.charge::<D::Error>(self.budget.unit_charge)?;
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
    admit_count(
        "recovery metadata source bytes",
        bytes.len() as u64,
        limits,
        accounting::journal_bytes,
    )?;
    let mut budget = MetadataBudget {
        charged: 0,
        maximum_bytes: limits.memory_bytes / 4,
        units: 0,
        maximum_units: accounting::journal_units(limits),
        unit_charge: accounting::journal_unit_charge(limits),
        maximum_depth: limits.depth,
        exceeded: None,
    };
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let scan = MetadataSeed {
        budget: &mut budget,
        depth: 0,
    }
    .deserialize(&mut decoder);
    scan.map_err(|e| {
        if let Some((name, observed, allowed)) = budget.exceeded {
            quantity(
                "installation journal",
                "recovery preflight",
                name,
                observed,
                allowed,
                "reduce the number or nesting of destinations, or recover under a larger capacity",
            )
        } else {
            Error::invalid("recovery_metadata", e.to_string())
        }
    })?;
    decoder
        .end()
        .map_err(|e| Error::invalid("recovery_metadata", e.to_string()))
}
fn decode_journal(bytes: &[u8], limits: &Limits) -> Result<Journal> {
    #[derive(Deserialize)]
    struct Header<'a> {
        format: &'a str,
    }
    admit_count(
        "recovery metadata source bytes",
        bytes.len() as u64,
        limits,
        accounting::journal_bytes,
    )?;
    let header: Header<'_> = serde_json::from_slice(bytes)
        .map_err(|e| Error::invalid("recovery_metadata", e.to_string()))?;
    if !matches!(
        header.format,
        "regen.installation/2" | "regen.installation/3" | "regen.installation/4"
    ) {
        return Err(Error::invalid(
            "recovery_format",
            format!(
                "unsupported installation journal format {}; this program recovers regen.installation/2, /3 and /4; recover with the version that wrote it",
                header.format
            ),
        ));
    }
    preflight_journal(bytes, limits)?;
    let journal: Journal = serde_json::from_slice(bytes)
        .map_err(|e| Error::invalid("recovery_metadata", e.to_string()))?;
    if journal.format != "regen.installation/4"
        && journal
            .after
            .iter()
            .chain(journal.before.iter().flatten())
            .any(|e| e.kind == EntryKind::Opaque || e.identity.is_some())
    {
        return Err(Error::invalid(
            "recovery_binding",
            "entry requires regen.installation/4",
        ));
    }
    if journal.after.iter().any(|e| {
        e.kind == EntryKind::Opaque
            || (e.kind == EntryKind::File && e.artifact.is_none() && e.copy.is_none())
    }) {
        return Err(Error::invalid(
            "recovery_binding",
            "candidate file lacks both an accepted artifact and a copy binding",
        ));
    }
    Ok(journal)
}

#[test]
fn copy_journal_requires_the_version_and_preserves_wide_lengths()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let copy = CopyBinding::new(
        "asset".into(),
        u64::MAX,
        EMPTY_SHA256.into(),
        "input".into(),
    )?;
    let entries = vec![FileEntry {
        kind: EntryKind::File,
        path: copy.destination.clone(),
        bytes: copy.length,
        sha256: copy.sha256.clone(),
        artifact: None,
        copy: Some(copy.clone()),
        identity: None,
    }];
    let journal = Journal {
        format: "regen.installation/3".into(),
        output: "out".into(),
        stage: ".regen-stage-out".into(),
        backup: ".regen-old-out".into(),
        before: Some(entries.clone()),
        after: entries,
        phase: "prepared".into(),
        moves: BTreeMap::new(),
    };
    let limits = Limits::bounded();
    let wire = serde_json::to_string(&journal)?;
    assert!(!wire.contains(":18446744073709551615"));
    let decoded = decode_journal(wire.as_bytes(), &limits)?;
    for entries in [
        decoded.before.ok_or("no previous inventory")?,
        decoded.after,
    ] {
        validate_entries(&entries, &limits)?;
        assert_eq!(entries.first().and_then(|e| e.copy.as_ref()), Some(&copy));
    }
    assert!(
        decode_journal(
            wire.replace("regen.copy-binding/1", "regen.copy-binding/2")
                .as_bytes(),
            &limits
        )
        .is_err()
    );
    let mut unbound = journal;
    unbound.after.first_mut().ok_or("missing entry")?.copy = None;
    assert!(decode_journal(&serde_json::to_vec(&unbound)?, &limits).is_err());
    Ok(())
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

#[cfg(test)]
mod stream_install_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> std::io::Result<Self> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "regen-stream-install-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn private_outputs_are_refused_before_stream_staging()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let scratch = Scratch::new()?;
        let host = HostRoot::authorize(&scratch.0)?;
        for output in [".regen", ".REGEN", ".regen/locks/copies"] {
            let error = host
                .install_stream(
                    output,
                    "data",
                    &Limits::bounded(),
                    &NoFault,
                    &NeverCancel,
                    |_| Err(Error::invalid("input", "malformed input")),
                )
                .err()
                .ok_or("private output reached conversion")?;
            assert_eq!(error.code, "output");
            assert!(fs::read_dir(&scratch.0)?.next().is_none());
        }
        Ok(())
    }

    #[test]
    fn disk_refusal_and_late_conversion_failure_leave_the_old_tree()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let scratch = Scratch::new()?;
        let host = HostRoot::authorize(&scratch.0)?;
        let limits = Limits::bounded();
        let output = scratch.0.join("out");
        fs::create_dir(&output)?;
        fs::write(output.join("data"), b"previous")?;

        let error = host
            .install_stream_with_space(
                "out",
                "data",
                &limits,
                (&NoFault, &NeverCancel, true),
                |writer| writer.write_all(b"too long").map_err(io_error),
                |_, _| Ok(4),
            )
            .err()
            .ok_or("space failure was not a host refusal")?;
        assert_eq!(error.code, "output_disk_space");
        assert!(error.message.contains("needed 8 bytes"));
        assert!(error.message.contains("available 4 bytes"));

        let error = host
            .install_stream("out", "data", &limits, &NoFault, &NeverCancel, |writer| {
                writer
                    .write_all(&vec![0; crate::payload::CHUNK])
                    .map_err(io_error)?;
                Err(Error::invalid("final_record", "invalid final record"))
            })?
            .err()
            .ok_or("conversion failure was not a converter refusal")?;
        assert_eq!(error.code, "final_record");
        assert_eq!(fs::read(output.join("data"))?, b"previous");
        assert!(!scratch.0.join(".regen-stage-out.copies").exists());
        assert!(!scratch.0.join(".regen-recovery-out.json").exists());
        Ok(())
    }

    #[test]
    fn converted_bytes_and_journal_must_fit_together()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let scratch = Scratch::new()?;
        let host = HostRoot::authorize(&scratch.0)?;
        // The data fits and the journal would fit alone, but not together.
        let bytes = [42; 4096];
        let error = host
            .install_converted_with_space(
                "out",
                "data",
                &bytes,
                &Limits::bounded(),
                (&NoFault, &NeverCancel),
                |_, _| Ok(4096),
            )
            .err()
            .ok_or("space failure was not a host refusal")?;
        assert_eq!(error.code, "output_disk_space");
        assert!(!scratch.0.join("out").exists());
        assert!(!scratch.0.join(".regen-stage-out").exists());
        assert!(!scratch.0.join(".regen-recovery-out.json").exists());
        Ok(())
    }

    #[test]
    fn stream_install_replaces_an_unrelated_file_beyond_payload_budgets()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let scratch = Scratch::new()?;
        let host = HostRoot::authorize(&scratch.0)?;
        let limits = Limits {
            stream_bytes: 8,
            output_bytes: 8,
            ..Limits::bounded()
        };
        let output = scratch.0.join("out");
        fs::create_dir(&output)?;
        File::create(output.join("previous.jsonl"))?.set_len(48 * 1024)?;
        let (installed, _, _) = host.install_stream(
            "out",
            "result.csv",
            &limits,
            &NoFault,
            &NeverCancel,
            |writer| writer.write_all(b"new,data\n").map_err(io_error),
        )??;
        assert_eq!(installed.outcome, InstallOutcome::New, "{installed:?}");
        assert!(installed.synchronized && !installed.cleanup_pending);
        assert!(installed.recovery.is_none());
        assert_eq!(fs::read(output.join("result.csv"))?, b"new,data\n");
        assert_eq!(fs::read_dir(output)?.count(), 1);
        assert!(!scratch.0.join(".regen-recovery-out.json").exists());
        Ok(())
    }

    #[test]
    fn verify_read_refuses_an_unlinked_source_as_changed()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let scratch = Scratch::new()?;
        let host = HostRoot::authorize(&scratch.0)?;
        let source = Path::new("source");
        let path = scratch.0.join(source);
        fs::write(&path, b"source")?;
        let file = host.open_regular_no_follow(source)?;
        fs::remove_file(path)?;
        // Use the current handle metadata to exercise the path re-open, not the metadata comparison.
        let error = host
            .verify_read(source, &file, &file.metadata()?)
            .err()
            .ok_or("missing source was accepted")?;
        assert_eq!(error.code, "changed_source");
        assert!(error.message.contains("became unavailable during capture"));
        Ok(())
    }

    #[test]
    fn a_changed_stream_source_keeps_the_previous_installation()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        struct ChangeSource(PathBuf);
        impl InstallHooks for ChangeSource {
            fn at(&self, point: InstallPoint) -> std::io::Result<()> {
                if point == InstallPoint::AfterStageSync {
                    fs::write(&self.0, b"changed input")?;
                }
                Ok(())
            }
        }

        let scratch = Scratch::new()?;
        let host = HostRoot::authorize(&scratch.0)?;
        let source = Path::new("source");
        let path = scratch.0.join(source);
        fs::write(&path, b"input")?;
        let file = host.open_regular_no_follow(source)?;
        let initial = file.metadata()?;
        let output = scratch.0.join("out");
        fs::create_dir(&output)?;
        fs::write(output.join("result"), b"previous")?;

        let mut stage = host.stage_copies_from("out", "source", &Limits::bounded())?;
        for destination in ["result", "attachments/drawing"] {
            stage.stage_stream(destination, destination, Some(3), &NeverCancel, |writer| {
                writer.write_all(b"new").map_err(io_error)
            })?;
        }
        let observation = stage.install_streams(&NeverCancel, &ChangeSource(path), &|| {
            host.verify_read(source, &file, &initial)
        })?;
        assert_eq!(observation.outcome, InstallOutcome::Old);
        assert!(
            observation
                .error
                .as_deref()
                .is_some_and(|error| error.starts_with("changed_source:"))
        );
        assert_eq!(fs::read(output.join("result"))?, b"previous");
        assert!(!output.join("attachments").exists());
        Ok(())
    }

    #[test]
    fn stream_install_recovers_old_and_new_beyond_payload_budgets()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        struct Stop;
        impl InstallHooks for Stop {
            fn at(&self, point: InstallPoint) -> std::io::Result<()> {
                if point == InstallPoint::AfterOldRename {
                    return Err(std::io::Error::other("interrupted before new rename"));
                }
                Ok(())
            }
        }

        let scratch = Scratch::new()?;
        let host = HostRoot::authorize(&scratch.0)?;
        let limits = Limits {
            stream_bytes: 8,
            output_bytes: 8,
            spool_bytes: 8192,
            ..Limits::bounded()
        };
        let output = scratch.0.join("out/nested");
        fs::create_dir_all(&output)?;
        let old = vec![23; 48 * 1024];
        let new = vec![42; 80 * 1024];
        fs::write(output.join("data"), &old)?;
        let write = |writer: &mut dyn Write| writer.write_all(&new).map_err(io_error);
        let (interrupted, _, _) =
            host.install_stream("out", "nested/data", &limits, &Stop, &NeverCancel, write)??;
        assert_eq!(interrupted.outcome, InstallOutcome::Uncertain);
        drop(host);

        let host = HostRoot::authorize(&scratch.0)?;
        let restored = host.recover("out", RecoveryAction::RestoreOld, &limits)?;
        assert_eq!(restored.outcome, InstallOutcome::Old);
        assert_eq!(fs::read(output.join("data"))?, old);
        host.recover("out", RecoveryAction::Cleanup, &limits)?;

        let (installed, digest, length) = host.install_stream_with_space(
            "out",
            "nested/data",
            &limits,
            (&NoFault, &NeverCancel, false),
            write,
            copies::stream_available,
        )??;
        assert_eq!(installed.outcome, InstallOutcome::New, "{installed:?}");
        assert!(installed.synchronized && installed.recovery.is_some());
        assert_eq!(digest, regen_core::sha256(&new));
        assert_eq!(length, new.len() as u64);
        let closed = host.recover("out", RecoveryAction::Cleanup, &limits)?;
        assert!(closed.synchronized && !closed.cleanup_pending);
        assert_eq!(fs::read(output.join("data"))?, new);
        Ok(())
    }
}
