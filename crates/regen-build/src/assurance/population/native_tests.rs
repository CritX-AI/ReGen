// SPDX-License-Identifier: Apache-2.0
//! Assertion semantics over retained finite trace fixtures, not OS qualification.
use super::*;
use regen_core::{BorrowedReader, NeverCancel};
fn artifact(id: &str, role: &str, bytes: &[u8]) -> ArtifactStorage {
    ArtifactStorage::capture(
        id,
        role,
        "application/octet-stream",
        BindingStorage::new(
            "urn:regen:contract:common:1",
            "1.0.0",
            crate::COMMON_SCHEMA_SHA256,
        )
        .unwrap(),
        bytes,
    )
    .unwrap()
}
fn check(
    value: NativeValue,
    assertions: &[NativeAssertion],
    alter: impl FnOnce(&mut NativeAttempt),
) -> Result<Verdict> {
    let limits = Limits::bounded();
    let store = crate::PayloadStore::memory();
    let trace_bytes = crate::bounded_json(&value, limits.control_bytes)?;
    let trace = artifact("trace", "native-trace", &trace_bytes);
    let runtime = artifact("runtime", "test-runtime", b"finite matcher fixture runtime");
    let request = artifact(
        "request",
        "native-request",
        b"finite trace assertion request",
    );
    let observer = artifact(
        "observer",
        "native-observer",
        b"finite trace fixture observer identity",
    );
    let primary = artifact("a", "primary", b"false");
    let support = artifact("b", "support", b"false");
    let mut reader = BorrowedReader::default();
    for (binding, bytes) in [
        (&trace, trace_bytes.as_slice()),
        (&runtime, b"finite matcher fixture runtime".as_slice()),
        (&primary, b"false".as_slice()),
        (&support, b"false".as_slice()),
    ] {
        reader.insert(binding, bytes)?;
    }
    let mut evidence = Vec::new();
    for (binding, occurrence) in [
        (&trace, "trace"),
        (&runtime, "runtime"),
        (&primary, "primary"),
        (&support, "support"),
    ] {
        evidence.push(NativeEvidence::capture(
            "capture",
            occurrence,
            binding.clone(),
            &reader,
            &store,
            &limits,
            &NeverCancel,
        )?);
    }
    let subjects = vec![primary.clone()];
    let mut attempt = NativeAttempt {
        request: request.clone(),
        request_id: "request".into(),
        observer: observer.clone(),
        subjects: subjects.clone(),
        runtime: runtime.clone(),
        disposition: Some(Disposition::Completed),
        phase: None,
        facts: vec![NativeFact {
            id: "fact".into(),
            source: NativeEvidenceRef {
                stage: "capture".into(),
                occurrence: "trace".into(),
                artifact: trace.clone(),
            },
            value,
        }],
        evidence,
    };
    alter(&mut attempt);
    observer.with_view(|observer| {
        assess(
            &attempt,
            &NativeRequest {
                request: &request,
                request_id: "request",
                subjects: &subjects,
                inputs: &subjects,
                reader: &reader,
            },
            observer,
            assertions,
            &limits,
            &reader,
            &NeverCancel,
        )
    })
}
fn effects(complete: bool, effects: Vec<NativeEffect>) -> NativeValue {
    NativeValue::Effects { complete, effects }
}
#[test]
fn complete_negative_trace_is_not_missing_or_truncated_and_contradictions_dominate() {
    let assertion = [NativeAssertion::ForbiddenEffects {
        fact: "fact".into(),
        forbidden: vec![NativeEffect::Network, NativeEffect::Execute],
    }];
    assert_eq!(
        check(effects(true, vec![]), &assertion, |_| {}).unwrap(),
        Verdict::Pass
    );
    assert_eq!(
        check(effects(false, vec![]), &assertion, |_| {}).unwrap(),
        Verdict::Unknown
    );
    assert_eq!(
        check(effects(true, vec![]), &assertion, |a| a.facts.clear()).unwrap(),
        Verdict::Unknown
    );
    assert_eq!(
        check(
            effects(false, vec![NativeEffect::Network]),
            &assertion,
            |_| {}
        )
        .unwrap(),
        Verdict::Fail
    );
    assert_eq!(
        check(effects(true, vec![NativeEffect::Read]), &assertion, |_| {}).unwrap(),
        Verdict::Pass
    );
}
fn events(clock: &str, complete: bool, order: &[(&str, u64)]) -> NativeValue {
    NativeValue::Events {
        clock: clock.into(),
        complete,
        events: order
            .iter()
            .map(|(id, tick)| NativeEvent {
                id: (*id).into(),
                tick: *tick,
            })
            .collect(),
    }
}
#[test]
fn deadlines_require_same_clock_complete_trace_and_actual_event_order() {
    let assertion = [NativeAssertion::EventOrder {
        fact: "fact".into(),
        clock: "monotonic-ns".into(),
        before: "cancel".into(),
        after: "reaped".into(),
        maximum_elapsed: 10,
    }];
    for (clock, complete, order, expected) in [
        (
            "monotonic-ns",
            true,
            vec![("cancel", 100), ("reaped", 110)],
            Verdict::Pass,
        ),
        (
            "monotonic-ns",
            true,
            vec![("cancel", 100), ("reaped", 111)],
            Verdict::Fail,
        ),
        (
            "monotonic-ns",
            false,
            vec![("cancel", 100), ("reaped", 110)],
            Verdict::Unknown,
        ),
        (
            "other-clock",
            true,
            vec![("cancel", 100), ("reaped", 110)],
            Verdict::Fail,
        ),
        (
            "monotonic-ns",
            true,
            vec![("cancel", 100)],
            Verdict::Unknown,
        ),
        (
            "monotonic-ns",
            true,
            vec![("reaped", 100), ("cancel", 100)],
            Verdict::Fail,
        ),
    ] {
        assert_eq!(
            check(events(clock, complete, &order), &assertion, |_| {}).unwrap(),
            expected
        );
    }
    assert!(
        check(
            events("monotonic-ns", true, &[("cancel", 100), ("reaped", 99)]),
            &assertion,
            |_| {}
        )
        .is_err()
    );
    assert!(
        check(
            events("monotonic-ns", true, &[("cancel", 100), ("cancel", 101)]),
            &assertion,
            |_| {}
        )
        .is_err()
    );
}
#[test]
fn typed_integer_boundaries_and_scalar_types_do_not_coerce() {
    let range = [NativeAssertion::IntegerRange {
        fact: "fact".into(),
        minimum: i64::MIN.into(),
        maximum: (i64::MIN + 1).into(),
    }];
    for (value, expected) in [
        (i64::MIN, Verdict::Pass),
        (i64::MIN + 1, Verdict::Pass),
        (i64::MIN + 2, Verdict::Fail),
    ] {
        assert_eq!(
            check(
                NativeValue::Integer {
                    value: value.into()
                },
                &range,
                |_| {}
            )
            .unwrap(),
            expected
        );
    }
    let equal = [NativeAssertion::ValueEquals {
        fact: "fact".into(),
        expected: NativeScalar::Boolean(false),
    }];
    assert_eq!(
        check(
            NativeValue::Scalar {
                value: NativeScalar::Boolean(false)
            },
            &equal,
            |_| {}
        )
        .unwrap(),
        Verdict::Pass
    );
    assert_eq!(
        check(
            NativeValue::Scalar {
                value: NativeScalar::Text("false".into())
            },
            &equal,
            |_| {}
        )
        .unwrap(),
        Verdict::Fail
    );
    assert_eq!(
        check(
            NativeValue::Integer {
                value: NativeInteger::Signed(0)
            },
            &equal,
            |_| {}
        )
        .unwrap(),
        Verdict::Fail
    );
}
#[test]
fn exact_inventory_preserves_roles_order_and_occurrence_not_only_digest() {
    let a = artifact("a", "primary", b"false");
    let b = artifact("b", "support", b"false");
    let assertion = [NativeAssertion::InventoryEquals {
        fact: "fact".into(),
        expected: vec![a.clone(), b.clone()],
    }];
    assert_eq!(
        check(
            NativeValue::Inventory {
                artifacts: vec![a.clone(), b.clone()]
            },
            &assertion,
            |_| {}
        )
        .unwrap(),
        Verdict::Pass
    );
    assert_eq!(
        check(
            NativeValue::Inventory {
                artifacts: vec![b.clone(), a.clone()]
            },
            &assertion,
            |_| {}
        )
        .unwrap(),
        Verdict::Fail
    );
    assert_eq!(
        check(
            NativeValue::Inventory {
                artifacts: vec![a.clone(), a.clone()]
            },
            &assertion,
            |_| {}
        )
        .unwrap(),
        Verdict::Fail
    );
    let wrong_role = artifact("a", "support", b"false");
    let assertion = [NativeAssertion::ArtifactEquals {
        fact: "fact".into(),
        expected: wrong_role,
    }];
    assert_eq!(
        check(NativeValue::Artifact { artifact: a }, &assertion, |_| {}).unwrap(),
        Verdict::Fail
    );
}
#[test]
fn fact_sources_require_exact_stage_occurrence_role_and_owned_payload() {
    let assertion = [NativeAssertion::IntegerRange {
        fact: "fact".into(),
        minimum: NativeInteger::Signed(0),
        maximum: NativeInteger::Signed(1),
    }];
    for fault in ["stage", "occurrence", "payload", "duplicate"] {
        let result = check(
            NativeValue::Integer {
                value: NativeInteger::Signed(1),
            },
            &assertion,
            |a| match fault {
                "stage" => a.facts[0].source.stage = "foreign-stage".into(),
                "occurrence" => a.facts[0].source.occurrence = "foreign-occurrence".into(),
                "payload" => {
                    a.evidence[0].artifact.metadata = artifact("trace", "native-trace", b"changed")
                }
                "duplicate" => a.evidence[1].occurrence = "trace".into(),
                _ => unreachable!(),
            },
        );
        assert!(result.is_err(), "{fault}");
    }
}

#[test]
fn unsigned_wire_maximum_and_mixed_signed_bounds_stay_exact() {
    let maximum = NativeInteger::Unsigned(u64::MAX);
    let range = [NativeAssertion::IntegerRange {
        fact: "fact".into(),
        minimum: NativeInteger::Signed(-1),
        maximum,
    }];
    assert_eq!(
        check(NativeValue::Integer { value: maximum }, &range, |_| {}).unwrap(),
        Verdict::Pass
    );
    let below = [NativeAssertion::IntegerRange {
        fact: "fact".into(),
        minimum: NativeInteger::Signed(0),
        maximum: NativeInteger::Unsigned(u64::MAX - 1),
    }];
    assert_eq!(
        check(NativeValue::Integer { value: maximum }, &below, |_| {}).unwrap(),
        Verdict::Fail
    );
    let positive = [NativeAssertion::IntegerRange {
        fact: "fact".into(),
        minimum: NativeInteger::Unsigned(0),
        maximum,
    }];
    assert_eq!(
        check(
            NativeValue::Integer {
                value: NativeInteger::Signed(-1)
            },
            &positive,
            |_| {}
        )
        .unwrap(),
        Verdict::Fail
    );
    let equal = [NativeAssertion::ValueEquals {
        fact: "fact".into(),
        expected: NativeScalar::Integer(maximum),
    }];
    assert_eq!(
        check(
            NativeValue::Scalar {
                value: NativeScalar::Integer(maximum)
            },
            &equal,
            |_| {}
        )
        .unwrap(),
        Verdict::Pass
    );
    assert_eq!(
        check(
            NativeValue::Scalar {
                value: NativeScalar::Integer(NativeInteger::Unsigned(u64::MAX - 1))
            },
            &equal,
            |_| {}
        )
        .unwrap(),
        Verdict::Fail
    );
    assert_eq!(NativeInteger::Signed(0), NativeInteger::Unsigned(0));
    assert!(NativeInteger::Unsigned(i64::MAX as u64 + 1) > NativeInteger::Signed(i64::MAX));
    let bytes = serde_json::to_vec(&maximum).unwrap();
    assert_eq!(
        serde_json::from_slice::<NativeInteger>(&bytes).unwrap(),
        maximum
    );
    assert!(
        serde_json::from_str::<NativeInteger>(
            r#"{"type":"unsigned","value":18446744073709551616}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<NativeInteger>(r#"{"type":"signed","value":9223372036854775808}"#)
            .is_err()
    );
    assert!(serde_json::from_str::<NativeInteger>(r#"{"type":"unsigned","value":1.0}"#).is_err());
    assert!(
        admit_assertions(
            &[NativeAssertion::IntegerRange {
                fact: "fact".into(),
                minimum: maximum,
                maximum: NativeInteger::Signed(-1)
            }],
            &[],
            &Limits::bounded()
        )
        .is_err()
    );
}
