// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::host::trusts_file_identity;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

#[cfg(target_os = "linux")]
#[test]
fn large_install_bounds_peak_memory() -> Test {
    use std::{io::Write, process::Command};
    const NAME: &str = "host::copies::install_tests::edges::large_install_bounds_peak_memory";
    fn peak() -> Result<u64, Box<dyn std::error::Error>> {
        let status = fs::read_to_string("/proc/self/status")?;
        Ok(status
            .lines()
            .find_map(|s| s.strip_prefix("VmHWM:"))
            .and_then(|s| s.split_whitespace().next())
            .ok_or("missing VmHWM")?
            .parse()?)
    }
    if std::env::var_os("REGEN_COPY_RSS_CHILD").is_none() {
        assert!(
            Command::new(std::env::current_exe()?)
                .args(["--exact", NAME, "--nocapture"])
                .env("REGEN_COPY_RSS_CHILD", "1")
                .status()?
                .success()
        );
        return Ok(());
    }
    let root = Root::new()?;
    let limits = Limits::bounded();
    let host = HostRoot::authorize(&root.0)?;
    let mut block = vec![37; 65536];
    let mut reference = regen_core::StreamHasher::new();
    let mut src = fs::File::create(root.0.join("src"))?;
    for i in 0_u16..1024 {
        block
            .first_chunk_mut::<2>()
            .ok_or("short fixture block")?
            .copy_from_slice(&i.to_le_bytes());
        reference.update(&block);
        src.write_all(&block)?;
    }
    src.write_all(b"end")?;
    reference.update(b"end");
    drop(src);
    let baseline = peak()?;
    let mut stage = host.stage_copies("out", &limits)?;
    assert_eq!(
        stage.stage_file("src", "src", "file", &NeverCancel)?.sha256,
        reference.finish()
    );
    let result = stage.install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)?;
    assert!(result.synchronized);
    let growth = peak()?.saturating_sub(baseline);
    assert!(growth < 8192, "peak grew by {growth} KiB");
    Ok(())
}

#[test]
fn edits_between_staging_and_adoption_are_refused() -> Test {
    const NAME: &str =
        "host::copies::install_tests::edges::edits_between_staging_and_adoption_are_refused";
    if let Some(path) = std::env::var_os("REGEN_COPY_MUTATE_SLOT") {
        fs::write(path, b"bad")?;
        return Ok(());
    }
    for base in filesystems() {
        edit_between_staging_and_adoption(&base, NAME)?;
    }
    Ok(())
}
fn edit_between_staging_and_adoption(base: &Path, name: &str) -> Test {
    for forget_identity in [false, true] {
        let root = Root::new_in(base)?;
        let limits = Limits::bounded();
        let host = HostRoot::authorize(&root.0)?;
        fs::write(root.0.join("src"), b"new")?;
        let mut stage = host.stage_copies("out", &limits)?;
        stage.stage_file("src", "src", "asset", &NeverCancel)?;
        if forget_identity {
            stage.slots.first_mut().ok_or("no slot")?.identity = None;
        }
        let slot = stage.slot(0);
        let trusted = trusts_file_identity(&fs::File::open(&slot)?);
        assert!(
            std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", name])
                .env("REGEN_COPY_MUTATE_SLOT", slot)
                .status()?
                .success()
        );
        let result = stage.install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)?;
        assert_eq!(result.outcome, InstallOutcome::Old);
        // With an identity the adoption sees the change; without one the stage
        // verification that reads the adopted file next refuses it.
        let error = result.error.as_deref().unwrap_or_default();
        assert!(
            error.contains("asset")
                && error.contains(if trusted {
                    "changed before adoption"
                } else {
                    "differs from the journaled inventory"
                }),
            "{error}"
        );
        assert!(!root.0.join("out").exists());
    }
    Ok(())
}

#[test]
fn reused_paths_keep_the_verified_inode_and_divergent_files_are_not_reused() -> Test {
    for base in filesystems() {
        reused_paths(&base)?;
    }
    Ok(())
}
fn reused_paths(base: &Path) -> Test {
    let root = Root::new_in(base)?;
    let limits = Limits::bounded();
    let host = HostRoot::authorize(&root.0)?;
    fs::write(root.0.join("src"), b"asset")?;
    let mut stage = host.stage_copies("out", &limits)?;
    stage.stage_file("src", "src", "a", &NeverCancel)?;
    let gen1 = generated(&limits)?;
    let (result, report) = stage.install_and_clean(&gen1, &[], &[], &NeverCancel, &NoFault)?;
    assert!(result.synchronized && result.recovery.is_none());
    let path = root.0.join("out/a");
    let trust = trusts_file_identity(&fs::File::open(&path)?);
    assert_eq!(report.recognized, u64::from(trust));
    let old = report.installed.first().ok_or("no installed copy")?;
    #[cfg(unix)]
    let inode = path.metadata()?.ino();
    for rename in [false, true] {
        let mut stage = host.stage_copies("out", &limits)?;
        if rename {
            stage.verify_all()?;
        }
        assert!(stage.stage_installed(old, &NeverCancel)?);
        if rename {
            stage.retarget(0, "b")?;
        }
        let (obs, r) = stage.install_and_clean(
            &gen1,
            &[],
            std::slice::from_ref(&old.binding),
            &NeverCancel,
            &NoFault,
        )?;
        assert_eq!((r.kept, r.renamed), if rename { (0, 1) } else { (1, 0) });
        assert_eq!(
            obs.outcome,
            if rename {
                InstallOutcome::New
            } else {
                InstallOutcome::Unchanged
            }
        );
        let current = if rename {
            root.0.join("out/b")
        } else {
            path.clone()
        };
        #[cfg(unix)]
        assert_eq!(current.metadata()?.ino(), inode);
        if rename {
            assert_eq!((r.read, r.recognized), (1, 0));
            fs::write(&current, b"wrong")?;
            let receipt = r.installed.first().ok_or("no receipt")?;
            let mut stage = host.stage_copies("out", &limits)?;
            assert!(!stage.stage_installed(receipt, &NeverCancel)?);
            // The refused file is replaced from the declared source.
            stage.stage_file("src", "src", "b", &NeverCancel)?;
            let (obs, _) = stage.install_and_clean(
                &gen1,
                &[],
                std::slice::from_ref(&receipt.binding),
                &NeverCancel,
                &NoFault,
            )?;
            assert!(obs.synchronized && obs.outcome == InstallOutcome::New);
            assert_eq!(fs::read(&current)?, b"asset");
            #[cfg(unix)]
            assert_ne!(current.metadata()?.ino(), inode);
            assert!(!root.0.join(".regen-old-out").exists());
        }
    }
    // Lost inventory: the previous output exceeds every generated byte budget.
    let mut small = limits;
    small.stream_bytes = 1;
    small.output_bytes = 1;
    let mut stage = host.stage_copies("out", &small)?;
    stage.stage_file("src", "src", "new", &NeverCancel)?;
    assert!(
        stage
            .install_and_clean(&generated(&small)?, &[], &[], &NeverCancel, &NoFault)?
            .0
            .synchronized
    );
    assert_eq!(fs::read(root.0.join("out/new"))?, b"asset");
    assert!(!root.0.join("out/b").exists());
    Ok(())
}

#[test]
fn copy_collision_names_both_destinations_and_leaves_output_alone() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    fs::write(root.0.join("src"), b"data")?;
    let mut stage = host.stage_copies("out", &limits)?;
    stage.stage_file("src", "a", "Photo", &NeverCancel)?;
    stage.stage_file("src", "b", "photo", &NeverCancel)?;
    let error = stage
        .install(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)
        .err()
        .ok_or("ambiguous destinations accepted")?;
    assert!(error.message.contains("Photo") && error.message.contains("photo"));
    assert!(!root.0.join("out").exists());
    Ok(())
}

#[test]
fn full_disk_quota_and_private_paths_refuse_without_adoption() -> Test {
    let root = Root::new()?;
    let limits = Limits::bounded();
    let host = HostRoot::authorize(&root.0)?;
    fs::write(root.0.join("src"), b"source")?;
    for kind in [
        std::io::ErrorKind::StorageFull,
        std::io::ErrorKind::QuotaExceeded,
    ] {
        let mut stage = host.stage_copies("out", &limits)?;
        super::super::meter::WRITE_FAULT.set(Some(kind));
        let e = stage
            .stage_file("src", "src", "dest", &NeverCancel)
            .err()
            .ok_or("failed write accepted")?;
        assert!(
            e.message.contains("dest: copy staging: free disk bytes"),
            "{e}"
        );
        assert!(!stage.slot(0).exists());
    }
    for path in [
        "out/a",
        ".regen-stage-out/0",
        ".regen-old-out/a",
        ".regen-stage-out.copies/0",
        ".regen-stage-out.copies.lock",
        ".regen/locks/copies/out/.copies.lock",
        ".regen-recovery-out.json",
    ] {
        let mut stage = host.stage_copies("out", &limits)?;
        assert!(
            stage
                .stage_file(path, "src", "dest", &NeverCancel)
                .err()
                .ok_or("private source accepted")?
                .message
                .contains("overlaps")
        );
    }
    assert!(host.stage_copies("out.copies", &limits).is_err());
    assert!(host.stage_copies("out.copies.lock", &limits).is_err());
    assert!(host.stage_copies("out/.copies.lock/sub", &limits).is_err());
    let workspace = root.0.join(".regen-stage-out.copies");
    let mut abandoned = host.stage_copies("out", &limits)?;
    abandoned.stage_file("src", "src", "dest", &NeverCancel)?;
    let held = root.0.join("abandoned");
    fs::rename(&workspace, &held)?;
    drop(abandoned);
    fs::rename(held, &workspace)?;
    fs::write(workspace.join("other"), b"foreign")?;
    assert!(host.stage_copies("out", &limits).is_err());
    assert_eq!(fs::read(workspace.join("0"))?, b"source");
    assert!(
        host.recover("out", RecoveryAction::Cleanup, &limits)
            .is_err()
    );
    assert_eq!(fs::read(workspace.join("0"))?, b"source");
    fs::remove_file(workspace.join("other"))?;
    let cleaned = host.recover("out", RecoveryAction::Cleanup, &limits)?;
    assert!(!cleaned.cleanup_pending && !workspace.exists());
    fs::write(
        root.0.join(".regen-recovery-out.json"),
        br#"{"future":true,"format":"regen.installation/5"}"#,
    )?;
    assert!(
        host.recover("out", RecoveryAction::Observe, &limits)
            .err()
            .ok_or("future journal accepted")?
            .message
            .contains("unsupported installation journal format regen.installation/5")
    );
    Ok(())
}

#[test]
fn interrupted_move_can_finish_or_restore_without_a_second_copy() -> Test {
    for action in [RecoveryAction::FinishNew, RecoveryAction::RestoreOld] {
        let root = Root::new()?;
        let limits = Limits::bounded();
        let host = HostRoot::authorize(&root.0)?;
        fs::write(root.0.join("src"), b"asset")?;
        let mut stage = host.stage_copies("out", &limits)?;
        stage.stage_file("src", "one", "a", &NeverCancel)?;
        stage.stage_file("src", "two", "b", &NeverCancel)?;
        let (_, inventory) =
            stage.install_and_clean(&generated(&limits)?, &[], &[], &NeverCancel, &NoFault)?;
        let mut stage = host.stage_copies("out", &limits)?;
        let mut previous = Vec::new();
        for (i, c) in inventory.installed.iter().enumerate() {
            assert!(stage.stage_installed(c, &NeverCancel)?);
            stage.retarget(i, &format!("new/{}", c.binding.destination))?;
            previous.push(c.binding.clone());
        }
        let obs = stage.install(
            &generated(&limits)?,
            &[],
            &previous,
            &NeverCancel,
            &Stop {
                point: InstallPoint::BeforeStageFile,
                skip: Cell::new(3),
            },
        )?;
        assert_eq!(obs.outcome, InstallOutcome::Uncertain);
        assert!(!root.0.join("out").exists());
        assert!(root.0.join(".regen-stage-out/new/a").exists());
        assert!(root.0.join(".regen-old-out/b").exists());
        drop(host);
        let host = HostRoot::authorize(&root.0)?;
        let tampered = root.0.join(".regen-stage-out/new/a");
        fs::write(&tampered, b"wrong")?;
        assert!(host.recover("out", action, &limits).is_err());
        fs::write(tampered, b"asset")?;
        assert!(host.recover("out", action, &limits)?.synchronized);
        assert!(
            host.recover("out", RecoveryAction::Cleanup, &limits)?
                .synchronized
        );
        let dir = if action == RecoveryAction::FinishNew {
            "out/new"
        } else {
            "out"
        };
        for name in ["a", "b"] {
            assert_eq!(fs::read(root.0.join(dir).join(name))?, b"asset");
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_duplicate_descriptor_cannot_extend_finished_recovery_ownership() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    drop(host.stage_copies("out", &limits)?);
    let owner = host
        .existing_copy_lock(&host.layout("out")?)?
        .ok_or("missing lock")?;
    let inherited = owner.0.try_clone()?;
    assert!(host.stage_copies("out", &limits).is_err());
    drop(owner);
    let next = host.stage_copies("out", &limits)?;
    drop(inherited);
    assert!(host.stage_copies("out", &limits).is_err());
    drop(next);
    Ok(())
}

#[test]
fn copy_locks_live_under_regen_without_prefix_or_separator_collisions() -> Test {
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    fs::create_dir(root.0.join("public"))?;
    fs::create_dir(root.0.join("a"))?;

    let public_lock = host.stage_copies("public", &limits)?;
    let preview_lock = host.stage_copies("public/current", &limits)?;
    let nested_lock = host.stage_copies("a/b", &limits)?;
    let dashed_lock = host.stage_copies("a-b", &limits)?;

    // Each output holds its own lock under .regen/locks/copies/<output>/.copies.lock.
    assert!(host.stage_copies("public", &limits).is_err());
    assert!(host.stage_copies("public/current", &limits).is_err());
    assert!(host.stage_copies("a/b", &limits).is_err());
    assert!(host.stage_copies("a-b", &limits).is_err());

    for rel in [
        ".regen/locks/copies/public/.copies.lock",
        ".regen/locks/copies/public/current/.copies.lock",
        ".regen/locks/copies/a/b/.copies.lock",
        ".regen/locks/copies/a-b/.copies.lock",
    ] {
        assert!(root.0.join(rel).is_file(), "missing lock at {rel}");
    }
    assert!(!root.0.join(".regen-stage-public.copies.lock").exists());
    assert!(
        !root
            .0
            .join("public/.regen-stage-current.copies.lock")
            .exists()
    );
    assert!(!root.0.join("a/.regen-stage-b.copies.lock").exists());
    assert!(!root.0.join(".regen-stage-a-b.copies.lock").exists());

    drop((public_lock, preview_lock, nested_lock, dashed_lock));
    // Re-acquiring succeeds using the persistent inodes.
    drop(host.stage_copies("public", &limits)?);
    drop(host.stage_copies("public/current", &limits)?);
    Ok(())
}

#[cfg(unix)]
#[test]
fn copy_lock_refuses_symlinks_in_regen_ancestry_and_leaf() -> Test {
    use std::os::unix::fs::symlink;

    let outside = Root::new()?;
    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    let limits = Limits::bounded();
    fs::create_dir_all(root.0.join(".regen/locks"))?;
    symlink(&outside.0, root.0.join(".regen/locks/copies"))?;
    assert!(host.stage_copies("out", &limits).is_err());
    assert!(!outside.0.join("out").exists());

    let root = Root::new()?;
    let host = HostRoot::authorize(&root.0)?;
    fs::create_dir_all(root.0.join(".regen/locks/copies/out"))?;
    let target = outside.0.join("escape.lock");
    fs::write(&target, b"regen.copy-workspace/1\n")?;
    symlink(&target, root.0.join(".regen/locks/copies/out/.copies.lock"))?;
    assert!(host.stage_copies("out", &limits).is_err());
    assert!(host.existing_copy_lock(&host.layout("out")?).is_err());
    Ok(())
}
