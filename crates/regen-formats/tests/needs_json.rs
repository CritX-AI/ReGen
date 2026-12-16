// SPDX-License-Identifier: Apache-2.0
//! The needs exchange file (`needs-json-format1`) and its conversions to and from RST with Sphinx-Needs. The reading
//! cases follow *The needs.json exchange contract* (`ub-needs-exchange` 1.1.0) section by section and were written
//! from its text; every expected file was spelled by Python's `json.dumps(sort_keys=True)`, the writer the format is
//! defined by (contract §10), or by hand from the design (4.3, 5.6). The upstream conformance corpus itself is run
//! by `tests/upstream_rst.rs`.
#![cfg(feature = "rst")]
use regen_core::{
    NeverCancel, Result,
    contracts::{Disposition, Limits},
};
use regen_formats::{
    Context, Profile,
    needs_json::{self, NeedsJson},
    requirements::{
        self, kinds,
        tree::{At, Tree},
        view::{Format, View},
    },
    rst::{self, RstNeeds},
    rules::{Adapter, Table, TableEffect},
};
use std::collections::BTreeSet;
use std::path::Path;

fn inputs() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/transformations/inputs/requirements")
}
fn fixture(name: &str) -> Vec<u8> {
    let path = inputs().join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
fn limits() -> Limits {
    Limits::bounded()
}
fn config() -> &'static [u8] {
    static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| fixture("rst/ubproject.toml"))
}
fn context() -> Context<'static> {
    Context {
        needs_configuration: Some(config()),
        ..Context::default()
    }
}
fn bare() -> Context<'static> {
    Context::default()
}
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}
fn ok(result: Result<Vec<u8>>) -> String {
    text(
        result.unwrap_or_else(|error| {
            panic!("{}: {} at {:?}", error.code, error.message, error.offset)
        }),
    )
}
fn code<T>(result: Result<T>) -> (&'static str, Disposition) {
    match result {
        Ok(_) => ("completed", Disposition::Completed),
        Err(error) => (error.code, error.disposition),
    }
}
fn read(source: &str) -> Result<View> {
    NeedsJson::to_view(source.as_bytes(), &bare(), &limits(), &NeverCancel)
}
fn normal(source: &str) -> Result<Vec<u8>> {
    NeedsJson::serialize(source.as_bytes(), &bare(), &limits(), &NeverCancel)
}
fn to_needs(bytes: &[u8]) -> Result<Vec<u8>> {
    needs_json::from_rst_needs(bytes, &context(), &limits(), &NeverCancel)
}
fn to_rst(bytes: &[u8]) -> Result<Vec<u8>> {
    needs_json::to_rst_needs(bytes, &context(), &limits(), &NeverCancel)
}
/// A file with one version `1.0` that holds these records.
fn file(needs: &str) -> String {
    format!(r#"{{"current_version": "1.0", "versions": {{"1.0": {{"needs": {needs}}}}}}}"#)
}
const A: &str = r#"{"A": {"id": "A", "type": "req", "title": "t"}}"#;

#[test]
fn borrowed_json_whitespace_is_charged_once() -> Result<()> {
    let mut limits = limits();
    limits.memory_bytes = 128 * 1024;
    let source = " ".repeat(72 * 1024) + &file(A);
    let view = NeedsJson::to_view(source.as_bytes(), &bare(), &limits, &NeverCancel)?;
    assert_eq!(ids(&view), ["A"]);
    Ok(())
}

#[test]
fn the_envelope_and_the_version_are_read_as_the_contract_states() {
    let cases: Vec<(String, &str)> = vec![
        // §2: the text.
        ("{ not json".to_owned(), "json_syntax"), ("[1, 2]".to_owned(), "needs_json_not_an_object"), ("\"text\"".to_owned(), "needs_json_not_an_object"), (format!("\u{feff}{}", file("{}")), "bom"),
        (r#"{"current_version": "1.0", "versions": {"1.0": {"needs": {"A": NaN}}}}"#.to_owned(), "json_syntax"), (file(r#"{"A": {"id": "A", "type": "req", "title": "t", "x": 1e999}}"#), "needs_json_number"),
        // §2.2 keeps the last of a duplicated key; the profile refuses the file.
        (file(r#"{"A": {"id": "A", "type": "req", "title": "first"}, "A": {"id": "A", "type": "req", "title": "second"}}"#), "duplicate_key"),
        // §3.1: format_version, checked before anything else.
        (format!(r#"{{"format_version": 1, {}"#, &file(A)[1..]), "completed"), (file(A), "completed"), (r#"{"format_version": 2}"#.to_owned(), "needs_json_format_version_unsupported"),
        (r#"{"format_version": "2a1"}"#.to_owned(), "needs_json_format_version_unsupported"), (r#"{"format_version": "2rc1"}"#.to_owned(), "needs_json_format_version_unsupported"),
        (r#"{"format_version": "1b12"}"#.to_owned(), "needs_json_format_version_unsupported"), (r#"{"format_version": 12345678901234567890123}"#.to_owned(), "needs_json_format_version_unsupported"),
        (r#"{"format_version": "1"}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": "2.0"}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": 0}"#.to_owned(), "needs_json_format_version_invalid"),
        (r#"{"format_version": -1}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": 1.0}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": 1e0}"#.to_owned(), "needs_json_format_version_invalid"),
        (r#"{"format_version": true}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": null}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": "2A1"}"#.to_owned(), "needs_json_format_version_invalid"),
        (r#"{"format_version": "02a1"}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": "2a0"}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": "2a"}"#.to_owned(), "needs_json_format_version_invalid"),
        (r#"{"format_version": "2 a1"}"#.to_owned(), "needs_json_format_version_invalid"), (r#"{"format_version": "2c1"}"#.to_owned(), "needs_json_format_version_invalid"),
        // §3.2, §4: versions, the current version, its needs.
        (r#"{"current_version": "1.0"}"#.to_owned(), "needs_json_versions_missing"), (r#"{"current_version": "1.0", "versions": []}"#.to_owned(), "needs_json_versions_missing"),
        (r#"{"versions": {"1.0": {"needs": {}}}}"#.to_owned(), "needs_json_current_version_missing"), (r#"{"current_version": 1, "versions": {"1": {"needs": {}}}}"#.to_owned(), "needs_json_current_version_missing"),
        (r#"{"current_version": "", "versions": {"1.0": {"needs": {}}}}"#.to_owned(), "needs_json_current_version_missing"), (r#"{"current_version": "", "versions": {"": {"needs": {}}}}"#.to_owned(), "completed"),
        (r#"{"current_version": "2.0", "versions": {"1.0": {"needs": {}}}}"#.to_owned(), "needs_json_version_not_found"), (r#"{"current_version": "1.0", "versions": {}}"#.to_owned(), "needs_json_version_not_found"),
        (r#"{"current_version": "1.0", "versions": {"1.0": {}}}"#.to_owned(), "needs_json_needs_missing"), (r#"{"current_version": "1.0", "versions": {"1.0": {"needs": []}}}"#.to_owned(), "needs_json_needs_missing"),
        (r#"{"current_version": "1.0", "versions": {"1.0": "x"}}"#.to_owned(), "needs_json_needs_missing"), (r#"{"current_version": "1.0", "versions": {"0.9": "x", "1.0": {"needs": {}}}, "extra": [1, {"a": null}]}"#.to_owned(), "completed"),
        // §6.1, §6.2, §7.3: what the contract reports and reads past is a refusal.
        (file(r#"{"S": "just a string"}"#), "needs_json_record_not_object"), (file(r#"{"A": {"id": "B", "type": "req", "title": "t"}}"#), "needs_json_id_mismatch"), (file(r#"{"A": {"id": 5, "type": "req", "title": "t"}}"#), "needs_json_id_mismatch"),
        (file(r#"{"A": {"id": null, "type": "req", "title": "t"}}"#), "needs_json_id_mismatch"), (file(r#"{"A": {"type": "req", "title": "t"}}"#), "completed"),
        (r#"{"current_version": "1", "versions": {"1": {"needs": {}, "needs_defaults_removed": true}}}"#.to_owned(), "needs_json_defaults_removed_without_schema"),
        (r#"{"current_version": "1", "versions": {"1": {"needs": {}, "needs_defaults_removed": false}}}"#.to_owned(), "completed"), (r#"{"current_version": "1", "versions": {"1": {"needs": {}, "needs_defaults_removed": true, "needs_schema": null}}}"#.to_owned(), "completed"),
        // The profile's own: a record is an item with a type and a title, its content reStructuredText.
        (file(r#"{"A": {"id": "A", "type": "req"}}"#), "needs_json_record"), (file(r#"{"A": {"id": "A", "title": "t"}}"#), "needs_json_record"), (file(r#"{"A": {"id": "A", "type": 1, "title": "t"}}"#), "needs_json_record"),
        (file(r#"{"A": {"id": "A", "type": "req", "title": "t", "content": 5}}"#), "needs_json_record"), (file(r#"{"A": {"id": "A", "type": "req", "title": "t", "links": [1]}}"#), "needs_json_record"),
        (file(r#"{"A": {"id": "A", "type": "req", "title": "t", "links": ["B[x"]}}"#), "needs_json_record"), (file(r#"{"A": {"id": "A", "type": "req", "title": "t", "links": ["B", "B[x]"]}}"#), "needs_json_record"),
        (file(r##"{"A": {"id": "A", "type": "req", "title": "t", "content": "# Markdown", "doctype": ".md"}}"##), "needs_json_doctype"), (file(r#"{"A": {"id": "A", "type": "req", "title": "t", "content": "", "doctype": ".md"}}"#), "completed"),
        (file(r#"{"A": {"id": "A", "type": "req", "title": "t", "content": "*unterminated"}}"#), "rst_syntax_unsupported"),
    ];
    for (source, expected) in &cases {
        let result = read(source);
        if let Err(error) = &result {
            assert!(
                error.disposition == Disposition::InvalidInput
                    && error
                        .offset
                        .is_some_and(|offset| offset <= source.len() as u64),
                "{source}: {}",
                error.message
            );
        }
        assert_eq!(code(result).0, *expected, "{source}");
    }
    assert_eq!(
        code(NeedsJson::to_view(
            b"\xff",
            &bare(),
            &limits(),
            &NeverCancel
        ))
        .0,
        "utf8"
    );
    // §4.1: a version asked for is read, whatever current_version says, and the file needs none.
    let two = r#"{"versions": {"0.9": {"needs": {"OLD": {"type": "req", "title": "o"}}}, "1.0": {"needs": {"NEW": {"type": "req", "title": "n"}}}}}"#;
    let asked = |version: &str| {
        needs_json::read_version(
            two.as_bytes(),
            Some(version),
            &bare(),
            &limits(),
            &NeverCancel,
        )
        .map(|view| view.items[0].id.value.clone())
    };
    assert_eq!(
        (
            asked("0.9").unwrap().as_str(),
            asked("1.0").unwrap().as_str(),
            asked("2.0").unwrap_err().code
        ),
        ("OLD", "NEW", "needs_json_version_not_found")
    );
}
#[test]
fn records_become_items_links_and_residue() {
    // §7: schema defaults are merged under each record; §6.3: a legacy description is the content where that is absent or false.
    let source = r#"{"current_version": "1.0", "project": "demo", "versions": {"1.0": {"needs_amount": 2, "needs_schema": {"properties": {
        "status": {"default": null, "field_type": "core"}, "tags": {"default": [], "field_type": "core"}, "verifies": {"default": [], "field_type": "links"}, "verifies_back": {"default": [], "field_type": "backlinks"}, "bad": 5}},
      "needs": {"A-1": {"id": "A-1", "type": "req", "title": "First", "description": "Legacy *text*.", "content": "", "status": "open", "cost": 1.50, "count": 3, "flag": true, "tags": ["x", "y"],
          "docname": "index", "lineno": 4, "is_external": false, "sections": ["S"], "parts": {}, "verifies_back": ["T-1"], "parent_needs": [], "mixed": [1, "a"], "deep": {"k": [null]}},
        "T-1": {"type": "test", "title": "", "verifies": ["A-1", "A-2.part[status == 'open']"]}}}}}"#;
    let written: serde_json::Value = serde_json::from_slice(
        &NeedsJson::to_json(source.as_bytes(), &bare(), &limits(), &NeverCancel).unwrap(),
    )
    .unwrap();
    let expected: serde_json::Value = serde_json::from_str(r#"{"needs": {"current_version": "1.0", "project": "demo", "versions": {"1.0": {"needs_amount": 2, "needs_schema": {"properties": {
        "status": {"default": null, "field_type": "core"}, "tags": {"default": [], "field_type": "core"}, "verifies": {"default": [], "field_type": "links"}, "verifies_back": {"default": [], "field_type": "backlinks"}, "bad": 5}}}}},
      "items": {"A-1": {"type": "req", "title": "First", "text": [{"e": "p", "c": ["Legacy ", {"e": "em", "c": ["text"]}, "."]}], "attributes": {"status": "open", "cost": 1.50, "count": 3, "flag": true, "tags": ["x", "y"]},
          "needs": {"docname": "index", "lineno": 4, "is_external": false, "sections": ["S"], "parts": {}, "verifies_back": ["T-1"], "parent_needs": [], "mixed": [1, "a"], "deep": {"k": [null]}, "verifies": []}},
        "T-1": {"type": "test", "title": "", "attributes": {"status": null, "tags": []}, "needs": {"verifies_back": []}}},
      "links": {"verifies": {"T-1": {"A-1": {}, "A-2.part": {"condition": "status == 'open'"}}}}}"#).unwrap();
    assert_eq!(written, expected);
    // The model is what the view holds: every kind of the frozen model has a witness; a carried unit inside a content is the opaque unit.
    let tree = requirements::tree(
        Profile::NeedsJson,
        source.as_bytes(),
        &bare(),
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    let seen: BTreeSet<&str> = tree
        .nodes
        .iter()
        .map(|node| node.kind)
        .chain(["document"])
        .collect();
    let model: BTreeSet<&str> = kinds::NEEDS_JSON.iter().map(|(kind, _)| *kind).collect();
    let content = file(
        r#"{"A": {"type": "req", "title": "t", "content": "See :ref:`x <y>`.\n\n.. a comment", "links": ["B[c]"]}}"#,
    );
    let more: BTreeSet<&str> = requirements::tree(
        Profile::NeedsJson,
        content.as_bytes(),
        &bare(),
        &limits(),
        &NeverCancel,
    )
    .unwrap()
    .nodes
    .iter()
    .map(|node| node.kind)
    .collect();
    assert_eq!(seen.union(&more).copied().collect::<BTreeSet<_>>(), model);
    // Without a schema the link types are those of a supplied configuration, else `links` alone.
    let plain = file(r#"{"T": {"type": "test", "title": "", "verifies": ["A"], "links": ["B"]}}"#);
    let kinds_of = |context: &Context<'_>| {
        NeedsJson::to_view(plain.as_bytes(), context, &limits(), &NeverCancel)
            .unwrap()
            .links
            .iter()
            .map(|link| link.kind.value.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (kinds_of(&bare()), kinds_of(&context())),
        (
            vec!["links".to_owned()],
            vec!["verifies".to_owned(), "links".to_owned()]
        )
    );
}
#[test]
fn each_source_keeps_its_own_naturally_ordered_targets()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let source = file(
        r#"{"Z":{"type":"req","title":"","links":["N10","N2"]},"A":{"type":"req","title":"","links":["N8"]},"B":{"type":"req","title":""}}"#,
    );
    let normalized: serde_json::Value = serde_json::from_slice(&normal(&source)?)?;
    assert_eq!(
        normalized.pointer("/versions/1.0/needs/A/links"),
        Some(&serde_json::json!(["N8"]))
    );
    assert_eq!(
        normalized.pointer("/versions/1.0/needs/Z/links"),
        Some(&serde_json::json!(["N2", "N10"]))
    );
    assert!(normalized.pointer("/versions/1.0/needs/B/links").is_none());
    Ok(())
}

#[test]
fn the_writer_spells_as_the_needs_builder_does() {
    // A file Python spelled is a fixed point, defaults left out as its version says (§7.4).
    let built = text(fixture("rst/built.needs.json"));
    assert_eq!(ok(normal(&built)), built);
    // Any other spelling of a file is written as `json.dumps(sort_keys=True)` writes it: keys sorted, ", " and ": ", non-ASCII escaped,
    // numbers as Python writes them, link lists in natural order.
    let loose = "{\n \"versions\": {\"v\": {\"needs\": {\"B\": {\"type\": \"req\", \"title\": \"\u{e9}/\u{2028}\\\"\\\\\\n\\t\\u0001 \u{1f600}\", \"n\": [1.50, 1E2, 1e16, 1e15, 0.0001, 0.00001, -0, -0.0, 123456789012345678901234567890, 0.1e1, 5e-324, 2.5E-7, 100],\n\
        \"links\": [\"R_10\", \"R_2\", \"r_2\", \"R_02\", \"A1[c]\", \"a0\"], \"id\": \"B\"}, \"A\": {\"title\": \"t\", \"type\": \"req\"}}}},\n \"current_version\": \"v\"}";
    assert_eq!(
        ok(normal(loose)),
        "{\"current_version\": \"v\", \"versions\": {\"v\": {\"needs\": {\"A\": {\"content\": \"\", \"id\": \"A\", \"title\": \"t\", \"type\": \"req\"}, \
        \"B\": {\"content\": \"\", \"id\": \"B\", \"links\": [\"a0\", \"A1[c]\", \"R_02\", \"R_2\", \"r_2\", \"R_10\"], \"n\": [1.5, 100.0, 1e+16, 1000000000000000.0, 0.0001, 1e-05, 0, -0.0, 123456789012345678901234567890, 1.0, 5e-324, 2.5e-07, 100], \
        \"title\": \"\\u00e9/\\u2028\\\"\\\\\\n\\t\\u0001 \\ud83d\\ude00\", \"type\": \"req\"}}}}}"
    );
    // What the writer cannot order or hold is refused, nothing written.
    assert_eq!(
        code(normal(&file(
            r#"{"A": {"type": "req", "title": "t", "links": ["Ä-1", "B-1"]}}"#
        ))),
        (needs_json::LINK_ORDER, Disposition::Unsupported)
    );
    assert_eq!(
        code(normal(&file(
            r#"{"A": {"type": "req", "title": "t", "links": ["Ä-1"]}}"#
        )))
        .0,
        "completed"
    );
    assert_eq!(
        code(normal(
            r#"{"current_version": "2", "versions": {"1": {"needs": {}}, "2": {"needs": {}}}}"#
        )),
        (needs_json::VERSIONS, Disposition::Unsupported)
    );
    assert_eq!(
        code(normal(&file(
            r#"{"A": {"type": "req", "title": "t", "content": "-\n     quoted\n\n  text"}}"#
        ))),
        (rst::CANONICAL_FORM, Disposition::Unsupported)
    );
    // The content is written in the canonical spelling of its text.
    assert!(
        ok(normal(&file(
            r#"{"A": {"type": "req", "title": "t", "content": "One\nparagraph.\n\n* item"}}"#
        )))
        .contains(r#""content": "One paragraph.\n\n- item""#)
    );
    // Values are compared whatever the order of members.
    let (left, right) = (
        file(r#"{"A": {"type": "req", "title": "t", "x": 1}, "B": {"type": "req", "title": "u"}}"#),
        file(r#"{"B": {"title": "u", "type": "req"}, "A": {"x": 1, "title": "t", "type": "req"}}"#),
    );
    assert!(
        regen_formats::measure::laws::values_equal_in(
            Profile::NeedsJson,
            left.as_bytes(),
            right.as_bytes(),
            &bare(),
            &limits(),
            &NeverCancel
        )
        .unwrap()
    );
    assert!(
        !regen_formats::measure::laws::values_equal_in(
            Profile::NeedsJson,
            left.as_bytes(),
            file(A).as_bytes(),
            &bare(),
            &limits(),
            &NeverCancel
        )
        .unwrap()
    );
}
#[test]
fn fixtures_convert_as_authored() {
    for name in ["rst/brake", "rst/trace"] {
        let (exchange, authored) = (
            fixture(&format!("{name}.needs.json")),
            fixture(&format!("{name}.rst")),
        );
        assert_eq!(
            ok(to_needs(&authored)),
            text(exchange.clone()),
            "{name}: the exchange file of the RST fixture"
        );
        // The exchange file is in the builder's spelling: written unchanged.
        assert_eq!(
            ok(NeedsJson::serialize(
                &exchange,
                &context(),
                &limits(),
                &NeverCancel
            )),
            text(exchange),
            "{name}"
        );
    }
    assert_eq!(
        ok(to_rst(&fixture("rst/brake.needs.json"))),
        text(fixture("rst/brake.from-needs.rst"))
    );
    assert_eq!(
        ok(to_rst(&fixture("rst/built.needs.json"))),
        text(fixture("rst/built.from-needs.rst"))
    );
}
/// A need nested in another (`outline-loss`): a record of its own; the content of the other is the text around it, and the nesting does not return.
#[test]
fn a_nested_need_is_a_record_and_its_nesting_ends_with_the_outline() {
    let source = ".. req:: Parent\n   :id: P1\n\n   Before.\n\n   .. spec:: Child\n      :id: P-S1\n\n      Inside.\n\n   After.\n";
    let written = ok(to_needs(source.as_bytes()));
    let file: serde_json::Value = serde_json::from_str(&written).unwrap();
    let needs = &file["versions"][""]["needs"];
    assert_eq!(
        (&needs["P1"]["content"], &needs["P-S1"]["content"]),
        (
            &serde_json::json!("Before.\n\nAfter."),
            &serde_json::json!("Inside.")
        )
    );
    assert!(
        needs["P-S1"].get("parent_needs").is_none()
            && needs["P1"].get("parent_needs_back").is_none(),
        "what a build computes from the nesting is not written"
    );
    // Back: two needs side by side in file order. What returns is every record; the nesting and the place do not.
    assert_eq!(
        ok(to_rst(written.as_bytes())),
        ".. spec:: Child\n   :id: P-S1\n\n   Inside.\n\n.. req:: Parent\n   :id: P1\n\n   Before.\n\n   After.\n"
    );
    // A selection that refuses residue refuses the nesting, at the nested need.
    let strict = Context { loss: Some(br#"{"format":"regen.requirements-loss/1","residue":"refuse","text":"refuse","computed":"refuse"}"#), ..context() };
    let error = needs_json::from_rst_needs(source.as_bytes(), &strict, &limits(), &NeverCancel)
        .unwrap_err();
    assert_eq!(
        (error.code, error.disposition, error.offset),
        (
            needs_json::RESIDUE_REFUSED,
            Disposition::Unsupported,
            Some(source.find("P-S1").unwrap() as u64)
        )
    );
    // A build keeps the nested need in the content of the other as well (observed with the reference engine): into RST that file is refused, at the record.
    let built = written.replace(
        "Before.\\n\\nAfter.",
        "Before.\\n\\n.. spec:: Child\\n   :id: P-S1\\n\\n   Inside.\\n\\nAfter.",
    );
    assert_ne!(built, written);
    let error = to_rst(built.as_bytes()).unwrap_err();
    assert_eq!(
        (error.code, error.disposition),
        ("needs_json_rst_value", Disposition::Unsupported),
        "{}",
        error.message
    );
    assert!(
        error
            .message
            .contains("the content of P1 holds the need directive spec")
            && error
                .offset
                .is_some_and(|offset| offset < built.len() as u64),
        "{}: {:?}",
        error.message,
        error.offset
    );
    // As itself the exchange file keeps that content as written.
    assert_eq!(
        ok(NeedsJson::serialize(
            built.as_bytes(),
            &context(),
            &limits(),
            &NeverCancel
        )),
        built
    );
}
/// What each exchange conversion drops is stated to the run, by the pointer of the source's tree, its named policy and, where a pointer
/// holds a value whose kind has two excluding rows, the row.
#[test]
fn the_exchange_conversions_state_what_they_drop() {
    let stated = |run: &dyn Fn(&Context<'_>) -> Result<Vec<u8>>| {
        let sink = regen_formats::Exclusions::default();
        run(&Context {
            excluded: Some(&sink),
            ..context()
        })
        .unwrap();
        sink.take_stated()
    };
    let row = |table: &Adapter, kind: &str, when: &str| {
        Table::of(table)
            .rules
            .iter()
            .position(|rule| {
                matches!(rule.effect, TableEffect::Excluded)
                    && rule.when == when
                    && rule
                        .source
                        .as_ref()
                        .is_some_and(|path| path.join("/") == kind)
            })
            .unwrap()
    };
    let source = fixture("rst/brake.rst");
    let out =
        stated(&|context| needs_json::from_rst_needs(&source, context, &limits(), &NeverCancel));
    let place = row(
        &needs_json::RST_NEEDS_TO_NEEDS_JSON,
        "rst/text-node",
        "outside needs or a need's place",
    );
    assert_eq!(
        out.iter()
            .map(|(address, (policy, rule))| (address.as_str(), policy.as_str(), *rule))
            .collect::<Vec<_>>(),
        [
            ("/documents", "outline-loss", None),
            ("/documents/0/outline/0/body", "format-residue-loss", None),
            (
                "/documents/0/outline/3/outline/1/opaque",
                "format-residue-loss",
                None
            ),
            ("/items/BRK-R02/text/1", "outline-loss", Some(place))
        ]
    );
    let built = fixture("rst/built.needs.json");
    let back = stated(&|context| to_rst_with(&built, context));
    let untitled = row(
        &needs_json::NEEDS_JSON_TO_RST_NEEDS,
        "needs/title",
        "empty title, written for none",
    );
    // The defaults the schema restores are null values where the field has no default: priority and status of the test.
    assert_eq!(
        back.iter()
            .map(|(address, (policy, rule))| (address.as_str(), policy.as_str(), *rule))
            .collect::<Vec<_>>(),
        [
            ("/items/BRK-R01/needs", "needs-computed-fields", None),
            (
                "/items/BRK-T10/attributes/priority",
                "normalization-loss",
                None
            ),
            (
                "/items/BRK-T10/attributes/status",
                "normalization-loss",
                None
            ),
            ("/items/BRK-T10/needs", "needs-computed-fields", None),
            ("/items/BRK-T10/title", "normalization-loss", Some(untitled)),
            ("/needs", "format-residue-loss", None)
        ]
    );
    // An empty title, its name and its value, by the row that declares it; a null value without a row: its name and its value take their own.
    let empty = file(r#"{"A1": {"type": "req", "title": "", "scope": null}}"#);
    let back = stated(&|context| to_rst_with(empty.as_bytes(), context));
    assert_eq!(
        back.into_iter().collect::<Vec<_>>(),
        [
            (
                "/items/A1/attributes/scope".to_owned(),
                ("normalization-loss".to_owned(), None)
            ),
            (
                "/items/A1/title".to_owned(),
                ("normalization-loss".to_owned(), Some(untitled))
            ),
            (
                "/needs".to_owned(),
                ("format-residue-loss".to_owned(), None)
            )
        ]
    );
}
fn to_rst_with(bytes: &[u8], context: &Context<'_>) -> Result<Vec<u8>> {
    needs_json::to_rst_needs(bytes, context, &limits(), &NeverCancel)
}
fn ids(view: &View) -> Vec<String> {
    view.items
        .iter()
        .map(|item| item.id.value.clone())
        .collect()
}
fn links(view: &View) -> BTreeSet<(String, String, String, Option<String>)> {
    view.links
        .iter()
        .map(|link| {
            (
                link.kind.value.clone(),
                link.source.value.clone(),
                link.target.value.clone(),
                link.condition
                    .as_ref()
                    .map(|condition| condition.value.clone()),
            )
        })
        .collect()
}
#[test]
fn round_trip_laws_hold_on_the_fixtures() {
    for name in ["rst/brake", "rst/trace"] {
        // The declared round trip of needs-json-to-rst-needs: a file in the builder's spelling returns to the byte.
        let exchange = fixture(&format!("{name}.needs.json"));
        let directives = to_rst(&exchange).unwrap();
        assert_eq!(
            ok(to_needs(&directives)),
            text(exchange.clone()),
            "{name}: G(F(a)) = a in bytes"
        );
        assert_eq!(
            to_rst(&to_needs(&directives).unwrap()).unwrap(),
            directives,
            "{name}: F(G(F(a))) = F(a)"
        );
        assert_eq!(
            (to_rst(&exchange).unwrap(), to_needs(&directives).unwrap()),
            (directives.clone(), exchange.clone()),
            "{name}: repetition"
        );
        // The output is the target's normal form.
        assert_eq!(
            RstNeeds::serialize(&directives, &context(), &limits(), &NeverCancel).unwrap(),
            directives,
            "{name}"
        );
        // Identifier law and link law in both directions, with the conditions as written.
        let (records, needs) = (
            NeedsJson::to_view(&exchange, &context(), &limits(), &NeverCancel).unwrap(),
            RstNeeds::to_view(&directives, &context(), &limits(), &NeverCancel).unwrap(),
        );
        assert_eq!(
            (ids(&records), links(&records)),
            (ids(&needs), links(&needs)),
            "{name}"
        );
        let source = RstNeeds::to_view(
            &fixture(&format!("{name}.rst")),
            &context(),
            &limits(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(
            (
                ids(&source).into_iter().collect::<BTreeSet<_>>(),
                links(&source)
            ),
            (ids(&records).into_iter().collect(), links(&records)),
            "{name}"
        );
    }
    // The exception the table declares: back links, the fields a build computes and the envelope do not return; items, values and links do.
    let built = fixture("rst/built.needs.json");
    let back = to_needs(&to_rst(&built).unwrap()).unwrap();
    let (before, after) = (
        NeedsJson::to_view(&built, &context(), &limits(), &NeverCancel).unwrap(),
        NeedsJson::to_view(&back, &context(), &limits(), &NeverCancel).unwrap(),
    );
    assert_eq!((ids(&before), links(&before)), (ids(&after), links(&after)));
    let computed = |view: &View| {
        view.items.iter().flat_map(|item| item.residue.iter()).filter(|member| !matches!(&member.value, regen_formats::requirements::view::Residue::List(list) if list.is_empty())).count()
    };
    assert!(
        computed(&before) > 0 && computed(&after) == 0,
        "what returns of an item's residue is the empty link lists its schema restores"
    );
    assert!(
        !regen_formats::measure::laws::values_equal_in(
            Profile::NeedsJson,
            &built,
            &back,
            &context(),
            &limits(),
            &NeverCancel
        )
        .unwrap()
    );
    let returned: serde_json::Value = serde_json::from_slice(&back).unwrap();
    assert_eq!(
        returned["versions"][""]["needs"]["BRK-R01"],
        serde_json::json!({"content": "The controller shall engage the brake within **150 ms** of a brake command.", "id": "BRK-R01", "priority": 1, "status": "approved", "tags": [], "title": "Brake engagement", "type": "req"})
    );
}
/// Every (source kind, target kind) of one conversion by address, a target of `None` where the output holds nothing there.
fn dispositions(before: &Tree, after: &Tree) -> BTreeSet<(String, Option<String>)> {
    let place = |tree: &Tree, index: usize| {
        (
            tree.address(index),
            matches!(tree.nodes[index].at, At::Name(_)),
        )
    };
    let target: std::collections::BTreeMap<(String, bool), &str> = (0..after.nodes.len())
        .map(|index| (place(after, index), after.nodes[index].kind))
        .collect();
    (0..before.nodes.len())
        .map(|index| {
            (
                before.nodes[index].kind.to_owned(),
                target
                    .get(&place(before, index))
                    .map(|kind| (*kind).to_owned()),
            )
        })
        .collect()
}
fn kind(path: &[String]) -> String {
    path.join("/")
}
/// The dispositions a table does not state, and its rules that no disposition here produced.
fn against(
    adapter: &Adapter,
    seen: &BTreeSet<(String, Option<String>)>,
) -> (Vec<String>, Vec<String>) {
    let table = Table::of(adapter);
    let states = |source: &str, target: &Option<String>| {
        table.rules.iter().any(|rule| {
            rule.source
                .as_ref()
                .is_some_and(|path| kind(path) == source)
                && match (&rule.effect, target) {
                    (TableEffect::Mapped { target: declared }, Some(target)) => {
                        kind(declared) == *target
                    }
                    (TableEffect::Excluded, None) => true,
                    _ => false,
                }
        })
    };
    let undeclared = seen
        .iter()
        .filter(|(source, target)| !states(source, target))
        .map(|(source, target)| format!("{source} -> {}", target.as_deref().unwrap_or("nothing")))
        .collect();
    let unfired = table
        .rules
        .iter()
        .filter(|rule| {
            rule.universe == "typed_values"
                && rule.source.as_ref().is_some_and(|path| !path.is_empty())
        })
        .filter_map(|rule| {
            let source = kind(rule.source.as_ref().unwrap());
            let fired = match &rule.effect {
                TableEffect::Mapped { target } => {
                    seen.contains(&(source.clone(), Some(kind(target))))
                }
                TableEffect::Excluded => seen.contains(&(source.clone(), None)),
                TableEffect::Refused { .. } => true,
            };
            (!fired).then(|| format!("{source} [{}]", rule.when))
        })
        .collect();
    (undeclared, unfired)
}
#[test]
fn tables_agree_with_the_conversions() {
    let contracts = Path::new(env!("CARGO_MANIFEST_DIR")).join("contracts/requirements/rules");
    for adapter in [
        &needs_json::RST_NEEDS_TO_NEEDS_JSON,
        &needs_json::NEEDS_JSON_TO_RST_NEEDS,
    ] {
        let (compiled, twin) = (
            Table::of(adapter),
            Table::parse(
                &std::fs::read(contracts.join(format!("{}.rules.json", adapter.id))).unwrap(),
            )
            .unwrap(),
        );
        assert_eq!(
            (
                &twin.id,
                &twin.source,
                &twin.target,
                &twin.rules,
                &twin.round_trip,
                &twin.held_by
            ),
            (
                &compiled.id,
                &compiled.source,
                &compiled.target,
                &compiled.rules,
                &compiled.round_trip,
                &compiled.held_by
            ),
            "{}",
            adapter.id
        );
    }
    assert_eq!(
        <NeedsJson as Format>::tables()
            .iter()
            .map(|adapter| (adapter.id, adapter.rules.len()))
            .collect::<Vec<_>>(),
        [
            ("same-profile", 43),
            ("rst-needs-to-needs-json", 58),
            ("needs-json-to-rst-needs", 52)
        ]
    );
    for adapter in <NeedsJson as Format>::tables() {
        assert_eq!(Table::of(adapter).conflicts(), Vec::new(), "{}", adapter.id);
    }
    let tree = |profile: Profile, bytes: &[u8]| {
        requirements::tree(profile, bytes, &context(), &limits(), &NeverCancel).unwrap()
    };
    // RST into the exchange file, on the RST fixtures.
    let mut out = BTreeSet::new();
    for name in ["rst/brake", "rst/trace"] {
        let source = fixture(&format!("{name}.rst"));
        out.extend(dispositions(
            &tree(Profile::RstNeeds, &source),
            &tree(Profile::NeedsJson, &to_needs(&source).unwrap()),
        ));
    }
    let (undeclared, unfired) = against(&needs_json::RST_NEEDS_TO_NEEDS_JSON, &out);
    // Every disposition is a rule of the table and every rule is produced: inside a need a value is carried, outside it ends with the outline.
    assert_eq!(
        (undeclared, unfired),
        (Vec::<String>::new(), Vec::<String>::new())
    );
    // The exchange file into RST, on the files the fixtures give and on one in the shape a build writes.
    let mut back = BTreeSet::new();
    for name in [
        "rst/brake.needs.json",
        "rst/trace.needs.json",
        "rst/built.needs.json",
    ] {
        let source = fixture(name);
        back.extend(dispositions(
            &tree(Profile::NeedsJson, &source),
            &tree(Profile::RstNeeds, &to_rst(&source).unwrap()),
        ));
    }
    let (undeclared, unfired) = against(&needs_json::NEEDS_JSON_TO_RST_NEEDS, &back);
    // The envelope is the file's `needs` member: it ends with the envelope, every other member name is carried. A null ends with its attribute's name, and
    // a string of a field the configuration declares as a date is a date in RST.
    assert_eq!(
        (undeclared, unfired),
        (Vec::<String>::new(), Vec::<String>::new())
    );
    // Same-profile keeps every kind at its address.
    let mut same = BTreeSet::new();
    for name in [
        "rst/brake.needs.json",
        "rst/trace.needs.json",
        "rst/built.needs.json",
    ] {
        let source = fixture(name);
        same.extend(dispositions(
            &tree(Profile::NeedsJson, &source),
            &tree(
                Profile::NeedsJson,
                &NeedsJson::serialize(&source, &context(), &limits(), &NeverCancel).unwrap(),
            ),
        ));
    }
    assert!(
        same.iter()
            .all(|(source, target)| target.as_deref() == Some(source.as_str())),
        "{same:?}"
    );
    // Every refusal of the three tables has its witness: the declared code, and nothing written.
    let record = |fields: &str| {
        file(&format!(
            r#"{{"A1": {{"type": "req", "title": "T"{fields}}}}}"#
        ))
    };
    let refuse_loss: &'static [u8] = br#"{"format":"regen.requirements-loss/1","residue":"refuse","text":"refuse","computed":"refuse"}"#;
    let into_rst: Vec<(String, &str)> = vec![
        (
            file(r#"{"1bad": {"type": "req", "title": "T"}}"#),
            "needs_json_rst_id",
        ),
        (
            file(r#"{"A1": {"type": "story", "title": "T"}}"#),
            "needs_json_rst_type",
        ),
        (record(r#", "owner": "me""#), "needs_json_rst_field"),
        (
            file(r#"{"A1": {"type": "req", "title": "T", "blocks": ["A2"]}}"#).replace(
                r#""needs":"#,
                r#""needs_schema": {"properties": {"blocks": {"field_type": "links"}}}, "needs":"#,
            ),
            "needs_json_rst_link_type",
        ),
        (record(r#", "platforms": ["a;b"]"#), rst::LIST_ITEM),
        (record(r#", "scope": " padded ""#), "needs_json_rst_value"),
        (record(r#", "effort": 2"#), "needs_json_rst_value"),
        (record(r#", "priority": 2.5"#), "needs_json_rst_value"),
        (
            record(r#", "content": "-\n     quoted\n\n  text""#),
            "needs_json_rst_value",
        ),
    ];
    let mut codes = BTreeSet::new();
    for (input, expected) in &into_rst {
        let error = to_rst(input.as_bytes())
            .err()
            .unwrap_or_else(|| panic!("written: {input}"));
        assert_eq!(
            (error.code, error.disposition),
            (*expected, Disposition::Unsupported),
            "{input}: {}",
            error.message
        );
        codes.insert(error.code);
    }
    let demanding: &'static [u8] = b"[needs]\nid_regex = \"^A\"\n";
    let title = needs_json::to_rst_needs(
        file(r#"{"A1": {"type": "req", "title": ""}}"#).as_bytes(),
        &Context {
            needs_configuration: Some(demanding),
            ..Context::default()
        },
        &limits(),
        &NeverCancel,
    )
    .unwrap_err();
    let residue = needs_json::to_rst_needs(
        &fixture("rst/built.needs.json"),
        &Context {
            loss: Some(refuse_loss),
            ..context()
        },
        &limits(),
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(
        (title.code, residue.code, residue.disposition),
        (
            "req_needs_title_missing",
            needs_json::RESIDUE_REFUSED,
            Disposition::Unsupported
        )
    );
    codes.extend([title.code, residue.code]);
    assert_eq!(
        codes.len(),
        Table::of(&needs_json::NEEDS_JSON_TO_RST_NEEDS)
            .rules
            .iter()
            .filter(|rule| matches!(rule.effect, TableEffect::Refused { .. }))
            .count()
    );
    // Into the exchange file: the four refusals of what a build computes have their witnesses in `tests/rst_needs.rs`; here the three of the writer.
    let order =
        to_needs(".. test::\n   :id: T1\n   :verifies: \u{c4}-1; B-1\n".as_bytes()).unwrap_err();
    let outline = needs_json::from_rst_needs(
        &fixture("rst/brake.rst"),
        &Context {
            loss: Some(refuse_loss),
            ..context()
        },
        &limits(),
        &NeverCancel,
    )
    .unwrap_err();
    let form =
        to_needs(b".. req:: T\n   :id: A1\n\n   -\n        quoted\n\n     text\n").unwrap_err();
    assert_eq!(
        [
            (order.code, order.disposition),
            (outline.code, outline.disposition),
            (form.code, form.disposition)
        ],
        [
            (needs_json::LINK_ORDER, Disposition::Unsupported),
            (needs_json::RESIDUE_REFUSED, Disposition::Unsupported),
            (rst::CANONICAL_FORM, Disposition::Unsupported)
        ]
    );
    for code in [
        "rst_needs_dynamic_value",
        "rst_needs_template",
        "rst_needs_computed_directive",
        "rst_needs_config_computed",
        needs_json::LINK_ORDER,
        needs_json::RESIDUE_REFUSED,
        rst::CANONICAL_FORM,
    ] {
        assert!(
            Table::of(&needs_json::RST_NEEDS_TO_NEEDS_JSON)
                .refusal(code)
                .is_some(),
            "{code}"
        );
    }
    assert_eq!(
        Table::of(&needs_json::RST_NEEDS_TO_NEEDS_JSON)
            .rules
            .iter()
            .filter(|rule| matches!(rule.effect, TableEffect::Refused { .. }))
            .count(),
        7
    );
    // With residue excluded by the selection, both conversions complete.
    let exclude: &'static [u8] = br#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"refuse","computed":"refuse"}"#;
    assert!(
        needs_json::from_rst_needs(
            &fixture("rst/brake.rst"),
            &Context {
                loss: Some(exclude),
                ..context()
            },
            &limits(),
            &NeverCancel
        )
        .is_ok()
            && needs_json::to_rst_needs(
                &fixture("rst/built.needs.json"),
                &Context {
                    loss: Some(exclude),
                    ..context()
                },
                &limits(),
                &NeverCancel
            )
            .is_ok()
    );
    // The dispatch reaches both by their mode.
    assert_eq!(
        requirements::conversion(
            "rst-needs-to-needs-json",
            Profile::RstNeeds,
            Profile::NeedsJson,
            &fixture("rst/trace.rst"),
            &context(),
            &limits(),
            &NeverCancel
        )
        .unwrap(),
        fixture("rst/trace.needs.json")
    );
    assert_eq!(
        text(
            requirements::conversion(
                "needs-json-to-rst-needs",
                Profile::NeedsJson,
                Profile::RstNeeds,
                &fixture("rst/brake.needs.json"),
                &context(),
                &limits(),
                &NeverCancel
            )
            .unwrap()
        ),
        text(fixture("rst/brake.from-needs.rst"))
    );
}
