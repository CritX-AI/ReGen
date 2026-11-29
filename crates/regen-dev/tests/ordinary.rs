// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "ordinary")]
use regen_build::host::HostRoot;
use regen_core::contracts::Limits;
use regen_dev::{
    Mode, Outcome, Route, View,
    ordinary::OrdinaryBuilder,
    watch::{Cancel, MemoryPublisher, Sources, Watch},
};
use std::{fs, sync::Arc, time::Duration};

#[test]
fn actual_baseline_extraction_source_edit_and_invalid_json_retention() {
    let root = std::env::temp_dir().join(format!("regen-dev-ordinary-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    fs::create_dir(root.join("install")).unwrap();
    fs::write(
        root.join("input.json"),
        include_bytes!("../examples/fixture/input.json"),
    )
    .unwrap();
    fs::write(
        root.join("selection.json"),
        include_bytes!("../examples/fixture/selection.json"),
    )
    .unwrap();
    fs::write(
        root.join("declaration.json"),
        include_bytes!("../examples/fixture/declaration.json"),
    )
    .unwrap();
    let host = Arc::new(HostRoot::authorize(&root).unwrap());
    let view = View::new("ordinary", "epoch", Mode::ReadOnly).unwrap();
    let mut watcher = Watch::new(
        view.clone(),
        host,
        Sources {
            paths: vec![
                "input.json".into(),
                "selection.json".into(),
                "declaration.json".into(),
            ],
            maximum_bytes: 2 * 1024 * 1024,
        },
        vec![Route {
            artifact_id: "page".into(),
            path: "index.html".into(),
            destination: "index.html".into(),
        }],
        "install",
        Duration::from_millis(25),
        Limits::bounded(),
    )
    .unwrap();
    let mut builder = OrdinaryBuilder::current_executable(Limits::bounded()).unwrap();
    let first = watcher
        .tick(&mut builder, &mut MemoryPublisher, &Cancel::default())
        .unwrap();
    assert!(first.changed);
    assert!(
        first.provider_diagnostics.is_empty(),
        "silent success creates no observation telemetry"
    );
    let unchanged = watcher
        .tick(&mut builder, &mut MemoryPublisher, &Cancel::default())
        .unwrap();
    assert!(!unchanged.changed);
    assert!(
        unchanged.provider_diagnostics.is_empty(),
        "no stale native success observations"
    );
    assert_eq!(view.status().unwrap().latest_attempt, Outcome::Installed);
    let old_entry = view.status().unwrap().last_installed.unwrap().entry;
    assert!(
        String::from_utf8_lossy(&view.respond("GET", &old_entry).unwrap().body)
            .contains("Field notes")
    );
    fs::write(
        root.join("input.json"),
        b"{\"html\":\"<!doctype html><title>Changed</title><p>Real source edit</p>\"}",
    )
    .unwrap();
    watcher
        .tick(&mut builder, &mut MemoryPublisher, &Cancel::default())
        .unwrap();
    let current = view.status().unwrap().last_installed.unwrap();
    assert_ne!(current.entry, old_entry);
    assert!(
        String::from_utf8_lossy(&view.respond("GET", &current.entry).unwrap().body)
            .contains("Real source edit")
    );
    fs::write(root.join("input.json"), b"{invalid").unwrap();
    let failure = watcher
        .tick(&mut builder, &mut MemoryPublisher, &Cancel::default())
        .unwrap_err();
    assert!(
        failure.provider_diagnostics.is_empty(),
        "JSON rejection preceded provider invocation"
    );
    fs::write(root.join("input.json"), br#"{"html":false}"#).unwrap();
    let failure = watcher
        .tick(&mut builder, &mut MemoryPublisher, &Cancel::default())
        .unwrap_err();
    failure.provider_diagnostics.with_records(|records| {
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].stage, "provider_operation");
        assert!(records[0].request_id.starts_with("epoch-"));
        let cause: serde_json::Value =
            serde_json::from_str(records[0].diagnostics[0].get()).unwrap();
        assert!(cause["message"].as_str().unwrap().contains("string"));
    });
    let public = String::from_utf8(view.status_json().unwrap()).unwrap();
    assert!(!public.contains("provider_diagnostics"));
    assert!(!public.contains("input.json"));
    assert!(!public.contains("expected string"));
    let status = view.status().unwrap();
    assert_eq!(status.latest_attempt, Outcome::Failed);
    assert_eq!(
        status.last_installed.unwrap().descriptor_sha256,
        current.descriptor_sha256
    );
    assert!(
        String::from_utf8_lossy(&view.respond("GET", &current.entry).unwrap().body)
            .contains("Real source edit")
    );
}
