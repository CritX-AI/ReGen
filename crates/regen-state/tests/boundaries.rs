// SPDX-License-Identifier: Apache-2.0
//! Public-API regressions: this file also compiles against the retained pre-repair source.
#[path = "../examples/support/mod.rs"]
mod support;
use regen_core::{
    ArtifactReader, BindingStorage, BorrowedReader, Cancellation, NeverCancel, OutputSink, sha256,
};
use regen_state::{
    DeclarationKind, Evaluation, Observations, Registry, bundle, contracts::*, example, wire,
};
use std::cell::Cell;

struct Host {
    identity: wire::Identity,
    native: Vec<u8>,
}
impl Host {
    fn new() -> Self {
        let native = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let binding = |id, bytes: &[u8]| BindingStorage::new(id, "1.0.0", sha256(bytes)).unwrap();
        let identity = wire::Identity {
            model: binding("regen.example.two-channel", example::MODEL),
            state_schema: binding("urn:regen:example:state:1", example::STATE_SCHEMA),
            command_schema: binding("urn:regen:example:command:1", example::COMMAND_SCHEMA),
            projection_schema: binding(
                "urn:regen:example:projection:1",
                example::PROJECTION_SCHEMA,
            ),
            snapshot_schema: binding("urn:regen:example:snapshots:1", example::SNAPSHOT_SCHEMA),
            source: Some(wire::BytesIdentity::capture(include_bytes!(
                "boundaries.rs"
            ))),
            toolchain: Some(binding(
                "regen.boundary.toolchain-config",
                include_bytes!("../../../rust-toolchain.toml"),
            )),
            native_provider: Some(binding("regen.boundary.test-provider", &native)),
            wasm_module: None,
            abi: "regen.model.linear-memory/1".into(),
            numeric_policy: binding("regen.example.integer-policy", example::NUMERIC),
            dependency_inventory: Some(wire::BytesIdentity::capture(include_bytes!(
                "../../../Cargo.lock"
            ))),
        };
        Self { identity, native }
    }
    fn observed(&self) -> Observations<'_> {
        Observations {
            model: example::MODEL,
            state_schema: example::STATE_SCHEMA,
            command_schema: example::COMMAND_SCHEMA,
            projection_schema: example::PROJECTION_SCHEMA,
            snapshot_schema: example::SNAPSHOT_SCHEMA,
            source: include_bytes!("boundaries.rs"),
            toolchain: include_bytes!("../../../rust-toolchain.toml"),
            native_provider: &self.native,
            wasm_module: None,
            numeric_policy: example::NUMERIC,
            dependency_inventory: include_bytes!("../../../Cargo.lock"),
        }
    }
    fn fixture(&self) -> Fixture {
        // Noncanonical bytes make unchanged-state identity independently observable.
        let state = br#"{ "revision":0,"model_revision":0,"channel_revisions":[0,0],"channels":[0,0],"title":"" }"#;
        let snapshots = serde_json::to_vec(&example::Snapshots {
            model: self.identity.clone(),
            revision: 0,
            snapshots: Vec::new(),
        })
        .unwrap();
        let input = support::input(
            &self.identity,
            ModelCallOperation::Reduce,
            state,
            Some(br#"{"kind":"set","channel":0,"value":1}"#),
            Some(&snapshots),
        )
        .unwrap();
        let frame = bundle::decode(&input).unwrap();
        Fixture {
            call: wire::decode(frame.metadata).unwrap(),
            bytes: frame
                .artifacts
                .iter()
                .map(|(id, bytes)| ((*id).into(), bytes.to_vec()))
                .collect(),
        }
    }
}
struct Fixture {
    call: wire::Call,
    bytes: Vec<(String, Vec<u8>)>,
}
impl Fixture {
    fn reader(&self) -> BorrowedReader<'_> {
        let mut reader = BorrowedReader::default();
        for artifact in std::iter::once(&self.call.state.artifact)
            .chain(self.call.command.iter().map(|d| &d.artifact))
            .chain(self.call.prior_snapshot.iter().map(|d| &d.artifact))
            .chain(self.call.resources.resources.iter().map(|r| &r.artifact))
        {
            let bytes = &self
                .bytes
                .iter()
                .find(|(id, _)| id == artifact.id())
                .unwrap()
                .1;
            reader.insert(artifact, bytes).unwrap();
        }
        reader
    }
    fn input(&self) -> Vec<u8> {
        let metadata = serde_json::to_vec(&self.call).unwrap();
        let bytes: Vec<_> = self
            .bytes
            .iter()
            .map(|(id, bytes)| (id.as_str(), bytes.as_slice()))
            .collect();
        bundle::encode(&metadata, &bytes).unwrap()
    }
    fn generic(
        &self,
        host: &Host,
        behavior: Behavior,
        calls: &Cell<usize>,
    ) -> regen_core::Result<Evaluation> {
        host.identity
            .with_view(|identity| {
                let model = Generic {
                    identity,
                    behavior,
                    calls,
                };
                let mut registry = Registry::default();
                registry.register(&model, &host.observed()).unwrap();
                self.call
                    .with_view(|call| registry.evaluate(call, &self.reader(), &NeverCancel))
                    .unwrap()
            })
            .unwrap()
    }
    fn example(&self, host: &Host) -> regen_core::Result<Evaluation> {
        host.identity
            .with_view(|identity| {
                let model = example::TwoChannel::new(identity).unwrap();
                let mut registry = Registry::default();
                registry.register(&model, &host.observed()).unwrap();
                self.call
                    .with_view(|call| registry.evaluate(call, &self.reader(), &NeverCancel))
                    .unwrap()
            })
            .unwrap()
    }
    fn change_declaration(&mut self, id: &str, change: impl FnOnce(&mut regen_state::Declaration)) {
        let resource = self
            .call
            .resources
            .resources
            .iter_mut()
            .find(|r| r.artifact.id() == id)
            .unwrap();
        let (_, bytes) = self.bytes.iter_mut().find(|(name, _)| name == id).unwrap();
        let mut declaration: regen_state::Declaration = wire::decode(bytes).unwrap();
        change(&mut declaration);
        *bytes = serde_json::to_vec(&declaration).unwrap();
        resource.artifact = regen_core::ArtifactStorage::capture(
            id,
            "output-declaration",
            "application/json",
            resource.artifact.profile().clone(),
            bytes,
        )
        .unwrap();
        self.call.resources.closure_sha256 = self
            .call
            .resources
            .with_view(regen_state::resource_closure)
            .unwrap()
            .unwrap();
    }
}
#[derive(Clone, Copy)]
enum Behavior {
    Complete,
    Domain(DeclarationKind),
    Rejection,
    ForgedState,
    ForgedSnapshot,
    ChangedFlag,
    Invalidation,
    Projection,
    Report,
    TwoReports,
}
struct Generic<'a> {
    identity: &'a ModelIdentity<'a>,
    behavior: Behavior,
    calls: &'a Cell<usize>,
}
fn send(sink: &mut dyn OutputSink, declaration: &regen_state::Declaration, bytes: &[u8]) -> bool {
    declaration
        .with_view(|d| {
            let stream = sink.begin(d)?;
            sink.write(stream, bytes)?;
            sink.end(stream)
        })
        .is_ok()
}
impl PureModel for Generic<'_> {
    fn identity(&self) -> &ModelIdentity<'_> {
        self.identity
    }
    fn evaluate(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        _: &dyn Cancellation,
        sink: &mut dyn OutputSink,
    ) -> Disposition {
        self.calls.set(self.calls.get() + 1);
        let bytes = regen_state::read_exact(
            call.state.artifact,
            reader,
            regen_state::MAX_BUNDLE as u64,
            &NeverCancel,
        )
        .unwrap();
        let _: example::State = wire::decode(&bytes).unwrap();
        let declarations = regen_state::declarations(call, reader).unwrap();
        let state = declarations
            .iter()
            .find(|d| d.role == "model-state")
            .unwrap();
        let report = declarations
            .iter()
            .find(|d| d.role == "model-result")
            .unwrap();
        match self.behavior {
            Behavior::Complete => Disposition::Completed,
            Behavior::Domain(kind) => {
                assert!(state.kind == kind);
                assert!(send(sink, state, b"proposed domain generation"));
                Disposition::InvalidInput
            }
            Behavior::Report | Behavior::TwoReports => {
                if !send(sink, report, b"1234") {
                    return Disposition::LimitExceeded;
                }
                if matches!(self.behavior, Behavior::TwoReports) && !send(sink, state, b"5678") {
                    return Disposition::LimitExceeded;
                }
                Disposition::Completed
            }
            behavior => {
                let mut result = example::ResultRecord {
                    format: "regen.model-result/1".into(),
                    disposition: "invalid_input".into(),
                    state: Some(wire::Document::from_view(call.state).unwrap()),
                    projection: None,
                    snapshot: call
                        .prior_snapshot
                        .map(wire::Document::from_view)
                        .transpose()
                        .unwrap(),
                    semantic_changed: false,
                    invalidated_snapshots: Vec::new(),
                    diagnostics: Vec::new(),
                };
                match behavior {
                    Behavior::ForgedState => {
                        let state = result.state.as_mut().unwrap();
                        state.artifact = regen_core::ArtifactStorage::capture(
                            "forged-state",
                            "model-input",
                            "application/json",
                            state.schema.clone(),
                            b"changed state",
                        )
                        .unwrap();
                    }
                    Behavior::ForgedSnapshot => {
                        let schema = self.identity.state_schema;
                        result.snapshot.as_mut().unwrap().schema =
                            BindingStorage::new(schema.id.0, schema.version.0, schema.sha256.0)
                                .unwrap();
                    }
                    Behavior::ChangedFlag => result.semantic_changed = true,
                    Behavior::Invalidation => {
                        result.invalidated_snapshots.push("not-invalidated".into())
                    }
                    Behavior::Projection => result.projection = result.state.clone(),
                    Behavior::Rejection => (),
                    _ => unreachable!(),
                }
                assert!(send(sink, report, &serde_json::to_vec(&result).unwrap()));
                Disposition::InvalidInput
            }
        }
    }
}

fn assert_limit(result: regen_core::Result<Evaluation>) {
    match result {
        Err(error) => assert_eq!(error.disposition, Disposition::LimitExceeded),
        Ok(evaluation) => {
            assert_eq!(evaluation.disposition, Disposition::LimitExceeded);
            assert!(
                evaluation.outputs.is_empty(),
                "exhaustion must expose no partial generation"
            );
        }
    }
}
#[test]
fn generic_rejected_domain_outputs_never_escape() {
    let host = Host::new();
    for kind in [
        DeclarationKind::PrimaryOptional,
        DeclarationKind::PrimaryRequired,
        DeclarationKind::InverseSupport,
    ] {
        let mut fixture = host.fixture();
        fixture.change_declaration("declare-state", |d| d.kind = kind);
        let calls = Cell::new(0);
        let result = fixture.generic(&host, Behavior::Domain(kind), &calls);
        assert_eq!(calls.get(), 1);
        match result {
            Err(error) => {
                assert_eq!(error.disposition, Disposition::InvalidInput);
                assert_eq!(error.code, "model_output");
            }
            Ok(result) => {
                assert_eq!(result.disposition, Disposition::InvalidInput);
                assert!(result.outputs.is_empty());
            }
        }
    }
}
#[test]
fn generic_rejection_report_preserves_exact_original_documents() {
    let host = Host::new();
    let fixture = host.fixture();
    let result = fixture
        .generic(&host, Behavior::Rejection, &Cell::new(0))
        .unwrap();
    assert_eq!(result.disposition, Disposition::InvalidInput);
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].artifact.role(), "model-result");
    let report: example::ResultRecord = wire::decode(&result.outputs[0].bytes).unwrap();
    assert_eq!(report.disposition, "invalid_input");
    assert!(!report.semantic_changed);
    assert!(report.invalidated_snapshots.is_empty() && report.projection.is_none());
    assert_eq!(
        serde_json::to_value(report.state.unwrap()).unwrap(),
        serde_json::to_value(&fixture.call.state).unwrap()
    );
    assert_eq!(
        serde_json::to_value(report.snapshot.unwrap()).unwrap(),
        serde_json::to_value(&fixture.call.prior_snapshot).unwrap()
    );
    for (id, bytes) in &fixture.bytes {
        if id == "input-state" {
            assert_eq!(fixture.call.state.artifact.digest(), sha256(bytes));
        }
    }
}
#[test]
fn generic_forged_rejection_reports_are_not_accepted() {
    let host = Host::new();
    let fixture = host.fixture();
    for behavior in [
        Behavior::ForgedState,
        Behavior::ForgedSnapshot,
        Behavior::ChangedFlag,
        Behavior::Invalidation,
        Behavior::Projection,
    ] {
        let result = fixture.generic(&host, behavior, &Cell::new(0));
        assert!(
            matches!(&result, Err(error) if error.disposition == Disposition::InvalidInput),
            "a rejected report must not propose state/snapshot/projection or semantic effects"
        );
    }
}
#[test]
fn generic_schema_identity_mismatch_never_invokes_provider() {
    let host = Host::new();
    for document in 0..3 {
        for field in [
            "id",
            "version",
            "digest",
            "bad-id",
            "bad-version",
            "bad-digest",
        ] {
            let mut fixture = host.fixture();
            let doc = match document {
                0 => &mut fixture.call.state,
                1 => fixture.call.command.as_mut().unwrap(),
                _ => fixture.call.prior_snapshot.as_mut().unwrap(),
            };
            let mut binding = serde_json::to_value(&doc.schema).unwrap();
            let (key, value) = match field {
                "id" => ("id", "urn:regen:wrong-schema:1".to_owned()),
                "version" => ("version", "2.0.0".to_owned()),
                "digest" => ("sha256", sha256(b"actual different schema bytes")),
                "bad-id" => ("id", "invalid schema id".into()),
                "bad-version" => ("version", "not-a-version".into()),
                _ => ("sha256", "not-a-digest".into()),
            };
            binding[key] = value.into();
            doc.schema = serde_json::from_value(binding).unwrap();
            let calls = Cell::new(0);
            let result = fixture.generic(&host, Behavior::Complete, &calls);
            assert!(
                matches!(&result, Err(error) if error.disposition == Disposition::InvalidInput),
                "{document}/{field}"
            );
            assert_eq!(
                calls.get(),
                0,
                "schema admission must precede provider execution: {document}/{field}"
            );
        }
    }
}
#[test]
fn generic_reports_obey_individual_and_aggregate_selected_ceiling() {
    let host = Host::new();
    let mut fixture = host.fixture();
    fixture.call.limits.report_bytes = 3;
    assert_limit(fixture.generic(&host, Behavior::Report, &Cell::new(0)));
    fixture.call.limits.report_bytes = 7;
    fixture.change_declaration("declare-state", |d| d.kind = DeclarationKind::Report);
    assert_limit(fixture.generic(&host, Behavior::TwoReports, &Cell::new(0)));
    fixture.call.limits.report_bytes = 8;
    let result = fixture
        .generic(&host, Behavior::TwoReports, &Cell::new(0))
        .unwrap();
    assert_eq!(result.disposition, Disposition::Completed);
    assert_eq!(
        result.outputs.iter().map(|o| o.bytes.len()).sum::<usize>(),
        8
    );
}
#[test]
fn two_channel_report_cap_rejects_facade_and_direct_bundle() {
    let host = Host::new();
    let mut fixture = host.fixture();
    let baseline = bundle::evaluate(&fixture.input(), &host.identity).unwrap();
    let result = support::result(&baseline).unwrap();
    assert_eq!(result.disposition, "completed");
    assert!(result.semantic_changed);
    let state: example::State =
        wire::decode(support::emitted(&baseline, "state").unwrap().unwrap()).unwrap();
    assert_eq!((state.channels, state.revision), ([1, 0], 1));
    fixture.call.limits.report_bytes = 1;
    assert_limit(fixture.example(&host));
    let error = bundle::evaluate(&fixture.input(), &host.identity).unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(bundle::status(&error), bundle::Status::LimitExceeded);
}
#[test]
fn generic_aggregate_output_memory_is_admitted_before_acceptance() {
    let host = Host::new();
    let mut fixture = host.fixture();
    fixture.call.limits.memory_bytes = 64 * 1024;
    fixture.change_declaration("declare-state", |d| d.maximum_bytes = 128 * 1024);
    // A separate provider writes once so declaration parsing fits the policy, but the payload does not.
    struct Large<'a> {
        identity: &'a ModelIdentity<'a>,
    }
    impl PureModel for Large<'_> {
        fn identity(&self) -> &ModelIdentity<'_> {
            self.identity
        }
        fn evaluate(
            &self,
            call: &ModelCall<'_>,
            reader: &dyn ArtifactReader,
            _: &dyn Cancellation,
            sink: &mut dyn OutputSink,
        ) -> Disposition {
            let declarations = regen_state::declarations(call, reader).unwrap();
            let declaration = declarations
                .iter()
                .find(|d| d.role == "model-state")
                .unwrap();
            if send(sink, declaration, &[b'x'; 65_537]) {
                Disposition::Completed
            } else {
                Disposition::LimitExceeded
            }
        }
    }
    host.identity
        .with_view(|identity| {
            let provider = Large { identity };
            let mut registry = Registry::default();
            registry.register(&provider, &host.observed()).unwrap();
            assert_limit(
                fixture
                    .call
                    .with_view(|call| registry.evaluate(call, &fixture.reader(), &NeverCancel))
                    .unwrap(),
            );
        })
        .unwrap();
}
#[test]
fn tiny_memory_rejects_before_reading_large_domain_artifact() {
    let host = Host::new();
    let mut fixture = host.fixture();
    let bytes = vec![b' '; 2 * 1024 * 1024];
    fixture.call.state.artifact = regen_core::ArtifactStorage::capture(
        "input-state",
        "model-input",
        "application/json",
        host.identity.state_schema.clone(),
        &bytes,
    )
    .unwrap();
    fixture
        .bytes
        .iter_mut()
        .find(|(id, _)| id == "input-state")
        .unwrap()
        .1 = bytes;
    fixture.call.limits.memory_bytes = 64 * 1024;
    struct Guard<'a> {
        inner: BorrowedReader<'a>,
        state_reads: Cell<usize>,
    }
    impl ArtifactReader for Guard<'_> {
        fn read_at(
            &self,
            artifact: &ArtifactRef<'_>,
            offset: u64,
            buffer: &mut [u8],
        ) -> Result<usize, regen_core::ReadError> {
            if artifact.id.0 == "input-state" {
                self.state_reads.set(self.state_reads.get() + 1);
            }
            self.inner.read_at(artifact, offset, buffer)
        }
    }
    let reader = Guard {
        inner: fixture.reader(),
        state_reads: Cell::new(0),
    };
    host.identity
        .with_view(|identity| {
            let calls = Cell::new(0);
            let provider = Generic {
                identity,
                behavior: Behavior::Complete,
                calls: &calls,
            };
            let mut registry = Registry::default();
            registry.register(&provider, &host.observed()).unwrap();
            assert_limit(
                fixture
                    .call
                    .with_view(|call| registry.evaluate(call, &reader, &NeverCancel))
                    .unwrap(),
            );
            assert_eq!(calls.get(), 0);
        })
        .unwrap();
    assert_eq!(
        reader.state_reads.get(),
        0,
        "memory admission must occur before domain allocation/read"
    );
    let error = bundle::evaluate(&fixture.input(), &host.identity).unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
}

#[test]
fn generic_supplied_schema_profile_is_exact_and_byte_bound() {
    let host = Host::new();
    for changed_bytes in [false, true] {
        let mut fixture = host.fixture();
        let resource = fixture
            .call
            .resources
            .resources
            .iter_mut()
            .find(|r| r.logical_id == "state-schema")
            .unwrap();
        let (name, bytes) = fixture
            .bytes
            .iter_mut()
            .find(|(id, _)| id == "state-schema")
            .unwrap();
        let profile = if changed_bytes {
            bytes.push(b' ');
            host.identity.state_schema.clone()
        } else {
            BindingStorage::new("urn:regen:wrong-schema:1", "1.0.0", sha256(bytes)).unwrap()
        };
        resource.artifact = regen_core::ArtifactStorage::capture(
            name,
            "model-resource",
            "application/json",
            profile,
            bytes,
        )
        .unwrap();
        fixture.call.resources.closure_sha256 = fixture
            .call
            .resources
            .with_view(regen_state::resource_closure)
            .unwrap()
            .unwrap();
        let calls = Cell::new(0);
        let result = fixture.generic(&host, Behavior::Complete, &calls);
        assert!(matches!(&result, Err(error) if error.disposition == Disposition::InvalidInput));
        assert_eq!(calls.get(), 0);
    }
}

#[test]
fn generic_hash_only_resources_are_streamed_without_whole_resource_buffers() {
    let host = Host::new();
    let mut fixture = host.fixture();
    fixture.call.limits.memory_bytes = 64 * 1024;
    let bytes = vec![b'x'; 256 * 1024];
    let artifact = regen_core::ArtifactStorage::capture(
        "large-resource",
        "model-resource",
        "application/octet-stream",
        host.identity.numeric_policy.clone(),
        &bytes,
    )
    .unwrap();
    fixture.call.resources.resources.push(wire::Resource {
        logical_id: "large-resource".into(),
        artifact,
        kind: wire::Kind::Data,
        base: None,
    });
    fixture.bytes.push(("large-resource".into(), bytes));
    fixture.call.resources.closure_sha256 = fixture
        .call
        .resources
        .with_view(regen_state::resource_closure)
        .unwrap()
        .unwrap();
    struct Guard<'a> {
        inner: BorrowedReader<'a>,
        largest: Cell<usize>,
    }
    impl ArtifactReader for Guard<'_> {
        fn read_at(
            &self,
            artifact: &ArtifactRef<'_>,
            offset: u64,
            buffer: &mut [u8],
        ) -> Result<usize, regen_core::ReadError> {
            if artifact.id.0 == "large-resource" {
                self.largest.set(self.largest.get().max(buffer.len()));
                if buffer.len() > 8192 {
                    return Err(regen_core::ReadError::LimitExceeded);
                }
            }
            self.inner.read_at(artifact, offset, buffer)
        }
    }
    let reader = Guard {
        inner: fixture.reader(),
        largest: Cell::new(0),
    };
    host.identity
        .with_view(|identity| {
            let calls = Cell::new(0);
            let provider = Generic {
                identity,
                behavior: Behavior::Complete,
                calls: &calls,
            };
            let mut registry = Registry::default();
            registry.register(&provider, &host.observed()).unwrap();
            let result = fixture
                .call
                .with_view(|call| registry.evaluate(call, &reader, &NeverCancel))
                .unwrap()
                .unwrap();
            assert_eq!(result.disposition, Disposition::Completed);
            assert_eq!(calls.get(), 1);
            assert!(result.outputs.is_empty());
        })
        .unwrap();
    assert_eq!(reader.largest.get(), 8192);
}

#[test]
fn selected_policy_integer_lexemes_remain_exact_on_direct_path() {
    let host = Host::new();
    let mut fixture = host.fixture();
    fixture.call.limits.report_bytes = 1;
    let metadata = String::from_utf8(serde_json::to_vec(&fixture.call).unwrap())
        .unwrap()
        .replace("\"report_bytes\":1,", "\"report_bytes\":10e-1,")
        .replace(
            "\"memory_bytes\":268435456,",
            "\"memory_bytes\":268435456e0,",
        );
    assert!(metadata.contains("\"report_bytes\":10e-1,"));
    assert!(metadata.contains("\"memory_bytes\":268435456e0,"));
    let artifacts: Vec<_> = fixture
        .bytes
        .iter()
        .map(|(id, bytes)| (id.as_str(), bytes.as_slice()))
        .collect();
    let input = bundle::encode(metadata.as_bytes(), &artifacts).unwrap();
    let error = bundle::evaluate(&input, &host.identity).unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(bundle::status(&error), bundle::Status::LimitExceeded);
}
