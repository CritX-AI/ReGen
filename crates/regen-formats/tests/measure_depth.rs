// SPDX-License-Identifier: Apache-2.0
//! Carried, changed and lost per nesting depth, checked against an independent
//! count. The expectation walks the two documents as `serde_json` values and
//! shares no code with the host's reading: a member name and its value stand
//! one level below their container, a container present at the same pointer
//! on the other side is carried, a name or scalar is carried where the other
//! side holds the same value at the same pointer and changed where it holds
//! another, and anything the other side lacks is lost.
#![cfg(feature = "yaml")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::Profile;
use regen_formats::measure::{self, DepthRow, Pair, PairSide, Reading};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn side<'a>(
    layer: &'a str,
    role: &'a str,
    rank: u64,
    bytes: &'a [u8],
    profile: Profile,
) -> PairSide<'a> {
    PairSide {
        layer,
        artifact: layer,
        label: layer,
        role,
        rank,
        lane: 0,
        media_type: "application/octet-stream",
        bytes,
        reading: Reading::Host(profile),
    }
}
fn rows(source: &[u8], source_profile: Profile, target: &[u8]) -> Vec<DepthRow> {
    let pair = Pair {
        id: "view",
        label: "Project",
        operation: "transform",
        conversion: None,
        source: side("artifact", "source", 0, source, source_profile),
        target: side("view", "target", 1, target, Profile::Json),
        table: None,
        claims: None,
        source_model: None,
        target_model: None,
    };
    measure::by_depth(
        &measure::pair(&pair, &Limits::bounded(), &NeverCancel).expect("the pair is measured"),
    )
}

/// The independent count: (carried, changed, lost) by depth.
fn expected(source: &Value, target: &Value) -> Vec<DepthRow> {
    fn walk(
        source: &Value,
        target: Option<&Value>,
        depth: u64,
        rows: &mut BTreeMap<u64, DepthRow>,
    ) {
        let row = rows.entry(depth).or_insert(DepthRow {
            depth,
            ..DepthRow::default()
        });
        row.elements += 1;
        let container = matches!(source, Value::Object(_) | Value::Array(_));
        match target {
            None => row.lost += 1,
            Some(target) if container => {
                if matches!(
                    (source, target),
                    (Value::Object(_), Value::Object(_)) | (Value::Array(_), Value::Array(_))
                ) {
                    row.carried += 1
                } else {
                    row.changed += 1
                }
            }
            Some(target) if same(source, target) => row.carried += 1,
            Some(_) => row.changed += 1,
        }
        match source {
            Value::Object(members) => {
                for (key, value) in members {
                    let there = target
                        .and_then(Value::as_object)
                        .and_then(|map| map.get(key));
                    let name = rows.entry(depth + 1).or_insert(DepthRow {
                        depth: depth + 1,
                        ..DepthRow::default()
                    });
                    name.elements += 1;
                    if there.is_some() {
                        name.carried += 1
                    } else {
                        name.lost += 1
                    }
                    walk(value, there, depth + 1, rows);
                }
            }
            Value::Array(items) => {
                for (at, value) in items.iter().enumerate() {
                    walk(
                        value,
                        target
                            .and_then(Value::as_array)
                            .and_then(|items| items.get(at)),
                        depth + 1,
                        rows,
                    );
                }
            }
            _ => {}
        }
    }
    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
            _ => a == b,
        }
    }
    let mut rows = BTreeMap::new();
    walk(source, Some(target), 0, &mut rows);
    rows.into_values().collect()
}

#[test]
fn a_projection_that_clips_and_drops_counts_per_depth_like_an_independent_walk() {
    let source = json!({
        "mission": {"id": "example", "risk": "consequential", "owner": {"name": "owner", "roles": ["domain", "release"]}},
        "claims": [{"id": "C-render", "kind": "empirical", "statement": "Each artifact reaches the reviewer as a rendered view."}, {"id": "C-layers", "kind": "empirical"}],
        "count": 3, "frozen": true, "note": null
    });
    // The view shows the mission and the first claim; it clips one statement and drops the owner's roles, the second claim and the note.
    let target = json!({
        "mission": {"id": "example", "risk": "consequential", "owner": {"name": "owner"}},
        "claims": [{"id": "C-render", "kind": "empirical", "statement": "Each artifact reaches the reviewer…"}],
        "count": 3, "frozen": true
    });
    let (source_bytes, target_bytes) = (
        serde_json::to_vec(&source).unwrap(),
        serde_json::to_vec(&target).unwrap(),
    );
    let found = rows(&source_bytes, Profile::Json, &target_bytes);
    assert_eq!(found, expected(&source, &target));
    // By hand: depth 3 holds the owner's two members and both claims' members (14 values); the roles, the second claim's members and the clipped statement's value are what it does not carry.
    let depth = |d: u64| found.iter().find(|row| row.depth == d).copied().unwrap();
    assert_eq!(
        (depth(0).carried, depth(0).changed, depth(0).lost),
        (1, 0, 0)
    );
    assert_eq!((depth(1).elements, depth(1).lost), (10, 2));
    assert_eq!(
        (
            depth(3).elements,
            depth(3).carried,
            depth(3).changed,
            depth(3).lost
        ),
        (14, 7, 1, 6)
    );
    assert!(
        found
            .iter()
            .all(|row| row.elements == row.carried + row.changed + row.lost)
    );
}

#[test]
fn a_yaml_artifact_against_its_json_view_counts_like_the_walk() {
    let source = b"case:\n  id: G1\n  statement: The route is release-grade\n  links:\n    - S1\n    - C1\nrevision: 3\n";
    let parsed: Value = json!({"case": {"id": "G1", "statement": "The route is release-grade", "links": ["S1", "C1"]}, "revision": 3});
    let target =
        json!({"case": {"id": "G1", "statement": "The route is…", "links": ["S1"]}, "revision": 4});
    let found = rows(source, Profile::Yaml, &serde_json::to_vec(&target).unwrap());
    assert_eq!(found, expected(&parsed, &target));
    assert_eq!(found.iter().map(|row| row.elements).sum::<u64>(), 13);
}

#[test]
fn an_identical_view_carries_every_depth_and_an_empty_one_loses_all_but_the_root() {
    let source = json!({"a": {"b": {"c": [1, 2, {"d": "e"}]}}});
    let bytes = serde_json::to_vec(&source).unwrap();
    let found = rows(&bytes, Profile::Json, &bytes);
    assert_eq!(found.len(), 6);
    assert!(
        found
            .iter()
            .all(|row| row.carried == row.elements && row.changed == 0 && row.lost == 0)
    );
    let empty = rows(&bytes, Profile::Json, b"{}");
    assert_eq!(empty, expected(&source, &json!({})));
    assert_eq!(
        (
            empty[0].carried,
            empty.iter().skip(1).map(|row| row.lost).sum::<u64>()
        ),
        (1, empty.iter().skip(1).map(|row| row.elements).sum::<u64>())
    );
}
