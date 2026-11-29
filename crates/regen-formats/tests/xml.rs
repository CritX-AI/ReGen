// SPDX-License-Identifier: Apache-2.0
//! The XML reader and canonical writer of the ReqIF profile, held to the subset the module states:
//! what is accepted and how it is normalized, each refusal with its code, the bounds, and that
//! malformed input ends in a refusal and never in a panic or a loop.
//!
//! The inputs are written for these tests. They show that the reader does what its table says on them;
//! they are no conformance suite of XML, and no other parser is consulted here.
#![cfg(feature = "reqif")]
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::xml::{self, Child, Document, Token, Tokenizer, Writer};

fn parse(input: &str) -> regen_core::Result<Document<'_>> {
    Document::parse(input.as_bytes(), &Limits::bounded(), &NeverCancel)
}
fn code(input: &str) -> &'static str {
    match parse(input) {
        Ok(_) => "accepted",
        Err(error) => error.code,
    }
}
fn tokens(input: &[u8]) -> regen_core::Result<Vec<Token<'_>>> {
    let mut reader = Tokenizer::new(input, &Limits::bounded(), &NeverCancel)?;
    let mut found = Vec::new();
    while let Some(token) = reader.next()? {
        found.push(token);
    }
    Ok(found)
}
/// The text of an element's only child.
fn text<'d>(document: &'d Document<'_>, element: usize) -> &'d str {
    match document.element(element).children.as_slice() {
        [Child::Text(text)] => &document.text(*text).value,
        other => panic!("not one text: {other:?}"),
    }
}

#[test]
fn accepts_the_subset_and_normalizes_as_stated() {
    // A BOM, a declaration with every pseudo-attribute, both quotes, a comment, a processing instruction, CDATA, references.
    let input = "\u{feff}<?xml version='1.0' encoding=\"utf-8\" standalone = 'no' ?>\n<!-- prolog -->\n<?style sheet?>\n<root a='1' b=\"two\"><child>x &lt; y &amp;&amp; &#65;&#x42;&apos;&quot;&gt;</child><![CDATA[<raw> & ]]]]><![CDATA[>]]><empty/></root>\n<!-- epilog --> ";
    let document = parse(input).unwrap();
    let root = document.element(document.root());
    assert_eq!(
        (
            root.local,
            root.namespace,
            root.attributes.len(),
            root.children.len()
        ),
        ("root", 0, 2, 3)
    );
    assert_eq!(
        (
            root.attributes[0].local,
            root.attributes[0].value.as_ref(),
            root.attributes[1].value.as_ref()
        ),
        ("a", "1", "two")
    );
    let [
        Child::Element(child),
        Child::Text(raw),
        Child::Element(empty),
    ] = root.children[..]
    else {
        panic!("{:?}", root.children)
    };
    assert_eq!(text(&document, child), "x < y && AB'\">");
    // Two CDATA sections side by side are one text: the only way to spell ]]> in character data.
    assert_eq!(document.text(raw).value, "<raw> & ]]>");
    assert!(document.element(empty).children.is_empty());
    // Spans are byte offsets into the input, the BOM included.
    assert_eq!(&input[root.tag.clone()], "<root a='1' b=\"two\">");
    assert_eq!(
        &input[root.span.clone()],
        &input[input.find("<root").unwrap()..input.find("</root>").unwrap() + 7]
    );
    assert_eq!(&input[root.attributes[1].span.clone()], "two");

    // 2.11: CR LF and a lone CR are one LF in character data and in a CDATA section; a referenced CR stays.
    let document = parse("<r>a\r\nb\rc&#13;d<![CDATA[e\r\nf]]></r>").unwrap();
    assert_eq!(text(&document, 0), "a\nb\nc\rde\nf");
    // 3.3.3: each white space character of an attribute value is a space, CR LF one; a referenced one stays.
    let document = parse("<r a=' x\ty\r\nz\n&#9;&#10;&#13; '/>").unwrap();
    assert_eq!(document.element(0).attributes[0].value, " x y z \t\n\r ");
    // Text that a comment or a processing instruction separates is one text.
    let document = parse("<r>a<!-- c -->b<?p i?>c</r>").unwrap();
    assert_eq!(text(&document, 0), "abc");
    // Names follow the Fifth Edition: letters beyond ASCII start a name, U+00B7 continues one.
    let document = parse("<él·ment ñ='1'/>").unwrap();
    assert_eq!(
        (
            document.element(0).local,
            document.element(0).attributes[0].local
        ),
        ("él·ment", "ñ")
    );
    // The pull reader yields every piece with its bytes, the white space outside the root included.
    let found = tokens(b"<?xml version=\"1.0\"?> <a><!--c--><b/>t</a>\n").unwrap();
    let kinds: Vec<&str> = found
        .iter()
        .map(|token| match token {
            Token::Declaration { .. } => "declaration",
            Token::Space { .. } => "space",
            Token::Start { empty: true, .. } => "empty",
            Token::Start { .. } => "start",
            Token::Comment { .. } => "comment",
            Token::Text { .. } => "text",
            Token::End { .. } => "end",
            Token::CData { .. } => "cdata",
            Token::Instruction { .. } => "instruction",
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "declaration",
            "space",
            "start",
            "comment",
            "empty",
            "text",
            "end",
            "space"
        ]
    );
    assert_eq!(
        found.iter().map(|token| token.span().len()).sum::<usize>(),
        43,
        "the tokens cover every byte once"
    );
}

#[test]
fn resolves_namespaces() {
    let input = "<a:root xmlns:a='urn:a' xmlns='urn:d' xml:lang='en' a:x='1' x='2'><inner xmlns:b='urn:b'><b:leaf xmlns=''><bare/></b:leaf></inner><a:again xmlns:a='urn:other'/></a:root>";
    let document = parse(input).unwrap();
    let name = |element: usize| {
        (
            document
                .namespace_name(document.element(element).namespace)
                .to_owned(),
            document.element(element).local,
        )
    };
    assert_eq!(name(0), ("urn:a".to_owned(), "root"));
    // The default namespace applies to elements and not to attributes; xml is bound by definition.
    let attributes: Vec<(&str, &str)> = document
        .element(0)
        .attributes
        .iter()
        .map(|attribute| {
            (
                document.namespace_name(attribute.namespace),
                attribute.local,
            )
        })
        .collect();
    assert_eq!(
        attributes,
        [(xml::XML_NAMESPACE, "lang"), ("urn:a", "x"), ("", "x")]
    );
    assert_eq!(name(1), ("urn:d".to_owned(), "inner"));
    assert_eq!(name(2), ("urn:b".to_owned(), "leaf"));
    // xmlns="" undeclares the default namespace for the element and what it holds.
    assert_eq!(name(3), (String::new(), "bare"));
    // A prefix is rebound inside and the binding ends with the element.
    assert_eq!(name(4), ("urn:other".to_owned(), "again"));
    let scope = document.in_scope(3);
    assert_eq!(
        scope
            .iter()
            .map(|(prefix, namespace)| (*prefix, document.namespace_name(*namespace)))
            .collect::<Vec<_>>(),
        [("", ""), ("a", "urn:a"), ("b", "urn:b")]
    );
    // The same expanded name through two prefixes is one attribute twice.
    assert_eq!(
        code("<r xmlns:a='urn:n' xmlns:b='urn:n' a:x='1' b:x='2'/>"),
        "xml_namespace"
    );
    assert_eq!(
        code("<r xmlns:a='urn:n' xmlns:b='urn:m' a:x='1' b:x='2'/>"),
        "accepted"
    );
    // Declaring xml as what it is by definition is allowed and changes nothing.
    assert_eq!(
        code("<r xmlns:xml='http://www.w3.org/XML/1998/namespace' xml:space='preserve'/>"),
        "accepted"
    );
}

#[test]
fn every_refusal_has_its_code() {
    let cases: &[(&str, &str)] = &[
        // No document type declaration in any form: no internal subset, no entity declaration, no default attribute.
        ("<!DOCTYPE r><r/>", "xml_doctype"),
        (
            "<!DOCTYPE r SYSTEM \"http://example.invalid/r.dtd\"><r/>",
            "xml_doctype",
        ),
        ("<!DOCTYPE r [<!ENTITY e \"x\">]><r>&e;</r>", "xml_doctype"),
        (
            "<?xml version=\"1.0\"?>\n<!DOCTYPE r [<!ENTITY % p SYSTEM \"file:///etc/passwd\"> %p;]><r/>",
            "xml_doctype",
        ),
        // No entity beyond the five predefined ones, in content or in an attribute value.
        ("<r>&nbsp;</r>", "xml_entity"),
        ("<r a='&e;'/>", "xml_entity"),
        ("<r>&LT;</r>", "xml_entity"),
        // Namespaces.
        ("<a:r/>", "xml_namespace"),
        ("<r a:x='1'/>", "xml_namespace"),
        ("<r xmlns:xml='urn:other'/>", "xml_namespace"),
        ("<r xmlns:xmlns='urn:other'/>", "xml_namespace"),
        (
            "<r xmlns:a='http://www.w3.org/XML/1998/namespace'/>",
            "xml_namespace",
        ),
        (
            "<r xmlns='http://www.w3.org/2000/xmlns/'/>",
            "xml_namespace",
        ),
        ("<r xmlns:a=''/>", "xml_namespace"),
        ("<a:b:c xmlns:a='urn:a'/>", "xml_namespace"),
        ("<:r/>", "xml_namespace"),
        ("<r xmlns:a='urn:a' a:='1'/>", "xml_namespace"),
        ("<r xmlns:a='urn:a'><a:1x/></r>", "xml_namespace"),
        ("<xmlns:r xmlns:a='urn:a'/>", "xml_namespace"),
        ("<r><?a:b c?></r>", "xml_namespace"),
        // Characters.
        ("<r>\u{1}</r>", "xml_character"),
        ("<r a='\u{b}'/>", "xml_character"),
        ("<r>\u{ffff}</r>", "xml_character"),
        ("<r><!-- \u{0} --></r>", "xml_character"),
        ("<r>&#0;</r>", "xml_character"),
        ("<r>&#x1F;</r>", "xml_character"),
        ("<r>&#xD800;</r>", "xml_character"),
        ("<r>&#xFFFE;</r>", "xml_character"),
        ("<r>&#99999999999999999999;</r>", "xml_character"),
        ("<r>a ]]> b</r>", "xml_character"),
        ("<r><!-- a -- b --></r>", "xml_character"),
        ("<r><!-- a ---></r>", "xml_character"),
        // Every other well-formedness error.
        ("", "xml_syntax"),
        ("   ", "xml_syntax"),
        ("text", "xml_syntax"),
        ("<r>", "xml_syntax"),
        ("<r></s>", "xml_syntax"),
        ("</r>", "xml_syntax"),
        ("<r/><s/>", "xml_syntax"),
        ("<r/>text", "xml_syntax"),
        ("text<r/>", "xml_syntax"),
        ("<r/>&amp;", "xml_syntax"),
        ("<r/><![CDATA[x]]>", "xml_syntax"),
        ("<r a='1' a='2'/>", "xml_syntax"),
        ("<r a='<'/>", "xml_syntax"),
        ("<r a=1/>", "xml_syntax"),
        ("<r a/>", "xml_syntax"),
        ("<r a='1'b='2'/>", "xml_syntax"),
        ("<r a='1/>", "xml_syntax"),
        ("<r", "xml_syntax"),
        ("<r/", "xml_syntax"),
        ("< r/>", "xml_syntax"),
        ("<1r/>", "xml_syntax"),
        ("<r>&amp</r>", "xml_syntax"),
        ("<r>& </r>", "xml_syntax"),
        ("<r>&#;</r>", "xml_syntax"),
        ("<r>&#x;</r>", "xml_syntax"),
        ("<r>&#xG;</r>", "xml_syntax"),
        ("<r><!-- open</r>", "xml_syntax"),
        ("<r><![CDATA[open</r>", "xml_syntax"),
        ("<r><?open</r>", "xml_syntax"),
        ("<r><?pi?x</r>", "xml_syntax"),
        ("<r><!ELEMENT r ANY></r>", "xml_syntax"),
        ("<!ENTITY e 'x'><r/>", "xml_syntax"),
        (" <?xml version=\"1.0\"?><r/>", "xml_syntax"),
        ("<r><?xml version=\"1.0\"?></r>", "xml_syntax"),
        ("<?XML version=\"1.0\"?><r/>", "xml_syntax"),
        ("<?xml?><r/>", "xml_syntax"),
        ("<?xml encoding=\"UTF-8\"?><r/>", "xml_syntax"),
        (
            "<?xml version=\"1.0\" standalone=\"maybe\"?><r/>",
            "xml_syntax",
        ),
        (
            "<?xml version=\"1.0\" standalone=\"yes\" encoding=\"UTF-8\"?><r/>",
            "xml_syntax",
        ),
        ("<?xml version=\"1.0\" encoding=\"\"?><r/>", "xml_syntax"),
        (
            "<?xml version=\"1.0\"encoding=\"UTF-8\"?><r/>",
            "xml_syntax",
        ),
        // Version and encoding.
        ("<?xml version=\"1.1\"?><r/>", "xml_version"),
        ("<?xml version=\"2.0\"?><r/>", "xml_version"),
        (
            "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><r/>",
            "xml_encoding",
        ),
        (
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?><r/>",
            "xml_encoding",
        ),
    ];
    for (input, expected) in cases {
        let error = parse(input)
            .err()
            .unwrap_or_else(|| panic!("{input:?} is accepted"));
        assert_eq!(
            (error.code, error.disposition),
            (*expected, Disposition::InvalidInput),
            "{input:?}: {}",
            error.message
        );
        // Every refusal is located inside the input.
        assert!(
            error
                .offset
                .is_some_and(|offset| offset as usize <= input.len()),
            "{input:?}: {:?}",
            error.offset
        );
    }
    // Bytes that are not UTF-8, UTF-16 with its byte order mark among them.
    for input in [
        b"<r>\xff</r>".as_slice(),
        b"\xff\xfe<\x00r\x00/\x00>\x00",
        b"<r>\xed\xa0\x80</r>",
    ] {
        let error = Document::parse(input, &Limits::bounded(), &NeverCancel).unwrap_err();
        assert_eq!(
            (error.code, error.disposition),
            ("utf8", Disposition::InvalidInput)
        );
    }
    // The offset names the place: the reference, the second root, the unbound prefix.
    for (input, at) in [
        ("<r>ab&nbsp;</r>", 5),
        ("<r/>\n<s/>", 5),
        ("<r><a:b/></r>", 4),
        ("<r>\n\u{1}</r>", 4),
    ] {
        assert_eq!(parse(input).unwrap_err().offset, Some(at), "{input:?}");
    }
}

#[test]
fn bounds_are_limits_and_not_syntax() {
    let nested = |depth: usize| format!("{}{}", "<e>".repeat(depth), "</e>".repeat(depth));
    assert!(parse(&nested(64)).is_ok());
    let error = parse(&nested(65)).unwrap_err();
    assert_eq!(
        (error.code, error.disposition),
        ("limit_exceeded", Disposition::LimitExceeded)
    );
    // Depth is the smaller of the reader's bound and the caller's.
    let mut shallow = Limits::bounded();
    shallow.depth = 3;
    assert!(Document::parse(nested(3).as_bytes(), &shallow, &NeverCancel).is_ok());
    assert_eq!(
        Document::parse(nested(4).as_bytes(), &shallow, &NeverCancel)
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
    // An empty element at the bound counts like any other.
    assert_eq!(
        parse(&format!("{}<e/>{}", "<e>".repeat(64), "</e>".repeat(64)))
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
    let attributes = |count: usize| {
        format!(
            "<e {}/>",
            (0..count)
                .map(|index| format!("a{index}='v'"))
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    assert!(parse(&attributes(64)).is_ok());
    assert_eq!(parse(&attributes(65)).unwrap_err().code, "limit_exceeded");
    assert!(parse(&format!("<{}/>", "n".repeat(256))).is_ok());
    assert_eq!(
        parse(&format!("<{}/>", "n".repeat(257))).unwrap_err().code,
        "limit_exceeded"
    );
    assert_eq!(
        parse(&format!("<e {}='v'/>", "n".repeat(257)))
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
    assert_eq!(
        parse(&format!("<e>&{};</e>", "n".repeat(300)))
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
    // Storage is charged as the document grows: many small elements exceed a small memory limit, the input alone does not.
    let mut small = Limits::bounded();
    small.memory_bytes = 64 * 1024;
    let many = format!("<r>{}</r>", "<e a='1'/>".repeat(2000));
    assert!(many.len() < 64 * 1024 - 4096);
    assert_eq!(
        Document::parse(many.as_bytes(), &small, &NeverCancel)
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
    assert!(
        Tokenizer::new(many.as_bytes(), &small, &NeverCancel).is_ok(),
        "the pull reader keeps only the open names"
    );
    // An input larger than the admitted size is refused before it is read.
    small.memory_bytes = 8 * 1024;
    assert_eq!(
        Document::parse(many.as_bytes(), &small, &NeverCancel)
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
    // Nothing is expanded: a decoded text is never longer than its source.
    let document = parse("<r a='&lt;&#x41;&amp;'>&#65;&#x1F600;&quot;</r>").unwrap();
    assert!(
        document.element(0).attributes[0].value.len() <= "&lt;&#x41;&amp;".len()
            && text(&document, 0).len() <= "&#65;&#x1F600;&quot;".len()
    );
    // Cancellation is honoured between tokens.
    struct Cancelled;
    impl Cancellation for Cancelled {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert_eq!(
        Document::parse(b"<r/>", &Limits::bounded(), &Cancelled)
            .unwrap_err()
            .code,
        "cancelled"
    );
}

/// A small deterministic generator: the mutations below are the same on every run.
struct Sequence(u64);
impl Sequence {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % below.max(1)
    }
}
#[test]
fn malformed_input_is_refused_and_never_panics() {
    let seeds: [&[u8]; 4] = [
        b"\xef\xbb\xbf<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<!-- c --><a:r xmlns:a=\"urn:a\" xmlns=\"urn:d\" a:x=\"&lt;1&#10;\" y='\"'>\n  <e>t&amp;&#x263A;<![CDATA[<c>]]]]><![CDATA[>]]></e><?pi d?><f xml:lang=\"en\"/>\r\n</a:r>\n<!-- end -->",
        include_bytes!("../../../examples/transformations/inputs/requirements/reqif/values.reqif"),
        include_bytes!("../../../examples/transformations/inputs/requirements/reqif/minimal.reqif"),
        "<r é='ü'>\u{10000}\u{fffd}<ä·b/></r>".as_bytes(),
    ];
    let limits = Limits::bounded();
    let check = |input: &[u8]| {
        // Either a document or one typed refusal; the tokenizer and the tree agree on which.
        let tree = Document::parse(input, &limits, &NeverCancel);
        let pulled = tokens(input);
        if let Err(error) = &tree {
            assert!(
                matches!(
                    error.disposition,
                    Disposition::InvalidInput | Disposition::LimitExceeded
                ),
                "{:?}",
                error
            );
            assert!(
                error.code.starts_with("xml_") || matches!(error.code, "utf8" | "limit_exceeded"),
                "{}",
                error.code
            );
            assert!(
                error
                    .offset
                    .is_none_or(|offset| offset as usize <= input.len())
            );
        }
        // What only the tree checks is namespaces: the tokenizer accepts those inputs.
        match (&tree, &pulled) {
            (Ok(_), Err(error)) => panic!(
                "the tree accepts what the tokenizer refuses: {}",
                error.code
            ),
            (Err(error), Ok(_)) => assert_eq!(error.code, "xml_namespace"),
            _ => {}
        }
        tree.is_ok()
    };
    let (mut accepted, mut refused) = (0, 0);
    let mut count = |ok: bool| if ok { accepted += 1 } else { refused += 1 };
    let mut random = Sequence(20261111);
    for seed in seeds {
        assert!(check(seed), "the seed is well-formed");
        // Every prefix of a small seed, and prefixes of the larger ones at a step.
        let step = if seed.len() < 1024 { 1 } else { 37 };
        for end in (0..seed.len()).step_by(step) {
            count(check(&seed[..end]));
        }
        // One byte removed, replaced or inserted; a span removed; a span doubled.
        for _ in 0..600 {
            let mut bytes = seed.to_vec();
            let at = random.next(bytes.len());
            match random.next(5) {
                0 => {
                    bytes.remove(at);
                }
                1 => bytes[at] = b"<>&;\"'=/?![]-:x \n\x00\xff#"[random.next(20)],
                2 => bytes.insert(at, b"<>&;\"'=/?![]-:x \n\x00\xff#"[random.next(20)]),
                3 => {
                    let end = (at + random.next(24)).min(bytes.len());
                    bytes.drain(at..end);
                }
                _ => {
                    let end = (at + random.next(24)).min(bytes.len());
                    let copy = bytes[at..end].to_vec();
                    bytes.splice(at..at, copy);
                }
            }
            count(check(&bytes));
        }
    }
    // The population is stated: the test is no claim beyond these inputs.
    assert!(
        accepted > 20 && refused > 1000,
        "accepted {accepted}, refused {refused}"
    );
}

#[test]
fn the_writer_spells_canonically_and_a_subtree_stands_on_its_own() {
    let mut writer = Writer::new(1024);
    writer.raw("<e").unwrap();
    writer
        .attribute("a", "x & <y> \"q\" 'r'\t\n\r end")
        .unwrap();
    writer.raw(">").unwrap();
    writer.text("x & <y> \"q\" ]]>\t\n\r end").unwrap();
    writer.raw("</e>").unwrap();
    let written = String::from_utf8(writer.finish()).unwrap();
    assert_eq!(
        written,
        "<e a=\"x &amp; &lt;y&gt; &quot;q&quot; 'r'&#x9;&#xA;&#xD; end\">x &amp; &lt;y&gt; \"q\" ]]&gt;\t\n&#xD; end</e>"
    );
    // What was written is read back as it was given: tab, line feed and carriage return survive in both places.
    let document = parse(&written).unwrap();
    assert_eq!(
        document.element(0).attributes[0].value,
        "x & <y> \"q\" 'r'\t\n\r end"
    );
    assert_eq!(text(&document, 0), "x & <y> \"q\" ]]>\t\n\r end");
    // The bound is the caller's.
    let mut bounded = Writer::new(4);
    assert_eq!(bounded.raw("12345").unwrap_err().code, "limit_exceeded");

    // A subtree carries the bindings in scope that the assumed context does not make, sorted; attributes by expanded name.
    let input = "<host xmlns='urn:host' xmlns:x='urn:x' xmlns:unused='urn:u'><!-- c --><x:unit z='1' x:b='2' a='3'><x:inner xmlns:x='urn:x'>t &amp; u</x:inner><plain xmlns=''/><?pi?></x:unit></host>";
    let document = parse(input).unwrap();
    let canonical = |document: &Document<'_>, element: usize, assumed: &[(&str, &str)]| {
        let mut out = Writer::new(4096);
        document.canonical(element, assumed, &mut out).unwrap();
        String::from_utf8(out.finish()).unwrap()
    };
    let unit = canonical(&document, 1, &[("", "urn:host")]);
    assert_eq!(
        unit,
        "<x:unit xmlns:unused=\"urn:u\" xmlns:x=\"urn:x\" a=\"3\" z=\"1\" x:b=\"2\"><x:inner>t &amp; u</x:inner><plain xmlns=\"\"/></x:unit>"
    );
    // Under another context the default namespace is stated too; a binding the context makes is left out.
    assert_eq!(
        canonical(&document, 1, &[("x", "urn:x")]),
        "<x:unit xmlns=\"urn:host\" xmlns:unused=\"urn:u\" a=\"3\" z=\"1\" x:b=\"2\"><x:inner>t &amp; u</x:inner><plain xmlns=\"\"/></x:unit>"
    );
    // Canonical spelling is a fixed point: read inside the assumed context, the unit is written as it stands.
    let wrapped = format!("<host xmlns='urn:host'>{unit}</host>");
    assert_eq!(
        canonical(&parse(&wrapped).unwrap(), 1, &[("", "urn:host")]),
        unit
    );
    // An element of no namespace under a default namespace says so.
    let document = parse("<host xmlns:p='urn:p'><p:unit><bare/></p:unit></host>").unwrap();
    assert_eq!(
        canonical(&document, 1, &[("", "urn:host")]),
        "<p:unit xmlns=\"\" xmlns:p=\"urn:p\"><bare/></p:unit>"
    );
}
