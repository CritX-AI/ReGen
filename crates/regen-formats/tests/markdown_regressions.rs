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

/// A pseudo-random sequence for the mutation tests: the same inputs on every run.
#[cfg(all(feature = "yaml", feature = "toml"))]
struct Mutations(u64);
#[cfg(all(feature = "yaml", feature = "toml"))]
impl Mutations {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % below.max(1)
    }
}

#[test]
fn a_document_of_a_megabyte_reads_in_the_default_budget() {
    // Nothing is reserved as a multiple of the length: about a megabyte of engineering prose (once refused
    // above 699,040 bytes) reads, renders and normalizes under the default limits.
    let record = "## Channel\n\n**R0000001**: verify the sensor output at 137 °C. Repeat the calibration with the reference load connected.\n\n> > [Calibration](#R0000002)\n\n";
    let source = record.repeat(1_048_576 / record.len() + 1);
    let limits = Limits::bounded();
    let html = render_markdown(
        Profile::CommonMark,
        source.as_bytes(),
        &limits,
        &NeverCancel,
    );
    assert!(html.is_ok(), "{:?}", html.err());
    let normalized = serialize(
        Profile::CommonMark,
        source.as_bytes(),
        &limits,
        &NeverCancel,
        true,
    );
    assert!(normalized.is_ok(), "{:?}", normalized.err());
}

#[test]
fn rendered_paragraph_counts_three_events_only_with_a_unit_ceiling() -> regen_core::Result<()> {
    let render = |limits: Limits| render_markdown(Profile::CommonMark, b"x", &limits, &NeverCancel);
    let mut limits = Limits::bounded();
    limits.units = 2;
    assert!(matches!(render(limits), Err(e)
        if e.code == "limit_exceeded" && e.message == "source unit population"));
    assert_eq!(render(limits.without_unit_ceiling())?, b"<p>x</p>\n");
    limits.units = 3;
    assert_eq!(render(limits)?, b"<p>x</p>\n");
    Ok(())
}

#[test]
fn streamed_writers_report_depth_scalar_and_output_limits() {
    for input in ["> > > nested", "x", "text"] {
        let mut limits = Limits::bounded().without_unit_ceiling();
        let data = match input {
            "x" => {
                limits.memory_bytes = 128 * 1024;
                input.repeat(32769)
            }
            "text" => {
                limits.output_bytes = 3;
                input.to_owned()
            }
            _ => {
                limits.depth = 2;
                input.to_owned()
            }
        };
        let expected = match input {
            "x" => ("scalar_bytes", 32768),
            "text" => ("output_bytes", 3),
            _ => ("depth", 2),
        };
        for html in [false, true] {
            let result = if html {
                render_markdown(Profile::CommonMark, data.as_bytes(), &limits, &NeverCancel)
            } else {
                serialize(
                    Profile::CommonMark,
                    data.as_bytes(),
                    &limits,
                    &NeverCancel,
                    true,
                )
            };
            let refusal = result
                .as_ref()
                .err()
                .and_then(regen_formats::source::Refusal::of);
            assert!(
                matches!((&result, refusal), (Err(e), Some(r))
                    if e.code == "limit_exceeded" && e.message == r.what
                        && (r.limit, r.allowed) == expected && r.observed > r.allowed),
                "{result:?}: {refusal:?}"
            );
        }
    }
}

#[test]
fn nesting_is_refused_at_its_limit_with_its_four_parts() {
    let source = format!("{}a\n", "> ".repeat(100));
    let error = regen_formats::markdown::Document::parse(
        source.as_bytes(),
        regen_formats::markdown::Frontmatter::None,
        &Limits::bounded(),
    )
    .err();
    assert_eq!(
        error
            .as_ref()
            .map(|e| (e.code, e.message.as_str(), e.offset)),
        Some(("limit_exceeded", "CommonMark nesting", Some(128)))
    );
    assert_eq!(
        error
            .as_ref()
            .and_then(regen_formats::source::Refusal::of)
            .map(|r| (r.limit, r.observed, r.allowed)),
        Some(("depth", 65, 64))
    );
}

#[test]
fn a_parser_tree_beyond_the_budget_is_refused_before_it_is_built() {
    // Nesting that the parser would build in full before its first event is charged first: under a small
    // budget it is refused for memory, with the bytes the tree would need, and no tree is built.
    let source = ">".repeat(1_000_000);
    let mut limits = Limits::bounded();
    limits.memory_bytes = 64 * 1024 * 1024;
    #[cfg(debug_assertions)]
    let before = regen_formats::markdown::parser_constructions();
    let error = regen_formats::markdown::Document::parse(
        source.as_bytes(),
        regen_formats::markdown::Frontmatter::None,
        &limits,
    )
    .err();
    #[cfg(debug_assertions)]
    assert_eq!(regen_formats::markdown::parser_constructions(), before);
    assert_eq!(
        error.as_ref().map(|e| (e.code, e.message.as_str())),
        Some(("limit_exceeded", "CommonMark parser tree"))
    );
    let refusal = error.as_ref().and_then(regen_formats::source::Refusal::of);
    assert!(
        refusal.is_some_and(|r| r.limit == "memory_bytes" && r.observed > r.allowed),
        "{refusal:?}"
    );
}

#[cfg(all(feature = "yaml", feature = "toml"))]
#[test]
fn the_format_check_accepts_and_refuses_what_the_reader_does() {
    use regen_formats::{Context, check, markdown::Document};
    let seeds: [(&[u8], Profile); 4] = [
        (
            include_bytes!("../../../examples/transformations/inputs/article.md"),
            Profile::CommonMark,
        ),
        (
            "# A\n\n> - b *c* [d](<e> \"f\")\n>   1. `g`\n\n[h]: i\n\n<div>j</div>\n\n~~~ k\nl\n~~~\n".as_bytes(),
            Profile::CommonMark,
        ),
        (
            b"---\ntitle: a\nlist: [1, 2]\n---\n\n# b\n\n> c\n",
            Profile::YamlFrontmatter,
        ),
        (
            b"+++\ntitle = \"a\"\n[t]\nx = 1\n+++\n\n- b\n- c\n",
            Profile::TomlFrontmatter,
        ),
    ];
    let limits = Limits::bounded().without_unit_ceiling();
    let mode = |profile| match profile {
        Profile::YamlFrontmatter => regen_formats::markdown::Frontmatter::Yaml,
        Profile::TomlFrontmatter => regen_formats::markdown::Frontmatter::Toml,
        _ => regen_formats::markdown::Frontmatter::None,
    };
    let (mut accepted, mut refused) = (0, 0);
    let mut compare = |input: &[u8], profile: Profile| {
        let read = Document::parse_with_cancel(input, mode(profile), &limits, &NeverCancel)
            .map(drop)
            .map_err(|e| (e.code, e.message, e.offset));
        let checked = check(profile, input, &Context::default(), &limits, &NeverCancel)
            .map_err(|e| (e.code, e.message, e.offset));
        assert_eq!(
            checked,
            read,
            "{profile:?} {:?}",
            String::from_utf8_lossy(input)
        );
        if read.is_ok() {
            accepted += 1;
        } else {
            refused += 1;
        }
    };
    let mut random = Mutations(20_261_209);
    for (seed, profile) in seeds {
        for end in (0..=seed.len()).step_by(3) {
            compare(seed.get(..end).unwrap_or_default(), profile);
        }
        for _ in 0..800 {
            let mut bytes = seed.to_vec();
            let at = random.next(bytes.len());
            let pick = b"<>&;\"'=-+*_[]()#`~\n\xff\xc3 ";
            let byte = pick.get(random.next(pick.len())).copied().unwrap_or(b'x');
            match random.next(4) {
                0 => {
                    bytes.remove(at);
                }
                1 => {
                    if let Some(slot) = bytes.get_mut(at) {
                        *slot = byte;
                    }
                }
                2 => bytes.insert(at, byte),
                _ => {
                    let copy =
                        b"> > > > > > > > > > > > > > > > > > > > > > > > > > > > > > > > > > >";
                    bytes.splice(at..at, copy.repeat(random.next(3)));
                }
            }
            compare(&bytes, profile);
        }
    }
    assert!(
        accepted > 1000 && refused > 50,
        "accepted {accepted}, refused {refused}"
    );
}
