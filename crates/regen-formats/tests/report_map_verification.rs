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
