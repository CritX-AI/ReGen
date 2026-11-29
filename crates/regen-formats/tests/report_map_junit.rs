// SPDX-License-Identifier: Apache-2.0
#![cfg(all(feature = "report-map", feature = "xml"))]
use regen_core::NeverCancel;
use regen_formats::report_map::{MapLimits, apply_with_sources};
use serde_json::json;
use std::collections::BTreeMap;

const MAPPING: &str = include_str!("../../../examples/report-mapping/junit.toml");

#[test]
fn explicit_line_base_selects_the_original_line() -> Result<(), Box<dyn std::error::Error>> {
    let files = BTreeMap::from([("a&b".into(), "\u{feff}é\r\nlast".as_bytes().to_vec())]);
    let xml = r#"<testsuite><testcase name="literal:99" file="a&amp;b" line="1"><failure message="see other.py:7">one<![CDATA[ & two]]></failure></testcase></testsuite>"#;
    for (base, start, end) in [(0, 7, 11), (1, 3, 5)] {
        let mapping = MAPPING.replace("junit_line_base = 0", &format!("junit_line_base = {base}"));
        let report = apply_with_sources(
            mapping.as_bytes(),
            xml.as_bytes(),
            &files,
            &MapLimits::default(),
            &NeverCancel,
        )?;
        assert_eq!(report.junit_line_base, Some(json!(base)));
        let row = report.rows.first().ok_or("missing case")?;
        let body = row.fields.get("body").ok_or("missing body")?;
        assert_eq!(body.value, "one & two");
        assert_eq!(xml.get(body.bytes.clone()), Some("one<![CDATA[ & two]]>"));
        let site = row.locations.first().ok_or("missing site")?;
        for (slot, value) in [("byte_start", start), ("byte_end", end)] {
            let bound = site.get(slot).ok_or("missing endpoint")?;
            assert_eq!(bound.value, json!(value));
            assert_eq!(xml.get(bound.bytes.clone()), Some("1"));
        }
    }
    Ok(())
}
#[test]
fn location_errors_point_into_the_xml() -> Result<(), Box<dyn std::error::Error>> {
    let files = BTreeMap::from([
        ("bound".into(), b"one\n".to_vec()),
        ("empty".into(), vec![]),
        ("ambiguous".into(), "x\u{85}\ny".as_bytes().to_vec()),
    ]);
    for (base, attrs, code, at) in [
        (
            0,
            "file='absent' line='0'",
            "mapping_source_missing",
            "absent",
        ),
        (0, "file='bound' line='9'", "mapping_line_column", "9"),
        (0, "line='-1'", "mapping_line_column", "-1"),
        (0, "line='1.5'", "mapping_line_column", "1.5"),
        (1, "file='bound' line='0'", "mapping_line_column", "0"),
        (0, "file='bound' line='1'", "mapping_line_column", "1"),
        (1, "file='empty' line='1'", "mapping_line_column", "1"),
        (0, "file='ambiguous' line='1'", "mapping_junit_newline", "1"),
    ] {
        let xml = format!("<testsuite><testcase name='é' {attrs}/></testsuite>");
        let error = apply_with_sources(
            MAPPING
                .replace("junit_line_base = 0", &format!("junit_line_base = {base}"))
                .as_bytes(),
            xml.as_bytes(),
            &files,
            &MapLimits::default(),
            &NeverCancel,
        )
        .err()
        .ok_or("accepted invalid location")?;
        assert_eq!(error.code, code);
        assert_eq!(error.offset, xml.find(at).map(|n| n as u64));
        if code == "mapping_junit_newline" {
            for part in [
                "U+0085",
                "source byte 1",
                "ambiguous",
                "junit_line_base = \"none\"",
            ] {
                assert!(error.message.contains(part));
            }
        }
    }
    Ok(())
}
#[test]
fn file_only_or_outcomes_only() -> Result<(), Box<dyn std::error::Error>> {
    let xml = b"<testsuite><testcase name='a' file='unit'/><testcase name='b' file='unit' line='0'/></testsuite>";
    let files = BTreeMap::from([("unit".into(), b"\n".to_vec())]);
    let report = apply_with_sources(
        MAPPING.as_bytes(),
        xml,
        &files,
        &MapLimits::default(),
        &NeverCancel,
    )?;
    for (row, (basis, end)) in report.rows.iter().zip([("artifact", 1), ("lines", 0)]) {
        let site = row.locations.first().ok_or("missing location")?;
        assert_eq!(site.get("basis").ok_or("missing basis")?.value, basis);
        assert_eq!(site.get("byte_start").ok_or("missing start")?.value, 0);
        assert_eq!(site.get("byte_end").ok_or("missing end")?.value, end);
    }
    let mapping = MAPPING.replace("junit_line_base = 0", "junit_line_base = \"none\"");
    let report = apply_with_sources(
        mapping.as_bytes(),
        xml,
        &BTreeMap::new(),
        &MapLimits::default(),
        &NeverCancel,
    )?;
    assert_eq!(report.junit_line_base, Some(json!("none")));
    assert!(report.sources.is_empty());
    assert_eq!(report.rows.len(), 2);
    assert!(
        report
            .rows
            .iter()
            .all(|r| r.non_file_locations == 1 && r.locations.is_empty())
    );
    Ok(())
}
#[test]
fn only_suite_children_contribute_cases() -> Result<(), Box<dyn std::error::Error>> {
    let xml = b"<testsuite><testcase name='explicit' classname='fake.py:22'><flakyFailure/><system-out>trace</system-out><skipped/><error/></testcase><testcase name='implicit'><flakyFailure/><rerunError/><extra/></testcase></testsuite>";
    let report = apply_with_sources(
        MAPPING.as_bytes(),
        xml,
        &BTreeMap::new(),
        &MapLimits::default(),
        &NeverCancel,
    )?;
    assert_eq!(
        report.ignored_case_children,
        BTreeMap::from([
            ("flakyFailure".into(), 2),
            ("rerunError".into(), 1),
            ("extra".into(), 1)
        ])
    );
    let mut rows = report.rows.iter();
    assert_eq!(
        rows.next().ok_or("missing skip")?.bytes,
        rows.next().ok_or("missing error")?.bytes
    );
    for tag in ["testsuites", "properties"] {
        let xml = format!("<testsuites><{tag}><testcase name='orphan'/></{tag}></testsuites>");
        let error = apply_with_sources(
            MAPPING.as_bytes(),
            xml.as_bytes(),
            &BTreeMap::new(),
            &MapLimits::default(),
            &NeverCancel,
        )
        .err()
        .ok_or("accepted misplaced case")?;
        assert_eq!(error.code, "mapping_junit_parent");
        assert_eq!(error.offset, xml.find("<testcase").map(|at| at as u64));
    }
    let outcomes: Vec<_> = report
        .rows
        .iter()
        .map(|r| r.fields.get("outcome").and_then(|f| f.value.as_str()))
        .collect();
    assert_eq!(outcomes, [Some("skipped"), Some("error"), None]);
    assert!(
        report
            .rows
            .iter()
            .all(|r| r.locations.is_empty() && r.non_file_locations == 1)
    );
    let wrong = b"<testsuite xmlns='urn:another-vocabulary'/>";
    assert_eq!(
        apply_with_sources(
            MAPPING.as_bytes(),
            wrong,
            &BTreeMap::new(),
            &MapLimits::default(),
            &NeverCancel
        )
        .err()
        .ok_or("accepted foreign root")?
        .code,
        "mapping_junit_root"
    );
    Ok(())
}
