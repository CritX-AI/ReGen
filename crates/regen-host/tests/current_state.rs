// SPDX-License-Identifier: Apache-2.0
#[path = "../examples/support/current_state.rs"]
mod consumer;
#[path = "support/current_state_consumer.rs"]
mod current_state_consumer;
#[path = "support/diagnostic_persistence.rs"]
mod diagnostic_persistence;
#[path = "support/model_output_boundaries.rs"]
mod model_output_boundaries;
#[path = "support/model_outputs.rs"]
mod model_outputs;
#[path = "support/recovery.rs"]
mod recovery;
#[path = "../examples/support/mod.rs"]
mod support;
use regen_core::{Error, NeverCancel, Result};
use regen_host::{
    Issuer, Limits,
    backend::{Memory, Store},
    file::{Faults, FileStore, Format, Root},
    storage,
    time::{Budget, Clock, SystemClock},
};
use regen_state::{example, store::*, wire};
use std::{
    path::PathBuf,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
const SET: &[u8] = br#"{"kind":"set","channel":0,"value":7}"#;
struct FakeClock {
    wall: AtomicU64,
    mono: AtomicU64,
}
impl FakeClock {
    fn new() -> Self {
        Self {
            wall: AtomicU64::new(1_790_000_000),
            mono: AtomicU64::new(0),
        }
    }
}
impl Clock for FakeClock {
    fn wall_seconds(&self) -> Result<u64> {
        Ok(self.wall.load(Ordering::SeqCst))
    }
    fn monotonic_ms(&self) -> u64 {
        self.mono.load(Ordering::SeqCst)
    }
}
fn issuer() -> Issuer {
    Issuer {
        boot: "test-native-boot".into(),
        generation: "test-native-generation".into(),
    }
}
fn prepared() -> support::Prepared {
    support::Prepared::new(include_bytes!("../../../rust-toolchain.toml")).unwrap()
}
fn initial() -> Vec<u8> {
    serde_json::to_vec(&example::State::default()).unwrap()
}
fn committed(response: &regen_host::Response) -> &StateCommit {
    match &response.disposition {
        MutationDisposition::Committed(c) => c,
        other => panic!("expected commit, got {other:?}"),
    }
}
fn rejected(response: &regen_host::Response, code: RejectionCode) {
    assert!(
        matches!(&response.disposition,MutationDisposition::Rejected(r) if r.code==code),
        "{:?}",
        response.disposition
    );
}
fn root(name: &str) -> PathBuf {
    // Test isolation is rooted explicitly in the Cargo target tree, never ambient tempdir.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/regen-host-tests");
    std::fs::create_dir_all(&parent).unwrap();
    let path = parent.join(format!(
        "{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir(&path).unwrap();
    path
}
struct TestRoot(PathBuf);
impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_barriers_flush_replacement_and_removal_without_creating_missing_paths() {
    use regen_core::host_fs::{sync_directory, sync_file};
    use std::{fs, io::ErrorKind};

    let root = TestRoot(root("native-barriers"));
    let nested = root.0.join("nested");
    fs::create_dir(&nested).unwrap();
    let current = nested.join("current");
    let staged = nested.join("staged");
    fs::write(&current, b"old").unwrap();
    fs::write(&staged, b"new").unwrap();
    sync_file(&staged).unwrap();
    sync_directory(&nested).unwrap();
    sync_directory(&root.0).unwrap();

    fs::rename(&staged, &current).unwrap();
    sync_directory(&nested).unwrap();
    assert_eq!(fs::read(&current).unwrap(), b"new");
    assert_eq!(
        sync_directory(&current).unwrap_err().kind(),
        ErrorKind::NotADirectory
    );

    fs::remove_file(&current).unwrap();
    sync_directory(&nested).unwrap();
    assert_eq!(sync_file(&current).unwrap_err().kind(), ErrorKind::NotFound);
    fs::remove_dir(&nested).unwrap();
    sync_directory(&root.0).unwrap();
    assert_eq!(
        sync_directory(&nested).unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

fn shared_behavior<B: Store>(store: &B) {
    let prepared = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    prepared
        .with_host(store, &auth, &clock, issuer(), Limits::default(), |host| {
            let head = host
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: prepared.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding(
                            "regen.example.sync-policy",
                            b"selected backend native sync policy",
                        ),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let request = support::command(&head, &auth, "one", SET, clock.wall_seconds().unwrap());
            let response = host
                .mutate(&request, SET, Some(&head), &NeverCancel)
                .unwrap();
            assert!(committed(&response).semantic_changed);
            assert_eq!(committed(&response).head.revision, 1);
            assert_eq!(committed(&response).readback, Readback::NotObserved);
            assert_eq!(response.readback_observed, store.kind() != Backend::Memory);
            let receipt = response.receipt.unwrap();
            assert_eq!(receipt.expected_head, head);
            let state = host.read("workspace", Some(&head), &NeverCancel).unwrap();
            let new = state.envelope.head.clone();
            assert_eq!(new.metadata_revision, 1);
            assert_eq!(new.predecessor, Some(head.head_sha256));
            let actual: example::State =
                wire::decode(&state.payload(&host.limits).unwrap()).unwrap();
            assert_eq!(actual.channels, [7, 0]);
            let duplicate = host
                .mutate(&request, SET, Some(&new), &NeverCancel)
                .unwrap();
            assert_eq!(
                regen_state::metadata_json(duplicate.receipt.as_ref().unwrap()).unwrap(),
                regen_state::metadata_json(&receipt).unwrap()
            );
            assert_eq!(
                host.read("workspace", None, &NeverCancel)
                    .unwrap()
                    .envelope
                    .head,
                new
            );
            let mut changed: Command = wire::decode(&request).unwrap();
            changed.actor_correlation = "changed-wire-label".into();
            let changed = regen_state::metadata_json(&changed).unwrap();
            auth.admit(&changed);
            rejected(
                &host.mutate(&changed, SET, None, &NeverCancel).unwrap(),
                RejectionCode::Unauthorized,
            );
            let changed = support::command(&new, &auth, "one", SET, clock.wall_seconds().unwrap());
            assert!(matches!(
                host.mutate(&changed, SET, None, &NeverCancel)
                    .unwrap()
                    .disposition,
                MutationDisposition::Conflict(c) if c.reason == ConflictReason::SameIdChangedBinding
            ));
            let noop = support::command(&new, &auth, "noop", SET, clock.wall_seconds().unwrap());
            let noop = host.mutate(&noop, SET, Some(&new), &NeverCancel).unwrap();
            assert!(!committed(&noop).semantic_changed);
            assert_eq!(committed(&noop).head.revision, 1);
            assert_eq!(committed(&noop).head.metadata_revision, 2);
            let head = host
                .read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head;
            let invalid = br#"{"kind":"set","channel":2,"value":7}"#;
            let request = support::command(
                &head,
                &auth,
                "invalid",
                invalid,
                clock.wall_seconds().unwrap(),
            );
            rejected(
                &host
                    .mutate(&request, invalid, Some(&head), &NeverCancel)
                    .unwrap(),
                RejectionCode::InvalidCommand,
            );
            let next = host
                .read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head;
            assert_eq!(next.revision, 1);
            assert_eq!(next.metadata_revision, 3);
            let exported = host.export("workspace", &next, true, &NeverCancel).unwrap();
            assert!(
                host.export("workspace", &next, false, &NeverCancel)
                    .is_err()
            );
            assert!(
                host.import(
                    &exported,
                    &next,
                    "recovery-epoch",
                    "recovery-lineage",
                    false,
                    &NeverCancel
                )
                .is_err()
            );
            let imported = host
                .import(
                    &exported,
                    &next,
                    "recovery-epoch",
                    "recovery-lineage",
                    true,
                    &NeverCancel,
                )
                .unwrap();
            assert_eq!(imported.revision, 2);
            assert_eq!(imported.state_sha256, next.state_sha256);
            assert!(
                host.read("workspace", None, &NeverCancel)
                    .unwrap()
                    .envelope
                    .receipts
                    .is_empty()
            );
            let stale = support::command(
                &next,
                &auth,
                "old-epoch",
                SET,
                clock.wall_seconds().unwrap(),
            );
            assert!(matches!(
                host.mutate(&stale, SET, None, &NeverCancel)
                    .unwrap()
                    .disposition,
                MutationDisposition::Conflict(c) if c.reason == ConflictReason::EpochMismatch
            ));
            rejected(
                &host.reconcile(&request, &NeverCancel).unwrap(),
                RejectionCode::ReconciliationRequired,
            );
        })
        .unwrap();
}
#[test]
fn memory_actual_reducer_dedup_noop_invalid_import_export() {
    shared_behavior(&Memory::default());
}
#[test]
fn json_actual_reducer_dedup_noop_invalid_import_export() {
    let root = TestRoot(root("json"));
    shared_behavior(&FileStore::new(
        Root::authorize(&root.0).unwrap(),
        Format::Json,
    ));
}
#[cfg(feature = "yaml")]
#[test]
fn yaml_actual_reducer_dedup_noop_invalid_import_export() {
    let root = TestRoot(root("yaml"));
    shared_behavior(&FileStore::new(
        Root::authorize(&root.0).unwrap(),
        Format::Yaml,
    ));
}
#[cfg(feature = "sqlite")]
#[test]
fn sqlite_actual_reducer_dedup_noop_invalid_import_export() {
    let root = TestRoot(root("sqlite"));
    let store = regen_host::sqlite::Sqlite::new(Root::authorize(&root.0).unwrap());
    let clock = SystemClock::default();
    let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
    assert!(
        store
            .migrate_empty_v0(false, &Limits::default(), &budget)
            .is_err()
    );
    store
        .migrate_empty_v0(true, &Limits::default(), &budget)
        .unwrap();
    assert!(
        store
            .migrate_empty_v0(true, &Limits::default(), &budget)
            .is_err()
    );
    shared_behavior(&store);
}
#[test]
fn receipt_capacity_expiry_reconciliation_and_restart_are_not_retries() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    let store = Memory::default();
    let limits = Limits {
        receipts: 1,
        ..Limits::default()
    };
    let (request, head) = p
        .with_host(&store, &auth, &clock, issuer(), limits, |host| {
            let head = host
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory nondurable"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let request =
                support::command(&head, &auth, "original", SET, clock.wall_seconds().unwrap());
            host.mutate(&request, SET, None, &NeverCancel).unwrap();
            let head = host
                .read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head;
            let second =
                support::command(&head, &auth, "capacity", SET, clock.wall_seconds().unwrap());
            rejected(
                &host.mutate(&second, SET, None, &NeverCancel).unwrap(),
                RejectionCode::LimitExceeded,
            );
            clock.wall.fetch_add(301, Ordering::SeqCst);
            rejected(
                &host.mutate(&second, SET, None, &NeverCancel).unwrap(),
                RejectionCode::ReconciliationRequired,
            );
            assert!(
                host.reconcile(&request, &NeverCancel)
                    .unwrap()
                    .receipt
                    .is_some()
            );
            (request, head)
        })
        .unwrap();
    // Retain the independently admitted native principal/session for historical queries;
    // only issuer generation changes. A different native binding must still conflict.
    let actor = auth.actor_evidence.clone();
    let session = auth.session_evidence.clone();
    let restart = Issuer {
        boot: issuer().boot,
        generation: "restarted-native-generation".into(),
    };
    let mut auth = support::LocalAuthority::new(restart.clone());
    auth.actor_evidence = actor;
    auth.session_evidence = session;
    auth.admit(&request);
    p.with_host(&store, &auth, &clock, restart, limits, |host| {
        assert!(
            host.reconcile(&request, &NeverCancel)
                .unwrap()
                .receipt
                .is_some()
        );
        let mut old: Command = wire::decode(&request).unwrap();
        old.request_id = "unknown-after-restart".into();
        old.expected_head = head.clone();
        let old = regen_state::metadata_json(&old).unwrap();
        auth.admit(&old);
        rejected(
            &host.mutate(&old, SET, None, &NeverCancel).unwrap(),
            RejectionCode::ReconciliationRequired,
        );
        clock.wall.fetch_add(86400, Ordering::SeqCst);
        let fresh = support::command(
            &head,
            &auth,
            "fresh-after-retention",
            SET,
            clock.wall_seconds().unwrap(),
        );
        assert!(
            host.mutate(&fresh, SET, None, &NeverCancel)
                .unwrap()
                .receipt
                .is_some()
        );
        rejected(
            &host.reconcile(&request, &NeverCancel).unwrap(),
            RejectionCode::ReconciliationRequired,
        );
    })
    .unwrap();
}
#[test]
fn retained_anchor_detects_stale_fork_rollback_and_divergence_without_global_claims() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(
        Memory::default(),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |host| {
            let zero = host
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory nondurable"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let request =
                support::command(&zero, &auth, "advance", SET, clock.wall_seconds().unwrap());
            host.mutate(&request, SET, None, &NeverCancel).unwrap();
            let one = host
                .read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head;
            assert_eq!(
                regen_host::continuity(&one, &zero).unwrap(),
                Some(ConflictReason::Rollback)
            );
            let mut fork = one.clone();
            fork.lineage = "fork".into();
            fork.seal().unwrap();
            assert_eq!(
                regen_host::continuity(&one, &fork).unwrap(),
                Some(ConflictReason::Fork)
            );
            let mut divergent = one.clone();
            divergent.state_sha256 = regen_core::sha256(b"other");
            divergent.seal().unwrap();
            assert_eq!(
                regen_host::continuity(&one, &divergent).unwrap(),
                Some(ConflictReason::SameRevisionDivergence)
            );
            let stale = support::command(&zero, &auth, "stale", SET, clock.wall_seconds().unwrap());
            assert!(matches!(
                host.mutate(&stale, SET, None, &NeverCancel)
                    .unwrap()
                    .disposition,
                MutationDisposition::Conflict(c) if c.reason == ConflictReason::StaleHead
            ));
            let stale_head = host
                .read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head;
            let unknown = support::command(
                &stale_head,
                &auth,
                "independent-anchor",
                SET,
                clock.wall_seconds().unwrap(),
            );
            assert!(matches!(
                host.mutate(&unknown, SET, Some(&fork), &NeverCancel)
                    .unwrap()
                    .disposition,
                MutationDisposition::Conflict(c) if c.reason == ConflictReason::Fork
            ));
        },
    )
    .unwrap();
}
struct OnceFault {
    phase: Phase,
    armed: Arc<AtomicBool>,
}
impl Faults for OnceFault {
    fn before(&self, phase: Phase) -> Result<()> {
        if self.phase == phase && self.armed.swap(false, Ordering::SeqCst) {
            Err(Error::invalid(
                "injected_io",
                "injected native boundary failure",
            ))
        } else {
            Ok(())
        }
    }
}
#[test]
fn sync_replace_readback_cleanup_uncertainties_preserve_same_request() {
    for phase in [
        Phase::Sync,
        Phase::Replace,
        Phase::DirectorySync,
        Phase::Readback,
        Phase::Cleanup,
    ] {
        let root = TestRoot(root("fault"));
        let p = prepared();
        let clock = FakeClock::new();
        let auth = support::LocalAuthority::new(issuer());
        let armed = Arc::new(AtomicBool::new(false));
        let store = FileStore::with_faults(
            Root::authorize(&root.0).unwrap(),
            Format::Json,
            OnceFault {
                phase,
                armed: armed.clone(),
            },
        );
        p.with_host(&store,&auth,&clock,issuer(),Limits::default(),|host| {
            let head=host.initialize(regen_host::Initialization { workspace: "workspace", epoch: "epoch", lineage: "lineage", model: p.identity.clone(), media_type: "application/json", state: &initial(), sync_profile: support::binding("sync",b"cooperating replace and sync") }, &NeverCancel).unwrap();let request=support::command(&head,&auth,"uncertain-request",SET,clock.wall_seconds().unwrap());
            armed.store(true,Ordering::SeqCst);let result=host.mutate(&request,SET,None,&NeverCancel).unwrap();
            let MutationDisposition::Unresolved(u)=result.disposition else {panic!("uncertainty lost")};assert_eq!(u.phase,phase);assert_eq!(u.same_request_locator,"uncertain-request");assert!(u.candidate_head.is_some());
            let other=support::command(&head,&auth,"not-a-retry",SET,clock.wall_seconds().unwrap());let held=host.mutate(&other,SET,None,&NeverCancel).unwrap();assert!(matches!(held.disposition,MutationDisposition::Unresolved(u) if u.same_request_locator=="uncertain-request"));
            if matches!(phase,Phase::Sync|Phase::Replace) {
                assert!(host.reconcile(&request,&NeverCancel).is_err());
                rejected(&host.resolve_uninstalled(&request,&head,true,&NeverCancel).unwrap(),RejectionCode::ReconciliationRequired);
                let resolved=host.read("workspace",None,&NeverCancel).unwrap();
                rejected(&host.mutate(&request,SET,None,&NeverCancel).unwrap(),RejectionCode::ReconciliationRequired);
                assert_eq!(host.read("workspace",None,&NeverCancel).unwrap().envelope.head,resolved.envelope.head);assert_eq!(resolved.envelope.head.revision,0);
                rejected(&host.reconcile(&request,&NeverCancel).unwrap(),RejectionCode::ReconciliationRequired);
            } else {let reconciled=host.reconcile(&request,&NeverCancel).unwrap();assert_eq!(committed(&reconciled).head.revision,1);assert_eq!(host.read("workspace",None,&NeverCancel).unwrap().envelope.head.revision,1);}
        }).unwrap();
    }
}
#[test]
fn persisted_byte_corruption_and_manual_edit_never_get_overwritten() {
    let root = TestRoot(root("corruption"));
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    let store = FileStore::new(Root::authorize(&root.0).unwrap(), Format::Json);
    p.with_host(store, &auth, &clock, issuer(), Limits::default(), |host| {
        let head = host
            .initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"file"),
                },
                &NeverCancel,
            )
            .unwrap();
        let bytes = std::fs::read(root.0.join("current.json")).unwrap();
        let mut corrupt: storage::Stored = serde_json::from_slice(&bytes).unwrap();
        corrupt.envelope.head.metadata_revision = 5;
        let corrupt = serde_json::to_vec_pretty(&corrupt).unwrap();
        std::fs::write(root.0.join("current.json"), &corrupt).unwrap();
        let request = support::command(
            &head,
            &auth,
            "must-not-overwrite",
            SET,
            clock.wall_seconds().unwrap(),
        );
        assert!(host.mutate(&request, SET, None, &NeverCancel).is_err());
        assert_eq!(std::fs::read(root.0.join("current.json")).unwrap(), corrupt);
        assert!(
            host.initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"file"),
                },
                &NeverCancel
            )
            .is_err()
        );
    })
    .unwrap();
}
#[test]
fn two_independent_file_writers_cas_one_state_transition() {
    let root = TestRoot(root("race"));
    let p = prepared();
    let clock = SystemClock::default();
    let auth = support::LocalAuthority::new(issuer());
    let first = FileStore::new(Root::authorize(&root.0).unwrap(), Format::Json);
    let second = FileStore::new(Root::authorize(&root.0).unwrap(), Format::Json);
    let head = p
        .with_host(&first, &auth, &clock, issuer(), Limits::default(), |h| {
            h.initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"file"),
                },
                &NeverCancel,
            )
            .unwrap()
        })
        .unwrap();
    let one = support::command(
        &head,
        &auth,
        "writer-one",
        SET,
        clock.wall_seconds().unwrap(),
    );
    let two = support::command(
        &head,
        &auth,
        "writer-two",
        SET,
        clock.wall_seconds().unwrap(),
    );
    let barrier = Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let (p, auth, clock, barrier) = (&p, &auth, &clock, &barrier);
        let spawn = |store, request| {
            scope.spawn(move || {
                p.with_host(store, auth, clock, issuer(), Limits::default(), |h| {
                    barrier.wait();
                    h.mutate(request, SET, None, &NeverCancel).unwrap()
                })
                .unwrap()
            })
        };
        let a = spawn(&first, one.as_slice());
        let b = spawn(&second, two.as_slice());
        [a.join().unwrap(), b.join().unwrap()]
    });
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r.disposition, MutationDisposition::Committed(_)))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r.disposition, MutationDisposition::Conflict(_)))
            .count(),
        1
    );
    p.with_host(&second, &auth, &clock, issuer(), Limits::default(), |h| {
        let state = h.read("workspace", None, &NeverCancel).unwrap();
        assert_eq!(state.envelope.head.revision, 1);
        assert_eq!(state.envelope.head.metadata_revision, 2);
        assert_eq!(state.envelope.receipts.len(), 2);
    })
    .unwrap();
}
#[test]
fn exact_receipt_inventory_nullable_fields_and_selected_bounds() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(
        Memory::default(),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |h| {
            let head = h
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let mut encoded = serde_json::to_value(&head).unwrap();
            encoded.as_object_mut().unwrap().remove("predecessor");
            assert!(serde_json::from_value::<Head>(encoded).is_err());
            let request =
                support::command(&head, &auth, "bound", SET, clock.wall_seconds().unwrap());
            h.mutate(&request, SET, None, &NeverCancel).unwrap();
            let state = h.read("workspace", None, &NeverCancel).unwrap();
            assert_eq!(
                state.envelope.head.receipt_inventory_sha256,
                receipt_inventory(&state.envelope.receipts).unwrap()
            );
            let mut smaller = h.limits;
            smaller.envelope_bytes = 32;
            assert!(storage::encode_json(&state, &smaller).is_err());
            let mut changed = state.clone();
            changed.receipt_bytes[0] = format!("{} ", changed.receipt_bytes[0]).into();
            let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
            assert!(changed.validate(&h.limits, &budget).is_err());
            let mut changed = state;
            changed.schema_version = 2;
            assert_eq!(
                changed.validate(&h.limits, &budget).unwrap_err().code,
                "migration_required"
            );
            let wrong = b"{}";
            let request = support::command(
                &head,
                &auth,
                "byte-tamper",
                SET,
                clock.wall_seconds().unwrap(),
            );
            let response = h.mutate(&request, wrong, None, &NeverCancel).unwrap();
            assert!(matches!(
                response.disposition,
                MutationDisposition::Conflict(_)
            )); // stale full head precedes payload admission
        },
    )
    .unwrap();
}
#[cfg(feature = "yaml")]
#[test]
fn yaml_selected_native_parser_rejects_duplicate_keys_and_types() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(
        Memory::default(),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |h| {
            h.initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"memory"),
                },
                &NeverCancel,
            )
            .unwrap();
            let stored = h.read("workspace", None, &NeverCancel).unwrap();
            let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
            let yaml = storage::encode_yaml(&stored, &h.limits).unwrap();
            let decoded = storage::decode_yaml(&yaml, &h.limits, &budget).unwrap();
            assert_eq!(decoded.payload(&h.limits).unwrap(), initial());
            let mut duplicate = yaml.clone();
            duplicate.extend_from_slice(b"schema_version: 1\n");
            assert!(storage::decode_yaml(&duplicate, &h.limits, &budget).is_err());
            let text = String::from_utf8(yaml)
                .unwrap()
                .replace("schema_version: 1", "schema_version: true");
            assert!(storage::decode_yaml(text.as_bytes(), &h.limits, &budget).is_err());
        },
    )
    .unwrap();
}

#[test]
fn native_actor_and_session_binding_changes_conflict_without_reduction() {
    let p = prepared();
    let clock = FakeClock::new();
    let store = Memory::default();
    let auth = support::LocalAuthority::new(issuer());
    let request = p
        .with_host(&store, &auth, &clock, issuer(), Limits::default(), |h| {
            let head = h
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let request = support::command(
                &head,
                &auth,
                "native-binding",
                SET,
                clock.wall_seconds().unwrap(),
            );
            h.mutate(&request, SET, None, &NeverCancel).unwrap();
            request
        })
        .unwrap();
    for actor in [true, false] {
        let mut changed = support::LocalAuthority::new(issuer());
        if actor {
            changed.actor_evidence = b"different verified native actor".to_vec();
        } else {
            changed.session_evidence = b"different verified native session".to_vec();
        }
        changed.admit(&request);
        p.with_host(&store, &changed, &clock, issuer(), Limits::default(), |h| {
            assert!(matches!(
                h.mutate(&request, SET, None, &NeverCancel)
                    .unwrap()
                    .disposition,
                MutationDisposition::Conflict(c) if c.reason == ConflictReason::SameIdChangedBinding
            ));
            let state = h.read("workspace", None, &NeverCancel).unwrap();
            assert_eq!(state.envelope.head.revision, 1);
            assert_eq!(state.envelope.head.metadata_revision, 1);
        })
        .unwrap();
    }
}
#[test]
fn rollback_of_real_file_rejects_against_independent_anchor() {
    let root = TestRoot(root("rollback"));
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    let store = FileStore::new(Root::authorize(&root.0).unwrap(), Format::Json);
    p.with_host(store, &auth, &clock, issuer(), Limits::default(), |h| {
        let zero = h
            .initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"file"),
                },
                &NeverCancel,
            )
            .unwrap();
        let zero_bytes = std::fs::read(root.0.join("current.json")).unwrap();
        let request = support::command(
            &zero,
            &auth,
            "advance-before-rollback",
            SET,
            clock.wall_seconds().unwrap(),
        );
        h.mutate(&request, SET, None, &NeverCancel).unwrap();
        let independent = h
            .read("workspace", None, &NeverCancel)
            .unwrap()
            .envelope
            .head;
        std::fs::write(root.0.join("current.json"), &zero_bytes).unwrap();
        let new = support::command(
            &zero,
            &auth,
            "after-rollback",
            SET,
            clock.wall_seconds().unwrap(),
        );
        assert!(matches!(
            h.mutate(&new, SET, Some(&independent), &NeverCancel)
                .unwrap()
                .disposition,
            MutationDisposition::Conflict(c) if c.reason == ConflictReason::Rollback
        ));
        assert_eq!(
            std::fs::read(root.0.join("current.json")).unwrap(),
            zero_bytes
        );
        assert!(
            h.read("workspace", Some(&independent), &NeverCancel)
                .is_err()
        );
    })
    .unwrap();
}
#[test]
fn precommit_auth_revocation_and_original_deadline_hold_actual_state() {
    use regen_host::{AdminOperation, Authentication, NativeObservation};
    struct NativeCheck<'a> {
        inner: &'a support::LocalAuthority,
        clock: &'a FakeClock,
        calls: AtomicU64,
        deadline: bool,
    }
    impl Authentication for NativeCheck<'_> {
        fn observe(&self, c: &Command, d: &str, now: u64) -> Result<NativeObservation> {
            let count = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if count == 3 {
                if self.deadline {
                    self.clock.mono.store(6000, Ordering::SeqCst);
                } else {
                    return Err(Error::invalid(
                        "unauthorized",
                        "native capability revoked before commit",
                    ));
                }
            }
            self.inner.observe(c, d, now)
        }
        fn admin(&self, o: AdminOperation, w: &str, h: Option<&Head>, now: u64) -> Result<()> {
            self.inner.admin(o, w, h, now)
        }
    }
    for deadline in [false, true] {
        let p = prepared();
        let clock = FakeClock::new();
        let inner = support::LocalAuthority::new(issuer());
        let auth = NativeCheck {
            inner: &inner,
            clock: &clock,
            calls: AtomicU64::new(0),
            deadline,
        };
        let store = Memory::default();
        p.with_host(&store, &auth, &clock, issuer(), Limits::default(), |h| {
            let zero = h
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let request = support::command(
                &zero,
                &inner,
                "final-native-check",
                SET,
                clock.wall_seconds().unwrap(),
            );
            let result = h.mutate(&request, SET, None, &NeverCancel);
            if deadline {
                rejected(&result.unwrap(), RejectionCode::LimitExceeded);
            } else {
                rejected(&result.unwrap(), RejectionCode::Unauthorized);
            }
            assert_eq!(auth.calls.load(Ordering::SeqCst), 3);
            let state = h.read("workspace", None, &NeverCancel).unwrap();
            assert_eq!(state.envelope.head, zero);
            assert!(state.envelope.receipts.is_empty());
            assert_eq!(state.payload(&h.limits).unwrap(), initial());
        })
        .unwrap();
    }
}
fn observe_read_lock(
    h: &regen_host::Host<'_, FileStore>,
    root: &std::path::Path,
    mono: &AtomicU64,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    use regen_core::contracts::Disposition;

    struct CancelAt<'a>(&'a AtomicU64, u64);
    impl regen_core::Cancellation for CancelAt<'_> {
        fn is_cancelled(&self) -> bool {
            self.0.load(Ordering::SeqCst) >= self.1
        }
    }

    let lock_wait_ms = h.limits.lock_wait_ms;
    let transaction_ms = h.limits.transaction_ms;
    let zero = h
        .read("workspace", None, &NeverCancel)
        .map_err(|failure| failure.error)?
        .envelope
        .head;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join(".regen-store.lock"))?;
    lock.try_lock()?;

    let before = mono.load(Ordering::SeqCst);
    let read = h.read("workspace", None, &NeverCancel);
    let waited = mono.load(Ordering::SeqCst) - before;
    assert!(
        (lock_wait_ms..transaction_ms).contains(&waited),
        "lock wait consumed {waited} logical ms; expected {lock_wait_ms}..{transaction_ms}"
    );
    assert!(
        matches!(&read, Err(failure)
            if failure.error.disposition == Disposition::LimitExceeded
                && failure.error.message == "lock wait"
                && failure.phase == Some(Phase::Lock)),
        "expected lock wait limit, got {read:?}"
    );

    // Admit the read and let it retry the held lock before cancelling.
    let cancel_at = mono.load(Ordering::SeqCst) + lock_wait_ms / 2;
    let read = h.read("workspace", None, &CancelAt(mono, cancel_at));
    assert!(
        matches!(&read, Err(failure)
            if failure.error.disposition == Disposition::Cancelled
                && failure.phase == Some(Phase::Lock)),
        "expected cancellation during lock wait, got {read:?}"
    );
    drop(lock);
    let head = h
        .read("workspace", None, &NeverCancel)
        .map_err(|failure| failure.error)?
        .envelope
        .head;
    assert_eq!(head, zero);
    Ok(())
}

#[test]
fn cooperating_lock_wait_and_cancellation_are_bounded_observations()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    // Each budget observation advances logical time; scheduler and filesystem delays do not.
    struct LockClock(FakeClock);
    impl Clock for LockClock {
        fn wall_seconds(&self) -> Result<u64> {
            self.0.wall_seconds()
        }
        fn monotonic_ms(&self) -> u64 {
            self.0.mono.fetch_add(1, Ordering::SeqCst)
        }
    }
    let root = TestRoot(root("lock"));
    let p = prepared();
    let clock = LockClock(FakeClock::new());
    let auth = support::LocalAuthority::new(issuer());
    let store = FileStore::new(Root::authorize(&root.0).unwrap(), Format::Json);
    let limits = Limits {
        lock_wait_ms: 10,
        ..Limits::default()
    };
    p.with_host(store, &auth, &clock, issuer(), limits, |h| {
        let zero = h.initialize(regen_host::Initialization { workspace: "workspace", epoch: "epoch", lineage: "lineage", model: p.identity.clone(), media_type: "application/json", state: &initial(), sync_profile: support::binding("sync", b"file") }, &NeverCancel)
            .unwrap();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.0.join(".regen-store.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        let request = support::command(
            &zero,
            &auth,
            "lock-wait",
            SET,
            clock.wall_seconds().unwrap(),
        );
        let result = h.mutate(&request, SET, None, &NeverCancel).unwrap();
        assert!(matches!(
            result.disposition,
            MutationDisposition::Unresolved(u) if u.phase == Phase::Lock && u.candidate_head.is_none()
        ));
        drop(lock);
        struct Cancel;
        impl regen_core::Cancellation for Cancel {
            fn is_cancelled(&self) -> bool {
                true
            }
        }
        assert!(h.mutate(&request, SET, None, &Cancel).is_err());
        assert_eq!(
            h.read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head,
            zero
        );
    })
    .unwrap();

    // Unlike mutate, read exposes the underlying lock failure.
    let store = FileStore::new(Root::authorize(&root.0)?, Format::Json);
    p.with_host(store, &auth, &clock, issuer(), limits, |h| {
        observe_read_lock(&h, &root.0, &clock.0.mono)
    })?
}
#[cfg(unix)]
#[test]
fn symlinks_and_nonregular_store_nodes_fail_before_open_or_overwrite() {
    use std::os::unix::fs::symlink;
    let root = TestRoot(root("custody"));
    let outside = TestRoot(self::root("outside"));
    std::fs::write(outside.0.join("sentinel"), b"protected").unwrap();
    symlink(outside.0.join("sentinel"), root.0.join("current.json")).unwrap();
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(
        FileStore::new(Root::authorize(&root.0).unwrap(), Format::Json),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |h| {
            assert!(
                h.initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"file"),
                    },
                    &NeverCancel
                )
                .is_err()
            );
            assert_eq!(
                std::fs::read(outside.0.join("sentinel")).unwrap(),
                b"protected"
            );
        },
    )
    .unwrap();
}
#[cfg(feature = "sqlite")]
#[test]
fn sqlite_uncertain_commit_reopens_and_queries_original_request() {
    for phase in [
        Phase::Sync,
        Phase::Replace,
        Phase::DirectorySync,
        Phase::Readback,
        Phase::Cleanup,
    ] {
        let root = TestRoot(root("sqlite-fault"));
        let p = prepared();
        let clock = FakeClock::new();
        let auth = support::LocalAuthority::new(issuer());
        let armed = Arc::new(AtomicBool::new(false));
        let store = regen_host::sqlite::Sqlite::with_faults(
            Root::authorize(&root.0).unwrap(),
            OnceFault {
                phase,
                armed: armed.clone(),
            },
        );
        let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
        store
            .migrate_empty_v0(true, &Limits::default(), &budget)
            .unwrap();
        let request=p.with_host(&store,&auth,&clock,issuer(),Limits::default(),|h| {
            let zero=h.initialize(regen_host::Initialization { workspace: "workspace", epoch: "epoch", lineage: "lineage", model: p.identity.clone(), media_type: "application/json", state: &initial(), sync_profile: support::binding("sync",b"SQLite full sync") }, &NeverCancel).unwrap();let request=support::command(&zero,&auth,"sqlite-uncertain",SET,clock.wall_seconds().unwrap());
            armed.store(true,Ordering::SeqCst);assert!(matches!(h.mutate(&request,SET,None,&NeverCancel).unwrap().disposition,MutationDisposition::Unresolved(u) if u.phase==phase));(request,zero)
        }).unwrap();
        drop(store);
        let store = regen_host::sqlite::Sqlite::new(Root::authorize(&root.0).unwrap());
        p.with_host(&store, &auth, &clock, issuer(), Limits::default(), |h| {
            if matches!(phase, Phase::Sync | Phase::Replace) {
                assert!(h.reconcile(&request.0, &NeverCancel).is_err());
                rejected(
                    &h.resolve_uninstalled(&request.0, &request.1, true, &NeverCancel)
                        .unwrap(),
                    RejectionCode::ReconciliationRequired,
                );
                rejected(
                    &h.reconcile(&request.0, &NeverCancel).unwrap(),
                    RejectionCode::ReconciliationRequired,
                );
                let prior = h
                    .read("workspace", None, &NeverCancel)
                    .unwrap()
                    .envelope
                    .head;
                rejected(
                    &h.mutate(&request.0, SET, None, &NeverCancel).unwrap(),
                    RejectionCode::ReconciliationRequired,
                );
                assert_eq!(
                    h.read("workspace", None, &NeverCancel)
                        .unwrap()
                        .envelope
                        .head,
                    prior
                );
                assert_eq!(prior.revision, 0);
            } else {
                assert_eq!(
                    committed(&h.reconcile(&request.0, &NeverCancel).unwrap())
                        .head
                        .revision,
                    1
                );
            }
        })
        .unwrap();
    }
}
#[cfg(feature = "sqlite")]
#[test]
fn unknown_sqlite_schema_version_requires_explicit_nondestructive_migration() {
    let root = TestRoot(root("sqlite-version"));
    let store = regen_host::sqlite::Sqlite::new(Root::authorize(&root.0).unwrap());
    let clock = SystemClock::default();
    let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
    store
        .migrate_empty_v0(true, &Limits::default(), &budget)
        .unwrap();
    let db = rusqlite::Connection::open(root.0.join("current.sqlite")).unwrap();
    db.pragma_update(None, "user_version", 2).unwrap();
    drop(db);
    assert!(
        store
            .migrate_empty_v0(true, &Limits::default(), &budget)
            .is_err()
    );
    assert!(
        store
            .reconcile(
                "same",
                &Limits::default(),
                &budget,
                &|| panic!("no cleanup authorized"),
                |current, _| Ok(current.cloned())
            )
            .is_err()
    );
    let db = rusqlite::Connection::open(root.0.join("current.sqlite")).unwrap();
    let version: u32 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 2);
}

#[test]
fn exact_payload_mismatch_is_retained_and_duplicate_never_becomes_a_mutation() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(
        Memory::default(),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |h| {
            let zero = h
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let request = support::command(
                &zero,
                &auth,
                "wrong-payload-bytes",
                SET,
                clock.wall_seconds().unwrap(),
            );
            let rejected_first = h.mutate(&request, b"{}", None, &NeverCancel).unwrap();
            rejected(&rejected_first, RejectionCode::InvalidCommand);
            let head = h
                .read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head;
            assert_eq!(head.revision, 0);
            assert_eq!(head.metadata_revision, 1);
            let duplicate = h.mutate(&request, SET, None, &NeverCancel).unwrap();
            assert_eq!(
                regen_state::metadata_json(&duplicate.receipt).unwrap(),
                regen_state::metadata_json(&rejected_first.receipt).unwrap()
            );
            assert_eq!(
                h.read("workspace", None, &NeverCancel)
                    .unwrap()
                    .envelope
                    .head,
                head
            );
        },
    )
    .unwrap();
}
#[test]
fn selected_command_and_state_bounds_precede_expensive_admission() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    let state = Memory::default();
    let limits = Limits {
        state_bytes: 1,
        ..Limits::default()
    };
    p.with_host(&state, &auth, &clock, issuer(), limits, |h| {
        assert!(
            h.initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"memory"),
                },
                &NeverCancel
            )
            .is_err()
        );
        let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
        assert!(
            state
                .reconcile(
                    "initialize",
                    &limits,
                    &budget,
                    &|| panic!("no cleanup authorized"),
                    |current, _| Ok(current.cloned())
                )
                .unwrap()
                .is_none()
        );
    })
    .unwrap();
    let limits = Limits {
        command_bytes: 8,
        ..Limits::default()
    };
    p.with_host(Memory::default(), &auth, &clock, issuer(), limits, |h| {
        let zero = h
            .initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"memory"),
                },
                &NeverCancel,
            )
            .unwrap();
        let request = support::command(
            &zero,
            &auth,
            "over-selected-command-cap",
            SET,
            clock.wall_seconds().unwrap(),
        );
        rejected(
            &h.mutate(&request, SET, None, &NeverCancel).unwrap(),
            RejectionCode::LimitExceeded,
        );
        assert_eq!(
            h.read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head,
            zero
        );
    })
    .unwrap();
}
#[test]
fn frozen_mathematical_integer_policy_preserves_original_request_identity() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(
        Memory::default(),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |h| {
            let zero = h
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let request = support::command(
                &zero,
                &auth,
                "decimal-integer-token",
                SET,
                clock.wall_seconds().unwrap(),
            );
            let numeric = String::from_utf8(request)
                .unwrap()
                .replace("\"revision\":0", "\"revision\":0.0")
                .into_bytes();
            auth.admit(&numeric);
            let result = h.mutate(&numeric, SET, None, &NeverCancel).unwrap();
            assert_eq!(committed(&result).head.revision, 1);
            result
                .receipt
                .as_ref()
                .unwrap()
                .with_view(|view| {
                    assert_eq!(view.format.as_str(), "regen.mutation-receipt/1");
                    assert_eq!(view.expected_head.revision.0, 0);
                    match view.disposition {
                        regen_state::contracts::MutationDisposition::V2(c) => {
                            assert_eq!(c.head.revision.0, 1);
                            assert!(c.semantic_changed.0);
                            assert_eq!(c.readback, Readback::NotObserved);
                        }
                        _ => panic!("borrowed receipt lost committed disposition"),
                    }
                })
                .unwrap();
            assert_eq!(
                result.receipt.unwrap().request_sha256,
                regen_core::sha256(&numeric)
            );
            let current = h.read("workspace", None, &NeverCancel).unwrap();
            let encoded = String::from_utf8(storage::encode_json(&current, &h.limits).unwrap())
                .unwrap()
                .replace("\"schema_version\": 1", "\"schema_version\": 1.0");
            let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
            assert_eq!(
                storage::decode_json(encoded.as_bytes(), &h.limits, &budget)
                    .unwrap()
                    .envelope
                    .head,
                current.envelope.head
            );
        },
    )
    .unwrap();
}

#[test]
fn request_expiry_during_native_staging_cannot_cross_physical_install_boundary() {
    struct AdvanceDuringSync<'a> {
        clock: &'a FakeClock,
        armed: Arc<AtomicBool>,
    }
    impl Faults for AdvanceDuringSync<'_> {
        fn before(&self, phase: Phase) -> Result<()> {
            if phase == Phase::Sync && self.armed.swap(false, Ordering::SeqCst) {
                self.clock.wall.fetch_add(301, Ordering::SeqCst);
            }
            Ok(())
        }
    }
    let root = TestRoot(root("physical-admission"));
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    let armed = Arc::new(AtomicBool::new(false));
    let hook = AdvanceDuringSync {
        clock: &clock,
        armed: armed.clone(),
    };
    let store = FileStore::with_faults(Root::authorize(&root.0).unwrap(), Format::Json, hook);
    p.with_host(&store, &auth, &clock, issuer(), Limits::default(), |h| {
        let zero = h
            .initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"file"),
                },
                &NeverCancel,
            )
            .unwrap();
        let request = support::command(
            &zero,
            &auth,
            "expires-while-staging",
            SET,
            clock.wall_seconds().unwrap(),
        );
        armed.store(true, Ordering::SeqCst);
        assert!(matches!(
            h.mutate(&request, SET, None, &NeverCancel)
                .unwrap()
                .disposition,
            MutationDisposition::Unresolved(u) if u.phase == Phase::Replace
        ));
        let persisted: storage::Stored =
            serde_json::from_slice(&std::fs::read(root.0.join("current.json")).unwrap()).unwrap();
        assert_eq!(persisted.envelope.head, zero);
        let mut changed: Command = wire::decode(&request).unwrap();
        changed.actor_correlation = "changed-issued-binding".into();
        let changed = regen_state::metadata_json(&changed).unwrap();
        auth.admit(&changed);
        assert!(
            h.resolve_uninstalled(&changed, &zero, true, &NeverCancel)
                .is_err()
        );
        rejected(
            &h.resolve_uninstalled(&request, &zero, true, &NeverCancel)
                .unwrap(),
            RejectionCode::ReconciliationRequired,
        );
        rejected(
            &h.mutate(&request, SET, None, &NeverCancel).unwrap(),
            RejectionCode::ReconciliationRequired,
        );
        let current = h.read("workspace", None, &NeverCancel).unwrap();
        assert_eq!(current.envelope.head.revision, 0);
        assert_eq!(current.envelope.head.metadata_revision, 1);
        assert_eq!(current.payload(&h.limits).unwrap(), initial());
    })
    .unwrap();
}

#[cfg(feature = "sqlite")]
#[test]
fn oversized_native_sqlite_journal_is_held_before_database_open() {
    let root = TestRoot(root("sqlite-native-file-bound"));
    let clock = SystemClock::default();
    let limits = Limits::default();
    let store = regen_host::sqlite::Sqlite::new(Root::authorize(&root.0).unwrap());
    let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
    store.migrate_empty_v0(true, &limits, &budget).unwrap();
    let before = std::fs::read(root.0.join("current.sqlite")).unwrap();
    let journal = std::fs::File::create(root.0.join("current.sqlite-journal")).unwrap();
    journal.set_len(40 * 1024 * 1024).unwrap();
    drop(journal);
    let failure = store
        .reconcile(
            "native-file-bound",
            &limits,
            &budget,
            &|| panic!("no cleanup authorized"),
            |current, _| Ok(current.cloned()),
        )
        .unwrap_err();
    assert_eq!(
        failure.error.disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
    assert_eq!(
        std::fs::read(root.0.join("current.sqlite")).unwrap(),
        before
    );
}

struct WorkspaceAuthority<'a> {
    inner: &'a support::LocalAuthority,
    workspace: &'a str,
}
impl regen_host::Authentication for WorkspaceAuthority<'_> {
    fn observe(
        &self,
        command: &Command,
        digest: &str,
        now: u64,
    ) -> Result<regen_host::NativeObservation> {
        if command.expected_head.workspace != self.workspace {
            return Err(Error::invalid("unauthorized", "native workspace scope"));
        }
        regen_host::Authentication::observe(self.inner, command, digest, now)
    }
    fn admin(
        &self,
        operation: regen_host::AdminOperation,
        workspace: &str,
        expected: Option<&Head>,
        now: u64,
    ) -> Result<()> {
        if workspace != self.workspace {
            return Err(Error::invalid("unauthorized", "native workspace scope"));
        }
        regen_host::Authentication::admin(self.inner, operation, workspace, expected, now)
    }
}

#[test]
fn wrong_workspace_dispatch_cannot_disclose_the_actual_head() {
    let root = TestRoot(root("workspace-disclosure"));
    let prepared = prepared();
    let clock = FakeClock::new();
    let authority = support::LocalAuthority::new(issuer());
    let store = FileStore::new(Root::authorize(&root.0).unwrap(), Format::Json);
    let head = prepared
        .with_host(
            &store,
            &authority,
            &clock,
            issuer(),
            Limits::default(),
            |host| {
                host.initialize(
                    regen_host::Initialization {
                        workspace: "workspace-a",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: prepared.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"file"),
                    },
                    &NeverCancel,
                )
                .unwrap()
            },
        )
        .unwrap();
    let before = std::fs::read(root.0.join("current.json")).unwrap();
    let mut other = head;
    other.workspace = "workspace-b".into();
    other.seal().unwrap();
    let request = support::command(
        &other,
        &authority,
        "wrong-root",
        SET,
        clock.wall_seconds().unwrap(),
    );
    let scoped = WorkspaceAuthority {
        inner: &authority,
        workspace: "workspace-b",
    };
    prepared
        .with_host(
            &store,
            &scoped,
            &clock,
            issuer(),
            Limits::default(),
            |host| {
                assert!(host.read("workspace-b", None, &NeverCancel).is_err());
                let response = host.mutate(&request, SET, None, &NeverCancel).unwrap();
                rejected(&response, RejectionCode::Unauthorized);
                assert!(response.receipt.is_none());
            },
        )
        .unwrap();
    assert_eq!(std::fs::read(root.0.join("current.json")).unwrap(), before);
    assert!(!root.0.join(".regen-store.pending").exists());
}

fn wrong_request_cannot_clean_pending<B: Store>(
    store: &B,
    root: &std::path::Path,
    armed: &AtomicBool,
) {
    let prepared = prepared();
    let clock = FakeClock::new();
    let authority = support::LocalAuthority::new(issuer());
    prepared
        .with_host(
            store,
            &authority,
            &clock,
            issuer(),
            Limits::default(),
            |host| {
                let zero = host
                    .initialize(
                        regen_host::Initialization {
                            workspace: "workspace",
                            epoch: "epoch",
                            lineage: "lineage",
                            model: prepared.identity.clone(),
                            media_type: "application/json",
                            state: &initial(),
                            sync_profile: support::binding("sync", b"actual selected backend"),
                        },
                        &NeverCancel,
                    )
                    .unwrap();
                let original = support::command(
                    &zero,
                    &authority,
                    "same-locator",
                    SET,
                    clock.wall_seconds().unwrap(),
                );
                armed.store(true, Ordering::SeqCst);
                let response = host.mutate(&original, SET, None, &NeverCancel).unwrap();
                assert!(matches!(
                    response.disposition,
                    MutationDisposition::Unresolved(_)
                ));
                let pending = std::fs::read(root.join(".regen-store.pending")).unwrap();
                let other_payload = br#"{"kind":"rename","title":"different request"}"#;
                let wrong = support::command(
                    &zero,
                    &authority,
                    "same-locator",
                    other_payload,
                    clock.wall_seconds().unwrap(),
                );
                if let Ok(response) = host.reconcile(&wrong, &NeverCancel) {
                    assert!(!matches!(
                        response.disposition,
                        MutationDisposition::Committed(_)
                    ));
                }
                assert_eq!(
                    std::fs::read(root.join(".regen-store.pending")).unwrap(),
                    pending,
                    "wrong request must not erase original uncertainty custody"
                );
                let recovered = host.reconcile(&original, &NeverCancel).unwrap();
                assert_eq!(committed(&recovered).head.revision, 1);
                assert!(!root.join(".regen-store.pending").exists());
                assert_eq!(
                    host.read("workspace", None, &NeverCancel)
                        .unwrap()
                        .envelope
                        .head
                        .revision,
                    1
                );
            },
        )
        .unwrap();
}

#[test]
fn file_reconciliation_checks_original_binding_before_cleanup() {
    let root = TestRoot(root("file-cleanup-binding"));
    let armed = Arc::new(AtomicBool::new(false));
    let store = FileStore::with_faults(
        Root::authorize(&root.0).unwrap(),
        Format::Json,
        OnceFault {
            phase: Phase::Cleanup,
            armed: armed.clone(),
        },
    );
    wrong_request_cannot_clean_pending(&store, &root.0, &armed);
}

#[cfg(feature = "sqlite")]
#[test]
fn sqlite_reconciliation_checks_original_binding_before_cleanup() {
    let root = TestRoot(root("sqlite-cleanup-binding"));
    let armed = Arc::new(AtomicBool::new(false));
    let store = regen_host::sqlite::Sqlite::with_faults(
        Root::authorize(&root.0).unwrap(),
        OnceFault {
            phase: Phase::Cleanup,
            armed: armed.clone(),
        },
    );
    let clock = FakeClock::new();
    let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
    store
        .migrate_empty_v0(true, &Limits::default(), &budget)
        .unwrap();
    wrong_request_cannot_clean_pending(&store, &root.0, &armed);
}

fn wrong_workspace_pending_is_private(read_path: bool) {
    let root = TestRoot(root("pending-workspace-disclosure"));
    let prepared = prepared();
    let clock = FakeClock::new();
    let authority = support::LocalAuthority::new(issuer());
    let armed = Arc::new(AtomicBool::new(false));
    let store = FileStore::with_faults(
        Root::authorize(&root.0).unwrap(),
        Format::Json,
        OnceFault {
            phase: Phase::Cleanup,
            armed: armed.clone(),
        },
    );
    let head = prepared
        .with_host(
            &store,
            &authority,
            &clock,
            issuer(),
            Limits::default(),
            |host| {
                let head = host
                    .initialize(
                        regen_host::Initialization {
                            workspace: "workspace-a",
                            epoch: "epoch",
                            lineage: "lineage",
                            model: prepared.identity.clone(),
                            media_type: "application/json",
                            state: &initial(),
                            sync_profile: support::binding("sync", b"file"),
                        },
                        &NeverCancel,
                    )
                    .unwrap();
                let request = support::command(
                    &head,
                    &authority,
                    "pending-a",
                    SET,
                    clock.wall_seconds().unwrap(),
                );
                armed.store(true, Ordering::SeqCst);
                assert!(matches!(
                    host.mutate(&request, SET, None, &NeverCancel)
                        .unwrap()
                        .disposition,
                    MutationDisposition::Unresolved(_)
                ));
                head
            },
        )
        .unwrap();
    let pending = std::fs::read(root.0.join(".regen-store.pending")).unwrap();
    let mut other = head;
    other.workspace = "workspace-b".into();
    other.seal().unwrap();
    let request = support::command(
        &other,
        &authority,
        "wrong-root",
        SET,
        clock.wall_seconds().unwrap(),
    );
    let scoped = WorkspaceAuthority {
        inner: &authority,
        workspace: "workspace-b",
    };
    prepared
        .with_host(
            &store,
            &scoped,
            &clock,
            issuer(),
            Limits::default(),
            |host| {
                if read_path {
                    let error = host.read("workspace-b", None, &NeverCancel).unwrap_err();
                    assert!(
                        error.pending.is_none(),
                        "foreign pending heads must not cross the host error boundary"
                    );
                } else {
                    rejected(
                        &host.mutate(&request, SET, None, &NeverCancel).unwrap(),
                        RejectionCode::Unauthorized,
                    );
                }
            },
        )
        .unwrap();
    assert_eq!(
        std::fs::read(root.0.join(".regen-store.pending")).unwrap(),
        pending
    );
}

#[test]
fn wrong_workspace_pending_read_does_not_disclose_heads() {
    wrong_workspace_pending_is_private(true);
}

#[test]
fn wrong_workspace_pending_mutation_does_not_disclose_heads() {
    wrong_workspace_pending_is_private(false);
}

#[test]
fn historical_receipt_lookup_does_not_claim_a_new_candidate_readback() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    let root = TestRoot(root("historical-receipt-readback"));
    p.with_host(
        FileStore::new(Root::authorize(&root.0).unwrap(), Format::Json),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |host| {
            let zero = host
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let first = support::command(&zero, &auth, "first", SET, clock.wall_seconds().unwrap());
            let response = host.mutate(&first, SET, None, &NeverCancel).unwrap();
            assert!(response.readback_observed);
            let original = regen_state::metadata_json(response.receipt.as_ref().unwrap()).unwrap();
            let one = host
                .read("workspace", None, &NeverCancel)
                .unwrap()
                .envelope
                .head;
            let payload = br#"{"kind":"set","channel":0,"value":8}"#;
            let second = support::command(
                &one,
                &auth,
                "second",
                payload,
                clock.wall_seconds().unwrap(),
            );
            assert_eq!(
                committed(&host.mutate(&second, payload, None, &NeverCancel).unwrap())
                    .head
                    .revision,
                2
            );
            for replay in [
                host.mutate(&first, SET, None, &NeverCancel).unwrap(),
                host.reconcile(&first, &NeverCancel).unwrap(),
            ] {
                assert_eq!(committed(&replay).head.revision, 1);
                assert_eq!(
                    regen_state::metadata_json(replay.receipt.as_ref().unwrap()).unwrap(),
                    original
                );
                assert!(
                    !replay.readback_observed,
                    "historical receipt presence is not a new candidate readback"
                );
            }
            assert_eq!(
                host.read("workspace", None, &NeverCancel)
                    .unwrap()
                    .envelope
                    .head
                    .revision,
                2
            );
        },
    )
    .unwrap();
}

#[test]
fn duplicate_request_cannot_bypass_an_independent_rollback_anchor() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(Memory::default(), &auth, &clock, issuer(), Limits::default(), |host| {
        let zero = host.initialize(regen_host::Initialization { workspace: "workspace", epoch: "epoch", lineage: "lineage", model: p.identity.clone(), media_type: "application/json", state: &initial(), sync_profile: support::binding("sync", b"memory") }, &NeverCancel).unwrap();
        let request = support::command(&zero, &auth, "anchor-replay", SET, clock.wall_seconds().unwrap());
        host.mutate(&request, SET, None, &NeverCancel).unwrap();
        let current = host.read("workspace", None, &NeverCancel).unwrap();
        let mut independent = current.envelope.head.clone();
        independent.revision += 1;
        independent.metadata_revision += 1;
        independent.seal().unwrap();
        let response = host.mutate(&request, SET, Some(&independent), &NeverCancel).unwrap();
        assert!(matches!(&response.disposition, MutationDisposition::Conflict(c) if c.reason == ConflictReason::Rollback));
        assert!(response.receipt.is_none());
        assert_eq!(host.read("workspace", None, &NeverCancel).unwrap().envelope.head, current.envelope.head);
    }).unwrap();
}

#[test]
fn native_read_permission_does_not_require_export_permission() {
    struct NoExport<'a>(&'a support::LocalAuthority);
    impl regen_host::Authentication for NoExport<'_> {
        fn observe(
            &self,
            command: &Command,
            digest: &str,
            now: u64,
        ) -> Result<regen_host::NativeObservation> {
            regen_host::Authentication::observe(self.0, command, digest, now)
        }
        fn admin(
            &self,
            operation: regen_host::AdminOperation,
            workspace: &str,
            expected: Option<&Head>,
            now: u64,
        ) -> Result<()> {
            if matches!(operation, regen_host::AdminOperation::Export) {
                return Err(Error::invalid(
                    "unauthorized",
                    "native export permission withheld",
                ));
            }
            regen_host::Authentication::admin(self.0, operation, workspace, expected, now)
        }
    }
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    let policy = NoExport(&auth);
    p.with_host(
        Memory::default(),
        &policy,
        &clock,
        issuer(),
        Limits::default(),
        |host| {
            let head = host
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let current = host
                .read("workspace", None, &NeverCancel)
                .expect("native state read is separately authorized");
            assert_eq!(current.payload(&host.limits).unwrap(), initial());
            assert_eq!(
                host.export("workspace", &head, true, &NeverCancel)
                    .unwrap_err()
                    .error
                    .code,
                "unauthorized"
            );
        },
    )
    .unwrap();
}

#[test]
fn self_consistent_foreign_conflict_head_is_not_valid_store_content() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(
        Memory::default(),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |host| {
            let zero = host
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let first =
                support::command(&zero, &auth, "advance", SET, clock.wall_seconds().unwrap());
            host.mutate(&first, SET, None, &NeverCancel).unwrap();
            let stale = support::command(&zero, &auth, "stale", SET, clock.wall_seconds().unwrap());
            assert!(matches!(
                host.mutate(&stale, SET, None, &NeverCancel)
                    .unwrap()
                    .disposition,
                MutationDisposition::Conflict(_)
            ));
            let mut stored = host.read("workspace", None, &NeverCancel).unwrap();
            let receipt = stored.envelope.receipts.last_mut().unwrap();
            let MutationDisposition::Conflict(conflict) = &mut receipt.disposition else {
                panic!("expected stale-head conflict")
            };
            conflict.actual_head.workspace = "foreign-workspace".into();
            conflict.actual_head.seal().unwrap();
            *stored.receipt_bytes.last_mut().unwrap() =
                String::from_utf8(regen_state::metadata_json(receipt).unwrap())
                    .unwrap()
                    .into();
            stored.seal().unwrap();
            let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
            assert!(
                stored.validate(&host.limits, &budget).is_err(),
                "a consistent digest does not bind a foreign conflict head to this workspace"
            );
        },
    )
    .unwrap();
}

#[test]
fn model_rejection_diagnostics_survive_recording_and_duplicate_lookup() {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(
        Memory::default(),
        &auth,
        &clock,
        issuer(),
        Limits::default(),
        |host| {
            let zero = host
                .initialize(
                    regen_host::Initialization {
                        workspace: "workspace",
                        epoch: "epoch",
                        lineage: "lineage",
                        model: p.identity.clone(),
                        media_type: "application/json",
                        state: &initial(),
                        sync_profile: support::binding("sync", b"memory"),
                    },
                    &NeverCancel,
                )
                .unwrap();
            let invalid = br#"{"kind":"set","channel":2,"value":7}"#;
            let request = support::command(
                &zero,
                &auth,
                "invalid-with-diagnostic",
                invalid,
                clock.wall_seconds().unwrap(),
            );
            let response = host.mutate(&request, invalid, None, &NeverCancel).unwrap();
            let MutationDisposition::Rejected(rejection) = &response.disposition else {
                panic!("invalid channel must be rejected")
            };
            assert_eq!(rejection.code, RejectionCode::InvalidCommand);
            assert_eq!(
                rejection
                    .diagnostics
                    .iter()
                    .map(|d| d.code.as_str())
                    .collect::<Vec<_>>(),
                ["invalid_command"]
            );
            assert_eq!(
                rejection.diagnostics[0].phase,
                regen_core::contracts::DiagnosticPhase::Operation
            );
            let replay = host.mutate(&request, invalid, None, &NeverCancel).unwrap();
            assert_eq!(
                regen_state::metadata_json(replay.receipt.as_ref().unwrap()).unwrap(),
                regen_state::metadata_json(response.receipt.as_ref().unwrap()).unwrap()
            );
        },
    )
    .unwrap();
}
