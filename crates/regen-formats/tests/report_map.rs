// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "report-map")]
use regen_core::NeverCancel;
use regen_formats::report_map::{self as map, MapLimits, Report};
use serde_json::{Value, json};
const M: &[u8] = include_bytes!("../../../examples/report-mapping/clippy-jsonl.toml");
const RAW: &[u8] = include_bytes!("../../../examples/report-mapping/clippy.jsonl");
fn run(m: &[u8], r: &[u8]) -> regen_core::Result<Report> {
    map::apply(m, r, &MapLimits::default(), &NeverCancel)
}
#[test]
fn clippy_capture() {
    let expected: Value = serde_json::from_slice(include_bytes!(
        "../../../examples/report-mapping/expected.json"
    ))
    .unwrap();
    let r = run(M, RAW).unwrap();
    assert_eq!(&RAW[r.completion.as_ref().unwrap().bytes.clone()], b"true");
    assert_eq!(
        &RAW[r.rows[0].fields["package"].bytes.clone()],
        br#""path+file:///example/latch#latch@0.1.0""#
    );
    assert_eq!(serde_json::to_value(r).unwrap(), expected);
}
#[test]
fn keep_two_primary_sites() {
    let mut stream: Vec<Value> = serde_json::Deserializer::from_slice(RAW)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    let spans = stream[0]["message"]["spans"].as_array_mut().unwrap();
    let mut secondary = spans[0].clone();
    secondary["is_primary"] = false.into();
    secondary["file_name"] = "not-a-site.rs".into();
    spans.push(secondary);
    let mut other = spans[0].clone();
    other["file_name"] = "other.rs".into();
    other["byte_start"] = 100.into();
    other["byte_end"] = 109.into();
    spans.push(other);
    let bytes = stream
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let r = run(M, bytes.as_bytes()).unwrap();
    assert_eq!(r.rows.len(), 1);
    let files = r.rows[0]
        .locations
        .iter()
        .map(|f| {
            (
                &f["file"].value,
                &f["byte_start"].value,
                &f["byte_end"].value,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        files,
        [
            (&json!("src/lib.rs"), &json!(40), &json!(72)),
            (&json!("other.rs"), &json!(100), &json!(109))
        ]
    );
    let item = serde_json::to_value(r.rows[0].item()).unwrap();
    assert_eq!(item["locations"].as_array().unwrap().len(), 2);
    assert_eq!(
        item["locations"][1]["physicalLocation"]["region"],
        json!({"byteOffset":100,"byteLength":9})
    );
}
#[test]
fn zero_findings_still_need_selected_terminal() {
    let empty = run(M, b"{\"reason\":\"build-finished\",\"success\":false}").unwrap();
    assert!(empty.rows.is_empty());
    assert_eq!(empty.completion.unwrap().value, false);
    let err = run(M, b"{\"reason\":\"build-finished\"}").unwrap_err();
    assert!(
        err.message
            .contains("mapping line 4, input byte 0: missing member success")
    );
    assert!(run(M, b"").is_err());
    assert!(run(M,b"{\"reason\":\"build-finished\",\"success\":true}\n{\"reason\":\"build-finished\",\"success\":true}").is_err());
}
#[test]
fn parser_spans_point_into_original() {
    for (source, raw) in [
        ("json", r#"{"a":[{"v":"ok"}]}"#),
        ("yaml", "a:\n  - v: \"ok\"\n"),
        ("toml", "[[a]]\nv = \"ok\"\n"),
    ] {
        let mapping = format!(
            "source='{source}'\ndialect='junit'\nrows='$.a'\n[fields]\nstatus={{select='v:string',translate={{ok='passed'}}}}\nignored={{select='missing:string',optional=true}}"
        );
        let r = run(mapping.as_bytes(), raw.as_bytes()).unwrap();
        let f = &r.rows[0].fields;
        assert_eq!(f["status"].value, "passed");
        assert!(!f.contains_key("ignored"));
        assert_eq!(&raw[f["status"].bytes.clone()], "\"ok\"");
    }
}
#[test]
fn refuses_limits_instead_of_partial_results() {
    use regen_core::MapLimit::*;
    for (limits, (line, offset, name)) in [
        MapLimits {
            report_bytes: RAW.len() - 1,
            ..Default::default()
        },
        MapLimits {
            mapping_bytes: M.len() - 1,
            ..Default::default()
        },
        MapLimits {
            steps: 1,
            ..Default::default()
        },
        MapLimits {
            rows: 1,
            ..Default::default()
        },
        MapLimits {
            output_bytes: 16,
            ..Default::default()
        },
    ]
    .into_iter()
    .zip([
        (1, Some((RAW.len() - 1) as u64), ReportBytes),
        (1, None, MappingBytes),
        (3, None, Steps),
        (4, Some(0), Rows),
        (4, Some(2516), OutputBytes),
    ]) {
        let e = map::apply(M, RAW, &limits, &NeverCancel).unwrap_err();
        assert_eq!(
            (e.mapping_next_action(), e.map_limit),
            (Some("raise_limit"), Some(name))
        );
        assert_eq!(
            (e.code, e.mapping_line, e.offset),
            ("limit_exceeded", Some(line), offset),
            "{e}"
        );
    }
}
#[test]
fn radix_conversion_names_the_output_budget() {
    let raw = format!("a: 0x{}\nrows: []", "f".repeat(64));
    let err = map::apply(
        b"source='yaml'\ndialect='junit'\nrows='$.rows'\ncompletion='$.a:integer'\n[fields]",
        raw.as_bytes(),
        &MapLimits {
            output_bytes: 100,
            ..Default::default()
        },
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(
        (err.map_limit, err.mapping_line, err.offset),
        (Some(regen_core::MapLimit::OutputBytes), Some(4), Some(3))
    );
}
#[test]
fn invalid_unused_path_is_not_a_zero_finding_success() {
    let err = run(
        b"source='json'\ndialect='junit'\nrows='$'\n[fields]\nx='a..v:string'",
        b"[]",
    )
    .unwrap_err();
    assert!(err.message.contains("mapping line 5"));
}

#[test]
fn selector_steps_are_independent_of_parser_depth() {
    let m = b"source='json'\ndialect='junit'\nrows='$'\n[fields]\ncase='v:string'";
    let raw = br#"[{"v":"first","extra":{"too":{"deep":true}}}]"#;
    let deep = format!("{}0{}", "[".repeat(70), "]".repeat(70));
    let err = map::apply(
        m,
        deep.as_bytes(),
        &MapLimits {
            steps: 128,
            ..Default::default()
        },
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(
        (err.code, err.mapping_next_action()),
        ("limit_exceeded", Some("fix_report"))
    );
    let report = map::apply(
        m,
        raw,
        &MapLimits {
            steps: 1,
            rows: 1,
            report_bytes: raw.len(),
            mapping_bytes: m.len(),
            ..Default::default()
        },
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(report.rows[0].item()).unwrap(),
        json!({"name":"first"})
    );
}
#[test]
fn exact_filters_follow_yaml_aliases_and_toml_lexemes() {
    for (src, body) in [
        (
            "toml",
            "rows=[{weight=0.12345678901234567891,v='first'},{weight=0.12345678901234567892,v='second'}]",
        ),
        (
            "yaml",
            "a: &a {weight: 0.12345678901234567891, v: first}\nrows: [*a, {weight: 0.12345678901234567892, v: second}]\n",
        ),
    ] {
        let m = format!(
            "source='{src}'\ndialect='junit'\nrows='$.rows[*][weight=0.12345678901234567891]'\n[fields]\ncase='v:string'"
        );
        let report = run(m.as_bytes(), body.as_bytes()).unwrap();
        assert_eq!(report.rows.len(), 1);
        assert_eq!(report.rows[0].fields["case"].value, "first");
    }
}

#[test]
fn filters_refuse_shape_changes_but_allow_missing_members() {
    let mapping = std::str::from_utf8(M).unwrap();
    let wrong = mapping.replace("rows = '$[*]", "rows = '$");
    let err = run(wrong.as_bytes(), RAW).unwrap_err();
    assert_eq!(err.offset, Some(0));
    assert!(err.message.contains("filter needs an object"));
    for member in ["{}", "[]"] {
        let raw =
            format!("{{\"reason\":{member}}}\n{{\"reason\":\"build-finished\",\"success\":true}}");
        let err = run(M, raw.as_bytes()).unwrap_err();
        assert_eq!(err.offset, Some(10));
        assert!(err.message.contains("not a scalar"));
    }
    let report = run(M, b"{}\n{\"reason\":\"build-finished\",\"success\":true}").unwrap();
    assert!(report.rows.is_empty());
}
#[test]
fn filters_require_the_literal_type_and_compare_number_tokens() {
    let mapping = |source, literal| {
        format!("source='{source}'\ndialect='junit'\nrows='$.rows[*][v={literal}]'\n[fields]")
    };
    for (source, raw, literal, member) in [
        ("json", r#"{"rows":[{"v":"true"}]}"#, "true", "\"true\""),
        ("yaml", "rows: [{v: 2}]", "\"error\"", "2"),
        ("toml", "rows=[{v=2026-01-01}]", "\"date\"", "2026"),
    ] {
        let e = run(mapping(source, literal).as_bytes(), raw.as_bytes()).unwrap_err();
        assert_eq!(
            (e.code, e.mapping_line, e.offset),
            (
                "mapping_filter_type",
                Some(3),
                Some(raw.find(member).unwrap() as u64)
            )
        );
    }
    let raw = br#"{"rows":[{},{"v":null},{"v":0},{"v":-0},{"v":0.0}]}"#;
    let report = run(mapping("json", "-0").as_bytes(), raw).unwrap();
    assert_eq!(report.rows.len(), 1);
    assert_eq!(&raw[report.rows[0].bytes.clone()], br#"{"v":-0}"#);
}
#[test]
fn code_less_clippy_diagnostic() {
    let raw = br#"{"reason":"compiler-message","message":{"code":null,"level":"failure-note","message":"no code","spans":[]},"package_id":"p","target":{"name":"t"}}
{"reason":"build-finished","success":false}"#;
    let r = run(M, raw).unwrap();
    assert_eq!(
        serde_json::to_value(r.rows[0].item()).unwrap(),
        json!({"level":"note","message":{"text":"no code"}})
    );
    assert_eq!(r.completion.unwrap().value, false);
}

#[test]
fn typed_mapping_faults_distinguish_compile_and_input() {
    let mapping = |field: &str| {
        format!("source='json'\ndialect='junit'\nrows='$'\n[fields]\noutcome={field}")
    };
    for (field, raw, code, offset) in [
        (
            "{select='v:string',optionel=true}",
            "not parsed",
            "mapping_field",
            None,
        ),
        ("'v:string'", "[{}]", "mapping_missing_member", Some(1)),
        ("'v:string'", "[{\"v\":false}]", "mapping_type", Some(6)),
        (
            "'v[*]:string'",
            "[{\"v\":[1,2]}]",
            "mapping_cardinality",
            Some(1),
        ),
        (
            "{select='v:string',translate={}}",
            "[{\"v\":\"ok\"}]",
            "mapping_unmapped_value",
            Some(6),
        ),
        (
            "'v:string'",
            "[{\"v\":\"ok\"}]",
            "mapping_dialect_value",
            Some(6),
        ),
    ] {
        let err = run(mapping(field).as_bytes(), raw.as_bytes()).unwrap_err();
        assert_eq!(
            (err.code, err.mapping_line, err.offset),
            (code, Some(5), offset)
        );
        assert_eq!(
            err.mapping_next_action(),
            Some(if code == "mapping_field" {
                "fix_mapping"
            } else {
                "fix_report"
            })
        );
        if code == "mapping_field" {
            assert!(err.message.contains("optionel"));
        }
    }
    for (from, code) in [("json", "mapping_source"), ("junit", "mapping_dialect")] {
        let err = run(
            mapping("'v:string'").replace(from, "unknown").as_bytes(),
            b"[]",
        )
        .unwrap_err();
        assert_eq!(
            (err.code, err.offset, err.mapping_next_action()),
            (code, None, Some("fix_mapping"))
        );
    }
    let err = map::apply(
        mapping("'v:string'").as_bytes(),
        b"[]",
        &MapLimits {
            output_bytes: 1,
            ..Default::default()
        },
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(
        (err.offset, err.map_limit),
        (None, Some(regen_core::MapLimit::OutputBytes))
    );
    let m = mapping("'v:string'")
        .replace("junit", "sarif@2.1.0")
        .replace("outcome=", "level=");
    assert_eq!(
        run(m.as_bytes(), br#"[{"v":"help"}]"#).unwrap_err().code,
        "mapping_dialect_value"
    );
}
#[test]
fn scope_does_not_expand_with_completion() {
    let m = b"source='json'\ndialect='junit'\nrows='$.rows'\ncompletion='$.done:boolean'\ncompleted_subjects='$.ran[*]:string'\nomissions='$.omitted[*]:string'\n[fields]";
    let r = run(m, br#"{"rows":[],"done":true,"ran":["A"],"omitted":["B"]}"#).unwrap();
    assert!(r.rows.is_empty());
    assert_eq!(r.completion.unwrap().value, true);
    let values =
        |v: Option<Vec<map::Selected>>| v.unwrap().into_iter().map(|s| s.value).collect::<Vec<_>>();
    assert_eq!(values(r.completed_subjects), [json!("A")]);
    assert_eq!(values(r.omissions), [json!("B")]);
}
#[test]
fn malformed_report_is_not_zero_findings() {
    for raw in [
        r#"{"reason":"a","reason":"build-finished","success":true}"#,
        "{}\n{",
        "{}\n\n",
    ] {
        let err = run(M, raw.as_bytes()).unwrap_err();
        assert_eq!(err.mapping_line, Some(1));
        assert!(err.offset.is_some());
    }
    let err = run(M, br#"{"reason":"build-finished","success":"true"}"#).unwrap_err();
    assert_eq!(
        (err.code, err.mapping_line, err.offset),
        ("mapping_type", Some(4), Some(37))
    );
}

#[test]
fn lookup_work_and_cancellation_bound_large_rows() {
    let m = b"source='json'\ndialect='junit'\nrows='$'\n[fields]\ncase='v:string'";
    let report = br#"[{"a":1,"b":2,"c":3,"v":"check"}]"#;
    let e = map::apply(
        m,
        report,
        &MapLimits {
            work: 5,
            ..Default::default()
        },
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(
        (e.code, e.mapping_line, e.offset),
        ("limit_exceeded", Some(5), Some(1))
    );
    struct Cancel;
    impl regen_core::Cancellation for Cancel {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert_eq!(
        map::apply(M, RAW, &MapLimits::default(), &Cancel)
            .unwrap_err()
            .code,
        "cancelled"
    );
}
