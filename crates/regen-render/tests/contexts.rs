// SPDX-License-Identifier: Apache-2.0
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::encode::{self, Context, Conversion};
#[test]
fn literal_oracles_are_distinct_across_all_six_contexts() {
    let input = br#""<>&\"'\n""#;
    let cases: &[(Context, &[u8])] = &[
        (Context::PlainText, b"<>&\"'\n"),
        (Context::HtmlText, b"&lt;&gt;&amp;&quot;&#39;\n"),
        (Context::JsonDocument, br#""<>&\"'\n""#),
        (Context::CssString, b"\"\\3c \\3e \\26 \\22 '\\a \""),
        (Context::JsString, b"\"\\u003c\\u003e\\u0026\\\"'\\n\""),
        (Context::JsModule, b"export default \"<>&\\\"'\\n\";\n"),
    ];
    for (context, expected) in cases {
        let actual = encode::encode(
            input,
            *context,
            Conversion::StringOnly,
            false,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(actual, *expected, "{context:?}");
        let mut wrong = expected.to_vec();
        wrong.push(b'!');
        assert_ne!(actual, wrong);
    }
}
#[test]
fn exact_json_preserves_numbers_and_falsey_values_without_binary64() {
    let source = br#" {"huge":900719925474099312345678901234567890,"tiny":1e-999,"n":null,"f":false,"a":[],"o":{}} "#;
    let expected = br#"{"huge":900719925474099312345678901234567890,"tiny":1e-999,"n":null,"f":false,"a":[],"o":{}}"#;
    assert_eq!(
        encode::encode(
            source,
            Context::JsonDocument,
            Conversion::ExactJson,
            false,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap(),
        expected
    );
    for source in [
        b"9007199254740993".as_slice(),
        b"0.1",
        br#"{"__proto__":1}"#,
    ] {
        assert!(
            encode::encode(
                source,
                Context::JsModule,
                Conversion::ExactJson,
                false,
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
        );
    }
    assert_eq!(
        encode::encode(
            b"0.5",
            Context::JsModule,
            Conversion::ExactJson,
            false,
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap(),
        b"export default 0.5;\n"
    );
}
#[test]
fn context_and_type_confusion_fail_closed() {
    for context in [
        Context::HtmlText,
        Context::JsonDocument,
        Context::CssString,
        Context::JsString,
        Context::JsModule,
        Context::PlainText,
    ] {
        assert!(
            encode::encode(
                br#""</script><img onerror=x>""#,
                context,
                Conversion::StringOnly,
                true,
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
        );
        assert!(
            encode::encode(
                b"false",
                context,
                Conversion::StringOnly,
                false,
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
        );
    }
    assert!(
        encode::encode(
            br#""\u0000""#,
            Context::CssString,
            Conversion::StringOnly,
            false,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
    assert!(
        encode::encode(
            br#"{"x":0,"x":1}"#,
            Context::JsonDocument,
            Conversion::ExactJson,
            false,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
    let mut limits = Limits::bounded();
    limits.output_bytes = 2;
    assert!(
        encode::encode(
            br#""<&""#,
            Context::HtmlText,
            Conversion::StringOnly,
            false,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
}
