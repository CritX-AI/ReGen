// SPDX-License-Identifier: Apache-2.0
//! Original consumer regressions; no retained corpus or generated oracle.
#![cfg(feature = "json")]
mod common;
use regen_core::NeverCancel;
use regen_core::contracts::*;
#[cfg(any(feature = "yaml", feature = "toml"))]
use regen_formats::{Profile, compare, serialize};

#[test]
fn cancellation_interrupts_a_long_number_before_its_trailing_syntax_error() {
    struct CancelAfter(std::cell::Cell<u64>);
    impl regen_core::Cancellation for CancelAfter {
        fn is_cancelled(&self) -> bool {
            self.0.set(self.0.get() + 1);
            self.0.get() > 32
        }
    }
    let number = format!("{}e", "1".repeat(200_000));
    let result = regen_formats::json::check(
        number.as_bytes(),
        &Limits::bounded(),
        &CancelAfter(0.into()),
    );
    assert!(matches!(result, Err(e) if e.disposition == Disposition::Cancelled));
}

/// Grammar parity does not imply identical admission for a retained tree and a streaming writer.
#[test]
fn json_normalization_shares_storage_with_decoded_text() -> regen_core::Result<()> {
    use regen_formats::json::Document;
    let limits = Limits {
        memory_bytes: 12_500,
        ..Limits::bounded()
    };
    let escaped = format!("\"{}\"", "\\u0061".repeat(1_000));
    let normalize = |text: &[u8], limits: &Limits| {
        regen_formats::json_support::serialize(text, limits, &NeverCancel)
    };
    assert!(normalize(escaped.as_bytes(), &limits).is_err());
    let small = Limits {
        memory_bytes: 512,
        ..limits
    };
    assert_eq!(normalize(b"[0]", &small)?, b"[0]");
    assert!(Document::parse(b"[0]", &small).is_err());
    for text in [format!("\"{}\"", "x".repeat(129)), "1".repeat(129)] {
        assert!(matches!(normalize(text.as_bytes(), &small), Err(e) if e.message == "JSON scalar"));
        assert!(
            matches!(Document::parse(text.as_bytes(), &small), Err(e) if e.message == "JSON scalar")
        );
    }
    Ok(())
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_strings_and_keys_preserve_nonprintable_and_line_break_scalars() {
    let limits = Limits::bounded();
    for code in (0..=0x1f)
        .chain(0x7f..=0x9f)
        .chain([0x2028, 0x2029, 0xfeff, 0xfffe, 0xffff])
    {
        let expected = char::from_u32(code).unwrap().to_string();
        let scalar = format!("\"\\u{code:04x}\"");
        let source = format!("{scalar}: {scalar}\n");
        for input in [&scalar, &source] {
            let output = serialize(
                Profile::Yaml,
                input.as_bytes(),
                &limits,
                &NeverCancel,
                false,
            )
            .unwrap();
            let text = std::str::from_utf8(&output).unwrap();
            assert!(
                !text.contains(expected.as_str()),
                "literal U+{code:04X} in YAML source"
            );
            // The separately selected parser checks both validity and decoded value.
            if input == &scalar {
                let decoded: String = serde_saphyr::from_str(text).unwrap();
                assert_eq!(decoded, expected, "U+{code:04X}");
            } else {
                let decoded: std::collections::BTreeMap<String, String> =
                    serde_saphyr::from_str(text).unwrap();
                assert_eq!(decoded.len(), 1);
                assert_eq!(decoded.get(&expected), Some(&expected), "key U+{code:04X}");
            }
            assert!(
                compare(
                    Profile::Yaml,
                    input.as_bytes(),
                    &output,
                    &common::policy(),
                    &limits,
                    &NeverCancel
                )
                .unwrap()
            );
        }
    }
}

#[cfg(feature = "toml")]
#[test]
fn toml_del_strings_and_nested_keys_are_escaped_not_retyped() {
    let source = b"\"\\u007f\" = { \"\\u007f\" = \"\\u007f\" }\n";
    let output = serialize(
        Profile::Toml,
        source,
        &Limits::bounded(),
        &NeverCancel,
        true,
    )
    .unwrap();
    assert!(!output.contains(&0x7f));
    let decoded: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> =
        toml::from_str(std::str::from_utf8(&output).unwrap()).unwrap();
    assert_eq!(decoded["\u{7f}"]["\u{7f}"], "\u{7f}");
    assert!(
        compare(
            Profile::Toml,
            source,
            &output,
            &common::policy(),
            &Limits::bounded(),
            &NeverCancel
        )
        .unwrap()
    );
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_radix_values_keep_arbitrary_precision_in_all_numeric_consumers() {
    let limits = Limits::bounded();
    for (source, decimal) in [
        ("0x0000000000000000000000000000000000000000", "0"),
        ("0o0000000000000000000000000000000000000000", "0"),
        (
            "0xffffffffffffffffffffffffffffffff",
            "340282366920938463463374607431768211455",
        ),
        (
            "0o7777777777777777777777777777777777777777",
            "1329227995784915872903807060280344575",
        ),
        ("+000123", "123"),
        ("-000", "-0"),
    ] {
        let document = regen_formats::yaml::Document::parse(source.as_bytes(), &limits).unwrap();
        assert_eq!(
            document.to_json_checked(&limits, &NeverCancel).unwrap(),
            decimal.as_bytes()
        );
        let normalized = document.serialize(&limits, &NeverCancel).unwrap();
        assert_ne!(normalized, source.as_bytes());
        assert!(
            compare(
                Profile::Yaml,
                source.as_bytes(),
                &normalized,
                &common::policy(),
                &limits,
                &NeverCancel
            )
            .unwrap()
        );
        assert!(
            compare(
                Profile::Yaml,
                source.as_bytes(),
                decimal.as_bytes(),
                &common::policy(),
                &limits,
                &NeverCancel
            )
            .unwrap()
        );
        let changed = format!("{decimal}1");
        assert!(
            !compare(
                Profile::Yaml,
                source.as_bytes(),
                changed.as_bytes(),
                &common::policy(),
                &limits,
                &NeverCancel
            )
            .unwrap()
        );
    }
}

#[cfg(feature = "yaml")]
#[test]
fn saphyr_literal_merge_spelling_stays_in_the_admitted_profile() {
    for source in [
        b"<<: 1\n".as_slice(),
        b"outer: {<<: {<<: false}, value: 2}\n",
        b"<<: &v {a: 1}\ncopy: *v\n",
    ] {
        assert!(
            regen_formats::yaml::saphyr::compare(
                source,
                source,
                &common::policy(),
                &Limits::bounded(),
                &NeverCancel
            )
            .unwrap()
        );
    }
    for source in [
        b"!!merge '<<': 1\n".as_slice(),
        b"!custom value\n",
        b"<<: 1\n<<: 2\n",
    ] {
        let error = regen_formats::yaml::saphyr::compare(
            source,
            source,
            &common::policy(),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap_err();
        assert_eq!(error.disposition, Disposition::InvalidInput);
    }
}

#[cfg(feature = "yaml")]
fn assert_yaml_block_value(source: &str, expected: &str) {
    let limits = Limits::bounded();
    // Literal expectations come from YAML 1.2.2 productions 165, 173 and 182,
    // not from either consumer's output. Inspect the actual shared event path.
    let events: Vec<_> = granit_parser::Parser::new_from_str(source)
        .map(|event| event.unwrap())
        .filter_map(|(event, _)| match event {
            granit_parser::Event::Scalar(value, _, _, _) => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(events.len(), 1, "{source:?}");
    assert_eq!(events[0], expected, "raw granit event: {source:?}");
    let observed: String = serde_saphyr::from_str(source).unwrap();
    assert_eq!(observed, expected, "raw saphyr observation: {source:?}");

    let document = regen_formats::yaml::Document::parse(source.as_bytes(), &limits).unwrap();
    let regen_formats::yaml::Kind::String(value) = &document.root().kind else {
        panic!("block scalar lost its string type: {source:?}");
    };
    assert_eq!(value, expected, "native parsed value: {source:?}");
    assert_eq!(document.source().as_bytes(), source.as_bytes());
    let json = document.to_json_checked(&limits, &NeverCancel).unwrap();
    let decoded: String = serde_json::from_slice(&json).unwrap();
    assert_eq!(decoded, expected, "checked JSON conversion: {source:?}");
    let normalized = document.serialize(&limits, &NeverCancel).unwrap();
    let decoded: String = serde_saphyr::from_slice(&normalized).unwrap();
    assert_eq!(decoded, expected, "normalized YAML value: {source:?}");

    let quoted = serde_json::to_vec(expected).unwrap();
    let changed = serde_json::to_vec(&format!("{expected}\n")).unwrap();
    for comparator in [
        regen_formats::yaml::compare,
        regen_formats::yaml::saphyr::compare,
    ] {
        for equivalent in [quoted.as_slice(), normalized.as_slice()] {
            assert!(
                comparator(
                    source.as_bytes(),
                    equivalent,
                    &common::policy(),
                    &limits,
                    &NeverCancel,
                )
                .unwrap(),
                "semantic comparison: {source:?}"
            );
        }
        assert!(
            !comparator(
                source.as_bytes(),
                &changed,
                &common::policy(),
                &limits,
                &NeverCancel,
            )
            .unwrap(),
            "one extra LF must change the value: {source:?}"
        );
        let mut byte_policy = common::policy();
        byte_policy.trivia = EquivalencePolicyTrivia::Significant;
        assert!(
            comparator(
                source.as_bytes(),
                source.as_bytes(),
                &byte_policy,
                &limits,
                &NeverCancel,
            )
            .unwrap()
        );
        assert!(
            !comparator(
                source.as_bytes(),
                &normalized,
                &byte_policy,
                &limits,
                &NeverCancel,
            )
            .unwrap()
        );
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_block_scalar_eof_header_product_preserves_typed_values() {
    for style in ['|', '>'] {
        for indent in 0..=9 {
            for chomp in ["", "-", "+"] {
                for chomp_first in [false, true] {
                    let indicator = if indent == 0 {
                        String::new()
                    } else {
                        indent.to_string()
                    };
                    let header = if chomp_first {
                        format!("{style}{chomp}{indicator}")
                    } else {
                        format!("{style}{indicator}{chomp}")
                    };
                    for line_break in ["\n", "\r\n"] {
                        for terminal_breaks in 0..=2 {
                            let source = format!(
                                "{header}{line_break}{}cedar{}",
                                " ".repeat(indent.max(1)),
                                line_break.repeat(terminal_breaks),
                            );
                            let expected = match (chomp, terminal_breaks) {
                                ("-", _) | (_, 0) => "cedar",
                                ("+", 2) => "cedar\n\n",
                                _ => "cedar\n",
                            };
                            assert_yaml_block_value(&source, expected);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_block_scalar_eof_does_not_turn_indentation_into_a_line_break() {
    for style in ['|', '>'] {
        for indent in 0..=9 {
            let indicator = if indent == 0 {
                String::new()
            } else {
                indent.to_string()
            };
            for chomp in ["", "-", "+"] {
                for ending in ["\n", "\r\n"] {
                    for complete_empty_lines in 0..=2 {
                        let padding = " ".repeat(indent.max(1));
                        let source = format!(
                            "{style}{indicator}{chomp}{ending}{}{padding}",
                            format!("{padding}{ending}").repeat(complete_empty_lines),
                        );
                        let expected = if chomp == "+" {
                            "\n".repeat(complete_empty_lines)
                        } else {
                            String::new()
                        };
                        assert_yaml_block_value(&source, &expected);
                        let nested = format!("- {source}");
                        let document = regen_formats::yaml::Document::parse(
                            nested.as_bytes(),
                            &Limits::bounded(),
                        )
                        .unwrap();
                        let actual = document
                            .to_json_checked(&Limits::bounded(), &NeverCancel)
                            .unwrap();
                        assert_eq!(
                            serde_json::from_slice::<serde_json::Value>(&actual).unwrap(),
                            serde_json::json!([expected]),
                            "{nested:?}",
                        );
                    }
                }
            }
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_block_scalar_eof_retains_folding_empty_lines_and_content_spaces() {
    for (source, expected) in [
        ("|\n  cedar\n  birch", "cedar\nbirch"),
        (">\n  cedar\n  birch", "cedar birch"),
        (">-\n  cedar\n\n  birch\n", "cedar\nbirch"),
        (
            ">+\n\n  cedar\n    branch\n  birch",
            "\ncedar\n  branch\nbirch",
        ),
        ("|+\n  cedar\n ", "cedar\n"),
        ("|+\n  cedar\n\n ", "cedar\n\n"),
        ("|+\n  cedar ", "cedar "),
        (">+\n  cedar\n  \t", "cedar\n\t"),
        ("|\ncedar", "cedar"),
        (">\ncedar\nbirch", "cedar birch"),
        ("|+", ""),
        ("|+\n", ""),
        ("|+\n\n", "\n"),
        (">-\n  ", ""),
        ("|1+\n   ", "  "),
        (">+1\n   ", "  "),
        ("|+\n  \n ", "\n"),
        ("|+\n  \n  \n ", "\n\n"),
        ("|\n  \n ", ""),
        ("|-\n  \n ", ""),
        ("|+\n  cedar\n...\n", "cedar\n"),
        (">-\n  cedar\n...\n", "cedar"),
        ("|1\n...\n", ""),
        ("!!str &tree |2+ # header comment\n  cedar", "cedar"),
    ] {
        assert_yaml_block_value(source, expected);
        assert_yaml_block_value(&source.replace('\n', "\r\n"), expected);
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_block_scalar_eof_keeps_nested_original_occurrences_and_limits() {
    let limits = Limits::bounded();
    let source = "first: &tree |+\n  cèdre🌲\ncopy: *tree\nnested:\n  - >-\n    red\n    birch\n  - !!str |2+\n    oak";
    let expected =
        r#"{"first":"cèdre🌲\n","copy":"cèdre🌲\n","nested":["red birch","oak"]}"#.as_bytes();
    for source in [source.to_owned(), source.replace('\n', "\r\n")] {
        let bytes = source.as_bytes();
        let document = regen_formats::yaml::Document::parse(bytes, &limits).unwrap();
        let actual = document.to_json_checked(&limits, &NeverCancel).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&actual).unwrap(),
            serde_json::from_slice::<serde_json::Value>(expected).unwrap(),
        );
        let alias = document
            .nodes()
            .iter()
            .find(|node| matches!(node.kind, regen_formats::yaml::Kind::Alias(_)))
            .unwrap();
        assert_eq!(&source[alias.span.clone()], "*tree");
        let regen_formats::yaml::Kind::Alias(target) = alias.kind else {
            unreachable!();
        };
        assert_ne!(document.nodes()[target].anchor, 0);
        assert!(matches!(
            &document.nodes()[target].kind,
            regen_formats::yaml::Kind::String(value) if value == "cèdre🌲\n"
        ));
        let last = document.nodes().iter().find(|node| {
            matches!(&node.kind, regen_formats::yaml::Kind::String(value) if value == "oak")
        }).unwrap();
        assert_eq!(&source[last.span.clone()], "oak");
        assert_eq!(last.span.end, bytes.len());

        let mut lexical_end = 0;
        let mut alias_occurrences = 0;
        regen_formats::source_units(
            Profile::Yaml,
            bytes,
            "block-eof-original",
            &limits,
            &NeverCancel,
            |unit| {
                if *unit.universe == Universe::LexicalTrivia {
                    let span = unit.span.unwrap();
                    assert_eq!(span.start as usize, lexical_end);
                    lexical_end = span.end as usize;
                    assert!(source.is_char_boundary(lexical_end));
                }
                if *unit.universe == Universe::Syntax
                    && unit
                        .path
                        .iter()
                        .any(|component| component.0 == "alias-occurrence")
                {
                    alias_occurrences += 1;
                    let span = unit.span.unwrap();
                    assert_eq!(&bytes[span.start as usize..span.end as usize], b"*tree");
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(lexical_end, bytes.len());
        assert_eq!(alias_occurrences, 1);

        let normalized = document.serialize(&limits, &NeverCancel).unwrap();
        for comparator in [
            regen_formats::yaml::compare,
            regen_formats::yaml::saphyr::compare,
        ] {
            assert!(
                comparator(bytes, expected, &common::policy(), &limits, &NeverCancel,).unwrap()
            );
            assert!(
                comparator(bytes, &normalized, &common::policy(), &limits, &NeverCancel,).unwrap()
            );
        }
        let mut tiny = limits;
        tiny.stream_bytes = bytes.len() as u64 - 1;
        assert_eq!(
            regen_formats::yaml::Document::parse(bytes, &tiny)
                .err()
                .unwrap()
                .disposition,
            Disposition::LimitExceeded,
        );
        struct Cancel;
        impl regen_core::Cancellation for Cancel {
            fn is_cancelled(&self) -> bool {
                true
            }
        }
        assert_eq!(
            regen_formats::yaml::Document::parse_with_cancel(bytes, &limits, &Cancel)
                .err()
                .unwrap()
                .disposition,
            Disposition::Cancelled,
        );
    }
    for source in ["|0\n  cedar", "|2\n cedar", "|\n cedar\n---\n birch"] {
        assert_eq!(
            regen_formats::yaml::Document::parse(source.as_bytes(), &limits)
                .err()
                .unwrap()
                .disposition,
            Disposition::InvalidInput,
        );
    }
}

#[cfg(feature = "toml")]
#[test]
fn toml_exact_scalar_views_require_native_node_ownership() {
    use regen_formats::toml::{Document, ExactFloat, Scalar};
    let limits = Limits::bounded();
    for (left, right) in [
        (
            "x = 1.2500000000000000000000000000001\n",
            "x = 9.7500000000000000000000000000002\n",
        ),
        (
            "x = 1979-05-27T07:32:00.123456789123Z\n",
            "x = 1980-06-28T08:33:01.987654321987Z\n",
        ),
    ] {
        assert_eq!(left.len(), right.len());
        let a = Box::new(Document::parse(left.as_bytes(), &limits).unwrap());
        let b = Document::parse(right.as_bytes(), &limits).unwrap();
        let own = a.root()["x"].as_value().unwrap();
        let foreign = b.root()["x"].as_value().unwrap();
        assert!(a.raw(foreign).is_err());
        assert!(a.scalar(foreign).is_err());
        let cloned = own.clone();
        assert!(a.raw(&cloned).is_err());
        assert!(a.scalar(&cloned).is_err());
        let lexeme = left.strip_prefix("x = ").unwrap().trim_end();
        assert_eq!(a.raw(own).unwrap(), lexeme);
        match a.scalar(own).unwrap().unwrap() {
            Scalar::Float(ExactFloat::Finite(raw)) => assert_eq!(raw, lexeme),
            Scalar::Datetime(date) => {
                assert_eq!(date.lexeme, lexeme);
                assert_eq!(date.fraction, "123456789123");
            }
            _ => panic!("exact scalar type lost"),
        }
    }
    let nested = Document::parse(b"a = [{v = 1.25}, 2.5]\n[[rows]]\nx = 3.75\n", &limits).unwrap();
    let array = nested.root()["a"].as_array().unwrap();
    assert_eq!(
        nested
            .raw(
                array
                    .get(0)
                    .unwrap()
                    .as_inline_table()
                    .unwrap()
                    .get("v")
                    .unwrap()
            )
            .unwrap(),
        "1.25"
    );
    assert_eq!(nested.raw(array.get(1).unwrap()).unwrap(), "2.5");
    assert_eq!(
        nested
            .raw(
                nested.root()["rows"]
                    .as_array_of_tables()
                    .unwrap()
                    .get(0)
                    .unwrap()["x"]
                    .as_value()
                    .unwrap()
            )
            .unwrap(),
        "3.75"
    );
}

#[cfg(feature = "toml")]
#[test]
fn toml_integer_zero_has_one_value_but_spelling_and_float_zero_stay_distinct() {
    let limits = Limits::bounded();
    let mut policy = common::policy();
    policy.number = EquivalencePolicyNumber::ExactValue;
    policy.negative_zero = EquivalencePolicyNegativeZero::Distinct;
    for source in [b"x=-0".as_slice(), b"x=+0"] {
        assert!(
            compare(
                Profile::Toml,
                source,
                b"x=0",
                &policy,
                &limits,
                &NeverCancel
            )
            .unwrap()
        );
    }
    assert!(
        !compare(
            Profile::Toml,
            b"x=-0.0",
            b"x=0.0",
            &policy,
            &limits,
            &NeverCancel
        )
        .unwrap()
    );
    policy.number = EquivalencePolicyNumber::ExactSpelling;
    assert!(
        !compare(
            Profile::Toml,
            b"x=-0",
            b"x=0",
            &policy,
            &limits,
            &NeverCancel
        )
        .unwrap()
    );
}

#[cfg(feature = "toml")]
#[test]
fn toml_inline_pairs_reject_physical_breaks_in_every_key_and_container_context() {
    use regen_formats::{source_units, toml::Document};
    let limits = Limits::bounded();
    let check = |source: &str, offset: usize| {
        let check_error = |error: regen_core::Error| {
            assert_eq!(error.disposition, Disposition::InvalidInput, "{source:?}");
            assert_eq!(error.code, "toml_inline_pair_layout", "{source:?}");
            assert_eq!(error.phase, DiagnosticPhase::Input, "{source:?}");
            assert_eq!(error.offset, Some(offset as u64), "{source:?}");
        };
        check_error(Document::parse(source.as_bytes(), &limits).err().unwrap());
        check_error(
            source_units(
                Profile::Toml,
                source.as_bytes(),
                "inline-source",
                &limits,
                &NeverCancel,
                |_| Ok(()),
            )
            .unwrap_err(),
        );
        check_error(
            serialize(
                Profile::Toml,
                source.as_bytes(),
                &limits,
                &NeverCancel,
                false,
            )
            .unwrap_err(),
        );
        check_error(
            compare(
                Profile::Toml,
                source.as_bytes(),
                b"x=0",
                &common::policy(),
                &limits,
                &NeverCancel,
            )
            .unwrap_err(),
        );
    };
    for newline in ["\n", "\r\n"] {
        let mut pairs = Vec::new();
        for key in [
            "a",
            "\"a\"",
            "'a'",
            "\"\"",
            "a.b",
            "\"a.b\" . 'c=d,#[]{}'",
            "\"a\\\"#=[]{}\" . b",
            "'é' . \"\\u0061\"",
        ] {
            pairs.extend([
                format!("{key}{newline}=0"),
                format!("{key} ={newline}0"),
                format!("{key} # = , [ {{ punctuation is comment{newline}=0"),
                format!("{key}= # , [ {{ punctuation is comment{newline}0"),
                format!("{key}={newline}[\n0,\n]"),
                format!("{key}={newline}{{\nb=0,\n}}"),
                format!("{key}={newline}\"\"\"\ntext\n\"\"\""),
            ]);
        }
        pairs.extend([
            format!("a{newline}.b=0"),
            format!("a.{newline}b=0"),
            format!("\"a\"{newline} . 'b' = 0"),
            format!("\"a\" . # = comment{newline}'b'=0"),
        ]);
        for pair in pairs {
            let offset = pair.find(['\r', '\n']).unwrap();
            for (prefix, suffix) in [
                ("x={", "}"),
                ("x=[{", "}]"),
                ("x={outer={", "}}"),
                ("x={outer=[{", "}]}"),
                ("[outer]\nx={\n", "\n}"),
                ("[[rows]]\nx=[{\n", "\n}]"),
                ("x={previous=\"\"\"\ntext, = # [{}]\n\"\"\", next={", "}}"),
            ] {
                check(&format!("{prefix}{pair}{suffix}"), prefix.len() + offset);
            }
        }
        // Exercise complete documents, not just isolated inline expressions.
        let prefix = "s = \"\\x41\\e\"\nwhen = 1979-05-27T07:32Z\nlocal = 07:32\nsettings = {\n ";
        for pair in [
            format!("enabled{newline}= false,\n}}\n"),
            format!("enabled ={newline}false,\n}}\n"),
        ] {
            check(
                &format!("{prefix}{pair}"),
                prefix.len() + pair.find(['\r', '\n']).unwrap(),
            );
        }
    }
}

#[cfg(feature = "toml")]
#[test]
fn toml11_inline_containers_and_values_still_allow_multiline_layout() {
    use regen_formats::{source_units, toml::Document};
    let limits = Limits::bounded();
    for key in ["a", "\"a=#,[]{}\"", "'a.b'", "a . 'b' . \"c\"", "\"\""] {
        for value in [
            "0",
            "\"\\n=#,[]{}\"",
            "'=#,[]{}'",
            "[\n# comment = { [\n0,\n{ child = 1,\n},\n]",
            "{\n# comment = { [\nchild = 0,\nother = {\n nested = 1,\n},\n}",
            "\"\"\"\ntext = , # [{\nmore text\n\"\"\"",
            "'''\ntext = , # [{\nmore text\n'''",
            "\"\"\"continued\\\n  text\"\"\"",
            "1979-05-27 07:32Z",
        ] {
            for newline in ["\n", "\r\n"] {
                let source = format!(
                    "x = {{\n# before pair = [ {{\n{key} \t= \t{value}\n\
                     # after value = [ {{\n,\nother = {{\n}},\n}}\n"
                )
                .replace('\n', newline);
                Document::parse(source.as_bytes(), &limits).unwrap();
                source_units(
                    Profile::Toml,
                    source.as_bytes(),
                    "multiline-source",
                    &limits,
                    &NeverCancel,
                    |_| Ok(()),
                )
                .unwrap();
                let output = serialize(
                    Profile::Toml,
                    source.as_bytes(),
                    &limits,
                    &NeverCancel,
                    true,
                )
                .unwrap();
                assert!(
                    compare(
                        Profile::Toml,
                        source.as_bytes(),
                        &output,
                        &common::policy(),
                        &limits,
                        &NeverCancel,
                    )
                    .unwrap(),
                    "{source:?}"
                );
            }
        }
    }
    // Escaped newline characters in keys are data, not physical line breaks.
    Document::parse(b"x={\"a\\nb\"=0, 'a\\nb'=1}", &limits).unwrap();
}

#[cfg(feature = "toml")]
#[test]
fn toml_inline_layout_keeps_input_utf8_and_lexical_depth_precedence() {
    use regen_formats::toml::Document;
    for depth in [1, 2, 3, 63, 64] {
        let mut limits = Limits::bounded();
        limits.depth = depth;
        for count in [depth - 1, depth] {
            let source = format!(
                "x={{a=\n{}0{}}}",
                "[".repeat(count as usize),
                "]".repeat(count as usize),
            );
            let error = Document::parse(source.as_bytes(), &limits).err().unwrap();
            assert_eq!(error.phase, DiagnosticPhase::Input);
            if count == depth {
                assert_eq!(error.disposition, Disposition::LimitExceeded);
                assert_eq!(error.offset, Some(6 + depth - 1));
                assert_eq!(error.message, "TOML lexical nesting");
            } else {
                assert_eq!(error.disposition, Disposition::InvalidInput);
                assert_eq!(error.code, "toml_inline_pair_layout");
                assert_eq!(error.offset, Some(5));
            }
        }
    }
    let mut limits = Limits::bounded();
    limits.depth = 3;
    for source in [
        "x={a=\n0,b=[[[0]]]}",
        "x={a=[[[0]]],b=\n0}",
        "x={a=\n\"[{{[]}}]\",b=[[[0]]]}",
        "x={a= # ignored [[[{{{\n0,b=[[[0]]]}",
        "x={a=\n0,b=[[[", // Depth still precedes malformed/unclosed grammar.
    ] {
        let error = Document::parse(source.as_bytes(), &limits).err().unwrap();
        assert_eq!(error.disposition, Disposition::LimitExceeded, "{source:?}");
        assert_eq!(error.message, "TOML lexical nesting", "{source:?}");
        assert_eq!(
            error.offset,
            Some((source.rfind("[[[").unwrap() + 2) as u64),
            "{source:?}"
        );
    }
    let source = b"x={a=\n0}";
    limits.input_resource_bytes = source.len() as u64 - 1;
    let error = Document::parse(source, &limits).err().unwrap();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(error.phase, DiagnosticPhase::Admission);
    assert_eq!(error.offset, None);
    limits = Limits::bounded();
    let source = b"x={a=\n0}\xff";
    let error = Document::parse(source, &limits).err().unwrap();
    assert_eq!(error.code, "utf8");
    assert_eq!(error.phase, DiagnosticPhase::Input);
    assert_eq!(error.offset, Some(source.len() as u64 - 1));
    // The first physical split owns the diagnostic, not a later nested split.
    let error = Document::parse(b"x={a\r\n=0,b={c=\n1}}", &limits)
        .err()
        .unwrap();
    assert_eq!(error.code, "toml_inline_pair_layout");
    assert_eq!(error.offset, Some(4));
}

#[cfg(feature = "yaml")]
#[test]
#[ignore = "timing-sensitive cancellation and grace-period experiment"]
fn yaml_radix_cancellation_grace() {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::{Duration, Instant},
    };
    struct Flag(Arc<AtomicBool>);
    impl regen_core::Cancellation for Flag {
        fn is_cancelled(&self) -> bool {
            self.0.load(Ordering::Acquire)
        }
    }
    for radix in ["0x", "0o"] {
        for length in [200_000, 400_000, 800_000] {
            let source = format!(
                "{radix}{}",
                if radix == "0x" { "f" } else { "7" }.repeat(length)
            );
            let limits = Limits::bounded();
            let cancellation = Arc::new(AtomicBool::new(false));
            let flag = Flag(Arc::clone(&cancellation));
            let (started_tx, started_rx) = mpsc::sync_channel(0);
            let (result_tx, result_rx) = mpsc::sync_channel(1);
            let worker = std::thread::spawn(move || {
                let document =
                    regen_formats::yaml::Document::parse(source.as_bytes(), &limits).unwrap();
                started_tx.send(()).unwrap();
                let result = document.to_json_checked(&limits, &flag).map(|_| ());
                result_tx.send(result).unwrap();
            });
            started_rx.recv().unwrap(); // Admission completed; decimal conversion is the measured phase.
            std::thread::sleep(Duration::from_millis(10));
            assert!(
                matches!(result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
                "experiment did not overlap radix work"
            );
            let requested = Instant::now();
            cancellation.store(true, Ordering::Release);
            let error = result_rx
                .recv_timeout(Duration::from_millis(limits.cancel_grace_ms))
                .expect("radix conversion exceeded selected cancellation grace")
                .unwrap_err();
            assert_eq!(error.disposition, Disposition::Cancelled);
            eprintln!(
                "{radix} digits={length} cancel={:?} grace={}ms",
                requested.elapsed(),
                limits.cancel_grace_ms
            );
            worker.join().unwrap();
        }
    }
}

#[test]
fn ordinary_provider_json_reports_preserve_typed_write_failures() {
    use regen_core::{
        ArtifactStorage, BindingStorage, BorrowedReader, Cancellation, InvocationContext,
        OperationProvider, OutputSink, SinkError, StreamHandle, sha256, with_artifact_views,
    };
    use regen_formats::{
        Profile,
        provider::{FormatProvider, with_descriptor},
    };
    use std::cell::Cell;
    struct Cancel(Cell<bool>);
    impl Cancellation for Cancel {
        fn is_cancelled(&self) -> bool {
            self.0.get()
        }
    }
    struct Sink<'a> {
        failure: Option<SinkError>,
        cancel: &'a Cancel,
        payload_seen: bool,
        diagnostic: Option<String>,
    }
    impl OutputSink for Sink<'_> {
        fn begin(
            &mut self,
            declaration: &OutputDeclaration<'_>,
        ) -> Result<StreamHandle, SinkError> {
            assert_eq!(declaration.role.0, "comparison");
            Ok(StreamHandle(0))
        }
        fn write(&mut self, _: StreamHandle, _: &[u8]) -> Result<(), SinkError> {
            self.payload_seen = true;
            if let Some(error) = self.failure {
                return Err(error);
            }
            // Accept the first serde payload fragment, cancel before the next.
            self.cancel.0.set(true);
            Ok(())
        }
        fn end(&mut self, _: StreamHandle) -> Result<(), SinkError> {
            panic!("failed report must not be closed as a successful artifact")
        }
        fn diagnostic(&mut self, diagnostic: &Diagnostic<'_>) -> Result<(), SinkError> {
            self.diagnostic = Some(diagnostic.code.0.to_owned());
            Ok(())
        }
    }
    let limits = Limits::bounded();
    let profile = BindingStorage::new(
        Profile::Json.id(),
        "1.0.0",
        sha256(regen_core::PROFILES_BYTES),
    )
    .unwrap();
    let config_schema = BindingStorage::new(
        "urn:regen:formats:config:1",
        "1.0.0",
        sha256(regen_formats::CONFIG_SCHEMA_BYTES),
    )
    .unwrap();
    let result_schema = BindingStorage::new(
        "urn:regen:formats:results:1",
        "1.0.0",
        sha256(regen_formats::RESULT_SCHEMA_BYTES),
    )
    .unwrap();
    let config = serde_json::to_vec(&serde_json::json!({
        "format": "regen.compare-config/1", "policy": common::policy(),
        "expected_relation": null
    }))
    .unwrap();
    let declaration = serde_json::to_vec(&serde_json::json!({
        "id": "comparison", "role": "comparison", "media_type": "application/json",
        "profile": result_schema, "kind": "report", "maximum_bytes": limits.report_bytes
    }))
    .unwrap();
    let input = b"{\"value\":false}";
    let metadata = [
        ArtifactStorage::capture(
            "original",
            "source",
            "application/json",
            profile.clone(),
            input,
        )
        .unwrap(),
        ArtifactStorage::capture(
            "config",
            "config",
            "application/json",
            config_schema.clone(),
            &config,
        )
        .unwrap(),
        ArtifactStorage::capture(
            "declaration",
            "output-declaration",
            "application/json",
            result_schema.clone(),
            &declaration,
        )
        .unwrap(),
        ArtifactStorage::capture("other", "source", "application/json", profile, input).unwrap(),
    ];
    let mut reader = BorrowedReader::default();
    for (artifact, bytes) in metadata.iter().zip([
        input.as_slice(),
        config.as_slice(),
        declaration.as_slice(),
        input.as_slice(),
    ]) {
        reader.insert(artifact, bytes).unwrap();
    }
    let package = include_bytes!("data_regressions.rs");
    config_schema.with_view(|config_schema| {
        result_schema.with_view(|result_schema| {
            with_descriptor(
                Profile::Json,
                &sha256(package),
                config_schema,
                result_schema,
                &[],
                &[],
                |descriptor| {
                    let provider = FormatProvider::new(descriptor, Profile::Json).unwrap();
                    let descriptor_bytes = serde_json::to_vec(descriptor).unwrap();
                    with_artifact_views(&metadata.iter().collect::<Vec<_>>(), |artifacts| {
                        let resources = [
                            Resource {
                                logical_id: &Path("config"),
                                artifact: &artifacts[1],
                                kind: ResourceKind::Data,
                                base: None,
                            },
                            Resource {
                                logical_id: &Path("declaration"),
                                artifact: &artifacts[2],
                                kind: ResourceKind::Data,
                                base: None,
                            },
                        ];
                        let resource_refs = [&resources[0], &resources[1]];
                        let closure = sha256(&serde_json::to_vec(&resource_refs).unwrap());
                        let resources = ResourceSet {
                            format: ResourceSetFormat,
                            resolution: ResourceSetResolution,
                            resources: &resource_refs,
                            closure_sha256: &Digest(&closure),
                        };
                        let descriptor_digest = sha256(&descriptor_bytes);
                        let runtime_digest = sha256(package);
                        let implementation = Implementation {
                            adapter_id: descriptor.id,
                            version: descriptor.version,
                            package_sha256: descriptor.package_sha256,
                            descriptor_sha256: &Digest(&descriptor_digest),
                            runtime_closure: &ByteBinding {
                                sha256: &Digest(&runtime_digest),
                                bytes: package.len() as u64,
                            },
                        };
                        let operation = OperationBinding {
                            implementation: &implementation,
                            operation: &Operation::Compare,
                            profile: artifacts[0].profile,
                            config: &BoundDocument {
                                artifact: &artifacts[1],
                                schema: config_schema,
                            },
                        };
                        let policy = common::policy();
                        let evaluation = EvaluationPolicy {
                            dimensions: &[],
                            equivalence: &policy,
                            inverse_mode: &InverseMode::PrimaryOutputOnly,
                            inverse: None,
                            comparator: None,
                            extractor: &operation,
                            expected_relation: None,
                            isolation: EvaluationPolicyIsolation::TrustedInProcess,
                            payload_disclosure_required: &Bool(false),
                        };
                        let invocation = Invocation {
                            format: InvocationFormat,
                            request_id: &Id("typed-report-errors"),
                            contract_major: InvocationContractMajor,
                            contract_minor: InvocationContractMinor,
                            operation: &operation,
                            inputs: &[&artifacts[0], &artifacts[3]],
                            resources: &resources,
                            expected_outputs: &[],
                            evaluation: &evaluation,
                            limits: &limits,
                        };
                        for (failure, expected) in [
                            (Some(SinkError::Cancelled), Disposition::Cancelled),
                            (Some(SinkError::LimitExceeded), Disposition::LimitExceeded),
                            (Some(SinkError::IoUncertain), Disposition::ProviderError),
                            (None, Disposition::Cancelled),
                        ] {
                            let cancel = Cancel(Cell::new(false));
                            let mut sink = Sink {
                                failure,
                                cancel: &cancel,
                                payload_seen: false,
                                diagnostic: None,
                            };
                            let context = InvocationContext {
                                invocation: &invocation,
                                reader: &reader,
                                cancellation: &cancel,
                            };
                            assert_eq!(provider.invoke(&context, &mut sink), expected);
                            assert!(sink.payload_seen, "did not exercise JSON report payload");
                            assert_eq!(
                                sink.diagnostic.as_deref(),
                                Some(match expected {
                                    Disposition::Cancelled => "cancelled",
                                    Disposition::LimitExceeded => "limit_exceeded",
                                    _ => "format_sink",
                                })
                            );
                        }
                    });
                },
            )
            .unwrap()
        })
    });
}

#[cfg(feature = "yaml")]
fn encoded_yaml(text: &str, width: usize, little: bool, bom: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    for character in bom.then_some('\u{feff}').into_iter().chain(text.chars()) {
        match width {
            1 => bytes.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes()),
            2 => {
                for unit in character.encode_utf16(&mut [0; 2]) {
                    bytes.extend_from_slice(&if little {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    });
                }
            }
            4 => bytes.extend_from_slice(&if little {
                (character as u32).to_le_bytes()
            } else {
                (character as u32).to_be_bytes()
            }),
            _ => unreachable!(),
        }
    }
    bytes
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_encodings_preserve_values_aliases_and_original_byte_inventories() {
    let source = "first: &stem \"é😀\"\r\ncopy: *stem\r\nflag: false\r\n";
    let limits = Limits::bounded();
    for (width, little) in [(1, false), (2, false), (2, true), (4, false), (4, true)] {
        for bom in [false, true] {
            let bytes = encoded_yaml(source, width, little, bom);
            let document = regen_formats::yaml::Document::parse(&bytes, &limits).unwrap();
            let json = document.to_json_checked(&limits, &NeverCancel).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&json).unwrap(),
                serde_json::json!({"first":"é😀", "copy":"é😀", "flag":false}),
            );
            let alias = document
                .nodes()
                .iter()
                .find(|node| matches!(node.kind, regen_formats::yaml::Kind::Alias(_)))
                .unwrap();
            let expected_start =
                encoded_yaml(&source[..source.find("*stem").unwrap()], width, little, bom).len();
            assert_eq!(alias.span, expected_start..expected_start + 5 * width);
            assert_eq!(
                &bytes[alias.span.clone()],
                encoded_yaml("*stem", width, little, false)
            );
            let mut lexical_end = 0;
            let mut breaks = 0;
            regen_formats::source_units(
                Profile::Yaml,
                &bytes,
                "encoded-original",
                &limits,
                &NeverCancel,
                |unit| {
                    if let Some(span) = unit.span {
                        assert!(span.start <= span.end && span.end <= bytes.len() as u64);
                        if width != 1 {
                            assert_eq!(span.start as usize % width, 0);
                            assert_eq!(span.end as usize % width, 0);
                        }
                        if *unit.universe == Universe::LexicalTrivia {
                            assert_eq!(span.start as usize, lexical_end);
                            lexical_end = span.end as usize;
                            if unit.path.iter().any(|part| part.0 == "crlf") {
                                assert_eq!(span.end - span.start, (2 * width) as u64);
                                breaks += 1;
                            }
                        }
                    }
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(lexical_end, bytes.len());
            assert_eq!(breaks, 3);
            let mut flag_seen = false;
            regen_formats::source_index(
                Profile::Yaml,
                &bytes,
                "encoded-original",
                &limits,
                &NeverCancel,
                |node| {
                    if node.kind == "boolean"
                        && node.address.iter().any(|part| {
                            matches!(part.value, regen_formats::SourceAddressValue::Key("flag"))
                        })
                    {
                        flag_seen = true;
                        let start = encoded_yaml(
                            &source[..source.find("false").unwrap()],
                            width,
                            little,
                            bom,
                        )
                        .len();
                        assert_eq!(node.start, Some(start));
                        assert_eq!(node.end, Some(start + 5 * width));
                    }
                    Ok(())
                },
            )
            .unwrap();
            assert!(flag_seen);
            let normalized = document.serialize(&limits, &NeverCancel).unwrap();
            for comparator in [
                regen_formats::yaml::compare,
                regen_formats::yaml::saphyr::compare,
            ] {
                assert!(
                    comparator(
                        &bytes,
                        &normalized,
                        &common::policy(),
                        &limits,
                        &NeverCancel
                    )
                    .unwrap()
                );
            }
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_encoding_and_syntax_errors_use_original_byte_offsets() {
    use regen_formats::yaml::Document;
    let limits = Limits::bounded();
    for (bytes, offset) in [
        (vec![0xff, 0xfe, 0x00, 0xd8], 2),
        (vec![0xfe, 0xff, 0xdc, 0x00], 2),
        (vec![0xff, 0xfe, 0x61], 2),
        (vec![0, 0, 0xfe, 0xff, 0, 0x11, 0, 0], 4),
        (vec![0xff, 0xfe, 0, 0, 0, 0xd8, 0, 0], 4),
        (vec![0, 0, 0xfe, 0xff, 0, 0], 4),
    ] {
        let error = Document::parse(&bytes, &limits).err().unwrap();
        assert_eq!(error.code, "yaml_encoding");
        assert_eq!(error.disposition, Disposition::InvalidInput);
        assert_eq!(error.offset, Some(offset));
        let mut tiny = limits;
        tiny.input_resource_bytes = bytes.len() as u64 - 1;
        assert_eq!(
            Document::parse(&bytes, &tiny).err().unwrap().disposition,
            Disposition::LimitExceeded
        );
    }
    let source = "s: \"😀\"\nbroken: [}\n";
    let utf8_error = Document::parse(source.as_bytes(), &limits).err().unwrap();
    let before_error = &source[..utf8_error.offset.unwrap() as usize];
    for (width, little) in [(2, false), (2, true), (4, false), (4, true)] {
        for bom in [false, true] {
            let bytes = encoded_yaml(source, width, little, bom);
            let error = Document::parse(&bytes, &limits).err().unwrap();
            assert_eq!(error.code, utf8_error.code);
            assert_eq!(
                error.offset,
                Some(encoded_yaml(before_error, width, little, bom).len() as u64)
            );
            struct Cancel;
            impl regen_core::Cancellation for Cancel {
                fn is_cancelled(&self) -> bool {
                    true
                }
            }
            assert_eq!(
                Document::parse_with_cancel(&bytes, &limits, &Cancel)
                    .err()
                    .unwrap()
                    .disposition,
                Disposition::Cancelled,
            );
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_short_encoded_streams_keep_empty_and_scalar_meaning() {
    use regen_formats::yaml::{Document, Kind};
    let limits = Limits::bounded();
    for (width, little) in [(1, false), (2, false), (2, true), (4, false), (4, true)] {
        for bom in [false, true] {
            for text in ["", "a"] {
                let bytes = encoded_yaml(text, width, little, bom);
                let document = Document::parse(&bytes, &limits).unwrap();
                if text.is_empty() {
                    assert!(matches!(document.root().kind, Kind::Null));
                    assert_eq!(document.root().span.end, bytes.len());
                } else {
                    assert!(matches!(&document.root().kind, Kind::String(value) if value == "a"));
                    assert_eq!(
                        &bytes[document.root().span.clone()],
                        encoded_yaml("a", width, little, false)
                    );
                }
            }
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_exact_number_spelling_is_encoding_independent_and_never_missing_equal() {
    let limits = Limits::bounded();
    let mut policy = common::policy();
    policy.number = EquivalencePolicyNumber::ExactSpelling;
    for (width, little) in [(2, false), (2, true), (4, false), (4, true)] {
        for bom in [false, true] {
            let left = encoded_yaml("n: 0x10\n", width, little, bom);
            let changed = encoded_yaml("n: 17\n", width, little, bom);
            assert!(
                !compare(
                    Profile::Yaml,
                    &left,
                    &changed,
                    &policy,
                    &limits,
                    &NeverCancel
                )
                .unwrap()
            );
            assert!(
                compare(
                    Profile::Yaml,
                    &left,
                    b"n: 0x10\n",
                    &policy,
                    &limits,
                    &NeverCancel
                )
                .unwrap()
            );
            assert!(
                !compare(
                    Profile::Yaml,
                    &left,
                    b"n: 16\n",
                    &policy,
                    &limits,
                    &NeverCancel
                )
                .unwrap()
            );
            let aliases = "a: &number !!int \"16\"\nb: *number\n";
            let wide = encoded_yaml(aliases, width, little, bom);
            assert!(
                compare(
                    Profile::Yaml,
                    &wide,
                    aliases.as_bytes(),
                    &policy,
                    &limits,
                    &NeverCancel
                )
                .unwrap()
            );
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml11_directive_keeps_yaml12_core_types_in_consumers() {
    use regen_formats::yaml::{Document, Kind, NumberKind};
    let limits = Limits::bounded();
    // Expectations are prescribed by YAML 1.2.2 §10.3.2, not parser output.
    for (scalar, expected, kind) in [
        ("no", serde_json::json!("no"), "string"),
        ("yes", serde_json::json!("yes"), "string"),
        ("on", serde_json::json!("on"), "string"),
        ("off", serde_json::json!("off"), "string"),
        ("NO", serde_json::json!("NO"), "string"),
        ("YES", serde_json::json!("YES"), "string"),
        ("ON", serde_json::json!("ON"), "string"),
        ("OFF", serde_json::json!("OFF"), "string"),
        ("true", serde_json::json!(true), "boolean"),
        ("false", serde_json::json!(false), "boolean"),
        ("012", serde_json::json!(12), "integer"),
        ("0o12", serde_json::json!(10), "integer"),
        ("0x10", serde_json::json!(16), "integer"),
        ("1.5", serde_json::json!(1.5), "float"),
        ("1:20", serde_json::json!("1:20"), "string"),
    ] {
        let source = format!("%YAML 1.1\n---\n{scalar}\n");
        let yaml12 = format!("%YAML 1.2\n---\n{scalar}\n");
        let document = Document::parse(source.as_bytes(), &limits).unwrap();
        assert_eq!(document.source(), source);
        assert_eq!(
            match document.root().kind {
                Kind::String(_) => "string",
                Kind::Bool(_) => "boolean",
                Kind::Number {
                    kind: NumberKind::Integer,
                    ..
                } => "integer",
                Kind::Number {
                    kind: NumberKind::Float,
                    ..
                } => "float",
                _ => panic!("unexpected scalar kind for {scalar}"),
            },
            kind
        );
        let json = document.to_json_checked(&limits, &NeverCancel).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&json).unwrap(),
            expected
        );
        let normalized = document.serialize(&limits, &NeverCancel).unwrap();
        let prefix = "%YAML 1.1\n---\nflag: ";
        let mapping = format!("{prefix}{scalar}\n");
        let mut indexed = 0;
        regen_formats::source_index(
            Profile::Yaml,
            mapping.as_bytes(),
            "yaml11-cli-source",
            &limits,
            &NeverCancel,
            |node| {
                assert!(node.address.iter().any(|part| matches!(
                    part.value,
                    regen_formats::SourceAddressValue::Key("flag")
                )));
                assert_eq!(
                    node.kind,
                    if matches!(kind, "integer" | "float") {
                        "number"
                    } else {
                        kind
                    }
                );
                assert_eq!(node.start, Some(prefix.len()));
                assert_eq!(node.end, Some(prefix.len() + scalar.len()));
                indexed += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(indexed, 1);
        for equivalent in [yaml12.as_bytes(), normalized.as_slice()] {
            assert!(
                compare(
                    Profile::Yaml,
                    source.as_bytes(),
                    equivalent,
                    &common::policy(),
                    &limits,
                    &NeverCancel
                )
                .unwrap()
            );
            let observed = regen_formats::yaml::saphyr::compare(
                source.as_bytes(),
                equivalent,
                &common::policy(),
                &limits,
                &NeverCancel,
            );
            if scalar == "012" {
                // The existing observer rejects leading-zero decimal integer syntax,
                // then infers a float. Do not hide that independent typed disagreement.
                let error = observed.unwrap_err();
                assert_eq!(error.disposition, Disposition::Unsupported);
                assert_eq!(error.code, "yaml_saphyr_type_disagreement");
            } else {
                assert!(observed.unwrap());
            }
        }
        if kind == "string" {
            assert!(
                !compare(
                    Profile::Yaml,
                    source.as_bytes(),
                    b"false\n",
                    &common::policy(),
                    &limits,
                    &NeverCancel
                )
                .unwrap()
            );
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml11_non_ascii_break_characters_stay_in_plain_and_quoted_values() {
    use regen_formats::yaml::{Document, Kind};
    let limits = Limits::bounded();
    // YAML 1.2.2 §5.4 keeps these three characters as content even for 1.1 input.
    for separator in ['\u{85}', '\u{2028}', '\u{2029}'] {
        let expected = format!("é😀a{separator}b");
        let quoted = serde_json::to_vec(&expected).unwrap();
        for scalar in [
            expected.clone(),
            format!("'{expected}'"),
            format!("\"{expected}\""),
        ] {
            let source = format!("%YAML 1.1\n---\n{scalar}\n");
            let yaml12 = format!("%YAML 1.2\n---\n{scalar}\n");
            let document = Document::parse(source.as_bytes(), &limits).unwrap();
            assert!(matches!(&document.root().kind, Kind::String(value) if value == &expected));
            assert_eq!(document.source(), source);
            assert_eq!(
                &source.as_bytes()[document.root().span.clone()],
                scalar.as_bytes()
            );
            let json = document.to_json_checked(&limits, &NeverCancel).unwrap();
            assert_eq!(serde_json::from_slice::<String>(&json).unwrap(), expected);
            let normalized = document.serialize(&limits, &NeverCancel).unwrap();
            for comparator in [
                regen_formats::yaml::compare,
                regen_formats::yaml::saphyr::compare,
            ] {
                for equivalent in [yaml12.as_bytes(), quoted.as_slice(), normalized.as_slice()] {
                    assert!(
                        comparator(
                            source.as_bytes(),
                            equivalent,
                            &common::policy(),
                            &limits,
                            &NeverCancel
                        )
                        .unwrap()
                    );
                }
            }
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml11_directives_preserve_original_bytes_in_every_encoding() {
    use regen_formats::yaml::{Document, Kind};
    let source = "%YAML 1.1\r\n---\r\ntext: \"é😀a\u{85}b\u{2028}c\u{2029}d\"\r\nplain: é😀a\u{85}b\u{2028}c\u{2029}d\r\nwords: [no, yes, on, off]\r\nflag: false\r\nnumber: 012\r\n";
    let expected_text = "é😀a\u{85}b\u{2028}c\u{2029}d";
    let yaml12 = source.replacen("%YAML 1.1", "%YAML 1.2", 1);
    let limits = Limits::bounded();
    for (width, little) in [(1, false), (2, false), (2, true), (4, false), (4, true)] {
        for bom in [false, true] {
            let bytes = encoded_yaml(source, width, little, bom);
            let document = Document::parse(&bytes, &limits).unwrap();
            assert_eq!(
                document.source(),
                if bom {
                    format!("\u{feff}{source}")
                } else {
                    source.to_owned()
                }
            );
            let json = document.to_json_checked(&limits, &NeverCancel).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&json).unwrap(),
                serde_json::json!({
                    "text": expected_text, "plain": expected_text,
                    "words": ["no", "yes", "on", "off"], "flag": false, "number": 12,
                })
            );
            let text_nodes: Vec<_> = document
                .nodes()
                .iter()
                .filter(|node| matches!(&node.kind, Kind::String(value) if value == expected_text))
                .collect();
            assert_eq!(text_nodes.len(), 2);
            for (node, spelling) in text_nodes
                .iter()
                .zip([format!("\"{expected_text}\""), expected_text.to_owned()])
            {
                let start = encoded_yaml(
                    &source[..source.rfind(&spelling).unwrap()],
                    width,
                    little,
                    bom,
                )
                .len();
                let encoded = encoded_yaml(&spelling, width, little, false);
                assert_eq!(node.span, start..start + encoded.len());
                assert_eq!(&bytes[node.span.clone()], encoded);
            }
            let mut lexical_end = 0;
            let mut crlf = 0;
            regen_formats::source_units(
                Profile::Yaml,
                &bytes,
                "yaml11-original",
                &limits,
                &NeverCancel,
                |unit| {
                    if *unit.universe == Universe::LexicalTrivia {
                        let span = unit.span.unwrap();
                        assert_eq!(span.start as usize, lexical_end);
                        lexical_end = span.end as usize;
                        if unit.path.iter().any(|part| part.0 == "crlf") {
                            assert_eq!(
                                &bytes[span.start as usize..span.end as usize],
                                encoded_yaml("\r\n", width, little, false)
                            );
                            crlf += 1;
                        }
                        assert!(!unit.path.iter().any(|part| part.0 == "line-ending"));
                    }
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(lexical_end, bytes.len());
            assert_eq!(crlf, 7);
            let mut seen = 0;
            regen_formats::source_index(
                Profile::Yaml,
                &bytes,
                "yaml11-original",
                &limits,
                &NeverCancel,
                |node| {
                    if node.address.iter().any(|part| {
                        matches!(part.value, regen_formats::SourceAddressValue::Key("flag"))
                    }) {
                        assert_eq!(node.kind, "boolean");
                        let start = encoded_yaml(
                            &source[..source.find("false").unwrap()],
                            width,
                            little,
                            bom,
                        )
                        .len();
                        assert_eq!(node.start, Some(start));
                        assert_eq!(node.end, Some(start + 5 * width));
                        seen += 1;
                    }
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(seen, 1);
            assert!(
                compare(
                    Profile::Yaml,
                    &bytes,
                    yaml12.as_bytes(),
                    &common::policy(),
                    &limits,
                    &NeverCancel
                )
                .unwrap()
            );
            // The separately selected observer's existing leading-zero boundary
            // remains explicit and identical under either directive.
            for other in [bytes.as_slice(), yaml12.as_bytes()] {
                let error = regen_formats::yaml::saphyr::compare(
                    other,
                    other,
                    &common::policy(),
                    &limits,
                    &NeverCancel,
                )
                .unwrap_err();
                assert_eq!(error.disposition, Disposition::Unsupported);
                assert_eq!(error.code, "yaml_saphyr_type_disagreement");
            }
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml11_acceptance_keeps_directive_errors_document_limits_and_offsets() {
    use regen_formats::yaml::Document;
    let limits = Limits::bounded();
    for (source, code, offset) in [
        ("%YAML 1.1\n%YAML 1.1\n---\nyes\n", "yaml_syntax", 10),
        ("%YAML 1.1\n%YAML 1.2\n---\nyes\n", "yaml_syntax", 10),
        ("%YAML 1\n---\nyes\n", "yaml_syntax", 0),
        ("%YAML .1\n---\nyes\n", "yaml_syntax", 0),
        ("%YAML 1.\n---\nyes\n", "yaml_syntax", 0),
        ("%YAML 2.0\n---\nyes\n", "yaml_syntax", 0),
        ("%YAML 0.1\n---\nyes\n", "yaml_syntax", 0),
        ("%YAML 1.0\n---\nyes\n", "yaml_version", 10),
        ("%YAML 1.3\n---\nyes\n", "yaml_version", 10),
        (
            "%YAML 1.1\n---\nyes\n...\n---\nno\n",
            "yaml_multiple_documents",
            22,
        ),
    ] {
        for (width, little) in [(1, false), (2, false), (2, true), (4, false), (4, true)] {
            for bom in [false, true] {
                let bytes = encoded_yaml(source, width, little, bom);
                let error = Document::parse(&bytes, &limits).err().unwrap();
                assert_eq!(error.disposition, Disposition::InvalidInput, "{source:?}");
                assert_eq!(error.code, code, "{source:?}");
                assert_eq!(
                    error.offset,
                    Some(encoded_yaml(&source[..offset], width, little, bom).len() as u64),
                    "{source:?}"
                );
                assert!(
                    regen_formats::source_index(
                        Profile::Yaml,
                        &bytes,
                        "invalid-yaml11",
                        &limits,
                        &NeverCancel,
                        |_| Ok(())
                    )
                    .is_err()
                );
            }
        }
    }
    let bytes = b"%YAML 1.1\n---\nyes\n";
    let mut tiny = limits;
    tiny.input_resource_bytes = bytes.len() as u64 - 1;
    assert_eq!(
        Document::parse(bytes, &tiny).err().unwrap().disposition,
        Disposition::LimitExceeded
    );
    struct Cancel;
    impl regen_core::Cancellation for Cancel {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert_eq!(
        Document::parse_with_cancel(bytes, &limits, &Cancel)
            .err()
            .unwrap()
            .disposition,
        Disposition::Cancelled
    );
}

#[cfg(feature = "toml")]
#[test]
fn malformed_dotted_key_is_refused_before_span_extraction() {
    let bytes = include_bytes!("../../../fuzz/corpus/toml/recovery");
    assert!(matches!(
        regen_formats::toml::Document::parse(bytes, &Limits::bounded()),
        Err(error) if error.code == "toml_syntax" && error.offset.is_some_and(|offset| offset <= bytes.len() as u64)
    ));
}

#[cfg(feature = "report-map")]
#[test]
fn malformed_nested_mapping_is_refused_at_admission() {
    use regen_formats::report_map::{MapLimits, apply};
    let mapping = include_bytes!("../../../fuzz/corpus/mapping/nested-array-openings");
    assert!(
        matches!(apply(mapping, b"", &MapLimits::default(), &NeverCancel),
        Err(error) if error.code == "limit_exceeded" && error.mapping_line == Some(20)
            && error.message == "mapping line 20: TOML lexical nesting")
    );
}

#[cfg(feature = "toml")]
#[test]
fn header_after_dotted_key_preserves_the_implicit_table() {
    let invalid = b"[a.b.c]\n[a]\nb.y.z = 1\n[a.b]\n";
    assert!(matches!(
        regen_formats::toml::Document::parse(invalid, &Limits::bounded()),
        Err(error) if error.code == "toml_syntax"
    ));
    let valid = b"[a.b.c]\n[a]\n[a.b]\ny.z = 1\n";
    let parsed = regen_formats::toml::Document::parse(valid, &Limits::bounded());
    assert!(parsed.is_ok_and(|doc| doc.root()["a"]["b"]["y"]["z"].as_integer() == Some(1)));
}
