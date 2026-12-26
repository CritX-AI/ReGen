// SPDX-License-Identifier: Apache-2.0
#![expect(
    clippy::indexing_slicing,
    reason = "J-TEST: compare fixed output rows and spans with the original input bytes"
)]

use crate::report_map::{BuiltinFormat as Format, MapLimits, Report, map_builtin};
use regen_core::{MapLimit, NeverCancel, contracts::DiagnosticPhase, sha256};
use serde_json::json;
use std::collections::BTreeMap;

type Test = Result<(), Box<dyn std::error::Error>>;

fn read(format: Format, input: &str) -> regen_core::Result<Report> {
    map_builtin(
        format,
        input.as_bytes(),
        &BTreeMap::new(),
        &MapLimits::default(),
        &NeverCancel,
    )
}

#[test]
fn telemetry_preserves_quoted_cells_and_logical_record_ranges() -> Test {
    let first = "001,drive,rpm,\"1,200\",ok,\"shaft \"\"A\"\"\r\nµs\"";
    let last = "002,drive,temp,95.0,FAULT,";
    let input = format!("seq,subsystem,channel,value,status,note/~\r\n{first}\r\n{last}");
    let report = read(Format::TelemetryCsv, &input)?;
    assert_eq!(report.rows.len(), 2);
    assert_eq!(report.sources[0].sha256, sha256(input.as_bytes()));
    assert_eq!(report.sources[0].length, input.len());
    let row = &report.rows[0];
    assert_eq!(&input[row.bytes.clone()], first);
    assert_eq!(row.fields["rule"].value, "drive:rpm");
    assert_eq!(row.fields["row_index"].value, 1);
    assert_eq!(row.fields["severity"].value, "info");
    let data = &row.fields["data"];
    assert_eq!(data.bytes, row.bytes);
    assert_eq!(
        data.value,
        json!({"seq":"001","subsystem":"drive","channel":"rpm",
        "value":"1,200","status":"ok","note/~":"shaft \"A\"\r\nµs"})
    );
    assert_eq!(&input[data.member_bytes["/value"].clone()], "\"1,200\"");
    assert_eq!(
        &input[data.member_bytes["/note~1~0"].clone()],
        "\"shaft \"\"A\"\"\r\nµs\""
    );
    let result = serde_json::to_value(row.item())?;
    assert_eq!(result["level"], "note");
    assert_eq!(result["ruleId"], "drive:rpm");
    assert!(
        result["message"]["text"]
            .as_str()
            .is_some_and(|s| s.contains("seq=001"))
    );
    let row = &report.rows[1];
    assert_eq!(&input[row.bytes.clone()], last);
    assert_eq!(row.fields["row_index"].value, 2);
    assert_eq!(row.fields["severity"].value, "error");
    assert_eq!(row.fields["data"].value["note/~"], "");
    assert_eq!(
        row.fields["data"].member_bytes["/note~1~0"],
        input.len()..input.len()
    );
    Ok(())
}

#[test]
fn telemetry_uses_status_and_preserves_a_producer_row_index() -> Test {
    let report = read(
        Format::TelemetryCsv,
        "row_index,status\n007,degraded\n8,warn\n9,error\n10,fail\n11,\n",
    )?;
    for (i, severity) in ["warning", "warning", "error", "error", "info"]
        .iter()
        .enumerate()
    {
        let row = &report.rows[i];
        assert_eq!(row.fields["rule"].value, format!("sample:{}", i + 1));
        assert_eq!(row.fields["severity"].value, *severity);
    }
    assert_eq!(report.rows[0].fields["data"].value["row_index"], "007");
    Ok(())
}

#[test]
fn telemetry_rejects_bad_headers_quotes_nuls_and_ragged_rows() -> Test {
    for (input, code) in [
        ("", "csv_header"),
        ("seq\n1", "telemetry_header"),
        ("seq,µs\n1,2", "telemetry_header"),
        ("seq, \n1,2", "telemetry_header"),
        ("seq,\n1,2", "csv_empty_name"),
        ("a,\"a\"\n1,2", "csv_duplicate_name"),
        ("a,b\r\n", "measurement_empty"),
        ("a,b\n1,2\n3", "csv_width"),
        ("a,b\n1,2,3", "csv_width"),
        ("a,b\n1,2\n\n", "csv_width"),
        ("a,b\n1,\0", "csv_nul"),
        ("a,b\n1,\"two", "csv_unterminated"),
        ("a,b\n1,\"two\"x", "csv_after_quote"),
    ] {
        let e = read(Format::TelemetryCsv, input)
            .err()
            .ok_or("accepted malformed telemetry")?;
        assert_eq!(e.code, code, "{input:?}");
        assert_eq!(e.phase, DiagnosticPhase::Input);
    }
    Ok(())
}

#[test]
fn trace_preserves_extended_objects_and_untrimmed_line_ranges() -> Test {
    let first = r#"  {"stimulus_id":"s-µ","decision":"trip","outputs":{"x":9007199254740993},"final_state":"safe","fault_latched":true,"exit_code":0,"elapsed_us":12,"probe_events":0,"a/b~":null}  "#;
    let second =
        r#"{"decision":"continue","stimulus_id":"s2","fault_latched":false,"exit_code":-1}"#;
    let last = r#"{"stimulus_id":"s3","decision":"hold"}"#;
    let input = format!("\n{first}\r\n \t\r\n{second}\n{last}");
    let report = read(Format::InstrumentationJsonl, &input)?;
    assert_eq!(report.rows.len(), 3);
    assert_eq!(report.sources[0].sha256, sha256(input.as_bytes()));
    for (row, line) in report.rows.iter().zip([first, second, last]) {
        assert_eq!(&input[row.bytes.clone()], line);
        let data = &row.fields["data"];
        assert_eq!(data.value, serde_json::from_str::<serde_json::Value>(line)?);
        assert_eq!(data.bytes, row.bytes);
        assert_eq!(row.fields["rule"].bytes, data.member_bytes["/stimulus_id"]);
    }
    let fields = &report.rows[0].fields;
    assert_eq!(fields["rule"].value, "s-µ");
    assert_eq!(&input[fields["rule"].bytes.clone()], "\"s-µ\"");
    assert_eq!(
        &input[fields["data"].member_bytes["/outputs"].clone()],
        r#"{"x":9007199254740993}"#
    );
    assert_eq!(
        &input[fields["data"].member_bytes["/a~1b~0"].clone()],
        "null"
    );
    assert_eq!(
        fields["text"].value,
        "decision=trip, final_state=safe, exit_code=0, elapsed_us=12, probe_events=0"
    );
    assert_eq!(fields["severity"].value, "warning");
    assert_eq!(report.rows[1].fields["severity"].value, "warning");
    assert_eq!(report.rows[2].fields["severity"].value, "info");
    assert_eq!(report.rows[2].fields["text"].value, "decision=hold");
    Ok(())
}

#[test]
fn trace_rejects_duplicate_ids_and_locates_late_errors() -> Test {
    let first = "{\"stimulus_id\":\"µ\",\"decision\":\"go\"}\r\n\r\n";
    for (tail, code, token) in [
        (
            r#"{"stimulus_id":"\u00b5","decision":"go"}"#,
            "instrumentation_duplicate",
            r#""\u00b5""#,
        ),
        (
            r#"{"stimulus_id":"next","decision":"go","exit_code":1.1}"#,
            "instrumentation_type",
            "1.1",
        ),
        (
            r#"{"stimulus_id":"next","decision":"go","outputs":false}"#,
            "instrumentation_type",
            "false",
        ),
    ] {
        let e = read(Format::InstrumentationJsonl, &format!("{first}{tail}"))
            .err()
            .ok_or("accepted bad trace")?;
        assert_eq!(e.code, code);
        assert_eq!(
            e.offset,
            Some((first.len() + tail.find(token).ok_or("token")?) as u64)
        );
    }
    let e = read(Format::InstrumentationJsonl, &format!("{first}{{"))
        .err()
        .ok_or("accepted truncated JSON")?;
    assert!(e.offset.is_some_and(|at| at >= first.len() as u64));
    Ok(())
}

#[test]
fn trace_requires_typed_fields_and_unique_keys() {
    for input in [
        "",
        "\r\n \t\n",
        "[]",
        "false",
        "{}",
        r#"{"decision":"go"}"#,
        r#"{"stimulus_id":"id"}"#,
        r#"{"stimulus_id":"","decision":"go"}"#,
        r#"{"stimulus_id":5,"decision":"stop"}"#,
        r#"{"stimulus_id":"id","decision":" "}"#,
        r#"{"stimulus_id":"id","decision":null}"#,
        r#"{"stimulus_id":"id","decision":"go","decision":"stop"}"#,
    ] {
        assert!(
            read(Format::InstrumentationJsonl, input).is_err(),
            "{input}"
        );
    }
    for field in [
        r#""outputs":[]"#,
        r#""final_state":false"#,
        r#""fault_latched":0"#,
        r#""exit_code":"1""#,
        r#""elapsed_us":-1"#,
        r#""probe_events":1.5"#,
        r#""probe_events":18446744073709551616"#,
        r#""elapsed_us":null"#,
        r#""outputs":{"$serde_json::private::Number":"5"}"#,
    ] {
        let input = format!(r#"{{"stimulus_id":"id","decision":"go",{field}}}"#);
        assert!(
            read(Format::InstrumentationJsonl, &input).is_err(),
            "{field}"
        );
    }
}

#[test]
fn repeated_header_expansion_is_charged_at_the_offending_record() -> Test {
    let input = format!("seq,{}\n{}", "x".repeat(1024), ",\n".repeat(100));
    let limits = MapLimits {
        output_bytes: 4096,
        ..MapLimits::default()
    };
    let e = map_builtin(
        Format::TelemetryCsv,
        input.as_bytes(),
        &BTreeMap::new(),
        &limits,
        &NeverCancel,
    )
    .err()
    .ok_or("accepted expanded rows")?;
    assert_eq!(e.map_limit, Some(MapLimit::OutputBytes));
    assert!(e.offset.is_some_and(|offset| offset < 1040));
    Ok(())
}
