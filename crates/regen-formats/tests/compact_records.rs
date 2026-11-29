// SPDX-License-Identifier: Apache-2.0
//! The compact record carriers against their fixtures (`regen-core/contracts/fixtures/compact`): the four
//! records one compact conversion of `examples/transformations/inputs/toml-compatible.json` to TOML wrote, and
//! the per-unit records they stand for. A fixture is never rewritten to make this pass: the per-unit fixtures
//! are what `expand_*` must write from the compact ones, byte for byte.
#![cfg(feature = "json")]
use regen_core::contracts::{Limits, Universe};
use regen_formats::records::{self, Tables};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../regen-core/contracts/fixtures/compact/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap_or_else(|error| panic!("{name}: {error}"))
}
fn limits() -> Limits {
    Limits::bounded()
}

#[test]
fn the_compact_fixtures_expand_to_the_per_unit_fixtures_byte_for_byte() {
    let (source, output, limits) = (
        fixture("example.source-units.json"),
        fixture("example.output-units.json"),
        limits(),
    );
    let tables = Tables::parse(&source, &output, &limits).unwrap();
    assert_eq!(
        (tables.source.owner().id(), tables.output.owner().id()),
        ("input", "result")
    );
    for (compact, per_unit, expand) in [
        (
            "example.dispositions.json",
            "example.dispositions.per-unit.json",
            records::expand_dispositions
                as fn(
                    &[u8],
                    &Tables<'_>,
                    &Limits,
                    &mut dyn std::io::Write,
                ) -> regen_core::Result<()>,
        ),
        (
            "example.provenance.json",
            "example.provenance.per-unit.json",
            records::expand_provenance,
        ),
    ] {
        let (compact, mut expanded) = (fixture(compact), Vec::new());
        assert!(records::is_compact(&compact) && !records::is_compact(&fixture(per_unit)));
        expand(&compact, &tables, &limits, &mut expanded).unwrap();
        assert!(expanded == fixture(per_unit), "{per_unit}");
    }
    // A unit table expands to the `UnitRef[]` an extractor reports, each identity recomputed.
    let mut units = Vec::new();
    records::expand_units(&tables.source, &mut units).unwrap();
    let units: Vec<serde_json::Value> = serde_json::from_slice(&units).unwrap();
    assert_eq!(units.len(), tables.source.len());
    let stated: Vec<serde_json::Value> =
        serde_json::from_slice(&fixture("example.dispositions.per-unit.json")).unwrap();
    for (unit, record) in units.iter().zip(&stated) {
        assert_eq!(unit, &record["unit"]);
    }
}
#[test]
fn either_form_reads_as_the_same_rows() {
    let (source, output, limits) = (
        fixture("example.source-units.json"),
        fixture("example.output-units.json"),
        limits(),
    );
    let tables = Tables::parse(&source, &output, &limits).unwrap();
    let rows = |bytes: &[u8], tables: Option<&Tables<'_>>| {
        let mut rows = Vec::new();
        let count = records::dispositions(bytes, tables, &limits, |row| {
            rows.push(row);
            Ok(())
        })
        .unwrap();
        assert_eq!(count as usize, rows.len());
        rows
    };
    let (compact, per_unit) = (
        rows(&fixture("example.dispositions.json"), Some(&tables)),
        rows(&fixture("example.dispositions.per-unit.json"), None),
    );
    assert!(
        compact == per_unit
            && compact.len() == tables.source.len()
            && compact
                .iter()
                .any(|row| row.unit.universe == Universe::TypedValues && row.outputs.len() == 1)
    );
    let edges = |bytes: &[u8], tables: Option<&Tables<'_>>| {
        let mut universes = Vec::new();
        let implementation = records::provenance(bytes, tables, &limits, |universe| {
            universes.push(universe);
            Ok(())
        })
        .unwrap();
        (universes, implementation)
    };
    let (compact, per_unit) = (
        edges(&fixture("example.provenance.json"), Some(&tables)),
        edges(&fixture("example.provenance.per-unit.json"), None),
    );
    assert!(
        compact == per_unit
            && compact.1.is_some_and(|implementation| implementation
                .adapter_id
                .starts_with("regen-formats-"))
            && compact.0.len() > 4
    );
}
#[test]
fn a_compact_record_is_read_only_with_the_tables_it_names() {
    let (source, output, limits) = (
        fixture("example.source-units.json"),
        fixture("example.output-units.json"),
        limits(),
    );
    let (dispositions, provenance) = (
        fixture("example.dispositions.json"),
        fixture("example.provenance.json"),
    );
    let refused =
        |result: regen_core::Result<()>| assert_eq!(result.unwrap_err().code, "compact_record");
    let expand = |dispositions: &[u8], source: &[u8], output: &[u8]| {
        Tables::parse(source, output, &limits).and_then(|tables| {
            records::expand_dispositions(dispositions, &tables, &limits, &mut Vec::new())
        })
    };
    expand(&dispositions, &source, &output).unwrap();
    // Without its tables, and with the tables of another artifact.
    refused(records::dispositions(&dispositions, None, &limits, |_| Ok(())).map(|_| ()));
    refused(records::provenance(&provenance, None, &limits, |_| Ok(())).map(|_| ()));
    refused(expand(&dispositions, &output, &source));
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
    // A table whose owner has other bytes is not the table the record names.
    let digest = serde_json::from_slice::<Vec<serde_json::Value>>(&source).unwrap()[1]["sha256"]
        .as_str()
        .unwrap()
        .to_owned();
    refused(expand(
        &dispositions,
        text(&source)
            .replacen(&digest, &"0".repeat(64), 1)
            .as_bytes(),
        &output,
    ));
    // A reference outside the table, a reason outside the dictionary, a marker of another carrier.
    let mut rows: Vec<serde_json::Value> = serde_json::from_slice(&dispositions).unwrap();
    let last = rows.len() - 1;
    rows[last][0] = serde_json::json!(format!("0/3/{}", 1_000_000));
    refused(expand(
        &serde_json::to_vec(&rows).unwrap(),
        &source,
        &output,
    ));
    let mut rows: Vec<serde_json::Value> = serde_json::from_slice(&dispositions).unwrap();
    rows[last][4] = serde_json::json!(4000);
    refused(expand(
        &serde_json::to_vec(&rows).unwrap(),
        &source,
        &output,
    ));
    refused(expand(
        text(&dispositions)
            .replacen(
                "regen.dispositions.compact/2",
                "regen.dispositions.compact/3",
                1,
            )
            .as_bytes(),
        &source,
        &output,
    ));
    refused(Tables::parse(&dispositions, &output, &limits).map(|_| ()));
    // A table that is not this build's dense listing is still found by universe and occurrence.
    let mut rows: Vec<serde_json::Value> = serde_json::from_slice(&source).unwrap();
    rows[3..].reverse();
    expand(&dispositions, &serde_json::to_vec(&rows).unwrap(), &output).unwrap();
    assert!(
        records::PER_UNIT_SOURCE_BYTES == 131_072
            && records::compact_by_default(
                regen_formats::Profile::Json,
                regen_formats::Profile::Json,
                131_073
            )
            && !records::compact_by_default(
                regen_formats::Profile::Json,
                regen_formats::Profile::Json,
                131_072
            )
            && !records::compact_by_default(
                regen_formats::Profile::CommonMark,
                regen_formats::Profile::CommonMark,
                1 << 20
            )
    );
}

#[test]
fn every_excluding_rule_has_a_reason_of_its_own_that_begins_with_its_identifier() {
    // A conversion states the rule that excludes a value (`Context::exclude_by`); the record states that rule's
    // reason, in either form, and a measurement attributes the exclusion by equality with it. So the reasons of
    // the excluding rules of every table this build declares are distinct, and each begins with the rule's
    // identifier: the table and the rule's position in it.
    let mut reasons = std::collections::BTreeSet::new();
    let mut excluding = 0;
    for adapter in regen_formats::rules::all() {
        let table = regen_formats::rules::Table::of(adapter);
        for (index, _) in
            table.rules.iter().enumerate().filter(|(_, rule)| {
                matches!(rule.effect, regen_formats::rules::TableEffect::Excluded)
            })
        {
            let reason =
                regen_formats::exclusion_reason(&table.id, &table.source, &table.target, index);
            assert!(
                reason.starts_with(&format!(
                    "rule {}/{}/{}#{index}: ",
                    table.id, table.source, table.target
                )) && reason.chars().count() <= 16_384,
                "{reason}"
            );
            assert!(reasons.insert(reason), "{} rule {index}", table.id);
            excluding += 1;
        }
    }
    assert!(excluding > 0 && reasons.len() == excluding);
    // The general reason of a stated exclusion names no rule, so it is never taken for one.
    assert!(!reasons.iter().any(|reason| !reason.starts_with("rule ")));
}
