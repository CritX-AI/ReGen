// SPDX-License-Identifier: Apache-2.0
// Original minimized examples: these are not copied upstream corpus fixtures.
#![cfg(feature = "markdown")]
#[path = "common/mod.rs"]
mod common;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{Profile, compare, render_markdown, serialize};

fn assert_duplicate_reference_spans(tail: &str) -> regen_core::Result<()> {
    use regen_formats::markdown::{Document, Frontmatter};
    // With distinct, equal-width labels the upstream parser reports every span.
    let distinct = format!("[a]: first\n[c]{tail}");
    let parser = pulldown_cmark::Parser::new(&distinct);
    let mut expected: Vec<_> = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| definition.span.clone())
        .collect();
    expected.sort_by_key(|span| span.start);
    let duplicate = format!("[a]: first\n[a]{tail}");
    let doc = Document::parse(duplicate.as_bytes(), Frontmatter::None, &Limits::bounded())?;
    assert_eq!(
        doc.definitions
            .into_iter()
            .map(|d| d.span)
            .collect::<Vec<_>>(),
        expected,
        "{tail:?}"
    );
    Ok(())
}

fn normalizes(source: &str, expected_html: &str) {
    let limits = Limits::bounded();
    assert_eq!(
        render_markdown(
            Profile::CommonMark,
            source.as_bytes(),
            &limits,
            &NeverCancel
        )
        .unwrap(),
        expected_html.as_bytes(),
        "source rendering: {source:?}"
    );
    let normalized = serialize(
        Profile::CommonMark,
        source.as_bytes(),
        &limits,
        &NeverCancel,
        true,
    )
    .unwrap();
    assert_eq!(
        render_markdown(Profile::CommonMark, &normalized, &limits, &NeverCancel).unwrap(),
        expected_html.as_bytes(),
        "normalized rendering: {:?}",
        String::from_utf8_lossy(&normalized)
    );
    assert!(
        compare(
            Profile::CommonMark,
            source.as_bytes(),
            &normalized,
            &common::policy(),
            &limits,
            &NeverCancel
        )
        .unwrap()
    );
}

#[test]
fn escaped_delimiters_remain_part_of_reference_destinations() {
    normalizes(
        "[one]: page\\(1\\)\n[one]: <two\\>three>\n\n[one]\n",
        "<p><a href=\"page(1)\">one</a></p>\n",
    );
}

#[test]
fn duplicate_reference_spans_match_the_parser_at_escapes() -> regen_core::Result<()> {
    for tail in [
        ": C:\\",
        ": x\\\n[b]: two",
        ": x\\\r\n[b]: two",
        ": page\\(one",
        ": <page\\>two>",
        ": <page\\\ntwo>",
        ": <page\\é> \"title\\é\\\"\"",
        ": page \"title\\\ncontinued\"",
    ] {
        assert_duplicate_reference_spans(tail)?;
    }
    Ok(())
}

#[test]
fn duplicate_reference_spans_match_the_parser_for_ascii_bytes() -> regen_core::Result<()> {
    for byte in 0..=0x7f {
        let c = char::from(byte);
        // The last two probes put the byte at EOF, or immediately before another definition.
        for following in ["", "\n[b]: two"] {
            for tail in [
                format!(": x{c}y{following}"),
                format!(": x{c} {following}"),
                format!(": x{c}\"t t\"{following}"),
                format!(": x{c}\"t\n[d]: title\"{following}"),
                format!(": x{c}\n\"t t\"{following}"),
                format!(": x \"t{c} t\"{following}"),
                format!(": x 't{c} t'{following}"),
                format!(": x (t{c} t){following}"),
                format!(": x \"t\"{c} {following}"),
                format!(": x{c}{following}"),
                format!(": x \"t\"{c}{following}"),
            ] {
                assert_duplicate_reference_spans(&tail)?;
            }
        }
    }
    Ok(())
}

#[test]
fn reference_escape_corpus_ends_at_eof() -> regen_core::Result<()> {
    use regen_formats::markdown::{Document, Frontmatter};
    let source = include_bytes!("../../../fuzz/corpus/markdown/reference-escape-at-end");
    let doc = Document::parse(source, Frontmatter::None, &Limits::bounded())?;
    assert_eq!(
        doc.definitions.last().map(|d| d.span.end),
        Some(source.len())
    );
    Ok(())
}

#[test]
fn decoded_whitespace_stays_inline_data_not_block_syntax() {
    normalizes("north&#10;&#10;south\n", "<p>north\n\nsouth</p>\n");
    normalizes("&#9;cedar\n", "<p>\tcedar</p>\n");
    normalizes("*&#32;reed*\n", "<p><em> reed</em></p>\n");
}
#[test]
fn multiline_setext_headings_keep_inline_breaks_and_nested_markup() {
    normalizes(
        "Birch *canopy\nleaves*\n===\n",
        "<h1>Birch <em>canopy\nleaves</em></h1>\n",
    );
    normalizes("Maple\nbranches\n---\n", "<h2>Maple\nbranches</h2>\n");
}
#[test]
fn empty_block_quotes_remain_real_containers() {
    normalizes(">\t\n", "<blockquote>\n</blockquote>\n");
    normalizes(
        "> >\n",
        "<blockquote>\n<blockquote>\n</blockquote>\n</blockquote>\n",
    );
}
#[test]
fn nested_tight_lists_start_blocks_without_becoming_loose() {
    normalizes(
        "- oak\n  - ash\n    - yew\n- elm\n",
        "<ul>\n<li>oak\n<ul>\n<li>ash\n<ul>\n<li>yew</li>\n</ul>\n</li>\n</ul>\n</li>\n<li>elm</li>\n</ul>\n",
    );
    normalizes(
        "7) moss\n   - fern\n",
        "<ol start=\"7\">\n<li>moss\n<ul>\n<li>fern</li>\n</ul>\n</li>\n</ol>\n",
    );
}
#[test]
fn empty_and_loose_items_keep_their_distinct_paragraph_structure() {
    normalizes("+\n+ seed\n", "<ul>\n<li></li>\n<li>seed</li>\n</ul>\n");
    normalizes(
        "- stone\n\n- cloud\n",
        "<ul>\n<li>\n<p>stone</p>\n</li>\n<li>\n<p>cloud</p>\n</li>\n</ul>\n",
    );
}
#[test]
fn adjacent_distinct_lists_do_not_merge_under_canonical_markers() {
    normalizes(
        "- reed\n+ rush\n- sedge\n",
        "<ul>\n<li>reed</li>\n</ul>\n<ul>\n<li>rush</li>\n</ul>\n<ul>\n<li>sedge</li>\n</ul>\n",
    );
    normalizes(
        "4. west\n5) east\n",
        "<ol start=\"4\">\n<li>west</li>\n</ol>\n<ol start=\"5\">\n<li>east</li>\n</ol>\n",
    );
}
#[test]
fn quote_and_code_siblings_do_not_introduce_loose_item_gaps() {
    normalizes(
        "- pear\n  > plum\n  ~~~\n  fig\n  ~~~\n- lime\n",
        "<ul>\n<li>pear\n<blockquote>\n<p>plum</p>\n</blockquote>\n<pre><code>fig\n</code></pre>\n</li>\n<li>lime</li>\n</ul>\n",
    );
}
#[test]
fn nested_and_adjacent_emphasis_preserve_tag_order_and_flanking() {
    normalizes("*_reed_*\n", "<p><em><em>reed</em></em></p>\n");
    normalizes("_*rush*_\n", "<p><em><em>rush</em></em></p>\n");
    normalizes("_m*n*o_\n", "<p><em>m<em>n</em>o</em></p>\n");
    normalizes("_reed_*rush*\n", "<p><em>reed</em><em>rush</em></p>\n");
    normalizes("**_stem_**\n", "<p><strong><em>stem</em></strong></p>\n");
}
#[test]
fn email_link_type_is_explicit_in_the_normalized_destination() {
    normalizes(
        "<garden+seed@plants.example>\n",
        "<p><a href=\"mailto:garden+seed@plants.example\">garden+seed@plants.example</a></p>\n",
    );
}
#[test]
fn decoded_destination_title_and_info_strings_are_not_decoded_twice() {
    normalizes(
        "[dock](<https://example.invalid/a?x=&amp;amp;> \"a&amp;amp;b\")\n",
        "<p><a href=\"https://example.invalid/a?x=&amp;amp;\" title=\"a&amp;amp;b\">dock</a></p>\n",
    );
    normalizes(
        "[leaf](/plant \"a&#10;&#10;b\")\n",
        "<p><a href=\"/plant\" title=\"a\n\nb\">leaf</a></p>\n",
    );
    normalizes(
        "~~~ rust&#32;meta\nseed\n~~~\n",
        "<pre><code class=\"language-rust\">seed\n</code></pre>\n",
    );
}
#[test]
fn raw_html_blocks_have_real_rendered_block_boundaries() {
    normalizes(
        "- <section>\n- twig\n",
        "<ul>\n<li>\n<section>\n</li>\n<li>twig</li>\n</ul>\n",
    );
    normalizes("<pre>\n\n</pre>\n", "<pre>\n\n</pre>\n");
}

#[test]
fn indented_raw_html_remains_block_data_during_normalization() {
    normalizes(
        "  <aside>\n  literal *markup*\n</aside>\n",
        "  <aside>\n  literal *markup*\n</aside>\n",
    );
    normalizes(
        "   <!-- marker -->\n\n    example\n",
        "   <!-- marker -->\n<pre><code>example\n</code></pre>\n",
    );
}

#[test]
fn intraword_nested_emphasis_keeps_its_tree() {
    normalizes(
        "prefix***core***suffix\n",
        "<p>prefix<em><strong>core</strong></em>suffix</p>\n",
    );
    normalizes(
        "alpha******bold*********omega\n",
        "<p>alpha<strong><strong><strong>bold</strong></strong></strong>***omega</p>\n",
    );
}

#[cfg(feature = "yaml")]
#[test]
fn wide_yaml_metadata_keeps_body_references_and_original_byte_partitions() {
    use regen_core::contracts::Universe;
    use regen_formats::markdown::{Document, Frontmatter, Metadata};
    let limits = Limits::bounded();
    for width in [2, 4] {
        let mut metadata = if width == 2 {
            vec![0xfe, 0xff]
        } else {
            vec![0, 0, 0xfe, 0xff]
        };
        let text = "a: &x \"\u{10400}\"\nb: *x\n";
        if width == 2 {
            for unit in text.encode_utf16() {
                metadata.extend_from_slice(&unit.to_be_bytes());
            }
        } else {
            for scalar in text.chars() {
                metadata.extend_from_slice(&(scalar as u32).to_be_bytes());
            }
        }
        let mut source = b"---\r\n".to_vec();
        source.extend_from_slice(&metadata);
        let metadata_end = source.len();
        source.extend_from_slice(b"---\r\n");
        let body_start = source.len();
        source.extend_from_slice(b"[ref]: /first\n[ref]: /second\n\n[x][ref]\n");
        let document = Document::parse(&source, Frontmatter::Yaml, &limits).unwrap();
        assert_eq!(document.source(), source);
        assert_eq!(document.body, body_start..source.len());
        assert_eq!(
            document.delimiters.as_ref().unwrap().metadata,
            5..metadata_end
        );
        let Some(Metadata::Yaml(yaml)) = &document.metadata else {
            panic!("YAML metadata")
        };
        let value: serde_json::Value =
            serde_json::from_slice(&yaml.to_json_checked(&limits, &NeverCancel).unwrap()).unwrap();
        assert_eq!(value, serde_json::json!({"a":"\u{10400}","b":"\u{10400}"}));
        assert_eq!(
            document.render_html(&limits, &NeverCancel).unwrap(),
            b"<p><a href=\"/first\">x</a></p>\n"
        );
        assert_eq!(document.definitions.len(), 2);
        for (definition, (offset, spelling)) in document.definitions.iter().zip([
            (0, b"[ref]: /first".as_slice()),
            (14, b"[ref]: /second".as_slice()),
        ]) {
            assert_eq!(definition.span.start, body_start + offset);
            assert_eq!(source[definition.span.clone()].trim_ascii_end(), spelling);
        }
        let mut end = 0;
        regen_formats::source_units(
            Profile::YamlFrontmatter,
            &source,
            "original",
            &limits,
            &NeverCancel,
            |unit| {
                if *unit.universe == Universe::LexicalTrivia {
                    let span = unit.span.unwrap();
                    assert_eq!(span.start, end);
                    assert!(span.end > span.start);
                    end = span.end;
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(end, source.len() as u64);
        let canonical = document.serialize(&limits, &NeverCancel).unwrap();
        assert!(
            compare(
                Profile::YamlFrontmatter,
                &source,
                &canonical,
                &common::policy(),
                &limits,
                &NeverCancel
            )
            .unwrap()
        );
        assert_eq!(
            Document::parse(&source, Frontmatter::None, &limits)
                .err()
                .unwrap()
                .code,
            "utf8"
        );
    }
}

#[cfg(feature = "yaml")]
#[test]
fn invalid_body_keeps_decodable_wide_metadata_in_the_original_inventory() {
    use regen_core::contracts::Universe;
    let limits = Limits::bounded();
    let mut source = b"---\n\xfe\xff".to_vec();
    for unit in "a: false\n".encode_utf16() {
        source.extend_from_slice(&unit.to_be_bytes());
    }
    source.extend_from_slice(b"---\n");
    let body_start = source.len();
    source.extend_from_slice(b"# \xc3");
    let mut end = 0;
    let mut unknown = Vec::new();
    let error = regen_formats::source_units(
        Profile::YamlFrontmatter,
        &source,
        "original",
        &limits,
        &NeverCancel,
        |unit| {
            if *unit.universe == Universe::LexicalTrivia {
                let span = unit.span.unwrap();
                assert_eq!(span.start, end);
                end = span.end;
                if unit
                    .path
                    .iter()
                    .any(|part| part.0 == "unknown-original-interval")
                {
                    unknown.push(span.start..span.end);
                }
            }
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(error.code, "utf8");
    assert_eq!(error.offset, Some((body_start + 2) as u64));
    assert_eq!(end, source.len() as u64);
    assert_eq!(unknown.len(), 1);
    assert_eq!(unknown[0], body_start as u64..source.len() as u64);
}
