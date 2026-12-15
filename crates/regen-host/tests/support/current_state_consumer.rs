// SPDX-License-Identifier: Apache-2.0
use crate::{TestRoot, consumer, root};
use regen_core::NeverCancel;
use regen_host::{
    Limits, storage,
    time::{Budget, SystemClock},
};
use regen_state::{example, store::Head, wire};
use std::{ffi::OsString, path::PathBuf};

struct Consumer {
    directory: TestRoot,
    backend: &'static str,
}
impl Consumer {
    fn new(backend: &'static str) -> Self {
        let directory = TestRoot(root(&format!("consumer-{backend}")));
        for name in ["source", "destination", "uninitialized"] {
            std::fs::create_dir(directory.0.join(name)).unwrap();
        }
        // Explicit test configuration, not a claim that these are production issuer observations.
        std::fs::write(directory.0.join("boot"), b"consumer-test-boot").unwrap();
        std::fs::write(directory.0.join("generation"), b"consumer-test-generation").unwrap();
        Self { directory, backend }
    }
    fn input(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.directory.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().into()
    }
    fn call(
        &self,
        operation: &str,
        store: &str,
        workspace: &str,
        extra: &[&str],
    ) -> Result<Vec<u8>, String> {
        let mut args: Vec<OsString> = vec![
            operation.into(),
            "--backend".into(),
            self.backend.into(),
            "--root".into(),
            self.directory.0.join(store).into_os_string(),
            "--workspace".into(),
            workspace.into(),
            "--toolchain-observation".into(),
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../rust-toolchain.toml")
                .into_os_string(),
            "--boot-id".into(),
            self.directory.0.join("boot").into_os_string(),
            "--generation-id".into(),
            self.directory.0.join("generation").into_os_string(),
        ];
        args.extend(extra.iter().map(|arg| OsString::from(*arg)));
        let mut output = Vec::new();
        match consumer::run(args, &mut output) {
            Ok(()) => Ok(output),
            Err(error) => {
                assert!(
                    output.is_empty(),
                    "rejected operation emitted a success result"
                );
                Err(error.to_string())
            }
        }
    }
    fn initialize(&self, store: &str, workspace: &str, value: i64) -> Vec<u8> {
        let state = example::State {
            channels: [value, 0],
            ..example::State::default()
        };
        let path = self.input(
            &format!("{store}-state.json"),
            &serde_json::to_vec(&state).unwrap(),
        );
        self.call(
            "init",
            store,
            workspace,
            &[
                "--empty",
                "--quiescent",
                "--epoch",
                "initial-epoch",
                "--lineage",
                "initial-lineage",
                "--state",
                &path,
            ],
        )
        .unwrap()
    }
    fn current(&self, store: &str) -> PathBuf {
        self.directory.0.join(store).join(match self.backend {
            "json" => "current.json",
            "yaml" => "current.yaml",
            "sqlite" => "current.sqlite",
            _ => unreachable!(),
        })
    }
}

fn reuse_and_administration(backend: &'static str) {
    let c = Consumer::new(backend);
    assert!(c.call("read", "uninitialized", "source", &[]).is_err());
    assert!(
        !c.current("uninitialized").exists(),
        "read initialized a current-state record"
    );
    let source_head = c.initialize("source", "source", 23);
    let destination_head = c.initialize("destination", "destination", 0);
    let source_expected = c.input("source-head.json", &source_head);
    let destination_expected = c.input("destination-head.json", &destination_head);
    let source_before = std::fs::read(c.current("source")).unwrap();
    let read: serde_json::Value =
        wire::decode(&c.call("read", "source", "source", &[]).unwrap()).unwrap();
    assert_eq!(read["continuity"], "cold-read-no-independent-anchor");
    assert_eq!(
        read["head"],
        serde_json::from_slice::<serde_json::Value>(&source_head).unwrap()
    );
    assert_eq!(read["state"]["channels"], serde_json::json!([23, 0]));
    assert_eq!(read["head"]["revision"], 0);
    assert_eq!(read["head"]["metadata_revision"], 0);
    let anchored: serde_json::Value = wire::decode(
        &c.call("read", "source", "source", &["--anchor", &source_expected])
            .unwrap(),
    )
    .unwrap();
    assert_eq!(anchored["continuity"], "caller-supplied-anchor-checked");
    assert_eq!(std::fs::read(c.current("source")).unwrap(), source_before);
    let state = c.input(
        "another-state.json",
        &serde_json::to_vec(&example::State::default()).unwrap(),
    );
    assert!(
        c.call(
            "init",
            "source",
            "source",
            &[
                "--empty",
                "--quiescent",
                "--epoch",
                "other-epoch",
                "--lineage",
                "other-lineage",
                "--state",
                &state
            ]
        )
        .is_err()
    );
    assert_eq!(std::fs::read(c.current("source")).unwrap(), source_before);
    let export = c
        .call(
            "export",
            "source",
            "source",
            &["--quiescent", "--expected-head", &source_expected],
        )
        .unwrap();
    let clock = SystemClock::default();
    let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
    let stored = storage::decode_json(&export, &Limits::default(), &budget).unwrap();
    assert_eq!(
        stored.envelope.head,
        wire::decode::<Head>(&source_head).unwrap()
    );
    assert_eq!(
        export,
        storage::encode_json(&stored, &Limits::default()).unwrap(),
        "export was wrapped or reformatted"
    );
    let source = c.input("export.json", &export);
    let destination_before = std::fs::read(c.current("destination")).unwrap();
    for (epoch, lineage) in [
        ("initial-epoch", "new-lineage"),
        ("new-epoch", "initial-lineage"),
    ] {
        assert!(
            c.call(
                "import",
                "destination",
                "destination",
                &[
                    "--quiescent",
                    "--expected-head",
                    &destination_expected,
                    "--source",
                    &source,
                    "--epoch",
                    epoch,
                    "--lineage",
                    lineage
                ]
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read(c.current("destination")).unwrap(),
            destination_before
        );
    }
    let malformed = c.input("malformed.json", b"{\"storage_format\":");
    assert!(
        c.call(
            "import",
            "destination",
            "destination",
            &[
                "--quiescent",
                "--expected-head",
                &destination_expected,
                "--source",
                &malformed,
                "--epoch",
                "new-epoch",
                "--lineage",
                "new-lineage"
            ]
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read(c.current("destination")).unwrap(),
        destination_before
    );
    let mut wrong_model = stored.clone();
    wrong_model.envelope.head.model.toolchain = Some(crate::support::binding(
        "different-toolchain",
        b"not the selected model observation",
    ));
    wrong_model.envelope.head.seal().unwrap();
    let wrong_model = c.input(
        "wrong-model.json",
        &storage::encode_json(&wrong_model, &Limits::default()).unwrap(),
    );
    assert!(
        c.call(
            "import",
            "destination",
            "destination",
            &[
                "--quiescent",
                "--expected-head",
                &destination_expected,
                "--source",
                &wrong_model,
                "--epoch",
                "new-epoch",
                "--lineage",
                "new-lineage"
            ]
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read(c.current("destination")).unwrap(),
        destination_before
    );
    assert!(
        c.call(
            "import",
            "uninitialized",
            "destination",
            &[
                "--quiescent",
                "--expected-head",
                &destination_expected,
                "--source",
                &source,
                "--epoch",
                "new-epoch",
                "--lineage",
                "new-lineage"
            ]
        )
        .is_err()
    );
    assert!(!c.current("uninitialized").exists());
    let imported = c
        .call(
            "import",
            "destination",
            "destination",
            &[
                "--quiescent",
                "--expected-head",
                &destination_expected,
                "--source",
                &source,
                "--epoch",
                "new-epoch",
                "--lineage",
                "new-lineage",
            ],
        )
        .unwrap();
    let head: Head = wire::decode(&imported).unwrap();
    assert_eq!(head.workspace, "destination");
    assert_eq!(head.epoch, "new-epoch");
    assert_eq!(head.lineage, "new-lineage");
    assert_eq!(head.revision, 1);
    assert_eq!(head.metadata_revision, 1);
    assert_eq!(head.state_sha256, stored.envelope.head.state_sha256);
    assert!(head.checkpoint.is_none());
    let current = std::fs::read(c.current("destination")).unwrap();
    assert!(
        c.call(
            "import",
            "destination",
            "destination",
            &[
                "--quiescent",
                "--expected-head",
                &destination_expected,
                "--source",
                &source,
                "--epoch",
                "another-epoch",
                "--lineage",
                "another-lineage"
            ]
        )
        .is_err()
    );
    assert!(
        c.call(
            "export",
            "destination",
            "destination",
            &["--quiescent", "--expected-head", &destination_expected]
        )
        .is_err()
    );
    assert_eq!(std::fs::read(c.current("destination")).unwrap(), current);
    let read: serde_json::Value =
        wire::decode(&c.call("read", "destination", "destination", &[]).unwrap()).unwrap();
    assert_eq!(
        read["head"],
        serde_json::from_slice::<serde_json::Value>(&imported).unwrap()
    );
    assert_eq!(
        read["state"],
        serde_json::to_value(example::State {
            channels: [23, 0],
            ..example::State::default()
        })
        .unwrap()
    );
    assert_eq!(read["receipts"], serde_json::json!([]));
    let imported_expected = c.input("imported-head.json", &imported);
    let imported_export = c
        .call(
            "export",
            "destination",
            "destination",
            &["--quiescent", "--expected-head", &imported_expected],
        )
        .unwrap();
    let imported_budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
    let imported_store =
        storage::decode_json(&imported_export, &Limits::default(), &imported_budget).unwrap();
    assert_eq!(
        imported_store
            .state_payload
            .bytes(Limits::default().state_bytes)
            .unwrap(),
        stored
            .state_payload
            .bytes(Limits::default().state_bytes)
            .unwrap()
    );
    assert!(imported_store.envelope.receipts.is_empty());
    assert!(imported_store.receipt_bytes.is_empty());
    // Corruption is never treated as an empty destination, even by explicit initialization.
    let corrupt = b"not a current-state record\n";
    std::fs::write(c.current("destination"), corrupt).unwrap();
    assert!(c.call("read", "destination", "destination", &[]).is_err());
    assert!(
        c.call(
            "import",
            "destination",
            "destination",
            &[
                "--quiescent",
                "--expected-head",
                &destination_expected,
                "--source",
                &source,
                "--epoch",
                "new-epoch",
                "--lineage",
                "new-lineage"
            ]
        )
        .is_err()
    );
    assert!(
        c.call(
            "init",
            "destination",
            "destination",
            &[
                "--empty",
                "--quiescent",
                "--epoch",
                "other-epoch",
                "--lineage",
                "other-lineage",
                "--state",
                &state
            ]
        )
        .is_err()
    );
    assert_eq!(std::fs::read(c.current("destination")).unwrap(), corrupt);
}

#[test]
fn consumer_json_reuse_import_export_and_preservation() {
    reuse_and_administration("json");
}
#[cfg(feature = "yaml")]
#[test]
fn consumer_yaml_reuse_import_export_and_preservation() {
    reuse_and_administration("yaml");
}
#[cfg(feature = "sqlite")]
#[test]
fn consumer_sqlite_reuse_import_export_and_preservation() {
    reuse_and_administration("sqlite");
}
#[test]
fn consumer_requires_explicit_administrative_inputs() {
    let c = Consumer::new("json");
    let head = c.initialize("source", "source", 1);
    let expected = c.input("head.json", &head);
    let before = std::fs::read(c.current("source")).unwrap();
    for extra in [
        vec![],
        vec!["--quiescent"],
        vec!["--expected-head", &expected],
        vec![
            "--quiescent",
            "--expected-head",
            &expected,
            "--expected-head",
            &expected,
        ],
    ] {
        assert!(c.call("export", "source", "source", &extra).is_err());
    }
    let exported = c
        .call(
            "export",
            "source",
            "source",
            &["--quiescent", "--expected-head", &expected],
        )
        .unwrap();
    let source = c.input("export.json", &exported);
    for extra in [
        vec![
            "--expected-head",
            &expected,
            "--source",
            &source,
            "--epoch",
            "new-epoch",
            "--lineage",
            "new-lineage",
        ],
        vec![
            "--quiescent",
            "--source",
            &source,
            "--epoch",
            "new-epoch",
            "--lineage",
            "new-lineage",
        ],
        vec![
            "--quiescent",
            "--expected-head",
            &expected,
            "--source",
            &source,
            "--epoch",
            "new-epoch",
        ],
    ] {
        assert!(c.call("import", "source", "source", &extra).is_err());
    }
    let state = c.input(
        "state.json",
        &serde_json::to_vec(&example::State::default()).unwrap(),
    );
    assert!(
        c.call(
            "init",
            "uninitialized",
            "source",
            &[
                "--quiescent",
                "--epoch",
                "epoch",
                "--lineage",
                "lineage",
                "--state",
                &state
            ]
        )
        .is_err()
    );
    assert!(
        c.call("read", "source", "source", &["--expected-head", &expected])
            .is_err()
    );
    assert!(c.call("read", "source", "source", &["--unknown"]).is_err());
    assert!(
        c.call(
            "export",
            "source",
            "other-workspace",
            &["--quiescent", "--expected-head", &expected]
        )
        .is_err()
    );
    let malformed = c.input("bad-head.json", b"{}");
    assert!(
        c.call(
            "export",
            "source",
            "source",
            &["--quiescent", "--expected-head", &malformed]
        )
        .is_err()
    );
    assert_eq!(std::fs::read(c.current("source")).unwrap(), before);
    assert!(!c.current("uninitialized").exists());
}
#[test]
fn consumer_rejects_ephemeral_and_unavailable_backends() {
    let memory = Consumer::new("memory");
    assert!(
        memory
            .call("read", "source", "workspace", &[])
            .unwrap_err()
            .contains("ephemeral")
    );
    #[cfg(not(feature = "yaml"))]
    assert!(
        Consumer::new("yaml")
            .call("read", "source", "workspace", &[])
            .unwrap_err()
            .contains("unavailable")
    );
    #[cfg(not(feature = "sqlite"))]
    assert!(
        Consumer::new("sqlite")
            .call("read", "source", "workspace", &[])
            .unwrap_err()
            .contains("unavailable")
    );
}
#[cfg(feature = "yaml")]
#[test]
fn consumer_does_not_switch_authoritative_backend() {
    let mut c = Consumer::new("json");
    c.initialize("source", "source", 0);
    let before = std::fs::read(c.current("source")).unwrap();
    c.backend = "yaml";
    assert!(c.call("read", "source", "source", &[]).is_err());
    assert!(!c.current("source").exists());
    c.backend = "json";
    assert_eq!(std::fs::read(c.current("source")).unwrap(), before);
}
