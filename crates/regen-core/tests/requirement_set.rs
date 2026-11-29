// SPDX-License-Identifier: Apache-2.0
#[path = "support/measure_check.rs"]
mod check;
use regen_core::requirement_set::*;
use serde_json::{Value, json};
const GOLD: &[u8] = include_bytes!("../contracts/fixtures/requirement-set.json");
#[test]
fn golden_schema_and_reader() {
    let schema: Value = serde_json::from_slice(SCHEMA).unwrap();
    check::schema_loads(&schema).unwrap();
    let positive: Value = serde_json::from_slice(GOLD).unwrap();
    check::conforms(&schema, &positive).unwrap();
    let set = RequirementSet::decode(GOLD, GOLD.len()).unwrap();
    assert_eq!(set.canonical_bytes().unwrap(), GOLD);
    assert!(
        selected([&set, &set])
            .unwrap_err()
            .message
            .contains("duplicate selected requirement ID REQ-LOCK-1")
    );
    for (key, v) in [
        ("domain", Value::Null),
        ("id", json!("REQ-X-0")),
        ("strength", json!(5)),
        ("unexpected", json!(1)),
    ] {
        let mut bad = positive.clone();
        bad["requirements"][0][key] = v;
        assert!(check::conforms(&schema, &bad).is_err());
        assert!(RequirementSet::decode(&serde_json::to_vec(&bad).unwrap(), 4096).is_err());
    }
}
#[test]
fn follow_declared_tags() {
    let set = RequirementSet::decode(GOLD, 4096).unwrap();
    let source = Bytes::bind("lock.rs", b"//! Implements: REQ-LOCK-1");
    let check = Bytes::bind("test.rs", b"/// Verifies: REQ-LOCK-1");
    let module = |docs| Item::Module {
        path: "lock",
        inner_docs: docs,
        source: &source,
    };
    let test = |docs| Item::Check {
        path: "test",
        docs,
        source: &check,
    };
    let path = |items| set.path("REQ-LOCK-1", items).unwrap();
    assert_eq!(
        path([
            module("/// Implements: REQ-LOCK-1\n//! Verifies: REQ-LOCK-1"),
            test("/// Implements: REQ-LOCK-1")
        ])
        .missing,
        [Link::Implements, Link::Verifies]
    );
    let complete = path([
        module("//! Implements: REQ-LOCK-1"),
        test("/// Verifies: REQ-LOCK-1"),
    ]);
    assert!(complete.missing.is_empty());
    assert_eq!(complete.implements[0].path, "lock");
    assert_eq!(complete.implements[0].source, &source);
    assert_eq!(complete.verifies[0].source, &check);
    let inner = set
        .path("REQ-LOCK-1", [test("//! Verifies: REQ-LOCK-1")])
        .unwrap();
    assert_eq!(
        serde_json::to_value(inner).unwrap(),
        json!({
            "implements": [], "verifies": [{"path":"test","source":check}], "missing":["implements"]
        })
    );
    assert!(set.path("REQ-UNKNOWN-1", []).is_err());
}

#[test]
fn scoped_fixture_and_wire_binding_rules() {
    let schema: Value = serde_json::from_slice(SCHEMA).unwrap();
    let accepted = include_bytes!("../contracts/fixtures/requirement-set-scoped.json");
    let rejected = include_bytes!("../contracts/fixtures/requirement-set-invalid-key.json");
    let good: Value = serde_json::from_slice(accepted).unwrap();
    let agrees = |record: &Value, valid| {
        assert_eq!(check::conforms(&schema, record).is_ok(), valid, "{record}");
        assert_eq!(
            RequirementSet::decode(&serde_json::to_vec(record).unwrap(), 4096).is_ok(),
            valid
        );
    };
    agrees(&good, true);
    for (claims, valid) in [
        (json!([]), false),
        (json!(["strength", "acceptance"]), false),
        (json!(["strength", "strength"]), false),
        (json!(["acceptance"]), true),
        (json!(["strength"]), true),
    ] {
        let mut candidate = good.clone();
        candidate["requirements"][0]["mapped_claims"] = claims;
        agrees(&candidate, valid);
        candidate.as_object_mut().unwrap().remove("mapping");
        agrees(&candidate, false);
    }
    assert_eq!(
        RequirementSet::decode(accepted, 4096)
            .unwrap()
            .canonical_bytes()
            .unwrap(),
        accepted
    );
    agrees(&serde_json::from_slice(rejected).unwrap(), false);
    for (field, value, valid) in [
        ("/mapping/key", "../mapping", false),
        ("/mapping/key", "dir//file", false),
        ("/mapping/key", "spec\u{85}.json", false),
        ("/mapping/key", "CON", true),
        ("/sources/0/sha256", "ABC", false),
        ("/requirements/0/targets/0", "linux x64", false),
        (
            "/requirements/0/property/record/format",
            "other:format/v0",
            true,
        ),
        (
            "/requirements/0/property/record/format",
            "critx.native-test.lab-enrollment/1",
            true,
        ),
        (
            "/requirements/0/property/record/format",
            "critx.name/01",
            false,
        ),
        (
            "/requirements/0/property/record/format",
            "critx.a--b/1",
            false,
        ),
        (
            "/requirements/0/property/record/format",
            "other\u{2000}format",
            false,
        ),
    ] {
        let mut candidate = good.clone();
        *candidate.pointer_mut(field).unwrap() = json!(value);
        agrees(&candidate, valid);
    }
    let mut duplicate = good.clone();
    duplicate["requirements"]
        .as_array_mut()
        .unwrap()
        .push(good["requirements"][0].clone());
    assert!(
        RequirementSet::decode(&serde_json::to_vec(&duplicate).unwrap(), 4096)
            .unwrap_err()
            .message
            .contains("duplicate requirement ID")
    );
}
