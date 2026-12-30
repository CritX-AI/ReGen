// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "csv")]
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::{
    Profile,
    csv::{self, Document},
    jsonl, rules,
    source::RunPath,
};
use std::{
    fmt::Write as _,
    io::{BufRead, BufReader, Read},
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
fn evidence_output_admits_the_record_as_well_as_repeated_names() -> Test {
    let bytes = b"id\nx\ny";
    let limits = Limits::bounded();
    let doc = Document::parse(bytes, &limits, &NeverCancel)?;
    let names_only = bytes.len() as u64 + 6 * 2 * 2;
    let error = doc
        .to_json(
            true,
            false,
            &Limits {
                memory_bytes: names_only,
                ..limits
            },
            &NeverCancel,
        )
        .err()
        .ok_or("the retained output and record cannot fit beside the header")?;
    assert_eq!(error.code, "limit_exceeded");
    let refusal = regen_formats::source::Refusal::of(&error).ok_or("missing memory refusal")?;
    assert_eq!(
        (refusal.limit, refusal.allowed),
        ("memory_bytes", names_only)
    );
    assert_eq!(
        doc.to_json(true, false, &limits, &NeverCancel)?,
        b"{\"id\":\"x\"}\n{\"id\":\"y\"}"
    );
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
            Some(if lines {
                "jsonl-to-csv-checked"
            } else {
                "json-to-csv-checked"
            })
        );
    }
    let json_array = doc.to_json(false, true, &limits, &NeverCancel)?;
    assert_eq!(
        csv::from_json(&json_array, true, &limits, &NeverCancel)?,
        normal
    );
    let json_table = rules::adapter("json-to-csv-checked", Profile::Json, Profile::Csv)
        .ok_or("missing JSON to CSV inverse table")?;
    for (src, code) in [
        ("{}", "csv_array"),
        ("[]", "csv_no_records"),
        ("[{}]", "csv_no_columns"),
        ("[1]", "csv_object"),
        (r#"[{"":"x"}]"#, "csv_empty_name"),
        (r#"[{"a":"\u0000"}]"#, "csv_nul"),
        (r#"[{"a":1}]"#, "csv_string"),
        (r#"[{"a":"0"},{}]"#, "csv_columns"),
        (r#"[{"a":"0"},{"a":"1","b":"2"}]"#, "csv_columns"),
    ] {
        let err = csv::from_json(src.as_bytes(), true, &limits, &NeverCancel)
            .err()
            .ok_or("accepted incompatible JSON")?;
        assert!(json_table.refusal(err.code).is_some(), "{}", err.code);
        assert_eq!(err.code, code, "{src}");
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
    for (profile, prefix, input) in [
        (Profile::Csv, "csv", b"\xef\xbb\xbfa,b\r\n\"x,\n\"\"y\",z"),
        (
            Profile::Tsv,
            "tsv",
            b"\xef\xbb\xbfa\tb\r\n\"x\t\n\"\"y\"\tz",
        ),
    ] {
        for final_lf in [false, true] {
            let mut bytes = input.to_vec();
            if final_lf {
                bytes.push(b'\n');
            }
            let mut parts = Vec::new();
            regen_formats::source_units(
                profile,
                &bytes,
                "input",
                &Limits::bounded(),
                &NeverCancel,
                |unit| {
                    if *unit.universe == regen_core::contracts::Universe::Syntax
                        && let [format, kind] = unit.path
                        && format.0 == prefix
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
    }
    Ok(())
}

#[test]
fn tsv_tables_and_inverse() -> Test {
    use Profile::{Csv, Json, Jsonl, Tsv};
    let limits = Limits::bounded();
    let convert = |source, target, bytes: &[u8]| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mode = regen_formats::conversion_mode(source, target).ok_or("missing conversion")?;
        let adapter = rules::adapter(mode, source, target).ok_or("missing table")?;
        assert_eq!(
            adapter.round_trip.map(|r| r.inverse),
            regen_formats::conversion_mode(target, source)
        );
        Ok(regen_formats::convert_plain(
            mode,
            source,
            target,
            bytes,
            &regen_formats::Context::default(),
            &limits,
            &NeverCancel,
            true,
        )?)
    };
    let tabs = b"a,b\tc\n1,2\t3\n";
    let commas = convert(Tsv, Csv, tabs)?;
    assert_eq!(commas, b"\"a,b\",c\n\"1,2\",3\n");
    assert_eq!(convert(Csv, Tsv, &commas)?, tabs);
    let input = "\u{feff}id\tclé\r\n007\té,a\r\n";
    let normalized = "id\tclé\n007\té,a\n";
    let doc = Document::parse_as(Tsv, input.as_bytes(), &limits, &NeverCancel)?;
    assert_eq!(
        doc.serialize(true, &limits, &NeverCancel)?,
        normalized.as_bytes()
    );
    for (profile, expected) in [
        (Json, "[{\"id\":\"007\",\"clé\":\"é,a\"}]\n"),
        (Jsonl, "{\"id\":\"007\",\"clé\":\"é,a\"}\n"),
    ] {
        let bytes = convert(Tsv, profile, input.as_bytes())?;
        assert_eq!(bytes, expected.as_bytes());
        assert_eq!(
            doc.to_json(profile == Jsonl, true, &limits, &NeverCancel)?,
            bytes
        );
        assert_eq!(convert(profile, Tsv, &bytes)?, normalized.as_bytes());
    }
    let mut spans = Vec::new();
    regen_formats::source_index(
        Tsv,
        input.as_bytes(),
        "input",
        &limits,
        &NeverCancel,
        |node| {
            if node.kind == "string" {
                spans.push((node.start, node.end));
            }
            Ok(())
        },
    )?;
    assert_eq!(spans, [(Some(12), Some(15)), (Some(16), Some(20))]);
    let quoted = b"id\ttext\n007\t\"a\tb,\"\"c\"\"\r\nd\"\n";
    let lines = convert(Tsv, Jsonl, quoted)?;
    assert_eq!(
        lines,
        b"{\"id\":\"007\",\"text\":\"a\\tb,\\\"c\\\"\\r\\nd\"}\n"
    );
    assert_eq!(convert(Jsonl, Tsv, &lines)?, quoted);
    assert_eq!(
        convert(Csv, Tsv, b"id,text\n007,a\tb\n")?,
        b"id\ttext\n007\t\"a\tb\"\n"
    );
    Ok(())
}

#[test]
fn tsv_refusals_use_original_byte_offsets_on_both_paths() -> Test {
    for limits in [Limits::bounded(), plain()] {
        for (input, code, offset) in [
            ("é\t\n", "csv_empty_name", 3),
            ("\u{feff}é\t\"é\"\n", "csv_duplicate_name", 6),
            ("a,b\tc\né,x\n", "csv_width", 10),
            ("a\tb\n1\t2\t3\n", "csv_width", 8),
            ("a\tb\n\"x\",y\tz", "csv_after_quote", 7),
            ("a\nx\0", "csv_nul", 3),
            ("a\rb", "csv_line_end", 1),
        ] {
            let error = Document::parse_as(Profile::Tsv, input.as_bytes(), &limits, &NeverCancel)
                .err()
                .ok_or("accepted malformed TSV")?;
            assert_eq!(
                (error.code, error.offset),
                (code, Some(offset)),
                "{input:?}"
            );
        }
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
    ] {
        let err = Document::parse(src.as_bytes(), &limits, &NeverCancel)
            .err()
            .ok_or("profile bound not enforced")?;
        assert_eq!((err.code, err.offset), ("limit_exceeded", Some(pos as u64)));
    }
    Ok(())
}

/// The limits of a plain conversion ([`RunPath::Plain`]): no ceiling on source units or records.
fn plain() -> Limits {
    RunPath::Plain.limits(&Limits::bounded())
}

/// A table of `rows` records made as it is read, so that a test of a million rows holds none of them.
struct Rows {
    head: Vec<u8>,
    row: Box<dyn Fn(u64) -> Vec<u8>>,
    count: u64,
    next: u64,
    pending: Vec<u8>,
    at: usize,
}
impl Rows {
    fn reader(head: &str, rows: u64, row: impl Fn(u64) -> String + 'static) -> BufReader<Self> {
        BufReader::with_capacity(
            64 << 10,
            Self {
                head: head.as_bytes().to_vec(),
                row: Box::new(move |n| row(n).into_bytes()),
                count: rows,
                next: 0,
                pending: Vec::new(),
                at: 0,
            },
        )
    }
}
impl Read for Rows {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.pending.len() {
            self.pending.clear();
            self.at = 0;
            if !self.head.is_empty() {
                self.pending = std::mem::take(&mut self.head);
            }
            while self.pending.len() < 8192 && self.next < self.count {
                let row = (self.row)(self.next);
                self.pending.extend_from_slice(&row);
                self.next += 1;
            }
        }
        let pending = self.pending.get(self.at..).unwrap_or_default();
        let n = buf.len().min(pending.len());
        for (to, from) in buf.iter_mut().zip(pending) {
            *to = *from;
        }
        self.at += n;
        Ok(n)
    }
}
fn csv_rows(rows: u64) -> BufReader<Rows> {
    Rows::reader("id,module,text\n", rows, |n| {
        format!("R{n:07},{},\"Verify, then record \"\"{n}\"\".\"\n", n / 50)
    })
}
fn jsonl_rows(rows: u64) -> BufReader<Rows> {
    Rows::reader("", rows, |n| {
        format!(
            "{{\"id\":\"R{n:07}\",\"module\":\"{}\",\"text\":\"Verify \\u00e9 {n}.\"}}\n",
            n / 50
        )
    })
}
/// The peak of a streaming conversion of `input` to `target`, read from an unbounded generated source.
fn streamed_peak(
    source: Profile,
    input: impl BufRead,
    target: Profile,
) -> Result<jsonl::Streamed, Box<dyn std::error::Error>> {
    let limits = plain();
    let sink = std::io::sink();
    Ok(match source {
        Profile::Csv => csv::convert_stream(input, sink, target, true, &limits, &NeverCancel)?,
        _ => jsonl::convert_stream(input, sink, target, true, &limits, &NeverCancel)?,
    })
}

/// A plain streaming conversion holds a bounded number of records. A million and one
/// rows (above the ceilings on source units and on CSV records that the evidence path keeps) convert with the
/// same peak charge as a thousand, for every pair of CSV and JSON Lines and to JSON; the peak is one record and
/// the buffers it reuses.
#[test]
fn a_streaming_conversion_holds_one_record_whatever_the_row_count() -> Test {
    let pairs = [
        (Profile::Csv, Profile::Csv),
        (Profile::Csv, Profile::Jsonl),
        (Profile::Csv, Profile::Json),
        (Profile::Jsonl, Profile::Jsonl),
        (Profile::Jsonl, Profile::Csv),
        (Profile::Jsonl, Profile::Json),
    ];
    for (source, target) in pairs {
        let input = |rows| {
            if source == Profile::Csv {
                csv_rows(rows)
            } else {
                jsonl_rows(rows)
            }
        };
        let few = streamed_peak(source, input(1000), target)?;
        let many = streamed_peak(source, input(1_000_001), target)?;
        assert_eq!(many.records, 1_000_001, "{source:?} to {target:?}");
        assert!(many.input_bytes > 20_000_000 && many.output_bytes > 20_000_000);
        // Records differ by a few digits: what a longer one adds to a reused buffer, never a record more.
        assert!(
            many.peak - few.peak <= 4096,
            "{source:?} to {target:?}: {} and {}",
            few.peak,
            many.peak
        );
        assert!(
            many.peak < 256 << 10,
            "{source:?} to {target:?}: {}",
            many.peak
        );
    }
    Ok(())
}

/// The whole-table entry points are adapters over the streaming reader and writer: on the plain and on the
/// evidence path every pair writes the same bytes, and those are the bytes the stream gives.
#[test]
fn plain_and_evidence_paths_write_the_same_bytes() -> Test {
    let tables = [
        "\u{feff}\"id\",note,empty\r\n001,\"x,\"\"y\"\"\r\nz\",\n",
        "a\n\n",
        "a\n\"\u{feff}data\"",
        "\"\u{feff}name\"\nx",
        "a,b\nx,",
        "a\n\"x\ry\"",
        "a",
        "k,v\n1,\"tab\tand \\ back\"\n2,\"\u{1}\"\n",
    ];
    for table in tables {
        let bytes = table.as_bytes();
        let mut outputs = Vec::new();
        for limits in [Limits::bounded(), plain()] {
            let doc = Document::parse(bytes, &limits, &NeverCancel)?;
            for final_lf in [false, true] {
                let normal = doc.serialize(final_lf, &limits, &NeverCancel)?;
                let lines = doc.to_json(true, final_lf, &limits, &NeverCancel);
                let array = doc.to_json(false, final_lf, &limits, &NeverCancel);
                let back = lines
                    .as_ref()
                    .ok()
                    .map(|l| csv::from_jsonl(l, final_lf, &limits, &NeverCancel))
                    .transpose()?;
                let lines = lines.map_err(|e| e.code);
                let array = array.map_err(|e| e.code);
                let mut streamed = Vec::new();
                csv::convert_stream(
                    bytes,
                    &mut streamed,
                    Profile::Csv,
                    final_lf,
                    &limits,
                    &NeverCancel,
                )?;
                assert_eq!(streamed, normal);
                if let Ok(lines) = &lines {
                    let doc = jsonl::Document::parse_with_cancel(lines, &limits, &NeverCancel)?;
                    outputs.push((
                        doc.serialize(final_lf, &limits, &NeverCancel)?,
                        doc.to_json_checked(&limits, &NeverCancel)?,
                    ));
                }
                outputs.push((normal, Vec::new()));
                outputs.push((
                    format!("{lines:?}{array:?}{back:?}").into_bytes(),
                    Vec::new(),
                ));
            }
        }
        let (evidence, plain) = outputs.split_at(outputs.len() / 2);
        assert_eq!(evidence, plain, "{table:?}");
    }
    Ok(())
}

/// A conversion through the whole-document entry points, as the provider calls them.
fn whole(
    source: Profile,
    target: Profile,
    bytes: &[u8],
    limits: &Limits,
) -> regen_core::Result<Vec<u8>> {
    match (source, target) {
        (Profile::Csv, Profile::Csv) => {
            Document::parse(bytes, limits, &NeverCancel)?.serialize(true, limits, &NeverCancel)
        }
        (Profile::Csv, _) => Document::parse(bytes, limits, &NeverCancel)?.to_json(
            target == Profile::Jsonl,
            true,
            limits,
            &NeverCancel,
        ),
        (_, Profile::Csv) => csv::from_jsonl(bytes, true, limits, &NeverCancel),
        (_, Profile::Jsonl) => jsonl::Document::parse_with_cancel(bytes, limits, &NeverCancel)?
            .serialize(true, limits, &NeverCancel),
        _ => jsonl::Document::parse_with_cancel(bytes, limits, &NeverCancel)?
            .to_json_checked(limits, &NeverCancel),
    }
}
/// A library stream may have written preceding rows. This checks only the diagnostic.
#[test]
fn a_late_refusal_matches_the_whole_reader_diagnostic() -> Test {
    let ok = (0..2000).fold(String::new(), |mut all, n| {
        let _ = writeln!(all, "{{\"a\":\"{n}\",\"b\":\"x\"}}");
        all
    });
    let csv_ok = (0..2000).fold(String::new(), |mut all, n| {
        let _ = writeln!(all, "{n},x");
        all
    });
    let cases: Vec<(Profile, Profile, String, &str, u64)> = vec![
        // A JSON Lines row that diverges late.
        (
            Profile::Jsonl,
            Profile::Csv,
            format!("{ok}{{\"b\":\"x\",\"a\":\"y\"}}\n"),
            "csv_columns",
            ok.len() as u64 + 1,
        ),
        // An object with a duplicate key, late.
        (
            Profile::Jsonl,
            Profile::Csv,
            format!("{ok}{{\"a\":\"1\",\"a\":\"2\"}}"),
            "",
            0,
        ),
        (
            Profile::Jsonl,
            Profile::Jsonl,
            format!("{ok}{{\"a\":\"1\",\"a\":\"2\"}}"),
            "",
            0,
        ),
        // A table whose last row contradicts its header, with and without its last LF.
        (
            Profile::Csv,
            Profile::Jsonl,
            format!("a,b\n{csv_ok}x,y,z\n"),
            "csv_width",
            0,
        ),
        (
            Profile::Csv,
            Profile::Csv,
            format!("a,b\n{csv_ok}x"),
            "csv_width",
            0,
        ),
        // A malformed last row.
        (
            Profile::Csv,
            Profile::Json,
            format!("a,b\n{csv_ok}x,\"y"),
            "csv_unterminated",
            0,
        ),
        (
            Profile::Jsonl,
            Profile::Json,
            format!("{ok}{{\"a\":"),
            "",
            0,
        ),
        // A conversion refusal early and a malformed record late: the malformed record is the refusal.
        (
            Profile::Jsonl,
            Profile::Csv,
            format!("{{\"a\":\"1\"}}\n{{\"a\":2}}\n{ok}{{"),
            "",
            0,
        ),
    ];
    for (source, target, input, code, offset) in cases {
        let bytes = input.as_bytes();
        let evidence = whole(source, target, bytes, &Limits::bounded())
            .err()
            .ok_or("evidence path accepted it")?;
        let plain_error = whole(source, target, bytes, &plain())
            .err()
            .ok_or("plain path accepted it")?;
        let mut sink = Vec::new();
        let streamed = match source {
            Profile::Csv => {
                csv::convert_stream(bytes, &mut sink, target, true, &plain(), &NeverCancel)
            }
            _ => jsonl::convert_stream(bytes, &mut sink, target, true, &plain(), &NeverCancel),
        }
        .err()
        .ok_or("stream accepted it")?;
        for error in [&plain_error, &streamed] {
            assert_eq!(
                (error.code, error.offset, &error.message),
                (evidence.code, evidence.offset, &evidence.message),
                "{source:?} to {target:?}"
            );
        }
        if !code.is_empty() {
            assert_eq!(evidence.code, code);
        }
        if offset != 0 {
            assert_eq!(evidence.offset, Some(offset));
        }
    }
    Ok(())
}

#[test]
fn row_boundaries_do_not_depend_on_the_input_chunk_size() -> Test {
    let limits = Limits {
        memory_bytes: 4_200,
        ..plain()
    };
    for bytes in [b"0".as_slice(), "\"é\"".as_bytes()] {
        let reader = BufReader::with_capacity(1, bytes);
        let mut lines = jsonl::Lines::new(reader, &limits, &NeverCancel)?;
        assert_eq!(
            lines
                .next_record()?
                .ok_or("missing line")?
                .document
                .source()
                .as_bytes(),
            bytes
        );
    }
    let bom = BufReader::with_capacity(1, b"\xef\xbb\xbf0".as_slice());
    let failure = jsonl::convert_stream(
        bom,
        std::io::sink(),
        Profile::Jsonl,
        true,
        &plain(),
        &NeverCancel,
    )
    .err()
    .ok_or("split BOM accepted")?;
    assert_eq!(
        (failure.code, failure.offset, failure.message.as_str()),
        ("bom", Some(0), "JSONL BOM is not admitted")
    );
    let bytes = b"a,b\nx\n\xff";
    let failure = csv::convert_stream(
        bytes.as_slice(),
        std::io::sink(),
        Profile::Csv,
        true,
        &plain(),
        &NeverCancel,
    )
    .err()
    .ok_or("wrong row width accepted")?;
    assert_eq!((failure.code, failure.offset), ("csv_width", Some(5)));
    let failure = Document::parse(bytes, &plain(), &NeverCancel)
        .err()
        .ok_or("invalid UTF-8 accepted")?;
    assert_eq!((failure.code, failure.offset), ("utf8", Some(6)));
    Ok(())
}

#[test]
fn collected_rows_are_limited_even_when_a_stream_sink_can_accept_them() -> Test {
    let limits = Limits {
        output_bytes: 3,
        ..plain()
    };
    let doc = jsonl::Document::parse(b"0\n1\n", &limits)?;
    let error = doc
        .serialize(true, &limits, &NeverCancel)
        .err()
        .ok_or("collected four bytes")?;
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    let refusal = regen_formats::source::Refusal::of(&error).ok_or("missing output refusal")?;
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        ("output_bytes", 4, 3)
    );
    assert_eq!(
        jsonl::convert_stream(
            b"0\n1\n".as_slice(),
            std::io::sink(),
            Profile::Jsonl,
            true,
            &limits,
            &NeverCancel
        )?
        .output_bytes,
        4
    );
    Ok(())
}

#[test]
fn json_lines_refuses_a_record_past_the_field_limit() -> Test {
    let mut row = String::from("{\"k0\":0");
    for i in 1..1_000_000 {
        write!(row, ",\"k{i}\":0")?;
    }
    row.push_str("}\n");
    for limits in [plain(), Limits::bounded()] {
        let error = jsonl::Document::parse(row.as_bytes(), &limits)
            .err()
            .ok_or("accepted excess width")?;
        let refusal = regen_formats::source::Refusal::of(&error).ok_or("missing width refusal")?;
        assert_eq!(
            (refusal.limit, refusal.observed, refusal.allowed),
            ("fields_per_record", 4097, 4096)
        );
    }
    Ok(())
}

/// The fixed ceiling of 100,000 CSV records is gone on both paths; the ceiling on source units still applies on
/// the evidence path, and none on the plain path.
#[test]
fn more_than_a_hundred_thousand_rows_parse_and_units_bound_the_evidence_path_only() -> Test {
    let table = format!("a\n{}", "x\n".repeat(100_001));
    let doc = Document::parse(table.as_bytes(), &Limits::bounded(), &NeverCancel)?;
    assert_eq!(
        doc.serialize(false, &Limits::bounded(), &NeverCancel)?,
        table.trim_end().as_bytes()
    );
    let wide = format!(
        "a,b,c,d,e,f,g,h,i,j\n{}",
        "1,2,3,4,5,6,7,8,9,0\n".repeat(100_001)
    );
    let refused = Document::parse(wide.as_bytes(), &Limits::bounded(), &NeverCancel)
        .err()
        .ok_or("units admitted")?;
    assert_eq!(refused.message, "source unit population");
    Document::parse(wide.as_bytes(), &plain(), &NeverCancel)?;
    Ok(())
}

/// The hostile cases of rule 2 that apply to rows: a record of a million fields, one huge field, one huge JSON
/// Lines record and deep nesting are refused by their named limits with the charge inside the budget.
#[test]
fn hostile_rows_are_refused_by_their_named_limits_within_the_budget() -> Test {
    let limits = plain();
    let refused = |source: Profile,
                   input: Vec<u8>|
     -> Result<
        (regen_core::Error, Option<regen_formats::source::Refusal>),
        Box<dyn std::error::Error>,
    > {
        let error = match source {
            Profile::Csv => csv::convert_stream(
                input.as_slice(),
                std::io::sink(),
                Profile::Jsonl,
                true,
                &limits,
                &NeverCancel,
            ),
            _ => jsonl::convert_stream(
                input.as_slice(),
                std::io::sink(),
                Profile::Jsonl,
                true,
                &limits,
                &NeverCancel,
            ),
        }
        .err()
        .ok_or("hostile input admitted")?;
        assert_eq!(error.disposition, Disposition::LimitExceeded, "{error:?}");
        let charge = regen_formats::source::Refusal::of(&error);
        Ok((error, charge))
    };
    // A record of a million fields: the header and a data row.
    let million = vec![b'x'; 1]
        .into_iter()
        .chain((1..1_000_000).flat_map(|_| *b",x"))
        .collect::<Vec<u8>>();
    let (error, refusal) = refused(Profile::Csv, million.clone())?;
    assert_eq!(
        (error.message.as_str(), error.offset),
        ("CSV exceeds 4096 fields per record", Some(8192))
    );
    let refusal = refusal.ok_or("no four-part refusal")?;
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        ("fields_per_record", 4097, 4096)
    );
    let names = (0..4096)
        .map(|n| format!("c{n}"))
        .collect::<Vec<_>>()
        .join(",");
    let (error, _) = refused(
        Profile::Csv,
        [format!("{names}\n").as_bytes(), &million].concat(),
    )?;
    assert_eq!(error.message, "CSV exceeds 4096 fields per record");
    // One field above its limit.
    let (error, _) = refused(
        Profile::Csv,
        [b"a\n".as_slice(), &vec![b'y'; csv::MAX_FIELD_BYTES + 10]].concat(),
    )?;
    assert_eq!(
        (error.message.as_str(), error.offset),
        (
            "CSV field exceeds 1048576 decoded UTF-8 bytes",
            Some(2 + csv::MAX_FIELD_BYTES as u64)
        )
    );
    // One JSON Lines record larger than the memory budget: refused while it is read, in four parts.
    let small = RunPath::Plain.limits(&Limits {
        memory_bytes: 64 << 20,
        ..Limits::bounded()
    });
    let huge = [b"{\"a\":\"".as_slice(), &vec![b'z'; 80 << 20], b"\"}\n"].concat();
    let error = jsonl::convert_stream(
        huge.as_slice(),
        std::io::sink(),
        Profile::Jsonl,
        true,
        &small,
        &NeverCancel,
    )
    .err()
    .ok_or("huge record admitted")?;
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    let refusal = regen_formats::source::Refusal::of(&error).ok_or("no four-part refusal")?;
    assert_eq!((refusal.limit, refusal.allowed), ("memory_bytes", 64 << 20));
    assert!(refusal.observed > 64 << 20 && refusal.observed < 128 << 20);
    // Nesting deeper than the depth limit in one record.
    let deep = format!("{}1{}\n", "[".repeat(100), "]".repeat(100));
    let (error, _) = refused(Profile::Jsonl, deep.into_bytes())?;
    assert!(error.message.contains("depth"), "{}", error.message);
    Ok(())
}

/// A plain parse keeps no rows; a caller that needs them (a requirements table, an inventory) reads them again
/// under the evidence path's admission, so a table that path refuses is refused there too.
#[test]
fn a_plain_parse_keeps_no_rows_and_reads_them_again_under_the_same_admission() -> Test {
    let small = Limits {
        memory_bytes: 1 << 20,
        ..Limits::bounded()
    };
    let table = format!("id,text\n{}", "R1,calibrate the sensor\n".repeat(50_000));
    let refused = Document::parse(table.as_bytes(), &small, &NeverCancel)
        .err()
        .ok_or("evidence path admitted")?;
    let plain_small = RunPath::Plain.limits(&small);
    let doc = Document::parse(table.as_bytes(), &plain_small, &NeverCancel)?;
    let collected = doc.serialize(true, &plain_small, &NeverCancel);
    assert_eq!(
        collected.as_ref().err().map(|e| e.disposition),
        Some(Disposition::LimitExceeded)
    );
    let storage = collected
        .as_ref()
        .err()
        .and_then(regen_formats::source::Refusal::of)
        .ok_or("missing retained input admission")?;
    assert_eq!(
        (storage.limit, storage.observed, storage.allowed),
        ("memory_bytes", table.len() as u64, small.memory_bytes)
    );
    let written = csv::convert_stream(
        table.as_bytes(),
        std::io::sink(),
        Profile::Csv,
        true,
        &plain_small,
        &NeverCancel,
    )?;
    assert_eq!(written.output_bytes, table.len() as u64);
    assert_eq!(refused.disposition, Disposition::LimitExceeded);
    // An inventory of the same table, which needs every field with its span, is refused as before.
    let units = regen_formats::source_units(
        Profile::Csv,
        table.as_bytes(),
        "t",
        &plain_small,
        &NeverCancel,
        |_| Ok(()),
    );
    assert_eq!(
        units.err().map(|e| e.disposition),
        Some(Disposition::LimitExceeded)
    );
    Ok(())
}

/// Cancellation stops a stream between records.
#[test]
fn a_stream_is_cancelled_between_records() -> Test {
    struct After(std::cell::Cell<u32>);
    impl Cancellation for After {
        fn is_cancelled(&self) -> bool {
            let n = self.0.get();
            self.0.set(n.saturating_sub(1));
            n == 0
        }
    }
    let error = csv::convert_stream(
        csv_rows(100_000),
        std::io::sink(),
        Profile::Jsonl,
        true,
        &plain(),
        &After(std::cell::Cell::new(5000)),
    )
    .err()
    .ok_or("not cancelled")?;
    assert_eq!(error.disposition, Disposition::Cancelled);
    Ok(())
}

/// Not a test of its own: converts one file to another through the streaming entry point, for the measurement of
/// files above 1 GiB. `REGEN_ROWS_INPUT`, `REGEN_ROWS_OUTPUT`, `REGEN_ROWS_FROM` and `REGEN_ROWS_TO` (csv, jsonl,
/// json) name them; it prints what it read, wrote and charged at most.
#[test]
#[ignore = "a measurement harness run on demand with files named in the environment"]
fn stream_files_named_in_the_environment() -> Test {
    let profile = |name: &str| match name {
        "csv" => Ok(Profile::Csv),
        "jsonl" => Ok(Profile::Jsonl),
        "json" => Ok(Profile::Json),
        _ => Err(format!("unknown format {name}")),
    };
    let var = |name| std::env::var(name).map_err(|_unset| format!("set {name}"));
    let (from, to) = (
        profile(&var("REGEN_ROWS_FROM")?)?,
        profile(&var("REGEN_ROWS_TO")?)?,
    );
    let input = BufReader::with_capacity(1 << 20, std::fs::File::open(var("REGEN_ROWS_INPUT")?)?);
    let output_path = var("REGEN_ROWS_OUTPUT")?;
    let output = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&output_path)?);
    let start = std::time::Instant::now();
    let result = match from {
        Profile::Csv => csv::convert_stream(input, output, to, true, &plain(), &NeverCancel),
        _ => jsonl::convert_stream(input, output, to, true, &plain(), &NeverCancel),
    };
    let seconds = start.elapsed().as_secs_f64();
    let streamed = match result {
        Ok(streamed) => streamed,
        Err(error) => {
            // Whole or nothing: a refused conversion leaves no output.
            std::fs::remove_file(&output_path)?;
            return Err(error.into());
        }
    };
    println!(
        "{{\"records\":{},\"input_bytes\":{},\"output_bytes\":{},\"peak\":{},\"seconds\":{seconds}}}",
        streamed.records, streamed.input_bytes, streamed.output_bytes, streamed.peak
    );
    Ok(())
}

/// The whole-output adapters hold what they write: on the plain path too, a table whose JSON members would
/// repeat long names in every row is refused before it is written, and normalizing it, which repeats none,
/// converts; the stream to a sink holds no output and converts both.
#[test]
fn held_json_output_charges_repeated_names_on_the_plain_path() -> Test {
    let limits = RunPath::Plain.limits(&Limits {
        memory_bytes: 32 << 20,
        ..Limits::bounded()
    });
    let table = format!("{}\n{}", "a".repeat(512 << 10), "x\n".repeat(16));
    let doc = Document::parse(table.as_bytes(), &limits, &NeverCancel)?;
    let error = doc
        .to_json(true, true, &limits, &NeverCancel)
        .err()
        .ok_or("repeated names admitted")?;
    assert!(
        error.message.contains("CSV memory_bytes"),
        "{}",
        error.message
    );
    doc.serialize(true, &limits, &NeverCancel)?;
    let streamed = csv::convert_stream(
        table.as_bytes(),
        std::io::sink(),
        Profile::Jsonl,
        true,
        &limits,
        &NeverCancel,
    )?;
    assert_eq!(streamed.records, 16);
    Ok(())
}

#[test]
fn collecting_lines_preserves_the_original_memory_and_scalar_limits() -> Test {
    // At 16 KiB, subtracting input and line storage still leaves a quarter
    // above 2,500 bytes. Subtracting the retained output on pass two does not.
    let source = format!("\"{}\"\n", "a".repeat(2500));
    let plain = RunPath::Plain.limits(&Limits {
        memory_bytes: 16_384,
        ..Limits::bounded()
    });
    let document = jsonl::Document::parse(source.as_bytes(), &plain)?;
    assert_eq!(
        document.serialize(true, &plain, &NeverCancel)?,
        source.as_bytes()
    );
    let full = Limits {
        memory_bytes: source.len() as u64,
        ..plain
    };
    let error = document
        .serialize(true, &full, &NeverCancel)
        .err()
        .ok_or("accepted excess memory")?;
    let refusal =
        regen_formats::source::Refusal::of(&error).ok_or("missing retained-input refusal")?;
    assert_eq!(
        (refusal.limit, refusal.allowed),
        ("memory_bytes", full.memory_bytes)
    );
    assert!(refusal.observed > refusal.allowed);
    Ok(())
}

#[cfg(feature = "requirements")]
#[test]
fn retaining_a_json_lines_table_must_fit_the_budget() -> Test {
    let source = "0\n".repeat(1000);
    let limits = RunPath::Plain.limits(&Limits {
        memory_bytes: 16_384,
        ..Limits::bounded()
    });
    let document = jsonl::Document::parse(source.as_bytes(), &limits)?;
    let error = document
        .try_into_table()
        .err()
        .ok_or("accepted excess memory")?;
    let refusal = regen_formats::source::Refusal::of(&error).ok_or("missing table refusal")?;
    assert_eq!(
        (refusal.limit, refusal.allowed),
        ("memory_bytes", limits.memory_bytes)
    );
    Ok(())
}

#[test]
fn table_limits_count_decoded_bytes_and_columns_on_both_paths() -> Test {
    for (profile, sep) in [(Profile::Csv, ","), (Profile::Tsv, "\t")] {
        let header = (0..csv::MAX_FIELDS)
            .map(|column| column.to_string())
            .collect::<Vec<_>>()
            .join(sep);
        let full = format!("{header}\n{}\n", sep.repeat(csv::MAX_FIELDS - 1));
        let extra = format!("{header}{sep}extra");
        // The last decoded byte is one quote, written as two.
        let prefix = format!("a\n\"{}", "x".repeat(csv::MAX_FIELD_BYTES - 1));
        let at_limit = format!("{prefix}\"\"\"\n");
        let too_long = format!("{prefix}\"\"x\"\n");
        for limits in [Limits::bounded(), plain()] {
            let parse = |s: &str| {
                Document::parse_as(profile, s.as_bytes(), &limits, &NeverCancel).map(|_| ())
            };
            parse(&full)?;
            parse(&at_limit)?;
            for (input, name, bound, at) in [
                (
                    &extra,
                    "fields_per_record",
                    csv::MAX_FIELDS,
                    header.len() + 1,
                ),
                (
                    &too_long,
                    "field_bytes",
                    csv::MAX_FIELD_BYTES,
                    prefix.len() + 2,
                ),
            ] {
                let error = parse(input).err().ok_or("admitted excess field or byte")?;
                let refusal = error.refusal.as_deref().ok_or("missing named bound")?;
                assert_eq!(error.offset, Some(at as u64));
                assert_eq!(refusal.budget, name);
                assert_eq!(
                    (refusal.ceiling, refusal.observed),
                    (bound as u64, bound as u64 + 1)
                );
            }
        }
    }
    Ok(())
}

#[test]
fn tsv_chunk_boundaries_preserve_escaped_and_multibyte_fields() -> Test {
    let source = "\u{feff}\"a\"\"b\"\tclé\r\n\"x\ty\r\nz\"\t東京\r\n\t";
    let limits = Limits::bounded();
    for size in 1..=source.len() {
        let input = BufReader::with_capacity(size, source.as_bytes());
        let mut reader = csv::Reader::for_profile(Profile::Tsv, input, &limits, &NeverCancel)?;
        assert!(reader.header().iter().eq(["a\"b", "clé"]));
        for expected in [["x\ty\r\nz", "東京"], ["", ""]] {
            let fields = reader.next_record()?.ok_or("missing TSV record")?;
            assert!(fields.iter().eq(expected), "chunk size {size}");
        }
        assert!(reader.next_record()?.is_none());
        assert_eq!(reader.offset(), source.len() as u64);
    }
    Ok(())
}

#[test]
fn tsv_json_writer_quotes_framing_bytes_and_refuses_nul() -> Test {
    let convert = |bytes: &[u8]| {
        regen_formats::convert_plain(
            "json-to-tsv-checked",
            Profile::Json,
            Profile::Tsv,
            bytes,
            &regen_formats::Context::default(),
            &Limits::bounded(),
            &NeverCancel,
            false,
        )
    };
    assert_eq!(
        convert(br#"[{"a\tb":"\r","c":"\n","d":"\t","e":""}]"#)?,
        b"\"a\tb\"\tc\td\te\n\"\r\"\t\"\n\"\t\"\t\"\t\"\""
    );
    for (bytes, at) in [(br#"[{"\u0000":"x"}]"#, 2), (br#"[{"x":"\u0000"}]"#, 6)] {
        let error = convert(bytes).err().ok_or("emitted NUL")?;
        assert_eq!((error.code, error.offset), ("csv_nul", Some(at)));
    }
    Ok(())
}

#[test]
fn tsv_value_equivalence_does_not_upgrade_byte_restoration() -> Test {
    use regen_formats::measure::laws::{Trip, source_restored};
    for (back, grade, state) in [
        ("id\n007\n", "bytes", "pass"),
        ("id\r\n\"007\"\r\n", "values", "pass"),
        ("id\n008\n", "none", "fail"),
        ("id\n", "none", "fail"),
    ] {
        let trip = Trip {
            profile: Profile::Tsv,
            name: "input",
            source: b"id\n007\n",
            back: back.as_bytes(),
            original: None,
        };
        let (metric, observed) =
            source_restored(&trip, "inverse", &[], &[], &Limits::bounded(), &NeverCancel)?;
        assert_eq!(observed, grade);
        assert_eq!(metric.state.as_deref(), Some(state));
        let relation = if grade == "bytes" {
            "bytes"
        } else {
            "tsv-values"
        };
        assert_eq!(metric.relation.as_deref(), Some(relation));
    }
    Ok(())
}
