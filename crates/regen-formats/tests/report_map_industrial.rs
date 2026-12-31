// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "report-map")]
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    reason = "J-TEST: integration tests assert exact mapped report rows and spans on fixed fixtures"
)]

use regen_core::NeverCancel;
use regen_formats::report_map::{
    self, BuiltinFormat, COVERAGE_REPORT_FORMAT, MapLimits, apply_with_sources,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[test]
fn lcov_cobertura_and_llvm_cov_emit_mapped_and_coverage_reports()
-> Result<(), Box<dyn std::error::Error>> {
    let source = b"fn a() {\n    let x = 1;\n    if x > 0 {\n        println!(\"ok\");\n    }\n}\n";
    let sources = BTreeMap::from([("src/lib.rs".to_owned(), source.to_vec())]);
    let limits = MapLimits::default();

    // LCOV
    let lcov = b"TN:unit\nSF:src/lib.rs\nDA:1,2\nDA:2,2\nDA:3,2\nDA:4,0\nLF:4\nLH:3\nBRDA:3,0,0,2\nBRDA:3,0,1,0\nBRF:2\nBRH:1\nend_of_record\n";
    let mapped =
        report_map::map_builtin(BuiltinFormat::Lcov, lcov, &sources, &limits, &NeverCancel)?;
    assert_eq!(mapped.format, "regen.mapped-report/1");
    assert_eq!(mapped.rows.len(), 1);
    assert_eq!(mapped.sources.len(), 1);
    let cov =
        report_map::coverage_report(BuiltinFormat::Lcov, lcov, &sources, &limits, &NeverCancel)?;
    assert_eq!(cov["format"], COVERAGE_REPORT_FORMAT);
    assert_eq!(cov["summary"]["lines_found"], 4);
    assert_eq!(cov["summary"]["lines_hit"], 3);
    assert_eq!(cov["summary"]["branches_found"], 2);
    assert_eq!(cov["summary"]["branches_hit"], 1);
    assert_eq!(cov["files"][0]["uncovered_lines"], json!([4]));
    assert_eq!(cov["files"][0]["source_sha256"], regen_core::sha256(source));

    // Cobertura XML
    #[cfg(feature = "xml")]
    {
        let cobertura = br#"<?xml version="1.0"?>
<coverage lines-valid="4" lines-covered="3">
  <packages><package name="pkg"><classes>
    <class name="lib" filename="src/lib.rs">
      <lines>
        <line number="1" hits="2" branch="false"/>
        <line number="2" hits="2" branch="false"/>
        <line number="3" hits="2" branch="true" condition-coverage="50% (1/2)"/>
        <line number="4" hits="0" branch="false"/>
      </lines>
    </class>
  </classes></package></packages>
</coverage>"#;
        let cov_xml = report_map::coverage_report(
            BuiltinFormat::Cobertura,
            cobertura,
            &sources,
            &limits,
            &NeverCancel,
        )?;
        assert_eq!(cov_xml["summary"]["lines_found"], 4);
        assert_eq!(cov_xml["summary"]["lines_hit"], 3);
        assert_eq!(cov_xml["summary"]["branches_found"], 2);
        assert_eq!(cov_xml["summary"]["branches_hit"], 1);
    }

    // llvm-cov export JSON
    let llvm = br#"{
      "version": "2.0.1",
      "type": "llvm.coverage.json.export",
      "data": [{
        "files": [{
          "filename": "src/lib.rs",
          "segments": [[1,1,2,true,true],[4,1,0,true,true]],
          "summary": {
            "lines": {"count": 4, "covered": 3, "percent": 75.0},
            "branches": {"count": 2, "covered": 1, "percent": 50.0}
          }
        }]
      }]
    }"#;
    let cov_llvm = report_map::coverage_report(
        BuiltinFormat::LlvmCov,
        llvm,
        &sources,
        &limits,
        &NeverCancel,
    )?;
    assert_eq!(cov_llvm["summary"]["lines_found"], 4);
    assert_eq!(cov_llvm["summary"]["lines_hit"], 3);
    assert_eq!(cov_llvm["files"][0]["uncovered_lines"], json!([4]));

    // Out-of-bounds line against bound source is refused fail-closed.
    let oob_lcov = b"SF:src/lib.rs\nDA:999,1\nend_of_record\n";
    let err = report_map::coverage_report(
        BuiltinFormat::Lcov,
        oob_lcov,
        &sources,
        &limits,
        &NeverCancel,
    )
    .unwrap_err();
    assert_eq!(err.code, "coverage_line_out_of_bounds");
    Ok(())
}

#[test]
fn gcc_json_maps_diagnostics_with_bound_source_ranges() -> Result<(), Box<dyn std::error::Error>> {
    let source = b"int main() {\n    int unused = 0;\n    return 0;\n}\n";
    let sources = BTreeMap::from([("main.c".to_owned(), source.to_vec())]);
    let gcc = br#"[
      {
        "kind": "warning",
        "message": "unused variable 'unused'",
        "option": "-Wunused-variable",
        "locations": [{
          "caret": {"file": "main.c", "line": 2, "column": 9},
          "finish": {"file": "main.c", "line": 2, "column": 14}
        }]
      }
    ]"#;
    let report = report_map::map_builtin(
        BuiltinFormat::GccJson,
        gcc,
        &sources,
        &MapLimits::default(),
        &NeverCancel,
    )?;
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].fields["level"].value, "warning");
    assert_eq!(report.rows[0].fields["rule"].value, "-Wunused-variable");
    assert_eq!(report.rows[0].locations.len(), 1);
    let start = report.rows[0].locations[0]["byte_start"]
        .value
        .as_u64()
        .unwrap() as usize;
    let end = report.rows[0].locations[0]["byte_end"]
        .value
        .as_u64()
        .unwrap() as usize;
    assert_eq!(&source[start..end], b"unused");
    Ok(())
}

#[cfg(feature = "xml")]
#[test]
fn otr_enforces_events_lean_forest_closure_and_verdict_discipline()
-> Result<(), Box<dyn std::error::Error>> {
    let limits = MapLimits::default();
    let empty = BTreeMap::new();
    let valid = br#"<?xml version="1.0"?>
<events xmlns="https://schemas.opentest4j.org/reporting/events/0.2.0">
  <started id="1" name="suite"/>
  <started id="2" parentId="1" name="test_pass"/>
  <finished id="2"><result status="SUCCESSFUL"/></finished>
  <started id="3" parentId="1" name="test_aborted"/>
  <finished id="3"><result status="ABORTED"/></finished>
  <started id="4" parentId="1" name="test_skipped"/>
  <finished id="4"><result status="SKIPPED"/></finished>
  <finished id="1"><result status="SUCCESSFUL"/></finished>
</events>"#;
    let report = report_map::map_builtin(BuiltinFormat::Otr, valid, &empty, &limits, &NeverCancel)?;
    assert_eq!(report.rows.len(), 4);
    assert_eq!(report.rows[1].fields["outcome"].value, "passed");
    assert_eq!(report.rows[2].fields["outcome"].value, "error");
    assert_eq!(report.rows[3].fields["outcome"].value, "skipped");

    // Duplicate ID refused.
    let dup = br#"<events><started id="1" name="a"/><started id="1" name="b"/><finished id="1"><result status="SUCCESSFUL"/></finished></events>"#;
    assert_eq!(
        report_map::map_builtin(BuiltinFormat::Otr, dup, &empty, &limits, &NeverCancel)
            .unwrap_err()
            .code,
        "otr_duplicate_id"
    );

    // Cycle in parentId refused.
    let cycle = br#"<events><started id="1" parentId="2" name="a"/><started id="2" parentId="1" name="b"/><finished id="1"><result status="SUCCESSFUL"/></finished><finished id="2"><result status="SUCCESSFUL"/></finished></events>"#;
    assert_eq!(
        report_map::map_builtin(BuiltinFormat::Otr, cycle, &empty, &limits, &NeverCancel)
            .unwrap_err()
            .code,
        "otr_parent_cycle"
    );

    // Unclosed started event refused.
    let unclosed = br#"<events><started id="1" name="a"/></events>"#;
    assert_eq!(
        report_map::map_builtin(BuiltinFormat::Otr, unclosed, &empty, &limits, &NeverCancel)
            .unwrap_err()
            .code,
        "otr_unclosed_event"
    );
    Ok(())
}

#[test]
fn cyclonedx_checks_unique_bom_refs_dependency_integrity_and_compositions()
-> Result<(), Box<dyn std::error::Error>> {
    let limits = MapLimits::default();
    let empty = BTreeMap::new();
    let sbom = br#"{
      "bomFormat": "CycloneDX",
      "specVersion": "1.6",
      "metadata": {
        "component": {"bom-ref": "app@1.0", "name": "app", "version": "1.0"}
      },
      "components": [
        {
          "bom-ref": "lib@2.0",
          "name": "lib",
          "version": "2.0",
          "purl": "pkg:cargo/lib@2.0.0",
          "hashes": [{"alg": "SHA-256", "content": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]
        }
      ],
      "dependencies": [
        {"ref": "app@1.0", "dependsOn": ["lib@2.0"]}
      ],
      "compositions": [
        {"aggregate": "incomplete_third_party_only"}
      ]
    }"#;
    let report = report_map::map_builtin(
        BuiltinFormat::CycloneDx,
        sbom,
        &empty,
        &limits,
        &NeverCancel,
    )?;
    assert_eq!(report.completion.as_ref().unwrap().value, false);
    assert!(report.omissions.is_some());
    assert!(
        report
            .rows
            .iter()
            .any(|r| r.fields["rule"].value == "cyclonedx.composition.incomplete")
    );

    // Dangling dependency ref refused.
    let dangling = br#"{
      "bomFormat": "CycloneDX",
      "specVersion": "1.6",
      "components": [{"bom-ref": "a", "name": "a"}],
      "dependencies": [{"ref": "a", "dependsOn": ["missing-ref"]}]
    }"#;
    assert_eq!(
        report_map::map_builtin(
            BuiltinFormat::CycloneDx,
            dangling,
            &empty,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .code,
        "cyclonedx_dangling_dependency"
    );

    // Duplicate bom-ref refused.
    let dup = br#"{
      "bomFormat": "CycloneDX",
      "specVersion": "1.6",
      "components": [{"bom-ref": "a", "name": "a"}, {"bom-ref": "a", "name": "b"}]
    }"#;
    assert_eq!(
        report_map::map_builtin(BuiltinFormat::CycloneDx, dup, &empty, &limits, &NeverCancel)
            .unwrap_err()
            .code,
        "cyclonedx_duplicate_bom_ref"
    );
    Ok(())
}

#[test]
fn sarif_surfaces_failed_invocations_and_preserves_partial_fingerprints()
-> Result<(), Box<dyn std::error::Error>> {
    let mapping = br#"
source = "sarif@2.1.0"
dialect = "sarif@2.1.0"
rows = "$.results[*]"

[fields]
rule = { select = "ruleId:string", optional = true }
level = { select = "level:string", optional = true }
baselineState = { select = "baselineState:string", optional = true }
partialFingerprints = { select = "partialFingerprints:fingerprints", optional = true }
text = "message.text:string"
"#;
    let sarif = br#"{
      "version": "2.1.0",
      "runs": [{
        "tool": {"driver": {"name": "analyzer"}},
        "invocations": [{"executionSuccessful": false}],
        "results": [{
          "ruleId": "R1",
          "level": "warning",
          "baselineState": "new",
          "partialFingerprints": {"primaryLocationLineHash": "abc123"},
          "message": {"text": "partial finding"}
        }]
      }]
    }"#;
    let report = apply_with_sources(
        mapping,
        sarif,
        &BTreeMap::new(),
        &MapLimits::default(),
        &NeverCancel,
    )?;
    assert_eq!(report.failed_invocations.len(), 1);
    assert_eq!(report.rows.len(), 2);
    assert_eq!(
        report.rows[0].fields["rule"].value,
        "sarif.invocation.failed"
    );
    assert_eq!(report.rows[0].fields["level"].value, "error");
    let item: Value = serde_json::to_value(report.rows[1].item())?;
    assert_eq!(item["baselineState"], "new");
    assert_eq!(
        item["partialFingerprints"]["primaryLocationLineHash"],
        "abc123"
    );
    Ok(())
}

#[test]
fn coverage_limit_counts_escaped_json_and_repeated_source_records()
-> Result<(), Box<dyn std::error::Error>> {
    let path = "src/\"Δ\".rs";
    let source = b"one\r\ntwo\n";
    let sources = BTreeMap::from([(path.to_owned(), source.to_vec())]);
    let raw = format!("SF:{path}\nLF:1\nLH:1\nend_of_record\nSF:{path}\nDA:2,0\nend_of_record\n");
    let read = |cap| {
        report_map::coverage_report(
            BuiltinFormat::Lcov,
            raw.as_bytes(),
            &sources,
            &MapLimits {
                output_bytes: cap,
                ..MapLimits::default()
            },
            &NeverCancel,
        )
    };
    let doc = read(MapLimits::default().output_bytes)?;
    assert_eq!(doc["sources"].as_array().unwrap().len(), 1);
    assert_eq!(doc["summary"]["files"], 2);
    assert_eq!(doc["files"][0]["uncovered_lines"], json!([]));
    assert_eq!(doc["files"][1]["uncovered_lines"], json!([2]));
    for file in doc["files"].as_array().unwrap() {
        assert_eq!(file["source_sha256"], regen_core::sha256(source));
    }
    let bytes = serde_json::to_vec(&doc)?;
    assert_eq!(serde_json::to_vec(&read(bytes.len())?)?, bytes);
    let error = read(bytes.len() - 1).unwrap_err();
    assert_eq!(error.map_limit, Some(regen_core::MapLimit::OutputBytes));
    assert_eq!(error.mapping_next_action(), Some("raise_limit"));
    Ok(())
}

#[test]
fn lcov_shares_one_work_budget_across_records_and_bound_files() -> regen_core::Result<()> {
    let sources = BTreeMap::from([
        ("a".to_owned(), b"one\n".to_vec()),
        ("b".to_owned(), b"two\n".to_vec()),
        ("unused".to_owned(), b"three\n".to_vec()),
    ]);
    let raw =
        b"SF:a\nDA:1,1\nend_of_record\nSF:b\nDA:1,1\nend_of_record\nSF:a\nDA:1,0\nend_of_record\n";
    // Nine report lines, plus the eight bytes of the two distinct sources.
    let read = |work| {
        report_map::map_builtin(
            BuiltinFormat::Lcov,
            raw,
            &sources,
            &MapLimits {
                work,
                ..MapLimits::default()
            },
            &NeverCancel,
        )
    };
    let report = read(17)?;
    assert_eq!(report.sources.len(), 2);
    let level = report.rows.get(2).and_then(|row| row.fields.get("level"));
    assert_eq!(
        level.and_then(|field| field.value.as_str()),
        Some("warning")
    );
    let error = read(16).err();
    assert_eq!(
        error.as_ref().and_then(|err| err.map_limit),
        Some(regen_core::MapLimit::Work)
    );
    assert_eq!(error.and_then(|err| err.offset), Some(26));
    Ok(())
}

#[test]
fn later_coverage_records_must_still_resolve_their_coordinates() -> regen_core::Result<()> {
    let read = |source: &[u8], raw: &[u8]| {
        report_map::coverage_report(
            BuiltinFormat::Lcov,
            raw,
            &BTreeMap::from([("f".to_owned(), source.to_vec())]),
            &MapLimits::default(),
            &NeverCancel,
        )
    };
    let summary = b"SF:f\nLF:1\nLH:0\nend_of_record\n";
    assert_eq!(read(b"\xff", summary)?["summary"]["lines_hit"], 0);
    let raw = b"SF:f\nLF:1\nLH:0\nend_of_record\nSF:f\nDA:1,1\nend_of_record\nSF:f\nBRDA:2,0,1,-\nend_of_record\n";
    assert_eq!(
        read(b"\xff", raw).unwrap_err().code,
        "mapping_source_encoding"
    );
    assert_eq!(
        read(b"one\n", raw).unwrap_err().code,
        "coverage_line_out_of_bounds"
    );
    Ok(())
}

#[cfg(feature = "xml")]
#[test]
fn cobertura_rows_count_distinct_files_not_classes() -> regen_core::Result<()> {
    let raw =
        br#"<coverage><class filename="f"/><class filename="f"/><class filename="g"/></coverage>"#;
    let read = |rows| {
        report_map::coverage_report(
            BuiltinFormat::Cobertura,
            raw,
            &BTreeMap::new(),
            &MapLimits {
                rows,
                ..MapLimits::default()
            },
            &NeverCancel,
        )
    };
    assert_eq!(read(2)?["summary"]["files"], 2);
    for (cap, at) in [(0, 10), (1, 52)] {
        let err = read(cap).unwrap_err();
        assert_eq!(err.map_limit, Some(regen_core::MapLimit::Rows));
        assert_eq!(err.offset, Some(at));
    }
    Ok(())
}

#[test]
fn lcov_checks_branch_lines_and_each_declared_total() -> regen_core::Result<()> {
    let limits = MapLimits::default();
    let sources = BTreeMap::from([("f".to_owned(), b"one\n".to_vec())]);
    let read = |rows: &str| {
        report_map::coverage_report(
            BuiltinFormat::Lcov,
            format!("SF:f\n{rows}\nend_of_record\n").as_bytes(),
            &sources,
            &limits,
            &NeverCancel,
        )
    };
    assert_eq!(
        read("BRDA:1,5,7,-\nBRF:1\nBRH:0")?["files"][0]["uncovered_branches"],
        json!([{"line":1,"block":"5","branch":"7"}])
    );
    assert_eq!(
        read("BRDA:2,5,7,1").unwrap_err().code,
        "coverage_line_out_of_bounds"
    );
    assert_eq!(
        read("LF:3\nLH:2\nBRF:5\nBRH:4")?["summary"]["branches_hit"],
        4
    );
    for rows in [
        "DA:1,1\nLF:2",
        "DA:1,1\nLH:0",
        "BRDA:1,0,1,1\nBRF:2",
        "BRDA:1,0,1,-\nBRH:1",
        "LF:1\nLH:2",
        "BRF:1\nBRH:2",
        "LF:1\nLF:2",
        "BRH:2\nBRH:1",
    ] {
        assert_eq!(
            read(rows).unwrap_err().code,
            "lcov_summary_conflict",
            "{rows}"
        );
    }
    Ok(())
}

#[cfg(feature = "xml")]
#[test]
fn cobertura_preserves_aggregate_shortfall_without_branch_ids() -> regen_core::Result<()> {
    let raw = br#"<coverage><class filename="f"><lines>
        <line number="1" hits="1" branch="true" condition-coverage="50% (1/2)"/>
        <line number="2" hits="1" branch="true" condition-coverage="100% (2/2)"/>
        </lines></class></coverage>"#;
    let limits = MapLimits::default();
    let empty = BTreeMap::new();
    let coverage =
        report_map::coverage_report(BuiltinFormat::Cobertura, raw, &empty, &limits, &NeverCancel)?;
    let file = &coverage["files"][0];
    assert_eq!(file["branch_detail"], "aggregate_only");
    assert_eq!(file["branches_found"], 4);
    assert_eq!(file["branches_hit"], 3);
    assert_eq!(
        file["uncovered_branches"],
        json!([{"line":1,"branch_detail":"aggregate_only",
        "branches_found":2,"branches_hit":1,"branches_missed":1}])
    );
    let mapped =
        report_map::map_builtin(BuiltinFormat::Cobertura, raw, &empty, &limits, &NeverCancel)?;
    assert_eq!(mapped.rows[0].fields["level"].value, "warning");
    let invalid = br#"<coverage><class filename="f"><lines><line number="1" hits="1" branch="true" condition-coverage="150% (3/2)"/></lines></class></coverage>"#;
    assert_eq!(
        report_map::coverage_report(
            BuiltinFormat::Cobertura,
            invalid,
            &empty,
            &limits,
            &NeverCancel
        )
        .unwrap_err()
        .code,
        "cobertura_condition"
    );
    Ok(())
}

#[test]
fn llvm_branch_misses_and_missing_detail_warn_at_full_line_coverage() -> regen_core::Result<()> {
    let limits = MapLimits::default();
    let sources = BTreeMap::new();
    let mut llvm = json!({"type":"llvm.coverage.json.export","data":[{"files":[{
        "filename":"f","summary":{"lines":{"count":2,"covered":2},"branches":{"count":4,"covered":2}}
    }]}]});
    let read = |value: &Value, level: &str| -> regen_core::Result<Value> {
        let bytes = value.to_string();
        let report = report_map::map_builtin(
            BuiltinFormat::LlvmCov,
            bytes.as_bytes(),
            &sources,
            &limits,
            &NeverCancel,
        )?;
        assert_eq!(report.rows[0].fields["level"].value, level);
        report_map::coverage_report(
            BuiltinFormat::LlvmCov,
            bytes.as_bytes(),
            &sources,
            &limits,
            &NeverCancel,
        )
    };
    let summary = read(&llvm, "warning")?;
    assert_eq!(summary["files"][0]["branch_detail"], "unavailable");
    assert_eq!(summary["files"][0]["uncovered_branches"], json!([]));
    llvm["data"][0]["files"][0]["branches"] =
        json!([[1, 4, 1, 8, 2, 0, 0, 0, 4], [2, 5, 2, 7, 0, 3, 0, 0, 4]]);
    let detailed = read(&llvm, "warning")?;
    let missed = &detailed["files"][0]["uncovered_branches"];
    assert_eq!(missed[0]["outcome"], "false");
    assert_eq!(missed[0]["line"], 1);
    assert_eq!(missed[1]["outcome"], "true");
    assert_eq!(missed[1]["column"], 5);
    llvm["data"][0]["files"][0]["branches"] = json!([[1, 4, 1, 8, 2, 1], [2, 5, 2, 7, 2, 3]]);
    llvm["data"][0]["files"][0]["summary"]["branches"]["covered"] = json!(4);
    assert_eq!(
        read(&llvm, "note")?["files"][0]["uncovered_branches"],
        json!([])
    );
    llvm["data"][0]["files"][0]["branches"] = json!([[1, 4, 1, 8, 2]]);
    assert_eq!(read(&llvm, "note").unwrap_err().code, "llvm_cov_branch");
    Ok(())
}

#[test]
fn gcc_prefers_byte_columns_expands_tabs_and_retains_unbound_coordinates() -> regen_core::Result<()>
{
    let sources = BTreeMap::from([("f.c".to_owned(), b"first\n\tint flag;\n".to_vec())]);
    let read = |caret: Value, finish: Value| {
        let diagnostic = json!([{"kind":"warning","message":"unused","locations":[{"caret":caret,"finish":finish}]}]);
        report_map::map_builtin(
            BuiltinFormat::GccJson,
            diagnostic.to_string().as_bytes(),
            &sources,
            &MapLimits::default(),
            &NeverCancel,
        )
    };
    for (basis, caret, finish) in [
        (
            "byte-column",
            json!({"file":"f.c","line":2,"byte-column":6,"column":1}),
            json!({"line":2,"byte-column":9,"column":2}),
        ),
        (
            "display-column",
            json!({"file":"f.c","line":2,"column":13}),
            json!({"line":2,"column":16}),
        ),
    ] {
        let report = read(caret, finish)?;
        let loc = &report.rows[0].locations[0];
        assert_eq!(loc["column_basis"].value, basis);
        assert_eq!(loc["finish_column_basis"].value, basis);
        assert_eq!(loc["byte_start"].value, 11);
        assert_eq!(loc["byte_end"].value, 15);
    }
    for finish in [
        json!({"line":2,"byte-column":5}),
        json!({"line":2,"byte-column":99}),
        json!({"line":3,"column":1}),
        json!({"line":2,"column":9}),
        json!({"line":0,"column":1}),
    ] {
        assert_eq!(
            read(json!({"file":"f.c","line":2,"byte-column":6}), finish)
                .unwrap_err()
                .code,
            "gcc_invalid_finish"
        );
    }
    assert_eq!(
        read(
            json!({"file":"f.c","line":2,"column":3}),
            json!({"line":2,"column":16})
        )
        .unwrap_err()
        .code,
        "gcc_display_column_ambiguous"
    );
    let unbound = read(
        json!({"file":"external.c","line":41,"byte-column":3}),
        json!({"line":42,"column":7}),
    )?;
    assert_eq!(unbound.rows[0].non_file_locations, 0);
    let loc = &unbound.rows[0].locations[0];
    assert_eq!(loc["file"].value, "external.c");
    assert_eq!(loc["basis"].value, "reported");
    assert_eq!(loc["line"].value, 41);
    assert_eq!(loc["byte_column"].value, 3);
    assert_eq!(loc["finish_line"].value, 42);
    assert_eq!(loc["finish_column"].value, 7);
    assert!(!loc.contains_key("byte_start"));
    Ok(())
}

#[test]
fn cyclonedx_maps_both_trees_validates_hashes_and_requires_composition() -> regen_core::Result<()> {
    let read = |value: &Value| {
        report_map::map_builtin(
            BuiltinFormat::CycloneDx,
            value.to_string().as_bytes(),
            &BTreeMap::new(),
            &MapLimits::default(),
            &NeverCancel,
        )
    };
    let mut bom = json!({"bomFormat":"CycloneDX","specVersion":"1.6",
        "metadata":{"component":{"name":"app","components":[{"name":"sensor","bom-ref":"sensor",
            "purl":"pkg:cargo/sensor@1","hashes":[{"alg":"SHA-256","content":"a".repeat(64)}]}]}},
        "components":[{"name":"controller","components":[{"name":"chip","bom-ref":"chip","purl":"unparsed",
            "hashes":[{"alg":"SHA-256","content":"not-a-digest"},{"alg":"bad","content":"b".repeat(64)}]}]}],
        "dependencies":[{"ref":"sensor","dependsOn":["chip"]}]});
    let report = read(&bom)?;
    assert_eq!(report.completion.unwrap().value, false);
    assert_eq!(report.omissions.unwrap()[0].value, "compositions_absent");
    assert_eq!(report.rows[1].fields["component"].value, "sensor");
    assert_eq!(
        report.rows[1].fields["hashes"].value[0]["content"],
        "a".repeat(64)
    );
    assert_eq!(report.rows[3].fields["component"].value, "chip");
    assert_eq!(report.rows[3].fields["hash_count"].value, 0);
    for (rule, level) in [
        ("cyclonedx.hash.invalid", "error"),
        ("cyclonedx.purl.invalid", "error"),
        ("cyclonedx.composition.absent", "warning"),
    ] {
        assert!(
            report
                .rows
                .iter()
                .any(|r| r.fields["rule"].value == rule && r.fields["level"].value == level)
        );
    }
    bom["compositions"] = json!([]);
    assert_eq!(read(&bom)?.completion.unwrap().value, false);
    bom["compositions"] = json!([{"aggregate":"complete"}]);
    let chip = &mut bom["components"][0]["components"][0];
    chip["purl"] = json!("pkg:generic/board/chip");
    chip["hashes"] = json!([{"alg":"SHA-256","content":"b".repeat(64)}]);
    let complete = read(&bom)?;
    assert_eq!(complete.completion.unwrap().value, true);
    assert_eq!(complete.rows.len(), 4);
    assert_ne!(
        complete.rows[1].fields["hashes"].value,
        complete.rows[3].fields["hashes"].value
    );
    Ok(())
}

#[test]
fn cyclonedx_digest_widths_purls_and_depth_are_bounded() -> regen_core::Result<()> {
    let read = |component: Value| {
        let bom = json!({"bomFormat":"CycloneDX","specVersion":"1.6","components":[component],
            "compositions":[{"aggregate":"complete"}]});
        report_map::map_builtin(
            BuiltinFormat::CycloneDx,
            bom.to_string().as_bytes(),
            &BTreeMap::new(),
            &MapLimits::default(),
            &NeverCancel,
        )
    };
    for (alg, len) in [
        ("MD5", 32),
        ("SHA-1", 40),
        ("SHA-256", 64),
        ("SHA-384", 96),
        ("SHA-512", 128),
        ("SHA3-256", 64),
        ("SHA3-384", 96),
        ("SHA3-512", 128),
        ("BLAKE2b-256", 64),
        ("BLAKE2b-384", 96),
        ("BLAKE2b-512", 128),
        ("BLAKE3", 64),
    ] {
        let result = read(
            json!({"name":"lib","hashes":[{"alg":alg,"content":"F".repeat(len)},
            {"alg":alg,"content":"F".repeat(len-1)},{"alg":alg,"content":"z".repeat(len)}]}),
        )?;
        assert_eq!(result.rows[0].fields["hash_count"].value, 1);
        assert_eq!(
            result.rows[1].fields["rule"].value,
            "cyclonedx.hash.invalid"
        );
    }
    for purl in [
        "pkg:/lib",
        "pkg:cargo/",
        "pkg:cargo/a b",
        "pkg:cargo/é",
        "unparsed",
    ] {
        let result = read(json!({"name":"lib","purl":purl}))?;
        assert_eq!(
            result.rows[1].fields["rule"].value,
            "cyclonedx.purl.invalid"
        );
    }
    let mut component = json!({"name":"leaf"});
    for _ in 0..32 {
        component = json!({"name":"parent","components":[component]});
    }
    assert!(read(component).is_err());
    Ok(())
}
