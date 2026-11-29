// SPDX-License-Identifier: Apache-2.0
//! Offline upstream oracles; importing never runs a ReGen implementation.
//!
//! The repository pins the upstream suites and does not carry them. Every test
//! here reads materialized upstream files, so each is ignored by default and is
//! reported as not run. `python3 scripts/materialize_upstream.py` writes the
//! pinned material to `.regen-upstream/` (or `REGEN_UPSTREAM_DIR`); the suites
//! then run with `-- --ignored --skip yaml_held_upstream_oracles_strict`.
#![cfg(feature = "json")]
mod common;
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::Profile;
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};

#[derive(Deserialize)]
struct Binding {
    path: String,
    bytes: usize,
    sha256: String,
}
#[derive(Deserialize)]
struct OracleConflict {
    reason: String,
    specification: String,
    upstream_source: String,
}
#[derive(Deserialize)]
struct Source {
    upstream_expectation: String,
    profile_restriction: Option<String>,
    typed_oracle: Option<Binding>,
    event_oracle: Option<Binding>,
    upstream_oracle_conflict: Option<OracleConflict>,
}
#[derive(Deserialize)]
struct Case {
    id: String,
    profile: String,
    input: Binding,
    oracle: Option<Binding>,
    expected_disposition: String,
    source: Source,
}
#[derive(Deserialize)]
struct Selection {
    upstream_cases: usize,
    selected_cases: usize,
    not_selected: Vec<String>,
}
#[derive(Deserialize)]
struct Manifest {
    format: String,
    case_matching: Selection,
    cases: Vec<Case>,
}
/// Tracked pins: ReGen-authored case manifests and digest bindings.
fn pins() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/upstream")
}
/// Materialized upstream files; never part of the repository.
fn root() -> PathBuf {
    std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    )
}
fn read(binding: &Binding) -> Vec<u8> {
    assert!(
        Path::new(&binding.path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    );
    let bytes = std::fs::read(root().join(&binding.path)).unwrap_or_else(|error| panic!(
        "{}: pinned upstream file is not materialized under {}: {error}; run python3 scripts/materialize_upstream.py",
        binding.path, root().display()));
    assert_eq!(bytes.len(), binding.bytes, "{} length", binding.path);
    assert_eq!(
        regen_core::sha256(&bytes),
        binding.sha256,
        "{} digest",
        binding.path
    );
    bytes
}
fn manifest(suite: &str) -> Manifest {
    let manifest: Manifest =
        serde_json::from_slice(&std::fs::read(pins().join(suite).join("cases.json")).unwrap())
            .unwrap();
    assert_eq!(manifest.format, "regen.case-manifest/1");
    let (upstream_cases, selected_cases) = match suite {
        "json" => (318, 318),
        "yaml" => (402, 402),
        "toml" => (680, 680),
        "commonmark" => (652, 652),
        "csv-spectrum" => (12, 12),
        _ => panic!("unknown pinned upstream suite"),
    };
    assert_eq!(manifest.case_matching.upstream_cases, upstream_cases);
    assert_eq!(manifest.case_matching.selected_cases, selected_cases);
    assert_eq!(manifest.cases.len(), manifest.case_matching.selected_cases);
    assert_eq!(
        manifest.case_matching.upstream_cases,
        manifest.cases.len() + manifest.case_matching.not_selected.len()
    );
    let ids: std::collections::BTreeSet<_> = manifest.cases.iter().map(|c| &c.id).collect();
    assert_eq!(ids.len(), manifest.cases.len(), "duplicate upstream case");
    manifest
}
#[cfg(feature = "csv")]
#[test]
#[ignore = "requires materialized csv-spectrum"]
fn csv_spectrum() -> Result<(), Box<dyn std::error::Error>> {
    let limits = Limits::bounded();
    let mut accepted = 0;
    for case in manifest("csv-spectrum").cases {
        let bytes = read(&case.input);
        let expected: serde_json::Value =
            serde_json::from_slice(&read(&case.oracle.ok_or("missing JSON oracle")?))?;
        match regen_formats::csv::Document::parse(&bytes, &limits, &NeverCancel) {
            Ok(doc) => {
                assert_eq!(case.expected_disposition, "completed", "{}", case.id);
                let actual: serde_json::Value =
                    serde_json::from_slice(&doc.to_json(false, true, &limits, &NeverCancel)?)?;
                assert_eq!(actual, expected, "{}", case.id);
                accepted += 1;
            }
            Err(error) => {
                assert_eq!(case.expected_disposition, "invalid_input", "{}", case.id);
                assert_eq!(error.code, "csv_quote");
                assert_eq!(
                    error.offset,
                    bytes.iter().position(|b| *b == b'"').map(|p| p as u64)
                );
            }
        }
    }
    assert_eq!(accepted, 11);
    Ok(())
}
fn disposition(case: &Case, error: Option<&regen_core::Error>) -> Result<(), String> {
    let actual = error.map_or(Disposition::Completed, |e| e.disposition);
    let matches = match case.expected_disposition.as_str() {
        "completed" => actual == Disposition::Completed,
        "invalid_input" => actual == Disposition::InvalidInput,
        "limit_exceeded" => actual == Disposition::LimitExceeded,
        // JSONTestSuite i_: either grammar decision is permitted, but not a
        // crash, resource failure, missing feature, or other unavailable result.
        "implementation_defined" => {
            matches!(actual, Disposition::Completed | Disposition::InvalidInput)
        }
        other => return Err(format!("unknown expected disposition {other}")),
    };
    let upstream = case.source.upstream_expectation.as_str();
    let upstream_expected = match upstream {
        "accept" => "completed",
        "reject" => "invalid_input",
        "implementation_defined" => "implementation_defined",
        other => return Err(format!("unknown upstream expectation {other}")),
    };
    if case.expected_disposition != upstream_expected
        && case
            .source
            .profile_restriction
            .as_deref()
            .is_none_or(str::is_empty)
    {
        return Err("changed upstream expectation without an explicit profile boundary".into());
    }
    if matches {
        Ok(())
    } else {
        Err(format!(
            "expected {} (upstream {upstream}; restriction {:?}), got {actual:?}: {:?}",
            case.expected_disposition, case.source.profile_restriction, error
        ))
    }
}
fn run(
    suite: &str,
    profile: Profile,
    mut check: impl FnMut(&Case, &[u8], &Limits) -> Result<(), String>,
) {
    let manifest = manifest(suite);
    let limits = Limits::bounded();
    let mut failures = Vec::new();
    let mut implementation_defined = 0;
    let mut restrictions = 0;
    for case in &manifest.cases {
        assert_eq!(case.profile, profile.id());
        implementation_defined +=
            usize::from(case.source.upstream_expectation == "implementation_defined");
        restrictions += usize::from(case.source.profile_restriction.is_some());
        if let Err(error) = check(case, &read(&case.input), &limits) {
            failures.push(format!("{}: {error}", case.id));
        }
    }
    eprintln!(
        "{suite}: {} selected / {} upstream; {} explicitly not selected; {implementation_defined} upstream implementation-defined; {restrictions} explicit profile/resource boundaries; {} mismatches",
        manifest.cases.len(),
        manifest.case_matching.upstream_cases,
        manifest.case_matching.not_selected.len(),
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "upstream suite json is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn json_test_suite() {
    run("json", Profile::Json, |case, bytes, limits| {
        disposition(
            case,
            regen_formats::json::Document::parse(bytes, limits)
                .as_ref()
                .err(),
        )
    });
}

#[cfg(feature = "yaml")]
fn yaml_case_mismatch(
    case: &Case,
    bytes: &[u8],
    limits: &Limits,
) -> Result<Option<String>, String> {
    let parsed = regen_formats::yaml::Document::parse(bytes, limits);
    disposition(case, parsed.as_ref().err())?;
    if case.expected_disposition == "completed" {
        let doc = parsed.map_err(|e| e.to_string())?;
        let expected_bytes = if let Some(oracle) = &case.source.typed_oracle {
            let bytes = read(oracle);
            if bytes.is_empty() {
                // Upstream emits no JSON value for a zero-document stream.
                // This profile projects the absent document to a null root.
                let events = read(
                    case.source
                        .event_oracle
                        .as_ref()
                        .ok_or("empty YAML oracle lacks events")?,
                );
                if events != b"+STR\n-STR\n" {
                    return Err(
                        "empty in.json must be bound to upstream zero-document events".into(),
                    );
                }
                b"null".to_vec()
            } else {
                bytes
            }
        } else {
            // These two accepted inputs lack upstream in.json. Decode only
            // their exact retained events: ! forces an empty string, while
            // 4ABK has three string keys and two empty/null VALUES, not keys.
            let events = read(
                case.source
                    .event_oracle
                    .as_ref()
                    .ok_or("YAML case lacks upstream oracle")?,
            );
            match events.as_slice() {
                    b"+STR\n+DOC\n=VAL <!> :\n-DOC\n-STR\n" => br#""""#.to_vec(),
                    b"+STR\n+DOC\n+MAP {}\n=VAL :unquoted\n=VAL \"separate\n=VAL :http://foo.com\n=VAL :\n=VAL :omitted value\n=VAL :\n-MAP\n-DOC\n-STR\n" =>
                        br#"{"unquoted":"separate","http://foo.com":null,"omitted value":null}"#.to_vec(),
                    _ => return Err("accepted YAML case lacks an independent typed/event oracle".into()),
                }
        };
        let actual = doc
            .to_json_checked(limits, &NeverCancel)
            .map_err(|e| e.to_string())?;
        // Values are authored upstream; the candidate never writes an oracle.
        if !regen_formats::compare(
            Profile::Json,
            &actual,
            &expected_bytes,
            &common::policy(),
            limits,
            &NeverCancel,
        )
        .map_err(|e| e.to_string())?
        {
            return Ok(Some(format!(
                "decoded YAML differs from upstream oracle: actual={}, upstream={}",
                String::from_utf8_lossy(&actual),
                String::from_utf8_lossy(&expected_bytes)
            )));
        }
        // The extra trip must return the direct writer’s ordered JSON, including number lexemes.
        let json =
            regen_formats::json::Document::parse(&actual, limits).map_err(|e| e.to_string())?;
        let yaml = regen_formats::yaml::from_json_checked(&json, limits, &NeverCancel)
            .map_err(|e| e.to_string())?;
        let composed = regen_formats::yaml::Document::parse(&yaml, limits)
            .and_then(|doc| doc.to_json_checked(limits, &NeverCancel))
            .map_err(|e| e.to_string())?;
        if composed != actual {
            return Ok(Some(
                "JSON through YAML differs from the direct YAML-to-JSON output".into(),
            ));
        }
    }
    Ok(None)
}

#[cfg(feature = "yaml")]
fn yaml_oracle_conflict(case: &Case) -> Result<Option<&str>, String> {
    // Exact upstream byte bindings, not a case-name-only waiver. Keep both
    // observations visible until the maintainer resolves spec versus fixture.
    let (input_path, input_len, input_sha, oracle_path, oracle_len, oracle_sha, source) = match case
        .id
        .as_str()
    {
        "yaml-test-suite/JEF9/02" => (
            "yaml/JEF9/02/in.yaml",
            8,
            "cba0cd49484741a220d254575e529b99cd08853e78650fee188c3feea1feac65",
            "yaml/JEF9/02/in.json",
            11,
            "8646c28eabfe7a4fe6769c362d130f735ee60f5a94937145d9c3fa30eb0df4d6",
            "JEF9",
        ),
        "yaml-test-suite/L24T/01" => (
            "yaml/L24T/01/in.yaml",
            14,
            "ccb6c4466e9f1876bc27691c69d4549b26542289e5cca90d99757b41710c14eb",
            "yaml/L24T/01/in.json",
            23,
            "599d468ba699ae3f62ce7869bc2ec9dde5871250816ac82cf5cbc3612f331dea",
            "L24T",
        ),
        _ => {
            if case.source.upstream_oracle_conflict.is_some() {
                return Err("unrecognized upstream oracle conflict; no generic exemption".into());
            }
            return Ok(None);
        }
    };
    let conflict = case
        .source
        .upstream_oracle_conflict
        .as_ref()
        .ok_or("named oracle conflict lacks source/spec explanation")?;
    let oracle = case
        .source
        .typed_oracle
        .as_ref()
        .ok_or("named oracle conflict lacks retained in.json")?;
    if (
        case.input.path.as_str(),
        case.input.bytes,
        case.input.sha256.as_str(),
    ) != (input_path, input_len, input_sha)
        || (oracle.path.as_str(), oracle.bytes, oracle.sha256.as_str())
            != (oracle_path, oracle_len, oracle_sha)
        || case.expected_disposition != "completed"
        || case.source.upstream_expectation != "accept"
        || case.source.profile_restriction.is_some()
        || conflict.reason.is_empty()
        || conflict.specification != "https://yaml.org/spec/1.2.2/#8112-block-chomping-indicator"
        || conflict.upstream_source
            != format!(
                "https://github.com/yaml/yaml-test-suite/blob/da267a5c4782e7361e82889e76c0dc7df0e1e870/src/{source}.yaml"
            )
    {
        return Err(
            "named oracle conflict binding or explanation changed; maintainer review required"
                .into(),
        );
    }
    Ok(Some(&conflict.reason))
}

#[cfg(feature = "yaml")]
#[test]
#[ignore = "upstream suite yaml is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn yaml_test_suite_selected_core_profile() -> regen_core::Result<()> {
    let manifest = manifest("yaml");
    let limits = Limits::bounded();
    let mut matched = 0;
    let mut held = 0;
    let mut failures = Vec::new();
    #[cfg(feature = "toml")]
    let mut outcomes = std::collections::BTreeMap::new();
    for case in &manifest.cases {
        assert_eq!(case.profile, Profile::Yaml.id());
        #[cfg(feature = "toml")]
        if case.expected_disposition == "completed" {
            let bytes = read(&case.input);
            let doc = regen_formats::yaml::Document::parse(&bytes, &limits)?;
            match doc.to_toml_checked(&limits, &NeverCancel) {
                Ok(toml) => {
                    let back = regen_formats::toml::Document::parse(&toml, &limits)
                        .and_then(|doc| doc.to_yaml_checked(&limits, &NeverCancel))?;
                    assert!(
                        regen_formats::compare(
                            Profile::Yaml,
                            &bytes,
                            &back,
                            &common::policy(),
                            &limits,
                            &NeverCancel
                        )?,
                        "{}",
                        case.id
                    );
                    *outcomes.entry("restored").or_insert(0) += 1;
                }
                Err(e) => {
                    assert!(
                        matches!(
                            e.code,
                            "yaml_toml_root"
                                | "yaml_toml_null"
                                | "yaml_toml_integer"
                                | "yaml_toml_float"
                        ) && e.offset.is_some(),
                        "{}: {e}",
                        case.id
                    );
                    *outcomes.entry(e.code).or_insert(0) += 1;
                }
            }
        }
        let conflict = yaml_oracle_conflict(case).expect("invalid held-oracle metadata");
        // All402 execute admission; every completed case, including held
        // conflicts, also executes independent upstream value comparison.
        match yaml_case_mismatch(case, &read(&case.input), &limits) {
            Ok(None) if conflict.is_none() => matched += 1,
            Ok(Some(mismatch)) if conflict.is_some() => {
                held += 1;
                eprintln!(
                    "{}: HELD upstream-oracle conflict: {mismatch}; {}",
                    case.id,
                    conflict.unwrap()
                );
            }
            Ok(None) => failures.push(format!(
                "{}: held oracle now matches; resolve its classification explicitly",
                case.id
            )),
            Ok(Some(mismatch)) => failures.push(format!("{}: {mismatch}", case.id)),
            Err(error) => failures.push(format!("{}: {error}", case.id)),
        }
    }
    #[cfg(feature = "toml")]
    eprintln!("YAML through TOML: {outcomes:?}");
    eprintln!(
        "yaml: {} selected / {} upstream; {matched} matched / {held} held upstream-oracle conflicts; {} unexpected failures (not 402 passed)",
        manifest.cases.len(),
        manifest.case_matching.upstream_cases,
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!((matched, held), (400, 2));
    Ok(())
}

#[cfg(feature = "yaml")]
#[test]
#[ignore = "Strict comparison of the two held upstream EOF oracles; run deliberately when resolving specification versus fixture semantics; needs python3 scripts/materialize_upstream.py --suite yaml"]
fn yaml_held_upstream_oracles_strict() {
    let manifest = manifest("yaml");
    let limits = Limits::bounded();
    let mut failures = Vec::new();
    for id in ["yaml-test-suite/JEF9/02", "yaml-test-suite/L24T/01"] {
        let case = manifest.cases.iter().find(|case| case.id == id).unwrap();
        assert!(yaml_oracle_conflict(case).unwrap().is_some());
        match yaml_case_mismatch(case, &read(&case.input), &limits) {
            Ok(None) => (),
            Ok(Some(mismatch)) => failures.push(format!("{id}: {mismatch}")),
            Err(error) => failures.push(format!("{id}: {error}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg(feature = "toml")]
mod toml_oracle {
    use super::*;
    use regen_formats::toml::{Document, ExactFloat, Scalar};
    use serde_json::Value as Json;
    use toml_edit::{Item, Table, Value};

    fn table(doc: &Document<'_>, actual: &Table, expected: &Json) -> Result<(), String> {
        let expected = expected
            .as_object()
            .ok_or("expected upstream table object")?;
        if actual.len() != expected.len() {
            return Err("table key count differs".into());
        }
        for (key, actual) in actual.iter() {
            item(
                doc,
                actual,
                expected
                    .get(key)
                    .ok_or_else(|| format!("unexpected table key {key:?}"))?,
            )
            .map_err(|e| format!("{key:?}: {e}"))?;
        }
        Ok(())
    }
    fn item(doc: &Document<'_>, actual: &Item, expected: &Json) -> Result<(), String> {
        match actual {
            Item::Table(actual) => table(doc, actual, expected),
            Item::Value(actual) => value(doc, actual, expected),
            Item::ArrayOfTables(actual) => {
                let expected = expected
                    .as_array()
                    .ok_or("expected upstream array of tables")?;
                if actual.len() != expected.len() {
                    return Err("array of tables length differs".into());
                }
                for (actual, expected) in actual.iter().zip(expected) {
                    table(doc, actual, expected)?;
                }
                Ok(())
            }
            Item::None => Err("unexpected missing native item".into()),
        }
    }
    fn value(doc: &Document<'_>, actual: &Value, expected: &Json) -> Result<(), String> {
        match actual {
            Value::Array(actual) => {
                let expected = expected.as_array().ok_or("expected upstream array")?;
                if actual.len() != expected.len() {
                    return Err("array length differs".into());
                }
                for (actual, expected) in actual.iter().zip(expected) {
                    value(doc, actual, expected)?;
                }
                return Ok(());
            }
            Value::InlineTable(actual) => {
                let expected = expected
                    .as_object()
                    .ok_or("expected upstream inline table")?;
                if actual.len() != expected.len() {
                    return Err("inline table key count differs".into());
                }
                for (key, actual) in actual.iter() {
                    value(
                        doc,
                        actual,
                        expected
                            .get(key)
                            .ok_or_else(|| format!("unexpected inline key {key:?}"))?,
                    )?;
                }
                return Ok(());
            }
            _ => (),
        }
        let kind = expected
            .get("type")
            .and_then(Json::as_str)
            .ok_or("upstream scalar lacks type")?;
        let want = expected
            .get("value")
            .and_then(Json::as_str)
            .ok_or("upstream scalar lacks value")?;
        let scalar = doc
            .scalar(actual)
            .map_err(|e| e.to_string())?
            .ok_or("native scalar missing")?;
        let equal = match scalar {
            Scalar::String(actual) => kind == "string" && actual == want,
            Scalar::Integer(actual) => kind == "integer" && actual.to_string() == want,
            Scalar::Boolean(actual) => kind == "bool" && actual.to_string() == want,
            Scalar::Float(actual) => {
                // toml-test's own protocol compares finite floats as binary64,
                // treats both zero signs equal and accepts every NaN sign.
                // Exact-number/negative-zero preservation has separate tests.
                let actual = match actual {
                    ExactFloat::Finite(raw) => raw
                        .replace('_', "")
                        .parse::<f64>()
                        .map_err(|e| e.to_string())?,
                    ExactFloat::PositiveInfinity => f64::INFINITY,
                    ExactFloat::NegativeInfinity => f64::NEG_INFINITY,
                    ExactFloat::Nan { .. } => f64::NAN,
                };
                let expected = want.parse::<f64>().map_err(|e| e.to_string())?;
                kind == "float" && (actual == expected || actual.is_nan() && expected.is_nan())
            }
            Scalar::Datetime(actual) => {
                let native = actual.components;
                let native_kind = match (
                    native.date.is_some(),
                    native.time.is_some(),
                    native.offset.is_some(),
                ) {
                    (true, true, true) => "datetime",
                    (true, true, false) => "datetime-local",
                    (true, false, false) => "date-local",
                    (false, true, false) => "time-local",
                    _ => return Err("invalid native datetime components".into()),
                };
                let expected: toml_edit::Datetime = want
                    .parse()
                    .map_err(|e| format!("upstream datetime: {e}"))?;
                // The upstream oracle uses RFC3339Nano instant equality (at most
                // nanoseconds), not source spelling or arbitrary fraction digits.
                kind == native_kind && datetime(native) == datetime(&expected)
            }
        };
        if equal {
            Ok(())
        } else {
            Err(format!(
                "native {scalar:?} differs from upstream {expected}"
            ))
        }
    }
    fn datetime(value: &toml_edit::Datetime) -> (Option<i64>, Option<(i64, u32)>) {
        let day = value.date.map(|date| {
            // Proleptic Gregorian day number; compare offsets across day/year
            // boundaries without adding a datetime dependency to the product.
            let year = i64::from(date.year) - i64::from(date.month <= 2);
            let era = year.div_euclid(400);
            let yoe = year - era * 400;
            let month = i64::from(date.month) + if date.month > 2 { -3 } else { 9 };
            era * 146097 + yoe * 365 + yoe / 4 - yoe / 100
                + (153 * month + 2) / 5
                + i64::from(date.day)
                - 1
        });
        let time = value.time.map(|time| {
            let offset = match value.offset {
                Some(toml_edit::Offset::Custom { minutes }) => i64::from(minutes) * 60,
                _ => 0,
            };
            (
                i64::from(time.hour) * 3600 + i64::from(time.minute) * 60 + i64::from(time.second)
                    - offset,
                time.nanosecond,
            )
        });
        match (day, time) {
            (Some(day), Some((second, nanos))) => (
                Some(day + second.div_euclid(86400)),
                Some((second.rem_euclid(86400), nanos)),
            ),
            _ => (day, time),
        }
    }

    #[test]
    #[ignore = "upstream suite toml is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
    fn toml_test_1_1_decoding() {
        #[cfg(feature = "yaml")]
        let mut outcomes = std::collections::BTreeMap::new();
        run("toml", Profile::Toml, |case, bytes, limits| {
            let parsed = Document::parse(bytes, limits);
            disposition(case, parsed.as_ref().err())?;
            if case.expected_disposition == "completed" {
                let doc = parsed.map_err(|e| e.to_string())?;
                let oracle = case
                    .source
                    .typed_oracle
                    .as_ref()
                    .ok_or("valid TOML case lacks upstream typed JSON")?;
                let expected: Json =
                    serde_json::from_slice(&read(oracle)).map_err(|e| e.to_string())?;
                table(&doc, doc.root(), &expected)?;
                #[cfg(feature = "yaml")]
                match doc.to_yaml_checked(limits, &NeverCancel) {
                    Ok(yaml) => {
                        let back = regen_formats::yaml::Document::parse(&yaml, limits)
                            .and_then(|doc| doc.to_toml_checked(limits, &NeverCancel))
                            .map_err(|e| e.to_string())?;
                        let back = Document::parse(&back, limits).map_err(|e| e.to_string())?;
                        table(&back, back.root(), &expected)?;
                        *outcomes.entry("restored").or_insert(0) += 1;
                    }
                    Err(e)
                        if matches!(e.code, "toml_yaml_datetime" | "toml_yaml_nonfinite")
                            && e.offset.is_some() =>
                    {
                        *outcomes.entry(e.code).or_insert(0) += 1;
                    }
                    Err(e) => return Err(e.to_string()),
                }
            }
            Ok(())
        });
        #[cfg(feature = "yaml")]
        eprintln!("TOML through YAML: {outcomes:?}");
    }
}

#[cfg(feature = "jsonl")]
#[test]
#[ignore = "upstream suite json is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn json_lines_uses_upstream_json_record_expectations() {
    // Explicit underlying-corpus selection, not an alleged official JSONL suite.
    let names = [
        "y_array_empty.json",
        "y_object_empty.json",
        "y_structure_lonely_false.json",
        "y_structure_lonely_int.json",
        "y_structure_lonely_null.json",
        "y_structure_lonely_string.json",
        "y_string_accepted_surrogate_pair.json",
        "y_number_minus_zero.json",
    ];
    let manifest = manifest("json");
    for delimiter in [b"\n".as_slice(), b"\r\n"] {
        let mut stream = Vec::new();
        for name in names {
            let case = manifest
                .cases
                .iter()
                .find(|case| case.id == format!("JSONTestSuite/{name}"))
                .unwrap();
            assert_eq!(case.expected_disposition, "completed");
            let record = read(&case.input);
            assert!(!record.contains(&b'\n') && !record.contains(&b'\r'));
            stream.extend_from_slice(&record);
            stream.extend_from_slice(delimiter);
        }
        regen_formats::source_units(
            Profile::Jsonl,
            &stream,
            "upstream-jsonl",
            &Limits::bounded(),
            &NeverCancel,
            |_| Ok(()),
        )
        .unwrap();
        let normalized = regen_formats::serialize(
            Profile::Jsonl,
            &stream,
            &Limits::bounded(),
            &NeverCancel,
            true,
        )
        .unwrap();
        assert!(
            regen_formats::compare(
                Profile::Jsonl,
                &stream,
                &normalized,
                &common::policy(),
                &Limits::bounded(),
                &NeverCancel
            )
            .unwrap()
        );
    }
    // Upstream n_ is still invalid as a record; no repair or skipped record.
    let invalid = manifest
        .cases
        .iter()
        .find(|case| case.id == "JSONTestSuite/n_array_extra_comma.json")
        .expect("pinned upstream invalid array fixture must be present");
    let mut stream = read(&invalid.input);
    stream.push(b'\n');
    assert_eq!(
        regen_formats::source_units(
            Profile::Jsonl,
            &stream,
            "upstream-jsonl",
            &Limits::bounded(),
            &NeverCancel,
            |_| Ok(())
        )
        .unwrap_err()
        .disposition,
        Disposition::InvalidInput
    );
}

#[cfg(feature = "frontmatter")]
#[test]
#[ignore = "upstream yaml, toml and commonmark material is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn frontmatter_composes_upstream_metadata_and_commonmark_oracles() {
    let yaml = manifest("yaml");
    let toml = manifest("toml");
    let commonmark = manifest("commonmark");
    let mut metadata_cases = Vec::new();
    for id in ["SYW4", "229Q", "WZ62", "2AUY"] {
        let case = yaml
            .cases
            .iter()
            .find(|c| c.id == format!("yaml-test-suite/{id}"))
            .unwrap();
        metadata_cases.push((
            Profile::YamlFrontmatter,
            regen_formats::markdown::Frontmatter::Yaml,
            b"---".as_slice(),
            read(&case.input),
        ));
    }
    for id in [
        "valid/string/simple.toml",
        "valid/datetime/local-date.toml",
        "valid/float/inf-and-nan.toml",
        "valid/key/escapes.toml",
    ] {
        let case = toml
            .cases
            .iter()
            .find(|c| c.id == format!("toml-test/{id}"))
            .unwrap();
        metadata_cases.push((
            Profile::TomlFrontmatter,
            regen_formats::markdown::Frontmatter::Toml,
            b"+++".as_slice(),
            read(&case.input),
        ));
    }
    for (profile, mode, delimiter, metadata) in metadata_cases {
        for newline in [b"\n".as_slice(), b"\r\n"] {
            for id in ["001", "100", "300", "652"] {
                let case = commonmark
                    .cases
                    .iter()
                    .find(|c| c.id == format!("CommonMark-0.31.2/{id}"))
                    .unwrap();
                let mut source = Vec::new();
                source.extend_from_slice(delimiter);
                source.extend_from_slice(newline);
                source.extend_from_slice(&metadata);
                if !metadata.ends_with(b"\n") {
                    source.push(b'\n');
                }
                source.extend_from_slice(delimiter);
                source.extend_from_slice(newline);
                let body = read(&case.input);
                let body_start = source.len();
                source.extend_from_slice(&body);
                let document =
                    regen_formats::markdown::Document::parse(&source, mode, &Limits::bounded())
                        .unwrap();
                assert_eq!(document.source(), source);
                assert_eq!(document.body, body_start..source.len());
                assert_eq!(&source[document.body.clone()], body);
                let framing = document.delimiters.as_ref().unwrap();
                assert_eq!(
                    &source[framing.metadata.clone()],
                    if metadata.ends_with(b"\n") {
                        metadata.clone()
                    } else {
                        let mut framed = metadata.clone();
                        framed.push(b'\n');
                        framed
                    }
                );
                let expected = read(case.oracle.as_ref().unwrap());
                let actual = regen_formats::render_markdown(
                    profile,
                    &source,
                    &Limits::bounded(),
                    &NeverCancel,
                )
                .unwrap();
                assert_eq!(actual, expected, "{profile:?}/{}", case.id);
                regen_formats::source_units(
                    profile,
                    &source,
                    "upstream-frontmatter",
                    &Limits::bounded(),
                    &NeverCancel,
                    |_| Ok(()),
                )
                .unwrap();
                let normalized = regen_formats::serialize(
                    profile,
                    &source,
                    &Limits::bounded(),
                    &NeverCancel,
                    true,
                )
                .unwrap();
                assert_eq!(
                    regen_formats::render_markdown(
                        profile,
                        &normalized,
                        &Limits::bounded(),
                        &NeverCancel
                    )
                    .unwrap(),
                    expected,
                    "normalized {profile:?}/{}",
                    case.id
                );
            }
        }
    }
}

#[cfg(feature = "jsonl")]
#[test]
#[ignore = "upstream suite json is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn json_lines_repeated_records_and_framing_rejections() {
    let limits = Limits::bounded();
    let json = manifest("json");
    let records: Vec<_> = [
        "y_number_minus_zero.json",
        "y_structure_lonely_false.json",
        "y_number_minus_zero.json",
        "y_string_accepted_surrogate_pair.json",
    ]
    .iter()
    .map(|name| {
        read(
            &json
                .cases
                .iter()
                .find(|c| c.id == format!("JSONTestSuite/{name}"))
                .unwrap()
                .input,
        )
    })
    .collect();
    for newline in [b"\n".as_slice(), b"\r\n"] {
        for terminal in [false, true] {
            let mut stream = Vec::new();
            for (ordinal, record) in records.iter().enumerate() {
                if ordinal != 0 {
                    stream.extend_from_slice(newline);
                }
                stream.extend_from_slice(record);
            }
            if terminal {
                stream.extend_from_slice(newline);
            }
            let document = regen_formats::jsonl::Document::parse(&stream, &limits).unwrap();
            assert_eq!(document.source().as_bytes(), stream);
            assert_eq!(document.final_newline(), terminal);
            assert_eq!(document.records().len(), records.len());
            for (ordinal, record) in document.records().iter().enumerate() {
                assert_eq!(record.ordinal, ordinal as u64);
                assert_eq!(&stream[record.span.clone()], records[ordinal]);
                let expected_delimiter = if ordinal + 1 == records.len() && !terminal {
                    b"".as_slice()
                } else {
                    newline
                };
                assert_eq!(&stream[record.delimiter.clone()], expected_delimiter);
            }
            let normalized = document.serialize(terminal, &limits, &NeverCancel).unwrap();
            let normalized = regen_formats::jsonl::Document::parse(&normalized, &limits).unwrap();
            assert_eq!(normalized.records().len(), records.len());
            for (actual, expected) in normalized.records().iter().zip(&records) {
                assert!(
                    regen_formats::compare(
                        Profile::Json,
                        actual.document.source().as_bytes(),
                        expected,
                        &common::policy(),
                        &limits,
                        &NeverCancel
                    )
                    .unwrap()
                );
            }
        }
    }
    let invalid = read(
        &json
            .cases
            .iter()
            .find(|c| c.id == "JSONTestSuite/n_array_extra_comma.json")
            .unwrap()
            .input,
    );
    for invalid_record in [
        invalid,
        b"".to_vec(),
        b"\xef\xbb\xbfnull".to_vec(),
        b"[\n]".to_vec(),
    ] {
        let mut stream = records[0].clone();
        stream.push(b'\n');
        stream.extend_from_slice(&invalid_record);
        stream.push(b'\n');
        stream.extend_from_slice(&records[1]);
        assert_eq!(
            regen_formats::jsonl::Document::parse(&stream, &limits)
                .unwrap_err()
                .disposition,
            Disposition::InvalidInput,
            "malformed interior record must not be skipped"
        );
    }
    let ordered = [
        records[0].as_slice(),
        b"\n",
        records[1].as_slice(),
        b"\n",
        records[0].as_slice(),
    ]
    .concat();
    let reordered = [
        records[1].as_slice(),
        b"\n",
        records[0].as_slice(),
        b"\n",
        records[0].as_slice(),
    ]
    .concat();
    let dropped = [records[0].as_slice(), b"\n", records[1].as_slice()].concat();
    for changed in [reordered, dropped] {
        assert!(
            !regen_formats::compare(
                Profile::Jsonl,
                &ordered,
                &changed,
                &common::policy(),
                &limits,
                &NeverCancel
            )
            .unwrap()
        );
    }
}

#[cfg(feature = "frontmatter")]
#[test]
#[ignore = "upstream yaml and toml material is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn frontmatter_rejects_upstream_invalid_metadata_without_repair() {
    let limits = Limits::bounded();
    let yaml = manifest("yaml");
    let toml = manifest("toml");
    let invalid_yaml = read(
        &yaml
            .cases
            .iter()
            .find(|c| c.id == "yaml-test-suite/236B")
            .unwrap()
            .input,
    );
    let invalid_toml = read(
        &toml
            .cases
            .iter()
            .find(|c| c.id == "toml-test/invalid/array/double-comma-01.toml")
            .unwrap()
            .input,
    );
    for (profile, delimiter, metadata) in [
        (Profile::YamlFrontmatter, b"---".as_slice(), invalid_yaml),
        (Profile::TomlFrontmatter, b"+++".as_slice(), invalid_toml),
    ] {
        for newline in [b"\n".as_slice(), b"\r\n"] {
            let mut source = [delimiter, newline, &metadata].concat();
            if !source.ends_with(b"\n") {
                source.push(b'\n');
            }
            source.extend_from_slice(delimiter);
            source.extend_from_slice(newline);
            source.extend_from_slice(b"# Valid body\n");
            assert_eq!(
                regen_formats::render_markdown(profile, &source, &limits, &NeverCancel)
                    .unwrap_err()
                    .disposition,
                Disposition::InvalidInput
            );
        }
    }
}

#[cfg(all(feature = "yaml", feature = "toml"))]
#[test]
#[ignore = "upstream yaml and toml material is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn checked_conversion_composes_independent_upstream_oracles() {
    let limits = Limits::bounded();
    let yaml = manifest("yaml");
    // Independent upstream JSON values, including empty/escaped keys, explicit
    // core types and nested collections, drive both legs of the real conversion.
    for id in ["SYW4", "74H7", "57H4", "WZ62"] {
        let case = yaml
            .cases
            .iter()
            .find(|c| c.id == format!("yaml-test-suite/{id}"))
            .unwrap();
        let source = read(&case.input);
        let expected = read(case.source.typed_oracle.as_ref().unwrap());
        let document = regen_formats::yaml::Document::parse(&source, &limits).unwrap();
        let json = document.to_json_checked(&limits, &NeverCancel).unwrap();
        assert!(
            regen_formats::compare(
                Profile::Json,
                &json,
                &expected,
                &common::policy(),
                &limits,
                &NeverCancel
            )
            .unwrap()
        );
        let document = regen_formats::json::Document::parse(&json, &limits).unwrap();
        let toml =
            regen_formats::toml::from_json_checked(&document, &limits, &NeverCancel).unwrap();
        let document = regen_formats::toml::Document::parse(&toml, &limits).unwrap();
        let json = document.to_json_checked(&limits, &NeverCancel).unwrap();
        assert!(
            regen_formats::compare(
                Profile::Json,
                &json,
                &expected,
                &common::policy(),
                &limits,
                &NeverCancel
            )
            .unwrap()
        );
        assert_eq!(
            source,
            read(&case.input),
            "conversion must not mutate the retained source"
        );
    }
    let toml = manifest("toml");
    for (id, code) in [
        ("valid/datetime/local-date.toml", "toml_json_datetime"),
        ("valid/float/inf-and-nan.toml", "toml_json_nonfinite"),
    ] {
        let case = toml
            .cases
            .iter()
            .find(|c| c.id == format!("toml-test/{id}"))
            .unwrap();
        let source = read(&case.input);
        let document = regen_formats::toml::Document::parse(&source, &limits).unwrap();
        let error = document.to_json_checked(&limits, &NeverCancel).unwrap_err();
        assert_eq!(error.disposition, Disposition::Unsupported);
        assert_eq!(error.code, code);
        assert!(
            error.offset.is_some(),
            "unrepresentable conversion must identify source bytes"
        );
        assert_eq!(document.source().as_bytes(), source);
    }
}
