// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "html")]

use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::Profile;
use regen_render::html::{self, Comparison, HtmlDocument, ParsePolicy};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
};

#[derive(Deserialize)]
struct Binding {
    path: String,
    bytes: usize,
    sha256: String,
}
#[derive(Deserialize)]
struct Source {
    upstream_expectation: String,
}
#[derive(Deserialize)]
struct Case {
    id: String,
    profile: String,
    input: Binding,
    oracle: Binding,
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

/// Materialized upstream files; the repository pins them and does not carry them.
fn upstream_root() -> PathBuf {
    std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    )
}

fn read_bound(binding: &Binding) -> Result<Vec<u8>, String> {
    if !Path::new(&binding.path)
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(format!("nonportable fixture path {}", binding.path));
    }
    let root = upstream_root();
    let bytes = std::fs::read(root.join(&binding.path)).map_err(|error| format!(
        "{}: pinned upstream file is not materialized under {}: {error}; run python3 scripts/materialize_upstream.py",
        binding.path, root.display()))?;
    if bytes.len() != binding.bytes || regen_core::sha256(&bytes) != binding.sha256 {
        return Err(format!(
            "{}: independent fixture length/digest mismatch",
            binding.path
        ));
    }
    Ok(bytes)
}

fn relation() -> Comparison {
    Comparison {
        comments: true,
        whitespace: true,
        attribute_order: false,
    }
}

fn matches_oracle(
    actual: &[u8],
    expected: &HtmlDocument<'_>,
    limits: &Limits,
) -> Result<(), String> {
    let parsed = html::parse(
        actual,
        "commonmark-actual-html",
        &ParsePolicy::document_recovery(),
        limits,
        &NeverCancel,
    )
    .map_err(|error| format!("actual HTML parse: {error:?}"))?;
    if html::compare(&parsed, expected, &relation()) {
        Ok(())
    } else {
        Err(
            "normalized HTML trees differ (text, comments, whitespace, attributes or structure)"
                .into(),
        )
    }
}

#[cfg(feature = "html-convert")]
fn inverse_case(
    input: &[u8],
    expected: &HtmlDocument<'_>,
    limits: &Limits,
) -> Result<&'static str, String> {
    use regen_formats::html_conversion::Reader;
    let html = html::conversion::READER
        .render(input, limits, &NeverCancel)
        .map_err(|error| error.message)?;
    matches_oracle(&html, expected, limits)?;
    match html::conversion::READER.markdown(&html, limits, &NeverCancel) {
        Ok(back) => {
            let rendered =
                regen_formats::render_markdown(Profile::CommonMark, &back, limits, &NeverCancel)
                    .map_err(|error| error.message)?;
            matches_oracle(&rendered, expected, limits)?;
            if regen_formats::measure::laws::values_equal(
                Profile::CommonMark,
                input,
                &back,
                limits,
                &NeverCancel,
            )
            .map_err(|e| e.message)?
            {
                Ok("restored")
            } else {
                let original = regen_formats::markdown::Document::parse(
                    input,
                    regen_formats::markdown::Frontmatter::None,
                    limits,
                )
                .map_err(|e| e.message)?;
                let first = html
                    .iter()
                    .zip(&rendered)
                    .position(|(a, b)| a != b)
                    .unwrap_or(html.len().min(rendered.len()));
                let mut raw_difference = false;
                original
                    .render_observed(limits, &NeverCancel, |event, span| {
                        if matches!(
                            event.event,
                            pulldown_cmark::Event::Html(_) | pulldown_cmark::Event::InlineHtml(_)
                        ) && (span.start..=span.end).contains(&first)
                        {
                            raw_difference = true;
                        }
                    })
                    .map_err(|e| e.message)?;
                if raw_difference {
                    Ok("raw spelling")
                } else {
                    Err(format!(
                        "renderings diverged at {first} outside a raw HTML interval"
                    ))
                }
            }
        }
        Err(error) if error.code.starts_with("html_markdown_") => Ok(error.code),
        Err(error) => Err(error.message),
    }
}

#[test]
#[ignore = "upstream suite commonmark is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn commonmark_0312_all_652_source_and_normalized_renderings() {
    // The case manifest, digests, license and source pin stay in their one
    // existing place; the source/oracle bytes come from the materialization.
    // No duplicate fixture copies or quote rewrites.
    let manifest: Manifest = serde_json::from_str(include_str!(
        "../../regen-formats/tests/upstream/commonmark/cases.json"
    ))
    .unwrap();
    assert_eq!(manifest.format, "regen.case-manifest/1");
    assert_eq!(manifest.case_matching.upstream_cases, 652);
    assert_eq!(manifest.case_matching.selected_cases, 652);
    assert!(manifest.case_matching.not_selected.is_empty());
    assert_eq!(manifest.cases.len(), 652);
    let ids: BTreeSet<_> = manifest.cases.iter().map(|case| &case.id).collect();
    assert_eq!(ids.len(), 652, "duplicate CommonMark case");
    let limits = Limits::bounded();
    let mut failures = Vec::new();
    #[cfg(feature = "html-convert")]
    let mut inverse_counts = std::collections::BTreeMap::new();
    for case in &manifest.cases {
        assert_eq!(case.profile, Profile::CommonMark.id());
        assert_eq!(case.expected_disposition, "completed");
        assert_eq!(case.source.upstream_expectation, "accept");
        let bindings = read_bound(&case.input)
            .and_then(|input| read_bound(&case.oracle).map(|oracle| (input, oracle)));
        let (input, oracle) = match bindings {
            Ok(bytes) => bytes,
            Err(error) => {
                failures.push(format!("{}: {error}", case.id));
                continue;
            }
        };
        let expected = match html::parse(
            &oracle,
            "commonmark-official-expected-html",
            &ParsePolicy::document_recovery(),
            &limits,
            &NeverCancel,
        ) {
            Ok(expected) => expected,
            Err(error) => {
                failures.push(format!(
                    "{}: official oracle HTML parse: {error:?}",
                    case.id
                ));
                continue;
            }
        };
        let source_result =
            regen_formats::render_markdown(Profile::CommonMark, &input, &limits, &NeverCancel)
                .map_err(|error| format!("Markdown render: {error:?}"))
                .and_then(|actual| matches_oracle(&actual, &expected, &limits));
        #[cfg(feature = "html-convert")]
        match inverse_case(&input, &expected, &limits) {
            Ok(class) => *inverse_counts.entry(class).or_insert(0_usize) += 1,
            Err(error) => failures.push(format!("{} conversion: {error}", case.id)),
        }
        if let Err(error) = source_result {
            failures.push(format!("{} source: {error}", case.id));
        }
        let normalized_result = regen_formats::serialize(
            Profile::CommonMark,
            &input,
            &limits,
            &NeverCancel,
            input.ends_with(b"\n"),
        )
        .map_err(|error| format!("Markdown normalization: {error:?}"))
        .and_then(|normalized| {
            regen_formats::render_markdown(Profile::CommonMark, &normalized, &limits, &NeverCancel)
                .map_err(|error| format!("normalized Markdown render: {error:?}"))
        })
        .and_then(|actual| matches_oracle(&actual, &expected, &limits));
        if let Err(error) = normalized_result {
            failures.push(format!("{} normalized: {error}", case.id));
        }
    }
    #[cfg(feature = "html-convert")]
    {
        eprintln!("CommonMark inverse: {inverse_counts:?}");
        assert_eq!(inverse_counts.values().sum::<usize>(), 652);
        assert_eq!(inverse_counts.get("restored"), Some(&533));
        assert_eq!(inverse_counts.get("raw spelling").copied().unwrap_or(0), 0);
        for (code, expected) in [
            ("html_markdown_relation", 49),
            ("html_markdown_recovery", 40),
            ("html_markdown_element", 16),
            ("html_markdown_attribute", 7),
            ("html_markdown_node", 6),
            ("html_markdown_wrapper", 1),
        ] {
            assert_eq!(inverse_counts.get(code), Some(&expected), "{code}");
        }
    }
    eprintln!(
        "CommonMark 0.31.2: 652/652 cases; source and normalized renderings; 0 exclusions; {} mismatches",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn commonmark_html_relation_retains_content_and_structure() {
    let limits = Limits::bounded();
    let policy = ParsePolicy::document_recovery();
    let expected = html::parse(
        b"<p title='one'>\"text\"</p><!--keep-->",
        "relation-oracle",
        &policy,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let alternate_spelling = html::parse(
        b"<p title=\"one\">&quot;text&quot;</p><!--keep-->",
        "relation-entity-spelling",
        &policy,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    assert!(html::compare(&alternate_spelling, &expected, &relation()));
    for changed in [
        b"<p title='one'>wrong</p><!--keep-->".as_slice(),
        b"<p title='two'>\"text\"</p><!--keep-->",
        b"<div title='one'>\"text\"</div><!--keep-->",
        b"<p title='one'> \"text\"</p><!--keep-->",
        b"<p title='one'>\"text\"</p>",
    ] {
        let changed =
            html::parse(changed, "relation-negative", &policy, &limits, &NeverCancel).unwrap();
        assert!(!html::compare(&changed, &expected, &relation()));
    }
}
