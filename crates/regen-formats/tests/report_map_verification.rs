// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "report-map")]
#![expect(
    clippy::indexing_slicing,
    reason = "J-TEST: compare fixed report rows and their exact original byte ranges"
)]

use regen_core::NeverCancel;
use regen_formats::report_map::{BuiltinFormat as Format, MapLimits, Report, map_builtin};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Test = Result<(), Box<dyn std::error::Error>>;

fn map(format: Format, raw: &[u8]) -> regen_core::Result<Report> {
    map_builtin(
        format,
        raw,
        &BTreeMap::new(),
        &MapLimits::default(),
        &NeverCancel,
    )
}

#[cfg(feature = "xml")]
#[test]
fn ctest_follows_test_list_and_distinguishes_failure_from_omission() -> Test {
    let xml = br#"<Site><Testing>
      <TestList><Test>./a&amp;b</Test><Test>b</Test><Test>c</Test><Test>d</Test></TestList>
      <Test Status="passed"><Name>a&amp;b</Name><FullName>./a&amp;b</FullName></Test>
      <Test Status="failed"><Name>b</Name></Test>
      <Test Status="notrun"><Name>c</Name></Test>
      </Testing></Site>"#;
    let report = map(Format::CTestXml, xml)?;
    assert_eq!(report.dialect, "junit");
    assert_eq!(report.rows.len(), 3);
    assert_eq!(
        &xml[report.rows[0].fields["case"].bytes.clone()],
        b"a&amp;b"
    );
    let doc = serde_json::to_value(report)?;
    assert_eq!(
        doc["rows"][0]["case"],
        json!({"name":"a&b","outcome":"passed"})
    );
    assert_eq!(doc["rows"][1]["case"]["outcome"], "failed");
    assert_eq!(doc["rows"][2]["case"]["outcome"], "skipped");
    assert_eq!(doc["rows"][2]["fields"]["ctest_status"]["value"], "notrun");
    assert_eq!(doc["completion"]["value"], false);
    assert_eq!(doc["completed_subjects"][0]["value"], "./a&b");
    assert_eq!(doc["omissions"][0]["value"], "c");
    assert_eq!(doc["omissions"][1]["value"], "d");
    let failed = br#"<Site><Testing><Test Status="failed"><Name>a</Name></Test></Testing></Site>"#;
    assert_eq!(
        map(Format::CTestXml, failed)?
            .completion
            .ok_or("completion")?
            .value,
        true
    );
    for bad in [
        r#"<Site><Testing><Test Status="unknown"><Name>a</Name></Test></Testing></Site>"#,
        r#"<Site><Testing><Test Status="passed"/></Testing></Site>"#,
        r#"<Site><Testing><Test Status="passed"><Name>A</Name><Name>B</Name></Test></Testing></Site>"#,
        "<Site/>",
    ] {
        assert!(map(Format::CTestXml, bad.as_bytes()).is_err());
    }
    Ok(())
}

#[cfg(feature = "xml")]
#[test]
fn cppcheck_preserves_unbound_coordinates_and_checks_bound_source() -> Test {
    let src = b"abc\r\nxyz\n";
    let digest = regen_core::sha256(src);
    let xml = format!(
        r#"<results version="2"><cppcheck version="2.18"/><errors>
      <error id="unusedVariable" severity="style" msg="unused &amp; local">
        <location file="main.c" line="2" column="2" sha256="{digest}"/>
        <location file="other.c" line="8"/>
      </error></errors></results>"#
    );
    let report = map(Format::CppcheckXml, xml.as_bytes())?;
    let row = &report.rows[0];
    assert!(xml[row.bytes.clone()].starts_with("<error id="));
    assert_eq!(&xml[row.fields["rule"].bytes.clone()], "unusedVariable");
    assert_eq!(&xml[row.locations[0]["column"].bytes.clone()], "2");
    assert_eq!(row.fields["level"].value, "warning");
    assert_eq!(row.fields["text"].value, "unused & local");
    assert_eq!(row.locations[0]["file"].value, "main.c");
    assert!(!row.locations[0].contains_key("byte_start"));
    let one_site = MapLimits {
        rows: 1,
        ..MapLimits::default()
    };
    let refusal = map_builtin(
        Format::CppcheckXml,
        xml.as_bytes(),
        &BTreeMap::new(),
        &one_site,
        &NeverCancel,
    )
    .err()
    .ok_or("second site must exceed the location budget")?;
    assert_eq!(
        refusal.map_limit.map(regen_core::MapLimit::name),
        Some("rows")
    );
    let item = serde_json::to_value(row.item())?;
    assert_eq!(
        item["locations"][0]["physicalLocation"]["region"]["startColumn"],
        2
    );
    let bound = |bytes: &[u8], raw: &str| {
        map_builtin(
            Format::CppcheckXml,
            raw.as_bytes(),
            &BTreeMap::from([("main.c".to_owned(), bytes.to_vec())]),
            &MapLimits::default(),
            &NeverCancel,
        )
    };
    let report = bound(src, &xml)?;
    assert_eq!(report.sources.len(), 1);
    assert_eq!(report.sources[0].sha256, digest);
    assert_eq!(report.rows[0].locations[0]["byte_start"].value, 6);
    assert_eq!(report.rows[0].locations[0]["byte_end"].value, 6);
    assert_eq!(
        bound(b"different", &xml).err().ok_or("digest")?.code,
        "mapping_source_mismatch"
    );
    assert_eq!(
        bound(src, &xml.replace("line=\"2\"", "line=\"90\""))
            .err()
            .ok_or("line")?
            .code,
        "mapping_line_column"
    );
    assert!(
        map(
            Format::CppcheckXml,
            xml.replace("version=\"2\"", "version=\"1\"").as_bytes()
        )
        .is_err()
    );
    assert!(
        map(
            Format::CppcheckXml,
            xml.replace("style", "unknown").as_bytes()
        )
        .is_err()
    );
    assert!(
        map(
            Format::CppcheckXml,
            br#"<results version="2"><errors/></results>"#
        )?
        .rows
        .is_empty()
    );
    Ok(())
}

#[test]
fn clang_tidy_text_and_yaml_keep_spans_and_agree_on_source_point() -> Test {
    let source = b"abc\nxyz";
    let files = BTreeMap::from([("C:/src/x.cc".into(), source.to_vec())]);
    let text = b"1 warning generated.\r\nC:/src/x.cc:2:2: warning: fix: value [check-name]\r\n    2 | xyz\r\n      |  ^\r\n";
    let yaml = br#"---
MainSourceFile: 'C:/src/x.cc'
Diagnostics:
  - DiagnosticName: check-name
    DiagnosticMessage:
      Message: 'fix: value'
      FilePath: 'C:/src/x.cc'
      FileOffset: 5
      Replacements: []
    Level: Warning
  - DiagnosticName: bugprone-error
    DiagnosticMessage: {Message: wrong, FilePath: 'C:/src/x.cc', Line: 2, Col: 1}
    Level: Error
...
"#;
    let read = |raw: &[u8]| {
        map_builtin(
            Format::ClangTidy,
            raw,
            &files,
            &MapLimits::default(),
            &NeverCancel,
        )
    };
    for raw in [text.as_slice(), yaml.as_slice()] {
        let report = read(raw)?;
        let first = &report.rows[0];
        assert_eq!(&raw[first.fields["rule"].bytes.clone()], b"check-name");
        assert_eq!(first.fields["text"].value, "fix: value");
        assert_eq!(first.fields["level"].value, "warning");
        assert_eq!(first.locations[0]["byte_start"].value, 5);
        assert_eq!(first.locations[0]["byte_end"].value, 5);
        assert_eq!(report.sources[0].sha256, regen_core::sha256(source));
    }
    let report = read(yaml)?;
    assert_eq!(report.rows[1].fields["level"].value, "error");
    assert_eq!(report.rows[1].locations[0]["byte_start"].value, 4);
    let unbound = map(Format::ClangTidy, yaml)?;
    assert_eq!(
        unbound.rows[0].locations[0]["reported_region"].value["byteOffset"],
        5
    );
    assert!(read(b"Diagnostics: []")?.rows.is_empty());
    assert!(read(b"bad.cc:1:0: warning: oops [zero]").is_err());
    assert!(read(b"x.cc:1:2: error: x [bad]\nmalformed diagnostic\n").is_err());
    assert!(read(b"Diagnostics: [{DiagnosticName: missing}]").is_err());
    assert!(
        read(
            std::str::from_utf8(yaml)?
                .replace("FileOffset: 5", "FileOffset: 500")
                .as_bytes()
        )
        .is_err()
    );
    assert!(
        read(
            std::str::from_utf8(yaml)?
                .replace("Warning", "Unknown")
                .as_bytes()
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn repeated_yaml_locations_share_the_work_budget() -> Test {
    let fixes = format!(
        "Diagnostics:\n  - &d\n    DiagnosticName: check\n    Level: Warning\n    DiagnosticMessage: {{Message: issue, FilePath: x.cc, FileOffset: '{}'}}\n  - *d\n",
        "0".repeat(1024)
    );
    let files = BTreeMap::new();
    let run = |limits: &MapLimits| {
        map_builtin(
            Format::ClangTidy,
            fixes.as_bytes(),
            &files,
            limits,
            &NeverCancel,
        )
    };
    let limits = MapLimits::default();
    assert_eq!(run(&limits)?.rows.len(), 2);
    let bounded = MapLimits {
        work: fixes.len() + 1800,
        ..limits
    };
    assert_eq!(
        run(&bounded)
            .err()
            .ok_or("work")?
            .map_limit
            .map(regen_core::MapLimit::name),
        Some("work")
    );
    Ok(())
}

#[test]
fn cbmc_distinguishes_property_failures_incomplete_runs_and_verdicts() -> Test {
    let events = br#"[
      {"program":"CBMC"},
      {"messageType":"STATUS-MESSAGE","messageText":"checking"},
      {"result":[
        {"property":"ok","status":"SUCCESS","description":"guard"},
        {"property":"unwinding-assertion.1","status":"FAILURE","description":"bound", "sourceLocation":{"file":"main.c","line":"1","column":2}},
        {"property":"other","status":"UNKNOWN"}
      ]},
      {"cProverStatus":"FAILURE"}
    ]"#;
    let report = map_builtin(
        Format::CbmcJson,
        events,
        &BTreeMap::from([("main.c".to_owned(), b"ab".to_vec())]),
        &MapLimits::default(),
        &NeverCancel,
    )?;
    assert_eq!(report.rows.len(), 4);
    assert_eq!(report.rows[0].fields["kind"].value, "pass");
    assert_eq!(
        report.rows[1].fields["obligation"].value,
        "unwinding-assertion"
    );
    assert_eq!(report.rows[1].fields["level"].value, "error");
    assert_eq!(report.rows[1].locations[0]["byte_start"].value, 1);
    assert_eq!(
        &events[report.rows[1].fields["status"].bytes.clone()],
        br#""FAILURE""#
    );
    assert_eq!(report.rows[2].fields["level"].value, "warning");
    assert_eq!(report.rows[3].fields["rule"].value, "cbmc.cProverStatus");
    assert_eq!(report.rows[3].fields["level"].value, "error");
    assert_eq!(report.completion.ok_or("completion")?.value, false);
    let mut input = json!({"properties":[{"property":"ok","status":"SUCCESS"}]});
    let complete = |v: &Value| -> Result<Value, Box<dyn std::error::Error>> {
        Ok(map(Format::CbmcJson, &serde_json::to_vec(v)?)?
            .completion
            .ok_or("completion")?
            .value)
    };
    assert_eq!(complete(&input)?, false);
    input["cProverStatus"] = json!("SUCCESS");
    assert_eq!(complete(&input)?, true);
    input["properties"][0]["status"] = json!("UNKNOWN");
    assert_eq!(complete(&input)?, false);
    input["properties"][0]["status"] = json!("probably");
    assert!(complete(&input).is_err());
    assert!(
        map(
            Format::CbmcJson,
            br#"{"result":[{"property":"x","status":"SUCCESS"},{"property":"y"}]}"#
        )
        .is_err()
    );
    assert!(
        map(
            Format::CbmcJson,
            br#"{"result":{},"cProverStatus":"SUCCESS"}"#
        )
        .is_err()
    );
    assert!(
        map(
            Format::CbmcJson,
            br#"[{"cProverStatus":"SUCCESS"},{"cProverStatus":"FAILURE"}]"#
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn explicit_check_owners_override_harnesses_and_property_prefixes() -> Test {
    for (format, input, owners) in [
        (
            Format::KaniJson,
            r#"{"verification":"SUCCESSFUL","checks":[
            {"id":"sensor.cover","harness":"other","status":"SUCCESS"},
            {"id":"sensor.unwind","function":"third","status":"SUCCESS"}]}"#,
            &["other", "third"][..],
        ),
        (
            Format::KaniJson,
            r#"{"harness":"sensor","results":[{"property":"sensor.cover","owner":"other","status":"SUCCESS"},
            {"checks":[{"id":"plain","status":"SUCCESS"}]}]}"#,
            &["other", "sensor"][..],
        ),
        (
            Format::KaniJson,
            r#"{"property":"sensor.cover","function":"other","status":"SUCCESS"}"#,
            &["other"][..],
        ),
        (
            Format::KaniJson,
            r#"{"harnesses":[{"name":"sensor","checks":[
            {"id":"plain","status":"SUCCESS"},{"id":"sensor.cover","harness_name":"other","status":"SUCCESS"}],
            "result":{"owner":"nested","status":"SUCCESS","checks":[{"id":"plain","status":"SUCCESS"},
                {"id":"sensor.cover","function":"third","status":"SUCCESS"}]}}]}"#,
            &["sensor", "other", "nested", "third", "nested"][..],
        ),
        (
            Format::CbmcJson,
            r#"{"checks":[{"property":"sensor.cover","function":"other","status":"SUCCESS"}]}"#,
            &["other"][..],
        ),
        (
            Format::CbmcJson,
            r#"{"function":"sensor","result":[
            {"property":"ok","status":"SUCCESS"},{"property":"sensor.cover","owner":"other","status":"SUCCESS"}]}"#,
            &["sensor", "other"][..],
        ),
    ] {
        let report = map(format, input.as_bytes())?;
        let rows: Vec<_> = report
            .rows
            .iter()
            .filter_map(|row| row.fields.get("harness"))
            .collect();
        assert_eq!(rows.len(), owners.len());
        for (field, owner) in rows.iter().zip(owners) {
            assert_eq!(field.value, *owner);
            assert_eq!(&input[field.bytes.clone()], format!("\"{owner}\""));
        }
    }
    for input in [
        r#"{"check":"sensor.cover","function":"other","class":"assertion","status":"SUCCESS"}"#,
        r#"{"results":[{"check_id":"sensor.cover","function":"other","class":"assertion","status":"SUCCESS"}]}"#,
        r#"{"harness":"sensor","result":{"id":"sensor.cover","owner":"other","class":"assertion","status":"SUCCESS"}}"#,
    ] {
        let report = map(Format::KaniJson, input.as_bytes())?;
        assert_eq!(report.rows.len(), 1);
        assert_eq!(report.rows[0].fields["harness"].value, "other");
        assert_eq!(report.rows[0].fields["obligation"].value, "property");
    }
    for bad in [
        r#"{"verification":"SUCCESSFUL","results":[{"check_id":"sensor.cover","function":"other","class":"cover","status":"SUCCESS","reachable":false}]}"#,
        r#"{"id":"ok","function":"other","status":"SUCCESS","checks":[{"id":"bad","status":"FAILURE"}]}"#,
        r#"{"checks":[{"id":"sensor.cover","harness":"sensor","function":"other","status":"SUCCESS"}]}"#,
        r#"{"harness":"sensor","checks":[{"id":"ok","owner":"","status":"SUCCESS"}]}"#,
    ] {
        assert!(map(Format::KaniJson, bad.as_bytes()).is_err());
    }
    Ok(())
}

#[test]
fn structured_class_precedes_description_and_property_id() -> Test {
    let input = br#"{"properties":[
        {"property":"sensor.cover","class":"assertion","description":"cover sensor","status":"SUCCESS"},
        {"property":"sensor.unwind","property_class":"assertion","description":"unwinding assertion loop","status":"SUCCESS"},
        {"property":"sensor.unwind","kind":"cover","description":"unwinding assertion","status":"SUCCESS"},
        {"property":"sensor.cover","class":"unwinding_assertion","description":"cover sensor","status":"SUCCESS"},
        {"property":"ordinary","description":"cover branch","status":"SUCCESS"}]}"#;
    for format in [Format::KaniJson, Format::CbmcJson] {
        let report = map(format, input)?;
        let kinds: Vec<_> = report
            .rows
            .iter()
            .map(|row| &row.fields["obligation"].value)
            .collect();
        assert_eq!(
            kinds,
            [
                "property",
                "property",
                "cover",
                "unwinding-assertion",
                "cover"
            ]
        );
    }
    assert!(
        map(
            Format::KaniJson,
            br#"{"cover":[{"id":"sensor.cover","class":"assertion","reachable":true}]}"#
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn kani_never_loses_failed_unwinding_or_unreachable_cover() -> Test {
    let input = br#"{"harnesses":[
        {"name":"demo::safe","checks":[
            {"id":"bounds","kind":"unwinding-assertion","status":"FAILURE"},
            {"id":"target","class":"cover","status":"UNREACHABLE"},
            {"property":"demo.cover.2","reachable":true}
        ],"status":"FAILED"},
        {"harness":"demo::other","result":"SUCCESS"}
    ],"verification":"SUCCESSFUL"}"#;
    let report = map(Format::KaniJson, input)?;
    assert_eq!(report.rows.len(), 6);
    for (row, kind) in report.rows.iter().zip([
        "unwinding-assertion",
        "cover",
        "cover",
        "harness",
        "harness",
        "verification",
    ]) {
        assert_eq!(row.fields["obligation"].value, kind);
    }
    assert_eq!(report.rows[0].fields["level"].value, "error");
    assert_eq!(report.rows[1].fields["level"].value, "error");
    assert_eq!(report.rows[1].fields["harness"].value, "demo::safe");
    assert_eq!(report.rows[2].fields["kind"].value, "pass");
    assert_eq!(report.rows[3].fields["level"].value, "error");
    assert_eq!(report.completion.ok_or("completion")?.value, false);
    let terse = b"Checking harness demo::test...\nRESULTS:\nCheck 1: foo.unwind.1\n - Status: FAILURE\n - Description: \"unwinding assertion loop 0\"\nCover edge: UNREACHABLE\nVERIFICATION:- FAILED\n";
    let report = map(Format::KaniJson, terse)?;
    assert_eq!(
        report.rows[0].fields["obligation"].value,
        "unwinding-assertion"
    );
    assert_eq!(report.rows[1].fields["obligation"].value, "cover");
    assert_eq!(report.rows[2].fields["harness"].value, "demo::test");
    assert_eq!(report.completion.ok_or("completion")?.value, false);
    let passed = map(
        Format::KaniJson,
        b"Harness proof: SUCCESS\nVERIFICATION: SUCCESSFUL\n",
    )?;
    assert_eq!(passed.completion.ok_or("completion")?.value, true);
    assert!(
        map(
            Format::KaniJson,
            b"VERIFICATION:- SUCCESSFUL\nCheck 1: missing.status"
        )
        .is_err()
    );
    assert!(
        map(
            Format::KaniJson,
            br#"{"cover":[{"property":"goal","reachable":false,"status":"SUCCESS"}]}"#
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn kani_counts_and_harness_verdicts_cannot_hide_failures() -> Test {
    let summary = map(
        Format::KaniJson,
        b"SUMMARY:\n ** 1 of 5 failed\nVERIFICATION:- SUCCESSFUL\n",
    )?;
    assert_eq!(summary.rows[0].fields["failed"].value, 1);
    assert_eq!(summary.rows[0].fields["total"].value, 5);
    assert_eq!(summary.rows[0].fields["level"].value, "error");
    assert_eq!(summary.completion.ok_or("completion")?.value, false);
    assert!(map(Format::KaniJson, b" ** 3 of 2 failed\n").is_err());
    let rust_path_check = map(
        Format::KaniJson,
        b"Checking harness crate::FOO::HARNESS...\nCheck 1: crate::FOO::INVARIANT\n - Status: SUCCESS\nVERIFICATION:- SUCCESSFUL\nComplete - 1 successfully verified harnesses, 0 failures, 1 total.\n",
    )?;
    assert_eq!(
        rust_path_check.rows[0].fields["rule"].value,
        "crate::FOO::INVARIANT"
    );
    assert_eq!(rust_path_check.completion.ok_or("completion")?.value, true);
    let partial_complete = map(
        Format::KaniJson,
        b"Checking harness demo::one...\nVERIFICATION:- SUCCESSFUL\nComplete - 1 successfully verified harnesses, 0 failures, 2 total.\n",
    )?;
    assert_eq!(
        partial_complete.completion.ok_or("completion")?.value,
        false
    );
    assert!(
        map(
            Format::KaniJson,
            b"Complete - 3 successfully verified harnesses, 0 failures, 2 total.\n"
        )
        .is_err()
    );
    for bad in [
        r#"{"harnesses":[{"name":"h","status":"SUCCESS","verdict":"FAILED"}],"verification":"SUCCESS"}"#,
        r#"{"harnesses":[{"name":"h","checks":[]}],"verification":"SUCCESS"}"#,
    ] {
        assert!(map(Format::KaniJson, bad.as_bytes()).is_err());
    }
    Ok(())
}

#[test]
fn verification_mappers_enforce_budgets_and_cancellation() -> Test {
    struct Cancel;
    impl regen_core::Cancellation for Cancel {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    for (format, input) in [
        #[cfg(feature = "xml")]
        (
            Format::CTestXml,
            r#"<Site><Testing><Test Status="passed"><Name>one</Name></Test></Testing></Site>"#,
        ),
        #[cfg(feature = "xml")]
        (
            Format::CppcheckXml,
            r#"<results version="2"><errors><error id="x" severity="error" msg="y"/></errors></results>"#,
        ),
        (Format::ClangTidy, "a.cc:1:1: warning: hello [check]"),
        (
            Format::CbmcJson,
            r#"{"properties":[{"property":"p","status":"SUCCESS"}],"cProverStatus":"SUCCESS"}"#,
        ),
        (Format::KaniJson, r#"{"harness":"safe","status":"SUCCESS"}"#),
        (Format::TelemetryCsv, "seq,timestamp_us\r\n1,42\r\n"),
        (
            Format::InstrumentationJsonl,
            r#"{"stimulus_id":"s1","decision":"continue"}"#,
        ),
    ] {
        assert_eq!(Format::named(format.as_str()), Some(format));
        let raw = input.as_bytes();
        let sources = BTreeMap::new();
        let base = MapLimits {
            report_bytes: raw.len(),
            rows: 1,
            ..MapLimits::default()
        };
        let run = |limits: &MapLimits| map_builtin(format, raw, &sources, limits, &NeverCancel);
        assert_eq!(
            serde_json::to_vec(&run(&base)?)?,
            serde_json::to_vec(&run(&base)?)?
        );
        for (limit, limits) in [
            (
                "report_bytes",
                MapLimits {
                    report_bytes: raw.len() - 1,
                    ..base
                },
            ),
            ("work", MapLimits { work: 1, ..base }),
            ("rows", MapLimits { rows: 0, ..base }),
            (
                "output_bytes",
                MapLimits {
                    output_bytes: 1,
                    ..base
                },
            ),
        ] {
            let error = run(&limits).err().ok_or("expected budget refusal")?;
            assert_eq!(error.map_limit.map(regen_core::MapLimit::name), Some(limit));
        }
        let error = map_builtin(format, raw, &sources, &base, &Cancel)
            .err()
            .ok_or("expected cancellation")?;
        assert_eq!(error.code, "cancelled");
    }
    Ok(())
}
