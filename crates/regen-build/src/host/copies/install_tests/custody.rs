// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::host::{InstalledCopy, trusts_file_identity};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

fn counts() -> [u64; 8] {
    super::super::meter::counts()
}
fn delta(before: [u64; 8]) -> [u64; 8] {
    let mut change = counts();
    for (now, then) in change.iter_mut().zip(before) {
        *now = now.saturating_sub(then);
    }
    change
}
const HASHED: usize = 2;
const SYNCED_BYTES: usize = 3;
const DIRECTORY_SYNCS: usize = 5;
const FILESYSTEM_SYNCS: usize = 6;

#[test]
fn regular_file_open_stays_beneath_the_root() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    fs::create_dir(root.0.join("data"))?;
    fs::write(root.0.join("data/page"), b"page")?;
    assert_eq!(
        host.open_regular_no_follow(Path::new("data/page"))?
            .metadata()?
            .len(),
        4
    );
    for path in ["data", "../page", "/page"] {
        assert!(host.open_regular_no_follow(Path::new(path)).is_err());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("data", root.0.join("alias"))?;
        std::os::unix::fs::symlink("data/page", root.0.join("link"))?;
        for path in ["alias/page", "link"] {
            assert!(host.open_regular_no_follow(Path::new(path)).is_err());
        }
    }
    Ok(())
}

#[test]
fn journal_collision_keeps_the_original_and_allows_retry() -> Test {
    let root = Root::new()?;
    let path = root.0.join("receipt.json");
    assert!(
        crate::host::prepare_journal(&path, |file| {
            std::io::Write::write_all(file, b"partial")?;
            Err(std::io::ErrorKind::StorageFull.into())
        })
        .is_err()
    );
    assert!(!path.exists());
    fs::write(&path, b"old")?;
    assert!(crate::host::write_journal(&path, b"new", &NoFault).is_err());
    assert_eq!(fs::read(&path)?, b"old");
    fs::remove_file(&path)?;
    crate::host::write_journal(&path, b"new", &NoFault)?;
    assert_eq!(fs::read(path)?, b"new");
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn journal_rename_fallback_never_overwrites() -> Test {
    let root = Root::new()?;
    let target = root.0.join("journal");
    let pending = root.0.join("pending");
    let publish = || {
        crate::host::publish_journal(
            &pending,
            &target,
            Err(std::io::ErrorKind::Unsupported.into()),
        )
    };
    fs::write(&pending, b"old")?;
    assert!(!publish()?);
    fs::write(&pending, b"new")?;
    assert_eq!(
        publish().err().ok_or("replaced existing journal")?.kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(target)?, b"old");
    assert_eq!(fs::read(pending)?, b"new");
    Ok(())
}

/// Install `sources` (source, destination) into `out` and return the receipts.
fn install(
    host: &HostRoot,
    sources: &[(&str, &str)],
) -> Result<Vec<InstalledCopy>, Box<dyn std::error::Error>> {
    let limits = Limits::bounded();
    let mut stage = host.stage_copies("out", &limits)?;
    for (source, destination) in sources {
        stage.stage_file(source, source, destination, &NeverCancel)?;
    }
    let (result, report) =
        stage.install_and_clean(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)?;
    assert!(
        result.synchronized && result.recovery.is_none(),
        "{result:?}"
    );
    Ok(report.installed)
}

#[test]
fn removing_the_last_copy_does_not_charge_it_as_generated_output() -> Test {
    let mut limits = Limits::bounded();
    limits.stream_bytes = 16;
    for keep_receipt in [false, true] {
        let root = Root::new()?;
        let host = HostRoot::authorize(&root.0)?;
        fs::write(root.0.join("media"), [42; 32])?;
        let previous = install(&host, &[("media", "last")])?;
        let bindings: Vec<_> = previous
            .into_iter()
            .filter(|_| keep_receipt)
            .map(|r| r.binding)
            .collect();
        let (obs, report) = host.stage_copies("out", &limits)?.install_and_clean(
            &generated(&limits)?,
            &[],
            &bindings,
            &NeverCancel,
            &NoFault,
        )?;
        assert_eq!(obs.outcome, InstallOutcome::New);
        assert!(!root.0.join("out/last").exists());
        assert_eq!((report.read, report.recognized), (0, 0));
    }
    Ok(())
}

#[test]
fn full_verification_restages_a_copy_whose_bytes_differ_from_its_receipt() -> Test {
    for base in filesystems() {
        let root = Root::new_in(&base)?;
        let host = HostRoot::authorize(&root.0)?;
        let limits = Limits::bounded();
        fs::write(root.0.join("src"), b"good!")?;
        let receipts = install(&host, &[("src", "a")])?;
        let path = root.0.join("out/a");
        let trusted = trusts_file_identity(&fs::File::open(&path)?);
        // The stored identity matches the installed file; the stored digest
        // does not: the storage returned other bytes than were installed.
        let mut receipt = receipts.first().ok_or("no receipt")?.clone();
        receipt.binding =
            CopyBinding::new("a".into(), 5, regen_core::sha256(b"other"), "src".into())?;
        assert_eq!(receipt.identity.is_some(), trusted);
        if trusted {
            // Without full verification the identity stands for the bytes (E5).
            let mut stage = host.stage_copies("out", &limits)?;
            assert!(stage.stage_installed(&receipt, &NeverCancel)?);
            assert!(stage.verify_all().is_err());
            assert!(
                stage
                    .install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)
                    .is_err()
            );
            let mut persisted: InstalledCopy =
                serde_json::from_slice(&serde_json::to_vec(&receipt)?)?;
            let mut stage = host.stage_copies("out", &limits)?;
            stage.witness_inventory(std::iter::once(&mut persisted));
            assert!(!stage.stage_installed(&persisted, &NeverCancel)?);
        }
        fs::write(root.0.join("source"), b"other")?;
        let mut stage = host.stage_copies("out", &limits)?;
        stage.verify_all()?;
        assert!(!stage.stage_installed(&receipt, &NeverCancel)?);
        stage.stage_file("source", "src", "a", &NeverCancel)?;
        let (result, report) = stage.install_and_clean(
            &generated(&limits)?,
            &[],
            std::slice::from_ref(&receipt.binding),
            &NeverCancel,
            &NoFault,
        )?;
        assert_eq!(result.outcome, InstallOutcome::New);
        assert!(result.synchronized);
        assert_eq!((report.read, report.recognized, report.renamed), (1, 0, 0));
        assert_eq!(fs::read(&path)?, b"other");
    }
    Ok(())
}

/// Hash passes over each fresh and each reused byte of one installation.
#[test]
fn hash_passes_per_fresh_and_reused_byte() -> Test {
    const LENGTH: u64 = 3000;
    for base in filesystems() {
        let root = Root::new_in(&base)?;
        let host = HostRoot::authorize(&root.0)?;
        let limits = Limits::bounded();
        fs::write(root.0.join("src"), vec![7; usize::try_from(LENGTH)?])?;
        let start = counts();
        let mut stage = host.stage_copies("out", &limits)?;
        stage.stage_file("src", "src", "assets/a", &NeverCancel)?;
        let (installed, fresh_report) =
            stage.install_and_clean(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)?;
        assert!(installed.synchronized);
        let fresh = delta(start)[HASHED] / LENGTH;
        let trusted = trusts_file_identity(&fs::File::open(root.0.join("out/assets/a"))?);
        let start = counts();
        let mut stage = host.stage_copies("out", &limits)?;
        let old = fresh_report.installed.first().ok_or("no receipt")?;
        assert!(stage.stage_installed(old, &NeverCancel)?);
        stage.retarget(0, "moved/a")?;
        let (result, report) = stage.install_and_clean(
            &generated(&limits)?,
            &[],
            std::slice::from_ref(&old.binding),
            &NeverCancel,
            &NoFault,
        )?;
        assert!(result.synchronized && report.renamed == 1);
        let reused = delta(start)[HASHED] / LENGTH;
        println!(
            "{}: identity trusted {trusted}: {fresh} hash passes per fresh byte, {reused} per reused byte",
            base.display()
        );
        // Fresh, untrusted: bind the transfer, verify the stage on either side
        // of the barrier, verify the output. Reused: receipt admission, old
        // snapshot, old pre-swap check, adoption from backup, final readback.
        if trusted {
            assert_eq!((fresh, reused), (1, 0));
        } else {
            assert_eq!((fresh, reused), (4, 5));
        }
    }
    Ok(())
}

thread_local! {
    static REWRITTEN: Cell<Option<bool>> = const { Cell::new(None) };
}
/// A write landing just after the readback compared the file's state.
fn rewrite_once(path: &Path) {
    if path.parent().and_then(Path::file_name) == Some("out".as_ref()) && REWRITTEN.get().is_none()
    {
        REWRITTEN.set(Some(fs::write(path, b"BBBBB").is_ok()));
    }
}

#[test]
fn a_leftover_lock_does_not_authorize_an_unrelated_directory() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    drop(host.stage_copies("out", &limits)?);
    assert!(host.stage_copies("out.pages", &limits).is_err());
    let foreign = root.0.join(".regen-stage-out.copies");
    fs::create_dir(&foreign)?;
    fs::write(foreign.join("0"), b"unrelated")?;
    assert!(host.stage_copies("out", &limits).is_err());
    assert!(
        host.recover("out", RecoveryAction::Cleanup, &limits)
            .is_err()
    );
    assert_eq!(fs::read(foreign.join("0"))?, b"unrelated");
    assert!(
        host.stage_copies(".regen-stage-out.pages", &limits)
            .is_err()
    );
    Ok(())
}

#[test]
fn adoption_does_not_bind_old_bytes_to_a_new_identity() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    fs::write(root.0.join("src"), b"AAAAA")?;
    install(&host, &[("src", "old")])?;
    let mut stage = host.stage_copies("out", &limits)?;
    stage.stage_file("src", "src", "new", &NeverCancel)?;
    super::super::meter::AFTER_ADOPT.set(Some(|p| assert!(fs::write(p, b"BBBBB").is_ok())));
    let obs = stage.install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)?;
    assert_eq!(obs.outcome, InstallOutcome::Old);
    assert_eq!(fs::read(root.0.join("out/old"))?, b"AAAAA");
    assert!(!root.0.join("out/new").exists());
    Ok(())
}

#[test]
fn the_recorded_identity_is_the_one_whose_bytes_were_read() -> Test {
    for base in filesystems() {
        let root = Root::new_in(&base)?;
        let host = HostRoot::authorize(&root.0)?;
        let limits = Limits::bounded();
        fs::write(root.0.join("src"), b"AAAAA")?;
        let mut stage = host.stage_copies("out", &limits)?;
        stage.verify_all()?;
        stage.stage_file("src", "src", "a", &NeverCancel)?;
        REWRITTEN.set(None);
        super::super::meter::AFTER_READBACK.set(Some(rewrite_once));
        let installed =
            stage.install_and_clean(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault);
        super::super::meter::AFTER_READBACK.set(None);
        let (result, report) = installed?;
        assert!(REWRITTEN.get() == Some(true) && result.synchronized);
        assert_eq!(fs::read(root.0.join("out/a"))?, b"BBBBB");
        let receipt = report.installed.first().ok_or("no receipt")?;
        let mut stage = host.stage_copies("out", &limits)?;
        assert!(!stage.stage_installed(receipt, &NeverCancel)?);
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn special_files_at_installed_paths_are_not_opened() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    fs::write(root.0.join("src"), b"asset")?;
    let receipt = install(&host, &[("src", "a")])?
        .first()
        .ok_or("no receipt")?
        .clone();
    drop(host);
    let path = root.0.join("out/a");
    fs::remove_file(&path)?;
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .status()?
            .success()
    );
    for link in [false, true] {
        if link {
            fs::remove_file(&path)?;
            std::os::unix::fs::symlink(root.0.join("src"), &path)?;
        }
        let (sender, answer) = std::sync::mpsc::channel();
        let (dir, old) = (root.0.clone(), receipt.clone());
        std::thread::spawn(move || {
            let reused = (|| -> regen_core::Result<bool> {
                let host = HostRoot::authorize(&dir)?;
                let mut stage = host.stage_copies("out", &Limits::bounded())?;
                stage.stage_installed(&old, &NeverCancel)
            })();
            let _ = sender.send(reused.map_err(|e| e.to_string()));
        });
        let reused = answer
            .recv_timeout(std::time::Duration::from_secs(20))
            .map_err(|e| format!("stage_installed blocked on a special file: {e}"))?;
        // Path resolution already refuses a link by name; a FIFO is not reused.
        match reused {
            Ok(reused) => assert!(!reused, "link {link}"),
            Err(error) => assert!(link && error.contains("symlink"), "{error}"),
        }
    }
    Ok(())
}

#[test]
fn copy_sync_errors_preserve_old_output() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    fs::write(root.0.join("src"), b"old")?;
    install(&host, &[("src", "old")])?;
    let mut stage = host.stage_copies("out", &limits)?;
    fs::write(root.0.join("empty"), b"")?;
    super::super::meter::SYNC_ERROR.set(true);
    let refused = stage.stage_file("empty", "empty", "new", &NeverCancel);
    super::super::meter::SYNC_ERROR.set(false);
    assert!(refused.is_err());
    drop(stage);
    let mut stage = host.stage_copies("out", &limits)?;
    if stage.filesystem.is_some() {
        for i in 0..super::super::FILESYSTEM_SYNC_FILES {
            stage.stage_file("src", "src", &format!("new-{i}"), &NeverCancel)?;
        }
        super::super::meter::SYNC_ERROR.set(true);
        let stopped = stage.install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault);
        super::super::meter::SYNC_ERROR.set(false);
        assert!(
            stopped?
                .error
                .is_some_and(|s| s.contains("filesystem sync failed"))
        );
    }
    assert_eq!(fs::read(root.0.join("out/old"))?, b"old");
    Ok(())
}

#[test]
fn custody_identical_stage_does_not_hide_the_opaque_old_tree() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    fs::write(root.0.join("src"), b"asset")?;
    install(&host, &[("src", "a")])?;
    let mut stage = host.stage_copies("out", &limits)?;
    stage.stage_file("src", "src", "a", &NeverCancel)?;
    let stopped = stage.install(
        &generated(&limits)?,
        &[],
        &[],
        &NeverCancel,
        &Stop {
            point: InstallPoint::AfterStageSync,
            skip: Cell::new(0),
        },
    )?;
    assert!(!stopped.synchronized);
    assert_eq!(
        host.recover("out", RecoveryAction::Observe, &limits)?
            .outcome,
        InstallOutcome::Old
    );
    assert!(
        host.recover("out", RecoveryAction::RestoreOld, &limits)?
            .synchronized
    );
    assert_eq!(fs::read(root.0.join("out/a"))?, b"asset");
    Ok(())
}

#[test]
fn restoring_after_the_opaque_old_tree_was_removed_is_refused() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    fs::write(root.0.join("src"), b"asset")?;
    install(&host, &[("src", "a")])?;
    fs::write(root.0.join("next"), b"fresh")?;
    let mut stage = host.stage_copies("out", &limits)?;
    stage.stage_file("next", "next", "a", &NeverCancel)?;
    // No previous inventory: the old tree is journalled as opaque paths. The
    // retained variant keeps the journal after the backup was removed.
    let result = stage.install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)?;
    assert!(result.synchronized && result.recovery.is_some());
    assert!(!root.0.join(".regen-old-out").exists());
    let error = host
        .recover("out", RecoveryAction::RestoreOld, &limits)
        .err()
        .ok_or("reported the new tree as the restored old one")?;
    assert!(error.message.contains("no verified backup"), "{error}");
    assert_eq!(
        host.recover("out", RecoveryAction::Observe, &limits)?
            .outcome,
        InstallOutcome::New
    );
    let cleaned = host.recover("out", RecoveryAction::Cleanup, &limits)?;
    assert_eq!(cleaned.outcome, InstallOutcome::New);
    assert!(cleaned.synchronized && cleaned.recovery.is_none());
    assert_eq!(fs::read(root.0.join("out/a"))?, b"fresh");
    Ok(())
}

#[test]
fn an_existing_output_beyond_the_walk_limits_names_the_directory() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let mut limits = Limits::bounded();
    limits.outputs = 3;
    fs::create_dir(root.0.join("out"))?;
    for i in 0..5 {
        fs::write(root.0.join(format!("out/old-{i}")), b"x")?;
    }
    fs::write(root.0.join("src"), b"asset")?;
    let mut stage = host.stage_copies("out", &limits)?;
    stage.stage_file("src", "src", "a", &NeverCancel)?;
    let error = stage
        .install_and_clean(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)
        .err()
        .ok_or("oversized old output accepted")?;
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert!(
        error
            .message
            .ends_with("move or delete the output directory out to rebuild from scratch"),
        "{error}"
    );
    assert!(
        error
            .message
            .contains("installed files: observed 4, allowed 3")
    );
    assert!(!error.message.contains("destination paths"));
    assert!(root.0.join("out/old-4").exists());
    Ok(())
}

#[cfg(unix)]
fn move_kill_child(path: &Path) -> Test {
    let limits = Limits::bounded();
    let host = HostRoot::authorize(path)?;
    let receipts: Vec<InstalledCopy> =
        serde_json::from_slice(&fs::read(path.join("receipts.json"))?)?;
    let mut stage = host.stage_copies("out", &limits)?;
    for receipt in &receipts {
        assert!(stage.stage_installed(receipt, &NeverCancel)?);
    }
    stage.stage_file("three", "three", "c", &NeverCancel)?;
    let point = [
        InstallPoint::BeforeStageFile,
        InstallPoint::BeforeAdoptionSync,
        InstallPoint::BeforeNewRename,
    ]
    .into_iter()
    .find(|p| Some(format!("{p:?}")) == std::env::var("REGEN_MOVE_POINT").ok())
    .ok_or("unknown interruption")?;
    let previous: Vec<_> = receipts.iter().map(|r| r.binding.clone()).collect();
    stage.install(
        &crate::host::pages::tests::staged(&host, b"new page")?,
        &crate::host::pages::tests::destinations(),
        &previous,
        &NeverCancel,
        &Stop {
            point,
            skip: Cell::new(std::env::var("REGEN_MOVE_SKIP")?.parse()?),
        },
    )?;
    Err("interruption hook did not fire".into())
}

/// A process killed while installed files move between the old output and
/// the stage: before the first move, between moves, and after the last move
/// before the moves' directories are synced and the stage is renamed. And
/// killed after the fresh copies' renames, before their sync.
#[cfg(unix)]
#[test]
fn killed_moves_recover_each_reused_inode_exactly_once() -> Test {
    if let Some(path) = std::env::var_os("REGEN_MOVE_CHILD") {
        return move_kill_child(Path::new(&path));
    }
    let cases = [
        (InstallPoint::BeforeAdoptionSync, 0, RecoveryAction::Cleanup),
        (InstallPoint::BeforeStageFile, 4, RecoveryAction::FinishNew),
        (InstallPoint::BeforeStageFile, 4, RecoveryAction::RestoreOld),
        (InstallPoint::BeforeStageFile, 5, RecoveryAction::FinishNew),
        (InstallPoint::BeforeStageFile, 5, RecoveryAction::RestoreOld),
        (InstallPoint::BeforeNewRename, 0, RecoveryAction::RestoreOld),
        (InstallPoint::BeforeNewRename, 0, RecoveryAction::FinishNew),
        (
            InstallPoint::BeforeAdoptionSync,
            1,
            RecoveryAction::FinishNew,
        ),
        (
            InstallPoint::BeforeAdoptionSync,
            1,
            RecoveryAction::RestoreOld,
        ),
    ];
    for base in filesystems() {
        for (point, skip, action) in cases {
            check_interrupted_move(&base, point, skip, action)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn check_interrupted_move(
    base: &Path,
    point: InstallPoint,
    skip: usize,
    action: RecoveryAction,
) -> Test {
    use std::os::unix::process::ExitStatusExt;
    const NAME: &str =
        "host::copies::install_tests::custody::killed_moves_recover_each_reused_inode_exactly_once";
    let root = Root::new_in(base)?;
    let limits = Limits::bounded();
    for (name, bytes) in [("one", "first"), ("two", "second"), ("three", "third")] {
        fs::write(root.0.join(name), bytes)?;
    }
    let receipts = install(
        &HostRoot::authorize(&root.0)?,
        &[("one", "a"), ("two", "nested/b")],
    )?;
    fs::write(root.0.join("receipts.json"), serde_json::to_vec(&receipts)?)?;
    let inodes = [
        root.0.join("out/a").metadata()?.ino(),
        root.0.join("out/nested/b").metadata()?.ino(),
    ];
    let status = std::process::Command::new(std::env::current_exe()?)
        .args(["--exact", NAME])
        .env("REGEN_MOVE_CHILD", &root.0)
        .env("REGEN_COPY_CRASH_CHILD", "1")
        .env("REGEN_MOVE_POINT", format!("{point:?}"))
        .env("REGEN_MOVE_SKIP", skip.to_string())
        .stdin(std::process::Stdio::null())
        .status()?;
    assert_eq!(status.signal(), Some(9), "{point:?} {skip}");
    let host = HostRoot::authorize(&root.0)?;
    if action != RecoveryAction::Cleanup {
        super::super::meter::SYNC_PATHS.set(Some(Vec::new()));
        assert!(host.recover("out", action, &limits)?.synchronized);
        let paths = super::super::meter::SYNC_PATHS
            .take()
            .ok_or("no barrier observations")?;
        let parents: std::collections::BTreeSet<_> = [
            ".regen-stage-out",
            ".regen-stage-out/nested",
            ".regen-old-out",
            ".regen-old-out/nested",
        ]
        .map(|p| root.0.join(p))
        .into_iter()
        .collect();
        assert_eq!(
            paths.get(..parents.len()),
            Some(parents.into_iter().collect::<Vec<_>>().as_slice())
        );
    }
    let done = host.recover("out", RecoveryAction::Cleanup, &limits)?;
    assert!(done.synchronized && done.recovery.is_none(), "{done:?}");
    let new = action == RecoveryAction::FinishNew;
    assert_eq!(
        done.outcome,
        if new {
            InstallOutcome::New
        } else {
            InstallOutcome::Old
        }
    );
    for (path, (bytes, inode)) in ["out/a", "out/nested/b"]
        .iter()
        .zip([b"first".as_slice(), b"second"].into_iter().zip(inodes))
    {
        let path = root.0.join(path);
        assert_eq!(fs::read(&path)?, bytes);
        assert_eq!(path.metadata()?.ino(), inode, "{point:?} {skip} {action:?}");
    }
    assert_eq!(root.0.join("out/c").exists(), new);
    if new {
        assert_eq!(fs::read(root.0.join("out/index.html"))?, b"new page");
    } else {
        assert!(!root.0.join("out/index.html").exists());
    }
    for leftover in [
        ".regen-stage-out",
        ".regen-old-out",
        ".regen-stage-out.copies",
    ] {
        assert!(!root.0.join(leftover).exists());
    }
    Ok(())
}

#[test]
fn an_earlier_journal_version_recovers_a_written_stage_and_backup() -> Test {
    for action in [RecoveryAction::FinishNew, RecoveryAction::RestoreOld] {
        let root = Root::new()?;
        let limits = Limits::bounded();
        fs::write(root.0.join("one"), b"first")?;
        fs::write(root.0.join("two"), b"second")?;
        let host = HostRoot::authorize(&root.0)?;
        let old = install(&host, &[("one", "a")])?;
        let mut stage = host.stage_copies("out", &limits)?;
        stage.stage_file("two", "two", "a", &NeverCancel)?;
        stage.stage_file("one", "one", "b", &NeverCancel)?;
        let previous: Vec<_> = old.iter().map(|r| r.binding.clone()).collect();
        let stopped = stage.install(
            &generated(&limits)?,
            &[],
            &previous,
            &NeverCancel,
            &Stop {
                point: InstallPoint::AfterOldRename,
                skip: Cell::new(0),
            },
        )?;
        assert_eq!(stopped.outcome, InstallOutcome::Uncertain);
        drop(host);
        // Write the journal as the version before identities, opaque entries
        // and moves wrote it, over the stage and backup left on disk.
        let path = root.0.join(".regen-recovery-out.json");
        let mut journal = crate::host::decode_journal(&fs::read(&path)?, &limits)?;
        assert!(journal.moves.is_empty());
        journal.format = "regen.installation/3".into();
        for entry in journal
            .after
            .iter_mut()
            .chain(journal.before.iter_mut().flatten())
        {
            entry.identity = None;
        }
        fs::write(&path, serde_json::to_vec(&journal)?)?;
        assert!(root.0.join(".regen-stage-out/b").exists());
        assert!(root.0.join(".regen-old-out/a").exists());
        let host = HostRoot::authorize(&root.0)?;
        assert!(host.recover("out", action, &limits)?.synchronized);
        let done = host.recover("out", RecoveryAction::Cleanup, &limits)?;
        assert!(done.synchronized && done.recovery.is_none());
        let new = action == RecoveryAction::FinishNew;
        assert_eq!(
            fs::read(root.0.join("out/a"))?,
            if new { b"second".as_slice() } else { b"first" }
        );
        assert_eq!(root.0.join("out/b").exists(), new);
        assert!(
            !root.0.join(".regen-old-out").exists() && !root.0.join(".regen-stage-out").exists()
        );
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn seven_fresh_copies_and_one_staged_page_share_the_barrier() -> Test {
    let limits = Limits::bounded();
    for base in filesystems() {
        let root = Root::new_in(&base)?;
        let host = HostRoot::authorize(&root.0)?;
        let mut stage = host.stage_copies("out", &limits)?;
        for i in 0..7 {
            let name = format!("asset-{i}");
            fs::write(root.0.join(&name), name.as_bytes())?;
            stage.stage_file(&name, &name, &name, &NeverCancel)?;
        }
        let page = crate::host::pages::tests::staged(&host, b"page")?;
        let before = counts();
        let (installed, report) = stage.install_and_clean(
            &page,
            &crate::host::pages::tests::destinations(),
            &[],
            &NeverCancel,
            &NoFault,
        )?;
        assert!(installed.synchronized);
        let grouped = super::super::platform::filesystem_sync_handle(&root.0).is_some();
        let after = delta(before);
        assert_eq!(after[FILESYSTEM_SYNCS], u64::from(grouped));
        if grouped && report.cloned == 7 {
            assert_eq!(after[SYNCED_BYTES], 0);
        }
        assert_eq!(fs::read(root.0.join("out/index.html"))?, b"page");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn one_page_edit_syncs_many_copy_parents_before_publication() -> Test {
    let limits = Limits::bounded();
    for base in filesystems() {
        let root = Root::new_in(&base)?;
        let host = HostRoot::authorize(&root.0)?;
        let mut clean = host.stage_copies("out", &limits)?;
        for i in 0..8 {
            let source = format!("asset-{i}");
            fs::write(root.0.join(&source), source.as_bytes())?;
            clean.stage_file(&source, &source, &format!("dir-{i}/asset"), &NeverCancel)?;
        }
        let paths = crate::host::pages::tests::destinations();
        let page = |bytes| crate::host::pages::tests::staged(&host, bytes);
        let (_, receipts) =
            clean.install_and_clean(&page(b"old")?, &paths, &[], &NeverCancel, &NoFault)?;
        let mut edit = host.stage_copies("out", &limits)?;
        for receipt in &receipts.installed {
            assert!(edit.stage_installed(receipt, &NeverCancel)?);
        }
        let previous: Vec<_> = receipts.installed.into_iter().map(|r| r.binding).collect();
        let start = counts();
        let (installed, report) =
            edit.install_and_clean(&page(b"new")?, &paths, &previous, &NeverCancel, &NoFault)?;
        let grouped = super::super::platform::filesystem_sync_handle(&root.0).is_some();
        assert!(installed.synchronized);
        assert_eq!(report.renamed, 8);
        assert_eq!(delta(start)[FILESYSTEM_SYNCS], if grouped { 2 } else { 0 });
        assert_eq!(fs::read(root.0.join("out/index.html"))?, b"new");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn rollback_returns_only_unchanged_installed_moves() -> Test {
    struct Edit(PathBuf);
    impl InstallHooks for Edit {
        fn at(&self, point: InstallPoint) -> std::io::Result<()> {
            if point == InstallPoint::BeforeReadback {
                fs::write(&self.0, b"tampered")?;
            }
            Ok(())
        }
    }
    let limits = Limits::bounded();
    for tamper_move in [false, true] {
        let root = Root::new()?;
        let host = HostRoot::authorize(&root.0)?;
        fs::write(root.0.join("source"), b"keep")?;
        let receipts = install(&host, &[("source", "original")])?;
        let mut stage = host.stage_copies("out", &limits)?;
        for receipt in &receipts {
            assert!(stage.stage_installed(receipt, &NeverCancel)?);
        }
        stage.retarget(0, "moved")?;
        let previous: Vec<_> = receipts.into_iter().map(|r| r.binding).collect();
        let page = crate::host::pages::tests::staged(&host, b"fresh")?;
        let path = root.0.join(if tamper_move {
            "out/moved"
        } else {
            "out/index.html"
        });
        let result = stage.install(
            &page,
            &crate::host::pages::tests::destinations(),
            &previous,
            &NeverCancel,
            &Edit(path),
        )?;
        assert!(!result.synchronized);
        if tamper_move {
            assert!(
                host.recover("out", RecoveryAction::Cleanup, &limits)
                    .is_err()
            );
            assert_eq!(fs::read(root.0.join("out/moved"))?, b"tampered");
            assert!(root.0.join(".regen-recovery-out.json").is_file());
        } else {
            assert_eq!(
                host.recover("out", RecoveryAction::Observe, &limits)?
                    .outcome,
                InstallOutcome::Old
            );
            let cleaned = host.recover("out", RecoveryAction::Cleanup, &limits)?;
            assert!(cleaned.synchronized && !cleaned.cleanup_pending);
            assert_eq!(fs::read(root.0.join("out/original"))?, b"keep");
            assert_eq!(fs::read_dir(root.0.join("out"))?.count(), 1);
        }
    }
    Ok(())
}

/// Many fresh copies: one filesystem sync where that is sound, otherwise one
/// sync per file. Moved files: no data sync when unchanged since this program
/// installed them, and their directories synced once, however many there are.
#[test]
fn syncs_are_grouped_by_filesystem_and_directory() -> Test {
    struct Barrier<'a>(&'a Path);
    impl InstallHooks for Barrier<'_> {
        fn at(&self, point: InstallPoint) -> std::io::Result<()> {
            if point == InstallPoint::BeforeAdoptionSync {
                super::super::meter::SYNC_PATHS.set(Some(Vec::new()));
            } else if point == InstallPoint::BeforeNewRename {
                let paths = super::super::meter::SYNC_PATHS.take();
                assert_eq!(
                    paths,
                    Some(vec![
                        self.0.join(".regen-old-out/assets"),
                        self.0.join(".regen-stage-out/moved")
                    ])
                );
            }
            Ok(())
        }
    }
    for base in filesystems() {
        let mut directory_syncs = Vec::new();
        for files in [2_u64, 12] {
            let root = Root::new_in(&base)?;
            let host = HostRoot::authorize(&root.0)?;
            let limits = Limits::bounded();
            let mut sources = Vec::new();
            for i in 0..files {
                fs::write(root.0.join(format!("s{i}")), [u8::try_from(i)?; 100])?;
                sources.push((format!("s{i}"), format!("assets/{i}")));
            }
            let named: Vec<_> = sources
                .iter()
                .map(|(s, d)| (s.as_str(), d.as_str()))
                .collect();
            let whole = super::super::platform::filesystem_sync_handle(&root.0).is_some()
                && usize::try_from(files)? >= super::super::FILESYSTEM_SYNC_FILES;
            let start = counts();
            let receipts = install(&host, &named)?;
            let fresh = delta(start);
            assert_eq!(fresh[FILESYSTEM_SYNCS], u64::from(whole));
            let streamed = if super::super::platform::try_clone(
                &fs::File::open(root.0.join("s0"))?,
                &root.0.join("probe"),
            )? {
                0
            } else {
                files * 100
            };
            assert_eq!(
                fresh[SYNCED_BYTES],
                streamed + if whole { 0 } else { files * 100 }
            );
            let trusted = trusts_file_identity(&fs::File::open(root.0.join("out/assets/0"))?);
            let mut stage = host.stage_copies("out", &limits)?;
            for (i, receipt) in receipts.iter().enumerate() {
                assert!(stage.stage_installed(receipt, &NeverCancel)?);
                stage.retarget(i, &format!("moved/{i}"))?;
            }
            let previous: Vec<_> = receipts.iter().map(|r| r.binding.clone()).collect();
            let start = counts();
            let (result, report) = stage.install_and_clean(
                &generated(&limits)?,
                &[],
                &previous,
                &NeverCancel,
                &Barrier(&root.0),
            )?;
            let moved = delta(start);
            assert!(result.synchronized && report.renamed == files);
            assert_eq!(moved[SYNCED_BYTES], if trusted { 0 } else { files * 100 });
            directory_syncs.push(moved[DIRECTORY_SYNCS]);
        }
        assert_eq!(
            directory_syncs.first(),
            directory_syncs.last(),
            "{directory_syncs:?}"
        );
    }
    Ok(())
}
