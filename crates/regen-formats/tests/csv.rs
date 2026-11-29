// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "csv")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Profile,
    csv::{self, Document},
    rules,
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn scanner_reports_the_original_byte_not_a_decoded_offset() -> Test {
    let cases: &[(&[u8], &str, u64)] = &[
        (b"", "csv_header", 0),
        (b"\xef\xbb\xbf", "csv_header", 3),
        (b"a,\n", "csv_empty_name", 2),
        (b"\"\"\n", "csv_empty_name", 0),
        (b"a,\"a\"", "csv_duplicate_name", 2),
        (b"a,b\nx\n", "csv_width", 5),
        (b"a\nx,\n", "csv_width", 4),
        (b"a\n\"x", "csv_unterminated", 2),
        (b"a\nx\"", "csv_quote", 3),
        (b"\xef\xbb\xbf\"x\" z", "csv_after_quote", 6),
        (b"a\r\nb\0", "csv_nul", 4),
        (b"a\n\"\0\"", "csv_nul", 3),
        (b"a\n\"x\"\0", "csv_nul", 5),
        (b"a\rb", "csv_line_end", 1),
        (b"a\n\xff", "utf8", 2),
    ];
    for &(bytes, code, offset) in cases {
        let err = Document::parse(bytes, &Limits::bounded(), &NeverCancel)
            .err()
            .ok_or("accepted malformed CSV")?;
        assert_eq!((err.code, err.offset), (code, Some(offset)), "{bytes:?}");
    }
    Ok(())
}

#[test]
fn record_name_admission_precedes_inventory_and_output() -> Test {
    let limits = Limits {
        memory_bytes: 32 * 1024,
        ..Limits::bounded()
    };
    let rows = "x\n".repeat(12);
    for (name, fits) in [("a".repeat(512), false), ("id".to_owned(), true)] {
        let bytes = format!("{name}\n{rows}");
        let doc = Document::parse(bytes.as_bytes(), &limits, &NeverCancel)?;
        let mut csv_names = 0;
        let units = regen_formats::source_units(
            Profile::Csv,
            bytes.as_bytes(),
            "table",
            &limits,
            &NeverCancel,
            |unit| {
                if unit.path.last().is_some_and(|p| p.0 == "name") {
                    csv_names += 1;
                }
                Ok(())
            },
        );
        for result in [
            units,
            doc.to_json(true, true, &limits, &NeverCancel).map(drop),
            doc.to_json(false, false, &limits, &NeverCancel).map(drop),
        ] {
            if fits {
                result?;
            } else {
                let error = result.err().ok_or("expected CSV name admission refusal")?;
                assert_eq!(error.code, "limit_exceeded");
                assert!(error.message.contains("repeated header names"));
            }
        }
        assert_eq!(csv_names, if fits { 12 } else { 0 });
    }
    Ok(())
}

#[test]
fn repeated_member_names_fit_exactly_the_remaining_writer_budget() -> Test {
    let bytes = b"id\nx\ny";
    let limits = Limits::bounded();
    let doc = Document::parse(bytes, &limits, &NeverCancel)?;
    let exact = bytes.len() as u64 + 6 * 2 * 2;
    for memory_bytes in [exact + 1, exact, exact - 1] {
        let result = doc.to_json(
            true,
            false,
            &Limits {
                memory_bytes,
                ..limits
            },
            &NeverCancel,
        );
        if memory_bytes >= exact {
            assert_eq!(result?, b"{\"id\":\"x\"}\n{\"id\":\"y\"}");
        } else {
            assert_eq!(
                result.err().ok_or("expected name budget refusal")?.code,
                "limit_exceeded"
            );
        }
    }
    Ok(())
}

#[test]
fn csv_tables_and_inverse() -> Test {
    let limits = Limits::bounded();
    let src = "\u{feff}\"id\",note,empty\r\n001,\"x,\"\"y\"\"\r\nz\",\n";
    let doc = Document::parse(src.as_bytes(), &limits, &NeverCancel)?;
    let jsonl = doc.to_json(true, true, &limits, &NeverCancel)?;
    assert_eq!(
        jsonl,
        b"{\"id\":\"001\",\"note\":\"x,\\\"y\\\"\\r\\nz\",\"empty\":\"\"}\n"
    );
    assert_eq!(
        doc.to_json(false, false, &limits, &NeverCancel)?,
        [
            b"[".as_slice(),
            jsonl.strip_suffix(b"\n").ok_or("missing LF")?,
            b"]"
        ]
        .concat()
    );
    let normal = doc.serialize(true, &limits, &NeverCancel)?;
    assert_eq!(normal, b"id,note,empty\n001,\"x,\"\"y\"\"\r\nz\",\"\"\n");
    assert_eq!(
        csv::from_jsonl(&jsonl, true, &limits, &NeverCancel)?,
        normal
    );
    let first = Document::parse(b"a", &limits, &NeverCancel)?;
    assert_eq!(first.serialize(true, &limits, &NeverCancel)?, b"a\n");
    for (target, lines) in [(Profile::Jsonl, true), (Profile::Json, false)] {
        let err = first
            .to_json(lines, true, &limits, &NeverCancel)
            .err()
            .ok_or("header lost")?;
        let id =
            regen_formats::conversion_mode(Profile::Csv, target).ok_or("missing conversion")?;
        let table = rules::adapter(id, Profile::Csv, target).ok_or("missing table")?;
        assert!(table.refusal(err.code).is_some());
        assert_eq!((err.code, err.offset), ("csv_header_only", Some(0)));
        assert_eq!(
            table.round_trip.map(|r| r.inverse),
            lines.then_some("jsonl-to-csv-checked")
        );
    }
    let table = rules::adapter("jsonl-to-csv-checked", Profile::Jsonl, Profile::Csv)
        .ok_or("missing inverse table")?;
    for (src, code, offset) in [
        ("", "csv_no_records", 0),
        (" {}", "csv_no_columns", 1),
        ("[]", "csv_object", 0),
        (r#"{"":"x"}"#, "csv_empty_name", 1),
        (r#"{"a":"\u0000"}"#, "csv_nul", 5),
        (r#"{"a":1}"#, "csv_string", 5),
        (r#"{"a":false}"#, "csv_string", 5),
        (r#"{"a":null}"#, "csv_string", 5),
        (r#"{"a":[]}"#, "csv_string", 5),
        (r#"{"a":{}}"#, "csv_string", 5),
        ("{\"a\":\"0\"}\r\n{}", "csv_columns", 12),
        (
            "{\"a\":\"0\"}\n{\"a\":\"1\",\"b\":\"2\"}",
            "csv_columns",
            19,
        ),
        (
            "{\"a\":\"\",\"b\":\"\"}\n{\"b\":\"\",\"a\":\"\"}",
            "csv_columns",
            17,
        ),
    ] {
        let err = csv::from_jsonl(src.as_bytes(), true, &limits, &NeverCancel)
            .err()
            .ok_or("accepted incompatible records")?;
        assert_eq!((err.code, err.offset), (code, Some(offset)), "{src}");
        assert!(table.refusal(err.code).is_some());
    }
    Ok(())
}

#[test]
fn syntax_spans_distinguish_table_framing_from_field_contents() -> Test {
    for final_lf in [false, true] {
        let mut bytes = b"\xef\xbb\xbfa,b\r\n\"x,\n\"\"y\",z".to_vec();
        if final_lf {
            bytes.push(b'\n');
        }
        let mut parts = Vec::new();
        regen_formats::source_units(
            Profile::Csv,
            &bytes,
            "input",
            &Limits::bounded(),
            &NeverCancel,
            |unit| {
                if *unit.universe == regen_core::contracts::Universe::Syntax
                    && let [format, kind] = unit.path
                    && format.0 == "csv"
                    && let Some(span) = unit.span
                {
                    parts.push((kind.0.to_owned(), span.start, span.end));
                }
                Ok(())
            },
        )?;
        let mut expected = vec![
            ("bom", 0, 3),
            ("delimiter", 4, 5),
            ("record-end", 6, 8),
            ("quote", 8, 9),
            ("quote", 12, 13),
            ("quote", 13, 14),
            ("quote", 15, 16),
            ("delimiter", 16, 17),
        ];
        if final_lf {
            expected.extend([("record-end", 18, 19), ("terminal-lf", 18, 19)]);
        } else {
            expected.push(("no-terminal-lf", 18, 18));
        }
        assert_eq!(
            parts,
            expected
                .into_iter()
                .map(|(k, a, b)| (k.to_owned(), a, b))
                .collect::<Vec<_>>()
        );
    }
    Ok(())
}

#[test]
fn empty_fields_and_bom_text_remain_data() -> Test {
    let limits = Limits::bounded();
    for bytes in [
        "a\n\n",
        "a\n\"\u{feff}data\"",
        "\"\u{feff}name\"\nx",
        "a,b\nx,",
        "a\n\"x\ry\"",
    ] {
        let d = Document::parse(bytes.as_bytes(), &limits, &NeverCancel)?;
        let normalized = d.serialize(false, &limits, &NeverCancel)?;
        let jsonl = d.to_json(true, true, &limits, &NeverCancel)?;
        assert_eq!(
            csv::from_jsonl(&jsonl, false, &limits, &NeverCancel)?,
            normalized
        );
        assert_eq!(
            Document::parse(&normalized, &limits, &NeverCancel)?.to_json(
                true,
                true,
                &limits,
                &NeverCancel
            )?,
            jsonl
        );
    }
    Ok(())
}

#[test]
fn the_first_field_or_record_over_the_bound_has_a_position() -> Test {
    let limits = Limits::bounded();
    for (src, pos) in [
        {
            let names = (0..csv::MAX_FIELDS)
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let at = names.len() + 1;
            (format!("{names},extra"), at)
        },
        (
            format!("a\n{}", "x".repeat(csv::MAX_FIELD_BYTES + 1)),
            2 + csv::MAX_FIELD_BYTES,
        ),
        (
            format!("a\n{}extra", "x\n".repeat(csv::MAX_RECORDS)),
            2 + 2 * csv::MAX_RECORDS,
        ),
    ] {
        let err = Document::parse(src.as_bytes(), &limits, &NeverCancel)
            .err()
            .ok_or("profile bound not enforced")?;
        assert_eq!((err.code, err.offset), ("limit_exceeded", Some(pos as u64)));
    }
    Ok(())
}
