// SPDX-License-Identifier: Apache-2.0
#![cfg(all(
    feature = "executable",
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use regen_build::executable::{self, RawInvocation, Registration, RuntimeKind, RuntimeMember};
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
    sha256,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
fn registration(mode: &str) -> Registration {
    let path = std::fs::canonicalize(PathBuf::from(
        std::env::var_os("REGEN_RAW_WORKER")
            .expect("parent must compile explicit disposable native fixture"),
    ))
    .unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let path = path.to_str().unwrap().to_owned();
    Registration {
        format: "regen.local-executable/2".into(),
        adapter_id: "native-lifecycle-fixture".into(),
        executable: path.clone(),
        argv: vec![mode.into()],
        descriptor_sha256: sha256(b"native process fixture; no parser or adapter authority"),
        target: executable::TARGET.into(),
        isolation: executable::ISOLATION.into(),
        address_space_bytes: Some(268_435_456),
        members: vec![RuntimeMember {
            path,
            kind: RuntimeKind::Executable,
            bytes: bytes.len() as u64,
            sha256: sha256(&bytes),
        }],
    }
}
fn limits() -> Limits {
    let mut limits = Limits::bounded();
    limits.kill_grace_ms = 100;
    limits.wall_ms = 3000;
    limits
}
#[test]
#[ignore = "requires explicit native fixture compilation and Linux supervision"]
fn raw_worker_drains_exit_and_preserves_rejected_child_evidence() {
    let first = registration("reverse");
    let second = registration("reject");
    let limits = limits();
    let mut session =
        RawInvocation::open_workers(&[&first, &second], &limits, &NeverCancel).unwrap();
    assert_eq!(session.custody().opened_members.len(), 1);
    let input: Vec<_> = (0..=255).cycle().take(262_144).collect();
    let result = session
        .run_worker(0, &input, input.len() as u64, 1024)
        .unwrap();
    assert!(result.completed);
    assert_eq!(
        result.stdout,
        input.iter().rev().copied().collect::<Vec<_>>()
    );
    assert_eq!(result.stderr, b"untrusted\xffstderr");
    let result = session.run_worker(1, b"", 1024, 1024).unwrap();
    assert!(!result.completed);
    assert_eq!(result.exit_code, Some(7));
    assert_eq!(result.stdout, b"{\"accepted\":false,\"prefix\":[1,2]}");
    assert_eq!(result.stderr, b"rejected input");
    for observation in session.observations() {
        assert!(observation.stdout_eof && observation.stderr_eof && observation.root_reaped);
    }
    eprintln!("{}", serde_json::to_string(session.observations()).unwrap());
}
#[test]
#[ignore = "requires explicit native fixture compilation and Linux supervision"]
fn raw_worker_root_exit_does_not_skip_descendant_pipe_deadline() {
    let mut registration = registration("descendant");
    registration.address_space_bytes = Some(2_147_483_648);
    let mut limits = limits();
    limits.wall_ms = 350;
    let start = Instant::now();
    let mut session = RawInvocation::open(&registration, &limits, &NeverCancel).unwrap();
    assert_eq!(
        session.run(b"", 1024, 1024).unwrap_err().disposition,
        Disposition::Timeout
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    let observation = session.observations().last().unwrap();
    assert!(observation.root_reaped);
    assert!(observation.termination_signal_accepted);
    let pid = std::str::from_utf8(&observation.partial_stdout)
        .unwrap()
        .trim()
        .parse::<u32>()
        .unwrap();
    // A reparented zombie is no longer executing; its reaping belongs to init.
    let stopped = Instant::now();
    loop {
        match std::fs::read_to_string(format!("/proc/{pid}/status")) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Ok(status)
                if status
                    .lines()
                    .any(|line| line.starts_with("State:") && line.contains("Z (zombie)")) =>
            {
                break;
            }
            status => {
                assert!(
                    stopped.elapsed() < Duration::from_millis(500),
                    "descendant still executing: {status:?}"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
    eprintln!("{}", serde_json::to_string(observation).unwrap());
}
struct After(std::cell::Cell<Option<Instant>>);
impl Cancellation for After {
    fn is_cancelled(&self) -> bool {
        self.0
            .get()
            .is_some_and(|at| at.elapsed() >= Duration::from_millis(150))
    }
}
#[test]
#[ignore = "requires explicit native fixture compilation and Linux supervision"]
fn raw_worker_cancellation_and_output_overflow_are_bounded() {
    let hold = registration("hold");
    let flood = registration("flood");
    let limits = limits();
    let cancel = After(std::cell::Cell::new(None));
    let mut session = RawInvocation::open(&hold, &limits, &cancel).unwrap();
    cancel.0.set(Some(Instant::now()));
    assert_eq!(
        session.run(b"", 1024, 1024).unwrap_err().disposition,
        Disposition::Cancelled
    );
    assert!(session.observations()[0].root_reaped);
    assert!(session.observations()[0].cancelled);
    let mut session = RawInvocation::open(&flood, &limits, &NeverCancel).unwrap();
    assert_eq!(
        session.run(b"", 1024, 1024).unwrap_err().disposition,
        Disposition::LimitExceeded
    );
    assert!(session.observations()[0].root_reaped);
    assert!(session.observations()[0].partial_stdout.len() <= 1024);
    eprintln!("{}", serde_json::to_string(session.observations()).unwrap());
}
#[test]
#[ignore = "requires explicit native fixture compilation"]
fn raw_worker_rejects_conflicting_union_identity_before_launch() {
    let first = registration("reverse");
    let mut second = registration("reject");
    let limits = limits();
    second.members[0].sha256 = sha256(b"not the actual executable");
    let error = match RawInvocation::open_workers(&[&first, &second], &limits, &NeverCancel) {
        Ok(_) => panic!("conflicting union accepted"),
        Err(error) => error,
    };
    assert_eq!(error.code, "runtime_closure");
}

#[test]
#[ignore = "requires explicit native fixture compilation and Linux supervision"]
fn raw_worker_runs_trusted_threads_with_a_clear_environment() -> regen_core::Result<()> {
    let mut registration = registration("introspection");
    registration.address_space_bytes = Some(2_147_483_648);
    let limits = limits();
    let mut session = RawInvocation::open(&registration, &limits, &NeverCancel)?;
    assert_eq!(session.custody().isolation, "linux-process-group-trusted/1");
    let result = session.run(b"", 1024, 4096)?;
    assert!(
        result.completed,
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"threads;empty-environment");
    assert!(matches!(session.observations(), [observation] if observation.root_reaped));
    Ok(())
}

#[test]
#[ignore = "requires explicit native fixture compilation and Linux supervision"]
fn raw_worker_enforces_selected_reservations_and_separate_private_data() {
    let small = registration("memory-small-as");
    let mut large = registration("memory-large-as");
    large.address_space_bytes = Some(2_147_483_648);
    let limits = limits();
    let mut session =
        RawInvocation::open_workers(&[&small, &large], &limits, &NeverCancel).unwrap();
    // The same opened executable must encounter two different kernel AS bounds.
    // Both must retain the unchanged private writable data cap.
    for worker in [0, 1] {
        let result = session.run_worker(worker, b"", 1024, 4096).unwrap();
        assert!(
            result.completed,
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"reservation-and-private-data-enforced");
        let observation = &session.observations()[worker];
        assert_eq!(
            observation.address_space_bytes,
            [small.address_space_bytes, large.address_space_bytes][worker]
        );
        assert_eq!(
            observation.native_memory_control,
            "linux-rlimit-as-and-private-data/1"
        );
        assert!(observation.stdout_eof && observation.stderr_eof && observation.root_reaped);
    }
    eprintln!("{}", serde_json::to_string(session.observations()).unwrap());
}

#[test]
#[ignore = "requires explicit native fixture compilation and Linux supervision"]
fn raw_worker_launch_failure_does_not_report_completed_memory_installation() {
    let mut registration = registration("reverse");
    struct RemoveFile(PathBuf);
    impl Drop for RemoveFile {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).unwrap();
        }
    }
    let path = std::env::temp_dir().join(format!(
        "regen-invalid-native-image-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let bytes = b"not an executable image\n";
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    let remove = RemoveFile(path);
    std::io::Write::write_all(&mut file, bytes).unwrap();
    drop(file);
    registration.executable = std::fs::canonicalize(&remove.0)
        .unwrap()
        .to_str()
        .unwrap()
        .into();
    registration.members = vec![RuntimeMember {
        path: registration.executable.clone(),
        kind: RuntimeKind::Executable,
        bytes: bytes.len() as u64,
        sha256: sha256(bytes),
    }];
    let limits = limits();
    let mut session = RawInvocation::open(&registration, &limits, &NeverCancel).unwrap();
    let error = session.run(b"", 1024, 1024).unwrap_err();
    assert_eq!(error.code, "supervised_launch");
    let observation = &session.observations()[0];
    assert_eq!(
        observation.address_space_bytes,
        registration.address_space_bytes
    );
    assert!(!observation.completed && !observation.root_reaped);
    assert!(!observation.stdout_eof && !observation.stderr_eof);
    assert_eq!(observation.failure_code, Some("supervised_launch"));
}

#[test]
#[ignore = "requires explicit native fixture compilation and Linux supervision"]
fn raw_worker_uses_effective_private_data_without_rewriting_as_selection() {
    for memory_bytes in [268_435_456u64, 134_217_728] {
        let mut registration = registration("memory-selected-data");
        registration.address_space_bytes = Some(2_147_483_648);
        registration.argv.push(memory_bytes.to_string());
        let mut limits = limits();
        limits.memory_bytes = memory_bytes;
        let mut session = RawInvocation::open(&registration, &limits, &NeverCancel).unwrap();
        let result = session.run(b"", 1024, 4096).unwrap();
        assert!(
            result.completed,
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"effective-private-data-enforced");
        assert_eq!(
            session.custody().effective_limits.memory_bytes,
            memory_bytes
        );
        assert_eq!(
            session.observations()[0].address_space_bytes,
            Some(2_147_483_648)
        );
    }
}
