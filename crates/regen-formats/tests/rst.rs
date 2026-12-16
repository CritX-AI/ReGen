// SPDX-License-Identifier: Apache-2.0
//! The reStructuredText block and inline reader (`rst-docutils023-blocks`: no configuration, every directive
//! outside the built-in table carried as written), the canonical writer and the JSON pair, on fixtures written for
//! ReGen. The view JSON and the canonical RST of `structure.rst` are authored files, written by hand from the
//! Markup Specification and the design (4.2, 5.6) before the code ran.
#![cfg(feature = "rst")]
use regen_core::{
    Cancellation, NeverCancel, Result,
    contracts::{Disposition, Limits, Universe},
};
use regen_formats::{
    Context, Profile,
    requirements::{self, view::Format},
    rst::{self, RstNeeds},
};
use std::path::Path;

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/transformations/inputs/requirements")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
fn limits() -> Limits {
    Limits::bounded()
}
fn plain() -> Context<'static> {
    Context::default()
}
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}
fn json(bytes: &[u8]) -> String {
    text(regen_formats::serialize(Profile::Json, bytes, &limits(), &NeverCancel, false).unwrap())
}
fn to_json(source: &str) -> Result<Vec<u8>> {
    RstNeeds::to_json(source.as_bytes(), &plain(), &limits(), &NeverCancel)
}
fn from_json(bytes: &[u8]) -> Result<Vec<u8>> {
    RstNeeds::from_json(bytes, &plain(), &limits(), &NeverCancel)
}
fn normal(source: &str) -> Result<Vec<u8>> {
    RstNeeds::serialize(source.as_bytes(), &plain(), &limits(), &NeverCancel)
}
fn ok(result: Result<Vec<u8>>) -> String {
    text(
        result.unwrap_or_else(|error| {
            panic!("{}: {} at {:?}", error.code, error.message, error.offset)
        }),
    )
}
fn code<T>(result: Result<T>) -> (&'static str, Option<u64>) {
    match result {
        Ok(_) => ("completed", None),
        Err(error) => (error.code, error.offset),
    }
}

#[test]
fn the_structure_fixture_reads_and_writes_as_authored() {
    let source = text(fixture("rst/structure.rst"));
    let (authored, canonical) = (
        fixture("rst/structure.json"),
        text(fixture("rst/structure.normal.rst")),
    );
    assert_eq!(json(ok(to_json(&source)).as_bytes()), json(&authored));
    assert_eq!(ok(normal(&source)), canonical);
    assert_eq!(ok(from_json(&authored)), canonical);
    // The canonical spelling is the reader's normal form: it reads as the same view and is written unchanged.
    assert_eq!(json(ok(to_json(&canonical)).as_bytes()), json(&authored));
    assert_eq!(ok(normal(&canonical)), canonical);
}

/// The inline nodes of a one-paragraph document, as the JSON of the paragraph's `c`.
fn inline(source: &str) -> String {
    let document: serde_json::Value = serde_json::from_slice(
        &to_json(source)
            .unwrap_or_else(|error| panic!("{}: {}\n{source}", error.code, error.message)),
    )
    .unwrap();
    document
        .pointer("/documents/0/outline/0/body/0/c")
        .unwrap_or_else(|| panic!("no paragraph: {document}"))
        .to_string()
}
#[test]
fn inline_markup_follows_the_recognition_rules() {
    // "Inline markup recognition rules": the specification's own lists of what is not markup (rules 1, 3, 5 and 6).
    for plain in [
        "2 * x  a ** b  (* BOM32_* ` `` _ __ | end",
        "|| \"*\" '|' (*) [*] {*} <*>",
        "2*x a**b O(N**2) e**(x*y) f(x)*f(y) a|b file*.*",
        "snake_case_name __init__ x_y: 3 * 4 = 12*",
    ] {
        assert_eq!(
            inline(plain),
            serde_json::json!([plain]).to_string(),
            "{plain}"
        );
    }
    let cases: &[(&str, serde_json::Value)] = &[
        (
            "*emphasis* **strong** ``lit`` re\\ *Struct*\\ ured",
            serde_json::json!([{"e":"em","c":["emphasis"]}, " ", {"e":"strong","c":["strong"]}, " ", {"e":"code","c":["lit"]}, " re", {"e":"em","c":["Struct"]}, "ured"]),
        ),
        // A literal of one backslash: the backslash is the character between its start-string and its end-string.
        (
            "``\\`` and ``a\\``",
            serde_json::json!([{"e":"code","c":["\\"]}, " and ", {"e":"code","c":["a\\"]}]),
        ),
        // "Escaping Mechanism": a backslash gives its character, escaped white space gives nothing, a line break is one space.
        (
            "\\*not\\* a\\\\b c\\ d\nnext",
            serde_json::json!(["*not* a\\b cd next"]),
        ),
        (
            "(*x*) \"*y*\" -*z*/",
            serde_json::json!(["(", {"e":"em","c":["x"]}, ") \"", {"e":"em","c":["y"]}, "\" -", {"e":"em","c":["z"]}, "/"]),
        ),
        (
            "name_ two__ `phrase ref`_ `anon`__ `text <https://x.org/a_b>`_ `<https://x.org>`_ `alias <name_>`_ a_b_ end",
            serde_json::json!([{"e":"a","c":["name"]}, " ", {"e":"a","anonymous":"true","c":["two"]}, " ", {"e":"a","c":["phrase ref"]}, " ", {"e":"a","anonymous":"true","c":["anon"]}, " ",
                {"e":"a","href":"https://x.org/a_b","c":["text"]}, " ", {"e":"a","href":"https://x.org","c":["https://x.org"]}, " ", {"e":"a","refname":"name","c":["alias"]}, " ", {"e":"a","c":["a_b"]}, " end"]),
        ),
        (
            "[1]_ [#]_ [#note]_ [*]_ [CIT2002]_ [not a ref] [x]",
            serde_json::json!([{"e":"footnote-ref","c":["1"]}, " ", {"e":"footnote-ref","c":["#"]}, " ", {"e":"footnote-ref","c":["#note"]}, " ", {"e":"footnote-ref","c":["*"]}, " ",
            {"e":"citation-ref","c":["CIT2002"]}, " [not a ref] [x]"]),
        ),
        // A role keeps its content as written; subscript and superscript are shared constructs.
        (
            ":sup:`2` :math:`a \\times b` `x`:code: :py:func:`f` :SUB:`i`",
            serde_json::json!([{"e":"sup","c":["2"]}, " ", {"e":"role","name":"math","c":["a \\times b"]}, " ", {"e":"role","name":"code","c":["x"]}, " ",
            {"e":"role","name":"py:func","c":["f"]}, " ", {"e":"sub","c":["i"]}]),
        ),
        (
            "|a| |b|_ |c|__ _`target` ``a\\``",
            serde_json::json!([{"e":"substitution-ref","c":["a"]}, " ", {"e":"substitution-ref","ref":"named","c":["b"]}, " ", {"e":"substitution-ref","ref":"anonymous","c":["c"]}, " ",
            {"e":"target","c":["target"]}, " ", {"e":"code","c":["a\\"]}]),
        ),
        // Standalone hyperlinks stay text; markup inside one is still markup, as in Docutils.
        (
            "See https://example.org/a_b and mailto:x@example.org.",
            serde_json::json!(["See https://example.org/a_b and mailto:x@example.org."]),
        ),
        // White space beside markup, also a no-break space: rule 6 and 7 name white space, which Docutils reads by Unicode.
        (
            "a\u{a0}*b*\u{a0}c",
            serde_json::json!(["a\u{a0}", {"e":"em","c":["b"]}, "\u{a0}c"]),
        ),
        // Non-ASCII text inside markup is unaffected.
        (
            "*gr\u{f6}\u{df}e* ``\u{8981}\u{4ef6}``",
            serde_json::json!([{"e":"em","c":["gr\u{f6}\u{df}e"]}, " ", {"e":"code","c":["\u{8981}\u{4ef6}"]}]),
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(inline(source), expected.to_string(), "{source}");
    }
    // A non-ASCII character beside a start-string or an end-string, or inside a reference name, decides by its Unicode category: not guessed.
    for source in [
        "caf\u{e9}*x*",
        "*x*\u{e9}",
        "\u{2014}*x*",
        "gr\u{f6}\u{df}e_ is",
        "\u{ab}`x`\u{bb}",
        "[\u{e9}]_ x",
        ":r\u{e9}le:`x`",
        "see |x|\u{2019}",
    ] {
        assert_eq!(code(to_json(source)).0, "rst_inline_ambiguous", "{source}");
    }
    // What Docutils reports and renders as text, or reads by a rule the profile does not imitate.
    for source in [
        "*unterminated",
        "**x",
        "``x",
        "`x",
        "|x",
        "_`x",
        "text\\",
        ":a:`x`:b:",
        ":a:`x`_",
        "`mail <me@example.org>`_",
        "`x <a:b_>`_",
        "*\\ *",
    ] {
        assert_eq!(
            code(to_json(source)).0,
            "rst_syntax_unsupported",
            "{source}"
        );
    }
}
#[test]
fn blocks_are_read_or_refused_as_docutils_delimits_them() {
    let body = |source: &str| {
        let document: serde_json::Value = serde_json::from_slice(
            &to_json(source)
                .unwrap_or_else(|error| panic!("{}: {}\n{source}", error.code, error.message)),
        )
        .unwrap();
        document["documents"].to_string()
    };
    // A title needs an underline as long as itself; a shorter one under four characters is text ("Sections").
    assert_eq!(
        body("Title\n===\n"),
        serde_json::json!([{"outline":[{"body":[{"e":"p","c":["Title ==="]}]}]}]).to_string()
    );
    assert_eq!(
        body("A\n=\n"),
        serde_json::json!([{"title":"A","outline":[]}]).to_string()
    );
    // The width of a title is decided for Latin, Greek and Cyrillic letters, which are one column each; any other script needs Unicode tables and is refused below.
    assert_eq!(body("\u{417}\u{430}\u{433}\u{43e}\u{43b}\u{43e}\u{432}\u{43e}\u{43a}\n---------\n"), serde_json::json!([{"title":"\u{417}\u{430}\u{433}\u{43e}\u{43b}\u{43e}\u{432}\u{43e}\u{43a}","outline":[]}]).to_string());
    assert_eq!(
        body("\u{3a4}\u{3af}\u{3c4}\u{3bb}\u{3bf}\u{3c2}\n======\n"),
        serde_json::json!([{"title":"\u{3a4}\u{3af}\u{3c4}\u{3bb}\u{3bf}\u{3c2}","outline":[]}])
            .to_string()
    );
    // Enumerated lists in each sequence Docutils has, with their start and format (`states.py`, `parse_enumerator`); `i` alone is roman, `v` alone a letter.
    let li = |text: &str| serde_json::json!({"e":"li","c":[{"e":"p","c":[text]}]});
    let lists = "a. one\nb. two\n\n(iv) four\n(v) five\n\nC) three\nD) four\n\ni. one\nii. two\n\nv. twenty-two\n";
    assert_eq!(body(lists), serde_json::json!([{"outline":[{"body":[
        {"e":"ol","enumtype":"loweralpha","c":[li("one"), li("two")]}, {"e":"ol","start":"4","enumtype":"lowerroman","format":"parens","c":[li("four"), li("five")]},
        {"e":"ol","start":"3","enumtype":"upperalpha","format":"rparen","c":[li("three"), li("four")]}, {"e":"ol","enumtype":"lowerroman","c":[li("one"), li("two")]},
        {"e":"ol","start":"22","enumtype":"loweralpha","c":[li("twenty-two")]}]}]}]).to_string());
    let canonical = ok(normal(lists));
    assert_eq!(
        body(&canonical),
        body(lists),
        "the sequence, the start and the format return"
    );
    assert!(
        [
            "a. one",
            "(iv) four",
            "(v) five",
            "C) three",
            "ii. two",
            "v. twenty-two"
        ]
        .iter()
        .all(|marker| canonical.contains(marker)),
        "{canonical}"
    );
    // `#` is an arabic list, as for Docutils; a roman numeral that is not well formed, and a letter whose next line is no item, are text.
    assert_eq!(body("#. one\n#. two\n"), body("1. one\n2. two\n"));
    assert_eq!(
        body("iiii. text\n"),
        serde_json::json!([{"outline":[{"body":[{"e":"p","c":["iiii. text"]}]}]}]).to_string()
    );
    assert_eq!(body("A. Einstein was\na physicist.\n"), serde_json::json!([{"outline":[{"body":[{"e":"p","c":["A. Einstein was a physicist."]}]}]}]).to_string());
    // A title that would read as a field list when only underlined is overlined, and so is every title of its level.
    let titles = "A\n=\n\n--------------\n:abbreviation:\n--------------\n\n----\nB\n----\n";
    assert_eq!(
        body(titles),
        serde_json::json!([{"title":"A","outline":[{"heading":":abbreviation:"},{"heading":"B"}]}])
            .to_string()
    );
    assert_eq!(ok(normal(titles)), titles);
    // An include directive is carried as written and not expanded; the canonical spelling keeps it.
    let included = ".. include:: shared/header.rst\n   :start-line: 2\n\nText.\n";
    assert_eq!(body(included), serde_json::json!([{"outline":[{"opaque":".. include:: shared/header.rst\n   :start-line: 2"},{"body":[{"e":"p","c":["Text."]}]}]}]).to_string());
    assert_eq!(ok(normal(included)), included);
    assert!(
        regen_formats::rst::is_include(".. INCLUDE:: x")
            && regen_formats::rst::is_include("..  include:: x")
            && !regen_formats::rst::is_include(".. includes:: x")
            && !regen_formats::rst::is_include(".. include x")
    );
    // A block quote directive ends in an attribution as a block quote does, and writes it back.
    let epigraph = ".. epigraph::\n\n   Do not play this piece fast.\n\n   -- Scott Joplin\n";
    assert_eq!(body(epigraph), serde_json::json!([{"outline":[{"body":[{"e":"directive","name":"epigraph","c":[{"e":"p","c":["Do not play this piece fast."]},{"e":"attribution","c":["Scott Joplin"]}]}]}]}]).to_string());
    assert_eq!(ok(normal(epigraph)), epigraph);
    // Docutils strips white space at the end of a line (`str.rstrip`): a line of U+2009 alone is blank, and one at the end of a line is gone.
    assert_eq!(
        (body("A\n\u{2009}\nB\n"), body("A\u{2009}\n")),
        (body("A\n\nB\n"), body("A\n"))
    );
    // A reference whose text ends like an embedded target keeps its escape in the canonical spelling.
    assert_eq!(
        ok(normal("`same <section\\>`__\n\n__ https://example.org/\n")),
        "`same <section\\>`__\n\n__ https://example.org/\n"
    );
    assert_eq!(body("=====\n Over\n=====\n\nSub\n---\n\n.. _l:\n\nNext\n----\n"), serde_json::json!([{"title":"Over","outline":[{"heading":"Sub"},{"heading":"Next","label":"l"}]}]).to_string());
    // A byte order mark, CRLF line ends and tabs to 8-column stops.
    assert_eq!(body("\u{feff}T\r\n=\r\n\r\n-\tone\r\n\r\n\ttwo\r\n"), serde_json::json!([{"title":"T","outline":[{"body":[{"e":"ul","c":[{"e":"li","c":[{"e":"p","c":["one"]},{"e":"p","c":["two"]}]}]}]}]}]).to_string());
    // An enumerator that is not a list item for Docutils is text; a letter that would be one is refused.
    assert_eq!(
        body("1. one\nplain\n"),
        serde_json::json!([{"outline":[{"body":[{"e":"p","c":["1. one plain"]}]}]}]).to_string()
    );
    assert_eq!(
        body("a. alpha\nplain\n"),
        serde_json::json!([{"outline":[{"body":[{"e":"p","c":["a. alpha plain"]}]}]}]).to_string()
    );
    assert_eq!(body("(1) a\n(2) b\n\n#) c\n"), serde_json::json!([{"outline":[{"body":[{"e":"ol","format":"parens","c":[{"e":"li","c":[{"e":"p","c":["a"]}]},{"e":"li","c":[{"e":"p","c":["b"]}]}]},{"e":"ol","format":"rparen","c":[{"e":"li","c":[{"e":"p","c":["c"]}]}]}]}]}]).to_string());
    // Two bullet lists, a quote after a list, an empty comment before a quote: each keeps its own block.
    assert_eq!(body("- a\n\n* b\n\n q\n\n..\n\n   r\n"), serde_json::json!([{"outline":[{"body":[{"e":"ul","c":[{"e":"li","c":[{"e":"p","c":["a"]}]}]},{"e":"ul","c":[{"e":"li","c":[{"e":"p","c":["b"]}]}]},{"e":"blockquote","c":[{"e":"p","c":["q"]}]}]},
        {"opaque":".."},{"body":[{"e":"blockquote","c":[{"e":"p","c":["r"]}]}]}]}]).to_string());
    assert_eq!(
        ok(normal("- a\n\n* b\n\n q\n\n..\n\n   r\n")),
        "- a\n\n* b\n\n q\n\n..\n\n   r\n"
    );
    let refused: &[(&str, &str)] = &[
        ("Title\n====\n", "rst_syntax_unsupported"),
        ("====\nTitle\n", "rst_syntax_unsupported"),
        ("====\nTitle\n===\n", "rst_syntax_unsupported"),
        ("Para\nsecond\n   indented\n", "rst_syntax_unsupported"),
        ("- item\ntext\n", "rst_syntax_unsupported"),
        ("::\n\ntext\n", "rst_syntax_unsupported"),
        ("text::\n", "rst_syntax_unsupported"),
        ("::\n\n> a\n! b\n", "rst_syntax_unsupported"),
        ("- item\n\n  Title\n  =====\n", "rst_syntax_unsupported"),
        ("- item\n\n  ----\n", "rst_syntax_unsupported"),
        ("text\n\n----\n", "rst_syntax_unsupported"),
        ("----\n\ntext\n", "rst_syntax_unsupported"),
        ("a\n\n----\n\n----\n\nb\n", "rst_syntax_unsupported"),
        (".. note::\n   text\nunindented\n", "rst_syntax_unsupported"),
        ("+---+\n| a |\n", "rst_syntax_unsupported"),
        ("==== ====\na    b\n", "rst_syntax_unsupported"),
        ("| line\ntext\n", "rst_syntax_unsupported"),
        (".. image:: a.png\n\n   content\n", "rst_syntax_unsupported"),
        ("a\u{1c}b\n", "rst_syntax_unsupported"),
        ("a\0b\n", "rst_syntax_unsupported"),
        ("a\rb\n", "rst_syntax_unsupported"),
        ("\u{a0}a\n", "rst_syntax_unsupported"),
        ("\u{2009}a\n", "rst_syntax_unsupported"),
        (".. n\u{e9}e:: x\n", "rst_syntax_unsupported"),
        ("\u{8981}\u{4ef6}\n===\n", "rst_syntax_unsupported"),
        ("term\n   definition\ntext\n", "rst_syntax_unsupported"),
        ("A\n=\n\nB\n-\n\nC\n=\n\nD\n~\n", "rst_title_level"),
        ("A\n=\n\nB\n-\n\nC\n~\n\nD\n=\n\nE\n~\n", "rst_title_level"),
    ];
    for (source, expected) in refused {
        let (found, offset) = code(to_json(source));
        assert_eq!(found, *expected, "{source:?}");
        assert!(
            offset.is_some_and(|offset| offset <= source.len() as u64),
            "{source:?}: a refusal is located"
        );
    }
    let error = RstNeeds::to_view(b"ok\n\xff\n", &plain(), &limits(), &NeverCancel).unwrap_err();
    assert_eq!((error.code, error.offset), ("utf8", Some(3)));
}
#[test]
fn the_plain_profile_carries_every_directive() {
    // Without a configuration a need directive is a directive like any other: carried as written, no item, no link.
    let source = text(fixture("rst/brake.rst"));
    let view = RstNeeds::to_view(source.as_bytes(), &plain(), &limits(), &NeverCancel).unwrap();
    assert!(view.items.is_empty() && view.links.is_empty() && view.documents.len() == 1);
    let document: serde_json::Value = serde_json::from_slice(&to_json(&source).unwrap()).unwrap();
    assert_eq!(
        document
            .pointer("/documents/0/outline/1/opaque")
            .and_then(|unit| unit.as_str())
            .map(|unit| unit.lines().next().unwrap()),
        Some(".. req:: Brake engagement")
    );
    let canonical = ok(normal(&source));
    assert_eq!(ok(normal(&canonical)), canonical);
    assert_eq!(
        json(ok(to_json(&canonical)).as_bytes()),
        json(ok(to_json(&source)).as_bytes())
    );
    // The three tables of the profile are registered for it; the kinds of items and links cannot occur.
    for (mode, source_profile, target) in [
        ("same-profile", Profile::Rst, Profile::Rst),
        ("rst-needs-to-json-checked", Profile::Rst, Profile::Json),
        ("json-to-rst-needs-checked", Profile::Json, Profile::Rst),
    ] {
        assert!(
            regen_formats::rules::adapter(mode, source_profile, target).is_some(),
            "{mode}"
        );
    }
    let kinds: std::collections::BTreeSet<&str> = requirements::tree(
        Profile::Rst,
        source.as_bytes(),
        &plain(),
        &limits(),
        &NeverCancel,
    )
    .unwrap()
    .nodes
    .iter()
    .map(|node| node.kind)
    .collect();
    assert!(
        kinds.contains("rst/opaque")
            && kinds.contains("rst/node-heading")
            && !kinds.contains("rst/item")
            && !kinds.contains("rst/link"),
        "{kinds:?}"
    );
    // The dispatch reads profile `rst` without the configuration, whatever the run binds.
    let bound = Context {
        needs_configuration: Some(b"[needs]\n"),
        ..Context::default()
    };
    assert!(
        requirements::to_view(
            Profile::Rst,
            source.as_bytes(),
            &bound,
            &limits(),
            &NeverCancel
        )
        .unwrap()
        .items
        .is_empty()
    );
    assert!(
        rst::VALIDITY.contains("a carried unit")
            && rst::VALIDITY.contains("is delimited and not validated")
    );
}
#[test]
fn units_partition_the_bytes_and_limits_stop_the_reader() {
    let source = fixture("rst/structure.rst");
    let (mut leaves, mut typed, mut syntax) = (Vec::new(), 0, std::collections::BTreeSet::new());
    regen_formats::source_units(
        Profile::Rst,
        &source,
        "fixture",
        &limits(),
        &NeverCancel,
        |unit| {
            let path: Vec<&str> = unit.path.iter().map(|part| part.0).collect();
            match unit.universe {
                Universe::LexicalTrivia => {
                    leaves.push(unit.span.map(|span| (span.start, span.end)).unwrap())
                }
                Universe::TypedValues if !path.is_empty() => typed += 1,
                Universe::Syntax if path.first() == Some(&"rst") => {
                    syntax.insert(path.join("/"));
                }
                _ => {}
            }
            Ok(())
        },
    )
    .unwrap();
    leaves.sort_unstable();
    assert!(
        leaves.first().unwrap().0 == 0
            && leaves.last().unwrap().1 == source.len() as u64
            && leaves.windows(2).all(|pair| pair[0].1 == pair[1].0),
        "lexical leaves partition the bytes"
    );
    assert_eq!(
        typed,
        requirements::tree(Profile::Rst, &source, &plain(), &limits(), &NeverCancel)
            .unwrap()
            .nodes
            .len()
    );
    for role in [
        "rst/adornment",
        "rst/directive-marker",
        "rst/list-marker",
        "rst/field-marker",
        "rst/comment",
        "rst/explicit-markup",
        "rst/table",
        "rst/line-block",
        "rst/option-list",
        "rst/literal-marker",
        "rst/transition",
    ] {
        assert!(
            syntax.iter().any(|path| path.starts_with(role)),
            "{role}: {syntax:?}"
        );
    }
    // Depth: a definition inside a definition, 80 deep, is over the limit of 64 and stops with the limit, not the stack.
    let deep: String = (0..80)
        .map(|level| format!("{}t{level}\n", " ".repeat(level)))
        .collect();
    let error = RstNeeds::to_view(deep.as_bytes(), &plain(), &limits(), &NeverCancel).unwrap_err();
    assert_eq!(
        (error.code, error.disposition),
        ("limit_exceeded", Disposition::LimitExceeded)
    );
    // Units and input size against the limits, and cancellation between blocks.
    let long = "paragraph\n\n".repeat(200);
    assert_eq!(
        RstNeeds::to_view(
            long.as_bytes(),
            &plain(),
            &Limits {
                units: 100,
                ..limits()
            },
            &NeverCancel
        )
        .unwrap_err()
        .code,
        "limit_exceeded"
    );
    assert_eq!(
        RstNeeds::to_view(
            long.as_bytes(),
            &plain(),
            &Limits {
                stream_bytes: 100,
                ..limits()
            },
            &NeverCancel
        )
        .unwrap_err()
        .code,
        "limit_exceeded"
    );
    assert_eq!(
        RstNeeds::serialize(
            long.as_bytes(),
            &plain(),
            &Limits {
                output_bytes: 100,
                ..limits()
            },
            &NeverCancel
        )
        .unwrap_err()
        .code,
        "limit_exceeded"
    );
    struct Stop;
    impl Cancellation for Stop {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert_eq!(
        RstNeeds::to_view(long.as_bytes(), &plain(), &limits(), &Stop)
            .unwrap_err()
            .disposition,
        Disposition::Cancelled
    );
}
#[test]
fn expanded_inline_storage_must_fit_beside_the_lines() {
    let source = format!("x{}y", "\t".repeat(300));
    let limits = Limits {
        memory_bytes: 82 * 1024,
        ..limits()
    };
    let result = RstNeeds::to_view(source.as_bytes(), &plain(), &limits, &NeverCancel);
    assert_eq!(
        result.as_ref().err().map(|e| e.message.as_str()),
        Some("reStructuredText text block")
    );
}

#[test]
fn list_storage_is_admitted_as_items_are_kept() -> Result<()> {
    use regen_formats::requirements::view::{Content, TextNode};

    let source = "- entry\n".repeat(24);
    let read = |memory_bytes| {
        RstNeeds::to_view(
            source.as_bytes(),
            &plain(),
            &Limits {
                memory_bytes,
                ..limits()
            },
            &NeverCancel,
        )
    };
    // The lines and existing items fit, but the next list allocation does not.
    let constrained = (122 * size_of::<TextNode>() + 320 * size_of::<usize>()) as u64;
    assert_eq!(
        read(constrained)
            .err()
            .map(|error| (error.disposition, error.message)),
        Some((
            Disposition::LimitExceeded,
            "reStructuredText list storage".to_owned()
        ))
    );

    let view = read(constrained * 2)?;
    let body = view
        .documents
        .first()
        .and_then(|document| document.outline.first());
    assert!(matches!(body.map(|node| &node.content),
        Some(Content::Body(text))
        if matches!(text.as_slice(), [TextNode::Element { tag, children, .. }]
            if tag.value == "ul" && children.len() == 24 && children.iter().all(|node| {
                matches!(node, TextNode::Element { tag, children, .. }
                    if tag.value == "li" && matches!(children.as_slice(),
                        [TextNode::Element { tag, children, .. }]
                        if tag.value == "p" && matches!(children.as_slice(),
                            [TextNode::Run(run)] if run.value == "entry")))
            }))
    ));
    Ok(())
}

#[test]
fn tab_offsets_must_fit_before_allocating_the_expanded_line() {
    let source = format!("x{}y", "\t".repeat(300));
    let limits = Limits {
        memory_bytes: 8192,
        ..limits()
    };
    let result = RstNeeds::to_view(source.as_bytes(), &plain(), &limits, &NeverCancel);
    assert_eq!(
        result.as_ref().err().map(|e| e.message.as_str()),
        Some("reStructuredText line storage")
    );
}

#[test]
fn the_reader_is_total_on_generated_input() {
    // Fragments of markup in pseudo-random order: the reader answers with a view or a coded refusal, never a panic, and what it
    // reads it writes in a form that reads back as the same view and is written unchanged.
    const PARTS: [&str; 56] = [
        "\n",
        "\n",
        "\n\n",
        " ",
        "   ",
        "      ",
        "- ",
        "* ",
        "+ ",
        "1. ",
        "2. ",
        "#. ",
        "(3) ",
        "a. ",
        ":f: ",
        ":id: A1\n",
        ".. ",
        "..\n",
        ".. note::",
        ".. req::",
        ".. x::",
        ".. _t:",
        ".. [1] ",
        ".. |s| ",
        "::",
        "::\n",
        "====",
        "----",
        "~~",
        "| ",
        ">>> ",
        "+--+",
        "= =",
        "-- ",
        "-a ",
        "word",
        "two words",
        "*",
        "**",
        "`",
        "``",
        "_",
        "__",
        "|",
        "[1]_",
        ":r:",
        "\\",
        "<u>",
        "\u{e9}",
        "\t",
        "x_",
        "term",
        "T\n=\n",
        ">",
        "\u{feff}",
        ": ",
    ];
    let allowed = [
        "rst_syntax_unsupported",
        "rst_inline_ambiguous",
        "rst_title_level",
        "rst_include",
        "rst_directive_ambiguous",
        "sphinx_needs_id_missing",
        "sphinx_needs_id",
        "sphinx_needs_id_duplicate",
        "sphinx_needs_option",
        "sphinx_needs_value",
        "sphinx_needs_title_missing",
        "limit_exceeded",
    ];
    let configuration = fixture("rst/ubproject.toml");
    let (mut state, mut read, mut refused, mut unspelled) = (0x2545_f491_4f6c_dd1du64, 0, 0, 0);
    for round in 0..1500 {
        let mut source = String::new();
        for _ in 0..(round % 37 + 1) {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            source.push_str(PARTS[(state % PARTS.len() as u64) as usize]);
        }
        for context in [
            plain(),
            Context {
                needs_configuration: Some(&configuration),
                ..Context::default()
            },
        ] {
            match RstNeeds::to_view(source.as_bytes(), &context, &limits(), &NeverCancel) {
                Err(error) => {
                    assert!(
                        allowed.contains(&error.code)
                            && error
                                .offset
                                .is_some_and(|offset| offset <= source.len() as u64),
                        "{}: {} at {:?}\n{source:?}",
                        error.code,
                        error.message,
                        error.offset
                    );
                    refused += 1;
                }
                Ok(view) => {
                    read += 1;
                    requirements::tree::Tree::of(&view, <RstNeeds as Format>::KINDS, 1_000_000)
                        .unwrap_or_else(|error| {
                            panic!("{}: {}\n{source:?}", error.code, error.message)
                        });
                    match RstNeeds::serialize(source.as_bytes(), &context, &limits(), &NeverCancel)
                    {
                        Err(error) => {
                            assert_eq!(
                                error.code,
                                rst::CANONICAL_FORM,
                                "{}\n{source:?}",
                                error.message
                            );
                            unspelled += 1;
                        }
                        Ok(canonical) => {
                            assert_eq!(
                                RstNeeds::serialize(&canonical, &context, &limits(), &NeverCancel)
                                    .unwrap_or_else(|error| panic!(
                                        "{}: {}\n{source:?}",
                                        error.code, error.message
                                    )),
                                canonical,
                                "{source:?}"
                            );
                            assert!(
                                regen_formats::measure::laws::values_equal_in(
                                    Profile::RstNeeds,
                                    source.as_bytes(),
                                    &canonical,
                                    &context,
                                    &limits(),
                                    &NeverCancel
                                )
                                .unwrap(),
                                "{source:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(
        read > 150 && refused > 150,
        "{read} read, {refused} refused, {unspelled} without a canonical spelling"
    );
    println!(
        "generated: {read} read, {refused} refused, {unspelled} read and without a canonical spelling"
    );
}
