// SPDX-License-Identifier: Apache-2.0
use super::support;
use regen_core::{ArtifactReader, Cancellation, Error, NeverCancel, OutputSink, Result};
#[cfg(feature = "sqlite")]
use regen_host::time::Budget;
use regen_host::{
    Authentication, Host, Issuer, Limits,
    backend::Store,
    file::{Faults, FileStore, Format, Root},
    model::Models,
    time::{Clock, SystemClock},
};
use regen_state::{Observations, Registry, contracts::*, example, store, wire};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

const INVALID: &[u8] = br#"{"kind":"set","channel":2,"value":7}"#;
struct VerboseTwoChannel<'a> {
    inner: example::TwoChannel<'a>,
    reductions: &'a AtomicU64,
}
impl PureModel for VerboseTwoChannel<'_> {
    fn identity(&self) -> &ModelIdentity<'_> {
        self.inner.identity()
    }
    fn evaluate(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        cancel: &dyn Cancellation,
        sink: &mut dyn OutputSink,
    ) -> Disposition {
        if call.operation != ModelCallOperation::Reduce {
            return self.inner.evaluate(call, reader, cancel, sink);
        }
        self.reductions.fetch_add(1, Ordering::SeqCst);
        let command = call.command.expect("reduce command");
        let payload = regen_state::read_exact(command.artifact, reader, 1_048_576, cancel).unwrap();
        if payload != INVALID {
            return self.inner.evaluate(call, reader, cancel, sink);
        }
        let result = example::ResultRecord {
            format: "regen.model-result/1".into(),
            disposition: "invalid_input".into(),
            state: Some(wire::Document::from_view(call.state).unwrap()),
            projection: None,
            snapshot: None,
            semantic_changed: false,
            invalidated_snapshots: Vec::new(),
            diagnostics: (0..5)
                .map(|index| example::DiagnosticRecord {
                    code: format!("invalid_channel_{index}"),
                    severity: "error".into(),
                    message: format!(
                        "channel 2 violates domain constraint {index}: {}",
                        "bounded domain explanation; ".repeat(550)
                    ),
                    phase: "operation".into(),
                    related_ids: Vec::new(),
                    spans: Vec::new(),
                    units: Vec::new(),
                })
                .collect(),
        };
        let bytes = regen_state::metadata_json(&result).unwrap();
        let declarations = regen_state::declarations(call, reader).unwrap();
        let declaration = declarations
            .iter()
            .find(|d| d.role == "model-result")
            .unwrap();
        declaration
            .with_view(|d| {
                let stream = sink.begin(d)?;
                sink.write(stream, &bytes)?;
                sink.end(stream)
            })
            .unwrap();
        Disposition::InvalidInput
    }
}
struct CleanupFault(Arc<AtomicBool>);
impl Faults for CleanupFault {
    fn before(&self, phase: store::Phase) -> Result<()> {
        if phase == store::Phase::Cleanup && self.0.swap(false, Ordering::SeqCst) {
            return Err(Error::invalid(
                "injected_cleanup",
                "retain exact pending receipt",
            ));
        }
        Ok(())
    }
}
struct TestRoot(PathBuf);
impl TestRoot {
    fn new(name: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/regen-host-tests");
        std::fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!(
            "diagnostics-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn exercise<B: Store>(store: &B, root: &TestRoot, armed: &AtomicBool) {
    let mut prepared =
        support::Prepared::new(include_bytes!("../../../../rust-toolchain.toml")).unwrap();
    // Exact source closure for the alternate diagnostic producer, not the example's identity.
    let mut source = Vec::new();
    for bytes in [
        include_bytes!("diagnostic_persistence.rs").as_slice(),
        include_bytes!("../../../regen-state/src/example.rs").as_slice(),
    ] {
        source.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        source.extend_from_slice(bytes);
    }
    prepared.identity.source = Some(wire::BytesIdentity::capture(&source));
    let native = support::read_observation(&std::env::current_exe().unwrap(), 268_435_456).unwrap();
    let observations = Observations {
        model: example::MODEL,
        state_schema: example::STATE_SCHEMA,
        command_schema: example::COMMAND_SCHEMA,
        projection_schema: example::PROJECTION_SCHEMA,
        snapshot_schema: example::SNAPSHOT_SCHEMA,
        source: &source,
        toolchain: include_bytes!("../../../../rust-toolchain.toml"),
        native_provider: &native,
        wasm_module: None,
        numeric_policy: example::NUMERIC,
        dependency_inventory: include_bytes!("../../../../Cargo.lock"),
    };
    let clock = SystemClock::default();
    let issuer = Issuer {
        boot: "diagnostic-native-boot".into(),
        generation: "diagnostic-native-generation".into(),
    };
    let auth = support::LocalAuthority::new(issuer.clone());
    let reductions = AtomicU64::new(0);
    prepared.identity.with_view(|identity| {
        let provider = VerboseTwoChannel { inner: example::TwoChannel::new(identity).unwrap(), reductions: &reductions };
        let mut registry = Registry::default();
        registry.register(&provider, &observations).unwrap();
        let host = Host {
            store, models: Models { registry: &registry, resources: &prepared.resources, reader: &prepared.reader },
            auth: &auth as &dyn Authentication, clock: &clock, issuer, limits: Limits::default(),
        };
        let state = regen_state::metadata_json(&example::State::default()).unwrap();
        let zero = host.initialize(regen_host::Initialization { workspace: "workspace", epoch: "epoch", lineage: "lineage", model: prepared.identity.clone(), media_type: "application/json", state: &state, sync_profile: support::binding("sync", b"actual selected backend") }, &NeverCancel).unwrap();
        let request = support::command(&zero, &auth, "verbose-rejection", INVALID, clock.wall_seconds().unwrap());
        armed.store(true, Ordering::SeqCst);
        let response = host.mutate(&request, INVALID, None, &NeverCancel).unwrap();
        assert!(matches!(&response.disposition, store::MutationDisposition::Unresolved(u) if u.phase == store::Phase::Cleanup), "complete diagnostic receipt must reach native staging: {:?}", response.disposition);
        let pending: regen_host::file::Pending = serde_json::from_slice(&std::fs::read(root.0.join(".regen-store.pending")).unwrap()).unwrap();
        let pending_receipt = regen_state::metadata_json(pending.receipt.as_ref().unwrap()).unwrap();
        let response = host.reconcile(&request, &NeverCancel).unwrap();
        let store::MutationDisposition::Rejected(rejection) = &response.disposition else { panic!("invalid channel was not rejected") };
        assert_eq!(rejection.code, store::RejectionCode::InvalidCommand);
        assert_eq!(rejection.diagnostics.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(), ["invalid_channel_0", "invalid_channel_1", "invalid_channel_2", "invalid_channel_3", "invalid_channel_4"]);
        for (index, diagnostic) in rejection.diagnostics.iter().enumerate() {
            assert_eq!(diagnostic.message, format!("channel 2 violates domain constraint {index}: {}", "bounded domain explanation; ".repeat(550)));
        }
        assert_eq!(regen_state::metadata_json(response.receipt.as_ref().unwrap()).unwrap(), pending_receipt);
        let replay = host.mutate(&request, INVALID, None, &NeverCancel).unwrap();
        assert_eq!(regen_state::metadata_json(replay.receipt.as_ref().unwrap()).unwrap(), pending_receipt);
        assert_eq!(reductions.load(Ordering::SeqCst), 1, "recorded rejection must fence reduction");
        assert!(!root.0.join(".regen-store.pending").exists());
        let current = host.read("workspace", None, &NeverCancel).unwrap();
        assert_eq!(current.payload(&host.limits).unwrap(), state);
        assert_eq!(current.envelope.head.revision, 0);
        assert_eq!(current.envelope.head.metadata_revision, 1);
    }).unwrap();
}
#[test]
fn json_preserves_complete_large_diagnostic_receipt_through_cleanup() {
    let root = TestRoot::new("json");
    let armed = Arc::new(AtomicBool::new(false));
    let store = FileStore::with_faults(
        Root::authorize(&root.0).unwrap(),
        Format::Json,
        CleanupFault(armed.clone()),
    );
    exercise(&store, &root, &armed);
}
#[cfg(feature = "yaml")]
#[test]
fn yaml_preserves_complete_large_diagnostic_receipt_through_cleanup() {
    let root = TestRoot::new("yaml");
    let armed = Arc::new(AtomicBool::new(false));
    let store = FileStore::with_faults(
        Root::authorize(&root.0).unwrap(),
        Format::Yaml,
        CleanupFault(armed.clone()),
    );
    exercise(&store, &root, &armed);
}
#[cfg(feature = "sqlite")]
#[test]
fn sqlite_preserves_complete_large_diagnostic_receipt_through_cleanup() {
    let root = TestRoot::new("sqlite");
    let armed = Arc::new(AtomicBool::new(false));
    let store = regen_host::sqlite::Sqlite::with_faults(
        Root::authorize(&root.0).unwrap(),
        CleanupFault(armed.clone()),
    );
    let clock = SystemClock::default();
    let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
    store
        .migrate_empty_v0(true, &Limits::default(), &budget)
        .unwrap();
    exercise(&store, &root, &armed);
}
