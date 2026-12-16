// SPDX-License-Identifier: Apache-2.0
//! The conversions between the requirements formats and the two record conversions (work package E),
//! held to their rule tables, their declared round trips and the laws of design 7.4.
//!
//! The expectations are the design's frozen examples (`lock.*`, `records.*`, written before any reader
//! existed) and witnesses authored here; nothing is taken from a run. What these tests establish is
//! the agreement of the conversions with their tables and with each other. Reader and writer of a format
//! share one understanding of it, so nothing here shows that a file of another tool is read correctly:
//! the reference engines (`tests/engines.rs`) and the pinned suites do.
#![cfg(feature = "requirements")]
use regen_core::{
    NeverCancel, Result,
    contracts::{Disposition, Limits},
};
use regen_formats::requirements::{
    self,
    loss::{Extent, Loss},
    mapping::{Mapping, Records},
};
use regen_formats::rules::{Table, TableEffect};
use regen_formats::{Context, Profile};
use std::collections::BTreeSet;
use std::path::Path;

fn limits() -> Limits {
    Limits::bounded()
}
fn example(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/transformations/inputs/requirements")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
fn convert(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    context: &Context<'_>,
) -> Result<Vec<u8>> {
    requirements::conversion(
        mode,
        source,
        target,
        bytes,
        context,
        &limits(),
        &NeverCancel,
    )
}
fn code<T>(result: Result<T>) -> (&'static str, Disposition) {
    match result {
        Ok(_) => ("completed", Disposition::Completed),
        Err(error) => (error.code, error.disposition),
    }
}
fn json(bytes: &[u8]) -> String {
    String::from_utf8(
        regen_formats::serialize(Profile::Json, bytes, &limits(), &NeverCancel, false).unwrap(),
    )
    .unwrap()
}
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}
fn records(mapping: &[u8]) -> Context<'_> {
    Context {
        mapping: Some(mapping),
        ..Default::default()
    }
}
fn to_records(input: &[u8], mapping: &[u8]) -> Result<Vec<u8>> {
    convert(
        "requirements-to-json-records",
        Profile::Json,
        Profile::Json,
        input,
        &records(mapping),
    )
}
fn to_view(input: &[u8], mapping: &[u8]) -> Result<Vec<u8>> {
    convert(
        "json-records-to-requirements",
        Profile::Json,
        Profile::Json,
        input,
        &records(mapping),
    )
}
fn table(mode: &str) -> Table {
    let twin = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("contracts/requirements/rules/{mode}.rules.json"));
    Table::parse(&std::fs::read(twin).unwrap()).unwrap()
}
fn refusals(table: &Table) -> BTreeSet<String> {
    table
        .rules
        .iter()
        .filter_map(|rule| match &rule.effect {
            TableEffect::Refused { code } => Some(code.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_loss_selection_and_the_mappings_are_closed_data() {
    let limits = limits();
    assert_eq!(
        Loss::parse(&example("loss.json"), &limits).unwrap(),
        Loss {
            residue: true,
            reduce: false,
            authored_only: false
        }
    );
    assert_eq!(
        Loss::of(&Context::default(), &limits).unwrap(),
        Loss::default()
    );
    for broken in [
        r#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"refuse"}"#,
        r#"{"format":"regen.requirements-loss/2","residue":"exclude","text":"refuse","computed":"refuse"}"#,
        r#"{"format":"regen.requirements-loss/1","residue":"drop","text":"refuse","computed":"refuse"}"#,
        r#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"refuse","computed":"refuse","more":1}"#,
    ] {
        assert_eq!(
            code(Loss::parse(broken.as_bytes(), &limits)),
            ("requirements_loss", Disposition::InvalidInput),
            "{broken}"
        );
    }
    // A selection admits exactly its policies; what it does not select refuses with one code.
    let selected = Loss {
        residue: true,
        reduce: false,
        authored_only: false,
    };
    assert!(
        selected.selects("format-residue-loss")
            && selected.selects("mapping-exclusion")
            && selected.selects("normalization-loss")
            && !selected.selects("rich-text-reduction")
            && !selected.selects("authored-values-only")
    );
    assert_eq!(
        code(selected.require("rich-text-reduction", "a construct", 7)),
        ("req_loss_unselected", Disposition::Unsupported)
    );
    assert_eq!(
        regen_formats::REQUIREMENTS_POLICIES
            .iter()
            .filter(|policy| requirements::loss::POLICIES
                .iter()
                .any(|(id, _)| id == *policy))
            .count(),
        6
    );

    let mapping = Mapping::parse(&example("mapping.json"), &limits).unwrap();
    assert_eq!(
        (
            mapping.reqif.timestamp.as_deref(),
            mapping.reqif.source_tool.as_deref(),
            mapping.reqif.string_max_length.as_deref(),
            mapping.reqif.foreign_id
        ),
        (
            Some("2026-11-11T09:00:00Z"),
            Some("hand-made example"),
            Some("4000"),
            true
        )
    );
    assert_eq!(
        (
            mapping.reqif.text_attribute.as_str(),
            mapping.reqif.title_attribute.as_str(),
            mapping.reqif.heading_attribute.as_str()
        ),
        ("ReqIF.Text", "ReqIF.Name", "ReqIF.ChapterName")
    );
    // A name map reads both ways; the statement keyword of a SysML relation is the view's link name.
    assert_eq!(
        mapping.sysml.types.into_format("req"),
        requirements::mapping::Named::Name("requirement")
    );
    assert_eq!(
        (
            mapping.sysml.types.out_of_format("verification"),
            mapping.sysml.types.out_of_format("part")
        ),
        ("test", "part")
    );
    assert_eq!(
        mapping.sysml.links.into_format("verifies"),
        requirements::mapping::Named::Name("verifies")
    );
    let excluding = Mapping::parse(br#"{"format":"regen.requirements-mapping/1","sysml":{"types":{"run":null},"links":{"passed":null,"covers":"verify"}}}"#, &limits).unwrap();
    assert_eq!(
        (
            excluding.sysml.types.into_format("run"),
            excluding.sysml.links.into_format("covers")
        ),
        (
            requirements::mapping::Named::Excluded,
            requirements::mapping::Named::Name("verifies")
        )
    );
    for (broken, expected) in [
        (
            r#"{"format":"regen.records-mapping/1","sets":[]}"#,
            "requirements_mapping",
        ),
        (
            r#"{"format":"regen.requirements-mapping/1","reqif":{"clock":"now"}}"#,
            "requirements_mapping",
        ),
        (
            r#"{"format":"regen.requirements-mapping/1","sysml":{"types":{"req":"block"}}}"#,
            "requirements_mapping",
        ),
        (
            r#"{"format":"regen.requirements-mapping/1","reqif":{"types":{"a":"T","b":"T"}}}"#,
            "requirements_mapping",
        ),
        (
            r#"{"format":"regen.requirements-mapping/1","needs":{"types":{"a":null}}}"#,
            "requirements_mapping",
        ),
        (
            r#"{"format":"regen.requirements-mapping/1","reqif":{"string_max_length":0}}"#,
            "requirements_mapping",
        ),
    ] {
        assert_eq!(
            code(Mapping::parse(broken.as_bytes(), &limits)).0,
            expected,
            "{broken}"
        );
    }
    assert_eq!(
        code(Mapping::parse(
            br#"{"format":"regen.requirements-mapping/1","identity":"foreign-id"}"#,
            &limits
        )),
        ("requirements_mapping", Disposition::Unsupported)
    );

    let records = Records::parse(&example("records-mapping.json"), &limits).unwrap();
    assert_eq!(
        (
            records.sets.len(),
            records.sets[0].kind.as_str(),
            records.sets[0].id(),
            records.sets[0].records.len(),
            records.minted_types()
        ),
        (1, "req", "id", 0, vec!["test"])
    );
    // The members of a record in the order the mapping names them: the order a record is written in.
    assert_eq!(
        records.sets[0]
            .members
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["id", "text", "scope", "status", "verification"]
    );
    for broken in [
        r#"{"format":"regen.records-mapping/1","sets":[]}"#,
        r#"{"format":"regen.records-mapping/1","sets":[{"records":"","type":"req"}]}"#,
        r#"{"format":"regen.records-mapping/1","sets":[{"records":"items","type":"req","id":"id"}]}"#,
        r#"{"format":"regen.records-mapping/1","sets":[{"records":"","type":"req","id":"id","text":"id"}]}"#,
        r#"{"format":"regen.records-mapping/1","sets":[{"records":"","type":"req","id":"id","attributes":{"a":"enum"}}]}"#,
        r#"{"format":"regen.records-mapping/1","sets":[{"records":"","type":"req","id":"id","links":{"v":{"type":"verifies"}}}]}"#,
        r#"{"format":"regen.requirements-mapping/1"}"#,
    ] {
        assert_eq!(
            code(Records::parse(broken.as_bytes(), &limits)),
            ("records_mapping", Disposition::InvalidInput),
            "{broken}"
        );
    }
    // A record conversion reads nothing without its mapping.
    assert_eq!(
        code(convert(
            "json-records-to-requirements",
            Profile::Json,
            Profile::Json,
            b"[]",
            &Context::default()
        )),
        ("records_mapping", Disposition::InvalidInput)
    );
}

/// A mapping that names the members of the synthetic records in the order they are written in.
const ORDERED: &str = r#"{"format":"regen.records-mapping/1","sets":[{"records":"/requirements","type":"req","id":"id","text":"text","links":{"verification":{"type":"verifies","direction":"incoming","endpoints":{"mint":"test"}}},
 "attributes":{"scope":"string","status":"string","weight":"real","rank":"integer","safety":"boolean","due":"date","tags":"list","note":"text"},"exclude":["internal"],"document":{"id":"SRS","title":"Requirements"}},
 {"records":"/runs","type":"run","id":"name","attributes":{"exit_code":"integer"},"links":{"passed":{"type":"passed","direction":"incoming","endpoints":{"mint":"test"}},"follows":{"type":"follows","direction":"outgoing","endpoints":"existing"},"see":{"type":"see","direction":"outgoing"}}}],
 "minted":{"test":{"document":{"id":"VER","title":"Verification"}}}}"#;
/// Synthetic records in the JSON profile's own spelling: every kind of member, a link member as one string and as an array, one case that verifies two requirements.
const RECORDS: &str = r#"{"requirements":[{"id":"SYN-R01","text":"The unit shall start within 2 s; see note, part a/b.","verification":["test_start_time","test_start_twice"],"scope":"bench; vehicle","status":"draft","weight":0.25,"rank":3,"safety":true,"due":"2026-11-06T19:32:19.816628+00:00","tags":["a","b; c"],"note":"Plain note.","internal":{"k":[1,null]}},{"id":"SYN-R02","text":"The unit shall stop on request.","verification":["test_start_time"],"scope":"bench","status":"draft"}],"owner":"nobody","runs":[{"name":"run-1","exit_code":77,"passed":["test_start_time"],"see":["elsewhere"]},{"name":"run-2","exit_code":0,"follows":["run-1"]}]}"#;

#[test]
fn records_convert_into_the_view_and_back() {
    // The design's example: its records under its mapping are its view.
    let (source, mapping, view) = (
        example("records.json"),
        example("records-mapping.json"),
        example("records.view.json"),
    );
    let written = to_view(&source, &mapping).unwrap();
    assert_eq!(text(written.clone()), json(&view));
    // Back: an item is a record with its members in the order the mapping names them; a link member returns as an array.
    assert_eq!(
        text(to_records(&written, &mapping).unwrap()),
        concat!(
            r#"[{"id":"LOCK-R01","text":"The controller shall engage the lock within 200 ms of a lock command.","scope":"host-tested; target qualification open","status":"approved","verification":["test_lock_engages_within_200_ms"]},"#,
            r#"{"id":"LOCK-R02","text":"The controller shall report the lock state once per cycle.","scope":"host-tested","status":"draft","verification":["test_lock_engages_within_200_ms"]}]"#
        )
    );

    // Every kind of member. Counted by hand from RECORDS: 2 requirements, 2 runs, 2 minted cases; 3 verifies, 1 passed, 1 follows, 1 see.
    let view = to_view(RECORDS.as_bytes(), ORDERED.as_bytes()).unwrap();
    let read: serde_json::Value = serde_json::from_slice(&view).unwrap();
    assert_eq!(
        read["items"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        [
            "SYN-R01",
            "SYN-R02",
            "run-1",
            "run-2",
            "test_start_time",
            "test_start_twice"
        ]
    );
    assert_eq!(
        read["items"]["SYN-R01"],
        serde_json::json!({"type": "req", "text": [{"e": "p", "c": ["The unit shall start within 2 s; see note, part a/b."]}],
        "attributes": {"scope": "bench; vehicle", "status": "draft", "weight": 0.25, "rank": 3, "safety": true, "due": "2026-11-06T19:32:19.816628+00:00", "tags": ["a", "b; c"], "note": [{"e": "p", "c": ["Plain note."]}]}})
    );
    // No title, no default, no placeholder: a member the record does not hold is absent.
    assert_eq!(
        read["items"]["SYN-R02"],
        serde_json::json!({"type": "req", "text": [{"e": "p", "c": ["The unit shall stop on request."]}], "attributes": {"scope": "bench", "status": "draft"}})
    );
    assert_eq!(
        (&read["items"]["test_start_time"], &read["items"]["run-2"]),
        (
            &serde_json::json!({"type": "test"}),
            &serde_json::json!({"type": "run", "attributes": {"exit_code": 0}})
        )
    );
    // Links are elements of their own: the direction the mapping states, every end kept, a bare end without an item.
    assert_eq!(
        read["links"],
        serde_json::json!({"verifies": {"test_start_time": {"SYN-R01": {}, "SYN-R02": {}}, "test_start_twice": {"SYN-R01": {}}}, "passed": {"test_start_time": {"run-1": {}}}, "see": {"run-1": {"elsewhere": {}}}, "follows": {"run-2": {"run-1": {}}}})
    );
    assert!(read["items"].get("elsewhere").is_none());
    assert_eq!(
        read["documents"],
        serde_json::json!([{"id": "SRS", "title": "Requirements", "outline": [{"item": "SYN-R01"}, {"item": "SYN-R02"}]}, {"id": "VER", "title": "Verification", "outline": [{"item": "test_start_time"}, {"item": "test_start_twice"}]}])
    );
    // The declared round trip: records in the profile's spelling that write every link member as an array return to the byte,
    // but for what the mapping excludes: the excluded member and the member outside the arrays.
    let back = text(to_records(&view, ORDERED.as_bytes()).unwrap());
    assert_eq!(
        back,
        RECORDS
            .replace(r#","internal":{"k":[1,null]}"#, "")
            .replace(r#""owner":"nobody","#, "")
    );
    assert_eq!(
        text(to_view(back.as_bytes(), ORDERED.as_bytes()).unwrap()),
        text(view.clone()),
        "the fixed point of the lossy direction"
    );
    // The declared exception: a link member written as one string returns as an array of one.
    let single = RECORDS.replace(
        r#""verification":["test_start_time"]"#,
        r#""verification":"test_start_time""#,
    );
    assert_ne!(single, RECORDS);
    assert_eq!(
        text(to_view(single.as_bytes(), ORDERED.as_bytes()).unwrap()),
        text(view.clone()),
        "one string and an array of one are one list"
    );
    // What was dropped is stated with its policy, by the address of the member in the records.
    let (_, losses) = requirements::convert::run_recorded(
        "json-records-to-requirements",
        Profile::Json,
        Profile::Json,
        RECORDS.as_bytes(),
        &records(ORDERED.as_bytes()),
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    // (The keys of the members the item spells otherwise, and the list of link ends, are dropped too: their values are moved.)
    assert_eq!(
        losses
            .dropped
            .iter()
            .filter(|dropped| dropped.rule == Some(("*", "member the mapping excludes")))
            .map(|dropped| (dropped.address.as_str(), dropped.extent, dropped.policy))
            .collect::<Vec<_>>(),
        [
            (
                "/requirements/0/internal",
                Extent::Subtree,
                "mapping-exclusion"
            ),
            ("/owner", Extent::Subtree, "mapping-exclusion")
        ]
    );
    assert_eq!(
        (
            losses.policy_of("/requirements/0/internal/k/1"),
            losses.policy_of("/requirements/0/scope")
        ),
        (Some("mapping-exclusion"), None)
    );
    // The identifier is the item's key: moved there, while the member's own key does not return.
    assert!(
        losses.moved.contains(&(
            "/requirements/0/id".to_owned(),
            "/items/SYN-R01".to_owned().into(),
            ("json/string", "identifier, link endpoint")
        )) && losses.policy_of("/requirements/0/id") == Some("mapping-exclusion")
    );
    // Two runs, equal bytes.
    assert_eq!(
        to_view(RECORDS.as_bytes(), ORDERED.as_bytes()).unwrap(),
        view
    );

    // Every refusal of the table with its witness: the code, no output, an offset inside the input.
    let mut seen = BTreeSet::new();
    for (input, mapping, expected) in [
        (
            RECORDS.replace(r#""status":"draft"}],"#, r#""status":"draft","extra":1}],"#),
            ORDERED,
            "records_member_unmapped",
        ),
        (
            RECORDS.replace(r#""rank":3"#, r#""rank":3.5"#),
            ORDERED,
            "records_value_kind",
        ),
        (
            RECORDS.replace(r#""safety":true"#, r#""safety":"yes""#),
            ORDERED,
            "records_value_kind",
        ),
        (
            RECORDS.replace(r#""tags":["a","b; c"]"#, r#""tags":["a",2]"#),
            ORDERED,
            "records_value_kind",
        ),
        (
            RECORDS.replace(
                r#""verification":["test_start_time"],"#,
                r#""verification":[],"#,
            ),
            ORDERED,
            "records_value_kind",
        ),
        (
            RECORDS.replace(r#""requirements":["#, r#""requirements":[7,"#),
            ORDERED,
            "records_value_kind",
        ),
        (
            RECORDS.replace(r#""requirements":"#, r#""required":"#),
            ORDERED,
            "records_value_kind",
        ),
        (
            RECORDS.replace(r#""id":"SYN-R02""#, r#""id":"SYN-R01""#),
            ORDERED,
            "records_identifier",
        ),
        (
            RECORDS.replace(r#"{"id":"SYN-R02","#, r#"{"#),
            ORDERED,
            "records_identifier",
        ),
        (
            RECORDS.replace(r#""follows":["run-1"]"#, r#""follows":["run-9"]"#),
            ORDERED,
            "records_identifier",
        ),
        (
            RECORDS.replace(
                r#"["test_start_time","test_start_twice"]"#,
                r#"["test_start_time","test_start_time"]"#,
            ),
            ORDERED,
            "records_identifier",
        ),
        (
            RECORDS.replace(r#""scope":"bench","#, r#""scope":null,"#),
            ORDERED,
            "records_null",
        ),
        (
            RECORDS.replace(r#""tags":["a","b; c"]"#, r#""tags":["a",null]"#),
            ORDERED,
            "records_null",
        ),
    ] {
        assert_ne!(
            input, RECORDS,
            "{expected}: the witness differs from the accepted records"
        );
        let error = to_view(input.as_bytes(), mapping.as_bytes())
            .err()
            .unwrap_or_else(|| panic!("{expected}: {input}"));
        assert_eq!(
            (error.code, error.disposition),
            (expected, Disposition::Unsupported),
            "{input}"
        );
        assert!(
            error
                .offset
                .is_some_and(|offset| (offset as usize) < input.len()),
            "{expected}"
        );
        seen.insert(expected.to_owned());
    }
    assert_eq!(seen, refusals(&table("json-records-to-requirements")));
    // Back to records.
    let view = text(view);
    let mut seen = BTreeSet::new();
    for (input, expected) in [
        (
            view.replace(r#""run-2":{"type":"run","#, r#""run-2":{"type":"plan","#),
            "requirements_records_unmapped",
        ),
        (
            view.replace(
                r#""status":"draft"}},"run-1""#,
                r#""status":"draft","more":"x"}},"run-1""#,
            ),
            "requirements_records_unmapped",
        ),
        (
            view.replace(
                r#""test_start_twice":{"type":"test"}"#,
                r#""test_start_twice":{"type":"test","title":"Twice"}"#,
            ),
            "requirements_records_unmapped",
        ),
        (
            view.replace(
                r#""see":{"run-1":{"elsewhere":{}}}"#,
                r#""cites":{"run-1":{"elsewhere":{}}}"#,
            ),
            "requirements_records_unmapped",
        ),
        (
            view.replace(r#""exit_code":0"#, r#""exit_code":"0""#),
            "requirements_records_unmapped",
        ),
        (
            view.replace(
                r#""SYN-R01":{"type":"req","#,
                r#""SYN-R01":{"type":"req","title":"T","#,
            ),
            "requirements_records_unmapped",
        ),
        (
            view.replace(
                r#"["The unit shall stop on request."]"#,
                r#"["The unit shall ",{"e":"strong","c":["stop"]}," on request."]"#,
            ),
            "requirements_records_text",
        ),
        (
            view.replace(r#""scope":"bench","#, r#""scope":null,"#),
            "requirements_records_null",
        ),
        (
            view.replace(r#"{"items":"#, r#"{"things":"#),
            "requirements_records_shape",
        ),
        ("[1]".to_owned(), "requirements_records_shape"),
    ] {
        assert_ne!(input, view, "{expected}");
        let error = to_records(input.as_bytes(), ORDERED.as_bytes())
            .err()
            .unwrap_or_else(|| panic!("{expected}: {input}"));
        assert_eq!(
            (error.code, error.disposition),
            (expected, Disposition::Unsupported),
            "{input}"
        );
        seen.insert(expected.to_owned());
    }
    assert_eq!(seen, refusals(&table("requirements-to-json-records")));
    // A view read from a format carries that format's own members: they are no content of a record and are dropped with a statement.
    let owned = view
        .replace(
            r#"{"items":"#,
            r#"{"reqif":{"header":{"title":"T"}},"items":"#,
        )
        .replace(
            r#""SYN-R02":{"type":"req","#,
            r#""SYN-R02":{"reqif":{"last-change":"2026-11-11T09:00:00Z"},"type":"req","#,
        );
    let (output, losses) = requirements::convert::run_recorded(
        "requirements-to-json-records",
        Profile::Json,
        Profile::Json,
        owned.as_bytes(),
        &records(ORDERED.as_bytes()),
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(text(output), back);
    assert_eq!(
        losses
            .dropped
            .iter()
            .filter(|dropped| dropped.rule == Some(("*", "content the mapping excludes")))
            .map(|dropped| (dropped.address.as_str(), dropped.policy))
            .collect::<Vec<_>>(),
        [
            ("/reqif", "mapping-exclusion"),
            ("/items/SYN-R02/reqif", "mapping-exclusion"),
            ("/documents", "mapping-exclusion")
        ]
    );
}

#[test]
fn the_tables_of_this_build_are_their_twins() {
    let registered = requirements::convert::tables();
    let pairs = usize::from(cfg!(all(feature = "reqif", feature = "rst"))) * 2
        + usize::from(cfg!(all(feature = "reqif", feature = "sysml"))) * 2
        + usize::from(cfg!(all(feature = "rst", feature = "sysml"))) * 2
        + usize::from(cfg!(all(feature = "reqif", feature = "rst")));
    let api = usize::from(cfg!(feature = "sysml-json")) * 4
        + usize::from(cfg!(all(feature = "sysml-json", feature = "reqif"))) * 2
        + usize::from(cfg!(all(feature = "sysml-json", feature = "rst"))) * 2;
    assert_eq!(
        registered.len(),
        pairs + api + 3 + usize::from(cfg!(feature = "csv")) + usize::from(cfg!(feature = "jsonl"))
    );
    for adapter in registered {
        let (compiled, twin) = (Table::of(adapter), table(adapter.id));
        assert_eq!(compiled, twin, "{}", adapter.id);
        assert!(
            twin.conflicts().is_empty() && twin.rules.len() <= 64,
            "{}",
            adapter.id
        );
        let api = adapter.source == Profile::SysmlJson || adapter.target == Profile::SysmlJson;
        let expected: &[&str] = if api {
            &[
                "crates/regen-cli/tests/measure.rs",
                "crates/regen-formats/tests/sysml_json.rs",
            ]
        } else if adapter.id.ends_with("-table-to-requirements") {
            &["crates/regen-formats/tests/table_requirements.rs"]
        } else {
            &["crates/regen-formats/tests/requirements.rs"]
        };
        assert!(
            twin.held_by
                .iter()
                .all(|held| expected.contains(&held.file.as_str()))
                && expected
                    .iter()
                    .all(|file| twin.held_by.iter().any(|held| held.file == *file)),
            "{}: the table names the tests that hold it",
            adapter.id
        );
        assert!(
            regen_formats::rules::adapter(adapter.id, adapter.source, adapter.target).is_some(),
            "{}",
            adapter.id
        );
    }
}

#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
mod pairs {
    use super::*;
    use regen_formats::requirements::tree::{At, Tree};
    use regen_formats::requirements::view::{Content, Node, View};
    use std::collections::BTreeMap;

    const EXCLUDE: &[u8] = br#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"refuse","computed":"refuse"}"#;
    const REDUCE: &[u8] = br#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"reduce","computed":"authored-only"}"#;
    const REFUSE: &[u8] = br#"{"format":"regen.requirements-loss/1","residue":"refuse","text":"refuse","computed":"refuse"}"#;
    /// The frozen mapping with the bounds ReqIF demands for the numbers a SysML file holds.
    const BOUNDED: &[u8] = br#"{"format":"regen.requirements-mapping/1","reqif":{"timestamp":"2026-11-11T09:00:00Z","source_tool":"hand-made example","title":"Door lock controller","string_max_length":4000,"integer_min":-9,"integer_max":9,"real_min":-1.5,"real_max":1e3,"real_accuracy":3},
        "sysml":{"types":{"req":"requirement","test":"verification","spec":"requirement"},"links":{"verifies":"verify"}}}"#;
    struct Bound {
        config: Vec<u8>,
        mapping: Vec<u8>,
        loss: Vec<u8>,
    }
    impl Bound {
        fn lock(loss: &[u8]) -> Self {
            Self {
                config: example("ubproject.toml"),
                mapping: example("mapping.json"),
                loss: loss.to_vec(),
            }
        }
        /// A resource without bytes is not bound.
        fn context(&self) -> Context<'_> {
            fn bound(bytes: &[u8]) -> Option<&[u8]> {
                (!bytes.is_empty()).then_some(bytes)
            }
            Context {
                needs_configuration: bound(&self.config),
                mapping: bound(&self.mapping),
                loss: bound(&self.loss),
                ..Default::default()
            }
        }
    }
    const MODES: [(&str, Profile, Profile); 6] = [
        ("reqif-to-rst-needs", Profile::Reqif, Profile::RstNeeds),
        ("rst-needs-to-reqif", Profile::RstNeeds, Profile::Reqif),
        ("reqif-to-sysml", Profile::Reqif, Profile::Sysml),
        ("sysml-to-reqif", Profile::Sysml, Profile::Reqif),
        ("rst-needs-to-sysml", Profile::RstNeeds, Profile::Sysml),
        ("sysml-to-rst-needs", Profile::Sysml, Profile::RstNeeds),
    ];
    fn run(mode: &str, bytes: &[u8], bound: &Bound) -> Result<Vec<u8>> {
        let (_, source, target) = MODES
            .iter()
            .find(|(id, ..)| *id == mode)
            .unwrap_or_else(|| panic!("{mode}"));
        convert(mode, *source, *target, bytes, &bound.context())
    }
    fn done(mode: &str, bytes: &[u8], bound: &Bound) -> Vec<u8> {
        run(mode, bytes, bound).unwrap_or_else(|error| {
            panic!(
                "{mode}: {} at {:?}: {}",
                error.code, error.offset, error.message
            )
        })
    }
    fn view(profile: Profile, bytes: &[u8], bound: &Bound) -> View {
        requirements::to_view(profile, bytes, &bound.context(), &limits(), &NeverCancel)
            .unwrap_or_else(|error| panic!("{}: {}", error.code, error.message))
    }
    fn tree(profile: Profile, bytes: &[u8], bound: &Bound) -> Tree {
        requirements::tree(profile, bytes, &bound.context(), &limits(), &NeverCancel)
            .unwrap_or_else(|error| panic!("{}: {}", error.code, error.message))
    }
    fn normal(profile: Profile, bytes: &[u8], bound: &Bound) -> Vec<u8> {
        regen_formats::serialize_in(
            profile,
            bytes,
            &bound.context(),
            &limits(),
            &NeverCancel,
            true,
        )
        .unwrap_or_else(|error| panic!("{}: {}", error.code, error.message))
    }
    /// Every typed value of an artifact by its address and role: its kind and its text.
    fn elements(tree: &Tree) -> BTreeMap<(String, bool), (&'static str, Option<String>)> {
        tree.nodes
            .iter()
            .enumerate()
            .map(|(at, node)| {
                (
                    (tree.address(at), matches!(node.at, At::Name(_))),
                    (
                        node.kind,
                        node.boolean
                            .map(|flag| flag.to_string())
                            .or_else(|| node.text.clone()),
                    ),
                )
            })
            .collect()
    }
    /// What one conversion did to the typed values of its source, read from the two trees as the measuring host links them: by address and role.
    struct Seen {
        source: usize,
        carried: usize,
        same_value: usize,
        leaves: usize,
        started: Vec<String>,
        kinds: BTreeSet<(String, String)>,
        ended: BTreeSet<String>,
    }
    fn seen(source: &Tree, output: &Tree) -> Seen {
        let (from, to) = (elements(source), elements(output));
        let mut seen = Seen {
            source: from.len(),
            carried: 0,
            same_value: 0,
            leaves: 0,
            started: to
                .keys()
                .filter(|key| !from.contains_key(*key))
                .map(|(address, _)| address.clone())
                .collect(),
            kinds: BTreeSet::new(),
            ended: BTreeSet::new(),
        };
        for (key, (kind, value)) in &from {
            match to.get(key) {
                Some((other, found)) => {
                    seen.carried += 1;
                    seen.kinds.insert(((*kind).to_owned(), (*other).to_owned()));
                    if value.is_some() {
                        seen.leaves += 1;
                        seen.same_value += usize::from(value == found);
                    }
                }
                None => {
                    seen.ended.insert((*kind).to_owned());
                }
            }
        }
        seen
    }
    fn ids(view: &View) -> Vec<String> {
        view.items
            .iter()
            .map(|item| item.id.value.clone())
            .collect()
    }
    fn links(view: &View) -> BTreeSet<(String, String, String)> {
        view.links
            .iter()
            .map(|link| {
                (
                    link.kind.value.clone(),
                    link.source.value.clone(),
                    link.target.value.clone(),
                )
            })
            .collect()
    }
    fn path(kind: &str) -> Vec<String> {
        if kind == "document" {
            Vec::new()
        } else {
            kind.split('/').map(str::to_owned).collect()
        }
    }
    /// Hold one completed conversion to its table: every kind pair found at one address is a carried rule, and every kind that ends has an excluding rule.
    fn held(
        mode: &str,
        source: &Tree,
        output: &Tree,
        fired: &mut BTreeSet<usize>,
        unruled: &mut BTreeSet<String>,
        undeclared: &mut BTreeSet<(String, String)>,
    ) -> Seen {
        let (table, found) = (table(mode), seen(source, output));
        for (from, to) in &found.kinds {
            match table.observed("typed_values", &path(from), Some(path(to).as_slice())) {
                Some(rule) => {
                    fired.insert(rule);
                }
                None => {
                    undeclared.insert((from.clone(), to.clone()));
                }
            }
        }
        for kind in &found.ended {
            let rule = table.rules.iter().position(|rule| {
                rule.universe == "typed_values"
                    && matches!(rule.effect, TableEffect::Excluded)
                    && rule
                        .source
                        .as_ref()
                        .is_none_or(|source| *source == path(kind))
            });
            // A kind that ends without an excluding rule was not dropped: its value stands at another address of the output.
            match rule {
                Some(rule) => {
                    fired.insert(rule);
                }
                None => {
                    unruled.insert(kind.clone());
                }
            }
        }
        found
    }

    #[test]
    fn the_lock_example_converts_as_the_design_wrote_it() {
        let (exclude, reduce) = (Bound::lock(EXCLUDE), Bound::lock(REDUCE));
        let (reqif, rst, sysml) = (
            example("lock.reqif"),
            example("lock.rst"),
            example("sysml/lock.sysml"),
        );
        // ReqIF into RST: the design's hand-made RST file, to the byte. `div` is `p`, `b` is `strong`.
        let written = done("reqif-to-rst-needs", &reqif, &exclude);
        assert_eq!(text(written.clone()), text(rst.clone()));
        // And back: the document returns to the byte where its residue is the derivation, as the hand-made example's is.
        let canonical = normal(Profile::Reqif, &reqif, &exclude);
        assert_eq!(
            text(done("rst-needs-to-reqif", &rst, &exclude)),
            text(canonical.clone())
        );
        assert_eq!(
            done("reqif-to-rst-needs", &canonical, &exclude),
            rst,
            "the fixed point of the lossy direction"
        );
        // The view of the derived document is the design's own (`lock.reqif.json`), member for member.
        assert_eq!(
            text(
                convert(
                    "reqif-to-json-checked",
                    Profile::Reqif,
                    Profile::Json,
                    &done("rst-needs-to-reqif", &rst, &exclude),
                    &exclude.context()
                )
                .unwrap()
            ),
            json(&example("lock.reqif.json"))
        );
        // Into SysML: no inverse, and the bold run needs the reduction a run selects.
        assert_eq!(
            code(run("reqif-to-sysml", &reqif, &exclude)),
            ("req_loss_unselected", Disposition::Unsupported)
        );
        assert_eq!(
            text(done("reqif-to-sysml", &reqif, &reduce)),
            text(sysml.clone())
        );
        assert_eq!(
            text(done("rst-needs-to-sysml", &rst, &reduce)),
            text(sysml.clone())
        );
        assert_eq!(
            json(
                &convert(
                    "sysml-to-json-checked",
                    Profile::Sysml,
                    Profile::Json,
                    &done("reqif-to-sysml", &reqif, &reduce),
                    &Context::default()
                )
                .unwrap()
            ),
            json(&example("lock.sysml.json"))
        );
        // Out of SysML: what the model holds, under the names of the mapping.
        let bounded = Bound {
            mapping: BOUNDED.to_vec(),
            ..Bound::lock(EXCLUDE)
        };
        let from_model = done("sysml-to-rst-needs", &sysml, &exclude);
        assert_eq!(
            text(from_model.clone()),
            text(rst.clone()).replace("**once**", "once")
        );
        assert_eq!(
            done("rst-needs-to-sysml", &from_model, &exclude),
            sysml,
            "sysml to rst and back: bytes"
        );
        let exchanged = done("sysml-to-reqif", &sysml, &bounded);
        assert_eq!(
            done("reqif-to-sysml", &exchanged, &bounded),
            sysml,
            "sysml to reqif and back: bytes"
        );
        assert_eq!(
            code(run("sysml-to-reqif", &sysml, &exclude)),
            ("req_reqif_datatype_bounds", Disposition::Unsupported)
        );
    }

    #[test]
    fn the_configuration_of_a_reqif_document_reads_its_rst() {
        let exclude = Bound::lock(EXCLUDE);
        let reqif = example("lock.reqif");
        let written = convert(
            "reqif-to-needs-config",
            Profile::Reqif,
            Profile::Toml,
            &reqif,
            &exclude.context(),
        )
        .unwrap();
        assert_eq!(
            text(written.clone()),
            concat!(
                "[needs]\nid_required = true\nid_regex = \"^[A-Za-z_][A-Za-z0-9_.-]*$\"\ntitle_optional = true\n\n[needs.types.req]\ntitle = \"req\"\nprefix = \"\"\n\n[needs.types.test]\ntitle = \"test\"\nprefix = \"\"\n\n",
                "[needs.fields.status]\nnullable = true\nschema = { type = \"string\", enum = [\"draft\", \"approved\"] }\n\n[needs.fields.scope]\nnullable = true\nschema = { type = \"string\", maxLength = 4000 }\n\n",
                "[needs.fields.priority]\nnullable = true\nschema = { type = \"integer\", minimum = 0, maximum = 9 }\n\n[needs.links.verifies]\n"
            )
        );
        // The exchange round trip under the written configuration alone: ReqIF, RST, ReqIF, to the byte.
        let derived = Bound {
            config: written.clone(),
            ..Bound::lock(EXCLUDE)
        };
        let rst = done("reqif-to-rst-needs", &reqif, &derived);
        assert_eq!(rst, example("lock.rst"));
        assert_eq!(
            done("rst-needs-to-reqif", &rst, &derived),
            normal(Profile::Reqif, &reqif, &exclude)
        );
        // It is valid TOML with equal values under the TOML profile; its spelling is the configuration's own (design 5.6), not that profile's normal form.
        // What `regen normalize --format toml` makes of it: one inline table on one line, every key quoted. Another spelling of the same values and
        // of the same configuration; the written form is the one a person edits beside conf.py.
        let normalized =
            regen_formats::serialize(Profile::Toml, &written, &limits(), &NeverCancel, true)
                .unwrap();
        assert!(
            normalized != written
                && text(normalized.clone()).starts_with("\"needs\" = {\"id_required\" = true, ")
                && text(normalized.clone()).lines().count() == 1
        );
        assert!(
            regen_formats::measure::laws::values_equal(
                Profile::Toml,
                &written,
                &normalized,
                &limits(),
                &NeverCancel
            )
            .unwrap()
        );
        assert_eq!(
            regen_formats::needs_config::Configuration::parse(&normalized, &limits(), &NeverCancel)
                .unwrap(),
            regen_formats::needs_config::Configuration::parse(&written, &limits(), &NeverCancel)
                .unwrap()
        );
        assert_eq!(
            convert(
                "reqif-to-needs-config",
                Profile::Reqif,
                Profile::Toml,
                &reqif,
                &exclude.context()
            )
            .unwrap(),
            written
        );
        let mut seen = BTreeSet::new();
        for (input, expected) in [
            (
                example("reqif/nonfinite.reqif"),
                "reqif_needs_config_nonfinite",
            ),
            (
                text(reqif.clone())
                    .replace("LONG-NAME=\"req\"", "LONG-NAME=\"my req\"")
                    .into_bytes(),
                "reqif_needs_config_name",
            ),
            (example("reqif/full.reqif"), "reqif_needs_config_default"),
        ] {
            assert_eq!(
                code(convert(
                    "reqif-to-needs-config",
                    Profile::Reqif,
                    Profile::Toml,
                    &input,
                    &exclude.context()
                )),
                (expected, Disposition::Unsupported)
            );
            seen.insert(expected.to_owned());
        }
        assert_eq!(seen, refusals(&table("reqif-to-needs-config")));
    }

    /// An RST file with what the lock example lacks: a list, numbers, a boolean, a date, nested text, a labelled subsection, text outside needs.
    const RICH_RST: &str = ".. _RICH-SRS:\n\nRich requirements\n=================\n\nIntroductory text outside every need.\n\n.. req:: First\n   :id: RICH-R01\n   :status: approved\n   :priority: 3\n   :effort: 2.5\n   :safety: true\n   :due: 2027-03-01T10:00:00Z\n   :platforms: bench; vehicle\n\n   The unit shall start *soon* and report ``state()``.\n\n   - on the bench\n\n   - in the vehicle\n\n.. _RICH-SUB:\n\nDetails\n-------\n\n.. req::\n   :id: RICH-R02\n   :status: draft\n\n   Second paragraph one.\n\n   Second paragraph two.\n\n.. _RICH-VER:\n\nRich verification\n=================\n\n.. test::\n   :id: test_rich_start\n   :verifies: RICH-R01; RICH-R02\n";
    const RICH_CONFIG: &str = "[needs]\nid_required = true\nid_regex = \"^[A-Za-z][A-Za-z0-9_-]*$\"\ntitle_optional = true\n\n[needs.types.req]\ntitle = \"Requirement\"\nprefix = \"R_\"\n\n[needs.types.test]\ntitle = \"Verification case\"\nprefix = \"T_\"\n\n[needs.fields.status]\nschema = { enum = [\"draft\", \"approved\"] }\n\n[needs.fields.priority]\nnullable = true\nschema = { type = \"integer\", minimum = 0, maximum = 9 }\n\n[needs.fields.effort]\nnullable = true\nschema = { type = \"number\", minimum = 0.0, maximum = 100.0 }\n\n[needs.fields.safety]\nnullable = true\nschema = { type = \"boolean\" }\n\n[needs.fields.due]\nnullable = true\nschema = { type = \"string\", format = \"date-time\" }\n\n[needs.fields.platforms]\nnullable = true\nschema = { type = \"array\", items = { type = \"string\" } }\n\n[needs.links.verifies]\nincoming = \"is verified by\"\noutgoing = \"verifies\"\n";
    fn rich(loss: &[u8]) -> Bound {
        Bound {
            config: RICH_CONFIG.as_bytes().to_vec(),
            mapping: BOUNDED.to_vec(),
            loss: loss.to_vec(),
        }
    }

    #[test]
    fn rich_content_passes_between_reqif_and_rst() {
        let exclude = rich(EXCLUDE);
        // Text outside every need has no place in ReqIF: without a selection the conversion stops there.
        assert_eq!(
            code(run(
                "rst-needs-to-reqif",
                RICH_RST.as_bytes(),
                &rich(REFUSE)
            )),
            ("req_loss_unselected", Disposition::Unsupported)
        );
        let reqif = done("rst-needs-to-reqif", RICH_RST.as_bytes(), &exclude);
        let document = text(reqif.clone());
        // Kinds: a list is a multi-valued enumeration whose values are its members in order of first use; a schema enum is an enumeration; numbers, the boolean and the date keep their kind.
        for expected in [
            "<DATATYPE-DEFINITION-ENUMERATION IDENTIFIER=\"dt.enum.platforms\"",
            "<ENUM-VALUE IDENTIFIER=\"ev.platforms.0\" LONG-NAME=\"bench\"",
            "<ENUM-VALUE IDENTIFIER=\"ev.platforms.1\" LONG-NAME=\"vehicle\"",
            "LONG-NAME=\"platforms\" LAST-CHANGE=\"2026-11-11T09:00:00Z\" MULTI-VALUED=\"true\"",
            "<DATATYPE-DEFINITION-REAL IDENTIFIER=\"dt.real\" LAST-CHANGE=\"2026-11-11T09:00:00Z\" ACCURACY=\"3\" MAX=\"100\" MIN=\"0\"/>",
            "<ATTRIBUTE-VALUE-REAL THE-VALUE=\"2.5\">",
            "<ATTRIBUTE-VALUE-BOOLEAN THE-VALUE=\"true\">",
            "<ATTRIBUTE-VALUE-DATE THE-VALUE=\"2027-03-01T10:00:00Z\">",
            "<ATTRIBUTE-VALUE-INTEGER THE-VALUE=\"3\">",
            "<xhtml:div><xhtml:p>The unit shall start <xhtml:i>soon</xhtml:i> and report <xhtml:code>state()</xhtml:code>.</xhtml:p><xhtml:ul><xhtml:li><xhtml:p>on the bench</xhtml:p></xhtml:li><xhtml:li><xhtml:p>in the vehicle</xhtml:p></xhtml:li></xhtml:ul></xhtml:div>",
            "<xhtml:div><xhtml:p>Second paragraph one.</xhtml:p><xhtml:p>Second paragraph two.</xhtml:p></xhtml:div>",
            // A labelled subsection is a heading object in the hierarchy, with the need below it.
            "<SPEC-OBJECT IDENTIFIER=\"RICH-SUB\"",
            "<SPEC-OBJECT-TYPE IDENTIFIER=\"ot.heading\" LONG-NAME=\"heading\"",
            "<xhtml:div>Details</xhtml:div>",
            "<SPEC-HIERARCHY IDENTIFIER=\"RICH-SRS.n.1.0\"",
            "<RELATION-GROUP IDENTIFIER=\"rg.RICH-VER.RICH-SRS\"",
        ] {
            assert!(document.contains(expected), "{expected}\n{document}");
        }
        // The writer is the reader's normal form, and two runs write equal bytes.
        assert_eq!(normal(Profile::Reqif, &reqif, &exclude), reqif);
        assert_eq!(
            done("rst-needs-to-reqif", RICH_RST.as_bytes(), &exclude),
            reqif
        );
        // Back: everything but the text outside needs, in the canonical spelling; from there the round trip is exact in both directions.
        let back = done("reqif-to-rst-needs", &reqif, &exclude);
        assert_eq!(
            text(back.clone()),
            RICH_RST.replace("Introductory text outside every need.\n\n", "")
        );
        let again = done("rst-needs-to-reqif", &back, &exclude);
        assert_eq!(again, reqif, "F(G(F(a))) = F(a)");
        assert_eq!(done("reqif-to-rst-needs", &again, &exclude), back);
        // Identifier law and link law, both directions.
        let (source, exchanged, returned) = (
            view(Profile::RstNeeds, RICH_RST.as_bytes(), &exclude),
            view(Profile::Reqif, &reqif, &exclude),
            view(Profile::RstNeeds, &back, &exclude),
        );
        assert_eq!(ids(&source), ["RICH-R01", "RICH-R02", "test_rich_start"]);
        assert!(
            ids(&source).iter().all(|id| ids(&exchanged).contains(id))
                && ids(&returned) == ids(&source)
        );
        assert_eq!(
            links(&source),
            BTreeSet::from([
                (
                    "verifies".to_owned(),
                    "test_rich_start".to_owned(),
                    "RICH-R01".to_owned()
                ),
                (
                    "verifies".to_owned(),
                    "test_rich_start".to_owned(),
                    "RICH-R02".to_owned()
                )
            ])
        );
        assert!(links(&exchanged) == links(&source) && links(&returned) == links(&source));
        // What was dropped going out is stated: the text outside needs, under the policy the run selected, and the keys of the subsection,
        // whose heading and label are moved to the heading object (`a_heading_object_is_a_section_and_headings_nest`).
        let (_, losses) = requirements::convert::run_recorded(
            "rst-needs-to-reqif",
            Profile::RstNeeds,
            Profile::Reqif,
            RICH_RST.as_bytes(),
            &exclude.context(),
            &limits(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(
            losses
                .dropped
                .iter()
                .map(|dropped| (dropped.address.as_str(), dropped.policy))
                .collect::<Vec<_>>(),
            [
                ("/documents/0/outline/0", "format-residue-loss"),
                ("/documents/0/outline/2/heading", "normalization-loss"),
                ("/documents/0/outline/2/label", "normalization-loss")
            ]
        );
        // Into SysML: lists refuse whatever is selected; without the list, text is reduced to its runs and the date is a string.
        assert_eq!(
            code(run(
                "rst-needs-to-sysml",
                RICH_RST.as_bytes(),
                &rich(REDUCE)
            )),
            ("req_sysml_list", Disposition::Unsupported)
        );
        let listless = RICH_RST.replace("   :platforms: bench; vehicle\n", "");
        assert_eq!(
            code(run("rst-needs-to-sysml", listless.as_bytes(), &exclude)),
            ("req_loss_unselected", Disposition::Unsupported)
        );
        let model = text(done(
            "rst-needs-to-sysml",
            listless.as_bytes(),
            &rich(REDUCE),
        ));
        for expected in [
            "requirement <'RICH-R01'> 'First' {",
            " * The unit shall start soon and report state().",
            " * on the bench",
            " * in the vehicle",
            "attribute 'due' = \"2027-03-01T10:00:00Z\";",
            "attribute 'effort' = 2.5;",
            "attribute 'safety' = true;",
            "package 'Details' {",
            "verify 'RICH-SRS'::'RICH-R01';",
            "verify 'RICH-SRS'::'Details'::'RICH-R02';",
        ] {
            assert!(model.contains(expected), "{expected}\n{model}");
        }
    }

    #[test]
    fn tables_are_held_to_the_conversions() {
        let (exclude, reduce) = (Bound::lock(EXCLUDE), Bound::lock(REDUCE));
        let bounded = Bound {
            mapping: BOUNDED.to_vec(),
            ..Bound::lock(REDUCE)
        };
        let (reqif, rst, sysml) = (
            example("lock.reqif"),
            example("lock.rst"),
            example("sysml/lock.sysml"),
        );
        let listless = RICH_RST.replace("   :platforms: bench; vehicle\n", "");
        let rich_reqif = done("rst-needs-to-reqif", RICH_RST.as_bytes(), &rich(EXCLUDE));
        // Completed conversions: (mode, source, resources, plain). Every kind pair a plain text produces at one address is a rule of the table.
        // A text of several blocks is re-addressed: ReqIF holds it in one `div` and RST and SysML hold the blocks themselves, so the
        // positions below the text shift by one level and the two trees pair other kinds at one address. Those pairs are listed, not ruled.
        let completed: [(&str, &[u8], &Bound, bool); 9] = [
            ("reqif-to-rst-needs", &reqif, &exclude, true),
            ("reqif-to-rst-needs", &rich_reqif, &rich(EXCLUDE), false),
            ("rst-needs-to-reqif", &rst, &exclude, true),
            (
                "rst-needs-to-reqif",
                RICH_RST.as_bytes(),
                &rich(EXCLUDE),
                false,
            ),
            ("reqif-to-sysml", &reqif, &reduce, true),
            ("sysml-to-reqif", &sysml, &bounded, true),
            ("rst-needs-to-sysml", &rst, &reduce, true),
            (
                "rst-needs-to-sysml",
                listless.as_bytes(),
                &rich(REDUCE),
                false,
            ),
            ("sysml-to-rst-needs", &sysml, &exclude, true),
        ];
        let mut fired: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
        let mut unruled: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        let mut shifted: BTreeMap<&str, BTreeSet<(String, String)>> = BTreeMap::new();
        for (mode, source, bound, plain) in completed {
            let (_, from, to) = MODES.iter().find(|(id, ..)| *id == mode).unwrap();
            let output = done(mode, source, bound);
            let mut undeclared = BTreeSet::new();
            let found = held(
                mode,
                &tree(*from, source, bound),
                &tree(*to, &output, bound),
                fired.entry(mode).or_default(),
                unruled.entry(mode).or_default(),
                &mut undeclared,
            );
            if plain {
                assert_eq!(
                    undeclared,
                    BTreeSet::new(),
                    "{mode}: a kind pair the table does not declare"
                );
            } else {
                shifted.entry(mode).or_default().extend(undeclared);
            }
            println!(
                "{mode}: {} of {} typed values at their address, {} of {} leaves with the same value",
                found.carried, found.source, found.same_value, found.leaves
            );
            // Absence law: nothing starts in a target that demands nothing, but for what stands at another address there (the blocks of a text, the heading
            // of a heading object); into ReqIF what starts is the derivation, the foreign identifier and the wrapper of several blocks.
            if !plain { /* a text of several blocks and a heading object stand at other addresses: their starts are those */
            } else if *to != Profile::Reqif {
                assert!(
                    found
                        .started
                        .iter()
                        .all(|address| address.contains("/text/")
                            || address.ends_with("/heading")
                            || address.ends_with("/label")),
                    "{mode}: {:?}",
                    found.started
                );
            } else {
                assert!(
                    found.started.iter().all(|address| address == "/reqif"
                        || address.starts_with("/reqif/")
                        || address.contains("/reqif")
                        || address.ends_with("/ReqIF.ForeignID")
                        || address.ends_with("/attributes")
                        || address.ends_with("/type")
                        || address.contains("/text/")
                        || address.contains("/items/RICH-SUB")
                        || address.ends_with("/item")),
                    "{mode}: {:?}",
                    found.started
                );
            }
            // The writer is the reader's normal form.
            assert_eq!(normal(*to, &output, bound), output, "{mode}");
        }
        // Refusals: (mode, source, resources, code). Each is declared by its table, by its own row or by its family.
        let no_loss = Bound {
            loss: Vec::new(),
            ..Bound::lock(EXCLUDE)
        };
        let config = |edit: &dyn Fn(String) -> String| Bound {
            config: edit(text(example("ubproject.toml"))).into_bytes(),
            ..Bound::lock(REDUCE)
        };
        let mapping = |source: &str| Bound {
            mapping: source.as_bytes().to_vec(),
            ..Bound::lock(REDUCE)
        };
        let lock = |from: &str, to: &str| {
            let edited = text(reqif.clone()).replace(from, to);
            assert_ne!(edited.as_bytes(), reqif.as_slice(), "{from}");
            edited.into_bytes()
        };
        let need = |from: &str, to: &str| {
            let edited = text(rst.clone()).replace(from, to);
            assert_ne!(edited.as_bytes(), rst.as_slice(), "{from}");
            edited.into_bytes()
        };
        let model = |from: &str, to: &str| {
            let edited = text(sysml.clone()).replace(from, to);
            assert_ne!(edited.as_bytes(), sysml.as_slice(), "{from}");
            edited.into_bytes()
        };
        let timeless = r#"{"format":"regen.requirements-mapping/1","reqif":{"source_tool":"t","title":"t","string_max_length":4000}}"#;
        let boundless = r#"{"format":"regen.requirements-mapping/1","reqif":{"timestamp":"2026-11-11T09:00:00Z","source_tool":"t","title":"t"}}"#;
        let unmapped = r#"{"format":"regen.requirements-mapping/1"}"#;
        let part = r#"{"format":"regen.requirements-mapping/1","sysml":{"types":{"req":"requirement","test":"part"},"links":{"verifies":"verify"}}}"#;
        let dropped_case = r#"{"format":"regen.requirements-mapping/1","sysml":{"types":{"req":"requirement","test":null},"links":{"verifies":"verify"}}}"#;
        let refused: Vec<(&str, Vec<u8>, Bound, &str)> = vec![
            (
                "reqif-to-rst-needs",
                reqif.clone(),
                config(&|toml| toml.replace("^[A-Za-z][A-Za-z0-9_-]*$", "^[A-Z]+$")),
                "reqif_needs_id",
            ),
            (
                "reqif-to-rst-needs",
                reqif.clone(),
                config(&|toml| {
                    toml.replace(
                        "[needs.types.test]\ntitle = \"Verification case\"\nprefix = \"T_\"\n",
                        "[needs.types.spec]\ntitle = \"Specification\"\nprefix = \"S_\"\n",
                    )
                }),
                "reqif_needs_type",
            ),
            (
                "reqif-to-rst-needs",
                reqif.clone(),
                config(&|toml| {
                    toml.replace(
                        "[needs.fields.scope]\nnullable = true\nschema = { type = \"string\" }\n",
                        "",
                    )
                }),
                "reqif_needs_field",
            ),
            (
                "reqif-to-rst-needs",
                reqif.clone(),
                config(&|toml| toml.replace("[needs.links.verifies]", "[needs.links.checks]")),
                "reqif_needs_link_type",
            ),
            (
                "reqif-to-rst-needs",
                example("reqif/values.reqif"),
                Bound::lock(REDUCE),
                "reqif_needs_markup_value",
            ),
            (
                "reqif-to-rst-needs",
                lock(
                    "<xhtml:b>once</xhtml:b>",
                    "<xhtml:object data=\"once.png\"/>",
                ),
                Bound::lock(REDUCE),
                "reqif_rst_text_construct",
            ),
            (
                "reqif-to-rst-needs",
                lock(
                    "<xhtml:b>once</xhtml:b>",
                    "<xhtml:a href=\"javascript:alert(1)\">once</xhtml:a>",
                ),
                Bound::lock(REDUCE),
                "reqif_rst_link_scheme",
            ),
            (
                "reqif-to-rst-needs",
                example("reqif/accepted.reqif"),
                Bound::lock(REDUCE),
                "req_rst_item_placement",
            ),
            (
                "reqif-to-rst-needs",
                reqif.clone(),
                config(&|toml| toml.replace("title_optional = true", "title_optional = false")),
                "req_needs_title_missing",
            ),
            (
                "reqif-to-rst-needs",
                lock("THE-VALUE=\"2\"", "THE-VALUE=\"7\""),
                config(&|toml| {
                    toml.replace(
                        "type = \"integer\", minimum = 0, maximum = 9",
                        "type = \"boolean\"",
                    )
                }),
                "req_needs_value",
            ),
            (
                "reqif-to-rst-needs",
                reqif.clone(),
                no_loss,
                "req_loss_unselected",
            ),
            (
                "reqif-to-rst-needs",
                lock("<xhtml:b>once</xhtml:b>", "<xhtml:span>once</xhtml:span>"),
                Bound::lock(EXCLUDE),
                "req_loss_unselected",
            ),
            (
                "reqif-to-rst-needs",
                example("reqif/full.reqif"),
                Bound::lock(EXCLUDE),
                "req_loss_unselected",
            ),
            (
                "rst-needs-to-reqif",
                need(":id: LOCK-R01", ":id: 1LOCK"),
                config(&|toml| toml.replace("^[A-Za-z][A-Za-z0-9_-]*$", "^[A-Za-z0-9_-]*$")),
                "needs_reqif_identifier",
            ),
            (
                "rst-needs-to-reqif",
                need(".. _LOCK-SRS:\n\n", ""),
                Bound::lock(REDUCE),
                "needs_reqif_identifier",
            ),
            (
                "rst-needs-to-reqif",
                need("**once**", ":ref:`once`"),
                Bound::lock(EXCLUDE),
                "rst_reqif_text_construct",
            ),
            (
                "rst-needs-to-reqif",
                need(
                    ":verifies: LOCK-R01; LOCK-R02",
                    ":verifies: LOCK-R01[status == \"approved\"]",
                ),
                Bound::lock(REDUCE),
                "needs_link_condition",
            ),
            (
                "rst-needs-to-reqif",
                need(
                    "   The controller shall engage the lock within 200 ms of a lock command.\n",
                    "   The controller shall engage the lock.\n\n   .. note::\n\n      Soon.\n",
                ),
                Bound::lock(REDUCE),
                "rst_reqif_content_directive",
            ),
            (
                "rst-needs-to-reqif",
                rst.clone(),
                mapping(timeless),
                "req_reqif_timestamp",
            ),
            (
                "rst-needs-to-reqif",
                rst.clone(),
                mapping(boundless),
                "req_reqif_datatype_bounds",
            ),
            (
                "rst-needs-to-reqif",
                need(":priority: 2", ":priority: 12"),
                Bound::lock(REDUCE),
                "req_reqif_value",
            ),
            (
                "rst-needs-to-reqif",
                need(":id: LOCK-R02", ":id: header"),
                Bound::lock(REDUCE),
                "req_reqif_identifier_collision",
            ),
            (
                "rst-needs-to-reqif",
                need(
                    ":scope: host-tested; target qualification open",
                    ":scope: [[copy(\"status\")]]",
                ),
                Bound::lock(REDUCE),
                "rst_needs_dynamic_value",
            ),
            (
                "rst-needs-to-reqif",
                need(":status: draft", ":status: draft\n   :template: spec"),
                Bound::lock(REDUCE),
                "rst_needs_template",
            ),
            (
                "rst-needs-to-reqif",
                need(
                    ".. _LOCK-VER:",
                    ".. needextend:: LOCK-R01\n   :status: draft\n\n.. _LOCK-VER:",
                ),
                Bound::lock(REDUCE),
                "rst_needs_computed_directive",
            ),
            (
                "rst-needs-to-reqif",
                rst.clone(),
                Bound {
                    loss: EXCLUDE.to_vec(),
                    ..config(&|toml| {
                        toml.replace(
                            "[needs.fields.scope]\nnullable = true\n",
                            "[needs.fields.scope]\nnullable = true\ndefault = \"host\"\n",
                        )
                    })
                },
                "rst_needs_config_computed",
            ),
            (
                "rst-needs-to-reqif",
                need(
                    "Lock requirements\n=================\n\n",
                    "Lock requirements\n=================\n\nText outside.\n\n",
                ),
                Bound {
                    loss: REFUSE.to_vec(),
                    ..Bound::lock(REDUCE)
                },
                "req_loss_unselected",
            ),
            (
                "reqif-to-sysml",
                reqif.clone(),
                mapping(unmapped),
                "req_sysml_type",
            ),
            (
                "reqif-to-sysml",
                lock(
                    "<xhtml:div>Lock state report</xhtml:div>",
                    "<xhtml:div>LOCK-R01</xhtml:div>",
                ),
                Bound::lock(REDUCE),
                "req_sysml_name",
            ),
            (
                "reqif-to-sysml",
                lock("LONG-NAME=\"verifies\"", "LONG-NAME=\"covers\""),
                Bound::lock(REDUCE),
                "req_sysml_link_type",
            ),
            (
                "reqif-to-sysml",
                rich_reqif.clone(),
                rich(REDUCE),
                "req_sysml_list",
            ),
            (
                "reqif-to-sysml",
                example("reqif/values.reqif"),
                Bound::lock(REDUCE),
                "reqif_sysml_markup_value",
            ),
            (
                "reqif-to-sysml",
                lock("within 200 ms", "within */ 200 ms"),
                Bound::lock(REDUCE),
                "req_sysml_text_comment_end",
            ),
            (
                "reqif-to-sysml",
                reqif.clone(),
                mapping(dropped_case),
                "req_sysml_reference_undeclared",
            ),
            (
                "reqif-to-sysml",
                reqif.clone(),
                mapping(part),
                "req_sysml_verify_source",
            ),
            (
                "reqif-to-sysml",
                example("reqif/accepted.reqif"),
                Bound::lock(REDUCE),
                "req_sysml_item_placement",
            ),
            (
                "reqif-to-sysml",
                reqif.clone(),
                Bound {
                    loss: REFUSE.to_vec(),
                    ..Bound::lock(REDUCE)
                },
                "req_loss_unselected",
            ),
            (
                "sysml-to-reqif",
                example("sysml/carried.sysml"),
                Bound {
                    mapping: BOUNDED.to_vec(),
                    ..Bound::lock(REDUCE)
                },
                "sysml_opaque_requirement",
            ),
            (
                "sysml-to-reqif",
                example("sysml/trace.sysml"),
                Bound {
                    mapping: BOUNDED.to_vec(),
                    ..Bound::lock(REDUCE)
                },
                "sysml_reqif_identifier",
            ),
            (
                "sysml-to-reqif",
                sysml.clone(),
                mapping(timeless),
                "req_reqif_timestamp",
            ),
            (
                "sysml-to-reqif",
                sysml.clone(),
                Bound::lock(REDUCE),
                "req_reqif_datatype_bounds",
            ),
            (
                "sysml-to-reqif",
                example("sysml/trace.sysml"),
                Bound {
                    mapping: BOUNDED.to_vec(),
                    loss: REFUSE.to_vec(),
                    ..Bound::lock(REDUCE)
                },
                "req_loss_unselected",
            ),
            (
                "rst-needs-to-sysml",
                rst.clone(),
                mapping(unmapped),
                "req_sysml_type",
            ),
            (
                "rst-needs-to-sysml",
                need(".. req:: Lock state report", ".. req:: LOCK-R01"),
                Bound::lock(REDUCE),
                "req_sysml_name",
            ),
            (
                "rst-needs-to-sysml",
                need(":verifies: LOCK-R01; LOCK-R02", ":checks: LOCK-R01"),
                config(&|toml| toml.replace("[needs.links.verifies]", "[needs.links.checks]")),
                "req_sysml_link_type",
            ),
            (
                "rst-needs-to-sysml",
                RICH_RST.as_bytes().to_vec(),
                rich(REDUCE),
                "req_sysml_list",
            ),
            (
                "rst-needs-to-sysml",
                need(
                    ":verifies: LOCK-R01; LOCK-R02",
                    ":verifies: LOCK-R01[status == \"approved\"]",
                ),
                Bound::lock(REDUCE),
                "needs_link_condition",
            ),
            (
                "rst-needs-to-sysml",
                need(
                    "   The controller shall engage the lock within 200 ms of a lock command.\n",
                    "   The controller shall engage the lock.\n\n   .. note::\n\n      Soon.\n",
                ),
                Bound::lock(REDUCE),
                "rst_sysml_content_directive",
            ),
            (
                "rst-needs-to-sysml",
                need(
                    ":scope: host-tested; target qualification open",
                    ":scope: [[copy(\"status\")]]",
                ),
                Bound::lock(REDUCE),
                "rst_needs_dynamic_value",
            ),
            (
                "rst-needs-to-sysml",
                need(":status: draft", ":status: draft\n   :template: spec"),
                Bound::lock(REDUCE),
                "rst_needs_template",
            ),
            (
                "rst-needs-to-sysml",
                need(
                    ".. _LOCK-VER:",
                    ".. needextend:: LOCK-R01\n   :status: draft\n\n.. _LOCK-VER:",
                ),
                Bound::lock(REDUCE),
                "rst_needs_computed_directive",
            ),
            (
                "rst-needs-to-sysml",
                rst.clone(),
                Bound {
                    loss: EXCLUDE.to_vec(),
                    ..config(&|toml| {
                        toml.replace(
                            "[needs.fields.scope]\nnullable = true\n",
                            "[needs.fields.scope]\nnullable = true\ndefault = \"host\"\n",
                        )
                    })
                },
                "rst_needs_config_computed",
            ),
            (
                "rst-needs-to-sysml",
                rst.clone(),
                Bound::lock(EXCLUDE),
                "req_loss_unselected",
            ),
            (
                "rst-needs-to-sysml",
                need("within 200 ms", "within \\*/ 200 ms"),
                Bound::lock(REDUCE),
                "req_sysml_text_comment_end",
            ),
            (
                "sysml-to-rst-needs",
                sysml.clone(),
                config(&|toml| toml.replace("^[A-Za-z][A-Za-z0-9_-]*$", "^[A-Z]+$")),
                "sysml_needs_id",
            ),
            (
                "sysml-to-rst-needs",
                example("sysml/trace.sysml"),
                Bound::lock(REDUCE),
                "sysml_needs_type",
            ),
            (
                "sysml-to-rst-needs",
                sysml.clone(),
                config(&|toml| {
                    toml.replace(
                        "[needs.fields.scope]\nnullable = true\nschema = { type = \"string\" }\n",
                        "",
                    )
                }),
                "sysml_needs_field",
            ),
            (
                "sysml-to-rst-needs",
                sysml.clone(),
                config(&|toml| toml.replace("[needs.links.verifies]", "[needs.links.checks]")),
                "sysml_needs_link_type",
            ),
            (
                "sysml-to-rst-needs",
                example("sysml/carried.sysml"),
                Bound::lock(REDUCE),
                "sysml_opaque_requirement",
            ),
            (
                "sysml-to-rst-needs",
                sysml.clone(),
                config(&|toml| toml.replace("title_optional = true", "title_optional = false")),
                "req_needs_title_missing",
            ),
            (
                "sysml-to-rst-needs",
                model(
                    "attribute 'priority' = 2;",
                    "attribute 'priority' = \"two\";",
                ),
                Bound::lock(REDUCE),
                "req_needs_value",
            ),
            (
                "sysml-to-rst-needs",
                example("sysml/trace.sysml"),
                Bound {
                    loss: REFUSE.to_vec(),
                    ..Bound::lock(REDUCE)
                },
                "req_loss_unselected",
            ),
        ];
        let mut witnessed: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for (mode, input, bound, expected) in &refused {
            let error = run(mode, input, bound)
                .err()
                .unwrap_or_else(|| panic!("{mode}: {expected} is not refused"));
            assert_eq!(
                (error.code, error.disposition),
                (*expected, Disposition::Unsupported),
                "{mode}: {}",
                error.message
            );
            let table = table(mode);
            let rule = table.refusal(error.code).unwrap_or_else(|| {
                panic!(
                    "{mode} refuses with {}, which its table does not declare",
                    error.code
                )
            });
            let TableEffect::Refused { code: declared } = &table.rules[rule].effect else {
                unreachable!()
            };
            fired.entry(mode).or_default().insert(rule);
            witnessed.entry(mode).or_default().insert(declared.clone());
        }
        // Every refusal row has its witness. (An unresolved relation of a SysML file stays an opaque unit and refuses as one: no row declares more.)
        for (mode, ..) in MODES {
            assert_eq!(
                refusals(&table(mode))
                    .difference(&witnessed[mode])
                    .cloned()
                    .collect::<BTreeSet<String>>(),
                BTreeSet::new(),
                "{mode}"
            );
        }
        // The rules no witness here fires, by table: stated, so that a rule that starts or stops firing is seen.
        let unfired = |mode: &str| -> Vec<String> {
            let table = table(mode);
            table
                .rules
                .iter()
                .enumerate()
                .filter(|(index, rule)| {
                    rule.universe == "typed_values" && !fired[mode].contains(index)
                })
                .map(|(_, rule)| {
                    format!(
                        "{} {}",
                        rule.source
                            .as_ref()
                            .map_or("*".to_owned(), |source| source.join("/")),
                        match &rule.effect {
                            TableEffect::Mapped { target } => format!("to {}", target.join("/")),
                            TableEffect::Excluded => "excluded".to_owned(),
                            TableEffect::Refused { code } => code.clone(),
                        }
                    )
                })
                .collect()
        };
        // Stated, so that a change is seen. A heading object and its section, and the blocks of a text, stand at other addresses of the other
        // format: their kinds end at one address and start at another. Every table of a conversion that moves or drops them has a row that
        // excludes a unit of any kind (a joined run, a heading object or the key of a heading), so no kind ends without a rule here; which
        // value went where is the measurement's to say (`crates/regen-cli/tests/requirements_cases.rs`), from the moves and drops the conversions state.
        let kinds = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<BTreeSet<String>>()
        };
        assert_eq!(
            unruled,
            BTreeMap::from([
                ("reqif-to-rst-needs", kinds(&[])),
                ("rst-needs-to-reqif", kinds(&[])),
                ("reqif-to-sysml", kinds(&[])),
                ("sysml-to-reqif", kinds(&[])),
                ("rst-needs-to-sysml", kinds(&[])),
                ("sysml-to-rst-needs", kinds(&[]))
            ])
        );
        let pair = |from: &str, to: &str| BTreeSet::from([(from.to_owned(), to.to_owned())]);
        assert_eq!(
            shifted,
            BTreeMap::from([
                (
                    "reqif-to-rst-needs",
                    pair("reqif/text-node", "rst/text-run")
                ),
                (
                    "rst-needs-to-reqif",
                    pair("rst/text-run", "reqif/text-node")
                ),
                (
                    "rst-needs-to-sysml",
                    pair("rst/text-node", "sysml/text-run")
                )
            ])
        );
        for (mode, ..) in MODES {
            println!(
                "{mode}: {} of {} typed-value rules fired; unfired: {:?}",
                table(mode)
                    .rules
                    .iter()
                    .filter(|rule| rule.universe == "typed_values")
                    .count()
                    - unfired(mode).len(),
                table(mode)
                    .rules
                    .iter()
                    .filter(|rule| rule.universe == "typed_values")
                    .count(),
                unfired(mode)
            );
        }
    }

    #[test]
    fn round_trips_hold_as_declared() {
        let (exclude, reduce) = (Bound::lock(EXCLUDE), Bound::lock(REDUCE));
        let bounded = Bound {
            mapping: BOUNDED.to_vec(),
            ..Bound::lock(EXCLUDE)
        };
        let (reqif, rst, sysml) = (
            example("lock.reqif"),
            example("lock.rst"),
            example("sysml/lock.sysml"),
        );
        // The declarations of the tables are those of the conversion registry.
        for (mode, inverse, preformatted, otherwise) in [
            (
                "reqif-to-rst-needs",
                Some("rst-needs-to-reqif"),
                "none",
                "none",
            ),
            (
                "rst-needs-to-reqif",
                Some("reqif-to-rst-needs"),
                "bytes",
                "rst-needs-values",
            ),
            (
                "sysml-to-reqif",
                Some("reqif-to-sysml"),
                "bytes",
                "sysml-values",
            ),
            (
                "sysml-to-rst-needs",
                Some("rst-needs-to-sysml"),
                "bytes",
                "sysml-values",
            ),
            ("reqif-to-sysml", None, "", ""),
            ("rst-needs-to-sysml", None, "", ""),
            ("reqif-to-needs-config", None, "", ""),
        ] {
            let table = table(mode);
            assert_eq!(
                table.round_trip.as_ref().map(|trip| (
                    trip.inverse.as_str(),
                    trip.preformatted.as_str(),
                    trip.otherwise.as_str()
                )),
                inverse.map(|inverse| (inverse, preformatted, otherwise)),
                "{mode}"
            );
        }
        // rst-needs-to-reqif, preformatted: bytes. Otherwise: rst-needs-values, here on a spelling the writer does not use.
        assert_eq!(
            done(
                "reqif-to-rst-needs",
                &done("rst-needs-to-reqif", &rst, &exclude),
                &exclude
            ),
            rst
        );
        let respelled = text(rst.clone())
            .replace("=================", "*****************")
            .replace(
                ":verifies: LOCK-R01; LOCK-R02",
                ":verifies: LOCK-R01, LOCK-R02",
            )
            .replace("lock within 200 ms", "lock\n   within 200 ms");
        assert_ne!(respelled.as_bytes(), rst.as_slice());
        let returned = done(
            "reqif-to-rst-needs",
            &done("rst-needs-to-reqif", respelled.as_bytes(), &exclude),
            &exclude,
        );
        assert!(
            returned != respelled.as_bytes()
                && regen_formats::measure::laws::values_equal_in(
                    Profile::RstNeeds,
                    respelled.as_bytes(),
                    &returned,
                    &exclude.context(),
                    &limits(),
                    &NeverCancel
                )
                .unwrap()
        );
        // Its exception: content outside need directives and section titles does not return.
        let outside = text(rst.clone()).replace(
            "Lock verification\n=================\n\n",
            "Lock verification\n=================\n\nText outside every need.\n\n",
        );
        assert_eq!(
            done(
                "reqif-to-rst-needs",
                &done("rst-needs-to-reqif", outside.as_bytes(), &exclude),
                &exclude
            ),
            rst
        );
        // reqif-to-rst-needs declares no relation in general: a file of another derivation does not return. Its exception: one whose residue is the derivation does, to the byte.
        let canonical = normal(Profile::Reqif, &reqif, &exclude);
        assert_eq!(
            done(
                "rst-needs-to-reqif",
                &done("reqif-to-rst-needs", &canonical, &exclude),
                &exclude
            ),
            canonical
        );
        let foreign = text(canonical.clone())
            .replace(
                "IDENTIFIER=\"rel.verifies.test_lock_engages_within_200_ms.LOCK-R01\"",
                "IDENTIFIER=\"_4f2a\"",
            )
            .replace(
                ">rel.verifies.test_lock_engages_within_200_ms.LOCK-R01<",
                ">_4f2a<",
            );
        let back = done(
            "rst-needs-to-reqif",
            &done("reqif-to-rst-needs", foreign.as_bytes(), &exclude),
            &exclude,
        );
        assert!(
            back == canonical && back != foreign.as_bytes(),
            "a foreign relation identifier is re-derived, not restored"
        );
        // sysml-to-reqif and sysml-to-rst-needs, preformatted: bytes. Otherwise: sysml-values.
        assert_eq!(
            done(
                "reqif-to-sysml",
                &done("sysml-to-reqif", &sysml, &bounded),
                &bounded
            ),
            sysml
        );
        assert_eq!(
            done(
                "rst-needs-to-sysml",
                &done("sysml-to-rst-needs", &sysml, &exclude),
                &exclude
            ),
            sysml
        );
        let handmade = example("lock.sysml");
        assert_ne!(handmade, sysml);
        for returned in [
            done(
                "reqif-to-sysml",
                &done("sysml-to-reqif", &handmade, &bounded),
                &bounded,
            ),
            done(
                "rst-needs-to-sysml",
                &done("sysml-to-rst-needs", &handmade, &exclude),
                &exclude,
            ),
        ] {
            assert!(
                regen_formats::measure::laws::values_equal_in(
                    Profile::Sysml,
                    &handmade,
                    &returned,
                    &exclude.context(),
                    &limits(),
                    &NeverCancel
                )
                .unwrap()
            );
        }
        // Into SysML there is no way back: the bold run is gone, and nothing restores it.
        let model = done("reqif-to-sysml", &reqif, &reduce);
        assert!(
            !text(done(
                "sysml-to-reqif",
                &model,
                &Bound {
                    mapping: BOUNDED.to_vec(),
                    ..Bound::lock(REDUCE)
                }
            ))
            .contains("<xhtml:b>")
        );
        // No two different sources, one output: where a conversion declares an inverse, a changed value changes the output.
        for (mode, source, bound, from, to) in [
            ("rst-needs-to-reqif", &rst, &exclude, "200 ms", "250 ms"),
            ("sysml-to-reqif", &sysml, &bounded, "200 ms", "250 ms"),
            (
                "sysml-to-rst-needs",
                &sysml,
                &exclude,
                "'LOCK-R02'",
                "'LOCK-R03'",
            ),
            (
                "reqif-to-rst-needs",
                &canonical,
                &exclude,
                "LOCK-R02",
                "LOCK-R03",
            ),
        ] {
            let changed = text(source.clone()).replace(from, to);
            assert_ne!(
                done(mode, changed.as_bytes(), bound),
                done(mode, source, bound),
                "{mode}"
            );
        }
    }

    /// Records in the shape of the four example projects, with synthetic text: identifiers of each project's pattern, a test name of 51 characters,
    /// a requirement with four cases, a case that verifies two requirements, a recorded run with an exit code and the cases that passed in it.
    const PROJECT: &str = r#"{"requirements":[{"id":"REQ-R01","text":"Synthetic requirement one; with a semicolon, a comma and a/b.","verification":["test_a","test_b","test_c","test_public_metrics_reject_unimplemented_correction"],"scope":"host-tested; target qualification open","status":"proposed"},
        {"id":"AUTO-SW-001","text":"Synthetic requirement two.","verification":"test_a","scope":"software","status":"proposed"},{"id":"RT-OS-004","text":"Synthetic requirement three.","verification":["test_d"],"scope":"software","status":"proposed"},
        {"id":"AMR-R09","text":"Synthetic requirement four, without a recorded result.","verification":["test_e"],"scope":"software","status":"proposed"}],
        "runs":[{"project":"synthetic","exit_code":77,"status":"unavailable","started_utc":"2026-11-06T19:32:19.816628+00:00","passed_tests":["test_a","test_b"]}]}"#;
    const PROJECT_RECORDS: &str = r#"{"format":"regen.records-mapping/1","sets":[{"records":"/requirements","type":"req","id":"id","text":"text","links":{"verification":{"type":"verifies","direction":"incoming","endpoints":{"mint":"test"}}},"attributes":{"scope":"string","status":"string"},"document":{"id":"SYN-SRS","title":"Software requirements"}},
        {"records":"/runs","type":"run","id":"project","attributes":{"exit_code":"integer","status":"string","started_utc":"date"},"links":{"passed_tests":{"type":"passed","direction":"incoming","endpoints":{"mint":"test"}}},"document":{"id":"SYN-EVD","title":"Recorded runs"}}],"minted":{"test":{"document":{"id":"SYN-VER","title":"Verification cases"}}}}"#;
    const PROJECT_CONFIG: &str = "[needs]\nid_required = true\nid_regex = \"^[A-Za-z][A-Za-z0-9_-]*$\"\ntitle_optional = true\n\n[needs.types.req]\ntitle = \"Requirement\"\nprefix = \"R_\"\n\n[needs.types.test]\ntitle = \"Verification case\"\nprefix = \"T_\"\n\n[needs.types.run]\ntitle = \"Recorded run\"\nprefix = \"E_\"\n\n[needs.fields.status]\nschema = { enum = [\"proposed\", \"unavailable\"] }\n\n[needs.fields.scope]\nnullable = true\nschema = { enum = [\"host-tested; target qualification open\", \"software\"] }\n\n[needs.fields.exit_code]\nnullable = true\nschema = { type = \"integer\", minimum = 0, maximum = 255 }\n\n[needs.fields.started_utc]\nnullable = true\nschema = { type = \"string\", format = \"date-time\" }\n\n[needs.links.verifies]\nincoming = \"is verified by\"\noutgoing = \"verifies\"\n\n[needs.links.passed]\nincoming = \"recorded passes\"\noutgoing = \"passed in\"\n";
    const PROJECT_MAPPING: &str = r#"{"format":"regen.requirements-mapping/1","reqif":{"timestamp":"2026-11-06T19:32:20.134430+00:00","source_tool":"synthetic","title":"Synthetic project","string_max_length":4000},"sysml":{"types":{"req":"requirement","test":"verification","run":null},"links":{"verifies":"verify","passed":null}}}"#;

    #[test]
    fn what_the_example_projects_need_holds_through_every_chain() {
        let bound = Bound {
            config: PROJECT_CONFIG.as_bytes().to_vec(),
            mapping: PROJECT_MAPPING.as_bytes().to_vec(),
            loss: EXCLUDE.to_vec(),
        };
        let identifiers = [
            "REQ-R01",
            "AUTO-SW-001",
            "RT-OS-004",
            "AMR-R09",
            "synthetic",
            "test_a",
            "test_b",
            "test_c",
            "test_public_metrics_reject_unimplemented_correction",
            "test_d",
            "test_e",
        ];
        assert_eq!(identifiers[8].len(), 51);
        // Counted by hand from PROJECT: 4 requirements, 1 run, 6 cases; 7 verifies (4 + 1 + 1 + 1), 2 recorded passes.
        let expected: BTreeSet<(String, String, String)> = [
            ("verifies", "test_a", "REQ-R01"),
            ("verifies", "test_b", "REQ-R01"),
            ("verifies", "test_c", "REQ-R01"),
            (
                "verifies",
                "test_public_metrics_reject_unimplemented_correction",
                "REQ-R01",
            ),
            ("verifies", "test_a", "AUTO-SW-001"),
            ("verifies", "test_d", "RT-OS-004"),
            ("verifies", "test_e", "AMR-R09"),
            ("passed", "test_a", "synthetic"),
            ("passed", "test_b", "synthetic"),
        ]
        .into_iter()
        .map(|(kind, source, target)| (kind.to_owned(), source.to_owned(), target.to_owned()))
        .collect();
        // The one-off production: records, the view, the RST file.
        let as_view = to_view(PROJECT.as_bytes(), PROJECT_RECORDS.as_bytes()).unwrap();
        let rst = convert(
            "json-to-rst-needs-checked",
            Profile::Json,
            Profile::RstNeeds,
            &as_view,
            &bound.context(),
        )
        .unwrap_or_else(|error| panic!("{}: {}", error.code, error.message));
        // The chains: RST into ReqIF, back into RST, into SysML; ReqIF into SysML; each read back.
        let reqif = done("rst-needs-to-reqif", &rst, &bound);
        let returned = done("reqif-to-rst-needs", &reqif, &bound);
        let (model, modelled) = (
            done("reqif-to-sysml", &reqif, &bound),
            done("rst-needs-to-sysml", &rst, &bound),
        );
        assert_eq!(returned, rst, "RST, ReqIF, RST: bytes");
        assert_eq!(
            done("rst-needs-to-reqif", &returned, &bound),
            reqif,
            "ReqIF, RST, ReqIF: bytes"
        );
        assert_eq!(
            model, modelled,
            "the model is the same from either requirements format"
        );
        for (label, profile, bytes) in [
            ("rst", Profile::RstNeeds, &rst),
            ("reqif", Profile::Reqif, &reqif),
            ("returned rst", Profile::RstNeeds, &returned),
        ] {
            let found = view(profile, bytes, &bound);
            // Identifiers verbatim, in order; every link with its multiplicity; no title anywhere.
            assert_eq!(ids(&found), identifiers, "{label}");
            assert_eq!(links(&found), expected, "{label}");
            assert!(
                found.items.iter().all(|item| item.title.is_none()),
                "{label}: no title is invented"
            );
            // Absent stays absent: the requirement without a recorded result has none, a case holds nothing but its identity.
            let case = found
                .items
                .iter()
                .find(|item| item.id.value == "test_e")
                .unwrap();
            assert!(
                case.text.is_none()
                    && case
                        .attributes
                        .iter()
                        .all(|attribute| attribute.name.value == "ReqIF.ForeignID"),
                "{label}"
            );
            assert!(
                !links(&found)
                    .iter()
                    .any(|(kind, source, _)| kind == "passed" && source == "test_e"),
                "{label}"
            );
            // One identifier-keyed address a requirement, in every format.
            let addresses = elements(&tree(profile, bytes, &bound));
            for address in [
                "/items/REQ-R01/text",
                "/items/AMR-R09/attributes/status",
                "/links/verifies/test_public_metrics_reject_unimplemented_correction/REQ-R01",
                "/links/passed/test_a/synthetic",
                "/items/synthetic/attributes/exit_code",
            ] {
                assert!(
                    addresses.contains_key(&(address.to_owned(), false)),
                    "{label}: {address}"
                );
            }
        }
        // Values with `;`, `,` and `/` inside stay one value; the integer and the date keep their kind through ReqIF.
        let exchanged = text(reqif.clone());
        for expected in [
            "Synthetic requirement one; with a semicolon, a comma and a/b.",
            "LONG-NAME=\"host-tested; target qualification open\"",
            "<ATTRIBUTE-VALUE-INTEGER THE-VALUE=\"77\">",
            "<ATTRIBUTE-VALUE-DATE THE-VALUE=\"2026-11-06T19:32:19.816628+00:00\">",
            "IDENTIFIER=\"rel.passed.test_a.synthetic\"",
            "<RELATION-GROUP IDENTIFIER=\"rg.SYN-VER.SYN-SRS\"",
            "<RELATION-GROUP IDENTIFIER=\"rg.SYN-VER.SYN-EVD\"",
            "LAST-CHANGE=\"2026-11-06T19:32:20.134430+00:00\"",
        ] {
            assert!(exchanged.contains(expected), "{expected}");
        }
        // The model: requirements and cases by identifier, every verify link, and nothing of the recorded run. No verdict, result or method is written.
        let found = view(Profile::Sysml, &model, &bound);
        assert_eq!(
            ids(&found),
            identifiers
                .iter()
                .filter(|id| **id != "synthetic")
                .copied()
                .collect::<Vec<_>>()
        );
        assert_eq!(
            links(&found),
            expected
                .iter()
                .filter(|(kind, ..)| kind == "verifies")
                .cloned()
                .collect()
        );
        let notation = text(model.clone());
        for absent in [
            "synthetic",
            "passed",
            "exit_code",
            "unavailable",
            "VerdictKind",
            "verdict",
            "return",
            "VerificationMethod",
            "2026-11-06",
        ] {
            assert!(!notation.contains(absent), "{absent}\n{notation}");
        }
        assert!(
            notation.contains("requirement <'REQ-R01'> {")
                && notation.contains(
                    "verification <'test_public_metrics_reject_unimplemented_correction'> {"
                )
                && notation.contains(
                    "doc /* Synthetic requirement one; with a semicolon, a comma and a/b. */"
                )
        );
        // What the model step dropped is stated: the run, its links and its attributes under the mapping; ReqIF's own under the residue policy.
        let (_, losses) = requirements::convert::run_recorded(
            "reqif-to-sysml",
            Profile::Reqif,
            Profile::Sysml,
            &reqif,
            &bound.context(),
            &limits(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(
            (
                losses.policy_of("/items/synthetic/attributes/exit_code"),
                losses.policy_of("/links/passed/test_a/synthetic"),
                losses.policy_of("/reqif/header/title"),
                losses.policy_of("/items/REQ-R01/attributes/ReqIF.ForeignID"),
                losses.policy_of("/items/REQ-R01/text/0/c/0")
            ),
            (
                Some("mapping-exclusion"),
                Some("mapping-exclusion"),
                Some("format-residue-loss"),
                Some("format-residue-loss"),
                None
            )
        );
        // Accounting: every typed value of the ReqIF source stands at its address in the target or is stated as dropped with its policy. Nothing ends unstated.
        for (mode, to, output) in [
            ("reqif-to-sysml", Profile::Sysml, &model),
            ("reqif-to-rst-needs", Profile::RstNeeds, &returned),
        ] {
            let (_, stated) = requirements::convert::run_recorded(
                mode,
                Profile::Reqif,
                to,
                &reqif,
                &bound.context(),
                &limits(),
                &NeverCancel,
            )
            .unwrap();
            let (from, into) = (
                elements(&tree(Profile::Reqif, &reqif, &bound)),
                elements(&tree(to, output, &bound)),
            );
            let unstated: Vec<&String> = from
                .keys()
                .filter(|key| !into.contains_key(*key) && stated.policy_of(&key.0).is_none())
                .map(|(address, _)| address)
                .collect();
            assert_eq!(unstated, Vec::<&String>::new(), "{mode}");
        }
        // The statements reach the run through the context, one for each dropped address.
        let sink = regen_formats::Exclusions::default();
        convert(
            "reqif-to-sysml",
            Profile::Reqif,
            Profile::Sysml,
            &reqif,
            &Context {
                excluded: Some(&sink),
                ..bound.context()
            },
        )
        .unwrap();
        let stated = sink.take();
        assert_eq!(
            (
                stated.get("/items/synthetic").map(String::as_str),
                stated.get("/reqif").map(String::as_str),
                stated.len()
            ),
            (
                Some("mapping-exclusion"),
                Some("format-residue-loss"),
                losses
                    .dropped
                    .iter()
                    .map(|dropped| &dropped.address)
                    .collect::<BTreeSet<_>>()
                    .len()
            )
        );
        // Back to the project's records: from the returned RST and from the ReqIF read-back. Member order is the mapping's; a single case returns as an array of one.
        let records_of = |profile: Profile, mode: &str, bytes: &[u8]| {
            text(
                to_records(
                    &convert(mode, profile, Profile::Json, bytes, &bound.context()).unwrap(),
                    PROJECT_RECORDS.as_bytes(),
                )
                .unwrap_or_else(|error| panic!("{mode}: {}: {}", error.code, error.message)),
            )
        };
        let expected_records = json(PROJECT.as_bytes())
            .replace(r#""verification":"test_a""#, r#""verification":["test_a"]"#);
        assert_eq!(
            records_of(Profile::RstNeeds, "rst-needs-to-json-checked", &returned),
            expected_records
        );
        assert_eq!(
            records_of(Profile::Reqif, "reqif-to-json-checked", &reqif),
            expected_records
        );
    }

    #[test]
    fn values_are_held_to_the_bounds_the_derivation_declares() {
        // A conversion into ReqIF writes each datatype with the bounds it declares, from the field's schema or the mapping. Nothing behind it
        // checks them: the ReqIF reader and writer carry a value outside its bounds, since a schema-valid file may hold one. So this is the check.
        let config = format!(
            "{RICH_CONFIG}\n[needs.fields.note]\nnullable = true\nschema = {{ type = \"string\", maxLength = 5 }}\n\n[needs.fields.count]\nnullable = true\nschema = {{ type = \"integer\" }}\n"
        );
        let bound = Bound {
            config: config.into_bytes(),
            mapping: BOUNDED.to_vec(),
            loss: EXCLUDE.to_vec(),
        };
        let need = |option: &str| {
            format!(
                ".. _B-SRS:\n\nBounds\n======\n\n.. req::\n   :id: B-R01\n   :status: draft\n   {option}\n"
            )
        };
        // (option, value, accepted): each bound itself is accepted, one past it is refused at the value.
        for (option, value, accepted) in [
            // A string against MAX-LENGTH 5 of its schema, counted in characters.
            ("note", "abcde", true),
            ("note", "\u{e4}\u{f6}\u{fc}\u{df}\u{e9}", true),
            ("note", "abcdef", false),
            // An integer against MIN 0 and MAX 9 of its schema.
            ("priority", "0", true),
            ("priority", "9", true),
            ("priority", "-1", false),
            ("priority", "10", false),
            // A real against MIN 0 and MAX 100 of its schema.
            ("effort", "0", true),
            ("effort", "100", true),
            ("effort", "99.999", true),
            ("effort", "-0.001", false),
            ("effort", "100.001", false),
            // An integer whose schema states no bounds takes those of the mapping: -9 and 9.
            ("count", "-9", true),
            ("count", "9", true),
            ("count", "-10", false),
            ("count", "10", false),
        ] {
            let input = need(&format!(":{option}: {value}"));
            match run("rst-needs-to-reqif", input.as_bytes(), &bound) {
                Ok(output) => {
                    assert!(
                        accepted,
                        "{option} {value} lies outside its bounds and was written"
                    );
                    assert!(
                        text(output).contains(&format!("THE-VALUE=\"{value}\"")),
                        "{option} {value}"
                    );
                }
                Err(error) => {
                    assert!(
                        !accepted,
                        "{option} {value}: {} {}",
                        error.code, error.message
                    );
                    assert_eq!(
                        (error.code, error.disposition, error.offset),
                        (
                            "req_reqif_value",
                            Disposition::Unsupported,
                            Some(input.rfind(value).unwrap() as u64)
                        ),
                        "{option} {value}: refused at the value"
                    );
                }
            }
        }
        // The item key written as ReqIF.ForeignID is a string of the mapping's MAX-LENGTH.
        let short = Bound {
            mapping: text(BOUNDED.to_vec())
                .replace("\"string_max_length\":4000", "\"string_max_length\":4")
                .into_bytes(),
            ..Bound {
                config: bound.config.clone(),
                mapping: Vec::new(),
                loss: EXCLUDE.to_vec(),
            }
        };
        assert_eq!(
            code(run(
                "rst-needs-to-reqif",
                need(":priority: 1").as_bytes(),
                &short
            )),
            ("req_reqif_value", Disposition::Unsupported)
        );
        // Kinds without bounds are held to nothing: a boolean, a date, an enumeration value.
        assert_eq!(
            code(run(
                "rst-needs-to-reqif",
                need(":safety: true\n   :due: 9999-12-31T23:59:59Z").as_bytes(),
                &bound
            ))
            .0,
            "completed"
        );
        // A kind ReqIF demands bounds for, with none stated anywhere: refused, never written with invented ones.
        let boundless = Bound { mapping: br#"{"format":"regen.requirements-mapping/1","reqif":{"timestamp":"2026-11-11T09:00:00Z","source_tool":"t","title":"t","string_max_length":4000}}"#.to_vec(), ..Bound { config: bound.config.clone(), mapping: Vec::new(), loss: EXCLUDE.to_vec() } };
        assert_eq!(
            code(run(
                "rst-needs-to-reqif",
                need(":count: 1").as_bytes(),
                &boundless
            )),
            ("req_reqif_datatype_bounds", Disposition::Unsupported)
        );
        assert_eq!(
            code(run(
                "rst-needs-to-reqif",
                need(":priority: 1").as_bytes(),
                &boundless
            ))
            .0,
            "completed",
            "the schema of the field states the bounds"
        );
    }

    #[test]
    fn a_definition_keyed_by_its_identifier_is_named_by_the_mapping_or_refused() {
        // A ReqIF document may leave a spec type, an attribute definition, a relation type or an enumeration value without a LONG-NAME: the view then
        // keys it by its IDENTIFIER and says so. An identifier is no name: the mapping says which name it is, or the conversion refuses.
        let reqif = text(example("lock.reqif"));
        let strip = |from: &str| {
            let edited = reqif.replace(
                from,
                &from.replace(
                    &from[from.find(" LONG-NAME=").unwrap()..from.rfind(" LAST-CHANGE").unwrap()],
                    "",
                ),
            );
            assert_ne!(edited, reqif, "{from}");
            edited.into_bytes()
        };
        let mapped = |entry: &str| Bound {
            mapping: text(example("mapping.json"))
                .replace(
                    "\"foreign_id\": \"write\"",
                    &format!("\"foreign_id\": \"write\", {entry}"),
                )
                .into_bytes(),
            ..Bound::lock(REDUCE)
        };
        let unnamed_type =
            strip("<SPEC-OBJECT-TYPE IDENTIFIER=\"ot.req\" LONG-NAME=\"req\" LAST-CHANGE");
        let unnamed_attribute = strip(
            "<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"ad.req.scope\" LONG-NAME=\"scope\" LAST-CHANGE",
        );
        let unnamed_link = strip(
            "<SPEC-RELATION-TYPE IDENTIFIER=\"rt.verifies\" LONG-NAME=\"verifies\" LAST-CHANGE",
        );
        let unnamed_value =
            strip("<ENUM-VALUE IDENTIFIER=\"ev.status.1\" LONG-NAME=\"approved\" LAST-CHANGE");
        // The view keys each by its identifier.
        let keyed = text(
            convert(
                "reqif-to-json-checked",
                Profile::Reqif,
                Profile::Json,
                &unnamed_type,
                &Context::default(),
            )
            .unwrap(),
        );
        assert!(
            keyed.contains("\"keyed-by\":\"identifier\"")
                && keyed.contains("\"LOCK-R01\":{\"type\":\"ot.req\""),
            "{keyed}"
        );
        // (document, what the mapping would say, refusal into RST, into SysML)
        for (document, entry, into_rst, into_sysml) in [
            (
                &unnamed_type,
                Some("\"types\": {\"req\": \"ot.req\"}"),
                "reqif_needs_type",
                "req_sysml_type",
            ),
            (
                &unnamed_attribute,
                Some("\"attributes\": {\"scope\": \"ad.req.scope\"}"),
                "reqif_needs_field",
                "req_sysml_attribute",
            ),
            (
                &unnamed_link,
                Some("\"links\": {\"verifies\": \"rt.verifies\"}"),
                "reqif_needs_link_type",
                "req_sysml_link_type",
            ),
            (&unnamed_value, None, "req_needs_value", "req_sysml_value"),
        ] {
            assert_eq!(
                code(run("reqif-to-rst-needs", document, &Bound::lock(REDUCE))),
                (into_rst, Disposition::Unsupported)
            );
            assert_eq!(
                code(run("reqif-to-sysml", document, &Bound::lock(REDUCE))),
                (into_sysml, Disposition::Unsupported)
            );
            assert_eq!(
                code(convert(
                    "reqif-to-needs-config",
                    Profile::Reqif,
                    Profile::Toml,
                    document,
                    &Bound::lock(REDUCE).context()
                )),
                ("reqif_needs_config_name", Disposition::Unsupported)
            );
            assert!(
                table("reqif-to-rst-needs").refusal(into_rst).is_some()
                    && table("reqif-to-sysml").refusal(into_sysml).is_some()
            );
            // With the name stated by the mapping the document converts as the named one does: to the byte.
            if let Some(entry) = entry {
                assert_eq!(
                    text(done("reqif-to-rst-needs", document, &mapped(entry))),
                    text(example("lock.rst")),
                    "{entry}"
                );
                assert_eq!(
                    text(done("reqif-to-sysml", document, &mapped(entry))),
                    text(example("sysml/lock.sysml")),
                    "{entry}"
                );
                assert!(
                    text(
                        convert(
                            "reqif-to-needs-config",
                            Profile::Reqif,
                            Profile::Toml,
                            document,
                            &mapped(entry).context()
                        )
                        .unwrap()
                    )
                    .contains("[needs.types.req]"),
                    "{entry}"
                );
            }
        }
    }

    #[test]
    fn every_stated_exclusion_names_an_excluding_rule_of_its_conversion() {
        // A conversion states each exclusion with the rule that says so, found in its table by the rule's source kind and condition, never by a
        // remembered position. Every identity a conversion states resolves to an excluding typed-value rule of that conversion's own table.
        let (exclude, reduce) = (Bound::lock(EXCLUDE), Bound::lock(REDUCE));
        let bounded = Bound {
            mapping: BOUNDED.to_vec(),
            ..Bound::lock(REDUCE)
        };
        let project = Bound {
            config: PROJECT_CONFIG.as_bytes().to_vec(),
            mapping: PROJECT_MAPPING.as_bytes().to_vec(),
            loss: EXCLUDE.to_vec(),
        };
        let (reqif, rst) = (example("lock.reqif"), example("lock.rst"));
        let spanned = text(reqif.clone())
            .replace(
                "<xhtml:b>once</xhtml:b>",
                "<xhtml:span style=\"color: red\">once</xhtml:span>",
            )
            .into_bytes();
        let outside = text(rst.clone())
            .replace(
                "Lock verification\n=================\n\n",
                "Lock verification\n=================\n\nText outside every need.\n\n",
            )
            .into_bytes();
        let project_reqif = done(
            "rst-needs-to-reqif",
            &convert(
                "json-to-rst-needs-checked",
                Profile::Json,
                Profile::RstNeeds,
                &to_view(PROJECT.as_bytes(), PROJECT_RECORDS.as_bytes()).unwrap(),
                &project.context(),
            )
            .unwrap(),
            &project,
        );
        let lock_sysml = example("sysml/lock.sysml");
        let role = text(rst.clone())
            .replace("**once**", ":ref:`once`")
            .into_bytes();
        let scopeless = Bound {
            mapping: text(example("mapping.json"))
                .replace(
                    "\"verifies\": \"verify\"\n  }",
                    "\"verifies\": \"verify\"\n  },\n  \"attributes\": {\"scope\": null}",
                )
                .into_bytes(),
            ..Bound::lock(REDUCE)
        };
        let runs: Vec<(&str, Profile, Profile, &[u8], Context<'_>)> = vec![
            (
                "reqif-to-rst-needs",
                Profile::Reqif,
                Profile::RstNeeds,
                reqif.as_slice(),
                exclude.context(),
            ),
            (
                "reqif-to-rst-needs",
                Profile::Reqif,
                Profile::RstNeeds,
                spanned.as_slice(),
                reduce.context(),
            ),
            (
                "reqif-to-sysml",
                Profile::Reqif,
                Profile::Sysml,
                spanned.as_slice(),
                reduce.context(),
            ),
            (
                "reqif-to-sysml",
                Profile::Reqif,
                Profile::Sysml,
                project_reqif.as_slice(),
                project.context(),
            ),
            (
                "rst-needs-to-reqif",
                Profile::RstNeeds,
                Profile::Reqif,
                outside.as_slice(),
                exclude.context(),
            ),
            (
                "rst-needs-to-sysml",
                Profile::RstNeeds,
                Profile::Sysml,
                rst.as_slice(),
                reduce.context(),
            ),
            (
                "reqif-to-needs-config",
                Profile::Reqif,
                Profile::Toml,
                reqif.as_slice(),
                exclude.context(),
            ),
            // A role kept as its text under reduction; an attribute the mapping maps to nothing, from either requirements format.
            (
                "rst-needs-to-reqif",
                Profile::RstNeeds,
                Profile::Reqif,
                role.as_slice(),
                reduce.context(),
            ),
            (
                "reqif-to-sysml",
                Profile::Reqif,
                Profile::Sysml,
                reqif.as_slice(),
                scopeless.context(),
            ),
            (
                "rst-needs-to-sysml",
                Profile::RstNeeds,
                Profile::Sysml,
                rst.as_slice(),
                scopeless.context(),
            ),
            (
                "json-records-to-requirements",
                Profile::Json,
                Profile::Json,
                RECORDS.as_bytes(),
                records(ORDERED.as_bytes()),
            ),
        ];
        let _ = (&lock_sysml, &bounded);
        let (mut named, mut plain): (usize, BTreeSet<(&str, &str)>) = (0, BTreeSet::new());
        for (mode, source, target, input, context) in &runs {
            let (_, losses) = requirements::convert::run_recorded(
                mode,
                *source,
                *target,
                input,
                context,
                &limits(),
                &NeverCancel,
            )
            .unwrap_or_else(|error| panic!("{mode}: {}: {}", error.code, error.message));
            let table = requirements::convert::tables()
                .iter()
                .find(|table| {
                    table.id == *mode && table.source == *source && table.target == *target
                })
                .unwrap();
            assert!(
                !losses.dropped.is_empty(),
                "{mode}: the witness drops something"
            );
            for dropped in &losses.dropped {
                let rule = dropped.rule.unwrap_or_else(|| {
                    panic!(
                        "{mode}: {} is dropped under {} without a rule of the table",
                        dropped.address, dropped.policy
                    )
                });
                let position = requirements::convert::excluding_rule(mode, *source, *target, rule)
                    .unwrap_or_else(|| {
                        panic!("{mode}: no excluding rule {rule:?} for {}", dropped.address)
                    });
                let found = &table.rules[position];
                assert!(
                    found.universe == "typed_values"
                        && matches!(found.effect, regen_formats::rules::Effect::Excluded)
                        && found.when == rule.1,
                    "{mode}: {rule:?} at {position}"
                );
                named += 1;
            }
            // What the run is told: the same addresses, each with its rule where the table has one.
            let sink = regen_formats::Exclusions::default();
            convert(
                mode,
                *source,
                *target,
                input,
                &Context {
                    excluded: Some(&sink),
                    ..*context
                },
            )
            .unwrap();
            let stated = sink.take_stated();
            assert!(
                stated
                    .values()
                    .all(|(_, rule)| rule.is_none_or(|rule| rule < table.rules.len()
                        && matches!(
                            table.rules[rule].effect,
                            regen_formats::rules::Effect::Excluded
                        ))),
                "{mode}"
            );
            assert!(
                stated.values().any(|(_, rule)| rule.is_some()),
                "{mode}: at least one exclusion names its rule"
            );
        }
        assert!(named > 40, "{named}");
        let _ = &mut plain;
    }

    /// The configuration and mapping of the ReqIF agent's unresolved-reference fixtures: one type `req`, a string field `note`, the default link type `links`.
    const FRAGMENT_CONFIG: &str = "[needs]\nid_required = true\nid_regex = \"^[A-Za-z][A-Za-z0-9_.-]*$\"\ntitle_optional = true\n\n[needs.types.req]\ntitle = \"Requirement\"\nprefix = \"R_\"\n\n[needs.fields.note]\nnullable = true\nschema = { type = \"string\" }\n";
    const FRAGMENT_MAPPING: &[u8] = br#"{"format":"regen.requirements-mapping/1","reqif":{"timestamp":"2026-11-11T09:00:00Z","source_tool":"t","title":"t","string_max_length":4000},"sysml":{"types":{"req":"requirement"},"links":{"links":"dependency"}}}"#;

    #[test]
    fn unresolved_references_of_a_fragment_have_a_declared_outcome() {
        // A ReqIF fragment names elements it does not hold. Each case has its outcome out of ReqIF: a value whose definition is missing is an
        // uninterpreted unit, excluded by the table's `reqif/opaque` row; an undefined type or relation type is no name and refuses; a hierarchy
        // node without its object cannot be placed and refuses.
        let bound = Bound {
            config: FRAGMENT_CONFIG.as_bytes().to_vec(),
            mapping: FRAGMENT_MAPPING.to_vec(),
            loss: REDUCE.to_vec(),
        };
        // The fixture places no object; placed in one specification (whose type it also lacks), it converts, and its value without a definition is excluded.
        let definition = text(example("reqif/unresolved-definition.reqif")).replace("</REQ-IF-CONTENT>", concat!("<SPECIFICATIONS><SPECIFICATION IDENTIFIER=\"s1\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" LONG-NAME=\"Exported view\"><TYPE><SPECIFICATION-TYPE-REF>st</SPECIFICATION-TYPE-REF></TYPE><CHILDREN>",
            "<SPEC-HIERARCHY IDENTIFIER=\"h1\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"><OBJECT><SPEC-OBJECT-REF>A</SPEC-OBJECT-REF></OBJECT></SPEC-HIERARCHY><SPEC-HIERARCHY IDENTIFIER=\"h2\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"><OBJECT><SPEC-OBJECT-REF>B</SPEC-OBJECT-REF></OBJECT></SPEC-HIERARCHY>",
            "</CHILDREN></SPECIFICATION></SPECIFICATIONS></REQ-IF-CONTENT>")).into_bytes();
        // As exported, it places nothing: a declared refusal.
        assert_eq!(
            code(run(
                "reqif-to-rst-needs",
                &example("reqif/unresolved-definition.reqif"),
                &bound
            )),
            ("req_rst_item_placement", Disposition::Unsupported)
        );
        for (mode, target) in [
            ("reqif-to-rst-needs", Profile::RstNeeds),
            ("reqif-to-sysml", Profile::Sysml),
        ] {
            let (_, losses) = requirements::convert::run_recorded(
                mode,
                Profile::Reqif,
                target,
                &definition,
                &bound.context(),
                &limits(),
                &NeverCancel,
            )
            .unwrap_or_else(|error| panic!("{mode}: {}: {}", error.code, error.message));
            let unit = losses
                .dropped
                .iter()
                .find(|dropped| dropped.address.ends_with("/reqif/values/ad.gone"))
                .unwrap_or_else(|| panic!("{mode}: {:?}", losses.dropped));
            assert_eq!(
                (unit.policy, unit.rule),
                ("format-residue-loss", Some(("reqif/opaque", ""))),
                "{mode}"
            );
            assert!(
                requirements::convert::excluding_rule(
                    mode,
                    Profile::Reqif,
                    target,
                    ("reqif/opaque", "")
                )
                .is_some(),
                "{mode}"
            );
        }
        // Without residue: exclude the unit refuses, and says what to pass.
        let error = run(
            "reqif-to-rst-needs",
            &definition,
            &Bound {
                loss: REFUSE.to_vec(),
                ..Bound {
                    config: FRAGMENT_CONFIG.as_bytes().to_vec(),
                    mapping: FRAGMENT_MAPPING.to_vec(),
                    loss: Vec::new(),
                }
            },
        )
        .unwrap_err();
        assert_eq!(error.code, "req_loss_unselected");
        assert!(error.message.ends_with("write {\"format\":\"regen.requirements-loss/1\",\"residue\":\"exclude\",\"text\":\"refuse\",\"computed\":\"refuse\"} to a file and pass it with --loss FILE"), "{}", error.message);
        for (fixture, into_rst, into_sysml) in [
            (
                "reqif/unresolved-type.reqif",
                "reqif_needs_type",
                "req_sysml_type",
            ),
            (
                "reqif/unresolved-relation-type.reqif",
                "reqif_needs_link_type",
                "req_sysml_link_type",
            ),
            (
                "reqif/unresolved-object.reqif",
                "req_rst_item_placement",
                "req_sysml_item_placement",
            ),
        ] {
            let input = example(fixture);
            assert_eq!(
                code(run("reqif-to-rst-needs", &input, &bound)),
                (into_rst, Disposition::Unsupported),
                "{fixture}"
            );
            assert_eq!(
                code(run("reqif-to-sysml", &input, &bound)),
                (into_sysml, Disposition::Unsupported),
                "{fixture}"
            );
            assert!(
                table("reqif-to-rst-needs").refusal(into_rst).is_some()
                    && table("reqif-to-sysml").refusal(into_sysml).is_some(),
                "{fixture}"
            );
        }
    }

    #[test]
    fn the_place_of_a_nested_need_goes_under_outline_loss() {
        // The RST reader keeps the place of a nested need in its parent's text; the outline carries the nesting, so the marker is dropped under
        // outline-loss by the conversion's excluding `rst/text-node` row, and the child stays an item below its parent.
        let nested = ".. _N-SRS:\n\nNested\n======\n\n.. req:: Parent\n   :id: N-R01\n   :status: draft\n\n   The parent text.\n\n   .. req:: Child\n      :id: N-R02\n      :status: draft\n\n      The child text.\n";
        let bound = Bound::lock(REDUCE);
        for (mode, target, rule) in [
            (
                "rst-needs-to-reqif",
                Profile::Reqif,
                ("rst/text-node", "reduced, or a need's place"),
            ),
            (
                "rst-needs-to-sysml",
                Profile::Sysml,
                ("rst/text-node", "other construct, a need's place"),
            ),
        ] {
            let (output, losses) = requirements::convert::run_recorded(
                mode,
                Profile::RstNeeds,
                target,
                nested.as_bytes(),
                &bound.context(),
                &limits(),
                &NeverCancel,
            )
            .unwrap_or_else(|error| panic!("{mode}: {}: {}", error.code, error.message));
            let marker = losses
                .dropped
                .iter()
                .find(|dropped| dropped.address == "/items/N-R01/text/1")
                .unwrap_or_else(|| panic!("{mode}: {:?}", losses.dropped));
            assert_eq!(
                (marker.policy, marker.rule),
                ("outline-loss", Some(rule)),
                "{mode}"
            );
            assert!(
                requirements::convert::excluding_rule(mode, Profile::RstNeeds, target, rule)
                    .is_some(),
                "{mode}"
            );
            let found = view(target, &output, &bound);
            assert_eq!(ids(&found), ["N-R01", "N-R02"], "{mode}");
            fn below(nodes: &[Node], parent: &str) -> Vec<String> {
                nodes
                    .iter()
                    .flat_map(|node| match &node.content {
                        Content::Item(id) if id.value == parent => node
                            .outline
                            .iter()
                            .filter_map(|child| match &child.content {
                                Content::Item(id) => Some(id.value.clone()),
                                _ => None,
                            })
                            .collect(),
                        _ => below(&node.outline, parent),
                    })
                    .collect()
            }
            assert_eq!(
                below(&found.documents[0].outline, "N-R01"),
                ["N-R02"],
                "{mode}: the child stays below its parent"
            );
        }
        // Without outline-loss selected the marker refuses, like any unit a policy must admit.
        assert_eq!(
            code(run(
                "rst-needs-to-reqif",
                nested.as_bytes(),
                &Bound::lock(REFUSE)
            ))
            .0,
            "req_loss_unselected"
        );
    }

    #[test]
    fn paragraphs_in_one_reqif_div_are_moved_to_their_places() {
        // ReqIF holds several paragraphs of a requirement in one div; RST and SysML hold the paragraphs themselves. Each paragraph is stated as
        // moved to its place, under the table's carrying text-node rule, and the div is excluded as what only ReqIF has.
        let reqif = text(example("lock.reqif")).replace("<xhtml:div>The controller shall engage the lock within 200 ms of a lock command.</xhtml:div>",
            "<xhtml:div><xhtml:p>The controller shall engage the lock.</xhtml:p><xhtml:p>It shall do so within 200 ms of a lock command.</xhtml:p></xhtml:div>").into_bytes();
        for (mode, target, rule) in [
            (
                "reqif-to-rst-needs",
                Profile::RstNeeds,
                ("reqif/text-node", "construct RST spells"),
            ),
            (
                "reqif-to-sysml",
                Profile::Sysml,
                ("reqif/text-node", "paragraph"),
            ),
        ] {
            let (output, losses) = requirements::convert::run_recorded(
                mode,
                Profile::Reqif,
                target,
                &reqif,
                &Bound::lock(REDUCE).context(),
                &limits(),
                &NeverCancel,
            )
            .unwrap_or_else(|error| panic!("{mode}: {}: {}", error.code, error.message));
            let moved: Vec<_> = losses
                .moved
                .iter()
                .filter(|(from, ..)| from.starts_with("/items/LOCK-R01/"))
                .map(|(from, to, found)| {
                    assert_eq!(*found, rule, "{mode}");
                    (from.as_str(), to.pointer())
                })
                .collect();
            assert_eq!(
                moved,
                [
                    ("/items/LOCK-R01/text/0/c/0", "/items/LOCK-R01/text/0"),
                    ("/items/LOCK-R01/text/0/c/1", "/items/LOCK-R01/text/1")
                ]
                .map(|(from, to)| (from, std::borrow::Cow::Borrowed(to))),
                "{mode}"
            );
            assert!(
                requirements::convert::carrying_rule(mode, Profile::Reqif, target, rule).is_some(),
                "{mode}"
            );
            // What stands at the new places is the paragraphs, in order.
            let addresses = elements(&tree(target, &output, &Bound::lock(REDUCE)));
            assert_eq!(
                addresses
                    .get(&("/items/LOCK-R01/text/1/c/0".to_owned(), false))
                    .and_then(|(_, value)| value.clone())
                    .as_deref(),
                Some("It shall do so within 200 ms of a lock command."),
                "{mode}"
            );
        }
        // And back into ReqIF: the paragraphs of an RST need move into the one div.
        let rst = done("reqif-to-rst-needs", &reqif, &Bound::lock(REDUCE));
        let (_, losses) = requirements::convert::run_recorded(
            "rst-needs-to-reqif",
            Profile::RstNeeds,
            Profile::Reqif,
            &rst,
            &Bound::lock(REDUCE).context(),
            &limits(),
            &NeverCancel,
        )
        .unwrap();
        let moved: Vec<_> = losses
            .moved
            .iter()
            .filter(|(from, ..)| from.starts_with("/items/LOCK-R01/"))
            .map(|(from, to, _)| (from.as_str(), to.pointer()))
            .collect();
        assert_eq!(
            moved,
            [
                ("/items/LOCK-R01/text/0", "/items/LOCK-R01/text/0/c/0"),
                ("/items/LOCK-R01/text/1", "/items/LOCK-R01/text/0/c/1")
            ]
            .map(|(from, to)| (from, std::borrow::Cow::Borrowed(to)))
        );
    }

    type Row = (&'static str, &'static str);
    type Stated = (
        Vec<(String, String, Row)>,
        Vec<(String, &'static str, Option<Row>)>,
    );
    /// The moves and drops one conversion states, each resolved to its row: (from, to, carrying row) and (address, policy, excluding row).
    fn stated(mode: &str, input: &[u8], bound: &Bound) -> Stated {
        let (_, source, target) = MODES.iter().find(|(id, ..)| *id == mode).unwrap();
        let (_, losses) = requirements::convert::run_recorded(
            mode,
            *source,
            *target,
            input,
            &bound.context(),
            &limits(),
            &NeverCancel,
        )
        .unwrap_or_else(|error| panic!("{mode}: {}: {}", error.code, error.message));
        for (from, _, rule) in &losses.moved {
            assert!(
                requirements::convert::carrying_rule(mode, *source, *target, *rule).is_some(),
                "{mode}: {from} moved by {rule:?}, which the table does not carry"
            );
        }
        for dropped in &losses.dropped {
            if let Some(rule) = dropped.rule {
                assert!(
                    requirements::convert::excluding_rule(mode, *source, *target, rule).is_some(),
                    "{mode}: {} dropped by {rule:?}, which the table does not state",
                    dropped.address
                );
            }
        }
        (
            losses
                .moved
                .into_iter()
                .map(|(from, to, rule)| (from, to.pointer().into_owned(), rule))
                .collect(),
            losses
                .dropped
                .into_iter()
                .map(|dropped| (dropped.address, dropped.policy, dropped.rule))
                .collect(),
        )
    }

    #[test]
    fn a_heading_moves_between_an_object_and_a_section() {
        // RST into ReqIF: the subsection RICH-SUB of RICH_RST, after the text outside needs that is dropped, so every node of the
        // outline stands one place earlier. Its heading is the object's chapter name and its label the hierarchy node's object;
        // the keys `heading` and `label` do not return.
        let exclude = rich(EXCLUDE);
        let (moved, dropped) = stated("rst-needs-to-reqif", RICH_RST.as_bytes(), &exclude);
        for expected in [
            (
                "/documents/0/outline/1",
                "/documents/0/outline/0",
                ("rst/node", ""),
            ),
            (
                "/documents/0/outline/2",
                "/documents/0/outline/1",
                ("rst/node", ""),
            ),
            (
                "/documents/0/outline/2/heading",
                "/items/RICH-SUB/attributes/ReqIF.ChapterName",
                ("rst/node-heading", ""),
            ),
            (
                "/documents/0/outline/2/label",
                "/documents/0/outline/1/item",
                ("rst/node-label", ""),
            ),
        ] {
            assert!(
                moved.contains(&(expected.0.to_owned(), expected.1.to_owned(), expected.2)),
                "{expected:?}\n{moved:?}"
            );
        }
        for key in [
            "/documents/0/outline/2/heading",
            "/documents/0/outline/2/label",
        ] {
            assert!(
                dropped.contains(&(
                    key.to_owned(),
                    "normalization-loss",
                    Some(("*", "heading key or joined run"))
                )),
                "{key}\n{dropped:?}"
            );
        }
        // ReqIF into RST, from the fixture with a chapter object: the object goes value by value, its chapter name and its place return.
        let reqif = example("witness/rich.reqif");
        assert_eq!(
            reqif,
            done("rst-needs-to-reqif", RICH_RST.as_bytes(), &rich(REDUCE)),
            "the fixture is RICH_RST in ReqIF"
        );
        let (moved, dropped) = stated("reqif-to-rst-needs", &reqif, &exclude);
        for expected in [
            (
                "/items/RICH-SUB/attributes/ReqIF.ChapterName",
                "/documents/0/outline/1/heading",
                ("reqif/plain", "chapter name of a heading"),
            ),
            (
                "/documents/0/outline/1/item",
                "/documents/0/outline/1/label",
                ("reqif/node-item", "heading item"),
            ),
        ] {
            assert!(
                moved.contains(&(expected.0.to_owned(), expected.1.to_owned(), expected.2)),
                "{expected:?}\n{moved:?}"
            );
        }
        let object = ("*", "heading object or joined run");
        for (address, policy) in [
            ("/items/RICH-SUB", "format-residue-loss"),
            ("/items/RICH-SUB/type", "format-residue-loss"),
            ("/items/RICH-SUB/attributes", "format-residue-loss"),
            (
                "/items/RICH-SUB/attributes/ReqIF.ChapterName",
                "normalization-loss",
            ),
            ("/documents/0/outline/1/item", "normalization-loss"),
        ] {
            assert!(
                dropped.contains(&(address.to_owned(), policy, Some(object))),
                "{address}\n{dropped:?}"
            );
        }
        // Into SysML the heading is the package's name; the object goes by the row for an excluded item, and its place by the heading row.
        let listless = done(
            "rst-needs-to-reqif",
            RICH_RST
                .replace("   :platforms: bench; vehicle\n", "")
                .as_bytes(),
            &rich(REDUCE),
        );
        let (moved, dropped) = stated("reqif-to-sysml", &listless, &rich(REDUCE));
        assert!(
            moved.contains(&(
                "/items/RICH-SUB/attributes/ReqIF.ChapterName".to_owned(),
                "/documents/0/outline/1/heading".to_owned(),
                ("reqif/plain", "chapter name of a heading")
            )),
            "{moved:?}"
        );
        assert!(
            dropped.contains(&(
                "/items/RICH-SUB".to_owned(),
                "format-residue-loss",
                Some(("*", "excluded item/link or joined run"))
            )) && dropped.contains(&(
                "/documents/0/outline/1/item".to_owned(),
                "format-residue-loss",
                Some(("reqif/node-item", "heading written as a package"))
            )),
            "{dropped:?}"
        );
        // Out of SysML: a nested package with a short name is a heading object whose identifier is that short name.
        let model = text(done("reqif-to-sysml", &listless, &rich(REDUCE))).replace(
            "    package 'Details' {",
            "    package <'RICH-SUB'> 'Details' {",
        );
        let (moved, dropped) = stated("sysml-to-reqif", model.as_bytes(), &rich(REDUCE));
        for expected in [
            (
                "/documents/0/outline/1/heading",
                "/items/RICH-SUB/attributes/ReqIF.ChapterName",
                ("sysml/node-heading", ""),
            ),
            (
                "/documents/0/outline/1/sysml/short_name",
                "/documents/0/outline/1/item",
                ("sysml/meta-string", "short name of a package"),
            ),
        ] {
            assert!(
                moved.contains(&(expected.0.to_owned(), expected.1.to_owned(), expected.2)),
                "{expected:?}\n{moved:?}"
            );
        }
        assert!(
            dropped.contains(&(
                "/documents/0/outline/1/heading".to_owned(),
                "normalization-loss",
                Some(("*", "heading key"))
            )),
            "{dropped:?}"
        );
        let (moved, _) = stated("sysml-to-rst-needs", model.as_bytes(), &rich(REDUCE));
        assert!(
            moved.contains(&(
                "/documents/0/outline/1/sysml/short_name".to_owned(),
                "/documents/0/outline/1/label".to_owned(),
                ("sysml/meta-string", "short name of a package")
            )),
            "{moved:?}"
        );
    }

    #[test]
    fn joined_runs_are_excluded_and_a_reduced_construct_goes_whole() {
        // A construct without a counterpart is reduced: its text joins the runs beside it into one run. Each run that went into the
        // joined run is excluded by the table's row for a joined run; the construct, with its attributes, by its own row.
        let reduce = Bound::lock(REDUCE);
        for (mode, input, row, construct) in [
            (
                "reqif-to-rst-needs",
                text(example("lock.reqif")).replace(
                    "<xhtml:b>once</xhtml:b>",
                    "<xhtml:span style=\"color: red\">once</xhtml:span>",
                ),
                ("*", "heading object or joined run"),
                ("reqif/text-node", "formatting without counterpart"),
            ),
            (
                "rst-needs-to-reqif",
                text(example("lock.rst")).replace("**once**", ":ref:`once`"),
                ("*", "heading key or joined run"),
                ("rst/text-node", "reduced, or a need's place"),
            ),
            (
                "reqif-to-sysml",
                text(example("lock.reqif")).replace(
                    "<xhtml:b>once</xhtml:b>",
                    "<xhtml:span style=\"color: red\">once</xhtml:span>",
                ),
                ("*", "excluded item/link or joined run"),
                ("reqif/text-node", "any other construct"),
            ),
            (
                "rst-needs-to-sysml",
                text(example("lock.rst")).replace("**once**", ":ref:`once`"),
                ("*", "excluded item/link or joined run"),
                ("rst/text-node", "other construct, a need's place"),
            ),
        ] {
            let (_, dropped) = stated(mode, input.as_bytes(), &reduce);
            // Into SysML a run inside the reduced construct goes with the construct, which the paragraph's one run replaces.
            let runs: &[&str] = if mode.ends_with("sysml") {
                &["/items/LOCK-R02/text/0/c/0", "/items/LOCK-R02/text/0/c/2"]
            } else {
                &[
                    "/items/LOCK-R02/text/0/c/0",
                    "/items/LOCK-R02/text/0/c/1/c/0",
                    "/items/LOCK-R02/text/0/c/2",
                ]
            };
            for run in runs {
                assert!(
                    dropped.contains(&((*run).to_owned(), "rich-text-reduction", Some(row))),
                    "{mode}: {run}\n{dropped:?}"
                );
            }
            assert!(
                dropped.iter().any(|(address, policy, rule)| address
                    == "/items/LOCK-R02/text/0/c/1"
                    && *policy == "rich-text-reduction"
                    && *rule == Some(construct)),
                "{mode}\n{dropped:?}"
            );
        }
        // A run that joins nothing stays at its address, and is stated nowhere.
        let (moved, dropped) = stated(
            "reqif-to-rst-needs",
            &example("lock.reqif"),
            &Bound::lock(EXCLUDE),
        );
        assert!(
            moved.is_empty()
                && !dropped
                    .iter()
                    .any(|(address, ..)| address.contains("/text/")),
            "{moved:?}\n{dropped:?}"
        );
    }

    #[test]
    fn a_heading_object_is_a_section_and_headings_nest() {
        let exclude = rich(EXCLUDE);
        let reqif = done("rst-needs-to-reqif", RICH_RST.as_bytes(), &exclude);
        // The heading object is no item of the RST view: it is the section, labelled with its identifier.
        let found = view(
            Profile::RstNeeds,
            &done("reqif-to-rst-needs", &reqif, &exclude),
            &exclude,
        );
        assert_eq!(ids(&found), ["RICH-R01", "RICH-R02", "test_rich_start"]);
        fn headings(nodes: &[Node], found: &mut Vec<(String, Option<String>, usize)>) {
            for node in nodes {
                if let Content::Heading { text, label } = &node.content {
                    found.push((
                        text.value.clone(),
                        label.as_ref().map(|label| label.value.clone()),
                        node.outline.len(),
                    ));
                }
                headings(&node.outline, found);
            }
        }
        let mut sections = Vec::new();
        headings(&found.documents[0].outline, &mut sections);
        assert_eq!(
            sections,
            [("Details".to_owned(), Some("RICH-SUB".to_owned()), 1)]
        );
        // A section without a label has no identifier for its heading object: refused, never invented.
        let unlabelled = RICH_RST.replace(".. _RICH-SUB:\n\n", "");
        assert_eq!(
            code(run("rst-needs-to-reqif", unlabelled.as_bytes(), &exclude)),
            ("needs_reqif_identifier", Disposition::Unsupported)
        );
    }
}

/// The source of each requirements format among the frozen examples, with a conversion out of it and its resources.
#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
fn plain_cases() -> Vec<(Profile, Vec<u8>, Profile)> {
    vec![
        (Profile::Reqif, example("lock.reqif"), Profile::Json),
        (Profile::Reqif, example("lock.reqif"), Profile::Reqif),
        (Profile::Reqif, example("lock.reqif"), Profile::RstNeeds),
        (Profile::RstNeeds, example("lock.rst"), Profile::Json),
        (Profile::RstNeeds, example("lock.rst"), Profile::RstNeeds),
        (Profile::RstNeeds, example("lock.rst"), Profile::NeedsJson),
        (Profile::Rst, example("lock.rst"), Profile::Json),
        (
            Profile::NeedsJson,
            example("lock.needs.json"),
            Profile::RstNeeds,
        ),
        (
            Profile::NeedsJson,
            example("lock.needs.json"),
            Profile::NeedsJson,
        ),
        (Profile::Sysml, example("lock.sysml"), Profile::Json),
        (Profile::Sysml, example("lock.sysml"), Profile::Sysml),
        (Profile::Sysml, example("lock.sysml"), Profile::Reqif),
    ]
}
#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
fn plain_convert(
    source: Profile,
    bytes: &[u8],
    target: Profile,
    context: &Context<'_>,
) -> Result<Vec<u8>> {
    let limits = regen_formats::source::RunPath::Plain.limits(&limits());
    if source == target {
        return regen_formats::serialize_in(source, bytes, context, &limits, &NeverCancel, true);
    }
    let mode = regen_formats::conversion_mode(source, target)
        .ok_or_else(|| regen_core::Error::missing("a declared conversion"))?;
    requirements::conversion(mode, source, target, bytes, context, &limits, &NeverCancel)
}

/// Bind this run's slot to the supplied input bytes.
#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
fn handed<'a>(
    context: Context<'a>,
    slot: &'a regen_formats::Handoff,
    bytes: &'a [u8],
) -> Context<'a> {
    Context {
        handoff: Some(slot.bind(bytes)),
        ..context
    }
}

/// A plain conversion converts from the view its input check left in the run's slot, and writes what
/// it wrote from a view read again; a check of other bytes or under other resources leaves the conversion to read
/// for itself, and without a slot nothing is kept.
#[test]
#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
fn a_plain_conversion_converts_from_the_view_its_check_read() -> Result<()> {
    let (configuration, mapping, loss) = (
        example("ubproject.toml"),
        example("mapping.json"),
        example("loss.json"),
    );
    let bound = Context {
        needs_configuration: Some(&configuration),
        mapping: Some(&mapping),
        loss: Some(&loss),
        ..Default::default()
    };
    let plain = regen_formats::source::RunPath::Plain.limits(&limits());
    let other = example("lock.sysml");
    for (source, bytes, target) in plain_cases() {
        let slot = regen_formats::Handoff::default();
        let read = plain_convert(source, &bytes, target, &bound);
        // Without a slot the check keeps nothing.
        regen_formats::check(source, &bytes, &bound, &plain, &NeverCancel)?;
        #[cfg(debug_assertions)]
        assert_eq!(requirements::kept_views(), 0, "{source:?}");
        regen_formats::check(
            source,
            &bytes,
            &handed(bound, &slot, &bytes),
            &plain,
            &NeverCancel,
        )?;
        #[cfg(debug_assertions)]
        let taken = requirements::handed_views();
        let validated = plain_convert(source, &bytes, target, &handed(bound, &slot, &bytes));
        // The conversion took the view, or (where it reads its source another way) left it in the slot.
        #[cfg(debug_assertions)]
        assert_eq!(
            requirements::handed_views() - taken + requirements::kept_views(),
            1,
            "{source:?} to {target:?}"
        );
        assert_eq!(
            read.as_ref().map_err(|e| e.code),
            validated.as_ref().map_err(|e| e.code),
            "{source:?} to {target:?}"
        );
        // A view of other bytes, or of the same bytes under other resources, is not taken.
        regen_formats::check(
            Profile::Sysml,
            &other,
            &handed(bound, &slot, &other),
            &plain,
            &NeverCancel,
        )?;
        assert_eq!(
            read.as_ref().map_err(|e| e.code),
            plain_convert(source, &bytes, target, &handed(bound, &slot, &bytes))
                .as_ref()
                .map_err(|e| e.code)
        );
        let unbound = Context {
            needs_configuration: Some(&configuration),
            ..Default::default()
        };
        if regen_formats::check(
            source,
            &bytes,
            &handed(unbound, &slot, &bytes),
            &plain,
            &NeverCancel,
        )
        .is_ok()
        {
            assert_eq!(
                read.as_ref().map_err(|e| e.code),
                plain_convert(source, &bytes, target, &handed(bound, &slot, &bytes))
                    .as_ref()
                    .map_err(|e| e.code),
                "{source:?} to {target:?} after a check without mapping and loss"
            );
        }
        if source == Profile::Reqif && target == Profile::Json {
            let reused = handed(bound, &slot, &bytes);
            regen_formats::check(source, &bytes, &reused, &plain, &NeverCancel)?;
            assert!(plain_convert(source, b"<broken", target, &reused).is_err());
        }
        // The slot releases what it still holds when the run ends.
        drop(slot);
        #[cfg(debug_assertions)]
        assert_eq!(requirements::kept_views(), 0, "{source:?}");
    }
    Ok(())
}

#[cfg(feature = "sysml")]
#[test]
fn package_names_must_fit_the_namespace_beside_the_tokens() -> Result<()> {
    let text = format!("package <P> '{}';", "a".repeat(8192));
    let read = |memory_bytes| {
        requirements::to_view(
            Profile::Sysml,
            text.as_bytes(),
            &Context::default(),
            &Limits {
                memory_bytes,
                ..limits()
            },
            &NeverCancel,
        )
    };
    let error = read(5 * text.len() as u64)
        .err()
        .ok_or_else(|| regen_core::Error::missing("scope storage refusal"))?;
    assert_eq!(error.message, "SysML scope storage");
    let admitted = read(32 * text.len() as u64)?;
    assert_eq!(admitted.documents.len(), 1);
    Ok(())
}

#[cfg(feature = "sysml")]
#[test]
fn sysml_admits_each_statement_before_building_its_links() -> Result<()> {
    let check = |notation: &str, expected: &[(&str, &str, &str)], list: bool| {
        let text = format!(
            "package Goals {{
                requirement <R1> Baseline;
                requirement <R2> 'Stops cleanly';
                requirement <R3> Limits;
            }}
            part Device;
            part Bench;
            {notation}"
        );
        let mut limits = Limits {
            memory_bytes: text.len() as u64,
            ..limits()
        };
        let mut refused = BTreeSet::new();
        let _ = regen_formats::source::take_refusal();
        // Walk only the charged boundaries of this small, valid transaction.
        for _ in 0..128 {
            match requirements::to_view(
                Profile::Sysml,
                text.as_bytes(),
                &Context::default(),
                &limits,
                &NeverCancel,
            ) {
                Ok(view) => {
                    assert!(refused.contains("SysML arena storage"), "{notation}");
                    assert!(refused.contains("SysML reference storage"), "{notation}");
                    assert_eq!(refused.contains("SysML reference list storage"), list);
                    assert!(limits.memory_bytes < 32 * 1024, "{notation}");
                    let triples: Vec<_> = view
                        .links
                        .iter()
                        .map(|link| {
                            (
                                link.kind.value.as_str(),
                                link.source.value.as_str(),
                                link.target.value.as_str(),
                            )
                        })
                        .collect();
                    assert_eq!(triples, expected, "{notation}");
                    return Ok(view);
                }
                Err(error) => {
                    let refusal = regen_formats::source::take_refusal().ok_or(error)?;
                    assert_eq!(refusal.limit, "memory_bytes", "{notation}");
                    assert_eq!(refusal.allowed, limits.memory_bytes, "{notation}");
                    assert!(refusal.observed > refusal.allowed, "{notation}");
                    limits.memory_bytes = refusal.observed;
                    refused.insert(refusal.what);
                }
            }
        }
        Err(regen_core::Error::missing(
            "admission of the small SysML transaction",
        ))
    };

    check(
        "satisfy Goals::Baseline by Device;",
        &[("satisfies", "Device", "R1")],
        false,
    )?;
    check(
        "verification Check { objective { verify Goals::'Stops cleanly'; verify Goals::R3; } }",
        &[("verifies", "Check", "R2"), ("verifies", "Check", "R3")],
        true,
    )?;
    let derivation = check(
        "#derivation connection {
            end #derive ::> Goals::'Stops cleanly';
            end #original ::> Goals::Baseline;
            end #derive references Goals::R3;
        }",
        &[("derives", "R2", "R1"), ("derives", "R3", "R1")],
        true,
    )?;
    let [first, second] = derivation.links.as_slice() else {
        return Err(regen_core::Error::missing("both derivation links"));
    };
    assert!(first.target.span.is_some());
    assert!(second.target.span.is_none());
    assert_eq!(
        second
            .residue
            .first()
            .map(|member| member.name.value.as_str()),
        Some("same_connection")
    );
    check(
        "dependency Goals::'Stops cleanly' to Goals::Baseline;
        #refinement dependency Goals::Limits to Goals::R2;",
        &[("refines", "R3", "R2"), ("dependency", "R2", "R1")],
        false,
    )?;
    Ok(())
}

#[cfg(feature = "sysml")]
#[test]
fn sysml_admits_pass_three_outline_documents_items_and_residue() -> Result<()> {
    let admitted = |text: &str, expected: &[&str]| -> Result<_> {
        let mut refused = BTreeSet::new();
        let view = sysml_admission_boundaries(text, |refusal| {
            refused.insert(refusal.what);
        })?;
        for &step in expected {
            assert!(refused.contains(step), "missing {step}: {refused:?}");
        }
        Ok(view)
    };
    let view = admitted(
        "part LooseA;
        part LooseB;
        package Spec {
            requirement <R1> Top {
                requirement <R2> Child;
            }
            requirement <R3> Sibling;
        }
        part LooseC;",
        &[
            "SysML outline scratch storage",
            "SysML child outline storage",
            "SysML loose outline storage",
            "SysML root document residue storage",
            "SysML root document residue name",
            "SysML root document storage",
            "SysML item storage",
        ],
    )?;
    let [first, spec, last] = view.documents.as_slice() else {
        return Err(regen_core::Error::missing("three SysML documents"));
    };
    assert_eq!(first.outline.len(), 2);
    assert_eq!(spec.outline.len(), 2);
    assert_eq!(spec.outline.first().map(|node| node.outline.len()), Some(1));
    assert_eq!(last.outline.len(), 1);
    assert_eq!(view.items.len(), 6);

    // Let each allocation set a new peak instead of hiding it behind an earlier one.
    admitted(
        "package Spec { part A; part B; part C; }",
        &["SysML package document storage"],
    )?;
    admitted(
        &"import ScalarValues::*;\n".repeat(24),
        &[
            "SysML view residue import list storage",
            "SysML view residue name",
            "SysML view residue storage",
        ],
    )?;
    Ok(())
}

#[cfg(feature = "sysml")]
fn sysml_admission_boundaries(
    text: &str,
    mut refused: impl FnMut(&regen_formats::source::Refusal),
) -> Result<requirements::view::View> {
    let mut limits = Limits {
        memory_bytes: text.len() as u64,
        ..limits()
    };
    let _ = regen_formats::source::take_refusal();
    for _ in 0..128 {
        match requirements::to_view(
            Profile::Sysml,
            text.as_bytes(),
            &Context::default(),
            &limits,
            &NeverCancel,
        ) {
            Ok(view) => {
                assert!(limits.memory_bytes < 32 * 1024);
                return Ok(view);
            }
            Err(error) => {
                let refusal = regen_formats::source::take_refusal().ok_or(error)?;
                assert_eq!(refusal.limit, "memory_bytes");
                assert_eq!(refusal.allowed, limits.memory_bytes);
                assert!(refusal.observed > refusal.allowed);
                refused(&refusal);
                limits.memory_bytes = refusal.observed;
            }
        }
    }
    Err(regen_core::Error::missing(
        "admission of the small SysML transaction",
    ))
}

#[cfg(feature = "sysml")]
#[test]
fn sysml_root_import_fits_after_releasing_outline_scratch() -> Result<()> {
    // Walk to the exact budget the earlier passes need. Do not raise it for the import.
    let fits = |text| {
        sysml_admission_boundaries(text, |refusal| {
            assert!(
                !refusal.what.starts_with("SysML view residue"),
                "root imports must fit at the preceding allocation peak: {refusal:?}"
            );
        })
    };
    let view = fits("import ScalarValues::*;\npart Device;")?;
    let [item] = view.items.as_slice() else {
        return Err(regen_core::Error::missing("the root SysML item"));
    };
    assert_eq!(item.id.value, "Device");
    let [imports] = view.residue.as_slice() else {
        return Err(regen_core::Error::missing("the root SysML import list"));
    };
    assert_eq!(imports.name.value, "imports");
    assert_eq!(
        imports.value,
        requirements::view::Residue::List(vec![requirements::view::Residue::String(
            requirements::view::Spanned::new("import ScalarValues::*;".to_owned(), 0..23),
        )])
    );

    // With no items or loose nodes, the document sets the peak. The import list needs both releases.
    let text = "import ScalarValues::*;\n".repeat(12) + "package Spec {}";
    let view = fits(&text)?;
    let [imports] = view.residue.as_slice() else {
        return Err(regen_core::Error::missing("the root SysML import list"));
    };
    let requirements::view::Residue::List(values) = &imports.value else {
        return Err(regen_core::Error::invalid(
            "sysml",
            "expected a root SysML import list",
        ));
    };
    assert_eq!(values.len(), 12);
    Ok(())
}

/// What a reader keeps is charged as it is read, and the refusal at the boundary names the memory
/// budget with both quantities.
#[test]
#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
fn a_requirements_reader_charges_what_it_keeps_and_refuses_in_four_parts() -> Result<()> {
    use std::fmt::Write as _;
    let configuration = example("ubproject.toml");
    let bound = Context {
        needs_configuration: Some(&configuration),
        ..Default::default()
    };
    // Two thousand needs as the measurement's generator writes them: a reader that reserved 48 times its input before
    // reading, as this one did, would need more than the bound asserted below.
    let mut needs = String::new();
    for i in 0..2000 {
        write!(
            needs,
            ".. req:: Channel {i}\n   :id: R{i:07}\n   :priority: {}\n\n   **Calibration**: verify the sensor output at {i} degrees.\n\n",
            i % 10
        )
        .map_err(|_| regen_core::Error::missing("the generated needs"))?;
    }
    let large = needs.len() as u64;
    for (profile, bytes) in [
        (Profile::RstNeeds, needs.into_bytes()),
        (Profile::Reqif, example("lock.reqif")),
        (Profile::RstNeeds, example("lock.rst")),
        (Profile::NeedsJson, example("lock.needs.json")),
        (Profile::Sysml, example("lock.sysml")),
    ] {
        let at = |memory: u64| {
            let mut limits = regen_formats::source::RunPath::Plain.limits(&limits());
            limits.memory_bytes = memory;
            let _ = regen_formats::source::take_refusal();
            let result = requirements::to_view(profile, &bytes, &bound, &limits, &NeverCancel);
            (result.is_ok(), regen_formats::source::take_refusal())
        };
        let (mut refused, mut admitted) = (bytes.len() as u64, 1u64 << 30);
        assert!(at(admitted).0, "{profile:?} at 1 GiB");
        while admitted - refused > 1 {
            let middle = refused + (admitted - refused) / 2;
            if at(middle).0 {
                admitted = middle;
            } else {
                refused = middle;
            }
        }
        let (ok, refusal) = at(refused);
        assert!(!ok, "{profile:?}");
        let refusal = refusal.ok_or_else(|| regen_core::Error::missing("a recorded refusal"))?;
        assert_eq!(refusal.limit, "memory_bytes", "{profile:?}");
        assert_eq!(refusal.allowed, refused, "{profile:?}");
        assert!(refusal.observed > refusal.allowed, "{profile:?}");
        // What the reader keeps is more than the text it was given. The configuration's own reader takes a fixed part
        // of the budget beside it.
        assert!(
            admitted > bytes.len() as u64,
            "{profile:?}: {admitted} for {} bytes",
            bytes.len()
        );
        if bytes.len() as u64 == large {
            assert!(
                admitted < 48 * large,
                "{profile:?}: {admitted} for {large} bytes"
            );
        }
    }
    Ok(())
}

/// A scalar above a quarter of the memory budget is refused by its own limit before it is copied.
#[test]
#[cfg(all(feature = "rst", feature = "sysml"))]
fn one_huge_scalar_is_refused_by_the_scalar_limit() -> Result<()> {
    let configuration = example("ubproject.toml");
    let bound = Context {
        needs_configuration: Some(&configuration),
        ..Default::default()
    };
    let big = "x".repeat(300_000);
    for (profile, bytes, what) in [
        (
            Profile::Sysml,
            format!("requirement <'R1'> 'R' {{ doc /* {big} */ }}\n"),
            "SysML token",
        ),
        (
            Profile::RstNeeds,
            format!(".. req:: Big\n   :id: R0000001\n\n   {big}\n"),
            "reStructuredText line",
        ),
    ] {
        let mut limits = regen_formats::source::RunPath::Plain.limits(&limits());
        limits.memory_bytes = 1_000_000;
        let _ = regen_formats::source::take_refusal();
        let Err(error) =
            requirements::to_view(profile, bytes.as_bytes(), &bound, &limits, &NeverCancel)
        else {
            return Err(regen_core::Error::missing("a refusal"));
        };
        assert_eq!(error.message, what, "{profile:?}");
        let refusal = regen_formats::source::take_refusal()
            .ok_or_else(|| regen_core::Error::missing("a recorded refusal"))?;
        assert_eq!(
            (refusal.limit, refusal.allowed),
            ("scalar_bytes", 250_000),
            "{profile:?}"
        );
        assert!(refusal.observed > 300_000, "{profile:?}");
        limits.memory_bytes = 16_000_000;
        assert!(
            requirements::to_view(profile, bytes.as_bytes(), &bound, &limits, &NeverCancel).is_ok(),
            "{profile:?} at sixteen times the scalar"
        );
    }
    // Reading the inline markup of one text block holds 33 bytes a byte of it, admitted before it is allocated.
    let text = format!(".. req:: Big\n   :id: R0000001\n\n   {big}\n");
    let mut limits = regen_formats::source::RunPath::Plain.limits(&limits());
    limits.memory_bytes = 8_000_000;
    let _ = regen_formats::source::take_refusal();
    let Err(error) = requirements::to_view(
        Profile::RstNeeds,
        text.as_bytes(),
        &bound,
        &limits,
        &NeverCancel,
    ) else {
        return Err(regen_core::Error::missing("a refusal"));
    };
    assert_eq!(error.message, "reStructuredText text block");
    let refusal = regen_formats::source::take_refusal()
        .ok_or_else(|| regen_core::Error::missing("a recorded refusal"))?;
    assert_eq!(
        (refusal.limit, refusal.allowed),
        ("memory_bytes", 8_000_000)
    );
    assert!(refusal.observed >= 33 * 300_000);
    Ok(())
}
