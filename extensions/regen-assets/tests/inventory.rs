// SPDX-License-Identifier: Apache-2.0
use regen_assets::{Language, inventory::source_units};
use regen_core::{Cancellation, contracts::*};
struct Never;
impl Cancellation for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}
struct Cancel;
impl Cancellation for Cancel {
    fn is_cancelled(&self) -> bool {
        true
    }
}
#[test]
fn opaque_accepts_all_bytes_without_inventing_inner_grammar() {
    let bytes: Vec<_> = (0u8..=255).collect();
    let mut units = Vec::new();
    source_units(
        &bytes,
        "opaque",
        Language::Copy,
        [].iter(),
        &Limits::bounded(),
        &Never,
        |unit| {
            units.push(serde_json::to_value(unit).unwrap());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(units.len(), 1);
    assert_eq!(units[0]["universe"], "source_bytes");
    assert_eq!(units[0]["span"]["start"], 0);
    assert_eq!(units[0]["span"]["end"], 256);
    assert_eq!(units[0]["span"]["sha256"], regen_core::sha256(&bytes));
}
#[test]
fn lexical_leaves_own_bom_crlf_escape_unicode_and_terminal_trivia_once() {
    let source = "\u{feff}/*! a\r\n */a{--x:'\\1f600 😀é';}\r\n ";
    let bytes = source.as_bytes();
    let mut ownership = vec![0; bytes.len()];
    let mut syntax = 0;
    source_units(
        bytes,
        "css",
        Language::Css,
        [].iter(),
        &Limits::bounded(),
        &Never,
        |unit| {
            if *unit.universe == Universe::LexicalTrivia {
                let span = unit.span.unwrap();
                for n in &mut ownership[span.start as usize..span.end as usize] {
                    *n += 1;
                }
            }
            if *unit.universe == Universe::Syntax {
                syntax += 1;
            }
            Ok(())
        },
    )
    .unwrap();
    assert!(ownership.iter().all(|n| *n == 1));
    // The genuine whole-document grammar roots are denominator context, not
    // invented native productions; real observations remain additional units.
    assert_eq!(syntax, 1);
}
#[test]
fn empty_source_retains_root_and_malformed_utf8_is_not_repaired() {
    let mut count = 0;
    source_units(
        b"",
        "empty",
        Language::Copy,
        [].iter(),
        &Limits::bounded(),
        &Never,
        |unit| {
            assert_eq!(unit.span.unwrap().end, 0);
            count += 1;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(
        source_units(
            &[0xff],
            "bad",
            Language::Css,
            [].iter(),
            &Limits::bounded(),
            &Never,
            |_| Ok(())
        )
        .unwrap_err()
        .disposition,
        Disposition::InvalidInput
    );
}
#[test]
fn cancellation_precedes_inventory_emission() {
    assert_eq!(
        source_units(
            b"a{}",
            "cancel",
            Language::Css,
            [].iter(),
            &Limits::bounded(),
            &Cancel,
            |_| panic!("cancelled source was emitted")
        )
        .unwrap_err()
        .disposition,
        Disposition::Cancelled
    );
}
#[test]
fn native_spans_cannot_bisect_original_utf8_or_invent_ranges() {
    let event = regen_assets::Event {
        universe: Universe::Syntax,
        kind: "native-node".into(),
        start: Some(1),
        end: Some(2),
        path: vec![],
        path_encodings: vec![],
        value: String::new(),
        value_encoding: "text".into(),
        artifact: Some("original".into()),
    };
    let error = source_units(
        "😀".as_bytes(),
        "original",
        Language::Javascript,
        [event].iter(),
        &Limits::bounded(),
        &Never,
        |_| Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::InvalidInput);
}
#[test]
fn spanless_native_values_keep_unknown_location() {
    let event = regen_assets::Event {
        universe: Universe::TypedValues,
        kind: "decoded-native-value".into(),
        start: None,
        end: None,
        path: vec!["literal".into()],
        path_encodings: vec!["text".into()],
        value: "value".into(),
        value_encoding: "text".into(),
        artifact: Some("original".into()),
    };
    let mut values = Vec::new();
    source_units(
        b"'value'",
        "original",
        Language::Javascript,
        [event].iter(),
        &Limits::bounded(),
        &Never,
        |unit| {
            values.push(serde_json::to_value(unit).unwrap());
            Ok(())
        },
    )
    .unwrap();
    assert!(values.last().unwrap()["span"].is_null());
}

#[test]
fn empty_native_source_retains_byte_lexical_syntax_value_roots_not_fake_branches() {
    let mut units = Vec::new();
    source_units(
        b"",
        "empty-native",
        Language::Css,
        [].iter(),
        &Limits::bounded(),
        &Never,
        |unit| {
            units.push(serde_json::to_value(unit).unwrap());
            Ok(())
        },
    )
    .unwrap();
    for universe in ["source_bytes", "lexical_trivia", "syntax", "typed_values"] {
        let roots: Vec<_> = units.iter().filter(|u| u["universe"] == universe).collect();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0]["span"]["artifact_id"], "empty-native");
        assert_eq!(roots[0]["span"]["start"], 0);
        assert_eq!(roots[0]["span"]["end"], 0);
    }
    assert!(!units.iter().any(|u| u["universe"] == "program_branches"));
    assert!(
        units
            .iter()
            .filter(|u| u["universe"] == "syntax" || u["universe"] == "typed_values")
            .all(|u| u["path"].as_array().unwrap().is_empty())
    );
}
#[test]
fn encoded_native_path_keeps_encoding_and_original_code_units_separate() {
    let event = regen_assets::Event {
        universe: Universe::TypedValues,
        kind: "native-string".into(),
        start: None,
        end: None,
        path: vec!["0000d800".into()],
        path_encodings: vec!["utf16-code-units-hex".into()],
        value: "0000d800".into(),
        value_encoding: "utf16-code-units-hex".into(),
        artifact: Some("original".into()),
    };
    let mut units = Vec::new();
    source_units(
        b"\"\\0\\ud800\"",
        "original",
        Language::Javascript,
        [event].iter(),
        &Limits::bounded(),
        &Never,
        |unit| {
            units.push(serde_json::to_value(unit).unwrap());
            Ok(())
        },
    )
    .unwrap();
    let last = units.last().unwrap();
    assert!(last["span"].is_null());
    let path = last["path"].as_array().unwrap();
    assert!(
        path.windows(2)
            .any(|w| w[0] == "utf16-code-units-hex" && w[1] == "0000d800")
    );
}

#[test]
fn policy_selector_accepts_identifier_grammar_without_filename_restrictions() {
    let longest = "a".repeat(128);
    for id in [
        "urn:example:assets",
        "adapter/with/slashes",
        "CON",
        "Mixed.Case",
        longest.as_str(),
    ] {
        assert!(regen_core::valid_id(id));
        let selected = regen_assets::provider::policy_logical_id(id).unwrap();
        assert!(regen_core::portable_path(&selected));
        assert_eq!(
            selected,
            format!("asset-policy-{}.json", regen_core::sha256(id.as_bytes()))
        );
    }
    assert_ne!(
        regen_assets::provider::policy_logical_id("Mixed.Case").unwrap(),
        regen_assets::provider::policy_logical_id("mixed.case").unwrap(),
    );
    assert!(regen_assets::provider::policy_logical_id("../not-an-id").is_err());
}

#[test]
fn asset_result_empty_report_shape_matches_the_frozen_generic_schema() {
    let results: serde_json::Value =
        serde_json::from_slice(include_bytes!("../contracts/result.schema.json")).unwrap();
    let mut generic: serde_json::Value =
        serde_json::from_slice(regen_core::EMPTY_INVENTORIES_SCHEMA_BYTES).unwrap();
    let root = generic.as_object_mut().unwrap();
    root.remove("$schema");
    root.remove("$id");
    assert_eq!(results["$defs"]["EmptyInventories"], generic);
}
