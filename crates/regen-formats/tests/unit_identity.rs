// SPDX-License-Identifier: Apache-2.0
use regen_core::{
    NeverCancel,
    contracts::{Limits, Universe},
};
use regen_formats::source::Inventory;
use std::ops::Range;

fn identity(bytes: &[u8], universe: Universe, span: Option<Range<usize>>, path: &[&str]) -> String {
    let mut identity = String::new();
    let limits = Limits::bounded();
    let mut inventory = Inventory::new("input", bytes, &limits, &NeverCancel, |unit| {
        identity = unit.id.0.to_owned();
        Ok(())
    })
    .unwrap();
    inventory.emit(universe, span, path).unwrap();
    drop(inventory);
    identity
}

#[test]
fn source_units_bind_locations_and_paths_not_only_emission_order() {
    let first = identity(b"[]", Universe::Syntax, Some(0..1), &["array", "open"]);
    assert_eq!(
        first,
        identity(b"[]", Universe::Syntax, Some(0..1), &["array", "open"])
    );
    assert_ne!(
        first,
        identity(b"[]", Universe::Syntax, Some(1..2), &["array", "open"])
    );
    assert_ne!(
        first,
        identity(b"[]", Universe::Syntax, Some(0..1), &["array", "close"])
    );
    assert_ne!(
        first,
        identity(b"[]", Universe::Syntax, None, &["array", "open"])
    );
    assert_ne!(
        first,
        identity(b"[]", Universe::TypedValues, Some(0..1), &["array", "open"])
    );
    assert_ne!(
        first,
        identity(b"{}", Universe::Syntax, Some(0..1), &["array", "open"])
    );
}

#[test]
fn path_components_are_length_framed() {
    assert_ne!(
        identity(b"[]", Universe::Syntax, None, &["ab", "c"]),
        identity(b"[]", Universe::Syntax, None, &["a", "bc"])
    );
    assert_ne!(
        identity(b"[]", Universe::Syntax, None, &[]),
        identity(b"[]", Universe::Syntax, None, &[""])
    );
}
