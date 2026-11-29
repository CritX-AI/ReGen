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
