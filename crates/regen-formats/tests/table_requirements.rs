// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "requirements")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Context, Profile,
    requirements::{self, loss::Losses},
};
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;
const MODE: &str = "json-table-to-requirements";
fn mapping() -> Value {
    json!({"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key","title":"Caption","text":"Body","links":{"Parent":{"type":"parent","direction":"outgoing","endpoints":"existing"}},"rationale":{"column":"Review reason","trim_edges":true},"exclude":["Internal"],"empty_id":{"otherwise":"continue","note_prefix":"* "},"document":{"id":"READINGS","title":"Readings"}}]})
}
fn run(input: &[u8], mapping: &Value) -> regen_core::Result<(Vec<u8>, Losses)> {
    requirements::convert::run_recorded(
        MODE,
        Profile::Json,
        Profile::Json,
        input,
        &Context {
            mapping: Some(mapping.to_string().as_bytes()),
            ..Context::default()
        },
        &Limits::bounded(),
        &NeverCancel,
    )
}

fn check_cells(input: &[Value], view: &Value, records: &Losses) -> Test {
    assert!(
        records
            .dropped
            .iter()
            .any(|d| d.address.is_empty() && d.rule == Some(("json/array", "source table")))
    );
    for (row, value) in input.iter().enumerate() {
        assert!(records.dropped.iter().any(
            |d| d.address == format!("/{row}") && d.rule == Some(("json/object", "source row"))
        ));
        for (header, raw) in value.as_object().ok_or("row missing")? {
            let at = format!("/{row}/{header}");
            let moves: Vec<_> = records
                .moved
                .iter()
                .filter(|(from, _, _)| from == &at)
                .collect();
            let drops: Vec<_> = records
                .dropped
                .iter()
                .filter(|d| d.address == at && d.rule.is_none_or(|r| r.0 != "json/string-key"))
                .collect();
            assert_eq!(moves.len() + drops.len(), 1, "{at}");
            if let Some((_, to, rule)) = moves.first() {
                let to = to.pointer();
                let target = view.pointer(&to).ok_or("dangling cell trace")?;
                match rule.1 {
                    "contribution to joined text" => assert!(
                        target
                            .as_str()
                            .ok_or("text")?
                            .contains(raw.as_str().ok_or("cell")?)
                    ),
                    "identifier, link endpoint" => {
                        assert_eq!(to.rsplit('/').next(), raw.as_str());
                    }
                    "declared edge trim" => assert_eq!(target, raw.as_str().ok_or("text")?.trim()),
                    _ => assert_eq!(raw, target),
                }
            } else if let Some(d) = drops.first() {
                assert_eq!(
                    d.policy,
                    if header == "Internal"
                        || raw.is_array()
                            && d.rule == Some(("json/array", "array of link endpoints"))
                    {
                        "mapping-exclusion"
                    } else {
                        "table-control"
                    }
                );
                if let Some(ends) = raw.as_array() {
                    for (n, end) in ends.iter().enumerate() {
                        let (_, to, _) = records
                            .moved
                            .iter()
                            .find(|(from, ..)| from == &format!("{at}/{n}"))
                            .ok_or("endpoint not accounted")?;
                        let to = to.pointer();
                        assert!(view.pointer(&to).is_some());
                        assert_eq!(to.rsplit('/').next(), end.as_str());
                    }
                }
            }
        }
    }
    for (from, _, rule) in &records.moved {
        assert!(
            requirements::convert::carrying_rule(MODE, Profile::Json, Profile::Json, *rule)
                .is_some(),
            "{from}: {rule:?}"
        );
    }
    for dropped in &records.dropped {
        let rule = dropped.rule.ok_or("missing drop rule")?;
        assert!(
            requirements::convert::excluding_rule(MODE, Profile::Json, Profile::Json, rule)
                .is_some(),
            "{}: {rule:?}",
            dropped.address
        );
    }
    Ok(())
}

#[cfg(all(feature = "csv", feature = "rst"))]
type Fixture = (Vec<u8>, Vec<u8>, Losses);
#[cfg(all(feature = "csv", feature = "rst"))]
fn fixture_sources() -> Result<Fixture, Box<dyn std::error::Error>> {
    let limits = Limits::bounded();
    let csv = regen_formats::csv::Document::parse(
        include_bytes!("table-data/readings.csv"),
        &limits,
        &NeverCancel,
    )?;
    let rows = csv.to_json(false, false, &limits, &NeverCancel)?;
    let jsonl = csv.to_json(true, false, &limits, &NeverCancel)?;
    let tsv = regen_formats::convert_plain(
        "csv-to-tsv-checked",
        Profile::Csv,
        Profile::Tsv,
        include_bytes!("table-data/readings.csv"),
        &Context::default(),
        &limits,
        &NeverCancel,
        true,
    )?;
    let m = mapping().to_string();
    let (bytes, records) = run(&rows, &mapping())?;
    for (mode, source, input) in [
        (
            "csv-table-to-requirements",
            Profile::Csv,
            include_bytes!("table-data/readings.csv").as_slice(),
        ),
        ("tsv-table-to-requirements", Profile::Tsv, tsv.as_slice()),
        (
            "jsonl-table-to-requirements",
            Profile::Jsonl,
            jsonl.as_slice(),
        ),
    ] {
        let (output, trace) = requirements::convert::run_recorded(
            mode,
            source,
            Profile::Json,
            input,
            &Context {
                mapping: Some(m.as_bytes()),
                ..Context::default()
            },
            &limits,
            &NeverCancel,
        )?;
        assert_eq!(output, bytes);
        assert_eq!(trace.moved, records.moved);
        assert!(
            trace
                .dropped
                .iter()
                .filter(|d| !d.address.is_empty())
                .eq(records.dropped.iter().filter(|d| !d.address.is_empty()))
        );
        for (_, _, rule) in &trace.moved {
            assert!(
                requirements::convert::carrying_rule(mode, source, Profile::Json, *rule).is_some()
            );
        }
        for d in &trace.dropped {
            assert!(
                requirements::convert::excluding_rule(
                    mode,
                    source,
                    Profile::Json,
                    d.rule.ok_or("missing rule")?
                )
                .is_some()
            );
        }
    }
    Ok((rows, bytes, records))
}

#[test]
#[cfg(all(feature = "csv", feature = "rst"))]
fn table_cells() -> Test {
    let (rows, bytes, records) = fixture_sources()?;
    let limits = Limits::bounded();
    let mut input: Vec<Value> = serde_json::from_slice(&rows)?;
    let view: Value = serde_json::from_slice(&bytes)?;
    let items = view
        .get("items")
        .and_then(Value::as_object)
        .ok_or("items missing")?;
    assert_eq!(items.len(), 6);
    assert_eq!(
        view.get("links"),
        Some(&json!({"parent":{"TEMP.1":{"TEMP.2":{}},"TEMP.3":{"TEMP.1":{}}}}))
    );
    assert_eq!(view.pointer("/documents/0/id"), Some(&json!("READINGS")));
    let first = items.get("TEMP.1").ok_or("first item missing")?;
    assert_eq!(
        first
            .pointer("/attributes/rationale")
            .and_then(Value::as_str),
        Some("sampling margin")
    );
    for (key, body) in [
        (
            "TEMP.1",
            "Hold the sample, then mark it \"ready\".\n1) Read the sensor.\n    1) Keep the previous value.\n* Applies to the bench unit.\nKeep sampling until the buffer fills.\n* Measured at the inlet.",
        ),
        (
            "TEMP.2",
            "Drain the buffer.\n\n    .. warning:: this is data\n1) Open the valve.\n2) Close the valve.",
        ),
        ("TEMP.3", "See TEMP.1.\nReset the timer."),
        (
            "TEMP.4",
            "Write one entry.\n* An empty reason is intentional.",
        ),
        (
            "TEMP.5",
            "Refresh the label.\nDo not change the stored value.",
        ),
        ("TEMP.6", "Stop after the final reading."),
    ] {
        assert_eq!(
            items
                .get(key)
                .and_then(|i| i.pointer("/text/0/c/0"))
                .and_then(Value::as_str),
            Some(body)
        );
    }
    check_cells(&input, &view, &records)?;
    assert!(
        records
            .moved
            .iter()
            .any(|(from, _, rule)| from == "/0/Body" && rule.1 == "contribution to joined text")
    );
    let config = b"[needs]\nid_regex='^[A-Z]+[.][0-9]+$'\n[needs.types.req]\ntitle='Requirement'\nprefix='R_'\n[needs.fields.rationale]\nschema={type='string'}\n[needs.links.parent]\nincoming='child'\noutgoing='parent'\n";
    let context = Context {
        needs_configuration: Some(config),
        ..Context::default()
    };
    let rst = regen_formats::rst::from_json_checked(&bytes, &context, &limits, &NeverCancel)?;
    let back: Value = serde_json::from_slice(&regen_formats::rst::to_json_checked(
        &rst,
        &context,
        &limits,
        &NeverCancel,
    )?)?;
    assert_eq!(back, view);
    // CSV has one string per cell; the same authored table in JSON can name two endpoints.
    let first = input.first_mut().ok_or("first row")?;
    *first.get_mut("Parent").ok_or("link column")? = json!(["TEMP.2", "TEMP.3"]);
    let (multiple, ledger) = run(&serde_json::to_vec(&input)?, &mapping())?;
    let multiple: Value = serde_json::from_slice(&multiple)?;
    assert_eq!(
        multiple.pointer("/links/parent/TEMP.1"),
        Some(&json!({"TEMP.2": {}, "TEMP.3": {}}))
    );
    check_cells(&input, &multiple, &ledger)?;
    Ok(())
}

#[test]
fn reordered_and_sparse_columns_keep_exact_names_and_source_order() -> Test {
    let mut m = json!({"format":"regen.records-mapping/2","sets":[{
        "records":"","type":"req","exclude":["a","B"],"id":"Key","text":"A",
        "voltage":{"column":"B "},"links":{"a/~":{"type":"test","direction":"outgoing"}}
    }]});
    let rows = br#"[{"Key":"P","B ":"5","a":"private","A":"first","a/~":["Q"]},{"A":"second","B":"unused","Key":"Q"}]"#;
    let (bytes, ledger) = run(rows, &m)?;
    let view: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        view.pointer("/items/P/attributes"),
        Some(&json!({"voltage":"5"}))
    );
    assert_eq!(view.pointer("/items/Q/text/0/c/0"), Some(&json!("second")));
    assert_eq!(view.get("links"), Some(&json!({"test":{"P":{"Q":{}}}})));
    assert_eq!(
        ledger
            .moved
            .iter()
            .map(|(from, ..)| from.as_str())
            .collect::<Vec<_>>(),
        ["/0/Key", "/0/B ", "/0/A", "/0/a~1~0/0", "/1/A", "/1/Key"]
    );
    let error = run(br#"[{"Key":"X","z":"","Z":""}]"#, &m)
        .err()
        .ok_or("unmapped headers accepted")?;
    assert_eq!(error.code, "records_member_unmapped");
    assert!(error.message.contains("/0/z"));
    *m.pointer_mut("/sets/0/voltage/column").ok_or("column")? = json!("B");
    let error = run(rows, &m).err().ok_or("repeated column accepted")?;
    assert_eq!(error.code, "records_mapping");
    assert!(error.message.contains("invalid or repeated column"));
    Ok(())
}

#[test]
fn table_links_and_exact_values() -> Test {
    let mut m = mapping();
    m.pointer_mut("/sets/0").and_then(Value::as_object_mut).ok_or("set")?.insert("links".to_owned(), json!({"From":{"type":"parent","direction":"incoming","endpoints":"existing"},"To":{"type":"see","direction":"outgoing"}}));
    *m.pointer_mut("/sets/0/rationale/trim_edges")
        .ok_or("trim")? = false.into();
    let rows =
        br#"[{"Key":"A","From":["a","B"],"To":"a, b","Review reason":" x\n"},{"Key":"a","To":""},{"Key":"B"}]"#;
    let (bytes, records) = run(rows, &m)?;
    let view: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        view.get("links").ok_or("links")?,
        &json!({"parent":{"a":{"A":{}},"B":{"A":{}}},"see":{"A":{"a, b":{}}}})
    );
    assert_eq!(
        view.pointer("/items/A/attributes/rationale")
            .and_then(Value::as_str),
        Some(" x\n")
    );
    assert!(
        records
            .moved
            .iter()
            .any(|(from, to, _)| from == "/0/From/0" && to.pointer() == "/links/parent/a")
    );
    check_cells(
        &serde_json::from_slice::<Vec<Value>>(rows)?,
        &view,
        &records,
    )?;
    let inv = requirements::conversion(
        "requirements-to-json-records",
        Profile::Json,
        Profile::Json,
        &bytes,
        &Context {
            mapping: Some(m.to_string().as_bytes()),
            ..Context::default()
        },
        &Limits::bounded(),
        &NeverCancel,
    )
    .err()
    .ok_or("inverse unexpectedly returned records")?;
    assert!(inv.message.contains(MODE) && inv.message.contains("no inverse"));
    Ok(())
}

#[test]
fn row_refusals() -> Test {
    let mut strict = mapping();
    strict
        .pointer_mut("/sets/0")
        .and_then(Value::as_object_mut)
        .ok_or("set")?
        .remove("empty_id");
    let mut link = mapping();
    link.pointer_mut("/sets/0")
        .and_then(Value::as_object_mut)
        .ok_or("set")?
        .insert(
            "links".to_owned(),
            json!({"Parent":{"type":"parent","direction":"outgoing","endpoints":"existing"}}),
        );
    for (map, rows, row, column, correction) in [
        (
            strict,
            json!([{"Key":"a"},{"Key":"", "Body":"tail"}]),
            2,
            "Key",
            "continue",
        ),
        (
            mapping(),
            json!([{"Key":"", "Body":"* orphan"}]),
            1,
            "Key",
            "orphan",
        ),
        (mapping(), json!([{"key":"A"}]), 1, "Key", "header"),
        (mapping(), json!([{"Key":null}]), 1, "Key", "string"),
        (
            mapping(),
            json!([{"Key":"A"},{"Key":"A"}]),
            2,
            "Key",
            "unique",
        ),
        (
            mapping(),
            json!([{"Key":"A"},{"Key":"","Body":"tail","Review reason":"conflict"}]),
            2,
            "Review reason",
            "clear",
        ),
        (
            mapping(),
            json!([{"Key":"A","Extra":"x"}]),
            1,
            "Extra",
            "exclude",
        ),
        (
            link,
            json!([{"Key":"A","Parent":"B"}]),
            1,
            "Parent",
            "endpoint \"B\"",
        ),
    ] {
        let error = run(rows.to_string().as_bytes(), &map)
            .err()
            .ok_or("unexpected success")?;
        assert!(
            error.offset.is_some()
                && error
                    .message
                    .contains(&format!("row {row}, column {column:?}"))
                && error.message.contains(correction),
            "{error}"
        );
    }
    let mut sets = mapping();
    *sets.pointer_mut("/sets/0/records").ok_or("records")? = "/one".into();
    let mut two = sets.pointer("/sets/0").ok_or("set")?.clone();
    *two.get_mut("records").ok_or("records")? = "/two".into();
    sets.get_mut("sets")
        .and_then(Value::as_array_mut)
        .ok_or("sets")?
        .push(two);
    let error = run(
        br#"{"one":[{"Key":"A"}],"two":[{"Key":"","Body":"tail"}]}"#,
        &sets,
    )
    .err()
    .ok_or("cross-set continuation")?;
    assert!(error.message.contains("orphan"));
    Ok(())
}

#[test]
#[cfg(all(feature = "rst", feature = "reqif"))]
fn array_refusals_name_the_mapping() -> Test {
    for (mode, profile, code) in [
        (
            "json-to-rst-needs-checked",
            Profile::RstNeeds,
            "json_rst_shape",
        ),
        ("json-to-reqif-checked", Profile::Reqif, "json_reqif_shape"),
    ] {
        let error = requirements::conversion(
            mode,
            Profile::Json,
            profile,
            br#"[{"Key":"r"}]"#,
            &Context::default(),
            &Limits::bounded(),
            &NeverCancel,
        )
        .err()
        .ok_or("row array accepted without mapping")?;
        assert_eq!(error.code, code);
        assert!(error.message.contains("regen convert --from json --to json --conversion json-table-to-requirements --mapping FILE"));
        let empty = requirements::conversion(
            mode,
            Profile::Json,
            profile,
            b"[]",
            &Context::default(),
            &Limits::bounded(),
            &NeverCancel,
        )
        .err()
        .ok_or("empty array accepted")?;
        assert!(!empty.message.contains("--mapping"));
    }
    Ok(())
}

fn put(node: &mut Value, path: &str, name: &str, value: Value) -> Test {
    node.pointer_mut(path)
        .and_then(Value::as_object_mut)
        .ok_or("object")?
        .insert(name.to_owned(), value);
    Ok(())
}

#[test]
fn nested_tables_and_legacy_records() -> Test {
    let mut m = mapping();
    put(&mut m, "/sets/0", "records", "/data".into())?;
    let rows = br#"{"data":[{"Key":"A"}],"other":[{"secret":42}]}"#;
    for recorded in [false, true] {
        let ctx = Context {
            mapping: Some(&serde_json::to_vec(&m)?),
            ..Context::default()
        };
        let err = if recorded {
            run(rows, &m).err()
        } else {
            requirements::conversion(
                MODE,
                Profile::Json,
                Profile::Json,
                rows,
                &ctx,
                &Limits::bounded(),
                &NeverCancel,
            )
            .err()
        };
        assert!(err.is_some_and(|e| e.message.contains("/other")));
    }
    put(&mut m, "", "exclude", json!(["/other"]))?;
    let (_, ledger) = run(rows, &m)?;
    assert_eq!(
        ledger.policy_of("/other/0/secret"),
        Some("mapping-exclusion")
    );
    let ctx = Context { mapping: Some(br#"{"format":"regen.records-mapping/1","sets":[{"records":"/data","id":"Key","type":"req"}]}"#), ..Context::default() };
    let old = "json-records-to-requirements";
    let plain = requirements::conversion(
        old,
        Profile::Json,
        Profile::Json,
        rows,
        &ctx,
        &Limits::bounded(),
        &NeverCancel,
    )?;
    assert_eq!(
        plain,
        requirements::convert::run_recorded(
            old,
            Profile::Json,
            Profile::Json,
            rows,
            &ctx,
            &Limits::bounded(),
            &NeverCancel
        )?
        .0
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&plain)?.pointer("/items/A/type"),
        Some(&json!("req"))
    );
    Ok(())
}

#[test]
fn note_offsets_and_paragraph_spelling() -> Test {
    let mut m = mapping();
    put(&mut m, "/sets/0/empty_id", "collect_notes", true.into())?;
    let (b, _) = run(
        br#"[{"Key":"A","Body":"one"},{"Key":"","Body":"* note"},{"Key":"","Body":"two"}]"#,
        &m,
    )?;
    let v: Value = serde_json::from_slice(&b)?;
    assert_eq!(
        v.pointer("/items/A/attributes/note"),
        Some(&json!("[byte 4] * note"))
    );
    assert_eq!(
        v.pointer("/items/A/text/0/c/0"),
        Some(&json!("one\n* note\ntwo"))
    );
    for (text, tag) in [
        ("Simple A_b.", "p"),
        ("a  b", "pre"),
        ("a \"quote\"", "pre"),
        ("it's exact", "pre"),
        ("a--b", "pre"),
        ("wait...", "pre"),
        ("wait. . . go", "pre"),
        ("A_.", "pre"),
        (" leading", "pre"),
        ("tail ", "pre"),
        ("1) item", "pre"),
        (".. note::", "pre"),
        ("x\ny", "pre"),
        ("x*y", "pre"),
        ("x::", "pre"),
    ] {
        let input = json!([{"Key":"A","Body":text}]).to_string();
        for (style, expected) in [("auto", tag), ("literal", "pre")] {
            put(&mut m, "/sets/0", "description_style", style.into())?;
            let (b, _) = run(input.as_bytes(), &m)?;
            assert_eq!(
                serde_json::from_slice::<Value>(&b)?.pointer("/items/A/text"),
                Some(&json!([{"e":expected,"c":[text]}]))
            );
        }
    }
    Ok(())
}

#[test]
fn bounded_diagnostics_and_exact_headers() -> Test {
    let long = "x".repeat(1 << 20);
    let mut m = mapping();
    for role in ["id", "title", "text", "field", "link", "exclude"] {
        let mut m = m.clone();
        match role {
            "field" => put(&mut m, "/sets/0/rationale", "column", long.clone().into())?,
            "link" => put(
                &mut m,
                "/sets/0",
                "links",
                json!({(&long):{"direction":"outgoing","type":"test"}}),
            )?,
            "exclude" => put(&mut m, "/sets/0", "exclude", json!([long]))?,
            _ => put(&mut m, "/sets/0", role, long.clone().into())?,
        }
        let mut row = json!({(&long):"A"});
        if role != "id" {
            put(&mut row, "", "Key", "A".into())?;
        }
        run(json!([row]).to_string().as_bytes(), &m)?;
    }
    let assert_small = |err: regen_core::Error| {
        assert!(err.message.len() < 2048, "{} bytes", err.message.len());
        assert!(err.offset.is_some());
    };
    for rows in [
        json!([{"Key":long},{"Key":long}]),
        json!([{"Key":"A",(&long):""}]),
        json!([{"Key":"A","Parent":long}]),
        json!([{"Key":"A"},{"Key":"","Body":"x","Caption":long}]),
        json!([{"Key":"A","":"x"}]),
    ] {
        assert_small(
            run(rows.to_string().as_bytes(), &m)
                .err()
                .ok_or("refusal expected")?,
        );
    }
    let duplicate = format!(r#"[{{"{long}":0,"{long}":1}}]"#);
    assert_small(run(duplicate.as_bytes(), &m).err().ok_or("duplicate key")?);
    for map in [
        json!({"format":"regen.records-mapping/2","sets":[] ,(&long):0}),
        json!({"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":long,"text":long}]}),
        json!({"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"K","empty_id":{(&long):1}}]}),
        json!({"format":"regen.records-mapping/2","sets":[{"records":format!("/{long}"),"type":"req","id":"K"}]}),
        json!({"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"K","links":{"L":{"type":long,"direction":"incoming"}}}]}),
    ] {
        assert_small(run(b"[]", &map).err().ok_or("invalid mapping")?);
    }
    m.pointer_mut("/sets/0/links/Parent")
        .and_then(Value::as_object_mut)
        .ok_or("link")?
        .remove("endpoints");
    assert_small(
        run(
            json!([{"Key":long,"Parent":[long,long]}])
                .to_string()
                .as_bytes(),
            &m,
        )
        .err()
        .ok_or("duplicate endpoints")?,
    );
    let missing = requirements::conversion(
        MODE,
        Profile::Json,
        Profile::Json,
        json!([{"Actual":0,(&long):1}]).to_string().as_bytes(),
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .err()
    .ok_or("missing mapping")?;
    assert!(
        missing.message.contains("\"exclude\":[\"Actual\",")
            && missing.message.contains("1048576 bytes")
            && missing.message.len() < 2048
    );
    let unnamed = requirements::conversion(
        MODE,
        Profile::Json,
        Profile::Json,
        br#"[{"Key":"A","":false}]"#,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .err()
    .ok_or("unnamed column")?;
    assert!(
        unnamed.message.contains("empty header at column 2")
            && !unnamed.message.contains("Starter")
    );
    Ok(())
}

#[test]
fn mapping_refusals_do_not_echo_unbounded_values() -> Test {
    let long = "x".repeat(1 << 20);
    for (object, key) in [
        ("", "format"),
        ("", "sets"),
        ("", "exclude"),
        ("/sets/0", "type"),
        ("/sets/0", "records"),
        ("/sets/0", "links"),
        ("/sets/0", "description_style"),
        ("/sets/0", "empty_id"),
        ("/sets/0", "exclude"),
        ("/sets/0", "document"),
        ("/sets/0/document", "id"),
        ("/sets/0/empty_id", "otherwise"),
        ("/sets/0/empty_id", "note_prefix"),
        ("/sets/0/empty_id", "collect_notes"),
        ("/sets/0/rationale", "trim_edges"),
        ("/sets/0/links", "Parent"),
        ("/sets/0/links/Parent", "direction"),
        ("/sets/0/links/Parent", "endpoints"),
        ("/sets/0/links/Parent", "type"),
    ] {
        let mut m = mapping();
        put(&mut m, object, key, long.clone().into())?;
        let error = run(b"[]", &m).err().ok_or("invalid mapping accepted")?;
        assert!(
            error.offset.is_some() && error.message.len() < 2048,
            "{object}/{key}"
        );
    }
    let mut m = mapping();
    put(&mut m, "/sets/0", &long, json!({"column":"other"}))?;
    let error = run(b"[]", &m).err().ok_or("long output field name")?;
    assert!(error.offset.is_some() && error.message.len() < 2048);
    let mut m = mapping();
    put(&mut m, "/sets/0", "records", "/one".into())?;
    let mut second = m.pointer("/sets/0").ok_or("set")?.clone();
    put(&mut second, "", "records", "/two".into())?;
    put(&mut second, "/document", "title", long.into())?;
    m.get_mut("sets")
        .and_then(Value::as_array_mut)
        .ok_or("sets")?
        .push(second);
    let error = run(br#"{"one":[{"Key":"A"}],"two":[{"Key":"B"}]}"#, &m)
        .err()
        .ok_or("conflicting document titles")?;
    assert!(
        error.offset.is_some()
            && error.message.len() < 2048
            && error.message.contains("two titles")
    );
    Ok(())
}

#[test]
fn shared_table_destinations() -> Test {
    let long = "A".repeat(1 << 20);
    let mut input = format!(r#"[{{"Key":"{long}","Body":""}}"#);
    for _ in 0..100_000 {
        input.push_str(r#",{"Key":"","Body":""}"#);
    }
    input.push(']');
    let sink = regen_formats::Exclusions::default();
    let m = mapping().to_string();
    let output = requirements::conversion(
        MODE,
        Profile::Json,
        Profile::Json,
        input.as_bytes(),
        &Context {
            mapping: Some(m.as_bytes()),
            excluded: Some(&sink),
            ..Context::default()
        },
        &Limits::bounded(),
        &NeverCancel,
    )?;
    let moves = sink.take_moved();
    let first = &moves
        .get("/0/Body")
        .and_then(|v| v.first())
        .ok_or("first contribution")?
        .0;
    let last = &moves
        .get("/100000/Body")
        .and_then(|v| v.first())
        .ok_or("last contribution")?
        .0;
    assert!(std::ptr::eq(
        first.pointer().as_ptr(),
        last.pointer().as_ptr()
    ));
    assert_eq!(
        serde_json::from_slice::<Value>(&output)?
            .get("items")
            .and_then(|v| v.get(&long))
            .and_then(|v| v.pointer("/text/0/c/0"))
            .and_then(Value::as_str)
            .ok_or("body")?
            .len(),
        100_000
    );
    Ok(())
}

#[test]
#[cfg(feature = "csv")]
fn row_and_line_refer_to_the_supplied_file() -> Test {
    let m = br#"{"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key","text":"Body"}]}"#;
    for (profile, mode, bytes, offset, where_) in [
        (
            Profile::Csv,
            "csv-table-to-requirements",
            b"Key,Body\r\nA,\"a\r\nb\"\r\n,tail\r\n".as_slice(),
            20,
            "file line 4: row 3, column \"Key\"",
        ),
        (
            Profile::Jsonl,
            "jsonl-table-to-requirements",
            b"{\"Key\":\"A\"}\r\n{\"Key\":\"\"}\r\n".as_slice(),
            20,
            "file line 2: row 2, column \"Key\"",
        ),
    ] {
        let err = requirements::conversion(
            mode,
            profile,
            Profile::Json,
            bytes,
            &Context {
                mapping: Some(m),
                ..Context::default()
            },
            &Limits::bounded(),
            &NeverCancel,
        )
        .err()
        .ok_or("strict table accepted")?;
        assert_eq!(err.offset, Some(offset));
        assert!(err.message.contains(where_), "{err}");
    }
    Ok(())
}

#[test]
#[cfg(feature = "csv")]
fn wide_header_uses_no_repeated_names_on_the_plain_path() -> Test {
    let header = "H".repeat(1 << 20);
    let mut csv = format!("Key,{header}\n");
    for row in 0..128 {
        use std::fmt::Write as _;
        writeln!(csv, "R{row},unused")?;
    }
    let map = json!({"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key","exclude":[header]}]}).to_string();
    let context = Context {
        mapping: Some(map.as_bytes()),
        ..Context::default()
    };
    let convert = |ctx: &Context<'_>| {
        requirements::conversion(
            "csv-table-to-requirements",
            Profile::Csv,
            Profile::Json,
            csv.as_bytes(),
            ctx,
            &Limits::bounded(),
            &NeverCancel,
        )
    };
    let result: Value = serde_json::from_slice(&convert(&context)?)?;
    assert_eq!(
        result
            .get("items")
            .and_then(Value::as_object)
            .ok_or("items")?
            .len(),
        128
    );
    let err = convert(&Context {
        excluded: Some(&regen_formats::Exclusions::default()),
        ..context
    })
    .err()
    .ok_or("unbounded source names")?;
    assert!(err.message.contains("repeated source pointer"));
    Ok(())
}

#[test]
#[cfg(feature = "jsonl")]
fn nested_table_containers() -> Test {
    let bytes =
        br#"{"sets":[{"rows":[{"Key":"A"}]}],"other":{"nested":{"list":[true],"s":"text","n":7}}}"#;
    for (mode, source, prefix) in [
        (MODE, Profile::Json, ""),
        ("jsonl-table-to-requirements", Profile::Jsonl, "/0"),
    ] {
        let rows = format!("{prefix}/sets/0/rows");
        let mut m = mapping();
        put(&mut m, "/sets/0", "records", rows.clone().into())?;
        put(&mut m, "", "exclude", json!([format!("{prefix}/other")]))?;
        let m = m.to_string();
        let (_, ledger) = requirements::convert::run_recorded(
            mode,
            source,
            Profile::Json,
            bytes,
            &Context {
                mapping: Some(m.as_bytes()),
                ..Context::default()
            },
            &Limits::bounded(),
            &NeverCancel,
        )?;
        let adapter =
            regen_formats::rules::adapter(mode, source, Profile::Json).ok_or("adapter")?;
        let check = |address: &str, kind: &[&str], when: &str| -> Test {
            let by = ledger
                .dropped
                .iter()
                .find(|d| d.address == address)
                .and_then(|d| d.rule)
                .ok_or("missing disposition")?;
            let rule = requirements::convert::excluding_rule(mode, source, Profile::Json, by)
                .and_then(|slot| adapter.rules.get(slot))
                .ok_or("missing rule")?;
            assert_eq!(
                (rule.source, rule.when),
                ((!kind.is_empty()).then_some(kind), when),
                "{mode} {address}"
            );
            Ok(())
        };
        if source == Profile::Jsonl {
            check("", &["jsonl", "ordered-record-stream"], "source table")?;
        }
        check(prefix, &["json", "object"], "container above the records")?;
        check(
            &format!("{prefix}/sets"),
            &["json", "array"],
            "container above the records",
        )?;
        check(
            &format!("{prefix}/sets/0"),
            &["json", "object"],
            "container above the records",
        )?;
        check(&rows, &["json", "array"], "table or link list")?;
        check(&format!("{rows}/0"), &["json", "object"], "source row")?;
        check(
            &format!("{prefix}/other"),
            &[],
            "member the mapping excludes",
        )?;
    }
    Ok(())
}

/// A JSON Lines table read for a requirements conversion on the plain path keeps no records while it is checked;
/// the table reads them again and, as the evidence path's reader does, refuses them where they do not fit the
/// memory budget instead of holding them regardless.
#[cfg(feature = "jsonl")]
#[test]
fn a_json_lines_table_beyond_the_budget_is_refused_on_the_plain_path() -> Test {
    use std::fmt::Write as _;
    let mut rows = String::new();
    for i in 0..20_000 {
        writeln!(
            rows,
            "{{\"Key\":\"R{i:05}\",\"Caption\":\"Reading {i}\",\"Body\":\"Verify the sensor output at {i} degrees.\"}}"
        )?;
    }
    let mapping =
        json!({"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key","title":"Caption","text":"Body"}]})
            .to_string();
    let context = Context {
        mapping: Some(mapping.as_bytes()),
        ..Context::default()
    };
    let plain = |memory_bytes| {
        regen_formats::source::RunPath::Plain.limits(&Limits {
            memory_bytes,
            ..Limits::bounded()
        })
    };
    let convert = |limits: &Limits| {
        requirements::conversion(
            "jsonl-table-to-requirements",
            Profile::Jsonl,
            Profile::Json,
            rows.as_bytes(),
            &context,
            limits,
            &NeverCancel,
        )
    };
    convert(&plain(Limits::bounded().memory_bytes))?;
    // Twice the file admits the file itself; its records as JSON need several times more.
    let Err(error) = convert(&plain(2 * rows.len() as u64)) else {
        return Err("a table beyond the budget was converted".into());
    };
    assert_eq!(error.code, "limit_exceeded", "{}", error.message);
    let refusal =
        regen_formats::source::Refusal::of(&error).ok_or("missing table memory refusal")?;
    assert_eq!(refusal.limit, "memory_bytes");
    assert_eq!(refusal.allowed, 2 * rows.len() as u64);
    assert!(refusal.observed > refusal.allowed);
    Ok(())
}
