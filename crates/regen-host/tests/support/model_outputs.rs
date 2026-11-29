// SPDX-License-Identifier: Apache-2.0
use super::{prepared, support};
use regen_core::{Cancellation, NeverCancel};
use regen_host::{
    Issuer, Limits,
    backend::Memory,
    model,
    time::{Budget, SystemClock},
};
use regen_state::{example, wire};

#[test]
fn project_and_operand_snapshots_are_read_only_and_retain_exact_prior() {
    let prepared = prepared();
    let issuer = Issuer {
        boot: "model-read-boot".into(),
        generation: "model-read-process".into(),
    };
    let auth = support::LocalAuthority::new(issuer.clone());
    let clock = SystemClock::default();
    prepared
        .with_host(
            Memory::default(),
            &auth,
            &clock,
            issuer,
            Limits::default(),
            |host| {
                let bytes = regen_state::metadata_json(&example::State::default()).unwrap();
                let head = host
                    .initialize(
                        regen_host::Initialization {
                            workspace: "workspace",
                            epoch: "epoch",
                            lineage: "lineage",
                            model: prepared.identity.clone(),
                            media_type: "application/json",
                            state: &bytes,
                            sync_profile: support::binding("sync", b"memory"),
                        },
                        &NeverCancel,
                    )
                    .unwrap();
                let state =
                    model::document("read-state", &prepared.identity.state_schema, &bytes).unwrap();
                let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
                let project = host
                    .models
                    .project(&prepared.identity, (&state, &bytes), &host.limits, &budget)
                    .unwrap();
                assert_eq!(project.document.schema, prepared.identity.projection_schema);
                project.document.artifact.verify(&project.bytes).unwrap();
                let capture = br#"{"kind":"capture","id":"first","channel":0}"#;
                let command =
                    model::document("capture-first", &prepared.identity.command_schema, capture)
                        .unwrap();
                let first = host
                    .models
                    .snapshot(
                        &prepared.identity,
                        (&state, &bytes),
                        (&command, capture),
                        None,
                        &host.limits,
                        &budget,
                    )
                    .unwrap();
                let first_value: example::Snapshots = wire::decode(&first.bytes).unwrap();
                assert_eq!(first_value.snapshots.len(), 1);
                assert_eq!(first_value.snapshots[0].id, "first");
                assert_eq!(
                    first_value.snapshots[0].selection,
                    example::Selection::Preview
                );
                let second_capture = br#"{"kind":"capture","id":"second","channel":1}"#;
                let second_command = model::document(
                    "capture-second",
                    &prepared.identity.command_schema,
                    second_capture,
                )
                .unwrap();
                let alias = host
                    .models
                    .snapshot(
                        &prepared.identity,
                        (&state, &bytes),
                        (&second_command, second_capture),
                        Some((&first.document, &first.bytes)),
                        &host.limits,
                        &budget,
                    )
                    .err()
                    .unwrap();
                assert_eq!(alias.code, "output_alias");
                let prior_first = model::document(
                    "prior-first",
                    &prepared.identity.snapshot_schema,
                    &first.bytes,
                )
                .unwrap();
                let second = host
                    .models
                    .snapshot(
                        &prepared.identity,
                        (&state, &bytes),
                        (&second_command, second_capture),
                        Some((&prior_first, &first.bytes)),
                        &host.limits,
                        &budget,
                    )
                    .unwrap();
                let second_value: example::Snapshots = wire::decode(&second.bytes).unwrap();
                assert_eq!(second_value.snapshots.len(), 2);
                assert_eq!(second_value.revision, first_value.revision + 1);
                let select = br#"{"kind":"select","id":"first"}"#;
                let select_command =
                    model::document("select-first", &prepared.identity.command_schema, select)
                        .unwrap();
                let prior_second = model::document(
                    "prior-second",
                    &prepared.identity.snapshot_schema,
                    &second.bytes,
                )
                .unwrap();
                let selected = host
                    .models
                    .snapshot(
                        &prepared.identity,
                        (&state, &bytes),
                        (&select_command, select),
                        Some((&prior_second, &second.bytes)),
                        &host.limits,
                        &budget,
                    )
                    .unwrap();
                let prior_selected = model::document(
                    "prior-selected",
                    &prepared.identity.snapshot_schema,
                    &selected.bytes,
                )
                .unwrap();
                let retained = host
                    .models
                    .snapshot(
                        &prepared.identity,
                        (&state, &bytes),
                        (&select_command, select),
                        Some((&prior_selected, &selected.bytes)),
                        &host.limits,
                        &budget,
                    )
                    .unwrap();
                assert_eq!(retained.bytes, selected.bytes);
                assert!(
                    retained
                        .document
                        .artifact
                        .with_view(|a| prior_selected.artifact.matches(a))
                );
                assert_eq!(
                    host.read("workspace", Some(&head), &NeverCancel)
                        .unwrap()
                        .envelope
                        .head,
                    head
                );
                assert_eq!(
                    bytes,
                    regen_state::metadata_json(&example::State::default()).unwrap()
                );
            },
        )
        .unwrap();
}

#[test]
fn observed_reads_reject_wrong_schema_bytes_identity_limits_and_cancellation() {
    let prepared = prepared();
    let issuer = Issuer {
        boot: "model-read-boot".into(),
        generation: "model-read-process".into(),
    };
    let auth = support::LocalAuthority::new(issuer.clone());
    let clock = SystemClock::default();
    prepared
        .with_host(
            Memory::default(),
            &auth,
            &clock,
            issuer,
            Limits::default(),
            |host| {
                let bytes = regen_state::metadata_json(&example::State::default()).unwrap();
                let state =
                    model::document("read-state", &prepared.identity.state_schema, &bytes).unwrap();
                let capture = br#"{"kind":"capture","id":"first","channel":0}"#;
                let command =
                    model::document("capture-first", &prepared.identity.command_schema, capture)
                        .unwrap();
                let budget = Budget::new(&clock, &NeverCancel, 5000, 2000).unwrap();
                let first = host
                    .models
                    .snapshot(
                        &prepared.identity,
                        (&state, &bytes),
                        (&command, capture),
                        None,
                        &host.limits,
                        &budget,
                    )
                    .unwrap();
                let mut wrong_prior = first.document.clone();
                wrong_prior.schema = prepared.identity.state_schema.clone();
                assert!(
                    host.models
                        .snapshot(
                            &prepared.identity,
                            (&state, &bytes),
                            (&command, capture),
                            Some((&wrong_prior, &first.bytes)),
                            &host.limits,
                            &budget
                        )
                        .is_err()
                );
                let mut changed = first.bytes.clone();
                changed.push(b' ');
                assert!(
                    host.models
                        .snapshot(
                            &prepared.identity,
                            (&state, &bytes),
                            (&command, capture),
                            Some((&first.document, &changed)),
                            &host.limits,
                            &budget
                        )
                        .is_err()
                );
                let wrong_command =
                    model::document("wrong-command", &prepared.identity.snapshot_schema, capture)
                        .unwrap();
                assert!(
                    host.models
                        .snapshot(
                            &prepared.identity,
                            (&state, &bytes),
                            (&wrong_command, capture),
                            None,
                            &host.limits,
                            &budget
                        )
                        .is_err()
                );
                let invalid = br#"{"kind":"set","channel":0,"value":1}"#;
                let invalid_command =
                    model::document("not-a-snapshot", &prepared.identity.command_schema, invalid)
                        .unwrap();
                assert!(
                    host.models
                        .snapshot(
                            &prepared.identity,
                            (&state, &bytes),
                            (&invalid_command, invalid),
                            None,
                            &host.limits,
                            &budget
                        )
                        .is_err()
                );
                let mut wrong_model = prepared.identity.clone();
                wrong_model.source = wire::BytesIdentity::capture(b"other observed source");
                assert!(
                    host.models
                        .project(&wrong_model, (&state, &bytes), &host.limits, &budget)
                        .is_err()
                );
                let tiny = Limits {
                    projection_bytes: 1,
                    ..Limits::default()
                };
                assert!(
                    host.models
                        .project(&prepared.identity, (&state, &bytes), &tiny, &budget)
                        .is_err()
                );
                let tiny = Limits {
                    snapshot_bytes: 1,
                    ..Limits::default()
                };
                assert!(
                    host.models
                        .snapshot(
                            &prepared.identity,
                            (&state, &bytes),
                            (&command, capture),
                            None,
                            &tiny,
                            &budget
                        )
                        .is_err()
                );
                struct Cancelled;
                impl Cancellation for Cancelled {
                    fn is_cancelled(&self) -> bool {
                        true
                    }
                }
                let cancelled = Budget::new(&clock, &Cancelled, 5000, 2000).unwrap();
                assert!(
                    host.models
                        .project(
                            &prepared.identity,
                            (&state, &bytes),
                            &host.limits,
                            &cancelled
                        )
                        .is_err()
                );
                let expired = Budget::new(&clock, &NeverCancel, 0, 0).unwrap();
                assert!(
                    host.models
                        .project(&prepared.identity, (&state, &bytes), &host.limits, &expired)
                        .is_err()
                );
            },
        )
        .unwrap();
}
