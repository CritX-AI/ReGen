// SPDX-License-Identifier: Apache-2.0
//! Reference comparisons on the library samples and unit tests for the comparison functions.
#![cfg(feature = "reqif")]
#[path = "common/engine.rs"]
mod engine;
#[path = "common/reqif_engines.rs"]
mod suite;
use serde_json::Value;
use std::collections::BTreeMap;
use suite::{check_items, compare_attributes};

#[test]
#[should_panic(expected = "reference engine failed")]
fn an_unavailable_reader_is_not_a_specimen_refusal() {
    let _ = engine::verdict("reqif", Some(1), "not prepared");
}

#[test]
#[should_panic(expected = "missing: items")]
fn a_missing_counterpart_fails() {
    check_items(
        "missing",
        &serde_json::json!({}),
        &serde_json::json!({"items":{"extra":{}}}),
    );
}

#[test]
fn an_attribute_requires_a_counterpart_in_both_directions() {
    let empty = serde_json::json!({});
    let item = serde_json::json!({"attributes": {"status": ["chosen"]}});
    let held = BTreeMap::from([("status".to_owned(), vec![Value::from("chosen")])]);
    let compare = |item: &Value, values| {
        compare_attributes(item, &empty, values, |_, _, _| unreachable!()).differences
    };
    assert_eq!(compare(&item, held.clone()), Vec::<String>::new());
    assert_eq!(compare(&item, BTreeMap::new()).len(), 1);
    assert_eq!(compare(&empty, held).len(), 1);
}

#[test]
fn a_singleton_must_match_its_scalar() {
    for values in [vec!["mutated"], vec!["chosen", "extra"]] {
        let item = serde_json::json!({"attributes": {"status": values}});
        let held = BTreeMap::from([("status".to_owned(), vec![Value::from("chosen")])]);
        let result = compare_attributes(
            &item,
            &serde_json::json!({}),
            held,
            |_, _, _| unreachable!(),
        );
        assert_eq!(result.differences.len(), 1);
    }
}
