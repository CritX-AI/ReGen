// SPDX-License-Identifier: Apache-2.0
mod support;
use regen_state::{bundle, contracts::ModelCallOperation as Op, example, wire};
use serde::Serialize;
use std::{env, fs, path::Path};
#[derive(Serialize)]
struct Case {
    name: String,
    operation: i32,
    status: i32,
    input: String,
    expected: Option<String>,
}
fn save(
    dir: &Path,
    cases: &mut Vec<Case>,
    name: &str,
    operation: i32,
    input: Vec<u8>,
    identity: &wire::Identity,
    expected_status: i32,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let evaluated = bundle::evaluate(&input, identity);
    let (status, output) = match evaluated {
        Ok(b) => (0, b),
        Err(e) => (bundle::status(&e) as i32, Vec::new()),
    };
    assert_eq!(status, expected_status, "{name}");
    let input_name = format!("{name}.in");
    fs::write(dir.join(&input_name), input)?;
    let expected = if status == 0 {
        let name = format!("{name}.expected");
        fs::write(dir.join(&name), &output)?;
        Some(name)
    } else {
        None
    };
    cases.push(Case {
        name: name.into(),
        operation,
        status,
        input: input_name,
        expected,
    });
    Ok(output)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 2 {
        return Err("model_fixtures IDENTITY_JSON OUTPUT_DIRECTORY".into());
    }
    let identity: wire::Identity = wire::decode(&fs::read(&args[0])?)?;
    let dir = Path::new(&args[1]);
    fs::create_dir_all(dir)?;
    let mut cases = Vec::new();
    let state = br#"{ "revision":2,"model_revision":2,"channel_revisions":[1,1],"channels":[5,7],"title":"Channels" }"#;
    let validate = support::input(&identity, Op::Validate, state, None, None)?;
    let out = save(
        dir,
        &mut cases,
        "validate",
        1,
        validate.clone(),
        &identity,
        0,
    )?;
    assert!(!support::result(&out)?.semantic_changed);
    // Selected policy failures have hard-coded statuses, not expectations copied from output.
    for (name, operation, input) in [
        ("report-cap-one-validate", 1, validate.clone()),
        (
            "report-cap-one-reduce",
            2,
            support::input(
                &identity,
                Op::Reduce,
                state,
                Some(br#"{"kind":"set","channel":0,"value":6}"#),
                None,
            )?,
        ),
    ] {
        let frame = bundle::decode(&input)?;
        let mut call: wire::Call = wire::decode(frame.metadata)?;
        call.limits.report_bytes = 1;
        let input = bundle::encode(&serde_json::to_vec(&call)?, &frame.artifacts)?;
        save(dir, &mut cases, name, operation, input, &identity, 3)?;
    }
    let frame = bundle::decode(&validate)?;
    let mut call: wire::Call = wire::decode(frame.metadata)?;
    call.limits.memory_bytes = 1;
    let input = bundle::encode(&serde_json::to_vec(&call)?, &frame.artifacts)?;
    save(
        dir,
        &mut cases,
        "selected-memory-one",
        1,
        input,
        &identity,
        3,
    )?;
    let project = support::input(&identity, Op::Project, state, None, None)?;
    let out = save(dir, &mut cases, "project", 3, project, &identity, 0)?;
    let projection: example::Projection =
        wire::decode(support::emitted(&out, "projection")?.ok_or("missing projection")?)?;
    assert_eq!(
        (
            projection.sum,
            projection.difference,
            projection.authored_revision
        ),
        (12, -2, 2)
    );
    let capture = support::input(
        &identity,
        Op::Snapshot,
        state,
        Some(br#"{"kind":"capture","id":"left","channel":0}"#),
        None,
    )?;
    let out = save(dir, &mut cases, "capture-left", 4, capture, &identity, 0)?;
    let left = support::emitted(&out, "snapshot")?
        .ok_or("left snapshot")?
        .to_vec();
    let select = support::input(
        &identity,
        Op::Snapshot,
        state,
        Some(br#"{"kind":"select","id":"left"}"#),
        Some(&left),
    )?;
    let out = save(dir, &mut cases, "select-left", 4, select, &identity, 0)?;
    let selected = support::emitted(&out, "snapshot")?
        .ok_or("selected snapshot")?
        .to_vec();
    let second = support::input(
        &identity,
        Op::Snapshot,
        state,
        Some(br#"{"kind":"capture","id":"right","channel":1}"#),
        Some(&selected),
    )?;
    let out = save(dir, &mut cases, "capture-right", 4, second, &identity, 0)?;
    let both = support::emitted(&out, "snapshot")?
        .ok_or("snapshot set")?
        .to_vec();
    let noop = support::input(
        &identity,
        Op::Reduce,
        state,
        Some(br#"{"kind":"set","channel":0,"value":5}"#),
        Some(&both),
    )?;
    let out = save(dir, &mut cases, "semantic-noop", 2, noop, &identity, 0)?;
    let result = support::result(&out)?;
    assert!(!result.semantic_changed && result.invalidated_snapshots.is_empty());
    assert_eq!(
        result.state.ok_or("state")?.artifact.digest(),
        regen_core::sha256(state)
    );
    assert_eq!(
        result.snapshot.ok_or("snapshots")?.artifact.digest(),
        regen_core::sha256(&both)
    );
    assert!(bundle::decode(&out)?.artifacts.is_empty());
    for (name, cmd) in [
        (
            "invalid-channel",
            br#"{"kind":"set","channel":2,"value":4}"#.as_slice(),
        ),
        (
            "invalid-value",
            br#"{"kind":"set","channel":0,"value":1000000001}"#,
        ),
        (
            "duplicate-command-key",
            br#"{"kind":"set","channel":0,"value":1,"value":2}"#,
        ),
        (
            "unknown-command-field",
            br#"{"kind":"rename","title":"x","effect":true}"#,
        ),
        ("unknown-selection", br#"{"kind":"select","id":"missing"}"#),
    ] {
        let op = if name == "unknown-selection" {
            Op::Snapshot
        } else {
            Op::Reduce
        };
        let input = support::input(&identity, op, state, Some(cmd), Some(&both))?;
        let out = save(
            dir,
            &mut cases,
            name,
            if op == Op::Snapshot { 4 } else { 2 },
            input,
            &identity,
            0,
        )?;
        let result = support::result(&out)?;
        assert_eq!(result.disposition, "invalid_input");
        assert!(!result.semantic_changed);
        assert_eq!(
            result.state.ok_or("unchanged state")?.artifact.digest(),
            regen_core::sha256(state)
        );
        assert_eq!(
            result
                .snapshot
                .ok_or("unchanged snapshots")?
                .artifact
                .digest(),
            regen_core::sha256(&both)
        );
        assert!(bundle::decode(&out)?.artifacts.is_empty());
    }
    let command = br#"{"kind":"set","channel":0,"value":6}"#;
    let input = support::input(&identity, Op::Reduce, state, Some(command), Some(&both))?;
    let out = save(dir, &mut cases, "meaningful-left", 2, input, &identity, 0)?;
    let result = support::result(&out)?;
    assert!(result.semantic_changed);
    assert_eq!(result.invalidated_snapshots, ["left"]);
    let next: example::State =
        wire::decode(support::emitted(&out, "state")?.ok_or("changed state")?)?;
    assert_eq!(
        (
            next.revision,
            next.model_revision,
            next.channel_revisions,
            next.channels
        ),
        (3, 3, [2, 1], [6, 7])
    );
    let remaining: example::Snapshots =
        wire::decode(support::emitted(&out, "snapshot")?.ok_or("remaining")?)?;
    assert_eq!(remaining.snapshots.len(), 1);
    assert_eq!(remaining.snapshots[0].id, "right");
    let classify = support::input(
        &identity,
        Op::ClassifyChange,
        state,
        Some(command),
        Some(&both),
    )?;
    let out = save(dir, &mut cases, "classify-left", 5, classify, &identity, 0)?;
    assert_eq!(support::result(&out)?.invalidated_snapshots, ["left"]);
    assert!(bundle::decode(&out)?.artifacts.is_empty());
    let rename = support::input(
        &identity,
        Op::Reduce,
        state,
        Some(br#"{"kind":"rename","title":"Renamed"}"#),
        Some(&both),
    )?;
    let out = save(
        dir,
        &mut cases,
        "independent-title",
        2,
        rename,
        &identity,
        0,
    )?;
    let result = support::result(&out)?;
    assert!(result.semantic_changed);
    assert!(result.invalidated_snapshots.is_empty());
    assert_eq!(
        result
            .snapshot
            .ok_or("preserved selection")?
            .artifact
            .digest(),
        regen_core::sha256(&both)
    );
    let overflow = serde_json::to_vec(&example::State {
        revision: example::MAX_REVISION,
        model_revision: 2,
        channel_revisions: [1, 1],
        channels: [5, 7],
        title: String::new(),
    })?;
    let input = support::input(&identity, Op::Reduce, &overflow, Some(command), None)?;
    let out = save(dir, &mut cases, "revision-overflow", 2, input, &identity, 0)?;
    assert_eq!(support::result(&out)?.disposition, "invalid_input");
    let empty = serde_json::to_vec(&example::State::default())?;
    let input = support::input(
        &identity,
        Op::Reduce,
        &empty,
        Some(br#"{"kind":"set","channel":0,"value":0}"#),
        None,
    )?;
    let out = save(dir, &mut cases, "empty-noop", 2, input, &identity, 0)?;
    assert!(!support::result(&out)?.semantic_changed);
    for field in [
        "model",
        "source",
        "state_schema",
        "command_schema",
        "projection_schema",
        "snapshot_schema",
        "abi",
        "native_provider",
        "wasm_module",
        "numeric_policy",
        "toolchain",
        "dependency_inventory",
    ] {
        let frame = bundle::decode(&validate)?;
        let mut call: wire::Call = wire::decode(frame.metadata)?;
        let other = regen_core::sha256(b"adversarial independently different bytes");
        match field {
            "model" => call.model.model = Binding::changed(&call.model.model, &other)?,
            "source" => {
                call.model
                    .source
                    .as_mut()
                    .ok_or("missing provenance")?
                    .sha256 = other;
            }
            "state_schema" => {
                call.model.state_schema = Binding::changed(&call.model.state_schema, &other)?
            }
            "command_schema" => {
                call.model.command_schema = Binding::changed(&call.model.command_schema, &other)?
            }
            "projection_schema" => {
                call.model.projection_schema =
                    Binding::changed(&call.model.projection_schema, &other)?
            }
            "snapshot_schema" => {
                call.model.snapshot_schema = Binding::changed(&call.model.snapshot_schema, &other)?
            }
            "abi" => call.model.abi = "wrong-abi".into(),
            "native_provider" => {
                call.model.native_provider = Some(Binding::changed(
                    call.model
                        .native_provider
                        .as_ref()
                        .ok_or("missing provenance")?,
                    &other,
                )?);
            }
            "wasm_module" => {
                call.model
                    .wasm_module
                    .as_mut()
                    .ok_or("actual WASM identity required")?
                    .sha256 = other
            }
            "numeric_policy" => {
                call.model.numeric_policy = Binding::changed(&call.model.numeric_policy, &other)?
            }
            "toolchain" => {
                call.model.toolchain = Some(Binding::changed(
                    call.model.toolchain.as_ref().ok_or("missing provenance")?,
                    &other,
                )?);
            }
            _ => {
                call.model
                    .dependency_inventory
                    .as_mut()
                    .ok_or("missing provenance")?
                    .sha256 = other;
            }
        }
        let input = bundle::encode(&serde_json::to_vec(&call)?, &frame.artifacts)?;
        save(
            dir,
            &mut cases,
            &format!("mismatch-{field}"),
            1,
            input,
            &identity,
            5,
        )?;
    }
    let mut stale: example::Snapshots = wire::decode(&both)?;
    stale.snapshots[0].value = 999;
    let input = support::input(
        &identity,
        Op::Validate,
        state,
        None,
        Some(&serde_json::to_vec(&stale)?),
    )?;
    save(dir, &mut cases, "stale-snapshot", 1, input, &identity, 1)?;
    let frame = bundle::decode(&validate)?;
    let mut changed = frame.artifacts.clone();
    changed[0].1 = b"{}";
    save(
        dir,
        &mut cases,
        "changed-artifact",
        1,
        bundle::encode(frame.metadata, &changed)?,
        &identity,
        1,
    )?;
    save(
        dir,
        &mut cases,
        "missing-artifact",
        1,
        bundle::encode(frame.metadata, &frame.artifacts[1..])?,
        &identity,
        1,
    )?;
    save(dir, &mut cases, "empty-input", 1, Vec::new(), &identity, 1)?;
    save(
        dir,
        &mut cases,
        "length-overflow",
        1,
        u32::MAX.to_le_bytes().to_vec(),
        &identity,
        3,
    )?;
    let text = std::str::from_utf8(frame.metadata)?;
    let duplicate = format!("{{\"f\\u006frmat\":\"regen.model-call/1\",{}", &text[1..]);
    save(
        dir,
        &mut cases,
        "duplicate-decoded-metadata-field",
        1,
        bundle::encode(duplicate.as_bytes(), &frame.artifacts)?,
        &identity,
        1,
    )?;
    let unknown = format!("{{\"unknown\":true,{}", &text[1..]);
    save(
        dir,
        &mut cases,
        "unknown-metadata-field",
        1,
        bundle::encode(unknown.as_bytes(), &frame.artifacts)?,
        &identity,
        1,
    )?;
    let mut missing: serde_json::Value = serde_json::from_slice(frame.metadata)?;
    assert_eq!(
        missing
            .as_object_mut()
            .ok_or("object metadata")?
            .remove("command"),
        Some(serde_json::Value::Null)
    );
    save(
        dir,
        &mut cases,
        "missing-required-nullable",
        1,
        bundle::encode(&serde_json::to_vec(&missing)?, &frame.artifacts)?,
        &identity,
        1,
    )?;
    let mut trailing = validate;
    trailing.push(0);
    save(dir, &mut cases, "trailing-bytes", 1, trailing, &identity, 1)?;
    fs::write(dir.join("cases.json"), serde_json::to_vec_pretty(&cases)?)?;
    Ok(())
}
struct Binding;
impl Binding {
    fn changed(
        b: &regen_core::BindingStorage,
        digest: &str,
    ) -> regen_core::Result<regen_core::BindingStorage> {
        regen_core::BindingStorage::new(b.id(), b.version(), digest)
    }
}
