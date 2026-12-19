// SPDX-License-Identifier: Apache-2.0
use regen_core::{
    ColumnUnit,
    contracts::{Disposition, Limits},
    coordinates, sha256,
};
use regen_formats::json::{Decimal, Document, Kind, Value};

#[test]
fn exact_large_decimal_and_spelling_roundtrip() {
    let input = br#"[900719925474099312345678901234567890,-0,1.2300e+4000,1e999999999999999999999999999999999]"#;
    let limits = Limits::bounded();
    let document = Document::parse(input, &limits).unwrap();
    let mut output = Vec::new();
    Value::Source(document.root())
        .write_json(&mut output, limits.output_bytes)
        .unwrap();
    assert_eq!(output, input);
    assert_eq!(document.digest(), sha256(input));
    assert!(Decimal::from_token("9007199254740993") > Decimal::from_token("9007199254740992"));
    assert!(
        Decimal::from_token("1e999999999999999999999999999999999")
            > Decimal::from_token("9e999999999999999999999999999999998")
    );
    assert!(Decimal::from_token("-0") < Decimal::from_token("0"));
    assert_eq!(Decimal::from_token("1.000e2"), Decimal::from_token("100"));
    assert_eq!(Decimal::from_token("0e99"), Decimal::from_token("0.000"));
}
#[test]
fn duplicate_keys_are_decoded_before_comparison() {
    for input in [
        br#"{"a":1,"a":2}"#.as_slice(),
        br#"{"a":1,"\u0061":2}"#,
        br#"{"x":{"a":false,"a":null}}"#,
    ] {
        assert_eq!(
            Document::parse(input, &Limits::bounded()).unwrap_err().code,
            "duplicate_key"
        );
    }
}
#[test]
fn absence_null_false_zero_and_empty_are_not_coerced() {
    let document = Document::parse(
        br#"{"null":null,"false":false,"zero":0,"empty":""}"#,
        &Limits::bounded(),
    )
    .unwrap();
    assert!(document.root().get("absent").is_none());
    assert!(matches!(
        document.root().field("null").unwrap().kind,
        Kind::Null
    ));
    assert!(matches!(
        document.root().field("false").unwrap().kind,
        Kind::Bool(false)
    ));
    assert!(matches!(
        document.root().field("zero").unwrap().kind,
        Kind::Number("0")
    ));
    assert_eq!(
        document.root().field("empty").unwrap().string().unwrap(),
        ""
    );
}
#[test]
fn original_spans_non_bmp_and_crlf_coordinates() {
    let source = "{\r\n  \"title\": \"😀e\u{301}\",\r\n  \"flag\": false\r\n}";
    let document = Document::parse(source.as_bytes(), &Limits::bounded()).unwrap();
    let title = document.root().field("title").unwrap();
    assert_eq!(document.raw(title).unwrap(), "\"😀e\u{301}\"");
    assert_eq!(
        coordinates(source, title.span.start as u64, ColumnUnit::UnicodeScalar)
            .unwrap()
            .line,
        2
    );
    let after_emoji = title.span.start + 1 + '😀'.len_utf8();
    assert_eq!(
        coordinates(source, after_emoji as u64, ColumnUnit::Utf16)
            .unwrap()
            .column,
        coordinates(source, after_emoji as u64, ColumnUnit::UnicodeScalar)
            .unwrap()
            .column
            + 1
    );
    assert!(
        coordinates(
            source,
            (title.span.start + 2) as u64,
            ColumnUnit::UnicodeScalar
        )
        .is_err()
    );
    assert!(coordinates(source, 2, ColumnUnit::UnicodeScalar).is_err());
    let other = Document::parse(b"null", &Limits::bounded()).unwrap();
    assert!(document.raw(other.root()).is_err());
}
#[test]
fn malformed_utf8_bom_syntax_surrogates_and_bounds_reject() {
    for input in [
        b"\xff".as_slice(),
        b"\xef\xbb\xbfnull",
        br#""\ud800""#,
        br#""\udc00""#,
        b"[1,]",
        b"{\"a\":1,}",
        b"01",
        b"1.",
        b"1e+",
        b"NaN",
        b"//x\nnull",
        b"true false",
    ] {
        assert!(
            Document::parse(input, &Limits::bounded()).is_err(),
            "{input:?}"
        );
    }
    let mut limits = Limits::bounded();
    limits.depth = 1;
    assert_eq!(
        Document::parse(b"[[[0]]]", &limits)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    let mut limits = Limits::bounded();
    limits.units = 2;
    assert!(Document::parse(b"[0,1]", &limits).is_err());
    let mut limits = Limits::bounded();
    limits.stream_bytes = 3;
    assert!(Document::parse(b"null", &limits).is_err());
    let mut limits = Limits::bounded();
    limits.memory_bytes = 16;
    assert!(Document::parse(b"[0]", &limits).is_err());
}

#[test]
fn escaped_nul_and_controls_are_valid_unicode_scalars_not_raw_controls() {
    let document = Document::parse(br#""\u0000\b\t\n\r""#, &Limits::bounded()).unwrap();
    assert_eq!(
        document.root().string().unwrap().as_bytes(),
        &[0, 8, 9, 10, 13]
    );
    let mut output = Vec::new();
    Value::Source(document.root())
        .write_json(&mut output, 1024)
        .unwrap();
    let reparsed = Document::parse(&output, &Limits::bounded()).unwrap();
    assert_eq!(
        reparsed.root().string().unwrap(),
        document.root().string().unwrap()
    );
}

#[test]
fn bounded_metadata_integer_accepts_exact_mathematical_integer_tokens() {
    for (token, expected) in [
        ("1.0", 1),
        ("10e-1", 1),
        ("0.0100e2", 1),
        ("100.0e-2", 1),
        ("1.234e3", 1234),
        ("-0", 0),
        ("-0.000e99999999999999999999999", 0),
        ("184467440737095516150e-1", u64::MAX),
    ] {
        let document = Document::parse(token.as_bytes(), &Limits::bounded()).unwrap();
        assert_eq!(document.root().integer(u64::MAX).unwrap(), expected);
        let mut output = Vec::new();
        Value::Source(document.root())
            .write_json(&mut output, 1024)
            .unwrap();
        assert_eq!(output, token.as_bytes());
    }
    for token in [
        "0.1",
        "1e-99999999999999999999999",
        "-1.0",
        "184467440737095516160e-1",
        "1e999999999999999999999999",
    ] {
        let document = Document::parse(token.as_bytes(), &Limits::bounded()).unwrap();
        assert!(document.root().integer(u64::MAX).is_err());
    }
    let document = Document::parse(b"1e1", &Limits::bounded()).unwrap();
    assert!(document.root().integer(9).is_err());
}

#[test]
fn nested_array_storage_never_exceeds_the_selected_budget() {
    use regen_formats::json::Node;
    fn array_storage(node: &Node<'_>) -> usize {
        match &node.kind {
            Kind::Array(values) => {
                values.capacity() * std::mem::size_of::<Node<'_>>()
                    + values.iter().map(array_storage).sum::<usize>()
            }
            _ => 0,
        }
    }
    let input = b"[[[null]]]";
    let mut limits = Limits::bounded();
    limits.memory_bytes = (input.len() + 8 * std::mem::size_of::<Node<'_>>()) as u64;
    match Document::parse(input, &limits) {
        Ok(document) => {
            let retained_lower_bound = input.len() + array_storage(document.root());
            assert!(
                retained_lower_bound as u64 <= limits.memory_bytes,
                "retained storage {retained_lower_bound} exceeds budget {} (reported {})",
                limits.memory_bytes,
                document.storage_bytes()
            );
        }
        Err(error) => assert_eq!(error.disposition, Disposition::LimitExceeded),
    }
}

#[test]
fn borrowed_scalars_and_decoding_capacity_are_accounted_before_exposure() {
    use std::borrow::Cow;
    let input = br#"["borrowed",123456789012345678901234567890e999999,"\u0061\uD83D\uDE00"]"#;
    let document = Document::parse(input, &Limits::bounded()).unwrap();
    let values = document.root().array().unwrap();
    assert!(matches!(
        values[0].kind,
        Kind::String(Cow::Borrowed("borrowed"))
    ));
    assert!(matches!(
        values[1].kind,
        Kind::Number("123456789012345678901234567890e999999")
    ));
    let retained = input.len()
        + std::mem::size_of::<regen_formats::json::Node<'_>>()
        + 64
        + match &document.root().kind {
            Kind::Array(values) => {
                values.capacity() * std::mem::size_of::<regen_formats::json::Node<'_>>()
                    + values
                        .iter()
                        .map(|n| match &n.kind {
                            Kind::String(Cow::Owned(s)) => s.capacity(),
                            _ => 0,
                        })
                        .sum::<usize>()
            }
            _ => unreachable!(),
        };
    assert!(document.storage_bytes() >= retained as u64);
    let mut limits = Limits::bounded();
    limits.memory_bytes = 1;
    assert_eq!(
        Document::parse(input, &limits).unwrap_err().disposition,
        Disposition::LimitExceeded
    );
}

/// The plain path (DD-21 rule 1): no value count applies, and what protects the parse is its budget.
fn plain() -> Limits {
    regen_formats::source::RunPath::Plain.limits(&Limits::bounded())
}
/// The refusal of a parse that must refuse, or a stand-in that the assertions after it reject.
fn refused<T>(result: regen_core::Result<T>) -> regen_core::Error {
    result
        .err()
        .unwrap_or_else(|| regen_core::Error::invalid("accepted", "the document was accepted"))
}
/// `count` repetitions of what `item` writes for each index, one after the other.
fn repeated(count: usize, item: impl Fn(&mut String, usize)) -> String {
    (0..count).fold(String::new(), |mut text, index| {
        item(&mut text, index);
        text
    })
}

#[test]
fn a_plain_parse_counts_no_values_against_the_unit_ceiling() -> regen_core::Result<()> {
    let input = format!("[{}0]", "0,".repeat(1_000_000));
    let mut evidence = Limits::bounded();
    evidence.units = 1_000_000;
    let error = refused(Document::parse(input.as_bytes(), &evidence));
    assert_eq!(
        (error.disposition, error.message.as_str()),
        (Disposition::LimitExceeded, "JSON value count")
    );
    let document = Document::parse(input.as_bytes(), &plain())?;
    assert_eq!(document.root().array()?.len(), 1_000_001);
    Ok(())
}

#[test]
fn each_refusal_of_the_parser_names_its_limit_and_both_quantities() {
    let input = format!("[{}0]", "[0],".repeat(10_000));
    let mut limits = plain();
    limits.memory_bytes = 64 * 1024;
    let error = refused(Document::parse(input.as_bytes(), &limits));
    assert_eq!(
        (error.disposition, error.message.as_str()),
        (Disposition::LimitExceeded, "JSON view storage")
    );
    let refusal = regen_formats::source::Refusal::of(&error);
    assert_eq!(
        refusal.map(|refusal| (refusal.limit, refusal.allowed)),
        Some(("memory_bytes", 64 * 1024))
    );
    assert!(refusal.is_some_and(|refusal| refusal.observed > refusal.allowed));

    let mut limits = plain();
    limits.depth = 3;
    let error = refused(Document::parse(b"[[[[0]]]]", &limits));
    assert_eq!(error.message, "JSON depth");
    assert_eq!(
        regen_formats::source::Refusal::of(&error).map(|refusal| (
            refusal.limit,
            refusal.observed,
            refusal.allowed
        )),
        Some(("depth", 4, 3))
    );
    assert!(Document::parse(b"[[[0]]]", &limits).is_ok());

    let mut limits = plain();
    limits.stream_bytes = 3;
    let error = refused(Document::parse(b"null", &limits));
    assert_eq!(error.message, "JSON input bytes");
    assert_eq!(
        regen_formats::source::Refusal::of(&error).map(|refusal| (
            refusal.limit,
            refusal.observed,
            refusal.allowed,
            refusal.exact
        )),
        Some(("stream_bytes", 4, 3, true))
    );

    let mut limits = plain();
    limits.output_bytes = 3;
    let error = refused(regen_formats::json_support::serialize(
        b"null",
        &limits,
        &regen_core::NeverCancel,
    ));
    assert_eq!(error.message, "serialized output bytes");
    assert_eq!(
        regen_formats::source::Refusal::of(&error)
            .map(|r| (r.limit, r.observed, r.allowed, r.exact)),
        Some(("output_bytes", 4, 3, false))
    );
}

#[test]
fn a_parsed_container_holds_exactly_its_children() -> regen_core::Result<()> {
    let input = br#"[[0],[1,2],{"a":[[3]]},[]]"#;
    let document = Document::parse(input, &plain())?;
    let capacity = |node: &regen_formats::json::Node<'_>| match &node.kind {
        Kind::Array(values) => values.capacity(),
        Kind::Object(members) => members.capacity(),
        _ => usize::MAX,
    };
    assert_eq!(
        document
            .root()
            .array()?
            .iter()
            .map(capacity)
            .collect::<Vec<_>>(),
        [1, 2, 1, 0]
    );
    // What is charged is what is held: the input, the root's allowance and the exact containers.
    let node = size_of::<regen_formats::json::Node<'_>>() as u64;
    let member = size_of::<regen_formats::json::Member<'_>>() as u64;
    assert_eq!(
        document.storage_bytes(),
        input.len() as u64 + 64 + node + 4 * node + node + 2 * node + member + node + node
    );
    Ok(())
}

#[test]
fn duplicate_members_of_a_wide_object_are_refused_where_they_occur() {
    use std::fmt::Write as _;
    for width in [3, 16, 17, 100, 5_000] {
        let mut input = String::from("{");
        input.push_str(&repeated(width, |text, i| {
            let _ = write!(text, "\"k{i}\":{i},");
        }));
        let duplicate = input.len();
        input.push_str("\"k1\":0}");
        let error = refused(Document::parse(input.as_bytes(), &plain()));
        assert_eq!(error.code, "duplicate_key", "{width}");
        assert_eq!(error.message, "duplicate object member \"k1\"", "{width}");
        assert_eq!(error.offset, Some(duplicate as u64), "{width}");
        // Escaped spellings of one name are one name.
        let escaped = input.replace("\"k1\":0}", "\"k\\u0031\":0}");
        assert_eq!(
            refused(Document::parse(escaped.as_bytes(), &plain())).code,
            "duplicate_key"
        );
        let distinct = input.replace("\"k1\":0}", "\"k1x\":0}");
        assert!(Document::parse(distinct.as_bytes(), &plain()).is_ok());
    }
}

#[test]
fn strings_with_long_runs_end_and_fail_where_they_did() -> regen_core::Result<()> {
    let long = "x".repeat(200_000);
    let input = format!("[\"{long}\",\"a\\nb\"]");
    let document = Document::parse(input.as_bytes(), &plain())?;
    let values = document
        .root()
        .array()?
        .iter()
        .map(regen_formats::json::Node::string)
        .collect::<regen_core::Result<Vec<_>>>()?;
    assert_eq!(values, [long.as_str(), "a\nb"]);
    for (input, message, at) in [
        (format!("\"{long}"), "unterminated string", long.len() + 1),
        (
            format!("\"{long}\u{1}\""),
            "unescaped control in string",
            long.len() + 2,
        ),
        (format!("\"{long}\\x\""), "invalid escape", long.len() + 3),
        (
            format!("\"{long}\\u12g4\""),
            "invalid Unicode escape",
            long.len() + 5,
        ),
    ] {
        let error = refused(Document::parse(input.as_bytes(), &plain()));
        assert_eq!(error.message, message);
        assert_eq!(error.offset, Some(at as u64), "{message}");
    }
    Ok(())
}

/// Valid and invalid documents for comparing the streamed reader with the parsed tree.
fn streamed_cases() -> Vec<String> {
    use std::fmt::Write as _;
    let long = "y".repeat(70_000);
    let members = repeated(40, |text, i| {
        let _ = write!(text, "\"k{i}\":{i},");
    });
    [
        "null",
        " true ",
        "false",
        "0",
        "-0.5e+3",
        "\"a\\u00e9\\ud83d\\ude00\\n\"",
        "[]",
        "{}",
        "[1,[2,[3,{}]],{\"a\":{\"b\":[null]}}]",
        "{\"a\":1,\"b\":{\"a\":2},\"c\":[{\"a\":3}]}",
        "{\"a\":1,\"a\":2}",
        "{\"a\":{\"x\":1,\"x\":2}}",
        "{\"k\\u0031\":1,\"k1\":2}",
        "[1,]",
        "{\"a\":1,}",
        "01",
        "1.",
        "1e+",
        "NaN",
        "//x\nnull",
        "true false",
        "[1 2]",
        "{\"a\" 1}",
        "{1:2}",
        "\"\\x\"",
        "\"\\u12g4\"",
        "\"\u{1}\"",
        "\"\\ud800\"",
        "\"\\udc00\"",
        "[",
        "{",
        "\"",
        "",
        " ",
        "[[[[[[[[[[0]]]]]]]]]]",
        "\u{feff}null",
        "\"\\ud800\\u0041\"",
    ]
    .iter()
    .map(|case| (*case).to_owned())
    .chain([
        format!("[\"{long}\",\"{long}\\t\"]"),
        format!("{{{members}\"k7\":0}}"),
        format!("{{{members}\"k77\":0}}"),
    ])
    .collect()
}

/// The check without a tree and the normalization written as it is read accept and refuse exactly what the
/// parser does, with the same diagnostic at the same offset, and write what the tree writes.
#[test]
fn the_streamed_check_and_normalization_agree_with_the_parsed_tree() {
    let cases = streamed_cases();
    let mut deep = plain();
    deep.depth = 5;
    let mut counted = Limits::bounded();
    counted.units = 6;
    let key = |error: &regen_core::Error| {
        (
            error.disposition,
            error.code,
            error.message.clone(),
            error.offset,
        )
    };
    for limits in [plain(), deep, counted] {
        for case in &cases {
            let parsed = Document::parse(case.as_bytes(), &limits).and_then(|document| {
                let mut output = Vec::new();
                Value::Source(document.root()).write_json(&mut output, limits.output_bytes)?;
                Ok(output)
            });
            let checked =
                regen_formats::json::check(case.as_bytes(), &limits, &regen_core::NeverCancel);
            let normalized = regen_formats::json_support::serialize(
                case.as_bytes(),
                &limits,
                &regen_core::NeverCancel,
            );
            match &parsed {
                Ok(output) => {
                    assert!(checked.is_ok(), "{case:?}: {checked:?}");
                    assert_eq!(normalized.as_ref().ok(), Some(output), "{case:?}");
                }
                Err(error) => {
                    assert_eq!(
                        checked.err().as_ref().map(key),
                        Some(key(error)),
                        "{case:?}"
                    );
                    assert_eq!(
                        normalized.err().as_ref().map(key),
                        Some(key(error)),
                        "{case:?}"
                    );
                }
            }
        }
    }
    // Output beyond its limit is refused only once the document was read whole: a later syntax error
    // is still the refusal.
    let mut limits = plain();
    limits.output_bytes = 8;
    let serialize = |input: &[u8]| {
        refused(regen_formats::json_support::serialize(
            input,
            &limits,
            &regen_core::NeverCancel,
        ))
        .message
    };
    assert_eq!(serialize(b"[1,2,3,4,5,6]"), "serialized output bytes");
    assert_eq!(serialize(b"[1,2,3,4,5,6,]"), "expected JSON value");
}

/// One object of a million distinct members is read within the budget, and a duplicate after them is refused
/// at its own position with the same message: names are compared through a set once there are more than
/// sixteen.
#[test]
fn an_object_of_a_million_members_is_read_and_its_late_duplicate_refused() -> regen_core::Result<()>
{
    use std::fmt::Write as _;
    let members = repeated(1_000_000, |text, i| {
        let _ = write!(text, "\"f{i}\":{i},");
    });
    let started = std::time::Instant::now();
    let input = format!("{{{members}\"last\":0}}");
    let document = Document::parse(input.as_bytes(), &plain())?;
    assert_eq!(document.root().object()?.len(), 1_000_001);
    assert!(
        regen_formats::json::check(input.as_bytes(), &plain(), &regen_core::NeverCancel).is_ok()
    );
    let duplicate = format!("{{{members}\"f999999\":0}}");
    for error in [
        refused(Document::parse(duplicate.as_bytes(), &plain())),
        refused(regen_formats::json::check(
            duplicate.as_bytes(),
            &plain(),
            &regen_core::NeverCancel,
        )),
    ] {
        assert_eq!(error.message, "duplicate object member \"f999999\"");
        assert_eq!(error.offset, Some(members.len() as u64 + 1));
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(60));
    Ok(())
}
