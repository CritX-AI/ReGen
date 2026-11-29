// SPDX-License-Identifier: Apache-2.0
use regen_assets::{native::NativeEngine, *};
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// The repository pins the esbuild and sass-spec material and does not carry it:
// `python3 scripts/materialize_upstream.py` writes it to `.regen-upstream/` (or
// `REGEN_UPSTREAM_DIR`). The two `*_pinned_*` tests need only that material;
// the native tests also need the explicit worker registrations.
fn upstream_root() -> PathBuf {
    std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    )
}

fn materialized(relative: &str) -> String {
    let root = upstream_root();
    std::fs::read_to_string(root.join(relative)).unwrap_or_else(|error| panic!(
        "{relative}: pinned upstream file is not materialized under {}: {error}; run python3 scripts/materialize_upstream.py",
        root.display()))
}

/// Each selected upstream `expectPrinted(t, "input", "output", ...)` statement,
/// read from its line of the pinned source file. These selected Go string
/// literals are also valid JSON strings. Source file, statement, input and
/// output are each bound by SHA-256; the repository keeps no copy of them.
fn esbuild_pairs() -> Vec<(serde_json::Value, String, String)> {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("upstream/esbuild-cases.json")).unwrap();
    let mut sources = BTreeMap::new();
    let mut pairs = Vec::new();
    for case in cases.as_array().unwrap() {
        let source = case["source"].as_str().unwrap();
        let text: &String = sources
            .entry(source.to_owned())
            .or_insert_with(|| materialized(&format!("esbuild/{source}")));
        assert_eq!(
            regen_core::sha256(text.as_bytes()),
            case["source_sha256"].as_str().unwrap(),
            "{source}"
        );
        let line = case["line"].as_u64().unwrap() as usize;
        let statement = text
            .split('\n')
            .nth(line - 1)
            .expect("pinned upstream source line")
            .trim();
        assert_eq!(
            regen_core::sha256(statement.as_bytes()),
            case["statement_sha256"].as_str().unwrap(),
            "{}",
            case["id"]
        );
        let arguments = statement
            .strip_prefix("expectPrinted(t, ")
            .and_then(|rest| rest.strip_suffix(')'))
            .expect("selected upstream expectPrinted statement");
        let arguments: Vec<String> = serde_json::from_str(&format!("[{arguments}]"))
            .expect("JSON-compatible Go string literals");
        assert!(arguments.len() >= 2, "{}", case["id"]);
        assert_eq!(
            regen_core::sha256(arguments[0].as_bytes()),
            case["input_sha256"].as_str().unwrap(),
            "{}",
            case["id"]
        );
        assert_eq!(
            regen_core::sha256(arguments[1].as_bytes()),
            case["expected_output_sha256"].as_str().unwrap(),
            "{}",
            case["id"]
        );
        pairs.push((case.clone(), arguments[0].clone(), arguments[1].clone()));
    }
    assert_eq!(pairs.len(), 24);
    assert_eq!(
        pairs
            .iter()
            .filter(|(case, _, _)| case["language"] == "css")
            .count(),
        12
    );
    assert_eq!(
        pairs
            .iter()
            .filter(|(case, _, _)| case["language"] == "javascript")
            .count(),
        12
    );
    pairs
}

/// The selected sass-spec HRX archives by short name, each verified against its pinned SHA-256.
fn sass_archives(manifest: &serde_json::Value) -> BTreeMap<String, String> {
    let archives: BTreeMap<_, _> = manifest["sass_archives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|archive| {
            let text = materialized(archive["materialized"].as_str().unwrap());
            assert_eq!(
                regen_core::sha256(text.as_bytes()),
                archive["sha256"].as_str().unwrap()
            );
            (archive["file"].as_str().unwrap().to_owned(), text)
        })
        .collect();
    assert_eq!(archives.len(), 3);
    archives
}

fn registration(variable: &str) -> regen_build::executable::Registration {
    let path = std::env::var_os(variable)
        .expect("explicit genuine instrumented worker registration required; no PATH discovery");
    regen_build::executable::Registration::from_json(
        &std::fs::read(path).expect("read explicit registration"),
        &Limits::bounded(),
    )
    .expect("ordinary closed native registration")
}

fn engine(sass: bool) -> NativeEngine {
    let mut registrations = Vec::new();
    if sass {
        registrations.push(registration("REGEN_ASSETS_SASS_REGISTRATION"));
    }
    registrations.push(registration("REGEN_ASSETS_ESBUILD_REGISTRATION"));
    let identity = regen_core::sha256(&serde_json::to_vec(&registrations).unwrap());
    NativeEngine::new(
        if sass { Language::Scss } else { Language::Css },
        registrations,
        &identity,
    )
    .expect("exact ordered ordinary worker closure")
}

fn evaluate(
    engine: &NativeEngine,
    language: Language,
    mode: &str,
    path: &str,
    source: &str,
) -> NativeResult {
    let limits = Limits::bounded();
    let mut session = engine
        .start(&limits, &NeverCancel)
        .expect("real invocation-owned native closure");
    session
        .evaluate(&NativeRequest {
            format: "regen.asset-native/1",
            language,
            mode,
            path,
            source,
            transform: true,
            minify: false,
            maximum_units: 100000,
            resources: &[],
        })
        .unwrap_or_else(|error| {
            let evidence = session
                .evidence(limits.memory_bytes / 8, &NeverCancel)
                .expect("retained native failure evidence");
            panic!(
                "{error:?}; native evidence: {}",
                String::from_utf8_lossy(&evidence)
            );
        })
}

#[test]
#[ignore = "upstream suite esbuild is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn esbuild_pinned_statements_decode_to_bound_pairs() {
    // Every selected statement is present at its pinned line and decodes to its bound input/output.
    assert_eq!(esbuild_pairs().len(), 24);
}

#[test]
#[ignore = "requires explicit genuine instrumented esbuild ordinary registration and the pinned upstream suite esbuild: python3 scripts/materialize_upstream.py"]
fn esbuild_upstream_expanded_parser_printer_pairs() {
    let engine = engine(false);
    for (case, input, expected_output) in &esbuild_pairs() {
        let language = match case["language"].as_str().unwrap() {
            "css" => Language::Css,
            "javascript" => Language::Javascript,
            other => panic!("unselected fixture language {other}"),
        };
        assert_eq!(case["minify"], false);
        assert_eq!(case["expected_disposition"], "completed");
        eprintln!("upstream esbuild case: {}", case["id"]);
        let result = evaluate(
            &engine,
            language,
            case["mode"].as_str().unwrap(),
            "input",
            input,
        );
        assert_eq!(
            result.disposition,
            Disposition::Completed,
            "{}: {:?}",
            case["id"],
            result.diagnostics
        );
        assert_eq!(result.output, expected_output.as_str(), "{}", case["id"]);
    }
}

// The selected HRX archives use the fixed <===> boundary, file entries and
// archive comments only. This reads fixture containers, never Sass syntax.
// HRX removes one separator LF before a following boundary, not at archive EOF.
fn hrx_members(archive: &str) -> BTreeMap<&str, &str> {
    assert!(archive.starts_with("<===> "));
    let mut chunks = archive.split("<===>").skip(1).peekable();
    let mut members = BTreeMap::new();
    while let Some(chunk) = chunks.next() {
        let Some(file) = chunk.strip_prefix(' ') else {
            continue;
        };
        let (path, body) = file.split_once('\n').expect("HRX member header");
        let body = if chunks.peek().is_some() {
            body.strip_suffix('\n').expect("HRX separator LF")
        } else {
            body
        };
        assert!(members.insert(path, body).is_none(), "duplicate HRX member");
    }
    members
}

#[test]
#[ignore = "upstream suite sass-spec is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn sass_spec_pinned_archives_hold_every_selected_member() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("upstream/manifest.json")).unwrap();
    let archives = sass_archives(&manifest);
    let cases = manifest["sass_cases"].as_array().unwrap();
    assert_eq!(cases.len(), 11);
    for case in cases {
        let archive_name = case["archive"].as_str().unwrap();
        let members = hrx_members(&archives[archive_name]);
        let (prefix, syntax) = (
            case["prefix"].as_str().unwrap(),
            case["language"].as_str().unwrap(),
        );
        let oracle = if case["expected_disposition"] == "completed" {
            "output.css"
        } else {
            "error"
        };
        for member in [
            format!("{prefix}/input.{syntax}"),
            format!("{prefix}/{oracle}"),
        ] {
            assert!(
                members.contains_key(member.as_str()),
                "{archive_name}: selected member {member} is not in the pinned archive"
            );
        }
    }
}

#[test]
#[ignore = "requires explicit full VM/JIT instrumented Dart Sass and esbuild ordinary registrations and the pinned upstream suite sass-spec: python3 scripts/materialize_upstream.py"]
fn sass_spec_selected_members_through_native_provider() {
    let engine = engine(true);
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("upstream/manifest.json")).unwrap();
    let archives = sass_archives(&manifest);
    let cases = manifest["sass_cases"].as_array().unwrap();
    assert_eq!(cases.len(), 11);
    for case in cases {
        let archive_name = case["archive"].as_str().unwrap();
        let members = hrx_members(&archives[archive_name]);
        let prefix = case["prefix"].as_str().unwrap();
        let syntax = case["language"].as_str().unwrap();
        let language = match syntax {
            "scss" => Language::Scss,
            "sass" => Language::Sass,
            other => panic!("unselected syntax {other}"),
        };
        let member = format!("{prefix}/input.{syntax}");
        eprintln!("upstream Sass case: {archive_name}:{prefix}");
        let result = evaluate(
            &engine,
            language,
            "stylesheet",
            &format!("input.{syntax}"),
            members[member.as_str()],
        );
        match case["expected_disposition"].as_str().unwrap() {
            "completed" => {
                assert_eq!(
                    result.disposition,
                    Disposition::Completed,
                    "{archive_name}:{prefix}: {:?}",
                    result.diagnostics
                );
                let expected = members[format!("{prefix}/output.css").as_str()];
                // sass-spec is a CLI/file oracle; the existing string API omits
                // exactly the writer's terminal LF. Do not normalize other bytes.
                let expected = expected.strip_suffix('\n').unwrap_or(expected);
                assert_eq!(result.output, expected, "{archive_name}:{prefix}");
            }
            "invalid_input" => {
                assert!(members.contains_key(format!("{prefix}/error").as_str()));
                assert_eq!(
                    result.disposition,
                    Disposition::InvalidInput,
                    "{archive_name}:{prefix}"
                );
            }
            other => panic!("unselected expected disposition {other}"),
        }
    }
}
