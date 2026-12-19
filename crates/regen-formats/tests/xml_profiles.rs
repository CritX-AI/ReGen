// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "xml")]
use regen_core::{NeverCancel, Result, contracts::Limits};
use regen_formats::xml::{Document, Grammar, profile};

fn spell(input: &[u8], from: Grammar, to: Grammar) -> Result<Vec<u8>> {
    profile::serialize(input, from, to, &Limits::bounded(), &NeverCancel)
}

#[test]
fn declarations_are_inert_and_profile_scoped() -> Result<()> {
    for decl in [
        "<!DOCTYPE r>",
        "<!DOCTYPE r SYSTEM '[a]>file'>",
        "<!DOCTYPE r PUBLIC '-//A//EN' 'not-opened'>",
    ] {
        let source = format!("<?xml version='1.0'?>\n{decl}\r\n<r a='1'><![CDATA[]]></r>");
        assert_eq!(
            spell(source.as_bytes(), Grammar::Xml, Grammar::Xml)?,
            format!("{decl}<r a=\"1\"/>").as_bytes()
        );
        assert_eq!(
            Document::parse(source.as_bytes(), &Limits::bounded(), &NeverCancel)
                .err()
                .map(|e| e.code),
            Some("xml_doctype")
        );
    }
    for (input, code, at) in [
        ("<!DOCTYPE r []><r/>", "xml_internal_subset", 12),
        ("<r/><!DOCTYPE r>", "xml_syntax", 4),
        ("<!DOCTYPE r><!DOCTYPE r><r/>", "xml_syntax", 12),
        ("<!DOCTYPE r PUBLIC 'a^b' 's'><r/>", "xml_syntax", 21),
        ("<!DOCTYPE r SYSTEM 'missing'><r>&a;</r>", "xml_entity", 32),
        ("<r xmlns:p=''/>", "xml_namespace", 3),
    ] {
        let failed = spell(input.as_bytes(), Grammar::Xml, Grammar::Xml).err();
        assert_eq!(
            failed.map(|e| (e.code, e.offset)),
            Some((code, Some(at))),
            "{input}"
        );
    }
    Ok(())
}

#[cfg(feature = "xhtml")]
#[test]
fn named_occurrences_retain_their_spelling() -> Result<()> {
    let input = "<x:html title=' &nbsp;' xmlns:x='http://www.w3.org/1999/xhtml'>&Alpha;Α&#x391; &amp;nbsp; <![CDATA[&nbsp;]]> &euro;</x:html>";
    let expected = "<x:html xmlns:x=\"http://www.w3.org/1999/xhtml\" title=\" &nbsp;\">&Alpha;ΑΑ &amp;nbsp; &amp;nbsp; &euro;</x:html>";
    assert_eq!(
        spell(input.as_bytes(), Grammar::Xhtml, Grammar::Xhtml)?,
        expected.as_bytes()
    );
    assert_eq!(
        spell(input.as_bytes(), Grammar::Xhtml, Grammar::Xml)?,
        expected
            .replace("&nbsp;", "&#xA0;")
            .replace("&Alpha;", "&#x391;")
            .replace("&euro;", "&#x20AC;")
            .as_bytes()
    );
    assert_eq!(
        spell(b"<html/>", Grammar::Xml, Grammar::Xhtml)
            .err()
            .map(|e| (e.code, e.offset)),
        Some(("xhtml_root", Some(1)))
    );
    Ok(())
}

#[test]
fn tree_roundtrip() -> Result<()> {
    use regen_formats::xml::tree::{from_json, to_json};
    let limits = Limits::bounded();
    let note = include_bytes!("../../../examples/transformations/inputs/note.xml");
    let expected =
        include_str!("../../../examples/transformations/expected/note-tree.json").trim_end();
    assert_eq!(to_json(note, &limits, &NeverCancel)?, expected.as_bytes());
    assert_eq!(
        from_json(expected.as_bytes(), &limits, &NeverCancel)?,
        spell(note, Grammar::Xml, Grammar::Xml)?
    );
    for (invalid, at) in [
        (r#"{"surprise":[]}"#, 1),
        (r#"{"children":[{"comment":"--"}]}"#, 24),
        (r#"{"children":[1]}"#, 13),
    ] {
        assert_eq!(
            from_json(invalid.as_bytes(), &limits, &NeverCancel)
                .err()
                .map(|e| (e.code, e.offset)),
            Some(("xml_tree", Some(at)))
        );
    }
    Ok(())
}

#[test]
fn miscellaneous_line_ends() -> Result<()> {
    use regen_formats::xml::tree::{from_json, to_json};
    let input = b"<!DOCTYPE\r\nr><!--a\r\nb\rc--><?p a\r\nb\rc?><r/>";
    let limits = Limits::bounded();
    let tree = to_json(input, &limits, &NeverCancel)?;
    assert!(tree.starts_with(br#"{"children":[{"doctype":"<!DOCTYPE\r\nr>"},{"comment":"a\nb\nc"},{"target":"p","instruction":"a\nb\nc"},"#));
    assert_eq!(
        from_json(&tree, &limits, &NeverCancel)?,
        b"<!DOCTYPE\r\nr><r/>"
    );
    Ok(())
}

#[test]
fn tree_refusals_point_into_the_json_input() {
    use regen_formats::xml::tree::from_json;
    // The marker immediately precedes the offending JSON token in each fixture.
    let el = r#"{"name":"r","namespace":"","attributes":[],"children":[]}"#;
    let attr = r#"{"name":"a","namespace":|"urn:wrong","value":"v"}"#;
    let dt = r#"{"doctype":"<!DOCTYPE r>"}"#;
    for marked in [
        r#"|{"children":[]}"#.into(),
        r#"{"children":[|"text"]}"#.into(),
        format!(r#"{{"children":[{el},|{el}]}}"#),
        r#"{"children":[|{"name":"r"}]}"#.into(),
        r#"{"children":[{"name":|"a:b:c","namespace":"","attributes":[],"children":[]}]}"#.into(),
        r#"{"children":[{"target":|"XmL","instruction":""}]}"#.into(),
        r#"{"children":[{"target":|"p:q","instruction":""}]}"#.into(),
        format!(r#"{{"children":[{{"target":|"{}","instruction":""}}]}}"#, "p".repeat(257)),
        r#"{"children":[{"target":"p","instruction":|"a?>b"}]}"#.into(),
        r#"{"children":[{"comment":|"-"}]}"#.into(),
        r#"{"children":[{"doctype":|"<!DOCTYPE r []>"}]}"#.into(),
        r#"{"children":[{"doctype":|"<r/>"}]}"#.into(),
        r#"{"children":[{"doctype":|"<!DOCTYPE r><s/>"}]}"#.into(),
        r#"{"children":[{"comment":|2}]}"#.into(),
        r#"{"children":[{"name":"r","namespace":"","attributes":[|{}],"children":[]}]}"#.into(),
        r#"{"children":[{"name":"r","namespace":"","attributes":[{"name":|"p:a","namespace":"","value":"v"}],"children":[]}]}"#.into(),
        format!(r#"{{"children":[{el},{{"doctype":|"<!DOCTYPE r>"}}]}}"#),
        format!(r#"{{"children":[{dt},{{"doctype":|"<!DOCTYPE r>"}}]}}"#),
        format!(
            r#"{{"children":[{}]}}"#,
            el.replace(
                r#""children":[]"#,
                r#""children":[{"doctype":|"<!DOCTYPE r>"}]"#
            )
        ),
        format!(r#"{{"children":[{}]}}"#, el.replace(r#""r""#, r#"|"p:r""#)),
        format!(
            r#"{{"children":[{}]}}"#,
            el.replace(r#""namespace":"""#, r#""namespace":|"urn:wrong""#)
        ),
        format!(
            r#"{{"children":[{}]}}"#,
            el.replace(r#""attributes":[]"#, &format!(r#""attributes":[{attr}]"#))
        ),
        format!(
            r#"{{"children":[{}]}}"#,
            el.replace(r#""children":[]"#, r#""children":[|"\u0000"]"#)
        ),
        r#"{"children":|{}}"#.into(),
        r#"{"children":[{|"other":1}]}"#.into(),
    ] {
        let at = marked.find('|').map(|i| i as u64);
        let input = marked.replace('|', "");
        let err = from_json(input.as_bytes(), &Limits::bounded(), &NeverCancel).err();
        assert_eq!(
            err.map(|e| (e.code, e.offset)),
            Some(("xml_tree", at)),
            "{marked}"
        );
    }
}

#[test]
fn discontinuous_text_has_no_contiguous_source_span() -> Result<()> {
    let input = b"\xef\xbb\xbf<r>a<!--x-->b<?p?>c<s/><![CDATA[<!--]]>d</r>";
    let mut bom = None;
    let mut text = Vec::new();
    regen_formats::source_units(
        regen_formats::Profile::Xml,
        input,
        "input",
        &Limits::bounded(),
        &NeverCancel,
        |u| {
            match u.path.last().map(|p| p.0) {
                Some("bom") => bom = u.span.map(|s| (s.start, s.end)),
                Some("text") => text.push(u.span.map(|s| (s.start, s.end))),
                _ => (),
            }
            Ok(())
        },
    )?;
    assert_eq!(bom, Some((0, 3)));
    assert_eq!(text, [None, Some((26, 43))]);
    Ok(())
}

#[test]
fn tree_depth_counts_json_containers() -> Result<()> {
    use regen_formats::xml::tree::{from_json, to_json};
    let limits = Limits::bounded();
    for (last, attr, attributes) in [
        (31, "", ""),
        (30, " a='v'", r#"{"name":"a","namespace":"","value":"v"}"#),
        (
            30,
            " xmlns:p='u'",
            r#"{"name":"xmlns:p","namespace":"http://www.w3.org/2000/xmlns/","value":"u"}"#,
        ),
    ] {
        for depth in [last, last + 1] {
            let xml = format!(
                "{}<r{attr}/>{}",
                "<r>".repeat(depth - 1),
                "</r>".repeat(depth - 1)
            );
            let prefix = r#"{"name":"r","namespace":"","attributes":[],"children":["#;
            let json = format!(
                r#"{{"children":[{}{{"name":"r","namespace":"","attributes":[{attributes}],"children":[]}}{}]}}"#,
                prefix.repeat(depth - 1),
                "]}".repeat(depth - 1)
            );
            let forward = to_json(xml.as_bytes(), &limits, &NeverCancel);
            let reverse = from_json(json.as_bytes(), &limits, &NeverCancel);
            if depth == last {
                assert_eq!(forward?, json.as_bytes());
                assert_eq!(reverse?, spell(xml.as_bytes(), Grammar::Xml, Grammar::Xml)?);
            } else {
                for result in [forward, reverse] {
                    assert_eq!(result.err().map(|e| e.code), Some("limit_exceeded"));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn document_and_tree_bounds() -> std::fmt::Result {
    use regen_formats::xml::tree::{from_json, to_json};
    use std::fmt::Write;
    let limits = Limits::bounded();
    let mut attrs = String::new();
    for i in 0..65 {
        write!(attrs, " a{i}='v'")?;
    }
    let xml = format!("<r{attrs}/>");
    let name = "n".repeat(257);
    let long = format!("<{name}/>");
    let deep = format!("{}{}", "<r>".repeat(65), "</r>".repeat(65));
    for (input, at) in [
        (&xml, xml.find("a64")),
        (&long, Some(1)),
        (&deep, Some(64 * 3)),
    ] {
        for result in [
            spell(input.as_bytes(), Grammar::Xml, Grammar::Xml),
            to_json(input.as_bytes(), &limits, &NeverCancel),
        ] {
            assert_eq!(
                result.err().map(|e| (e.code, e.offset)),
                Some(("limit_exceeded", at.map(|i| i as u64)))
            );
        }
    }
    let fields = (0..65)
        .map(|i| format!(r#"{{"name":"a{i}","namespace":"","value":"v"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let tree = format!(
        r#"{{"children":[{{"name":"r","namespace":"","attributes":[{fields}],"children":[]}}]}}"#
    );
    assert_eq!(
        from_json(tree.as_bytes(), &limits, &NeverCancel)
            .err()
            .map(|e| (e.code, e.offset)),
        Some((
            "limit_exceeded",
            tree.find(r#"{"name":"a64""#).map(|i| i as u64)
        ))
    );
    let long = format!(
        r#"{{"children":[{{"name":"{name}","namespace":"","attributes":[],"children":[]}}]}}"#
    );
    assert_eq!(
        from_json(long.as_bytes(), &limits, &NeverCancel)
            .err()
            .map(|e| (e.code, e.offset)),
        Some(("xml_tree", Some(21)))
    );
    Ok(())
}

#[test]
fn document_refusals_are_located_and_declared() {
    use regen_formats::{Profile, rules};
    let table = rules::adapter("same-profile", Profile::Xml, Profile::Xml);
    for (bytes, code, at) in [
        (b"<?xml version='1.1'?><r/>".as_slice(), "xml_version", 15),
        (
            b"<?xml version='1.0' encoding='latin1'?><r/>",
            "xml_encoding",
            30,
        ),
        (b"<r>\xff</r>", "utf8", 3),
        (b"<a:r/>", "xml_namespace", 1),
        (b"<r>&absent;</r>", "xml_entity", 3),
        (b"<r>&#0;</r>", "xml_character", 3),
        (b"<r></s>", "xml_syntax", 3),
        (b"<!DOCTYPE r []><r/>", "xml_internal_subset", 12),
    ] {
        let error = spell(bytes, Grammar::Xml, Grammar::Xml).err();
        assert_eq!(error.map(|e| (e.code, e.offset)), Some((code, Some(at))));
        assert!(table.and_then(|t| t.refusal(code)).is_some());
    }
    let oversized = format!("<r>é&{};</r>", "n".repeat(257));
    assert_eq!(
        spell(oversized.as_bytes(), Grammar::Xml, Grammar::Xml)
            .err()
            .map(|e| (e.code, e.offset)),
        Some(("limit_exceeded", Some(6)))
    );
    assert!(table.and_then(|t| t.refusal("limit_exceeded")).is_some());
}

#[cfg(feature = "xhtml")]
#[test]
fn only_actual_named_references_are_entity_units() -> Result<()> {
    use regen_formats::{Profile, source_units};
    let input=br#"<html xmlns="http://www.w3.org/1999/xhtml" title="&nbsp;">&Alpha;<![CDATA[&euro;]]><!--&euro;--><?p &euro;?>&amp;euro;</html>"#;
    let mut names = Vec::new();
    source_units(
        Profile::Xhtml,
        input,
        "input",
        &Limits::bounded(),
        &NeverCancel,
        |u| {
            if u.path.last().is_some_and(|p| p.0 == "named-entity")
                && let Some(r) = u.span
            {
                let start = usize::try_from(r.start).ok();
                let end = usize::try_from(r.end).ok();
                names.extend(start.zip(end).and_then(|(s, e)| input.get(s..e)));
            }
            Ok(())
        },
    )?;
    assert_eq!(names, [b"&nbsp;".as_slice(), b"&Alpha;"]);
    Ok(())
}

/// A pseudo-random sequence for the mutation tests: the same inputs on every run.
struct Mutations(u64);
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
fn the_format_check_accepts_and_refuses_what_the_reader_does() {
    use regen_formats::{Context, Profile, check};
    let seeds: [&[u8]; 3] = [
        b"\xef\xbb\xbf<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE a:r>\n<!-- c --><a:r xmlns:a=\"urn:a\" xmlns=\"urn:d\" a:x=\"&lt;1&#10;\" y='\"'>\n  <e>t&amp;&#x263A;<![CDATA[<c>]]]]><![CDATA[>]]></e><?pi d?><f xml:lang=\"en\" xmlns:b=\"urn:b\" b:y=\"2\"/>\r\n</a:r>\n",
        include_bytes!("../../../examples/transformations/inputs/note.xml"),
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p title=\"x&nbsp;y\">&Alpha;<b>t</b>&amp;</p></body></html>",
    ];
    let limits = Limits::bounded().without_unit_ceiling();
    let mut grammars = vec![(Profile::Xml, Grammar::Xml)];
    #[cfg(feature = "xhtml")]
    grammars.push((Profile::Xhtml, Grammar::Xhtml));
    let (mut accepted, mut refused) = (0, 0);
    let mut compare = |input: &[u8]| {
        for (profile, grammar) in &grammars {
            let read = Document::with_grammar(input, &limits, &NeverCancel, *grammar)
                .map(drop)
                .map_err(|e| (e.code, e.message, e.offset));
            let checked = check(*profile, input, &Context::default(), &limits, &NeverCancel)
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
        }
    };
    let mut random = Mutations(20_261_209);
    for seed in seeds {
        for end in 0..=seed.len() {
            compare(seed.get(..end).unwrap_or_default());
        }
        for _ in 0..1500 {
            let mut bytes = seed.to_vec();
            let at = random.next(bytes.len());
            let pick = b"<>&;\"'=/?![]-:x \n\x00\xff#";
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
                    let end = (at + random.next(24)).min(bytes.len());
                    let copy = bytes.get(at..end).unwrap_or_default().to_vec();
                    bytes.splice(at..at, copy);
                }
            }
            compare(&bytes);
        }
    }
    assert!(
        accepted > 50 && refused > 1000,
        "accepted {accepted}, refused {refused}"
    );
}

#[test]
fn the_first_character_outside_char_is_found_without_decoding() {
    // The byte scan against the character test of production [2], on every kind of character it separates.
    let pieces = [
        "a",
        "\t",
        "\n",
        "\r",
        "\u{0}",
        "\u{1}",
        "\u{1f}",
        " ",
        "\u{7f}",
        "\u{80}",
        "\u{9f}",
        "é",
        "\u{d7ff}",
        "\u{e000}",
        "\u{fefe}",
        "\u{fdd0}",
        "\u{fffd}",
        "\u{fffe}",
        "\u{ffff}",
        "\u{ef}",
        "\u{fbf}",
        "\u{10000}",
        "\u{10ffff}",
        "\u{efbf}",
        "ﾾ",
    ];
    let expected = |text: &str| {
        text.char_indices()
            .find(|(_, c)| !regen_formats::xml::is_char(*c))
            .map(|(at, _)| at)
    };
    let mut random = Mutations(7);
    for _ in 0..20_000 {
        let text: String = (0..random.next(40))
            .filter_map(|_| pieces.get(random.next(pieces.len())).copied())
            .collect();
        assert_eq!(
            regen_formats::xml::first_illegal(&text),
            expected(&text),
            "{text:?}"
        );
    }
}

#[test]
fn an_element_depth_refusal_comes_at_the_limit_with_its_four_parts() {
    // A document far deeper than the limit is refused where the limit is passed, not after it is read.
    let input = "<a>".repeat(1_000_000);
    let error = Document::with_grammar(
        input.as_bytes(),
        &Limits::bounded(),
        &NeverCancel,
        Grammar::Xml,
    )
    .err();
    assert_eq!(
        error
            .as_ref()
            .map(|e| (e.code, e.message.as_str(), e.offset)),
        Some(("limit_exceeded", "XML element depth", Some(64 * 3)))
    );
    let refusal = error.as_ref().and_then(regen_formats::source::Refusal::of);
    assert_eq!(
        refusal.map(|r| (r.limit, r.observed, r.allowed)),
        Some(("depth", 65, 64))
    );
}
