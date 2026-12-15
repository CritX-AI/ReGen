// SPDX-License-Identifier: Apache-2.0
//! Pure source cases only; these do not impersonate native capture/import/Git.
use regen_core::{NeverCancel, contracts::Disposition};
use regen_db::{json::Json, schema::Schema, sort::Scratch, *};
use std::{
    io::Cursor,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
fn budget() -> Budget<'static> {
    Budget::new(Limits::default(), &NeverCancel).unwrap()
}
fn parse(s: &str) -> Json {
    json::parse(s.as_bytes(), &budget(), false).unwrap()
}
fn scratch() -> Scratch {
    let parent = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    std::fs::create_dir_all(&parent).unwrap();
    Scratch::create(parent.join(format!(
        "db-case-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )))
    .unwrap()
}
fn table(native: &str) -> Json {
    Json::object([
        ("id", Json::string(table_id("public", "items").unwrap())),
        ("schema_name", Json::string("public")),
        ("table_name", Json::string("items")),
        (
            "columns",
            Json::Array(vec![Json::object([
                ("name", Json::string("value")),
                ("ordinal", Json::Integer(0)),
                ("nullable", Json::Bool(true)),
                ("native_type", parse(native)),
            ])]),
        ),
        ("constraints", Json::Array(vec![])),
        (
            "flags",
            parse(
                r#"{"engine":"postgresql","relation_kind":"ordinary","persistence":"permanent"}"#,
            ),
        ),
    ])
}
fn table_columns(native: &str, count: usize) -> Json {
    let native_type = parse(native);
    let columns = (0..count)
        .map(|ordinal| {
            Json::object([
                ("name", Json::string(format!("value_{ordinal}"))),
                ("ordinal", Json::Integer(ordinal as i64)),
                ("nullable", Json::Bool(true)),
                ("native_type", native_type.clone()),
            ])
        })
        .collect();
    Json::object([
        ("id", Json::string(table_id("public", "items").unwrap())),
        ("schema_name", Json::string("public")),
        ("table_name", Json::string("items")),
        ("columns", Json::Array(columns)),
        ("constraints", Json::Array(vec![])),
        (
            "flags",
            parse(
                r#"{"engine":"postgresql","relation_kind":"ordinary","persistence":"permanent"}"#,
            ),
        ),
    ])
}

fn pg(name: &str) -> Json {
    table(&format!(
        r#"{{"engine":"postgresql","namespace":"pg_catalog","name":"{name}"}}"#
    ))
}
fn encode(source: &str, table: &Json) -> (Vec<u8>, codec::TableDigest) {
    let mut out = Vec::new();
    let digest = codec::encode_table(
        &mut Cursor::new(source.as_bytes()),
        table,
        PG,
        &mut scratch(),
        &budget(),
        |b| {
            out.extend_from_slice(b);
            Ok(())
        },
    )
    .unwrap();
    (out, digest)
}
fn schema(tables: Vec<Json>) -> Json {
    Json::object([
        ("format", Json::string("regen.db.schema/1")),
        ("profile", Json::string(PG)),
        ("tables", Json::Array(tables)),
    ])
}
#[test]
fn exact_integer_extrema_and_native_width() {
    for (name, min, max) in [
        ("int2", "-32768", "32767"),
        ("int4", "-2147483648", "2147483647"),
        ("int8", "-9223372036854775808", "9223372036854775807"),
    ] {
        let table = pg(name);
        let source =
            format!("[{{\"t\":\"int\",\"v\":\"{max}\"}}]\n[{{\"t\":\"int\",\"v\":\"{min}\"}}]\n");
        let (out, d) = encode(&source, &table);
        assert_eq!(d.rows, 2);
        let mut count = 0;
        codec::decode_table(&mut Cursor::new(out), &table, PG, &budget(), |_| {
            count += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(count, 2);
    }
    for (name, value) in [
        ("int2", "32768"),
        ("int4", "2147483648"),
        ("int8", "9223372036854775808"),
    ] {
        let mut row = parse(&format!(r#"[{{"t":"int","v":"{value}"}}]"#));
        assert!(cell::row(&mut row, &pg(name), PG, &budget(), true).is_err());
    }
}
#[test]
fn minimal_tokens_duplicate_keys_and_surrogates_reject() {
    for bytes in [
        br#"{"a":0,"a":1}"#.as_slice(),
        br#"{"a":-0}"#,
        br#"{"a":01}"#,
        br#"{"a":1e0}"#,
        br#"{"a":1.0}"#,
        br#"{"a":"\ud800"}"#,
    ] {
        assert!(json::parse(bytes, &budget(), false).is_err(), "{bytes:?}");
    }
    for value in ["-0", "+1", "01", "-01"] {
        let mut row = parse(&format!(r#"[{{"t":"int","v":"{value}"}}]"#));
        assert!(cell::row(&mut row, &pg("int8"), PG, &budget(), true).is_err());
    }
}
#[test]
fn canonical_controls_unicode_and_key_order() {
    let value = parse("{\"é\":\"é\",\"a\":\"\\n\\t\\u0000\\\\\\\"\"}");
    assert_eq!(
        String::from_utf8(value.canonical(1024).unwrap()).unwrap(),
        "{\"a\":\"\\u000a\\u0009\\u0000\\\\\\\"\",\"é\":\"é\"}\n"
    );
    assert!(json::parse(b"{\"a\":1}\n", &budget(), true).is_ok());
    assert!(json::parse(b"{ \"a\":1}\n", &budget(), true).is_err());
}
#[test]
fn decimal_scale_never_coerces_to_float() {
    let t = table(
        r#"{"engine":"postgresql","namespace":"pg_catalog","name":"numeric","precision":null,"scale":null}"#,
    );
    let (a, _) = encode("[{\"c\":\"12300\",\"e\":-4,\"t\":\"decimal\"}]\n", &t);
    let (b, _) = encode("[{\"c\":\"123\",\"e\":-2,\"t\":\"decimal\"}]\n", &t);
    assert_ne!(a, b);
    assert!(
        !compare::rows(
            &mut Cursor::new(a),
            &mut Cursor::new(b),
            &t,
            &t,
            PG,
            &budget()
        )
        .unwrap()
        .rows_equal
    );
    let mut row = parse(&format!(
        r#"[{{"c":"{}","e":0,"t":"decimal"}}]"#,
        "9".repeat(1025)
    ));
    assert_eq!(
        cell::row(&mut row, &t, PG, &budget(), true)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
}
#[test]
fn nan_loss_is_explicit_and_signed_zero_distinct() {
    let t = pg("float8");
    let (nan, d) = encode(
        "[{\"bits\":\"fff0000000000001\",\"t\":\"float\",\"width\":64}]\n",
        &t,
    );
    assert!(d.losses.nan_payload);
    assert!(
        std::str::from_utf8(&nan)
            .unwrap()
            .contains("7ff8000000000000")
    );
    assert!(
        codec::decode_table(
            &mut Cursor::new(b"[{\"bits\":\"7ff0000000000001\",\"t\":\"float\",\"width\":64}]\n"),
            &t,
            PG,
            &budget(),
            |_| Ok(())
        )
        .is_err()
    );
    let (a, _) = encode(
        "[{\"bits\":\"0000000000000000\",\"t\":\"float\",\"width\":64}]\n",
        &t,
    );
    let (b, _) = encode(
        "[{\"bits\":\"8000000000000000\",\"t\":\"float\",\"width\":64}]\n",
        &t,
    );
    assert!(
        !compare::rows(
            &mut Cursor::new(a),
            &mut Cursor::new(b),
            &t,
            &t,
            PG,
            &budget()
        )
        .unwrap()
        .rows_equal
    );
}
#[test]
fn base64_unused_bits_and_uuid_spelling() {
    for s in ["AP8=", "", "AA=="] {
        let mut row = parse(&format!(r#"[{{"t":"bytes","v":"{s}"}}]"#));
        cell::row(&mut row, &pg("bytea"), PG, &budget(), true).unwrap();
    }
    for s in ["AP9=", "AB==", "AA", "A===", "AA==AAAA"] {
        let mut row = parse(&format!(r#"[{{"t":"bytes","v":"{s}"}}]"#));
        assert!(cell::row(&mut row, &pg("bytea"), PG, &budget(), true).is_err());
    }
    let mut row = parse(r#"[{"t":"uuid","v":"00112233-4455-6677-8899-aabbccddeeff"}]"#);
    cell::row(&mut row, &pg("uuid"), PG, &budget(), true).unwrap();
}
#[test]
fn lexical_json_duplicates_differ_from_jsonb_unique_tree() {
    let mut lexical = parse(r#"[{"t":"json","v":" {\"n\":9007199254740993,\"n\":1e1000} "}]"#);
    cell::row(&mut lexical, &pg("json"), PG, &budget(), true).unwrap();
    let mut tree = parse(
        r#"[{"t":"jsonb","v":{"kind":"object","value":[{"key":"a","value":{"kind":"decimal","value":{"c":"9007199254740993","e":0}}},{"key":"a","value":{"kind":"null"}}]}}]"#,
    );
    assert!(cell::row(&mut tree, &pg("jsonb"), PG, &budget(), true).is_err());
}
#[test]
fn bounded_external_sort_retains_multiplicity_and_cleans_spool() -> Result<()> {
    let mut limits = Limits {
        sort_run_bytes: 100,
        sort_fan_in: 2,
        ..Limits::default()
    };
    let budget = Budget::new(limits, &NeverCancel).unwrap();
    let t = pg("int8");
    let source=b"[{\"t\":\"int\",\"v\":\"3\"}]\n[{\"t\":\"int\",\"v\":\"1\"}]\n[{\"t\":\"int\",\"v\":\"1\"}]\n[{\"t\":\"int\",\"v\":\"2\"}]\n";
    let mut scratch = scratch();
    let mut out = Vec::new();
    let d = codec::encode_table(
        &mut Cursor::new(source),
        &t,
        PG,
        &mut scratch,
        &budget,
        |b| {
            out.extend_from_slice(b);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(d.rows, 4);
    assert_eq!(scratch.live_bytes(), 0);
    assert_eq!(
        String::from_utf8(out)
            .unwrap()
            .matches("\"v\":\"1\"")
            .count(),
        2
    );
    limits.spool_bytes = 1;
    let tiny = Budget::new(limits, &NeverCancel).unwrap();
    assert_eq!(
        codec::encode_table(
            &mut Cursor::new(source),
            &t,
            PG,
            &mut scratch,
            &tiny,
            |_| Ok(())
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
    assert_eq!(scratch.live_bytes(), 0);
    let mut single = Vec::new();
    let digest = codec::encode_table(
        &mut Cursor::new(b"[{\"t\":\"int\",\"v\":\"3\"}]\n"),
        &t,
        PG,
        &mut scratch,
        &tiny,
        |bytes| {
            single.extend_from_slice(bytes);
            Ok(())
        },
    )?;
    assert_eq!(digest.rows, 1);
    assert_eq!(single, b"[{\"t\":\"int\",\"v\":\"3\"}]\n");
    assert_eq!(scratch.live_bytes(), 0);
    Ok(())
}
#[test]
fn empty_tables_zero_bytes_and_domain_separated_id() {
    let t = pg("int8");
    let (out, d) = encode("", &t);
    assert!(out.is_empty());
    assert_eq!(d.sha256, regen_core::sha256(b""));
    assert_ne!(table_id("ab", "c").unwrap(), table_id("a", "bc").unwrap());
    assert_eq!(
        table_id("public", "items").unwrap(),
        table_id("public", "items").unwrap()
    );
}
#[test]
fn schema_identity_ordinals_and_unsupported_fields() {
    let t = pg("int8");
    let s = Schema::admit(schema(vec![t.clone()]), &budget(), false).unwrap();
    Schema::decode(&s.canonical(&budget()).unwrap(), &budget(), true).unwrap();
    assert_eq!(
        Schema::admit(schema(vec![t.clone(), t.clone()]), &budget(), false)
            .unwrap_err()
            .code,
        "duplicate_identity"
    );
    let mut broken = t;
    if let Json::Object(m) = &mut broken {
        m.insert("default".into(), Json::string("do not execute"));
    }
    assert!(Schema::admit(schema(vec![broken]), &budget(), false).is_err());
}
#[test]
fn logical_digest_binds_empty_table_and_multiplicity() {
    let t = pg("int8");
    let s = Schema::admit(schema(vec![t.clone()]), &budget(), true).unwrap();
    let sb = s.canonical(&budget()).unwrap();
    let (_, d) = encode("", &t);
    let i = codec::logical_inventory(&s, &sb, &[d]).unwrap();
    let original = logical_digest(&i, 1 << 20).unwrap();
    let mut tampered = i;
    if let Json::Object(m) = &mut tampered {
        m.insert("profile".into(), Json::string(SQLITE));
    }
    assert_ne!(original, logical_digest(&tampered, 1 << 20).unwrap());
}
#[test]
fn wrong_value_comparator_is_not_fooled_by_valid_codec_output() {
    let t = pg("int8");
    let (a, _) = encode("[{\"t\":\"int\",\"v\":\"9007199254740993\"}]\n", &t);
    let (b, _) = encode("[{\"t\":\"int\",\"v\":\"9007199254740992\"}]\n", &t);
    let c = compare::rows(
        &mut Cursor::new(a),
        &mut Cursor::new(b),
        &t,
        &t,
        PG,
        &budget(),
    )
    .unwrap();
    assert!(!c.rows_equal);
    assert_eq!(c.first_difference, Some(0));
}
#[test]
fn cancellation_and_bad_row_framing_fail_closed() {
    struct Cancel;
    impl regen_core::Cancellation for Cancel {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    let b = Budget::new(Limits::default(), &Cancel).unwrap();
    assert_eq!(b.check().unwrap_err().disposition, Disposition::Cancelled);
    for source in [b"[]".as_slice(), b"\n", b"[]\r\n"] {
        assert!(
            codec::decode_table(
                &mut Cursor::new(source),
                &pg("int8"),
                PG,
                &budget(),
                |_| Ok(())
            )
            .is_err()
        );
    }
}
#[test]
fn comparator_retains_duplicate_counts() {
    let t = pg("int8");
    let a = b"[{\"t\":\"int\",\"v\":\"1\"}]\n";
    let b = [a.as_slice(), a.as_slice()].concat();
    assert!(
        !compare::rows(
            &mut Cursor::new(a),
            &mut Cursor::new(b),
            &t,
            &t,
            PG,
            &budget()
        )
        .unwrap()
        .rows_equal
    );
}
#[cfg(feature = "common-relational")]
#[test]
fn explicit_common_projection_accepts_only_modeled_semantics() {
    let s = Schema::admit(schema(vec![pg("int8")]), &budget(), true).unwrap();
    let common = common::project(&s, &budget()).unwrap();
    assert_eq!(common.profile().unwrap(), COMMON);
    for name in ["bool", "float8", "date"] {
        let s = Schema::admit(schema(vec![pg(name)]), &budget(), true).unwrap();
        assert_eq!(
            common::project(&s, &budget()).unwrap_err().disposition,
            Disposition::Unsupported
        );
    }
}

#[test]
fn finite_temporal_extrema_and_declared_precision() {
    let date = pg("date");
    for days in ["-2451545", "2145031948"] {
        let mut row = parse(&format!(r#"[{{"days":"{days}","t":"date"}}]"#));
        cell::row(&mut row, &date, PG, &budget(), true).unwrap();
    }
    for days in ["-2451546", "2145031949"] {
        let mut row = parse(&format!(r#"[{{"days":"{days}","t":"date"}}]"#));
        assert!(cell::row(&mut row, &date, PG, &budget(), true).is_err());
    }
    for (native, tag) in [("timestamp", "timestamp"), ("timestamptz", "instant")] {
        let t = table(&format!(
            r#"{{"engine":"postgresql","namespace":"pg_catalog","name":"{native}","precision":6}}"#
        ));
        for us in ["-211813488000000000", "9223371331199999999"] {
            let mut row = parse(&format!(r#"[{{"t":"{tag}","us":"{us}"}}]"#));
            cell::row(&mut row, &t, PG, &budget(), true).unwrap();
        }
        for us in ["-211813488000000001", "9223371331200000000"] {
            let mut row = parse(&format!(r#"[{{"t":"{tag}","us":"{us}"}}]"#));
            assert!(cell::row(&mut row, &t, PG, &budget(), true).is_err());
        }
    }
    let t = table(
        r#"{"engine":"postgresql","namespace":"pg_catalog","name":"timestamp","precision":3}"#,
    );
    let mut row = parse(r#"[{"t":"timestamp","us":"1"}]"#);
    assert!(cell::row(&mut row, &t, PG, &budget(), true).is_err());
}
#[test]
fn sqlite_classes_are_per_cell_and_reals_finite() {
    let t =
        table(r#"{"engine":"sqlite","declared_type":"ANY","affinity":"BLOB","strict_type":"ANY"}"#);
    for source in [
        r#"[{"t":"null"}]"#,
        r#"[{"t":"int","v":"9223372036854775807"}]"#,
        r#"[{"bits":"8000000000000000","t":"float","width":64}]"#,
        r#"[{"t":"text","v":"literal null and \u0000"}]"#,
        r#"[{"t":"bytes","v":"AP8="}]"#,
    ] {
        let mut row = parse(source);
        cell::row(&mut row, &t, SQLITE, &budget(), true).unwrap();
    }
    for source in [
        r#"[{"t":"bool","v":false}]"#,
        r#"[{"bits":"7ff8000000000000","t":"float","width":64}]"#,
        r#"[{"bits":"7ff0000000000000","t":"float","width":64}]"#,
        r#"[{"bits":"00000000","t":"float","width":32}]"#,
    ] {
        let mut row = parse(source);
        assert!(cell::row(&mut row, &t, SQLITE, &budget(), true).is_err());
    }
}
#[test]
fn complete_table_identity_matches_independent_framing() {
    let mut bytes = b"regen.db.table-file/1\n".to_vec();
    bytes.extend_from_slice(&6u32.to_be_bytes());
    bytes.extend_from_slice(b"public");
    bytes.extend_from_slice(&5u32.to_be_bytes());
    bytes.extend_from_slice(b"items");
    assert_eq!(
        table_id("public", "items").unwrap(),
        format!("table-{}", regen_core::sha256(&bytes))
    );
    let mut a = pg("int8");
    let mut b = pg("int8");
    if let Json::Object(m) = &mut a {
        m.insert("table_name".into(), Json::string("z"));
        m.insert("id".into(), Json::string(table_id("public", "z").unwrap()));
    }
    if let Json::Object(m) = &mut b {
        m.insert("table_name".into(), Json::string("a"));
        m.insert("id".into(), Json::string(table_id("public", "a").unwrap()));
    }
    let id = a.get("id").unwrap().clone();
    let admitted = Schema::admit(schema(vec![a, b]), &budget(), false).unwrap();
    assert_eq!(admitted.tables().unwrap()[1].get("id").unwrap(), &id);
}
#[test]
fn closed_schema_rejects_unsupported_and_inconsistent_columns() {
    for field in ["default", "generated", "collation", "identity"] {
        let mut t = pg("int8");
        if let Json::Object(m) = &mut t
            && let Some(Json::Array(columns)) = m.get_mut("columns")
            && let Json::Object(c) = &mut columns[0]
        {
            c.insert(field.into(), Json::string("inert data, not SQL"));
        }
        assert_eq!(
            Schema::admit(schema(vec![t]), &budget(), false)
                .unwrap_err()
                .disposition,
            Disposition::Unsupported
        );
    }
    let mut t = pg("int8");
    if let Json::Object(m) = &mut t
        && let Some(Json::Array(columns)) = m.get_mut("columns")
        && let Json::Object(c) = &mut columns[0]
    {
        c.insert("ordinal".into(), Json::Integer(1));
    }
    assert!(Schema::admit(schema(vec![t]), &budget(), false).is_err());
}
#[test]
fn exact_borrowed_rows_round_trip_large_integer_and_nested_jsonb() {
    use regen_core::contracts::*;
    let integer = DbInt {
        t: DbIntT,
        v: "9007199254740993",
    };
    let integer_cell = DbCell::V2(&integer);
    let row = DbRow(&[&integer_cell]);
    let t = pg("int8");
    let (bytes, _) = views::row(&row, &t, PG, &budget()).unwrap();
    let mut seen = false;
    codec::decode_borrowed_table(&mut Cursor::new(bytes), &t, PG, &budget(), |decoded| {
        if let DbCell::V2(integer) = decoded.0[0] {
            assert_eq!(integer.v, "9007199254740993");
            seen = true;
        }
        Ok(())
    })
    .unwrap();
    assert!(seen);
    let t = pg("jsonb");
    let source = r#"[{"t":"jsonb","v":{"kind":"object","value":[{"key":"a","value":{"kind":"array","value":[{"kind":"bool","value":false},{"kind":"decimal","value":{"c":"12300","e":-4}},{"kind":"null"},{"kind":"string","value":"é"}]}}]}}]"#;
    let (bytes, _) = encode(&format!("{source}\n"), &t);
    let expected = bytes.clone();
    let mut seen = false;
    codec::decode_borrowed_table(&mut Cursor::new(bytes), &t, PG, &budget(), |decoded| {
        let (out, _) = views::row(decoded, &t, PG, &budget())?;
        assert_eq!(out, expected);
        seen = true;
        Ok(())
    })
    .unwrap();
    assert!(seen);
}
#[test]
fn frozen_limits_conversion_preserves_every_field() {
    let limits = Limits::default();
    let borrowed = limits.contract();
    let stored = Limits::from_contract(&borrowed).unwrap();
    assert_eq!(
        serde_json::to_value(limits).unwrap(),
        serde_json::to_value(stored).unwrap()
    );
    assert_eq!(
        serde_json::to_value(borrowed).unwrap(),
        serde_json::to_value(stored).unwrap()
    );
}
#[test]
fn cancellation_after_spooling_cleans_owned_runs() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Flag(AtomicBool);
    impl regen_core::Cancellation for Flag {
        fn is_cancelled(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }
    let cancel = Flag(AtomicBool::new(false));
    let limits = Limits {
        sort_run_bytes: 100,
        ..Limits::default()
    };
    let b = Budget::new(limits, &cancel).unwrap();
    let mut scratch = scratch();
    let mut count = 0;
    let error = sort::external_sort(
        || {
            count += 1;
            if count == 3 {
                cancel.0.store(true, Ordering::SeqCst);
            }
            Ok(Some(b"[{\"t\":\"int\",\"v\":\"1\"}]\n".to_vec()))
        },
        &mut scratch,
        &b,
        |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::Cancelled);
    assert_eq!(scratch.live_bytes(), 0);
}
#[test]
fn bounded_row_and_cell_limits_do_not_truncate() {
    let limits = Limits {
        encoded_row_bytes: 8,
        ..Limits::default()
    };
    let b = Budget::new(limits, &NeverCancel).unwrap();
    assert_eq!(
        codec::read_row(&mut Cursor::new(b"[{\"t\":\"null\"}]\n"), &b)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    let limits = Limits {
        decoded_cell_bytes: 1,
        ..Limits::default()
    };
    let b = Budget::new(limits, &NeverCancel).unwrap();
    let mut row = parse(r#"[{"t":"bytes","v":"AP8="}]"#);
    assert_eq!(
        cell::row(&mut row, &pg("bytea"), PG, &b, true)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
}
#[cfg(feature = "common-relational")]
#[test]
fn common_projection_checked_native_widths_and_explicit_sqlite_classes() {
    for name in ["int2", "int4", "int8"] {
        let s = Schema::admit(schema(vec![pg(name)]), &budget(), true).unwrap();
        assert_eq!(
            common::project(&s, &budget()).unwrap().tables().unwrap()[0]
                .get("columns")
                .unwrap()
                .as_array()
                .unwrap()[0]
                .get("native_type")
                .unwrap()
                .get("name")
                .unwrap()
                .as_str()
                .unwrap(),
            "int64"
        );
    }
    let mut t = table(
        r#"{"engine":"sqlite","declared_type":"integer","affinity":"INTEGER","strict_type":"INTEGER"}"#,
    );
    if let Json::Object(m) = &mut t {
        m.insert("flags".into(),parse(r#"{"engine":"sqlite","strict":true,"without_rowid":false,"rowid_behavior":"outside_reconstruction_scope"}"#));
    }
    let s = Json::object([
        ("format", Json::string("regen.db.schema/1")),
        ("profile", Json::string(SQLITE)),
        ("tables", Json::Array(vec![t])),
    ]);
    let s = Schema::admit(s, &budget(), true).unwrap();
    assert_eq!(
        common::project(&s, &budget()).unwrap().profile().unwrap(),
        COMMON
    );
}

#[test]
fn full_unsigned_metadata_range_is_exact_without_float_coercion() {
    let bytes = b"{\"max\":18446744073709551615,\"min\":-9223372036854775808}\n";
    let value = json::parse(bytes, &budget(), true).unwrap();
    assert_eq!(value.get("max").unwrap().as_u64().unwrap(), u64::MAX);
    assert_eq!(value.get("min").unwrap().as_i64().unwrap(), i64::MIN);
    assert_eq!(value.canonical(1024).unwrap(), bytes);
    assert!(json::parse(b"18446744073709551616\n", &budget(), true).is_err());
}
#[test]
fn maximum_decoded_blob_fits_encoded_row_budget() {
    let decoded = 8usize << 20;
    let encoded = decoded.div_ceil(3) * 4;
    let mut base64 = "A".repeat(encoded);
    base64.replace_range(encoded - 1.., "=");
    let source = format!("[{{\"t\":\"bytes\",\"v\":\"{base64}\"}}]\n");
    drop(base64);
    let t = pg("bytea");
    let (bytes, digest) = encode(&source, &t);
    assert_eq!(digest.rows, 1);
    drop(source);
    let mut seen = 0;
    codec::decode_table(&mut Cursor::new(bytes), &t, PG, &budget(), |row| {
        assert_eq!(row.as_array()?[0].get("v")?.as_str()?.len(), encoded);
        seen += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, 1);
}
#[test]
fn jsonb_cell_budget_is_aggregate_not_per_string() {
    let limits = Limits {
        decoded_cell_bytes: 3,
        ..Limits::default()
    };
    let b = Budget::new(limits, &NeverCancel).unwrap();
    let mut row = parse(
        r#"[{"t":"jsonb","v":{"kind":"array","value":[{"kind":"string","value":"ab"},{"kind":"string","value":"cd"}]}}]"#,
    );
    assert_eq!(
        cell::row(&mut row, &pg("jsonb"), PG, &b, true)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
}

#[test]
fn comparator_total_row_budget_covers_both_inputs() {
    let limits = Limits {
        rows: 1,
        ..Limits::default()
    };
    let b = Budget::new(limits, &NeverCancel).unwrap();
    let t = pg("int8");
    let row = b"[{\"t\":\"int\",\"v\":\"1\"}]\n";
    let error =
        compare::rows(&mut Cursor::new(row), &mut Cursor::new(row), &t, &t, PG, &b).unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
}
#[cfg(not(feature = "common-relational"))]
#[test]
fn common_profile_requires_explicit_feature_even_for_empty_data() {
    let schema = Json::object([
        ("format", Json::string("regen.db.schema/1")),
        ("profile", Json::string(COMMON)),
        ("tables", Json::Array(vec![])),
    ]);
    assert_eq!(
        Schema::admit(schema, &budget(), true)
            .unwrap_err()
            .disposition,
        Disposition::Unsupported
    );
}

#[test]
fn jsonb_semantic_depth_is_not_consumed_by_tagged_record_wrappers() {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(check_jsonb_semantic_depth)
        .unwrap()
        .join()
        .unwrap();
}

fn check_jsonb_semantic_depth() {
    use regen_core::contracts::{
        DbCell, DbJsonb, DbJsonbT, DbRow, JsonbArray, JsonbArrayKind, JsonbNode,
    };

    let table = pg("jsonb");
    let limits = Limits::default();
    let b = Budget::new(limits, &NeverCancel).unwrap();
    for (prefix, suffix) in [
        (
            r#"{"kind":"array","value":["#,
            r#",{"kind":"bool","value":true}]}"#,
        ),
        (
            r#"{"kind":"object","value":[{"key":"a","value":"#,
            r#"},{"key":"z","value":{"kind":"string","value":"\u000aé"}}]}"#,
        ),
    ] {
        let row = |depth: usize| {
            format!(
                "[{{\"t\":\"jsonb\",\"v\":{}{{\"kind\":\"null\"}}{}}}]\n",
                prefix.repeat(depth),
                suffix.repeat(depth),
            )
        };
        let source = row(limits.depth as usize);
        // Ordinary metadata remains under its original structural ceiling.
        assert!(json::parse(source.as_bytes(), &b, true).is_err());
        let (encoded, digest) = encode(&source, &table);
        assert_eq!(encoded, source.as_bytes());
        assert_eq!(digest.rows, 1);
        let comparison = compare::rows(
            &mut Cursor::new(&encoded),
            &mut Cursor::new(&encoded),
            &table,
            &table,
            PG,
            &b,
        )
        .unwrap();
        assert!(comparison.rows_equal);
        let mut seen = 0;
        codec::decode_borrowed_table(&mut Cursor::new(&encoded), &table, PG, &b, |view| {
            let (restored, _) = views::row(view, &table, PG, &b)?;
            assert_eq!(restored, encoded);
            seen += 1;

            let DbCell::V13(inner) = view.0[0] else {
                panic!("expected borrowed JSONB");
            };
            let array = JsonbArray {
                kind: JsonbArrayKind,
                value: &[inner.v],
            };
            let node = JsonbNode::V4(&array);
            let cell = DbCell::V13(&DbJsonb {
                t: DbJsonbT,
                v: &node,
            });
            let failure = views::row(&DbRow(&[&cell]), &table, PG, &b).unwrap_err();
            assert_eq!(failure.disposition, Disposition::LimitExceeded);
            assert!(serde_json::to_vec(&DbRow(&[&cell])).is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, 1);
    }

    let mut mixed = r#"{"kind":"null"}"#.to_owned();
    for depth in 0..=limits.depth {
        mixed = if depth % 2 == 0 {
            format!(r#"{{"kind":"array","value":[{mixed}]}}"#)
        } else {
            format!(r#"{{"kind":"object","value":[{{"key":"k","value":{mixed}}}]}}"#)
        };
    }
    let over_depth = format!(r#"[{{"t":"jsonb","v":{mixed}}}]"#) + "\n";
    let failure = codec::encode_table(
        &mut Cursor::new(&over_depth),
        &table,
        PG,
        &mut scratch(),
        &b,
        |_| panic!("over-depth row must not be emitted"),
    )
    .unwrap_err();
    assert_eq!(failure.disposition, Disposition::LimitExceeded);

    // Raising the writable semantic limit proves the mixed syntax is below the
    // parser ceiling; the independent public-view ceiling still refuses it.
    let mut raised = budget();
    raised.limits.depth += 1;
    codec::decode_table(&mut Cursor::new(&over_depth), &table, PG, &raised, |_| {
        Ok(())
    })
    .unwrap();
    let failure =
        codec::decode_borrowed_table(&mut Cursor::new(&over_depth), &table, PG, &raised, |_| {
            panic!("hard-ceiling row must not be exposed")
        })
        .unwrap_err();
    assert_eq!(failure.disposition, Disposition::LimitExceeded);
}

#[test]
fn maximum_public_trees_and_rows_fit_macos_stack() {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(check_maximum_public_trees_and_rows)
        .unwrap()
        .join()
        .unwrap();
}

fn check_maximum_public_trees_and_rows() {
    let limits = Limits::default();
    let b = budget();
    let mut tree_text = "null".to_owned();
    for depth in 0..limits.depth {
        tree_text = if depth % 2 == 0 {
            format!("[{tree_text}]")
        } else {
            format!(r#"{{"k":{tree_text}}}"#)
        };
    }
    tree_text.push('\n');
    let tree = json::parse(tree_text.as_bytes(), &b, true).unwrap();
    let cloned = tree.clone();
    assert_eq!(tree, cloned);
    assert!(format!("{tree:?}").starts_with("Object("));
    assert!(format!("{tree:#?}").starts_with("Object("));
    assert_eq!(
        tree.canonical(limits.encoded_row_bytes).unwrap(),
        tree_text.as_bytes()
    );
    drop(cloned);
    drop(tree);

    let count = limits.columns as usize;
    let native = r#"{"engine":"postgresql","namespace":"pg_catalog","name":"jsonb"}"#;
    let table = table_columns(native, count);
    let mut deep = r#"{"kind":"null"}"#.to_owned();
    for depth in 0..limits.depth {
        deep = if depth % 2 == 0 {
            format!(r#"{{"kind":"array","value":[{deep}]}}"#)
        } else {
            format!(r#"{{"kind":"object","value":[{{"key":"k","value":{deep}}}]}}"#)
        };
    }
    let shallow = r#"{"t":"jsonb","v":{"kind":"null"}}"#.to_owned();
    let shallow_row = vec![shallow.clone(); count];
    let mut deep_row = shallow_row.clone();
    deep_row[count - 1] = format!(r#"{{"t":"jsonb","v":{deep}}}"#);
    for cells in [&shallow_row, &deep_row] {
        let source = format!("[{}]\n", cells.join(","));
        let (encoded, digest) = encode(&source, &table);
        assert_eq!(encoded, source.as_bytes());
        assert_eq!(digest.rows, 1);
        let mut seen = 0;
        codec::decode_borrowed_table(&mut Cursor::new(&encoded), &table, PG, &b, |view| {
            assert_eq!(view.0.len(), count);
            assert_eq!(
                serde_json::to_vec(view).unwrap(),
                &encoded[..encoded.len() - 1]
            );
            let (restored, _) = views::row(view, &table, PG, &b)?;
            assert_eq!(restored, encoded);
            seen += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, 1);
    }
}
