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
