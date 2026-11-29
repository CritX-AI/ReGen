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
