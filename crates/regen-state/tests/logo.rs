// SPDX-License-Identifier: Apache-2.0
#[path = "../examples/support/mod.rs"]
mod support;
use regen_core::{BindingStorage, sha256};
use regen_state::{bundle, contracts::ModelCallOperation as Op, logo, wire};
fn identity() -> wire::Identity {
    let b = |id, bytes: &[u8]| BindingStorage::new(id, "1.0.0", sha256(bytes)).unwrap();
    // Explicit synthetic test-host observations, not native/WASM artifact qualification.
    wire::Identity {
        model: b("regen.logo.cut-aperture", logo::MODEL),
        state_schema: b("urn:regen:logo:state:1", logo::STATE_SCHEMA),
        command_schema: b("urn:regen:logo:command:1", logo::COMMAND_SCHEMA),
        projection_schema: b("urn:regen:logo:projection:1", logo::PROJECTION_SCHEMA),
        snapshot_schema: b("urn:regen:logo:snapshots:1", logo::SNAPSHOT_SCHEMA),
        source: Some(wire::BytesIdentity::capture(include_bytes!(
            "../src/logo.rs"
        ))),
        toolchain: Some(b("regen.logo.synthetic-toolchain", b"test fixture")),
        native_provider: Some(b("regen.logo.synthetic-provider", b"test fixture")),
        wasm_module: None,
        abi: "regen.model.linear-memory/1".into(),
        numeric_policy: b("regen.logo.integer-policy", logo::NUMERIC),
        dependency_inventory: Some(wire::BytesIdentity::capture(include_bytes!(
            "../../../Cargo.lock"
        ))),
    }
}
fn run(
    id: &wire::Identity,
    op: Op,
    state: &[u8],
    command: Option<&[u8]>,
    snapshots: Option<&[u8]>,
) -> Vec<u8> {
    bundle::evaluate(
        &support::input(id, op, state, command, snapshots).unwrap(),
        id,
    )
    .unwrap()
}
#[test]
fn rejected_and_noop_edits_preserve_original_state_bytes() {
    let id = identity();
    let state = serde_json::to_vec_pretty(&logo::State::default()).unwrap();
    for command in [
        br#"{"kind":"geometry","geometry":{"weight":0,"aperture":28,"cut":10,"twist":0}}"#
            .as_slice(),
        br#"{"kind":"mapping","mapping":[0,0,2,3]}"#,
        br##"{"kind":"palette","colors":["#123456","url(x)","#123456","#123456"]}"##,
        br#"{"kind":"rename","name":"x","name":"y"}"#,
    ] {
        let result = run(&id, Op::Reduce, &state, Some(command), None);
        let metadata = support::result(&result).unwrap();
        assert_eq!(metadata.disposition, "invalid_input");
        assert_eq!(metadata.state.unwrap().artifact.digest(), sha256(&state));
        assert!(!metadata.semantic_changed);
        assert!(metadata.invalidated_snapshots.is_empty());
        assert!(bundle::decode(&result).unwrap().artifacts.is_empty());
    }
    let output = run(
        &id,
        Op::Reduce,
        &state,
        Some(br#"{"kind":"geometry","geometry":{"weight":10,"aperture":28,"cut":10,"twist":0}}"#),
        None,
    );
    let result = support::result(&output).unwrap();
    assert!(!result.semantic_changed);
    assert_eq!(result.state.unwrap().artifact.digest(), sha256(&state));
    assert!(bundle::decode(&output).unwrap().artifacts.is_empty());
}
#[test]
fn name_edit_invalidates_signature_only_and_preserves_selected_mark() {
    let id = identity();
    let state = serde_json::to_vec(&logo::State::default()).unwrap();
    let first = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"capture","id":"mark-a","context":"mark"}"#),
        None,
    );
    let second = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"capture","id":"signature-a","context":"signature"}"#),
        support::emitted(&first, "snapshot").unwrap(),
    );
    let selected = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"select","id":"mark-a"}"#),
        support::emitted(&second, "snapshot").unwrap(),
    );
    let changed = run(
        &id,
        Op::Reduce,
        &state,
        Some(br#"{"kind":"rename","name":"New name"}"#),
        support::emitted(&selected, "snapshot").unwrap(),
    );
    let result = support::result(&changed).unwrap();
    assert_eq!(result.invalidated_snapshots, vec!["signature-a"]);
    let next: logo::State =
        wire::decode(support::emitted(&changed, "state").unwrap().unwrap()).unwrap();
    assert_eq!(
        (next.revision, next.geometry_revision, next.palette_revision),
        (1, 0, 0)
    );
    let snapshots: logo::Snapshots =
        wire::decode(support::emitted(&changed, "snapshot").unwrap().unwrap()).unwrap();
    assert_eq!(snapshots.snapshots.len(), 1);
    assert_eq!(snapshots.snapshots[0].id, "mark-a");
    assert_eq!(
        snapshots.snapshots[0].selection,
        regen_state::example::Selection::Selected
    );
    run(
        &id,
        Op::Validate,
        support::emitted(&changed, "state").unwrap().unwrap(),
        None,
        support::emitted(&changed, "snapshot").unwrap(),
    );
}
#[test]
fn classify_preserves_inputs_and_geometry_edit_invalidates_every_context() {
    let id = identity();
    let state = serde_json::to_vec(&logo::State::default()).unwrap();
    let captured = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"capture","id":"avatar","context":"avatar"}"#),
        None,
    );
    let prior = support::emitted(&captured, "snapshot").unwrap().unwrap();
    let command =
        br#"{"kind":"geometry","geometry":{"weight":18,"aperture":16,"cut":20,"twist":-20}}"#;
    let classified = run(&id, Op::ClassifyChange, &state, Some(command), Some(prior));
    let result = support::result(&classified).unwrap();
    assert!(result.semantic_changed);
    assert_eq!(result.invalidated_snapshots, vec!["avatar"]);
    assert_eq!(result.state.unwrap().artifact.digest(), sha256(&state));
    assert_eq!(result.snapshot.unwrap().artifact.digest(), sha256(prior));
    assert!(bundle::decode(&classified).unwrap().artifacts.is_empty());
    let reduced = run(&id, Op::Reduce, &state, Some(command), Some(prior));
    let next: logo::State =
        wire::decode(support::emitted(&reduced, "state").unwrap().unwrap()).unwrap();
    assert_eq!(
        (next.revision, next.geometry_revision, next.palette_revision),
        (1, 1, 0)
    );
    let snaps: logo::Snapshots =
        wire::decode(support::emitted(&reduced, "snapshot").unwrap().unwrap()).unwrap();
    assert!(snaps.snapshots.is_empty());
}
#[test]
fn forged_snapshot_and_revision_exhaustion_do_not_become_new_outputs() {
    let id = identity();
    let state = serde_json::to_vec(&logo::State::default()).unwrap();
    let captured = run(
        &id,
        Op::Snapshot,
        &state,
        Some(br#"{"kind":"capture","id":"mark","context":"mark"}"#),
        None,
    );
    let mut snapshots: logo::Snapshots =
        wire::decode(support::emitted(&captured, "snapshot").unwrap().unwrap()).unwrap();
    snapshots.snapshots[0].svg = "<svg><script>alert(1)</script></svg>".into();
    let forged = serde_json::to_vec(&snapshots).unwrap();
    let input = support::input(&id, Op::Validate, &state, None, Some(&forged)).unwrap();
    assert_eq!(
        bundle::evaluate(&input, &id).unwrap_err().code,
        "stale_snapshot"
    );
    let exhausted = logo::State {
        revision: regen_state::example::MAX_REVISION,
        ..logo::State::default()
    };
    let state = serde_json::to_vec(&exhausted).unwrap();
    let output = run(
        &id,
        Op::Reduce,
        &state,
        Some(br#"{"kind":"rename","name":"changed"}"#),
        None,
    );
    let result = support::result(&output).unwrap();
    assert_eq!(result.disposition, "invalid_input");
    assert_eq!(result.state.unwrap().artifact.digest(), sha256(&state));
    assert!(bundle::decode(&output).unwrap().artifacts.is_empty());
}
#[test]
fn palette_changes_preserve_role_placement_and_svg_name_is_inert() {
    let id = identity();
    let state = logo::State {
        name: "<script>&\"'".into(),
        mapping: [3, 2, 1, 0],
        ..logo::State::default()
    };
    let bytes = serde_json::to_vec(&state).unwrap();
    let changed = run(
        &id,
        Op::Reduce,
        &bytes,
        Some(br##"{"kind":"palette","colors":["#112233","#445566","#778899","#AABBCC"]}"##),
        None,
    );
    let next: logo::State =
        wire::decode(support::emitted(&changed, "state").unwrap().unwrap()).unwrap();
    assert_eq!(next.mapping, [3, 2, 1, 0]);
    assert_eq!((next.geometry_revision, next.palette_revision), (0, 1));
    let projection = logo::project(&next).unwrap();
    for mark in projection.marks {
        assert!(!mark.svg.contains("<script>"));
        assert!(mark.svg.contains("&lt;script&gt;&amp;&quot;&apos;"));
        assert!(!mark.svg.contains("javascript:"));
    }
}

#[test]
fn lowercase_palette_noop_keeps_selected_snapshot_and_original_bytes() {
    let id = identity();
    let mut state = logo::State::default();
    state.colors = state.colors.map(|color| color.to_ascii_lowercase());
    let bytes = serde_json::to_vec_pretty(&state).unwrap();
    let captured = run(
        &id,
        Op::Snapshot,
        &bytes,
        Some(br#"{"kind":"capture","id":"retained","context":"mark"}"#),
        None,
    );
    let selected = run(
        &id,
        Op::Snapshot,
        &bytes,
        Some(br#"{"kind":"select","id":"retained"}"#),
        support::emitted(&captured, "snapshot").unwrap(),
    );
    let prior = support::emitted(&selected, "snapshot").unwrap().unwrap();
    let command = serde_json::to_vec(&serde_json::json!({"kind":"palette","colors":state.colors.map(|color|color.to_ascii_uppercase())})).unwrap();
    let output = run(&id, Op::Reduce, &bytes, Some(&command), Some(prior));
    let result = support::result(&output).unwrap();
    assert!(!result.semantic_changed);
    assert_eq!(result.state.unwrap().artifact.digest(), sha256(&bytes));
    assert_eq!(result.snapshot.unwrap().artifact.digest(), sha256(prior));
    assert!(result.invalidated_snapshots.is_empty());
    assert!(bundle::decode(&output).unwrap().artifacts.is_empty());
}

#[test]
fn each_twist_step_changes_the_rendered_curve() {
    let mut state = logo::State::default();
    state.geometry.twist = -20;
    let mut previous = logo::svg(&state, logo::Context::Mark).unwrap();
    for twist in -19..=20 {
        state.geometry.twist = twist;
        let current = logo::svg(&state, logo::Context::Mark).unwrap();
        assert_ne!(
            current, previous,
            "twist step {twist} lost its geometric effect"
        );
        previous = current;
    }
}
