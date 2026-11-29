// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "html-convert")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Profile,
    html_conversion::Reader,
    markdown::{Document, Frontmatter},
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
        for input in [include_bytes!("../../../examples/transformations/inputs/article.md").as_slice(), b"# One\n\n[link](x \"title\") and *em*, **strong**, `code`, ![*alt*](pic).\n\n> quote\n\n3. item\n\n***\n", b"*left*\n*right*\\\nend\n", b"before <i>inline</i>.\n\n<div>\nraw\n</div>\n"] {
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
