// SPDX-License-Identifier: Apache-2.0
//! Generated products staged on disk as they are accepted: each is a named
//! file in a private directory beside the installation's stage, on the same
//! filesystem, adopted into the stage by rename after the check a staged copy
//! gets. A product that was never adopted is removed with its payload; one a
//! killed build left behind is removed by the next build of that output.
use super::{HostRoot, Identity, copies, io_error};
use regen_core::{Cancellation, Error, Result};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// One build's private directory of staged products for one output. Its lock
/// is held while the build runs; a directory whose lock nobody holds is left
/// over from an interrupted build and is removed.
#[derive(Debug)]
pub struct PageStaging {
    directory: PathBuf,
    output: String,
    lock: Option<File>,
}
impl PageStaging {
    pub(crate) fn directory(&self) -> &Path {
        &self.directory
    }
    pub(crate) fn output(&self) -> &str {
        &self.output
    }
    /// Free bytes on the staging filesystem.
    pub(crate) fn available(&self) -> std::io::Result<u64> {
        #[cfg(test)]
        if let Some(bytes) = AVAILABLE.get() {
            return Ok(bytes);
        }
        copies::available(&self.directory)
    }
}
impl Drop for PageStaging {
    fn drop(&mut self) {
        // Payloads remove their own files first; only an empty directory goes.
        let _ = fs::remove_file(self.directory.join(LOCK));
        drop(self.lock.take());
        if fs::remove_dir(&self.directory).is_err() {
            return;
        }
        // A preview can still own another generation in this namespace.
        if let Some(area) = self.directory.parent()
            && let Ok(namespace) = File::open(area)
            && namespace.lock().is_ok()
            && let Ok(mut entries) = fs::read_dir(area)
            && entries.all(|entry| entry.is_ok_and(|e| e.file_name() == MARKER))
            && fs::remove_file(area.join(MARKER)).is_ok()
        {
            let _ = fs::remove_dir(area);
        }
    }
}
const LOCK: &str = "lock";
const OWNER: &[u8] = b"regen.page-staging/1\n";
const MARKER: &str = ".owner";

fn marker_matches(file: &mut File) -> bool {
    let mut bytes = [0; OWNER.len()];
    file.metadata()
        .is_ok_and(|m| m.is_file() && m.len() == OWNER.len() as u64)
        && file.read_exact(&mut bytes).is_ok()
        && bytes == OWNER
}
#[cfg(test)]
thread_local! {
    /// Stand-in for a filesystem with only this many free bytes.
    static AVAILABLE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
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

impl HostRoot {
    /// A payload store that stages accepted products for `output` on disk.
    /// Returns `None` when the host does not support named page staging or
    /// the staging directory would not share the output's filesystem.
    ///
    /// # Errors
    /// Refuses an invalid output and unexpected contents in the staging area.
    pub fn page_store(
        &self,
        output: &str,
        limits: &regen_core::contracts::Limits,
        custody: regen_core::ByteLedger,
    ) -> Result<Option<crate::PayloadStore>> {
        limits.validate()?;
        if cfg!(not(unix)) {
            let _ = (output, custody);
            return Ok(None);
        }
        let layout = self.layout(output)?;
        let area = self.resolve(&format!("{}.pages", layout.stage), true)?;
        let parent = area
            .parent()
            .ok_or_else(|| Error::invalid("page_stage", "missing parent"))?;
        let fresh = match private_dir(&area) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
            Err(e) => return Err(io_error(e)),
        };
        if !fs::symlink_metadata(&area).map_err(io_error)?.is_dir() {
            return Err(Error::invalid(
                "page_stage",
                format!(
                    "{} is not a staging directory; move it aside",
                    area.display()
                ),
            ));
        }
        let namespace = File::open(&area).map_err(io_error)?;
        namespace.lock().map_err(io_error)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if fs::metadata(&area).map_err(io_error)?.dev()
                != fs::metadata(parent).map_err(io_error)?.dev()
            {
                // A mount at this name is not ours to remove.
                return Ok(None);
            }
        }
        let marker = area.join(MARKER);
        if fresh {
            let mut file = File::create_new(marker).map_err(io_error)?;
            file.write_all(OWNER)
                .and_then(|()| file.sync_all())
                .map_err(io_error)?;
            super::sync_dir(&area)?;
            super::sync_parent(&area)?;
        } else {
            if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file())
                || !File::open(marker).is_ok_and(|mut f| marker_matches(&mut f))
            {
                return Err(Error::invalid(
                    "page_stage",
                    format!(
                        "{} is not a ReGen staging area; move it aside",
                        area.display()
                    ),
                ));
            }
            remove_abandoned(&area, limits)?;
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let directory = area.join(format!("{}-{nanos}", std::process::id()));
        private_dir(&directory).map_err(io_error)?;
        let mut lock = File::create_new(directory.join(LOCK)).map_err(io_error)?;
        lock.try_lock().map_err(|e| {
            Error::invalid(
                "page_stage",
                format!("{output}: page staging unavailable: {e}"),
            )
        })?;
        lock.write_all(OWNER).map_err(io_error)?;
        let staging = PageStaging {
            directory,
            output: output.to_owned(),
            lock: Some(lock),
        };
        Ok(Some(crate::PayloadStore::staging(staging, limits, custody)))
    }
}

/// Remove the staging directories of interrupted builds: those whose lock no
/// running build holds. Only payload files and the lock are expected there.
fn remove_abandoned(area: &Path, limits: &regen_core::contracts::Limits) -> Result<()> {
    for (index, entry) in fs::read_dir(area).map_err(io_error)?.enumerate() {
        let entry = entry.map_err(io_error)?;
        if entry.file_name() == MARKER {
            continue;
        }
        if index as u64 > limits.outputs || !entry.file_type().map_err(io_error)?.is_dir() {
            return Err(Error::invalid(
                "page_stage",
                format!(
                    "unexpected contents in {}; remove the directory",
                    area.display()
                ),
            ));
        }
        let directory = entry.path();
        if !fs::symlink_metadata(directory.join(LOCK)).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Ok(mut lock) = File::options()
            .read(true)
            .write(true)
            .open(directory.join(LOCK))
        else {
            continue;
        };
        if lock.try_lock().is_err() || !marker_matches(&mut lock) {
            continue;
        }
        let mut owned = Vec::new();
        for file in fs::read_dir(&directory).map_err(io_error)? {
            let file = file.map_err(io_error)?;
            let name = file.file_name();
            let name = name.to_str().unwrap_or("");
            if !file.file_type().map_err(io_error)?.is_file()
                || !(name == LOCK
                    || name
                        .strip_prefix("payload-")
                        .is_some_and(|s| s.parse::<u64>().is_ok_and(|n| n.to_string() == s)))
                || owned.len() as u64 > limits.artifacts + limits.resources + limits.streams
            {
                return Err(Error::invalid(
                    "page_stage",
                    format!(
                        "unrecognized file in {}; move the directory aside",
                        directory.display()
                    ),
                ));
            }
            owned.push(file.path());
        }
        for path in owned {
            fs::remove_file(path).map_err(io_error)?;
        }
        drop(lock);
        fs::remove_dir(&directory).map_err(io_error)?;
    }
    Ok(())
}

/// Check the file reopened for adoption against the closed spool's identity.
/// On an untested filesystem, that check does not replace hashing its bytes.
pub(super) fn verify_staged(
    path: &Path,
    identity: Option<Identity>,
    artifact: &regen_core::ArtifactStorage,
    destination: &str,
    buffer: &mut [u8],
    sync: bool,
    cancel: &dyn Cancellation,
) -> Result<()> {
    let changed = || {
        crate::changed_source(
            destination,
            "staged page changed before adoption; build again",
        )
    };
    let mut file = crate::payload::open_named(path, sync).map_err(io_error)?;
    let before = file.metadata().map_err(io_error)?;
    if before.len() != artifact.len() || Identity::observe(&before) != identity {
        return Err(changed());
    }
    if !super::trusts_file_identity(&file) {
        let digest = copies::stream(
            &mut file,
            &mut std::io::sink(),
            buffer,
            artifact.len(),
            destination,
            cancel,
        )
        .map_err(|_| changed())?;
        if digest != artifact.digest() {
            return Err(changed());
        }
        super::check_source(
            destination,
            &before,
            &file.metadata().map_err(io_error)?,
            "while verifying a staged page",
        )?;
    }
    if sync {
        file.sync_all().map_err(io_error)?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
pub(super) mod tests {
    use super::*;
    use crate::{
        AcceptedGeneration, DeclarationStorage, StagingSink,
        host::{InstallHooks, InstallOutcome, InstallPoint, RecoveryAction},
    };
    use regen_core::{BindingStorage, ByteLedger, OutputSink, contracts::Limits};

    type Test = std::result::Result<(), Box<dyn std::error::Error>>;
    struct Root(PathBuf);
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    /// The temporary directory, then each directory in `REGEN_IDENTITY_TEST_ROOTS`.
    fn filesystems() -> Vec<PathBuf> {
        let mut roots = vec![std::env::temp_dir()];
        if let Some(list) = std::env::var_os("REGEN_IDENTITY_TEST_ROOTS") {
            roots.extend(std::env::split_paths(&list).filter(|p| !p.as_os_str().is_empty()));
        }
        roots
    }
    fn root(base: &Path) -> std::io::Result<Root> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = base.join(format!(
            "regen-pages-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        fs::create_dir(path.join("out"))?;
        fs::write(path.join("out/index.html"), b"old page")?;
        Ok(Root(path))
    }
    fn declaration() -> DeclarationStorage {
        DeclarationStorage::new(
            "page",
            "page",
            "text/plain",
            BindingStorage::new("fixture.page/1", "1.0.0", "0".repeat(64)).unwrap(),
            1 << 20,
        )
        .unwrap()
    }
    pub(in crate::host) fn staged(host: &HostRoot, bytes: &[u8]) -> Result<AcceptedGeneration> {
        let limits = Limits::bounded();
        let store = host
            .page_store("out", &limits, ByteLedger::new(limits.spool_bytes))?
            .ok_or_else(|| Error::missing("page staging on the output filesystem"))?;
        page_in(store, bytes)
    }

    fn page_in(store: crate::PayloadStore, bytes: &[u8]) -> Result<AcceptedGeneration> {
        let limits = Limits::bounded();
        let declarations = [declaration()];
        let mut sink = StagingSink::with_store(&declarations, &limits, store)?;
        let stream = declarations[0]
            .with_view(|d| sink.begin(d))
            .map_err(|e| Error::limit(format!("{e:?}")))?;
        // A refused write leaves its cause for `finish` to return.
        if sink.write(stream, bytes).is_ok() {
            sink.end(stream)
                .map_err(|e| Error::limit(format!("{e:?}")))?;
        }
        sink.finish("pages")
    }
    pub(in crate::host) fn destinations() -> Vec<(String, String)> {
        vec![("page".into(), "index.html".into())]
    }

    #[test]
    fn releasing_one_generation_preserves_other_staged_pages() -> Test {
        let dir = root(&std::env::temp_dir())?;
        let host = HostRoot::authorize(&dir.0)?;
        let first = staged(&host, b"first")?;
        let second = staged(&host, b"second")?;
        drop(first);
        let page = second.get("page").ok_or("missing second page")?;
        assert_eq!(
            page.read_bytes(64, &regen_core::NeverCancel)?.as_ref(),
            b"second"
        );
        drop(second);
        assert!(!dir.0.join(".regen-stage-out.pages").try_exists()?);
        Ok(())
    }

    #[test]
    fn custody_unowned_page_area_is_left_intact() -> Test {
        let dir = root(&std::env::temp_dir())?;
        let unrelated = dir.0.join(".regen-stage-out.pages/unrelated");
        fs::create_dir_all(&unrelated)?;
        fs::write(unrelated.join("lock"), b"application lock")?;
        fs::write(unrelated.join("payload-1"), b"application data")?;
        let host = HostRoot::authorize(&dir.0)?;
        assert!(staged(&host, b"new page").is_err());
        assert_eq!(fs::read(unrelated.join("payload-1"))?, b"application data");
        assert_eq!(fs::read(unrelated.join("lock"))?, b"application lock");
        Ok(())
    }

    #[test]
    fn custody_page_edit_after_sync_preserves_previous_output() -> Test {
        struct Edit(PathBuf, InstallPoint);
        impl InstallHooks for Edit {
            fn at(&self, point: InstallPoint) -> std::io::Result<()> {
                if point == self.1 {
                    fs::write(&self.0, b"bad page")?;
                }
                Ok(())
            }
        }
        let mut cases = vec![(
            InstallPoint::AfterStageSync,
            ".regen-stage-out/index.html",
            false,
        )];
        if cfg!(target_os = "linux") {
            for opaque in [false, true] {
                cases.push((InstallPoint::BeforeReadback, "out/index.html", opaque));
            }
        }
        for (point, path, opaque) in cases {
            let dir = root(&std::env::temp_dir())?;
            let host = HostRoot::authorize(&dir.0)?;
            let generation = staged(&host, b"new page")?;
            let limits = Limits::bounded();
            let hook = Edit(dir.0.join(path), point);
            let result = if opaque {
                fs::write(dir.0.join("out/unknown"), b"keep")?;
                host.stage_copies("out", &limits)?.install(
                    &generation,
                    &destinations(),
                    &[],
                    &regen_core::NeverCancel,
                    &hook,
                )?
            } else {
                host.install_with(&generation, &destinations(), "out", &limits, &hook)?
            };
            assert!(!result.synchronized);
            assert_eq!(fs::read(dir.0.join("out/index.html"))?, b"old page");
            if point == InstallPoint::BeforeReadback {
                assert_eq!(
                    host.recover("out", RecoveryAction::Observe, &limits)?
                        .outcome,
                    InstallOutcome::Old
                );
                let cleaned = host.recover("out", RecoveryAction::Cleanup, &limits)?;
                assert!(cleaned.synchronized && !cleaned.cleanup_pending);
                assert_eq!(cleaned.outcome, InstallOutcome::Old);
                assert!(!dir.0.join(".regen-recovery-out.json").exists());
                if opaque {
                    assert_eq!(fs::read(dir.0.join("out/unknown"))?, b"keep");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn rendered_pages_require_local_witness_and_non_verifying_mode() -> Test {
        use super::super::{NoFault, trusts_file_identity};
        use std::os::unix::fs::MetadataExt;
        let limits = Limits::bounded();
        for base in filesystems() {
            let dir = root(&base)?;
            let host = HostRoot::authorize(&dir.0)?;
            let path = dir.0.join("out/index.html");
            let trusted = trusts_file_identity(&File::open(&path)?);
            let gen1 = staged(&host, b"content")?;
            let (_, report) = host.stage_copies("out", &limits)?.install_and_clean(
                &gen1,
                &destinations(),
                &[],
                &regen_core::NeverCancel,
                &NoFault,
            )?;
            let metadata = &gen1.get("page").ok_or("missing page")?.metadata;
            let saved = serde_json::to_vec(&report.generated)?;
            let inode = path.metadata()?.ino();
            for (witness, full) in [(true, false), (false, false), (true, true)] {
                let mut receipts: Vec<super::super::InstalledCopy> =
                    serde_json::from_slice(&saved)?;
                let mut stage = host.stage_copies("out", &limits)?;
                if full {
                    stage.verify_all()?;
                }
                if witness {
                    stage.witness_inventory(receipts.iter_mut());
                }
                let store = stage
                    .generated_store(&limits, ByteLedger::new(limits.spool_bytes))?
                    .ok_or("no page store")?;
                store.select_generated("index.html", metadata)?;
                let generation = page_in(store, b"content")?;
                let retained = trusted && witness && !full;
                let page = generation.get("page").ok_or("page not accepted")?;
                assert_eq!(page.payload.staged().is_none(), retained);
                let (obs, report) = stage.install_and_clean(
                    &generation,
                    &destinations(),
                    &[],
                    &regen_core::NeverCancel,
                    &NoFault,
                )?;
                assert_eq!(obs.outcome, InstallOutcome::Unchanged);
                assert_eq!(
                    (report.recognized, report.read),
                    (u64::from(retained), u64::from(!retained))
                );
                assert_eq!(path.metadata()?.ino(), inode);
            }
        }
        Ok(())
    }

    #[test]
    fn interrupted_kept_page_moves_recover_in_either_direction() -> Test {
        use super::super::{NoFault, trusts_file_identity};
        struct Stop;
        impl InstallHooks for Stop {
            fn at(&self, point: InstallPoint) -> std::io::Result<()> {
                if point == InstallPoint::BeforeNewRename {
                    Err(std::io::Error::other("stop before publication"))
                } else {
                    Ok(())
                }
            }
        }
        let limits = Limits::bounded();
        for base in filesystems() {
            for action in [RecoveryAction::RestoreOld, RecoveryAction::FinishNew] {
                let dir = root(&base)?;
                let host = HostRoot::authorize(&dir.0)?;
                if !trusts_file_identity(&File::open(dir.0.join("out/index.html"))?) {
                    continue;
                }
                let first = staged(&host, b"content")?;
                let (_, mut report) = host.stage_copies("out", &limits)?.install_and_clean(
                    &first,
                    &destinations(),
                    &[],
                    &regen_core::NeverCancel,
                    &NoFault,
                )?;
                fs::write(dir.0.join("asset"), b"new asset")?;
                let mut stage = host.stage_copies("out", &limits)?;
                stage.witness_inventory(report.generated.iter_mut());
                let store = stage
                    .generated_store(&limits, ByteLedger::new(limits.spool_bytes))?
                    .ok_or("no page store")?;
                store.select_generated(
                    "index.html",
                    &first.get("page").ok_or("first page missing")?.metadata,
                )?;
                let page = page_in(store, b"content")?;
                assert!(
                    page.get("page")
                        .ok_or("page missing")?
                        .payload
                        .retained
                        .is_some()
                );
                stage.stage_file("asset", "asset", "asset", &regen_core::NeverCancel)?;
                let interrupted =
                    stage.install(&page, &destinations(), &[], &regen_core::NeverCancel, &Stop)?;
                assert!(interrupted.cleanup_pending && !interrupted.synchronized);
                assert!(host.recover("out", action, &limits)?.synchronized);
                let clean = host.recover("out", RecoveryAction::Cleanup, &limits)?;
                assert!(clean.synchronized && !clean.cleanup_pending);
                assert_eq!(fs::read(dir.0.join("out/index.html"))?, b"content");
                assert_eq!(
                    dir.0.join("out/asset").exists(),
                    action == RecoveryAction::FinishNew
                );
            }
        }
        Ok(())
    }

    #[test]
    fn a_page_is_adopted_by_rename_and_leaves_no_staging_behind() -> Test {
        for base in filesystems() {
            let dir = root(&base)?;
            let host = HostRoot::authorize(&dir.0)?;
            let generation = staged(&host, b"new page")?;
            let (path, _) = generation
                .get("page")
                .and_then(|a| a.payload.staged())
                .ok_or("not staged")?;
            #[cfg(unix)]
            let inode = {
                use std::os::unix::fs::MetadataExt;
                fs::metadata(path)?.ino()
            };
            let installed =
                host.install(&generation, &destinations(), "out", &Limits::bounded())?;
            assert_eq!(installed.outcome, InstallOutcome::New);
            host.recover("out", RecoveryAction::Cleanup, &Limits::bounded())?;
            assert_eq!(fs::read(dir.0.join("out/index.html"))?, b"new page");
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                assert_eq!(fs::metadata(dir.0.join("out/index.html"))?.ino(), inode);
            }
            drop(generation);
            assert!(!dir.0.join(".regen-stage-out.pages").try_exists()?);
        }
        Ok(())
    }

    #[test]
    fn a_staged_page_changed_by_another_process_is_refused_before_the_swap() -> Test {
        for base in filesystems() {
            let dir = root(&base)?;
            let host = HostRoot::authorize(&dir.0)?;
            let generation = staged(&host, b"new page")?;
            let (path, _) = generation
                .get("page")
                .and_then(|a| a.payload.staged())
                .ok_or("not staged")?;
            // Same length, other bytes: only identity or a hash can tell.
            std::thread::sleep(std::time::Duration::from_millis(5));
            fs::write(path, b"bad page")?;
            let observation =
                host.install(&generation, &destinations(), "out", &Limits::bounded())?;
            assert_eq!(
                observation.outcome,
                InstallOutcome::Old,
                "{}: {observation:?}",
                base.display()
            );
            assert!(
                observation
                    .error
                    .as_deref()
                    .is_some_and(|e| e.contains("staged page changed before adoption")),
                "{observation:?}"
            );
            assert_eq!(fs::read(dir.0.join("out/index.html"))?, b"old page");
            let cleaned = host.recover("out", RecoveryAction::Cleanup, &Limits::bounded())?;
            assert_eq!(cleaned.outcome, InstallOutcome::Old, "{cleaned:?}");
            assert_eq!(fs::read(dir.0.join("out/index.html"))?, b"old page");
        }
        Ok(())
    }

    #[test]
    fn a_completed_page_read_refuses_a_replaced_staging_file() -> Test {
        let dir = root(&std::env::temp_dir())?;
        let host = HostRoot::authorize(&dir.0)?;
        let generation = staged(&host, b"new page")?;
        let page = generation.get("page").ok_or("missing page")?;
        let (path, _) = page.payload.staged().ok_or("not staged")?;
        let mut prefix = [0; 3];
        assert_eq!(
            page.read_at(0, &mut prefix)
                .map_err(crate::payload::read_error)?,
            3
        );
        assert_eq!(&prefix, b"new");

        fs::rename(path, dir.0.join("original-page"))?;
        fs::write(path, b"bad page")?;
        assert!(matches!(
            page.read_at(0, &mut prefix),
            Err(regen_core::ReadError::ChangedBytes)
        ));
        Ok(())
    }

    #[test]
    fn a_disk_too_small_for_staged_pages_is_refused_with_both_numbers() -> Test {
        let dir = root(&std::env::temp_dir())?;
        let host = HostRoot::authorize(&dir.0)?;
        AVAILABLE.set(Some(1000));
        let refused = staged(&host, &[b'x'; 4096]);
        AVAILABLE.set(None);
        let message = format!("{:?}", refused.err().ok_or("accepted")?);
        assert!(message.contains("needed 4096, available 1000"), "{message}");
        assert!(
            message.contains("free space on the output filesystem"),
            "{message}"
        );
        assert_eq!(fs::read(dir.0.join("out/index.html"))?, b"old page");
        assert!(!dir.0.join(".regen-stage-out").exists());
        Ok(())
    }

    #[test]
    fn an_interruption_at_each_installation_point_recovers_one_whole_tree() -> Test {
        struct At(InstallPoint);
        impl InstallHooks for At {
            fn at(&self, point: InstallPoint) -> std::io::Result<()> {
                if point == self.0 {
                    Err(std::io::Error::other("interrupted"))
                } else {
                    Ok(())
                }
            }
        }
        for base in filesystems() {
            for with_copy in [false, true] {
                for point in [
                    InstallPoint::AfterJournalCreate,
                    InstallPoint::BeforeStageFile,
                    InstallPoint::BeforeAdoptionSync,
                    InstallPoint::AfterStageSync,
                    InstallPoint::AfterOldRename,
                    InstallPoint::AfterNewRename,
                    InstallPoint::BeforeParentSync,
                    InstallPoint::BeforeReadback,
                    InstallPoint::BeforeCleanup,
                ] {
                    let dir = root(&base)?;
                    let host = HostRoot::authorize(&dir.0)?;
                    let limits = Limits::bounded();
                    let generation = staged(&host, b"new page")?;
                    let observation = if with_copy {
                        fs::write(dir.0.join("photo.jpg"), b"photo")?;
                        let mut stage = host.stage_copies("out", &limits)?;
                        stage.stage_file(
                            "photo.jpg",
                            "photo.jpg",
                            "photo.jpg",
                            &regen_core::NeverCancel,
                        )?;
                        stage.install(
                            &generation,
                            &destinations(),
                            &[],
                            &regen_core::NeverCancel,
                            &At(point),
                        )?
                    } else {
                        host.install_with(&generation, &destinations(), "out", &limits, &At(point))?
                    };
                    drop(generation);
                    if observation.recovery.is_none() {
                        // The point was not reached on this route.
                        assert!(observation.synchronized, "{point:?}: {observation:?}");
                    } else {
                        let action = match host
                            .recover("out", RecoveryAction::Observe, &limits)?
                            .outcome
                        {
                            InstallOutcome::Old => RecoveryAction::RestoreOld,
                            _ => RecoveryAction::FinishNew,
                        };
                        host.recover("out", action, &limits)?;
                        host.recover("out", RecoveryAction::Cleanup, &limits)?;
                    }
                    let page = fs::read(dir.0.join("out/index.html"))?;
                    let copied = dir.0.join("out/photo.jpg");
                    if page == b"new page" {
                        assert_eq!(copied.exists(), with_copy, "{point:?}");
                    } else {
                        assert_eq!(page, b"old page", "{point:?}: {observation:?}");
                        assert!(!copied.exists(), "{point:?}");
                    }
                    for left in [
                        ".regen-stage-out",
                        ".regen-old-out",
                        ".regen-recovery-out.json",
                        ".regen-stage-out.copies",
                    ] {
                        assert!(
                            !dir.0.join(left).exists(),
                            "{point:?} {with_copy}: {left} remains"
                        );
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(all(test, not(unix)))]
#[test]
fn pages_fall_back_to_memory() -> Result<()> {
    let host = HostRoot::authorize(&std::env::temp_dir())?;
    let limits = regen_core::contracts::Limits::bounded();
    assert!(
        host.page_store(
            "out",
            &limits,
            regen_core::ByteLedger::new(limits.spool_bytes)
        )?
        .is_none()
    );
    Ok(())
}
