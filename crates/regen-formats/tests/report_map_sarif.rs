// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "report-map")]
use regen_core::NeverCancel;
use regen_formats::report_map::{MapLimits, Report, apply_with_sources};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAPPING: &[u8] = include_bytes!("../../../examples/report-mapping/sarif.toml");
const REPORT: &str = include_str!("../../../examples/report-mapping/sample.sarif");
const SOURCE: &[u8] = include_bytes!("../../../examples/report-mapping/sample.txt");
fn map(raw: &str, source: Option<&[u8]>) -> regen_core::Result<Report> {
    bound(raw, "sample.txt", source)
}
fn bound(raw: &str, uri: &str, source: Option<&[u8]>) -> regen_core::Result<Report> {
    let files = source
        .into_iter()
        .map(|s| (uri.into(), s.to_vec()))
        .collect::<BTreeMap<_, _>>();
    apply_with_sources(
        MAPPING,
        raw.as_bytes(),
        &files,
        &MapLimits::default(),
        &NeverCancel,
    )
}
#[test]
fn cppcheck_points_bind_to_the_analyzed_source() -> Result<(), Box<dyn std::error::Error>> {
    let raw = include_str!("../../../examples/report-mapping/count.sarif");
    let source = include_bytes!("../../../examples/report-mapping/count.c");
    let missing = bound(raw, "count.c", None)
        .err()
        .ok_or("accepted an unbound point")?;
    assert_eq!(missing.code, "mapping_source_missing");
    assert!(missing.message.contains("count.c"));
    let report = bound(raw, "count.c", Some(source))?;
    assert_eq!(
        serde_json::to_value(&report)?,
        serde_json::from_slice::<Value>(include_bytes!(
            "../../../examples/report-mapping/count-expected.json"
        ))?
    );
    for row in report.rows {
        let id = row.fields.get("rule").ok_or("missing rule ID")?;
        assert_eq!(
            serde_json::from_str::<Value>(raw.get(id.bytes.clone()).ok_or("bad report span")?)?,
            id.value
        );
        let site = row.locations.first().ok_or("missing point")?;
        let start = &site.get("byte_start").ok_or("missing start")?.value;
        assert_eq!(*start, site.get("byte_end").ok_or("missing end")?.value);
    }
    Ok(())
}
#[test]
fn capture_points_at_the_authored_words() -> Result<(), Box<dyn std::error::Error>> {
    let report = bound(REPORT, "file:///C:/work/sample.txt", Some(SOURCE))?;
    let mut words = Vec::new();
    for row in &report.rows {
        // The shipped projection omits snippet text and non-file locations,
        // but never adds a member or changes a value in the reported result.
        let mut stated: Value =
            serde_json::from_str(REPORT.get(row.bytes.clone()).ok_or("bad result span")?)?;
        if let Some(locations) = stated.get_mut("locations").and_then(Value::as_array_mut) {
            locations.retain(|loc| loc.pointer("/physicalLocation/artifactLocation").is_some());
            for loc in locations {
                if let Some(region) = loc
                    .pointer_mut("/physicalLocation/region")
                    .and_then(Value::as_object_mut)
                {
                    region.remove("snippet");
                }
            }
        }
        assert_eq!(serde_json::to_value(row.item())?, stated);
        for site in &row.locations {
            let offset = |key| {
                site.get(key)
                    .and_then(|s| s.value.as_u64())
                    .and_then(|n| usize::try_from(n).ok())
            };
            let range = offset("byte_start").ok_or("missing start")?
                ..offset("byte_end").ok_or("missing end")?;
            words.push(std::str::from_utf8(
                SOURCE.get(range).ok_or("out of range")?,
            )?);
        }
    }
    assert_eq!(
        words,
        ["café", "header", std::str::from_utf8(SOURCE)?, "footer"]
    );
    assert_eq!(
        serde_json::to_value(report)?,
        serde_json::from_slice::<Value>(include_bytes!(
            "../../../examples/report-mapping/sarif-expected.json"
        ))?
    );
    Ok(())
}
fn single(region: &Value, unit: Option<&str>) -> String {
    let mut run = json!({"tool":{"driver":{"name":"test"}},"results":[{"message":{"text":"finding"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"sample.txt"},"region":region}}]}]});
    if let (Some(obj), Some(unit)) = (run.as_object_mut(), unit) {
        obj.insert("columnKind".into(), unit.into());
    }
    json!({"version":"2.1.0", "runs":[run]}).to_string()
}
#[test]
fn multiline_utf16_uses_original_bytes() -> Result<(), Box<dyn std::error::Error>> {
    let source = "\u{feff}𝄞X\r\nfoo\nbar".as_bytes();
    for (unit, start) in [(Some("utf16CodeUnits"), 3), (Some("unicodeCodePoints"), 2)] {
        let report = map(
            &single(
                &json!({"startLine":1,"startColumn":start,"endLine":3,"endColumn":2}),
                unit,
            ),
            Some(source),
        )?;
        let value = serde_json::to_value(report)?;
        assert_eq!(
            value.pointer("/rows/0/locations/0/byte_start/value"),
            Some(&json!(7))
        );
        assert_eq!(
            value.pointer("/rows/0/locations/0/byte_end/value"),
            Some(&json!(15))
        );
        assert_eq!(
            value.pointer("/rows/0/result/locations/0/physicalLocation/region"),
            Some(&json!({"startLine":1,"startColumn":start,"endLine":3,"endColumn":2}))
        );
    }
    Ok(())
}
#[test]
fn refuses_unresolvable_regions_at_report_positions() -> Result<(), Box<dyn std::error::Error>> {
    let whole = single(&json!({"startLine":2}), None);
    check_refusals(&[
        (
            whole.clone(),
            None,
            "mapping_source_missing",
            "\"sample.txt\"",
        ),
        (
            whole.replace("sample.txt", "../escape"),
            Some(SOURCE),
            "mapping_source_missing",
            "\"../escape\"",
        ),
        (
            whole.replace("\"uri\":\"sample.txt\"", "\"index\":0"),
            Some(SOURCE),
            "mapping_artifact_uri",
            "{\"index\":0}",
        ),
        (
            whole.replace("2.1.0", "2.0.0"),
            Some(SOURCE),
            "mapping_version",
            "\"2.0.0\"",
        ),
        (
            single(&json!({"startLine":99}), None),
            Some(SOURCE),
            "mapping_line_column",
            "region",
        ),
        (
            single(
                &json!({"startLine":2,"startColumn":2}),
                Some("utf16CodeUnits"),
            ),
            Some(SOURCE),
            "mapping_line_column",
            "region",
        ),
        (
            single(&json!({"startLine":2}), Some("tabStops")),
            Some(SOURCE),
            "mapping_column_unit",
            "\"tabStops\"",
        ),
        (
            whole,
            Some(&[0xff][..]),
            "mapping_source_encoding",
            "region",
        ),
    ])
}
#[test]
fn refuses_invalid_coordinates_and_run_shapes() -> Result<(), Box<dyn std::error::Error>> {
    check_refusals(&[
        (
            single(&json!({"byteOffset":25,"byteLength":1}), None),
            Some(SOURCE),
            "mapping_byte_range",
            "region",
        ),
        (
            single(&json!({"byteLength":1}), None),
            Some(SOURCE),
            "mapping_byte_range",
            "region",
        ),
        (
            single(&json!({"startLine":2,"endColumn":3}), None),
            Some(SOURCE),
            "mapping_column_unit",
            "region",
        ),
        (
            single(&json!({"startLine":2,"endLine":1}), None),
            Some(SOURCE),
            "mapping_byte_range",
            "region",
        ),
        (
            single(&json!({"startLine":1.5}), None),
            Some(SOURCE),
            "mapping_byte_range",
            "1.5",
        ),
        (
            single(&json!({"byteOffset":-2,"byteLength":1}), None),
            Some(SOURCE),
            "mapping_byte_range",
            "-2",
        ),
        (
            single(&json!({"byteOffset":0,"byteLength":1,"startLine":1}), None),
            Some(SOURCE),
            "mapping_byte_range",
            "region",
        ),
        (
            single(&json!({"charOffset":0}), None),
            Some(SOURCE),
            "mapping_character_offset",
            "region",
        ),
        (
            single(&json!({"byteOffset":0,"byteLength":1,"charOffset":1}), None),
            Some(SOURCE),
            "mapping_byte_range",
            "region",
        ),
        (
            single(
                &json!({"startLine":1,"snippet":{"text":"wrong source"}}),
                None,
            ),
            Some(SOURCE),
            "mapping_source_mismatch",
            "\"wrong source\"",
        ),
        (
            single(&json!({"endColumn":1}), None),
            Some(SOURCE),
            "mapping_missing_member",
            "region",
        ),
        (
            r#"{"version":"2.1.0"}"#.into(),
            None,
            "mapping_missing_member",
            "{",
        ),
        (
            r#"{"version":"2.1.0","runs":[{}]}"#.into(),
            None,
            "mapping_missing_member",
            "{}",
        ),
        (
            r#"{"version":"2.1.0","runs":[{"results":null}]}"#.into(),
            None,
            "mapping_expected_array",
            "null",
        ),
    ])
}
type Refusal<'a> = (String, Option<&'a [u8]>, &'a str, &'a str);
fn check_refusals(cases: &[Refusal<'_>]) -> Result<(), Box<dyn std::error::Error>> {
    for (raw, source, code, token) in cases {
        let error = map(raw, *source).err().ok_or("unexpected mapped report")?;
        assert_eq!(error.code, *code);
        let token = *token;
        let at = if token == "region" {
            raw.find("\"region\":").map(|n| n + "\"region\":".len())
        } else {
            raw.find(token)
        };
        assert_eq!(
            error.offset,
            Some(u64::try_from(at.ok_or("missing input position")?)?)
        );
        let line = match token {
            "{" | "\"2.0.0\"" => 1,
            "{}" | "null" => 3,
            "\"tabStops\"" => 20,
            _ => 19,
        };
        assert_eq!(error.mapping_line, Some(line));
    }
    Ok(())
}

#[test]
fn ambiguous_breaks_only_block_later_coordinates() -> Result<(), Box<dyn std::error::Error>> {
    for ch in ['\r', '\u{85}', '\u{2028}', '\u{2029}'] {
        let source = format!("ok{ch}after\nlast");
        let early = single(&json!({"startLine":1,"endColumn":3}), None);
        let r = serde_json::to_value(map(&early, Some(source.as_bytes()))?)?;
        assert_eq!(
            r.pointer("/rows/0/locations/0/byte_end/value"),
            Some(&json!(2))
        );
        for row in [1, 2, 3] {
            let raw = single(&json!({"startLine":row}), None);
            let err = map(&raw, Some(source.as_bytes()))
                .err()
                .ok_or("accepted ambiguous break")?;
            assert_eq!(err.code, "mapping_line_column");
            assert!(
                err.message
                    .contains(&format!("U+{:04X} at source byte 2", u32::from(ch)))
            );
            assert_eq!(
                err.offset,
                raw.find("{\"startLine\"")
                    .and_then(|p| u64::try_from(p).ok())
            );
        }
    }
    Ok(())
}

#[test]
fn one_index_serves_a_thousand_results() -> Result<(), Box<dyn std::error::Error>> {
    let mut source = vec![b'x'; 4 << 20];
    for byte in source.iter_mut().skip(63).step_by(64) {
        *byte = b'\n';
    }
    let mut doc: Value = serde_json::from_str(&single(
        &json!({"startLine":65_000,"startColumn":3,"endColumn":5}),
        None,
    ))?;
    let row = doc
        .pointer("/runs/0/results/0")
        .ok_or("missing result")?
        .clone();
    *doc.pointer_mut("/runs/0/results")
        .ok_or("missing results")? = Value::Array(vec![row; 1000]);
    let report = map(&doc.to_string(), Some(&source))?;
    assert_eq!(report.sources.len(), 1);
    assert_eq!(report.rows.len(), 1000);
    assert!(report.rows.iter().all(|r| {
        r.locations
            .first()
            .and_then(|s| s.get("byte_start"))
            .is_some_and(|s| s.value == 64_999 * 64 + 2)
    }));
    Ok(())
}

#[test]
fn file_identity_and_non_file_locations() -> Result<(), Box<dyn std::error::Error>> {
    for uri in [
        "./src/a.rs",
        "src/My%20File.cs",
        "file:///C:/work/a.cs?version=a=b",
    ] {
        let mut doc: Value = serde_json::from_str(&single(
            &json!({"byteOffset":0,"byteLength":6,"startLine":1}),
            None,
        ))?;
        let run = doc
            .pointer_mut("/runs/0")
            .and_then(Value::as_object_mut)
            .ok_or("missing run")?;
        let loc = json!({"uri":uri, "uriBaseId":"BASE"});
        run.insert(
            "artifacts".into(),
            json!([{"location":loc, "hashes":{"SHA-256":regen_core::sha256(SOURCE)}}]),
        );
        let sites = run
            .get_mut("results")
            .and_then(|r| r.pointer_mut("/0/locations"))
            .and_then(Value::as_array_mut)
            .ok_or("missing sites")?;
        *sites
            .first_mut()
            .and_then(|s| s.pointer_mut("/physicalLocation/artifactLocation"))
            .ok_or("missing artifact location")? = loc;
        sites.extend([
            json!({"message":{"text":"No site available"}}),
            json!({"logicalLocations":[{"name":"x"}]}),
            json!({"physicalLocation":{"address":{"absoluteAddress":12}}}),
        ]);
        let r = bound(&doc.to_string(), uri, Some(SOURCE))?;
        let source = r.sources.first().ok_or("missing source")?;
        assert_eq!(
            source.sha256,
            "664f3178e51a59524407b5db616b9138c537f1e7a388d59dd0cbcd00cf6706d1"
        );
        assert_eq!(source.length, SOURCE.len());
        let record = serde_json::to_value(r)?;
        assert_eq!(
            record.pointer("/rows/0/non_file_locations"),
            Some(&json!(3))
        );
        assert_eq!(
            record.pointer("/rows/0/locations/0/uriBaseId/value"),
            Some(&json!("BASE"))
        );
        for (ptr, token, code) in [
            (
                "/runs/0/artifacts/0/hashes/SHA-256",
                "\"wrong\"",
                "mapping_source_mismatch",
            ),
            (
                "/runs/0/artifacts/0/location/uriBaseId",
                "\"other\"",
                "mapping_artifact_uri",
            ),
        ] {
            let mut bad = doc.clone();
            *bad.pointer_mut(ptr).ok_or("missing test member")? = serde_json::from_str(token)?;
            let raw = bad.to_string();
            let err = bound(&raw, uri, Some(SOURCE))
                .err()
                .ok_or("accepted a mismatched artifact")?;
            assert_eq!(err.code, code);
            assert_eq!(
                err.offset,
                raw.find(token).and_then(|p| u64::try_from(p).ok())
            );
        }
    }
    Ok(())
}

#[test]
fn state_and_arguments_point_into_the_report() -> Result<(), Box<dyn std::error::Error>> {
    let report = bound(REPORT, "file:///C:/work/sample.txt", Some(SOURCE))?;
    let [warning, pass, footer] = report.rows.as_slice() else {
        return Err("expected three results".into());
    };
    let result = serde_json::to_value(warning.item())?;
    assert_eq!(
        result.pointer("/message/text"),
        Some(&json!("Check {0} and its heading."))
    );
    assert_eq!(result.pointer("/message/arguments/0"), Some(&json!("café")));
    for name in ["arguments", "suppressions"] {
        let field = warning.fields.get(name).ok_or("missing reported field")?;
        for (pointer, bytes) in &field.member_bytes {
            let raw = REPORT.get(bytes.clone()).ok_or("span outside capture")?;
            assert_eq!(
                field.value.pointer(pointer),
                Some(&serde_json::from_str::<Value>(raw)?)
            );
        }
    }
    let pass = serde_json::to_value(pass.item())?;
    assert_eq!(pass.get("kind"), Some(&json!("pass")));
    assert!(pass.get("level").is_none());
    assert!(!footer.fields.contains_key("kind"));
    Ok(())
}

#[test]
fn region_selectors_and_work_have_positions() -> Result<(), Box<dyn std::error::Error>> {
    let grammar = std::str::from_utf8(MAPPING)?;
    let raw = single(&json!({"startLine":1}), None);
    let files = BTreeMap::from([("sample.txt".to_owned(), SOURCE.to_vec())]);
    for (mapping, code, mapping_key, token) in [
        (
            format!(
                "{grammar}\n[locations]\nrows='x'\nfile='x:string'\nbyte_start='x:integer'\nbyte_end='x:integer'"
            ),
            "mapping_grammar",
            "rows = \"locations",
            None,
        ),
        (
            grammar.replace("$.columnKind:string", "$.columnKind:integer"),
            "mapping_selector",
            "column_kind =",
            None,
        ),
        (
            grammar.replace("message.text:string", "message.arguments:strings"),
            "mapping_selector",
            "text =",
            None,
        ),
        (
            grammar.replace(
                "physical_location = \"physicalLocation\"",
                "physical_location = \"other\"",
            ),
            "mapping_cardinality",
            "physical_location =",
            Some("{\"physicalLocation\""),
        ),
    ] {
        let err = apply_with_sources(
            mapping.as_bytes(),
            raw.as_bytes(),
            &files,
            &MapLimits::default(),
            &NeverCancel,
        )
        .err()
        .ok_or("accepted invalid selector")?;
        assert_eq!(err.code, code);
        assert_eq!(
            err.mapping_line,
            mapping
                .lines()
                .position(|l| l.starts_with(mapping_key))
                .map(|n| n + 1)
        );
        assert_eq!(
            err.offset,
            token
                .and_then(|t| raw.find(t))
                .and_then(|n| u64::try_from(n).ok())
        );
    }
    let err = apply_with_sources(
        MAPPING,
        raw.as_bytes(),
        &files,
        &MapLimits {
            work: 0,
            ..MapLimits::default()
        },
        &NeverCancel,
    )
    .err()
    .ok_or("accepted zero work")?;
    assert_eq!(
        (err.code, err.mapping_line, err.offset),
        ("limit_exceeded", Some(1), Some(0))
    );
    Ok(())
}

#[test]
fn run_newlines_control_only_line_regions() -> Result<(), Box<dyn std::error::Error>> {
    for (sequences, source, region) in [
        (json!(["\r\n"]), "a\nb", json!({"startLine":2})),
        (json!(["\n"]), "a\r\nb", json!({"startLine":1})),
    ] {
        let raw = single(&region, None).replace(
            "\"results\":",
            &format!("\"newlineSequences\":{sequences},\"results\":"),
        );
        check_refusals(&[(
            raw,
            Some(source.as_bytes()),
            "mapping_line_column",
            &sequences.to_string(),
        )])?;
        let raw = single(&json!({"byteOffset":1}), None).replace(
            "\"results\":",
            &format!("\"newlineSequences\":{sequences},\"results\":"),
        );
        assert_eq!(
            map(&raw, Some(source.as_bytes()))?.newline_rules,
            ["unsupported_for_lines"]
        );
    }
    for ch in ['\r', '\u{85}', '\u{2028}', '\u{2029}'] {
        let source = format!("a{ch}b\nz");
        let raw = single(&json!({"startLine":2}), None);
        check_refusals(&[(
            raw.clone(),
            Some(source.as_bytes()),
            "mapping_line_column",
            "region",
        )])?;
        for sequences in [json!(["\r\n", "\n"]), json!(["\n", "\r\n"])] {
            let stated = raw.replace(
                "\"results\":",
                &format!("\"newlineSequences\":{sequences},\"results\":"),
            );
            let report = map(&stated, Some(source.as_bytes()))?;
            assert_eq!(report.newline_rules, ["stated_crlf_lf"]);
            let record = serde_json::to_value(report)?;
            assert_eq!(
                record.pointer("/rows/0/locations/0/byte_start/value"),
                Some(&json!(source.len() - 1))
            );
        }
    }
    Ok(())
}

#[test]
fn insertion_points_and_redundant_character_units() -> Result<(), Box<dyn std::error::Error>> {
    let source = "𝄞x\r\n".as_bytes();
    for (coords, unit, point) in [
        (json!({"byteOffset":1,"charOffset":-1}), None, 1),
        (
            json!({"byteOffset":-1,"startLine":1,"startColumn":5,"endColumn":5}),
            Some("unicodeCodePoints"),
            7,
        ),
        (
            json!({"byteOffset":4,"charOffset":2}),
            Some("utf16CodeUnits"),
            4,
        ),
        (
            json!({"byteOffset":4,"charOffset":1}),
            Some("unicodeCodePoints"),
            4,
        ),
        (json!({"byteOffset":0,"charOffset":0}), None, 0),
    ] {
        let record = serde_json::to_value(map(&single(&coords, unit), Some(source))?)?;
        for field in ["byte_start", "byte_end"] {
            assert_eq!(
                record.pointer(&format!("/rows/0/locations/0/{field}/value")),
                Some(&json!(point))
            );
        }
        assert_eq!(
            record.pointer("/rows/0/result/locations/0/physicalLocation/region"),
            Some(&coords)
        );
    }
    check_refusals(&[
        (
            single(&json!({"byteOffset":4,"charOffset":1}), None),
            Some(source),
            "mapping_byte_range",
            "region",
        ),
        (
            single(
                &json!({"startLine":1,"startColumn":4,"endColumn":4}),
                Some("unicodeCodePoints"),
            ),
            Some(source),
            "mapping_line_column",
            "region",
        ),
    ])
}

#[test]
fn work_counts_scanned_bytes() -> Result<(), Box<dyn std::error::Error>> {
    let files = BTreeMap::from([("sample.txt".into(), vec![b'x'; 1_000_000])]);
    let run = |raw: &str, work| {
        apply_with_sources(
            MAPPING,
            raw.as_bytes(),
            &files,
            &MapLimits {
                work,
                ..MapLimits::default()
            },
            &NeverCancel,
        )
    };
    let raw = single(
        &json!({"startLine":1,"startColumn":1_000_001,"endColumn":1_000_001}),
        None,
    );
    run(&raw, 3_000_256)?;
    for (budget, token) in [
        (2_999_999, raw.find("\"region\":").map(|i| i + 9)),
        (999_999, raw.find("\"sample.txt\"")),
    ] {
        let e = run(&raw, budget).err().ok_or("uncharged source work")?;
        assert_eq!(
            (e.code, e.mapping_line, e.offset),
            (
                "limit_exceeded",
                Some(19),
                Some(u64::try_from(token.ok_or("missing token")?)?)
            )
        );
    }
    run(
        &single(&json!({"startLine":1,"startColumn":3}), None),
        1_000_256,
    )?;
    let raw = single(&json!({"byteOffset":999_999,"charOffset":999_999}), None);
    let e = run(&raw, 1_999_998)
        .err()
        .ok_or("uncharged character prefix")?;
    assert_eq!(
        (e.code, e.mapping_line, e.offset),
        (
            "limit_exceeded",
            Some(19),
            raw.find("\"region\":")
                .and_then(|i| u64::try_from(i + 9).ok())
        )
    );
    Ok(())
}

#[test]
fn member_refusals_point_at_the_offending_value() -> Result<(), Box<dyn std::error::Error>> {
    let site = |artifact| json!({"physicalLocation":{"artifactLocation":artifact}});
    let result = |site| json!({"message":{"text":"ok"},"locations":[site]});
    let with = |value: Value| json!({"message":{"text":"ok"},"suppressions":value});
    for (rows, code, line, token) in [
        (
            json!([with(json!([{"status":"accepted"}]))]),
            "mapping_missing_member",
            9,
            "{\"status\"",
        ),
        (
            json!([with(json!(123))]),
            "mapping_expected_array",
            9,
            "123",
        ),
        (json!([with(json!([123]))]), "mapping_type", 9, "123"),
        (
            json!([with(json!([{"kind":123}]))]),
            "mapping_type",
            9,
            "123",
        ),
        (
            json!([{"message":{"text":"ok","arguments":123}}]),
            "mapping_expected_array",
            10,
            "123",
        ),
        (
            json!([{"message":{"text":"ok","arguments":[123]}}]),
            "mapping_type",
            10,
            "123",
        ),
        (
            json!([result(json!({"physicalLocation":{}}))]),
            "mapping_missing_member",
            19,
            "{}",
        ),
        (
            json!([result(site(json!({"uri":123})))]),
            "mapping_type",
            19,
            "123",
        ),
        (
            json!([result(site(json!({"uri":"sample.txt","uriBaseId":123})))]),
            "mapping_type",
            19,
            "123",
        ),
        (
            json!([
                result(site(json!({"uri":"sample.txt","uriBaseId":"A"}))),
                result(site(json!({"uri":"sample.txt","uriBaseId":"B"})))
            ]),
            "mapping_artifact_uri",
            19,
            "\"B\"",
        ),
    ] {
        let raw =
            json!({"version":"2.1.0","runs":[{"tool":{"driver":{"name":"test"}},"results":rows}]})
                .to_string();
        let err = map(&raw, Some(SOURCE))
            .err()
            .ok_or("invalid member accepted")?;
        assert_eq!(
            (err.code, err.mapping_line, err.offset),
            (
                code,
                Some(line),
                Some(u64::try_from(raw.find(token).ok_or("missing token")?)?)
            )
        );
    }
    Ok(())
}
