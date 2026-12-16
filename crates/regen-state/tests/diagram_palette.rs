// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "diagram-palette")]
#[path = "../examples/support/mod.rs"]
mod support;
use regen_core::{ArtifactStorage, BindingStorage, sha256};
use regen_render::diagram::Background;
use regen_state::{bundle, contracts::ModelCallOperation as Op, diagram_palette as palette, wire};
fn identity() -> wire::Identity {
    let binding = |id, bytes: &[u8]| BindingStorage::new(id, "1.0.0", sha256(bytes)).unwrap();
    // Explicit synthetic test-host observations, never native/WASM qualification.
    wire::Identity {
        model: binding(palette::MODEL_ID, palette::MODEL),
        state_schema: binding("urn:regen:diagram-studio:state:1", palette::STATE_SCHEMA),
        command_schema: binding(
            "urn:regen:diagram-studio:command:1",
            palette::COMMAND_SCHEMA,
        ),
        projection_schema: binding(
            "urn:regen:diagram-studio:projection:1",
            palette::PROJECTION_SCHEMA,
        ),
        snapshot_schema: binding(
            "urn:regen:diagram-studio:snapshots:1",
            palette::SNAPSHOT_SCHEMA,
        ),
        source: Some(wire::BytesIdentity::capture(include_bytes!(
            "../src/diagram_palette.rs"
        ))),
        toolchain: Some(binding(
            "regen.diagram.synthetic-toolchain",
            b"test fixture",
        )),
        native_provider: Some(binding("regen.diagram.synthetic-provider", b"test fixture")),
        wasm_module: None,
        abi: "regen.model.linear-memory/1".into(),
        numeric_policy: binding("regen.diagram-studio.integer-policy", palette::NUMERIC),
        dependency_inventory: Some(wire::BytesIdentity::capture(include_bytes!(
            "../../../Cargo.lock"
        ))),
    }
}
fn run(identity: &wire::Identity, op: Op, state: &[u8], command: Option<&[u8]>) -> Vec<u8> {
    bundle::evaluate(
        &support::input(identity, op, state, command, None).unwrap(),
        identity,
    )
    .unwrap()
}
fn projection(output: &[u8]) -> palette::Projection {
    wire::decode(support::emitted(output, "projection").unwrap().unwrap()).unwrap()
}
fn with_context(
    identity: &wire::Identity,
    state: &[u8],
    context: &[u8],
    forged_closure: bool,
    include_schema: bool,
) -> Vec<u8> {
    let input = support::input(identity, Op::Project, state, None, None).unwrap();
    let frame = bundle::decode(&input).unwrap();
    let mut call: wire::Call = wire::decode(frame.metadata).unwrap();
    let artifact = ArtifactStorage::capture(
        "preview-context",
        "model-input",
        "application/json",
        palette::context_profile().unwrap(),
        context,
    )
    .unwrap();
    let mut bodies = frame
        .artifacts
        .iter()
        .map(|(id, bytes)| ((*id).to_owned(), bytes.to_vec()))
        .collect::<Vec<_>>();
    if !include_schema {
        let index = call
            .resources
            .resources
            .iter()
            .position(|r| r.logical_id == "diagram-view-context-schema")
            .unwrap();
        let removed = call.resources.resources.remove(index);
        bodies.retain(|(id, _)| id != removed.artifact.id());
    }
    bodies.push((artifact.id().into(), context.to_vec()));
    call.resources.resources.push(wire::Resource {
        logical_id: "diagram-view-context".into(),
        artifact,
        kind: wire::Kind::Data,
        base: None,
    });
    if !forged_closure {
        call.resources.closure_sha256 = call
            .resources
            .with_view(regen_state::resource_closure)
            .unwrap()
            .unwrap();
    }
    let metadata = serde_json::to_vec(&call).unwrap();
    let bodies = bodies
        .iter()
        .map(|(id, bytes)| (id.as_str(), bytes.as_slice()))
        .collect::<Vec<_>>();
    bundle::encode(&metadata, &bodies).unwrap()
}
#[test]
fn context_is_a_schema_bound_resource_not_authored_state_or_export() {
    let identity = identity();
    let state = serde_json::to_vec_pretty(&palette::State::default()).unwrap();
    let initial = run(&identity, Op::Project, &state, None);
    let light = projection(&initial);
    let context = br#"{"format":"regen.diagram-view/1","view":"overview","selection":{"kind":"node","id":"renderer"},"appearance":"dark"}"#;
    let input = with_context(&identity, &state, context, false, true);
    let output = bundle::evaluate(&input, &identity).unwrap();
    let dark = projection(&output);
    assert_eq!(light.export_json, dark.export_json);
    assert_eq!(light.revision, dark.revision);
    assert_ne!(light.preview_html, dark.preview_html);
    for preview in [&light.preview_svg, &dark.preview_svg] {
        assert!(!preview.contains(r#"<rect width="100%""#));
    }
    assert_eq!(
        support::result(&output)
            .unwrap()
            .state
            .unwrap()
            .artifact
            .digest(),
        sha256(&state)
    );
    assert_eq!(bundle::decode(&output).unwrap().artifacts.len(), 1);
    for product in &dark.products {
        let bytes = match product.id() {
            "diagram-palette-config" => dark.export_json.as_bytes(),
            "diagram-palette-preview" => dark.preview_html.as_bytes(),
            "diagram-palette-viewport" => dark.preview_svg.as_bytes(),
            _ => panic!("unexpected product"),
        };
        product.verify(bytes).unwrap();
    }
    for (forged, schema) in [(true, true), (false, false)] {
        assert!(
            bundle::evaluate(
                &with_context(&identity, &state, context, forged, schema),
                &identity
            )
            .is_err()
        );
    }
}
#[test]
fn exact_book_text_noop_and_configuration_export_survive_native_reduction() {
    let identity = identity();
    let state = serde_json::to_vec_pretty(&palette::State::default()).unwrap();
    let noop = run(&identity, Op::Reduce, &state, Some(br#"{"kind":"noop"}"#));
    let result = support::result(&noop).unwrap();
    assert!(!result.semantic_changed);
    assert_eq!(result.state.unwrap().artifact.digest(), sha256(&state));
    assert!(bundle::decode(&noop).unwrap().artifacts.is_empty());
    let mut authored: palette::State = wire::decode(&state).unwrap();
    let exact = format!(" \n{}\n\t", authored.book_json);
    let command = serde_json::to_vec(&palette::Command::ReplaceBook {
        book_json: exact.clone(),
    })
    .unwrap();
    let reduced = run(&identity, Op::Reduce, &state, Some(&command));
    let bytes = support::emitted(&reduced, "state").unwrap().unwrap();
    let next: palette::State = wire::decode(bytes).unwrap();
    assert_eq!(next.book_json, exact);
    assert_eq!(next.revision, 1);
    authored.configuration.palette = None;
    authored.configuration.background = Background::Paper;
    authored.configuration.view = Some("renderer-detail".into());
    let imported = serde_json::to_vec(&authored).unwrap();
    let projected = projection(&run(&identity, Op::Project, &imported, None));
    assert!(projected.configuration.palette.is_some());
    assert_eq!(
        projected.configuration.view.as_deref(),
        Some("renderer-detail")
    );
    let exported: regen_render::diagram::Config =
        wire::decode(projected.export_json.as_bytes()).unwrap();
    assert!(exported.palette.is_some());
    assert!(exported.view.is_none());
    assert_eq!(exported.background, Background::Paper);
    assert!(
        projected
            .preview_svg
            .contains(r#"<rect width="100%" height="100%" fill="var(--rgd-paper)"/>"#)
    );
}
#[test]
fn only_advertised_operations_run_and_unsupported_operations_are_explicit() {
    let identity = identity();
    let state = serde_json::to_vec(&palette::State::default()).unwrap();
    for op in [Op::Snapshot, Op::ClassifyChange] {
        let output = run(&identity, op, &state, None);
        let result = support::result(&output).unwrap();
        assert_eq!(result.disposition, "unsupported");
        assert!(!result.semantic_changed);
        assert_eq!(result.state.unwrap().artifact.digest(), sha256(&state));
        assert!(bundle::decode(&output).unwrap().artifacts.is_empty());
    }
    let bad = support::input(
        &identity,
        Op::Reduce,
        &state,
        Some(br#"{"kind":"noop","selection":null}"#),
        None,
    )
    .unwrap();
    assert!(bundle::evaluate(&bad, &identity).is_err());
}
