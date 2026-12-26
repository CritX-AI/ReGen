// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "html-convert")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Profile,
    html_conversion::Reader,
    markdown::{Document, Frontmatter},
    source::Refusal,
};
use regen_render::html::conversion::READER;

#[test]
fn markup_rules_and_positions() -> regen_core::Result<()> {
    let l = Limits::bounded();
    let input = b"# One\n\n[link](x) and *em*, **strong**, `code`, ![alt](pic).\n\n> quote\n\n- item\n\n3. third\n\n~~~rust\nfn main() {}\n~~~\n\n***\n";
    let original = Document::parse(input, Frontmatter::None, &l)?;
    let mut spans = Vec::new();
    let html =
        original.render_observed(&l, &NeverCancel, |o, r| spans.push((o.span.clone(), r)))?;
    for (md, tag) in [
        (b"# One\n".as_slice(), b"<h1>".as_slice()),
        (b"[link](x)", b"<a href=\"x\">"),
        (
            b"~~~rust\nfn main() {}\n~~~",
            b"<pre><code class=\"language-rust\">",
        ),
    ] {
        assert!(
            spans.iter().any(|(source, target)| input
                .get(source.clone())
                .is_some_and(|s| s.starts_with(md))
                && html.get(target.clone()) == Some(tag)),
            "missing writer interval for {md:?}"
        );
    }
    let reconstructed = READER.markdown(&html, &l, &NeverCancel)?;
    assert_eq!(
        regen_formats::render_markdown(Profile::CommonMark, &reconstructed, &l, &NeverCancel)?,
        html
    );
    let marks = READER.marks(&html, &l, &NeverCancel)?;
    let rules = regen_formats::rules::adapter(
        "commonmark-to-html-checked",
        Profile::CommonMark,
        Profile::Html,
    )
    .ok_or_else(|| regen_core::Error::missing("rule table"))?;
    for (md, tag) in [
        ("heading", "heading"),
        ("link-use", "a"),
        ("code-block", "pre"),
        ("code-span", "code"),
        ("list-item", "li"),
        ("block-quote", "blockquote"),
        ("list", "list"),
        ("paragraph", "p"),
        ("emphasis", "em"),
        ("strong", "strong"),
        ("image", "img"),
        ("thematic-break", "hr"),
    ] {
        assert!(
            marks
                .values
                .iter()
                .any(|v| v.kind == tag && v.span.is_some()),
            "{tag}"
        );
        assert!(
            rules
                .observed("typed_values", &["commonmark", md], Some(&["html", tag]))
                .is_some(),
            "{md}"
        );
    }
    Ok(())
}
#[test]
fn refused_subtrees_are_not_flattened() -> regen_core::Result<()> {
    let l = Limits::bounded();
    let mut refused = std::collections::BTreeSet::new();
    for (tail, code) in [
        ("<div>x</div>", "html_markdown_element"),
        ("<script>x</script>", "html_markdown_element"),
        ("<style>x</style>", "html_markdown_element"),
        ("<table></table>", "html_markdown_element"),
        ("<span>x</span>", "html_markdown_element"),
        ("<p id=x>x</p>", "html_markdown_attribute"),
        ("<svg></svg>", "html_markdown_foreign"),
        ("<!--x-->", "html_markdown_node"),
        ("<pre>x</pre>", "html_markdown_code"),
        ("<ol start=x><li>x</li></ol>", "html_markdown_list"),
        ("<body></body>", "html_markdown_wrapper"),
        ("<p a=a a=b>x</p>", "html_markdown_recovery"),
        ("<p></p>", "html_markdown_relation"),
        ("<h3>a<br>b</h3>", "html_markdown_relation"),
    ] {
        let prefix = "<p>é</p>";
        let html = format!("{prefix}{tail}");
        let e = READER
            .markdown(html.as_bytes(), &l, &NeverCancel)
            .err()
            .ok_or_else(|| {
                regen_core::Error::invalid("fixture", "unrepresentable fragment was converted")
            })?;
        assert_eq!(e.code, code, "{html}");
        refused.insert(code);
        assert!(
            regen_formats::rules::adapter(
                "html-to-commonmark-checked",
                Profile::Html,
                Profile::CommonMark
            )
            .and_then(|table| table.refusal(e.code))
            .is_some()
        );
        let first = prefix.len() as u64;
        if code == "html_markdown_recovery" {
            assert!(
                e.offset
                    .is_some_and(|at| (first..=html.len() as u64).contains(&at))
            );
        } else if code == "html_markdown_attribute" {
            assert_eq!(e.offset, Some(first + 3), "{html}");
        } else {
            assert_eq!(e.offset, Some(first), "{html}");
        }
    }
    let rules = regen_formats::rules::adapter(
        "html-to-commonmark-checked",
        Profile::Html,
        Profile::CommonMark,
    )
    .ok_or_else(|| regen_core::Error::missing("markup rules"))?;
    for rule in rules.rules {
        if let regen_formats::rules::Effect::Refused { code } = rule.effect {
            assert!(refused.contains(code), "{code}");
        }
    }
    Ok(())
}

#[test]
fn fenced_language_does_not_hide_the_next_disallowed_attribute() {
    for (html, attribute) in [
        (
            r#"<pre><code class="language-rust">x</code></pre><a href="u" id="x">y</a>"#,
            "id=",
        ),
        (r#"<p><code class="language-rust">x</code></p>"#, "class="),
    ] {
        let result = READER.markdown(html.as_bytes(), &Limits::bounded(), &NeverCancel);
        assert!(
            matches!(result, Err(e) if e.code == "html_markdown_attribute"
            && e.offset == html.find(attribute).map(|at| at as u64))
        );
    }
}

#[test]
fn open_quote_releases_consumed_source_and_rendered_windows() -> regen_core::Result<()> {
    let mut limits = Limits::bounded().without_unit_ceiling();
    limits.memory_bytes = 8 * 1024 * 1024;
    let text = "a".repeat(1024);
    let paragraphs = format!("<p>{text}</p>\n").repeat(400);
    // Uppercase requires the rendered tree comparison, not the byte shortcut.
    let html = format!("<BLOCKQUOTE>\n{paragraphs}</BLOCKQUOTE>\n");
    let md = READER.markdown(html.as_bytes(), &limits, &NeverCancel)?;
    let rendered = regen_formats::render_markdown(Profile::CommonMark, &md, &limits, &NeverCancel)?;
    assert_eq!(rendered, html.to_ascii_lowercase().as_bytes());
    Ok(())
}

#[test]
fn block_windows_keep_the_gap_after_quotes_and_fences() -> regen_core::Result<()> {
    let limits = Limits::bounded().without_unit_ceiling();
    for (block, md) in [
        ("<blockquote>\n<p>x</p>\n</blockquote>\n", "> x"),
        ("<pre><code>x\n</code></pre>\n", "~~~\nx\n~~~"),
    ] {
        let html = block.repeat(1500);
        let actual = READER.markdown(html.as_bytes(), &limits, &NeverCancel)?;
        assert_eq!(
            actual,
            format!("{}\n", vec![md; 1500].join("\n\n")).as_bytes()
        );
    }
    Ok(())
}

#[test]
fn later_wrapper_cannot_mask_a_batch_output_limit() {
    let mut limits = Limits::bounded().without_unit_ceiling();
    limits.output_bytes = 3;
    let html = format!("{}<body>", "<p>text</p>".repeat(3200));
    let result = READER.markdown(html.as_bytes(), &limits, &NeverCancel);
    assert!(
        matches!((&result, result.as_ref().err().and_then(Refusal::of)), (Err(e), Some(r))
        if e.message == r.what && r.limit == "output_bytes" && r.allowed == 3)
    );
}

#[test]
fn native_fragment_setup_and_diagnostics_report_the_plain_limit() -> regen_core::Result<()> {
    let mut limits = Limits::bounded().without_unit_ceiling();
    limits.memory_bytes = regen_render::html::validity_reservation(0, "fragment", &limits)?;
    let result = READER.markdown(b"", &limits, &NeverCancel);
    assert!(
        matches!((&result, result.as_ref().err().and_then(Refusal::of)), (Err(e), Some(r))
        if e.message == r.what && r.what == "HTML fragment tree" && r.limit == "memory_bytes"
            && r.allowed == limits.memory_bytes && r.observed > r.allowed && !r.exact)
    );

    limits = Limits::bounded().without_unit_ceiling();
    limits.diagnostics = 1;
    let result = READER.markdown(b"</div></div>", &limits, &NeverCancel);
    assert!(
        matches!((&result, result.as_ref().err().and_then(Refusal::of)), (Err(e), Some(r))
        if e.message == r.what && r.limit == "diagnostics" && r.allowed == 1
            && r.observed == 2 && !r.exact)
    );
    Ok(())
}

#[test]
fn complete_blocks_keep_positions_and_gaps_across_windows() -> regen_core::Result<()> {
    let limits = Limits::bounded().without_unit_ceiling();
    let html = "<p>é <strong>text</strong></p>\n".repeat(2400);
    let expected = "**text**";
    let md = READER.markdown(html.as_bytes(), &limits, &NeverCancel)?;
    let paragraph = format!("é&#32;{expected}");
    assert_eq!(
        md,
        format!("{}\n", vec![paragraph; 2400].join("\n\n")).as_bytes()
    );
    for (tail, code, relative) in [
        ("<!DOCTYPE html>", "html_markdown_wrapper", 0),
        ("<HTML>", "html_markdown_wrapper", 0),
        ("</head>", "html_markdown_wrapper", 0),
        ("<BoDy>", "html_markdown_wrapper", 0),
        ("<p a=x a=y>x</p>", "html_markdown_recovery", 0),
        ("<a href='url' id=x>y</a>", "html_markdown_attribute", 14),
        ("<p></p>", "html_markdown_relation", 0),
    ] {
        let result = READER.markdown(format!("{html}{tail}").as_bytes(), &limits, &NeverCancel);
        assert!(
            matches!(&result, Err(e) if e.code == code && e.offset == Some(html.len() as u64 + relative)),
            "{tail}: {:?}",
            result.err()
        );
    }
    Ok(())
}

#[test]
fn plain_validation_counts_text_depth_and_checks_the_tail() {
    use regen_formats::html_conversion::PlainValidation;
    let mut limits = Limits::bounded().without_unit_ceiling();
    limits.depth = 4;
    let prefix = "<blockquote><p>text</p></blockquote>\n".repeat(1100);
    for tail in [
        "<blockquote><p><strong>x</strong></p></blockquote>",
        "<div><div><div>x</div></div></div>",
    ] {
        let html = format!("{prefix}{tail}");
        let result = READER.validate_plain(html.as_bytes(), &limits, &NeverCancel);
        assert!(matches!(&result, Err(e) if e.code == "limit_exceeded"));
        assert_eq!(
            result
                .as_ref()
                .err()
                .and_then(Refusal::of)
                .map(|r| (r.limit, r.observed, r.allowed)),
            Some(("depth", 5, 4))
        );
    }
}

#[test]
fn html_limits_keep_the_selected_capacity() {
    for (limit, amount) in [
        ("memory_bytes", 64 * 1024),
        ("depth", 2),
        ("output_bytes", 2),
    ] {
        let mut limits = Limits::bounded().without_unit_ceiling();
        match limit {
            "memory_bytes" => limits.memory_bytes = amount,
            "depth" => limits.depth = amount,
            _ => limits.output_bytes = amount,
        }
        let html = "<p>text</p>".repeat(240);
        let result = READER.markdown(html.as_bytes(), &limits, &NeverCancel);
        assert!(matches!(&result, Err(e) if e.code == "limit_exceeded"));
        let refusal = result.as_ref().err().and_then(Refusal::of);
        assert!(
            refusal.is_some_and(|r| (r.limit, r.allowed) == (limit, amount) && r.observed > amount),
            "{refusal:?}"
        );
    }
}

fn inventory(
    profile: Profile,
    bytes: &[u8],
    limits: &Limits,
) -> regen_core::Result<std::collections::BTreeSet<&'static str>> {
    use regen_core::contracts::Universe;
    let mut units = std::collections::BTreeSet::new();
    let context = regen_formats::Context {
        html: Some(&READER),
        ..regen_formats::Context::default()
    };
    regen_formats::source_units_in(
        profile,
        bytes,
        &context,
        "input",
        limits,
        &NeverCancel,
        |unit| {
            let kind = match unit.universe {
                Universe::Syntax => "syntax",
                Universe::SourceBytes => "source_bytes",
                Universe::LexicalTrivia => "lexical_trivia",
                Universe::TypedValues if unit.path.is_empty() => "root",
                Universe::TypedValues
                    if unit.path.last().is_some_and(|part| part.0 == "occurrences") =>
                {
                    "occurrences"
                }
                _ => return Ok(()),
            };
            units.insert(kind);
            Ok(())
        },
    )?;
    Ok(units)
}

#[test]
fn tables_agree_with_fragment_conversions() -> regen_core::Result<()> {
    use regen_formats::{
        html_conversion::{Marks, markdown_marks},
        rules::{Effect, adapter},
    };
    use std::collections::{BTreeMap, BTreeSet};
    let limits = Limits::bounded();
    for reverse in [false, true] {
        let (mode, from, to) = if reverse {
            (
                "html-to-commonmark-checked",
                Profile::Html,
                Profile::CommonMark,
            )
        } else {
            (
                "commonmark-to-html-checked",
                Profile::CommonMark,
                Profile::Html,
            )
        };
        let table =
            adapter(mode, from, to).ok_or_else(|| regen_core::Error::missing("markup rules"))?;
        let mut seen = BTreeSet::new();
        let kinds =
            |marks: &Marks, peer: &Marks, seen: &mut BTreeSet<usize>| -> regen_core::Result<()> {
                let target: BTreeMap<_, _> = peer
                    .values
                    .iter()
                    .map(|mark| (mark.address.as_str(), mark))
                    .collect();
                let (a, b) = if reverse {
                    ("html", "commonmark")
                } else {
                    ("commonmark", "html")
                };
                for mark in &marks.values {
                    if let Some(peer) = target
                        .get(mark.address.as_str())
                        .filter(|peer| mark.value == peer.value)
                    {
                        seen.insert(
                            table
                                .observed_at("typed_values", &[a, mark.kind], Some(&[b, peer.kind]))
                                .ok_or_else(|| {
                                    regen_core::Error::missing(format!(
                                        "{mode}: {} to {}",
                                        mark.kind, peer.kind
                                    ))
                                })?,
                        );
                    } else if mark.kind == "image-description-markup" {
                        seen.insert(
                            table
                                .observed_at("typed_values", &[a, mark.kind], None)
                                .ok_or_else(|| regen_core::Error::missing("alt flattening"))?,
                        );
                    }
                }
                Ok(())
            };
        for input in [b"| Name | Unit |\n| --- | --- |\n| Inlet | kPa |\n".as_slice(), include_bytes!("../../../examples/transformations/inputs/article.md").as_slice(), b"# One\n\n[link](x \"title\") and *em*, **strong**, `code`, ![*alt*](pic).\n\n> quote\n\n3. item\n\n***\n", b"*left*\n*right*\\\nend\n", b"before <i>inline</i>.\n\n<div>\nraw\n</div>\n"] {
            let html = READER.render(input, &limits, &NeverCancel)?;
            let target = READER.marks(&html, &limits, &NeverCancel)?;
            if reverse {
                if let Ok(back) = READER.markdown(&html, &limits, &NeverCancel) {
                    kinds(&target, &markdown_marks(&READER, &back, &limits, &NeverCancel)?, &mut seen)?;
                }
            } else {
                kinds(&markdown_marks(&READER, input, &limits, &NeverCancel)?, &target, &mut seen)?;
            }
        }
        let (md, html) = (b"one two\n".as_slice(), b"<p>one two</p>\n".as_slice());
        let source = inventory(from, if reverse { html } else { md }, &limits)?;
        let target = inventory(to, if reverse { md } else { html }, &limits)?;
        for (index, rule) in table.rules.iter().enumerate() {
            let held = match (rule.effect, rule.source) {
                (Effect::Refused { .. }, _) => continue, // Exhausted by the positioned refusal fixtures.
                (Effect::Excluded, None) => source.contains(rule.universe),
                (_, Some([])) => source.contains("root") && target.contains("root"),
                (_, Some([_, "occurrences"])) => {
                    source.contains("occurrences") && target.contains("occurrences")
                }
                _ => seen.contains(&index),
            };
            assert!(held, "{mode}: no witness for {rule:?}");
        }
    }
    Ok(())
}

#[test]
fn authored_text_keeps_its_tree_address_when_tag_spelling_changes() -> regen_core::Result<()> {
    let l = Limits::bounded();
    let html = b"<P><A HREF='x'>one</A></P>";
    let md = READER.markdown(html, &l, &NeverCancel)?;
    let source = READER.marks(html, &l, &NeverCancel)?;
    let target = regen_formats::html_conversion::markdown_marks(&READER, &md, &l, &NeverCancel)?;
    for kind in ["text", "decoded-text"] {
        let original = source
            .values
            .iter()
            .find(|mark| mark.kind == kind && mark.value == "one")
            .ok_or_else(|| regen_core::Error::missing("authored text"))?;
        assert!(
            target
                .values
                .iter()
                .any(|mark| mark.address == original.address && mark.value == original.value)
        );
    }
    Ok(())
}

#[test]
fn round_trip_relations_hold_as_declared() -> regen_core::Result<()> {
    let l = Limits::bounded();
    let table = regen_formats::rules::adapter(
        "commonmark-to-html-checked",
        Profile::CommonMark,
        Profile::Html,
    )
    .ok_or_else(|| regen_core::Error::missing("markup rules"))?;
    let trip = table
        .round_trip
        .ok_or_else(|| regen_core::Error::missing("inverse rule"))?;
    assert_eq!(
        (trip.inverse, trip.preformatted, trip.otherwise),
        (
            "html-to-commonmark-checked",
            "document-values",
            "document-values"
        )
    );
    let reverse = regen_formats::rules::adapter(trip.inverse, Profile::Html, Profile::CommonMark)
        .ok_or_else(|| regen_core::Error::missing("inverse table"))?;
    assert!(reverse.round_trip.is_none());
    assert!(trip.except.contains("raw HTML spelled differently"));
    for (md, equal) in [
        ("*x*", true),
        ("a<EM>x</EM>", false),
        ("a<br>b", false),
        ("a<a HREF='x&amp;y'>z</a>", false),
        ("a<a href=\"x&#38;y\">z</a>", false),
    ] {
        let original = md.as_bytes();
        let back = READER.markdown(
            &READER.render(original, &l, &NeverCancel)?,
            &l,
            &NeverCancel,
        )?;
        assert_eq!(
            regen_formats::measure::laws::values_equal(
                Profile::CommonMark,
                original,
                &back,
                &l,
                &NeverCancel
            )?,
            equal,
            "{md}"
        );
    }
    Ok(())
}

#[test]
fn break_layout_and_literal_markup() -> regen_core::Result<()> {
    let limits = Limits::bounded();
    for html in [b"<p>a<br>b</p>".as_slice(), b"<p>a<br />\nb</p>"] {
        let back = READER.markdown(html, &limits, &NeverCancel)?;
        assert_eq!(
            regen_formats::render_markdown(Profile::CommonMark, &back, &limits, &NeverCancel)?,
            b"<p>a<br />\nb</p>\n"
        );
    }
    let md = b"<script>\nsample\n</script>\n";
    assert_eq!(READER.render(md, &limits, &NeverCancel)?, md);
    let context = regen_formats::Context {
        html: Some(&READER),
        ..Default::default()
    };
    let mut raw = Vec::new();
    regen_formats::source_units_in(
        Profile::CommonMark,
        md,
        &context,
        "original",
        &limits,
        &NeverCancel,
        |unit| {
            if unit.universe == &regen_core::contracts::Universe::TypedValues
                && unit.path.last().is_some_and(|p| p.0 == "html")
            {
                let span = unit
                    .span
                    .ok_or_else(|| regen_core::Error::missing("literal source span"))?;
                let index = |offset| {
                    usize::try_from(offset).map_err(|e| {
                        regen_core::Error::invalid("span", format!("invalid offset: {e}"))
                    })
                };
                let bytes = md
                    .get(index(span.start)?..index(span.end)?)
                    .ok_or_else(|| regen_core::Error::invalid("span", "invalid literal span"))?;
                raw.extend_from_slice(bytes);
            }
            Ok(())
        },
    )?;
    assert_eq!(raw, md);
    Ok(())
}
