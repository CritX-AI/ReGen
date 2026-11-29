// SPDX-License-Identifier: Apache-2.0
//! A record over a reStructuredText side states how many include directives it carries as written and does not
//! expand (`unexpanded_includes:N`): the document is one file of several, and what the included files state is
//! not in it. The record holds to the metrics schema.
#![cfg(feature = "rst")]
#[path = "../../regen-core/tests/support/measure_check.rs"]
mod check;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Profile,
    measure::{self, Pair, PairSide, Reading},
};

fn side<'a>(layer: &'a str, role: &'a str, rank: u64, bytes: &'a [u8]) -> PairSide<'a> {
    PairSide {
        layer,
        artifact: layer,
        label: if rank == 0 { "Input" } else { "Output" },
        role,
        rank,
        lane: 0,
        media_type: "text/x-rst",
        bytes,
        reading: Reading::Host(Profile::Rst),
    }
}
fn caveats(source: &[u8]) -> Vec<String> {
    let pair = Pair {
        id: "same",
        label: "Same",
        operation: "transform",
        conversion: None,
        source: side("input", "source", 0, source),
        target: side("output", "target", 1, source),
        table: None,
        claims: None,
        source_model: None,
        target_model: None,
    };
    let record = serde_json::to_value(
        &measure::pair(&pair, &Limits::bounded(), &NeverCancel)
            .unwrap()
            .record,
    )
    .unwrap();
    check::conforms(
        &serde_json::from_slice(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES).unwrap(),
        &record,
    )
    .unwrap();
    record["caveats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|caveat| caveat.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_record_counts_the_include_directives_it_carries_unexpanded() {
    // Two includes at the top level and one in a list item: each is a carried unit of its own.
    let source = b".. include:: shared/header.rst\n\nText.\n\n- .. include:: shared/item.rst\n\n.. INCLUDE:: shared/footer.rst\n   :end-before: cut\n";
    assert!(
        caveats(source).contains(&"unexpanded_includes:3".to_owned()),
        "{:?}",
        caveats(source)
    );
    // A comment that names an include and a literal block that shows one are no directives.
    let none = b".. include this later\n\nShown::\n\n   .. include:: x.rst\n";
    assert!(
        caveats(none)
            .iter()
            .all(|caveat| !caveat.starts_with("unexpanded_includes")),
        "{:?}",
        caveats(none)
    );
}
