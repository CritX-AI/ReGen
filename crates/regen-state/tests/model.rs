// SPDX-License-Identifier: Apache-2.0
#[path = "../examples/support/mod.rs"]
mod support;
use regen_core::{BindingStorage, sha256};
use regen_state::{bundle, contracts::ModelCallOperation as Op, example, wire};
fn identity() -> wire::Identity {
    let binding = |id, bytes: &[u8]| BindingStorage::new(id, "1.0.0", sha256(bytes)).unwrap();
    // These are real test-host byte observations, not native/WASM release qualification.
    let executable = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    wire::Identity {
        model: binding("regen.example.two-channel", example::MODEL),
        state_schema: binding("urn:regen:example:state:1", example::STATE_SCHEMA),
        command_schema: binding("urn:regen:example:command:1", example::COMMAND_SCHEMA),
        projection_schema: binding("urn:regen:example:projection:1", example::PROJECTION_SCHEMA),
        snapshot_schema: binding("urn:regen:example:snapshots:1", example::SNAPSHOT_SCHEMA),
        source: Some(wire::BytesIdentity::capture(include_bytes!(
            "../src/example.rs"
        ))),
        toolchain: Some(binding(
            "regen.example.test-toolchain-config",
            include_bytes!("../../../rust-toolchain.toml"),
        )),
        native_provider: Some(binding("regen.example.test-provider", &executable)),
        wasm_module: None,
        abi: "regen.model.linear-memory/1".into(),
        numeric_policy: binding("regen.example.integer-policy", example::NUMERIC),
        dependency_inventory: Some(wire::BytesIdentity::capture(include_bytes!(
            "../../../Cargo.lock"
        ))),
    }
}
fn run(
    id: &wire::Identity,
    op: Op,
    state: &[u8],
    cmd: Option<&[u8]>,
    prior: Option<&[u8]>,
) -> Vec<u8> {
    bundle::evaluate(&support::input(id, op, state, cmd, prior).unwrap(), id).unwrap()
}
#[test]
fn projection_uses_exact_integer_arithmetic_and_read_is_pure() {
    let id = identity();
    let state = r#"{"revision":9007199254740991,"model_revision":2,"channel_revisions":[1,1],"channels":[1000000000,-1000000000],"title":"Δ"}"#.as_bytes();
    let output = run(&id, Op::Project, state, None, None);
    let projection: example::Projection =
        wire::decode(support::emitted(&output, "projection").unwrap().unwrap()).unwrap();
    assert_eq!(
        (
            projection.sum,
            projection.difference,
            projection.authored_revision
        ),
        (0, 2_000_000_000, example::MAX_REVISION)
    );
    assert_eq!(
        support::result(&output)
            .unwrap()
            .state
            .unwrap()
            .artifact
            .digest(),
        sha256(state)
    );
    assert!(!support::result(&output).unwrap().semantic_changed);
}
#[test]
fn invalid_commands_leave_exact_state_and_revision_unchanged() {
    let id = identity();
    let state = br#"{ "revision":0,"model_revision":0,"channel_revisions":[0,0],"channels":[0,0],"title":"" }"#;
    for command in [
        br#"{"kind":"set","channel":2,"value":1}"#.as_slice(),
        br#"{"kind":"set","channel":0,"value":1000000001}"#,
        br#"{"kind":"set","channel":0,"value":1,"value":2}"#,
        br#"{"kind":"rename","title":"\u0000"}"#,
        br#"{"kind":"rename","title":"x","extra":null}"#,
        br#"{"kind":"unknown"}"#,
    ] {
        let output = run(&id, Op::Reduce, state, Some(command), None);
        let result = support::result(&output).unwrap();
        assert_eq!(result.disposition, "invalid_input");
        assert!(!result.semantic_changed);
        assert_eq!(result.state.unwrap().artifact.digest(), sha256(state));
        assert!(result.invalidated_snapshots.is_empty());
        assert!(bundle::decode(&output).unwrap().artifacts.is_empty());
    }
}
#[test]
fn selection_survives_noop_and_only_dependent_snapshots_invalidate() {
    let id = identity();
    let state = serde_json::to_vec(&example::State::default()).unwrap();
    let capture = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"capture","id":"left","channel":0}"#),
        None,
    );
    let left = support::emitted(&capture, "snapshot").unwrap().unwrap();
    let selected = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"select","id":"left"}"#),
        Some(left),
    );
    let left = support::emitted(&selected, "snapshot").unwrap().unwrap();
    let capture = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"capture","id":"right","channel":1}"#),
        Some(left),
    );
    let both = support::emitted(&capture, "snapshot").unwrap().unwrap();
    let noop = run(
        &id,
        Op::Reduce,
        &state,
        Some(br#"{"kind":"set","channel":0,"value":0}"#),
        Some(both),
    );
    let result = support::result(&noop).unwrap();
    assert!(!result.semantic_changed);
    assert_eq!(result.snapshot.unwrap().artifact.digest(), sha256(both));
    assert!(result.invalidated_snapshots.is_empty());
    let change = run(
        &id,
        Op::Reduce,
        &state,
        Some(br#"{"kind":"set","channel":0,"value":8}"#),
        Some(both),
    );
    let result = support::result(&change).unwrap();
    assert!(result.semantic_changed);
    assert_eq!(result.invalidated_snapshots, ["left"]);
    let remaining: example::Snapshots =
        wire::decode(support::emitted(&change, "snapshot").unwrap().unwrap()).unwrap();
    assert_eq!(remaining.snapshots.len(), 1);
    assert_eq!(remaining.snapshots[0].id, "right");
    let next: example::State =
        wire::decode(support::emitted(&change, "state").unwrap().unwrap()).unwrap();
    assert_eq!(
        (next.revision, next.model_revision, next.channel_revisions),
        (1, 1, [1, 0])
    );
    let rename = run(
        &id,
        Op::Reduce,
        &state,
        Some(br#"{"kind":"rename","title":"independent"}"#),
        Some(both),
    );
    assert!(
        support::result(&rename)
            .unwrap()
            .invalidated_snapshots
            .is_empty()
    );
    assert_eq!(
        support::result(&rename)
            .unwrap()
            .snapshot
            .unwrap()
            .artifact
            .digest(),
        sha256(both)
    );
}
#[test]
fn identity_and_stale_snapshot_mismatches_reject_before_result() {
    let id = identity();
    let state = serde_json::to_vec(&example::State::default()).unwrap();
    let input = support::input(&id, Op::Validate, &state, None, None).unwrap();
    let mut other = id.clone();
    other.source = Some(wire::BytesIdentity::capture(
        b"different actual source bytes",
    ));
    assert_eq!(
        bundle::status(&bundle::evaluate(&input, &other).unwrap_err()),
        bundle::Status::ModelMismatch
    );
    let stale = example::Snapshots {
        model: id.clone(),
        revision: 0,
        snapshots: vec![example::Snapshot {
            id: "stale".into(),
            authored_revision: 0,
            channel: 0,
            channel_revision: 0,
            value: 99,
            selection: example::Selection::Selected,
        }],
    };
    let input = support::input(
        &id,
        Op::Validate,
        &state,
        None,
        Some(&serde_json::to_vec(&stale).unwrap()),
    )
    .unwrap();
    assert_eq!(
        bundle::status(&bundle::evaluate(&input, &id).unwrap_err()),
        bundle::Status::InvalidInput
    );
}
#[test]
fn integer_lexemes_are_exact_and_source_identity_is_not_canonical_state() {
    let id = identity();
    let state = br#"{"revision":0e0,"model_revision":0.0,"channel_revisions":[0,0],"channels":[-0,0],"title":""}"#;
    let out = run(
        &id,
        Op::Reduce,
        state,
        Some(br#"{"kind":"set","channel":0.0,"value":10e-1}"#),
        None,
    );
    let next: example::State =
        wire::decode(support::emitted(&out, "state").unwrap().unwrap()).unwrap();
    assert_eq!(next.channels, [1, 0]);
    assert_eq!(next.revision, 1);
    let noop = run(
        &id,
        Op::Reduce,
        state,
        Some(br#"{"kind":"set","channel":0,"value":-0.0}"#),
        None,
    );
    assert_eq!(
        support::result(&noop)
            .unwrap()
            .state
            .unwrap()
            .artifact
            .digest(),
        sha256(state)
    );
    assert!(bundle::decode(&noop).unwrap().artifacts.is_empty());
}
#[test]
fn framing_fails_closed_for_overflow_duplicates_and_unreferenced_bytes() {
    assert_eq!(
        bundle::status(&bundle::decode(&u32::MAX.to_le_bytes()).unwrap_err()),
        bundle::Status::LimitExceeded
    );
    assert!(bundle::encode(b"{}", &[("same", b"a"), ("same", b"b")]).is_err());
    let id = identity();
    let state = serde_json::to_vec(&example::State::default()).unwrap();
    let input = support::input(&id, Op::Validate, &state, None, None).unwrap();
    let frame = bundle::decode(&input).unwrap();
    let mut artifacts = frame.artifacts.clone();
    artifacts.push(("extra", b"undeclared"));
    let input = bundle::encode(frame.metadata, &artifacts).unwrap();
    assert_eq!(
        bundle::status(&bundle::evaluate(&input, &id).unwrap_err()),
        bundle::Status::InvalidInput
    );
}
#[test]
fn revision_lanes_never_alias_store_render_or_engine_history() {
    use regen_state::revisions::*;
    let tracks = RevisionTracks {
        authored: AuthoredRevision(8),
        metadata: MetadataRevision(22),
        installed: InstalledGeneration(3),
        engine: EngineRevision(41),
        ..RevisionTracks::default()
    };
    let next = RevisionTracks {
        authored: tracks.authored.next().unwrap(),
        snapshot: tracks.snapshot.next().unwrap(),
        ..tracks.clone()
    };
    assert_eq!(next.metadata, MetadataRevision(22));
    assert_eq!(next.installed, InstalledGeneration(3));
    assert_eq!(next.engine, EngineRevision(41));
    assert_eq!(next.authored, AuthoredRevision(9));
    assert_eq!(next.snapshot, SnapshotRevision(1));
    assert!(AuthoredRevision(u64::MAX).next().is_err());
    let model = identity();
    let first =
        ProjectionBinding::observe(None, AuthoredRevision(800), &model, b"projection-a").unwrap();
    let unchanged =
        ProjectionBinding::observe(Some(&first), AuthoredRevision(801), &model, b"projection-a")
            .unwrap();
    let changed = ProjectionBinding::observe(
        Some(&unchanged),
        AuthoredRevision(900),
        &model,
        b"projection-b",
    )
    .unwrap();
    assert_eq!(first.revision, ProjectionRevision(1));
    assert_eq!(unchanged.revision, ProjectionRevision(1));
    assert_eq!(changed.revision, ProjectionRevision(2));
    assert_eq!(changed.authored, AuthoredRevision(900));
}
#[test]
fn registered_native_facade_rejects_unobserved_identity_and_returns_real_reduction() {
    let id = identity();
    let native = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let observed = regen_state::Observations {
        model: example::MODEL,
        state_schema: example::STATE_SCHEMA,
        command_schema: example::COMMAND_SCHEMA,
        projection_schema: example::PROJECTION_SCHEMA,
        snapshot_schema: example::SNAPSHOT_SCHEMA,
        source: include_bytes!("../src/example.rs"),
        toolchain: include_bytes!("../../../rust-toolchain.toml"),
        native_provider: &native,
        wasm_module: None,
        numeric_policy: example::NUMERIC,
        dependency_inventory: include_bytes!("../../../Cargo.lock"),
    };
    let state = serde_json::to_vec(&example::State::default()).unwrap();
    let input = support::input(
        &id,
        Op::Reduce,
        &state,
        Some(br#"{"kind":"set","channel":1,"value":9}"#),
        None,
    )
    .unwrap();
    let frame = bundle::decode(&input).unwrap();
    let call: wire::Call = wire::decode(frame.metadata).unwrap();
    let mut reader = regen_core::BorrowedReader::default();
    for artifact in std::iter::once(&call.state.artifact)
        .chain(call.command.iter().map(|d| &d.artifact))
        .chain(call.resources.resources.iter().map(|r| &r.artifact))
    {
        let bytes = frame
            .artifacts
            .iter()
            .find(|(name, _)| *name == artifact.id())
            .unwrap()
            .1;
        reader.insert(artifact, bytes).unwrap();
    }
    id.with_view(|identity| {
        let provider = example::TwoChannel::new(identity).unwrap();
        let mut registry = regen_state::Registry::default();
        registry.register(&provider, &observed).unwrap();
        assert!(registry.register(&provider, &observed).is_err());
        let output = call
            .with_view(|call| registry.evaluate(call, &reader, &regen_core::NeverCancel))
            .unwrap()
            .unwrap();
        assert_eq!(
            output.disposition,
            regen_state::contracts::Disposition::Completed
        );
        let state = output
            .outputs
            .iter()
            .find(|o| o.artifact.role() == "model-state")
            .unwrap();
        let state: example::State = wire::decode(&state.bytes).unwrap();
        assert_eq!(state.channels, [0, 9]);
        assert_eq!(state.revision, 1);
        let wrong = regen_state::Observations {
            native_provider: b"not the registered executable",
            ..observed
        };
        let mut rejected = regen_state::Registry::default();
        assert!(rejected.register(&provider, &wrong).is_err());
    })
    .unwrap();
}
fn with_head<T>(
    model: &regen_state::contracts::ModelIdentity<'_>,
    revision: u64,
    bytes: &[u8],
    f: impl FnOnce(&regen_state::contracts::Head<'_>) -> T,
) -> T {
    use regen_state::contracts::*;
    let workspace = Id("workspace");
    let epoch = Id("epoch");
    let lineage = Id("lineage");
    let revision = Count(revision);
    let metadata = Count(0);
    let state_digest = sha256(bytes);
    let state = Digest(&state_digest);
    let receipts_digest = sha256(b"[]\n");
    let receipts = Digest(&receipts_digest);
    let excluded = Digest("");
    let body = Head {
        workspace: &workspace,
        epoch: &epoch,
        lineage: &lineage,
        revision: &revision,
        state_sha256: &state,
        metadata_revision: &metadata,
        head_sha256: &excluded,
        predecessor: None,
        checkpoint: None,
        model,
        receipt_inventory_sha256: &receipts,
    };
    let hash = regen_state::revisions::head_sha256(&body).unwrap();
    let digest = Digest(&hash);
    f(&Head {
        head_sha256: &digest,
        ..body
    })
}
#[test]
fn frozen_snapshot_head_identity_and_exact_semantic_dependencies_are_enforced() {
    use regen_state::contracts::*;
    let id = identity();
    let state = serde_json::to_vec(&example::State::default()).unwrap();
    let result = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"capture","id":"left","channel":0}"#),
        None,
    );
    let payload_bytes = support::emitted(&result, "snapshot").unwrap().unwrap();
    let payload = regen_core::ArtifactStorage::capture(
        "payload",
        "snapshot",
        "application/json",
        id.snapshot_schema.clone(),
        payload_bytes,
    )
    .unwrap();
    let dependency = regen_core::ArtifactStorage::capture(
        "left",
        "channel",
        "application/json",
        id.numeric_policy.clone(),
        b"0",
    )
    .unwrap();
    let changed = regen_core::ArtifactStorage::capture(
        "left",
        "channel",
        "application/json",
        id.numeric_policy.clone(),
        b"1",
    )
    .unwrap();
    let mut reader = regen_core::BorrowedReader::default();
    reader.insert(&payload, payload_bytes).unwrap();
    reader.insert(&dependency, b"0").unwrap();
    id.with_view(|model| {
        with_head(model, 0, &state, |captured| {
            with_head(model, 1, b"unrelated later authored state", |current| {
                payload.with_view(|payload| {
                    dependency.with_view(|dependency| {
                        changed.with_view(|changed| {
                            let document = BoundDocument {
                                artifact: payload,
                                schema: model.snapshot_schema,
                            };
                            let name = Id("left");
                            let status = Id("preview");
                            let snapshot = Snapshot {
                                format: SnapshotFormat,
                                id: &name,
                                head: captured,
                                model,
                                semantic_dependencies: &[dependency],
                                recipe: model.model,
                                payload: &document,
                                selection: SnapshotSelection::Preview,
                                domain_status: &status,
                            };
                            regen_state::revisions::validate_snapshot_binding(
                                &snapshot,
                                current,
                                model,
                                model.model,
                                example::MODEL,
                                &[dependency],
                                &reader,
                            )
                            .unwrap();
                            assert!(
                                regen_state::revisions::validate_snapshot_binding(
                                    &snapshot,
                                    current,
                                    model,
                                    model.model,
                                    example::MODEL,
                                    &[changed],
                                    &reader
                                )
                                .is_err()
                            );
                            let forged = Head {
                                revision: &Count(9),
                                workspace: current.workspace,
                                epoch: current.epoch,
                                lineage: current.lineage,
                                state_sha256: current.state_sha256,
                                metadata_revision: current.metadata_revision,
                                head_sha256: current.head_sha256,
                                predecessor: current.predecessor,
                                checkpoint: current.checkpoint,
                                model: current.model,
                                receipt_inventory_sha256: current.receipt_inventory_sha256,
                            };
                            assert!(
                                regen_state::revisions::validate_snapshot_binding(
                                    &snapshot,
                                    &forged,
                                    model,
                                    model.model,
                                    example::MODEL,
                                    &[dependency],
                                    &reader
                                )
                                .is_err()
                            );
                        })
                    })
                });
            })
        })
    })
    .unwrap();
}

#[test]
fn snapshot_rejects_divergent_state_at_the_same_authored_revision() {
    use regen_state::contracts::*;
    let id = identity();
    let state = serde_json::to_vec(&example::State::default()).unwrap();
    let result = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"capture","id":"left","channel":0}"#),
        None,
    );
    let payload_bytes = support::emitted(&result, "snapshot").unwrap().unwrap();
    let payload = regen_core::ArtifactStorage::capture(
        "payload",
        "snapshot",
        "application/json",
        id.snapshot_schema.clone(),
        payload_bytes,
    )
    .unwrap();
    let dependency = regen_core::ArtifactStorage::capture(
        "left",
        "channel",
        "application/json",
        id.numeric_policy.clone(),
        b"0",
    )
    .unwrap();
    let mut reader = regen_core::BorrowedReader::default();
    reader.insert(&payload, payload_bytes).unwrap();
    reader.insert(&dependency, b"0").unwrap();
    let divergent = br#"{"revision":0,"model_revision":0,"channel_revisions":[0,0],"channels":[0,1],"title":""}"#;
    id.with_view(|model| {
        with_head(model, 0, &state, |captured| {
            with_head(model, 0, divergent, |current| {
                payload.with_view(|payload| {
                    dependency.with_view(|dependency| {
                        let document = BoundDocument {
                            artifact: payload,
                            schema: model.snapshot_schema,
                        };
                        let name = Id("left");
                        let status = Id("preview");
                        let snapshot = Snapshot {
                            format: SnapshotFormat,
                            id: &name,
                            head: captured,
                            model,
                            semantic_dependencies: &[dependency],
                            recipe: model.model,
                            payload: &document,
                            selection: SnapshotSelection::Preview,
                            domain_status: &status,
                        };
                        let result = regen_state::revisions::validate_snapshot_binding(
                            &snapshot,
                            current,
                            model,
                            model.model,
                            example::MODEL,
                            &[dependency],
                            &reader,
                        );
                        assert!(
                            result.is_err(),
                            "a matching dependency cannot legitimize a same-revision state fork"
                        );
                    })
                });
            })
        })
    })
    .unwrap();
}
