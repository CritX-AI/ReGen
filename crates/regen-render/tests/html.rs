// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "html")]
#![expect(
    clippy::unwrap_used,
    reason = "fixture setup and assertion failures are intentionally infallible"
)]
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits, Universe},
};
use regen_render::html::{
    self, Comparison, DomNode, Fragment, InlineLanguages, MinifyPolicy, NodeValue, ParsePolicy,
    Recovery,
};
fn parse(bytes: &[u8]) -> html::HtmlDocument<'_> {
    html::parse(
        bytes,
        "html-original",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap()
}
fn elements<'a>(node: &'a DomNode, out: &mut Vec<(&'a str, &'a str)>) {
    if let NodeValue::Element {
        namespace, local, ..
    } = &node.value
    {
        out.push((namespace, local));
    }
    for child in &node.children {
        elements(child, out);
    }
    if let Some(template) = &node.template {
        elements(template, out);
    }
}
#[test]
fn normalized_tree_and_original_lexemes_are_separate() {
    let source = b"<!DOCTYPE html><html><head><title>a&amp;b</title></head><body><table>foster<tr><td>A</table><b><i>x</b>y</i><svg><foreignObject><p>HTML</p></foreignObject></svg><math><mi>x</mi></math><template><em>inert</em></template><!-- original --><input A='1' a=2 disabled></body></html>";
    let document = parse(source);
    assert_eq!(document.serialize(), source);
    let mut names = Vec::new();
    elements(document.tree(), &mut names);
    assert!(names.iter().any(|(_, local)| *local == "tbody"));
    assert!(names.contains(&("http://www.w3.org/2000/svg", "svg")));
    assert!(names.contains(&("http://www.w3.org/1998/Math/MathML", "math")));
    assert!(names.iter().any(|(_, local)| *local == "em"));
    assert!(document.attributes.iter().any(|attr| attr.duplicate));
    assert!(!document.transitions.is_empty());
    assert!(document.tokens.iter().any(|token| token.kind == "comment"));
    assert!(
        document
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("Duplicate"))
            || document.attributes.iter().any(|attr| attr.duplicate)
    );
    let mut leaves = Vec::new();
    let mut normalized = false;
    html::source_units(
        source,
        "html-original",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
        |unit| {
            if *unit.universe == Universe::LexicalTrivia {
                let span = unit.span.unwrap();
                leaves.push((span.start, span.end));
            }
            if *unit.universe == Universe::TypedValues && unit.span.is_none() {
                normalized = true;
            }
            Ok(())
        },
    )
    .unwrap();
    leaves.sort();
    let mut cursor = 0;
    for (start, end) in leaves {
        assert_eq!(start, cursor);
        assert!(end > start);
        cursor = end;
    }
    assert_eq!(cursor, source.len() as u64);
    assert!(normalized);
}
#[test]
fn strict_recovery_fragment_and_foreign_contexts_are_explicit() {
    let strict = ParsePolicy {
        recovery: Recovery::Strict,
        fragment: None,
        scripting: false,
    };
    assert!(
        html::parse(
            b"<p><b>x</p>",
            "strict",
            &strict,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
    assert!(
        html::parse(
            b"<!doctype html><html><head><title>x</title></head><body><p>x</p></body></html>",
            "strict",
            &strict,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_ok()
    );
    for (namespace, local, source, expected) in [
        (
            "http://www.w3.org/1999/xhtml",
            "table",
            b"<tr><td>x".as_slice(),
            "tbody",
        ),
        (
            "http://www.w3.org/1999/xhtml",
            "textarea",
            b"a&lt;b",
            "html",
        ),
        ("http://www.w3.org/2000/svg", "svg", b"<circle/>", "circle"),
    ] {
        let policy = ParsePolicy {
            recovery: Recovery::DeclaredRecovery,
            fragment: Some(Fragment {
                namespace: namespace.into(),
                local: local.into(),
                attributes: Vec::new(),
                scripting: false,
                form_ancestor: false,
            }),
            scripting: false,
        };
        let document = html::parse(
            source,
            "fragment",
            &policy,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        let mut names = Vec::new();
        elements(document.tree(), &mut names);
        assert!(names.iter().any(|(_, local)| *local == expected), "{local}");
        assert_eq!(document.serialize(), source);
    }
    assert!(
        html::parse(
            &[0xff],
            "bad-utf8",
            &ParsePolicy::document_recovery(),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
}
#[test]
fn declared_minification_preserves_raw_pre_and_inline_languages_exactly() {
    let source = b"<!doctype html><pre> a\n  b </pre><script>let x = '<!-- keep -->';\n</script><style>p { color: red; }\n</style><p>a<!-- remove -->b</p><ul><li>A</li><li>B</li></ul>\n  <div>x</div>";
    let document = parse(source);
    let policy = MinifyPolicy {
        remove_comments: true,
        remove_optional_end_tags: true,
        normalize_interelement_whitespace: true,
        inline_languages: InlineLanguages::Untouched,
    };
    let result = html::minify(
        &document,
        &ParsePolicy::document_recovery(),
        &policy,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    for protected in [
        b"<pre> a\n  b </pre>".as_slice(),
        b"<script>let x = '<!-- keep -->';\n</script>",
        b"<style>p { color: red; }\n</style>",
    ] {
        assert!(
            result
                .bytes
                .windows(protected.len())
                .any(|bytes| bytes == protected)
        );
    }
    let expected = parse(b"<!doctype html><pre> a\n  b </pre><script>let x = '<!-- keep -->';\n</script><style>p { color: red; }\n</style><p>ab</p><ul><li>A</li><li>B</li></ul> <div>x</div>");
    assert!(html::compare(
        &expected,
        &parse(&result.bytes),
        &Comparison {
            comments: false,
            whitespace: false,
            attribute_order: true
        }
    ));
    assert!(
        result
            .losses
            .iter()
            .any(|loss| loss.reason == "removed_comment")
    );
    assert!(
        result
            .losses
            .iter()
            .any(|loss| loss.reason == "removed_optional_end_tag")
    );
    assert!(
        result
            .losses
            .iter()
            .any(|loss| loss.reason == "normalized_interelement_whitespace")
    );
    for loss in &result.losses {
        assert_eq!(loss.source.artifact_id, "html-original");
        assert_eq!(loss.source.sha256, regen_core::sha256(source));
        assert!(loss.source.start < loss.source.end && loss.source.end <= source.len());
    }
    assert_eq!(document.serialize(), source);
    let conservative = MinifyPolicy {
        remove_comments: false,
        remove_optional_end_tags: false,
        normalize_interelement_whitespace: false,
        inline_languages: InlineLanguages::Untouched,
    };
    assert_eq!(
        html::minify(
            &document,
            &ParsePolicy::document_recovery(),
            &conservative,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
        .bytes,
        source
    );
}
#[test]
fn independent_tree_relation_challenges_wrong_text_attribute_and_raw_whitespace() {
    let relation = Comparison {
        comments: false,
        whitespace: false,
        attribute_order: false,
    };
    assert!(html::compare(
        &parse(b"<p a=1 b=2>a<!-- split -->b</p>"),
        &parse(b"<p b=2 a=1>ab</p>"),
        &relation
    ));
    assert!(!html::compare(
        &parse(b"<p>a</p>"),
        &parse(b"<p>b</p>"),
        &relation
    ));
    assert!(!html::compare(
        &parse(b"<p a=1>x</p>"),
        &parse(b"<p a=2>x</p>"),
        &relation
    ));
    assert!(!html::compare(
        &parse(b"<pre> a  b </pre>"),
        &parse(b"<pre>a b</pre>"),
        &relation
    ));
    let significant = Comparison {
        comments: true,
        whitespace: true,
        attribute_order: true,
    };
    assert!(!html::compare(
        &parse(b"<p>a<!-- x -->b</p>"),
        &parse(b"<p>ab</p>"),
        &significant
    ));
}

#[test]
fn empty_html_has_owned_original_roots_and_a_zero_width_lexical_unit() {
    let mut roots = Vec::new();
    let mut leaves = Vec::new();
    html::source_units(
        b"",
        "empty",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
        |unit| {
            if unit.path.is_empty() {
                roots.push((*unit.universe, unit.span.map(|span| (span.start, span.end))));
            }
            if *unit.universe == Universe::LexicalTrivia {
                leaves.push(unit.span.map(|span| (span.start, span.end)));
            }
            Ok(())
        },
    )
    .unwrap();
    assert!(roots.contains(&(Universe::Syntax, Some((0, 0)))));
    assert!(roots.contains(&(Universe::TypedValues, Some((0, 0)))));
    assert_eq!(leaves, [Some((0, 0))]);
}

#[test]
fn native_transition_offsets_remain_utf8_scalar_boundaries() {
    let source = format!("<!doctype html><p>{}</p>", "é🙂漢".repeat(2048));
    let document = parse(source.as_bytes());
    assert_eq!(document.serialize(), source.as_bytes());
    assert!(!document.transitions.is_empty());
    for transition in document.transitions {
        assert!(source.is_char_boundary(transition.offset));
    }
}

#[test]
fn arbitrary_html_observation_text_has_lossless_control_encoding() {
    let value = serde_json::to_value(NodeValue::Text {
        text: "a\0b".into(),
    })
    .unwrap();
    assert_eq!(
        value["text"],
        serde_json::json!({"encoding":"utf8_hex","bytes":"610062"})
    );
    let value = serde_json::to_value(NodeValue::Element {
        namespace: "html".into(),
        local: "p".into(),
        attributes: vec![("".into(), "title".into(), "a\0b".into())],
    })
    .unwrap();
    assert_eq!(
        value["attributes"][0][2],
        serde_json::json!({"encoding":"utf8_hex","bytes":"610062"})
    );
}

#[test]
fn source_ranges_stay_within_input_in_document_and_fragment_context()
-> Result<(), Box<dyn std::error::Error>> {
    let bytes = b"<p title='x'>before</p><style>a{color:red}</style><p>after</p>";
    let mut policy = ParsePolicy::document_recovery();
    for fragment in [
        None,
        Some(Fragment {
            namespace: "http://www.w3.org/1999/xhtml".into(),
            local: "body".into(),
            attributes: Vec::new(),
            scripting: false,
            form_ancestor: false,
        }),
    ] {
        policy.fragment = fragment;
        let read = || html::parse(bytes, "ranges", &policy, &Limits::bounded(), &NeverCancel);
        let document = read()?;
        assert_eq!(document.serialize(), bytes);
        let mut nodes = vec![document.tree()];
        while let Some(node) = nodes.pop() {
            assert!(
                node.source
                    .as_ref()
                    .is_none_or(|s| s.start <= s.end && s.end <= bytes.len())
            );
            nodes.extend(&node.children);
            nodes.extend(node.template.as_deref());
        }
        for span in document
            .tokens
            .iter()
            .map(|t| &t.span)
            .chain(document.attributes.iter().map(|a| &a.span))
            .chain(document.diagnostics.iter().map(|d| &d.observed_interval))
        {
            assert!(span.start <= span.end && span.end <= bytes.len());
        }
        assert!(document.transitions.iter().all(|t| t.offset <= bytes.len()));
        let ranges = document.insertion_forbidden_ranges();
        assert!(
            ranges
                .iter()
                .all(|r| r.start <= r.end && r.end <= bytes.len())
        );
        assert!(
            ranges
                .iter()
                .any(|r| bytes.get(r.clone()) == Some(b"a{color:red}"))
        );
        assert_eq!(
            serde_json::to_value(document.tree())?,
            serde_json::to_value(read()?.tree())?
        );
    }
    Ok(())
}

fn reader_outcome<T>(result: regen_core::Result<T>) -> String {
    match result {
        Ok(_) => "accepted".into(),
        Err(error) => format!("{:?}: {}", error.disposition, error.message),
    }
}

#[test]
fn reader_entries_agree_on_retained_depth_fixtures() {
    for (name, fixture) in [
        (
            "retained-depth-table",
            &include_bytes!("fixtures/html/reader-agreement-depth.bin")[..],
        ),
        (
            "retained-depth-frameset",
            &include_bytes!("fixtures/html/reader-agreement-frameset.bin")[..],
        ),
    ] {
        let (header, source) = fixture.split_at(4);
        let &[selector, depth, _, _] = header else {
            unreachable!("fixture header length")
        };
        let fragment = (selector & 1 != 0).then(|| Fragment {
            namespace: "http://www.w3.org/1999/xhtml".into(),
            local: "body".into(),
            attributes: Vec::new(),
            scripting: false,
            form_ancestor: false,
        });
        let policy = ParsePolicy {
            fragment,
            ..ParsePolicy::document_recovery()
        };
        let mut limits = Limits::bounded();
        limits.depth = 2 + u64::from(depth % 15);
        let expected = reader_outcome(html::parse(source, name, &policy, &limits, &NeverCancel));
        for (entry, outcome) in [
            (
                "validate",
                reader_outcome(html::validate(source, name, &policy, &limits, &NeverCancel)),
            ),
            (
                "fragment_identifiers",
                reader_outcome(html::fragment_identifiers(
                    source,
                    name,
                    &policy,
                    &limits,
                    &NeverCancel,
                )),
            ),
        ] {
            assert_eq!(outcome, expected, "{name} {entry}");
        }
    }
}

#[test]
fn selectedcontent_products_respect_native_depth_limit() {
    let inputs = [
        format!(
            "<select>{}<selectedcontent></selectedcontent>{}<option>{}{}</option>",
            "<div>".repeat(58),
            "</div>".repeat(58),
            "<div>".repeat(60),
            "</div>".repeat(60)
        ),
        format!(
            "<select><selectedcontent><b><div><option></option>{}</b>",
            "<span>".repeat(63)
        ),
        format!(
            "<select><selectedcontent><object><b><div><option></option>{}</b>",
            "<span>".repeat(63)
        ),
    ];
    let expected = "LimitExceeded: HTML native tree depth";
    for (input_index, input) in inputs.iter().enumerate() {
        for (context, fragment) in [
            ("document", None),
            (
                "body fragment",
                Some(Fragment {
                    namespace: "http://www.w3.org/1999/xhtml".into(),
                    local: "body".into(),
                    attributes: Vec::new(),
                    scripting: false,
                    form_ancestor: false,
                }),
            ),
        ] {
            let policy = ParsePolicy {
                fragment,
                ..ParsePolicy::document_recovery()
            };
            let outcomes = [
                (
                    "parse",
                    reader_outcome(html::parse(
                        input.as_bytes(),
                        "selectedcontent-depth",
                        &policy,
                        &Limits::bounded(),
                        &NeverCancel,
                    )),
                ),
                (
                    "validate",
                    reader_outcome(html::validate(
                        input.as_bytes(),
                        "selectedcontent-depth",
                        &policy,
                        &Limits::bounded(),
                        &NeverCancel,
                    )),
                ),
                (
                    "fragment_identifiers",
                    reader_outcome(html::fragment_identifiers(
                        input.as_bytes(),
                        "selectedcontent-depth",
                        &policy,
                        &Limits::bounded(),
                        &NeverCancel,
                    )),
                ),
            ];
            for (entry, outcome) in outcomes {
                eprintln!("input {} {context} {entry}: {outcome}", input_index + 1);
                assert_eq!(
                    outcome,
                    expected,
                    "input {} {context} {entry}",
                    input_index + 1
                );
            }
        }
    }
}

const PRODUCT_WORKER_STACK: usize = 2 * 1024 * 1024;

fn assert_depth_refusal<T: std::fmt::Debug>(result: regen_core::Result<T>, entry: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded, "{entry}");
    assert_eq!(error.message, "HTML native tree depth", "{entry}");
}

#[test]
fn nested_template_depth_child() {
    let Ok(depth) = std::env::var("REGEN_HTML_TEMPLATE_DEPTH") else {
        return;
    };
    let depth: usize = depth.parse().unwrap();
    std::thread::Builder::new()
        .stack_size(PRODUCT_WORKER_STACK)
        .spawn(move || {
            let source = format!(
                "{}{}",
                "<template>".repeat(depth),
                "</template>".repeat(depth)
            );
            let policy = ParsePolicy::document_recovery();
            let limits = Limits::bounded();
            assert_depth_refusal(
                html::parse(
                    source.as_bytes(),
                    "nested-templates",
                    &policy,
                    &limits,
                    &NeverCancel,
                ),
                "parse",
            );
            assert_depth_refusal(
                html::validate(
                    source.as_bytes(),
                    "nested-templates",
                    &policy,
                    &limits,
                    &NeverCancel,
                ),
                "validate",
            );
            assert_depth_refusal(
                html::fragment_identifiers(
                    source.as_bytes(),
                    "nested-templates",
                    &policy,
                    &limits,
                    &NeverCancel,
                ),
                "fragment_identifiers",
            );
        })
        .unwrap()
        .join()
        .unwrap();
    println!("REGEN_HTML_TEMPLATE_DEPTH_ASSERTIONS_OK");
}

#[test]
fn nested_templates_respect_native_depth_limit() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "nested_template_depth_child", "--nocapture"])
        .env("REGEN_HTML_TEMPLATE_DEPTH", "50000")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "nested-template child failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("REGEN_HTML_TEMPLATE_DEPTH_ASSERTIONS_OK"),
        "nested-template child did not report completed assertions\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn admitted_depth_builds_and_drops_on_the_product_worker_stack() {
    std::thread::Builder::new()
        .stack_size(PRODUCT_WORKER_STACK)
        .spawn(|| {
            let source = format!(
                "<!doctype html>{}{}",
                "<div>".repeat(62),
                "</div>".repeat(62)
            );
            let policy = ParsePolicy::document_recovery();
            let limits = Limits::bounded();
            let document = html::parse(
                source.as_bytes(),
                "admitted-depth",
                &policy,
                &limits,
                &NeverCancel,
            )
            .unwrap();
            let mut pending = vec![(document.tree(), 0u64)];
            let mut maximum = 0;
            while let Some((node, depth)) = pending.pop() {
                maximum = maximum.max(depth);
                pending.extend(node.children.iter().map(|child| (child, depth + 1)));
                pending.extend(node.template.as_deref().map(|child| (child, depth + 1)));
            }
            assert_eq!(maximum, limits.depth);
            html::validate(
                source.as_bytes(),
                "admitted-depth",
                &policy,
                &limits,
                &NeverCancel,
            )
            .unwrap();
            html::fragment_identifiers(
                source.as_bytes(),
                "admitted-depth",
                &policy,
                &limits,
                &NeverCancel,
            )
            .unwrap();
            drop(document);
        })
        .unwrap()
        .join()
        .unwrap();
}

fn assert_diagnostic_refusal(bytes: &[u8], artifact: &str, diagnostics: [u64; 2]) {
    for (fragment, diagnostics) in [
        (
            Some(Fragment {
                namespace: "http://www.w3.org/1999/xhtml".into(),
                local: "body".into(),
                attributes: Vec::new(),
                scripting: false,
                form_ancestor: false,
            }),
            diagnostics[0],
        ),
        (None, diagnostics[1]),
    ] {
        let policy = ParsePolicy {
            fragment,
            ..ParsePolicy::document_recovery()
        };
        let mut limits = Limits::bounded();
        limits.diagnostics = diagnostics;
        for (entry, outcome) in [
            (
                "parse",
                reader_outcome(html::parse(bytes, artifact, &policy, &limits, &NeverCancel)),
            ),
            (
                "validate",
                reader_outcome(html::validate(
                    bytes,
                    artifact,
                    &policy,
                    &limits,
                    &NeverCancel,
                )),
            ),
            (
                "fragment_identifiers",
                reader_outcome(html::fragment_identifiers(
                    bytes,
                    artifact,
                    &policy,
                    &limits,
                    &NeverCancel,
                )),
            ),
        ] {
            assert_eq!(outcome, "LimitExceeded: HTML diagnostics", "{entry}");
        }
    }
}

#[test]
fn stored_bounded_input_has_a_typed_refusal() {
    assert_diagnostic_refusal(
        include_bytes!("fixtures/html/bounded-reader-input.html"),
        "bounded-reader-input",
        [Limits::bounded().diagnostics; 2],
    );
}

#[test]
fn diagnostic_refusal_stops_anchor_formatting_recovery() {
    // A refused element creation stops before another adoption-agency step can
    // interpret its substitute handle as an element identity.
    assert_diagnostic_refusal(
        b"<!DOCTYPE html><a><div><a>",
        "anchor-diagnostic-refusal",
        [1; 2],
    );
}

#[test]
fn diagnostic_refusal_stops_end_of_input_drainage() {
    // The unmatched end tag supplies the preceding diagnostics in each
    // context; the unterminated named reference crosses the selected limit.
    assert_diagnostic_refusal(
        b"<!DOCTYPE html></x>&noti",
        "reference-diagnostic-refusal",
        [2, 1],
    );
}

#[test]
fn table_anchor_diagnostic_refusal_stops_foster_formatting_recovery() {
    assert_diagnostic_refusal(
        b"<table><a><p><a>",
        "table-anchor-diagnostic-refusal",
        [3, 4],
    );
}

#[cfg(feature = "tera")]
mod page_bounds {
    use super::*;
    use regen_core::Cancellation;
    use std::cell::Cell;

    const PAGE: &[u8] =
        b"<!doctype html><main><p title='1234' title='dupe'>abc def ghi &amp; more</p></main>";

    fn page<'a>(
        source: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> regen_core::Result<html::HtmlDocument<'a>> {
        html::page_parse(source, "rendered", limits, cancel)
    }

    fn refusal(
        result: regen_core::Result<html::HtmlDocument<'_>>,
    ) -> regen_core::Result<regen_core::Error> {
        result
            .err()
            .ok_or_else(|| regen_core::Error::missing("expected page refusal"))
    }

    #[test]
    fn depth_and_observation_count_admit_the_exact_page() -> regen_core::Result<()> {
        let mut limits = Limits::bounded();
        limits.depth = 5;
        limits.units = 16;
        page(PAGE, &limits, &NeverCancel)?;
        limits.depth -= 1;
        let error = refusal(page(PAGE, &limits, &NeverCancel))?;
        assert_eq!(error.message, "HTML native tree depth");
        limits.depth += 1;
        limits.units -= 1;
        let error = refusal(page(PAGE, &limits, &NeverCancel))?;
        assert_eq!(
            error.message,
            "HTML observation/tree records: observed 16, allowed 15; reduce the size of the page"
        );
        Ok(())
    }

    #[test]
    fn one_extra_attribute_byte_exceeds_the_exact_page_budget() -> regen_core::Result<()> {
        let source = b"<!doctype html><p title='12345'>x</p>";
        let mut limits = Limits::bounded();
        limits.memory_bytes = page(source, &limits, &NeverCancel)?.accounted_bytes();
        page(source, &limits, &NeverCancel)?;
        let error = refusal(page(
            b"<!doctype html><p title='123456'>x</p>",
            &limits,
            &NeverCancel,
        ))?;
        assert_eq!(error.message, "HTML source custody storage");
        limits.memory_bytes -= 1;
        let error = refusal(page(source, &limits, &NeverCancel))?;
        assert_eq!(error.message, "HTML source custody storage");
        Ok(())
    }

    #[test]
    fn cancellation_at_the_last_poll_refuses_the_page() -> regen_core::Result<()> {
        struct Remaining(Cell<usize>);
        impl Cancellation for Remaining {
            fn is_cancelled(&self) -> bool {
                let n = self.0.get();
                self.0.set(n.saturating_sub(1));
                n == 0
            }
        }
        let limits = Limits::bounded();
        page(PAGE, &limits, &Remaining(Cell::new(73)))?;
        let error = refusal(page(PAGE, &limits, &Remaining(Cell::new(72))))?;
        assert_eq!(error.disposition, Disposition::Cancelled);
        assert_eq!(error.message, "document operation cancelled");
        Ok(())
    }
}
