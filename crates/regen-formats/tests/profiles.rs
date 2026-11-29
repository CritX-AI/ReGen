// SPDX-License-Identifier: Apache-2.0
//! Hand-authored consumer expectations. These are finite regressions, not the
//! complete grammar witness product or component/platform qualification.
mod common;
use regen_core::{NeverCancel, contracts::*};
use regen_formats::{Profile, compare, serialize, source_units};
use std::collections::BTreeSet;

fn inventory(profile: Profile, bytes: &[u8]) -> regen_core::Result<(u64, u64)> {
    let mut end = 0;
    let mut lexical = 0;
    let mut typed = 0;
    let mut syntax_root = 0;
    let mut typed_root = 0;
    let mut ids = BTreeSet::new();
    let digest = regen_core::sha256(bytes);
    let result = source_units(
        profile,
        bytes,
        "original",
        &Limits::bounded(),
        &NeverCancel,
        |unit| {
            assert!(
                ids.insert(unit.id.0.to_owned()),
                "duplicate occurrence identity"
            );
            assert_eq!(unit.universe_version.0, "1.0.0");
            if let Some(span) = unit.span {
                assert_eq!(span.artifact_id.0, "original");
                assert_eq!(span.sha256.0, digest);
                assert!(span.start <= span.end && span.end <= bytes.len() as u64);
            }
            if *unit.universe == Universe::LexicalTrivia {
                let span = unit.span.expect("leaf span");
                assert_eq!(span.start, end);
                assert!(span.end > span.start || bytes.is_empty());
                end = span.end;
                lexical += 1;
            }
            if *unit.universe == Universe::TypedValues {
                typed += 1;
            }
            if unit.path.is_empty() {
                let span = unit.span.expect("root span");
                assert_eq!((span.start, span.end), (0, bytes.len() as u64));
                if *unit.universe == Universe::Syntax {
                    syntax_root += 1;
                }
                if *unit.universe == Universe::TypedValues {
                    typed_root += 1;
                }
            }
            Ok(())
        },
    );
    assert_eq!(end, bytes.len() as u64);
    assert!(lexical > 0);
    assert_eq!((syntax_root, typed_root), (1, 1));
    result.map(|()| (lexical, typed))
}
fn relation(profile: Profile, a: &[u8], b: &[u8]) -> bool {
    compare(
        profile,
        a,
        b,
        &common::policy(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap()
}
fn roundtrip(profile: Profile, source: &[u8]) {
    inventory(profile, source).unwrap();
    let output = serialize(profile, source, &Limits::bounded(), &NeverCancel, true).unwrap();
    assert!(
        relation(profile, source, &output),
        "normalized typed relation failed: {}",
        String::from_utf8_lossy(&output)
    );
    inventory(profile, &output).unwrap();
}
#[cfg(feature = "json")]
#[test]
fn ta01_02_03_json_roots_presence_precision_and_spelling() {
    for source in [
        b"false".as_slice(),
        b"null",
        b"0",
        b"\"\"",
        b"[]",
        b"{}",
        br#"{"f":false,"n":null,"s":"","a":[],"o":{}}"#,
    ] {
        roundtrip(Profile::Json, source);
    }
    let original = br#"{"f":false,"n":null,"s":"","a":[],"o":{}}"#;
    for changed in [
        br#"{"n":null,"s":"","a":[],"o":{}}"#.as_slice(),
        br#"{"f":false,"s":"","a":[],"o":{}}"#,
        br#"{"f":false,"n":null,"a":[],"o":{}}"#,
        br#"{"f":false,"n":null,"s":"","o":{}}"#,
        br#"{"f":false,"n":null,"s":"","a":[]}"#,
    ] {
        assert!(!relation(Profile::Json, original, changed));
    }
    assert!(!relation(
        Profile::Json,
        br#"{"n":9007199254740993}"#,
        br#"{"n":9007199254740992}"#
    ));
    assert!(relation(Profile::Json, b" {\"a\":1.0}\r\n", br#"{"a":1}"#));
    let mut policy = common::policy();
    policy.number = EquivalencePolicyNumber::ExactSpelling;
    assert!(
        !compare(
            Profile::Json,
            b"1.0",
            b"1",
            &policy,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
    assert!(!relation(Profile::Json, b"-0", b"0"));
    policy.number = EquivalencePolicyNumber::ExactValue;
    policy.negative_zero = EquivalencePolicyNegativeZero::Equal;
    assert!(
        compare(
            Profile::Json,
            b"-0",
            b"0",
            &policy,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
    assert!(!relation(
        Profile::Json,
        r#""é""#.as_bytes(),
        r#""é""#.as_bytes()
    ));
}
#[cfg(feature = "json")]
#[test]
fn json_object_order_and_malformed_original_intervals() {
    assert!(relation(
        Profile::Json,
        br#"{"a":false,"b":null}"#,
        br#"{"b":null,"a":false}"#
    ));
    let mut policy = common::policy();
    policy.object_order = EquivalencePolicyObjectOrder::Significant;
    assert!(
        !compare(
            Profile::Json,
            br#"{"a":false,"b":null}"#,
            br#"{"b":null,"a":false}"#,
            &policy,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
    for invalid in [
        br#"{"a":false,"a":true}"#.as_slice(),
        br#""\ud800""#,
        b"01",
        b"[false",
        b"\xef\xbb\xbffalse",
        b"\xff",
    ] {
        assert!(inventory(Profile::Json, invalid).is_err());
    }
    let mut policy = common::policy();
    policy.trivia = EquivalencePolicyTrivia::Significant;
    assert!(
        !compare(
            Profile::Json,
            b"false\n",
            b"false",
            &policy,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
}
#[cfg(feature = "yaml")]
#[test]
fn ta04_05_06_yaml_full_typed_families_and_alias_paths() {
    let sources = [
        "",
        "# empty\r\n\r\n",
        "%YAML 1.2\n---\na: &x [false, null, \"\", [], {}]\nb: *x\n...\n",
        "a: &x [false, null, \"\", [], {}]\nb: *x\r\n# end\r\n\r\n",
        "literal: |2-\n    A\n    B\nfolded: >+\n  A\n  B\n\n",
        "\"é\": 'a''b'\nplain: a multiline\n  value\nescaped: \"A\\x42\\u0043\\U0001F642\"\n",
        "n: [0o10, 0x10, +0001, -0, .5, 00.5, 1., 1e3, .inf, -.INF, .NaN]\n",
        "typed: [!!str true, !!int '001', !!float 1, ! true, ! [a, b]]\n",
        "? \"\"\n: false\n<<: {literal: true}\non: OFF\n",
    ];
    for source in sources {
        roundtrip(Profile::Yaml, source.as_bytes());
    }
    let bytes = b"a: &x [false, null, \"\", [], {}]\nb: *x\nc: [*x, *x]\n";
    let document = regen_formats::yaml::Document::parse(bytes, &Limits::bounded()).unwrap();
    let mut expanded = 0;
    let mut references = 0;
    document
        .visit_expanded(&Limits::bounded(), &NeverCancel, |node, target, path| {
            if target.is_some() {
                references += 1;
                assert!(bytes[node.span.clone()].starts_with(b"*"));
            }
            if !path.is_empty() {
                expanded += 1;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(references, 3);
    assert!(expanded >= 18);
    for invalid in [
        "a: 1\na: 2\n",
        "---\na: 1\n---\nb: 2\n",
        "? [a,b]\n: c\n",
        "a: !custom value\n",
        "a: &x [*x]\n",
        "true: value\n",
        "a: !!int nope\n",
    ] {
        assert!(
            inventory(Profile::Yaml, invalid.as_bytes()).is_err(),
            "{invalid}"
        );
    }
    assert!(relation(Profile::Yaml, b"n: 0x10\n", b"n: 16\n"));
    let mut policy = common::policy();
    policy.number = EquivalencePolicyNumber::ExactSpelling;
    assert!(
        !compare(
            Profile::Yaml,
            b"n: 0x10\n",
            b"n: 16\n",
            &policy,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
}
#[cfg(feature = "yaml")]
#[test]
fn yaml_precise_checked_json_and_separate_typed_observer() {
    let document = regen_formats::yaml::Document::parse(
        b"n: 123456789012345678901234567890123456789\nf: 00.5\n",
        &Limits::bounded(),
    )
    .unwrap();
    let output = document
        .to_json_checked(&Limits::bounded(), &NeverCancel)
        .unwrap();
    assert_eq!(
        output,
        b"{\"n\":123456789012345678901234567890123456789,\"f\":0.5}"
    );
    assert!(
        regen_formats::yaml::saphyr::compare(
            b"f: false\nn: null\na: []\n",
            b"a: []\nn: null\nf: false\n",
            &common::policy(),
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
    assert!(
        !regen_formats::yaml::saphyr::compare(
            b"f: false\n",
            b"f: true\n",
            &common::policy(),
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
    let document = regen_formats::yaml::Document::parse(b"n: .inf\n", &Limits::bounded()).unwrap();
    let error = document
        .to_json_checked(&Limits::bounded(), &NeverCancel)
        .unwrap_err();
    assert_eq!(error.disposition, Disposition::Unsupported);
    assert!(error.offset.is_some());
}
/// One native JSON writer: JSON produced by a conversion is already what JSON
/// formatting writes, byte for byte, including string escape spelling.
#[cfg(all(feature = "yaml", feature = "toml"))]
#[test]
fn conversions_into_json_write_the_json_formatters_exact_bytes() {
    let limits = Limits::bounded();
    let yaml = regen_formats::yaml::Document::parse(
        b"text: \"\\xe9 \\x7f \\u2028 \\\" \\\\ \\t\"\nlist: [1, 2.50, false, null]\nnested: {a: [], b: {}}\nrare: \"\\N \\uFEFF \\uFFFE\"\n",
        &limits,
    )
    .unwrap()
    .to_json_checked(&limits, &NeverCancel)
    .unwrap();
    let toml = regen_formats::toml::Document::parse(
        b"text = \"\\u00e9 \\u007f \\u2028 \\\" \\\\ \\t\"\nlist = [1, 2.50, false]\nnested = {a = [], b = {}}\nrare = \"\\u0085 \\uFEFF \\uFFFE\"\n[[rows]]\nx = 1\n",
        &limits,
    )
    .unwrap()
    .to_json_checked(&limits, &NeverCancel)
    .unwrap();
    for converted in [&yaml, &toml] {
        assert_eq!(
            &serialize(Profile::Json, converted, &limits, &NeverCancel, false).unwrap(),
            converted,
            "{}",
            String::from_utf8_lossy(converted)
        );
        assert!(
            !converted
                .windows(2)
                .any(|pair| pair == b", " || pair == b": ")
        );
    }
    // DEL and U+2028 stay literal, as the JSON writer spells them.
    let text = "\"text\":\"\u{e9} \u{7f} \u{2028} \\\" \\\\ \\t\"";
    assert!(
        String::from_utf8(yaml)
            .unwrap()
            .starts_with(&format!("{{{text},\"list\":[1,"))
    );
    assert!(
        String::from_utf8(toml)
            .unwrap()
            .starts_with(&format!("{{{text},\"list\":[1,"))
    );
}
#[cfg(feature = "toml")]
#[test]
fn ta07_20_toml11_typed_precision_and_all_container_forms() {
    for source in [
        "",
        "s = \"\\x41\\e\"\nwhen = 1979-05-27T07:32Z\nlocal = 07:32\nsettings = {\n enabled = false,\n}\n",
        "i = [0x10, 0o10, 0b10, -0, +1_000]\nf = [1.0, -0.0, inf, -inf, nan, -nan]\na=[]\n[empty]\n",
        "s = \"\"\"\nA\\\n  B\"\"\"\nl = '''literal\ntext'''\n\"a.b\".\"c\" = true\n[[arr]]\nx=1\n[[arr]]\nx=2\n",
        "d=1979-05-27\nt=07:32:00.12345678901234567890\nlocal=1979-05-27 07:32\noffset=1979-05-27T08:32+01:00\n",
        "s = \"\\u007f\"\n",
    ] {
        roundtrip(Profile::Toml, source.as_bytes());
    }
    let source = b"t=07:32:00.12345678901234567890\nf=0.123456789012345678901\n";
    let document = regen_formats::toml::Document::parse(source, &Limits::bounded()).unwrap();
    let value = document.root().get("t").unwrap().as_value().unwrap();
    match document.scalar(value).unwrap().unwrap() {
        regen_formats::toml::Scalar::Datetime(value) => {
            assert_eq!(value.fraction, "12345678901234567890")
        }
        _ => panic!("lost datetime type"),
    }
    let value = document.root().get("f").unwrap().as_value().unwrap();
    assert!(matches!(
        document.scalar(value).unwrap(),
        Some(regen_formats::toml::Scalar::Float(
            regen_formats::toml::ExactFloat::Finite("0.123456789012345678901")
        ))
    ));
    for invalid in [
        "a=1\na=2\n",
        "a=null\n",
        "s=\"\\q\"\n",
        "[a]\n[a]\n",
        "n=9223372036854775808\n",
        "f=1e400\n",
    ] {
        assert!(
            inventory(Profile::Toml, invalid.as_bytes()).is_err(),
            "{invalid}"
        );
    }
}
#[cfg(feature = "toml")]
#[test]
fn toml_checked_conversions_datetime_and_nan_policy() {
    let json = regen_formats::json::Document::parse(
        br#"{"f":false,"n":123,"a":[],"o":{},"s":"\u007f"}"#,
        &Limits::bounded(),
    )
    .unwrap();
    let toml =
        regen_formats::toml::from_json_checked(&json, &Limits::bounded(), &NeverCancel).unwrap();
    let document = regen_formats::toml::Document::parse(&toml, &Limits::bounded()).unwrap();
    let returned = document
        .to_json_checked(&Limits::bounded(), &NeverCancel)
        .unwrap();
    assert!(relation(Profile::Json, json.source().as_bytes(), &returned));
    let json = regen_formats::json::Document::parse(br#"{"x":null}"#, &Limits::bounded()).unwrap();
    let error = regen_formats::toml::from_json_checked(&json, &Limits::bounded(), &NeverCancel)
        .unwrap_err();
    assert_eq!(error.disposition, Disposition::Unsupported);
    assert_eq!(error.offset, Some(5));
    let a = b"d=1979-05-27T07:32:00Z\n";
    let b = b"d=1979-05-27T08:32:00+01:00\n";
    assert!(!relation(Profile::Toml, a, b));
    let mut policy = common::policy();
    policy.datetime = EquivalencePolicyDatetime::InstantEqual;
    assert!(
        compare(
            Profile::Toml,
            a,
            b,
            &policy,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
    assert!(!relation(
        Profile::Toml,
        b"d=1979-05-27\n",
        b"d=\"1979-05-27\"\n"
    ));
    policy.nan = EquivalencePolicyNan::Unsupported;
    policy.number = EquivalencePolicyNumber::ExactSpelling;
    assert_eq!(
        compare(
            Profile::Toml,
            b"n=nan\n",
            b"n=nan\n",
            &policy,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap_err()
        .disposition,
        Disposition::Unsupported
    );
}
#[cfg(feature = "jsonl")]
#[test]
fn ta08_jsonl_records_delimiters_and_empty_stream() {
    let source = b"false\r\nnull\r\n{}\r\n[]";
    roundtrip(Profile::Jsonl, source);
    inventory(Profile::Jsonl, b"").unwrap();
    for mutation in [
        b"null\r\n{}\r\n[]".as_slice(),
        b"false\r\nfalse\r\nnull\r\n{}\r\n[]",
        b"null\r\nfalse\r\n{}\r\n[]",
    ] {
        assert!(!relation(Profile::Jsonl, source, mutation));
    }
    for invalid in [
        b"0\n\n".as_slice(),
        b"\n",
        b" \t\r\n",
        b"\xef\xbb\xbf0\n",
        b"[\n0]\n",
    ] {
        assert!(inventory(Profile::Jsonl, invalid).is_err());
    }
    let output = serialize(
        Profile::Jsonl,
        b"\"x\"\r\nfalse",
        &Limits::bounded(),
        &NeverCancel,
        false,
    )
    .unwrap();
    assert_eq!(output, b"\"x\"\nfalse");
    let document = regen_formats::jsonl::Document::parse(source, &Limits::bounded()).unwrap();
    assert_eq!(document.records().len(), 4);
    assert_eq!(document.records()[0].ordinal, 0);
    assert_eq!(document.records()[0].delimiter, 5..7);
    assert_eq!(document.records()[3].delimiter, 19..19);
}
#[cfg(feature = "markdown")]
#[test]
fn commonmark_blocks_inlines_references_html_and_no_gfm() {
    for source in [
        "# A\n\n> quote\n\n- one\n- two\n\n1. ordered\n2. list\n",
        "A *b* **c** `d`  \nnext\\\nlast\n\n---\n",
        "[ref]: /x \"title\"\n\n[a][ref] ![image](</i> \"I\") <https://example.com>\n",
        "```js\nfalse\n```\n\n    code\n",
        "<div>raw</div>\n\nA &amp; B \\* C\n",
        "[unused]: /x\n[unused]: /y \"duplicate\"\n",
        "| A | B |\n|---|---|\n| a | b |\n\n~~not-strike~~\n",
        "",
    ] {
        roundtrip(Profile::CommonMark, source.as_bytes());
    }
    let source = b"[x]: /first\n[x]: /second \"T\"\n\n[x]\n";
    let document = regen_formats::markdown::Document::parse(
        source,
        regen_formats::markdown::Frontmatter::None,
        &Limits::bounded(),
    )
    .unwrap();
    assert_eq!(document.definitions.len(), 2);
    assert_eq!(
        regen_formats::render_markdown(
            Profile::CommonMark,
            b"# A\n\nfalse &amp; null\n",
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap(),
        b"<h1>A</h1>\n<p>false &amp; null</p>\n"
    );
    assert_eq!(
        regen_formats::render_markdown(
            Profile::CommonMark,
            b"~~x~~\n",
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap(),
        b"<p>~~x~~</p>\n"
    );
}
#[cfg(feature = "frontmatter")]
#[test]
fn ta09_21_22_explicit_frontmatter_and_original_crlf_offsets() {
    let source = b"+++\r\nname = \"A\"\r\n+++\r\n# Body\r\n";
    let document = regen_formats::markdown::Document::parse(
        source,
        regen_formats::markdown::Frontmatter::Toml,
        &Limits::bounded(),
    )
    .unwrap();
    let delimiters = document.delimiters.as_ref().unwrap();
    assert_eq!(delimiters.opening, 0..5);
    assert_eq!(delimiters.metadata, 5..17);
    assert_eq!(delimiters.closing, 17..22);
    assert_eq!(document.body, 22..30);
    roundtrip(Profile::TomlFrontmatter, source);
    for source in [
        "+++\n+++\n",
        "---\n---\n",
        "---\ntitle: Test\n---\n# A\n\n[ref]: /x\n\n[a][ref]\n\n```js\nfalse\n```\n",
    ] {
        roundtrip(
            if source.starts_with("+++") {
                Profile::TomlFrontmatter
            } else {
                Profile::YamlFrontmatter
            },
            source.as_bytes(),
        );
    }
    for (profile, invalid) in [
        (Profile::YamlFrontmatter, "---\n# Ordinary\n"),
        (Profile::YamlFrontmatter, "---\na: [\n---\n"),
        (Profile::TomlFrontmatter, "+++\na=\n+++\n"),
        (Profile::TomlFrontmatter, "+++\na=1\n"),
        (Profile::TomlFrontmatter, "+++\na=1\n---\n"),
    ] {
        assert!(inventory(profile, invalid.as_bytes()).is_err());
        inventory(Profile::CommonMark, invalid.as_bytes()).unwrap();
    }
    let source = b" ---\ntitle: text\n---\n";
    let document = regen_formats::markdown::Document::parse(
        source,
        regen_formats::markdown::Frontmatter::Yaml,
        &Limits::bounded(),
    )
    .unwrap();
    assert!(document.metadata.is_none());
}
#[cfg(feature = "json")]
#[test]
fn ta17_18_population_limits_cancellation_and_crlf_leaf_boundary() {
    let mut limits = Limits::bounded();
    limits.units = 3;
    assert_eq!(
        source_units(
            Profile::Json,
            b"[]",
            "original",
            &limits,
            &NeverCancel,
            |_| Ok(())
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
    struct Cancelled;
    impl regen_core::Cancellation for Cancelled {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert_eq!(
        serialize(
            Profile::Json,
            b"false",
            &Limits::bounded(),
            &Cancelled,
            false
        )
        .unwrap_err()
        .disposition,
        Disposition::Cancelled
    );
    let mut crlf = false;
    let _ = source_units(
        Profile::Json,
        b"\"\\\r\n\"",
        "original",
        &Limits::bounded(),
        &NeverCancel,
        |unit| {
            if *unit.universe == Universe::LexicalTrivia && unit.path.iter().any(|p| p.0 == "crlf")
            {
                let span = unit.span.unwrap();
                assert_eq!((span.start, span.end), (2, 4));
                crlf = true;
            }
            Ok(())
        },
    );
    assert!(crlf);
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_core_tags_resolve_by_uri_and_non_specific_tags_keep_their_type() {
    use regen_formats::yaml::{Document, Kind, NumberKind};
    for source in [
        "!!int 7",
        "!<tag:yaml.org,2002:int> 7",
        "%TAG !m! tag:yaml.org,2002:i\n---\n!m!nt 7",
    ] {
        let document = Document::parse(source.as_bytes(), &Limits::bounded()).unwrap();
        assert!(
            matches!(&document.root().kind, Kind::Number { kind: NumberKind::Integer, value } if value == "7")
        );
    }
    for source in ["! true", "%TAG ! tag:example.com,2026:\n---\n! true"] {
        let document = Document::parse(source.as_bytes(), &Limits::bounded()).unwrap();
        assert!(matches!(&document.root().kind, Kind::String(value) if value == "true"));
    }
    for source in ["! [1, 2]", "!<tag:yaml.org,2002:seq> [1, 2]"] {
        let document = Document::parse(source.as_bytes(), &Limits::bounded()).unwrap();
        let output = document
            .to_json_checked(&Limits::bounded(), &NeverCancel)
            .unwrap();
        assert_eq!(serde_json::from_slice::<[u8; 2]>(&output).unwrap(), [1, 2]);
    }
    for source in ["!custom 7", "!<tag:yaml.org,2002:integer> 7"] {
        let error = Document::parse(source.as_bytes(), &Limits::bounded())
            .err()
            .unwrap();
        assert_eq!(
            error.disposition,
            regen_core::contracts::Disposition::InvalidInput
        );
    }
}
