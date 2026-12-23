// SPDX-License-Identifier: Apache-2.0
#![cfg(all(feature = "report-map", feature = "xml"))]
use regen_core::NeverCancel;
use regen_formats::report_map::{MapLimits, apply_with_sources};
use serde_json::json;
use std::collections::BTreeMap;

const MAPPING: &str = include_str!("../../../examples/report-mapping/junit.toml");
const LEGACY: &str = include_str!("report-captures/junit-legacy.toml");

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

fn map_cases(mapping: &str, xml: &[u8]) -> regen_core::Result<regen_formats::report_map::Report> {
    apply_with_sources(
        mapping.as_bytes(),
        xml,
        &BTreeMap::new(),
        &MapLimits::default(),
        &NeverCancel,
    )
}

#[test]
fn shipped_junit_without_the_key_keeps_its_bytes() -> Result<(), Box<dyn std::error::Error>> {
    let files = BTreeMap::from([(
        "counts_cases.py".into(),
        include_bytes!("../../../examples/report-mapping/counts_cases.py").to_vec(),
    )]);
    let report = apply_with_sources(
        LEGACY.as_bytes(),
        include_bytes!("../../../examples/report-mapping/junit.xml"),
        &files,
        &MapLimits::default(),
        &NeverCancel,
    )?;
    assert_eq!(
        serde_json::to_vec(&report)?,
        include_bytes!("report-captures/junit-legacy.json").as_slice()
    );
    Ok(())
}

#[test]
fn google_test_passes_preserve_the_legacy_record() -> Result<(), Box<dyn std::error::Error>> {
    let xml = include_str!("report-captures/health.xml");
    let legacy = include_str!("report-captures/health.toml");
    assert_eq!(
        serde_json::to_vec(&map_cases(legacy, xml.as_bytes())?)?,
        include_bytes!("report-captures/health-legacy.json").as_slice()
    );
    let mapping = format!("junit_implicit_pass = 'passed'\n{legacy}");
    let report = map_cases(&mapping, xml.as_bytes())?;
    assert_eq!(report.junit_implicit_pass, Some("passed"));
    assert_eq!(report.rows.len(), 11);
    for row in report.rows {
        let case = serde_json::to_value(row.item())?;
        assert_eq!(
            case.get("outcome_basis"),
            Some(&json!("junit_implicit_pass"))
        );
        assert_eq!(case.get("outcome"), Some(&json!("passed")));
        assert!(!row.fields.contains_key("outcome"));
        let case = xml.get(row.bytes).ok_or("bad case span")?;
        assert!(case.starts_with("<testcase ") && case.ends_with("/>"));
    }
    Ok(())
}

#[test]
fn ctest_before_and_after_agree_with_case_status() -> Result<(), Box<dyn std::error::Error>> {
    for (xml, failures) in [
        (include_str!("report-captures/ctest-before.xml"), 1),
        (include_str!("report-captures/ctest-after.xml"), 0),
    ] {
        let rows = map_cases(MAPPING, xml.as_bytes())?.rows;
        assert_eq!(rows.len(), 8);
        let mut failed = 0;
        for row in rows {
            let case = xml.get(row.bytes.clone()).ok_or("bad case span")?;
            let expected = if case.contains("status=\"fail\"") {
                let field = row.fields.get("outcome").ok_or("missing failure")?;
                assert_eq!(xml.get(field.bytes.clone()), Some("failure"));
                failed += 1;
                "failed"
            } else {
                assert!(case.contains("status=\"run\""));
                assert!(!row.fields.contains_key("outcome"));
                "passed"
            };
            assert_eq!(
                serde_json::to_value(row.item())?.get("outcome"),
                Some(&json!(expected))
            );
        }
        assert_eq!(failed, failures);
    }
    Ok(())
}

#[test]
fn ambiguous_cases_identify_the_blocking_bytes() -> Result<(), Box<dyn std::error::Error>> {
    for (body, place) in [
        ("status='notrun'/>", "notrun"),
        ("status='disabled'/>", "disabled"),
        ("result='suppressed'/>", "suppressed"),
        ("disabled='true'/>", "true"),
        ("status='run' disabled='1' result='completed'/>", "1"),
        ("skipped='true'/>", "true"),
        ("executed='false'/>", "false"),
        ("enabled='0'/>", "0"),
        ("executed='unknown'/>", "unknown"),
        ("><flakyFailure/></testcase>", "<flakyFailure"),
        ("><failure xmlns='urn:other'/></testcase>", "<failure"),
    ] {
        let xml = format!("<testsuite><testcase name='a' {body}</testsuite>");
        let report = map_cases(MAPPING, xml.as_bytes())?;
        let row = serde_json::to_value(report.rows.first().ok_or("case missing")?)?;
        assert_eq!(
            row.get("ambiguous_outcome_at"),
            Some(&json!(xml.find(place)))
        );
        assert!(row.pointer("/case/outcome").is_none());
        let legacy = map_cases(LEGACY, xml.as_bytes())?;
        let row = serde_json::to_value(legacy.rows.first().ok_or("legacy case missing")?)?;
        assert!(row.get("ambiguous_outcome_at").is_none());
        assert!(row.pointer("/case/outcome").is_none());
    }
    Ok(())
}

#[test]
fn execution_flags_cannot_override_reported_outcomes() -> Result<(), Box<dyn std::error::Error>> {
    let xml = br#"<testsuite>
        <testcase name="first" disabled="false" executed="1" enabled="true" skipped="0"/>
        <testcase name="second" disabled="true"><skipped/></testcase>
        <testcase name="third" executed="false"><failure/></testcase>
    </testsuite>"#;
    let report = map_cases(MAPPING, xml)?;
    let outcomes = report.rows.iter().map(|row| row.item()).collect::<Vec<_>>();
    let cases = serde_json::to_value(outcomes)?;
    assert_eq!(cases[0]["outcome"], "passed");
    assert_eq!(cases[1]["outcome"], "skipped");
    assert_eq!(cases[2]["outcome"], "failed");
    Ok(())
}

#[test]
fn failure_filter_keeps_the_reported_span() -> Result<(), Box<dyn std::error::Error>> {
    let xml = b"<testsuite><testcase name='a'><failure/><skipped/><error/></testcase><testcase name='b'/></testsuite>";
    let mapping = MAPPING.replace("\"$[*]\"", r#"'$[*][kind="failure"]'"#);
    let rows = map_cases(&mapping, xml)?.rows;
    assert_eq!(rows.len(), 1);
    let row = rows.first().ok_or("missing failure")?;
    let failure = row.fields.get("outcome").ok_or("missing outcome")?;
    assert_eq!(failure.value, "failed");
    assert_eq!(xml.get(failure.bytes.clone()), Some(b"failure".as_slice()));
    Ok(())
}

#[test]
fn implicit_pass_requires_the_reported_outcome_slot() -> Result<(), Box<dyn std::error::Error>> {
    let mapping = MAPPING
        .lines()
        .filter(|s| !s.starts_with("outcome ="))
        .collect::<Vec<_>>()
        .join("\n");
    for invalid in [mapping, MAPPING.replace("kind:string", "message:string")] {
        let error = map_cases(&invalid, b"").err().ok_or("accepted mapping")?;
        assert_eq!(error.code, "mapping_grammar");
        assert_eq!(error.mapping_line, Some(6));
        assert!(error.message.contains("junit_implicit_pass"));
        assert!(error.message.contains("outcome slot selecting kind:string"));
    }
    Ok(())
}

#[test]
fn implicit_pass_is_only_a_junit_convention() {
    for mapping in [
        MAPPING.replace(
            "junit_implicit_pass = \"passed\"",
            "junit_implicit_pass = \"ok\"",
        ),
        MAPPING.replace("dialect = \"junit\"", "dialect = \"sarif@2.1.0\""),
        MAPPING
            .replace("source = \"junit\"", "source = \"json\"")
            .replace("junit_line_base = 0", ""),
        MAPPING.replace("junit_line_base = 0", ""),
    ] {
        assert_eq!(
            map_cases(&mapping, b"").err().map(|e| e.code),
            Some("mapping_grammar")
        );
    }
}
