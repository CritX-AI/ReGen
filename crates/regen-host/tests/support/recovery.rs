// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::sync::Mutex;
struct ArmedFault(Arc<Mutex<Option<Phase>>>);
impl Faults for ArmedFault {
    fn before(&self, phase: Phase) -> Result<()> {
        let mut selected = self.0.lock().unwrap();
        if *selected == Some(phase) {
            *selected = None;
            return Err(Error::invalid(
                "injected_recovery",
                "selected native uncertainty boundary",
            ));
        }
        Ok(())
    }
}
fn recovery_fault<B: Store>(store: &B, fault: &Mutex<Option<Phase>>, phase: Phase) {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(store, &auth, &clock, issuer(), Limits::default(), |host| {
        let zero = host
            .initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"selected native backend"),
                },
                &NeverCancel,
            )
            .unwrap();
        let request = support::command(
            &zero,
            &auth,
            "original-uncertain",
            SET,
            clock.wall_seconds().unwrap(),
        );
        *fault.lock().unwrap() = Some(Phase::Sync);
        assert!(matches!(
            host.mutate(&request, SET, None, &NeverCancel)
                .unwrap()
                .disposition,
            MutationDisposition::Unresolved(_)
        ));
        *fault.lock().unwrap() = Some(phase);
        let uncertainty = host
            .resolve_uninstalled(&request, &zero, true, &NeverCancel)
            .unwrap_err();
        assert_eq!(uncertainty.phase, Some(phase));
        let reconciled = host
            .reconcile(&request, &NeverCancel)
            .expect("installed recovery receipt remains queryable after a second fault");
        rejected(&reconciled, RejectionCode::ReconciliationRequired);
        let exact = regen_state::metadata_json(reconciled.receipt.as_ref().unwrap()).unwrap();
        let replay = host.mutate(&request, SET, None, &NeverCancel).unwrap();
        assert_eq!(
            regen_state::metadata_json(replay.receipt.as_ref().unwrap()).unwrap(),
            exact
        );
        let current = host.read("workspace", None, &NeverCancel).unwrap();
        assert_eq!(current.payload(&host.limits).unwrap(), initial());
        assert_eq!(
            (
                current.envelope.head.revision,
                current.envelope.head.metadata_revision
            ),
            (0, 1)
        );
        let fresh = support::command(
            &current.envelope.head,
            &auth,
            "new-after-recovery",
            SET,
            clock.wall_seconds().unwrap(),
        );
        assert_eq!(
            committed(
                &host
                    .mutate(&fresh, SET, Some(&current.envelope.head), &NeverCancel)
                    .unwrap()
            )
            .head
            .revision,
            1
        );
    })
    .unwrap();
}
#[test]
fn file_installed_recovery_remains_reconcilable_after_a_second_fault() {
    for phase in [Phase::DirectorySync, Phase::Readback, Phase::Cleanup] {
        let root = TestRoot(root("recovery-second-fault"));
        let fault = Arc::new(Mutex::new(None));
        let store = FileStore::with_faults(
            Root::authorize(&root.0).unwrap(),
            Format::Json,
            ArmedFault(fault.clone()),
        );
        recovery_fault(&store, &fault, phase);
    }
}
#[cfg(feature = "sqlite")]
#[test]
fn sqlite_installed_recovery_remains_reconcilable_after_a_second_fault() {
    for phase in [Phase::DirectorySync, Phase::Readback, Phase::Cleanup] {
        let root = TestRoot(root("sqlite-recovery-second-fault"));
        let fault = Arc::new(Mutex::new(None));
        let store = regen_host::sqlite::Sqlite::with_faults(
            Root::authorize(&root.0).unwrap(),
            ArmedFault(fault.clone()),
        );
        let clock = FakeClock::new();
        let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
        store
            .migrate_empty_v0(true, &Limits::default(), &budget)
            .unwrap();
        recovery_fault(&store, &fault, phase);
    }
}
fn recorded_during_pending<B: Store>(
    store: &B,
    root: &std::path::Path,
    fault: &Mutex<Option<Phase>>,
    phase: Phase,
) {
    let p = prepared();
    let clock = FakeClock::new();
    let auth = support::LocalAuthority::new(issuer());
    p.with_host(store, &auth, &clock, issuer(), Limits::default(), |host| {
        let zero = host
            .initialize(
                regen_host::Initialization {
                    workspace: "workspace",
                    epoch: "epoch",
                    lineage: "lineage",
                    model: p.identity.clone(),
                    media_type: "application/json",
                    state: &initial(),
                    sync_profile: support::binding("sync", b"selected native backend"),
                },
                &NeverCancel,
            )
            .unwrap();
        let first = support::command(
            &zero,
            &auth,
            "first-recorded",
            SET,
            clock.wall_seconds().unwrap(),
        );
        let response = host.mutate(&first, SET, None, &NeverCancel).unwrap();
        let exact = regen_state::metadata_json(response.receipt.as_ref().unwrap()).unwrap();
        let one = host
            .read("workspace", None, &NeverCancel)
            .unwrap()
            .envelope
            .head;
        let payload = br#"{"kind":"set","channel":0,"value":8}"#;
        let second = support::command(
            &one,
            &auth,
            "second-pending",
            payload,
            clock.wall_seconds().unwrap(),
        );
        *fault.lock().unwrap() = Some(phase);
        assert!(matches!(
            host.mutate(&second, payload, None, &NeverCancel)
                .unwrap()
                .disposition,
            MutationDisposition::Unresolved(_)
        ));
        let pending = std::fs::read(root.join(".regen-store.pending")).unwrap();
        let first = host
            .reconcile(&first, &NeverCancel)
            .expect("unrelated uncertainty cannot hide an installed exact receipt");
        assert_eq!(
            regen_state::metadata_json(first.receipt.as_ref().unwrap()).unwrap(),
            exact
        );
        let unknown = support::command(
            &one,
            &auth,
            "unknown-query",
            SET,
            clock.wall_seconds().unwrap(),
        );
        rejected(
            &host.reconcile(&unknown, &NeverCancel).unwrap(),
            RejectionCode::ReconciliationRequired,
        );
        assert_eq!(
            std::fs::read(root.join(".regen-store.pending")).unwrap(),
            pending,
            "a receipt query must not alter unrelated custody"
        );
        if phase == Phase::Sync {
            rejected(
                &host
                    .resolve_uninstalled(&second, &one, true, &NeverCancel)
                    .unwrap(),
                RejectionCode::ReconciliationRequired,
            );
        } else {
            assert_eq!(
                committed(&host.reconcile(&second, &NeverCancel).unwrap())
                    .head
                    .revision,
                2
            );
        }
        assert!(!root.join(".regen-store.pending").exists());
    })
    .unwrap();
}
#[test]
fn file_recorded_receipts_remain_queryable_during_unrelated_pending() {
    for phase in [Phase::Sync, Phase::Cleanup] {
        let root = TestRoot(root("unrelated-pending"));
        let fault = Arc::new(Mutex::new(None));
        let store = FileStore::with_faults(
            Root::authorize(&root.0).unwrap(),
            Format::Json,
            ArmedFault(fault.clone()),
        );
        recorded_during_pending(&store, &root.0, &fault, phase);
    }
}
#[cfg(feature = "sqlite")]
#[test]
fn sqlite_recorded_receipts_remain_queryable_during_unrelated_pending() {
    for phase in [Phase::Sync, Phase::Cleanup] {
        let root = TestRoot(root("sqlite-unrelated-pending"));
        let fault = Arc::new(Mutex::new(None));
        let store = regen_host::sqlite::Sqlite::with_faults(
            Root::authorize(&root.0).unwrap(),
            ArmedFault(fault.clone()),
        );
        let clock = FakeClock::new();
        let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
        store
            .migrate_empty_v0(true, &Limits::default(), &budget)
            .unwrap();
        recorded_during_pending(&store, &root.0, &fault, phase);
    }
}
