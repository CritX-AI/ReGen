// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "json")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{Profile, source_index};
fn nodes(profile: Profile, bytes: &[u8]) -> Vec<serde_json::Value> {
    let mut result = Vec::new();
    source_index(
        profile,
        bytes,
        "buffer",
        &Limits::bounded(),
        &NeverCancel,
        |node| {
            result.push(serde_json::to_value(node).unwrap());
            Ok(())
        },
    )
    .unwrap();
    result
}
#[test]
fn json_addresses_keep_string_keys_ordinals_exact_numbers_and_unicode_crlf_bytes() {
    let bytes = "{\r\n\"0\":\"ä🌍\",\"list\":[9007199254740993]}".as_bytes();
    let indexed = nodes(Profile::Json, bytes);
    assert!(
        indexed
            .iter()
            .all(|node| !node["address"].as_array().unwrap().is_empty())
    );
    let value = indexed
        .iter()
        .find(|node| node["address"] == serde_json::json!([{"kind":"value","value":"0"}]))
        .unwrap();
    assert_eq!(value["kind"], "string");
    let start = value["start"].as_u64().unwrap() as usize;
    let end = value["end"].as_u64().unwrap() as usize;
    assert_eq!(&bytes[start..end], "\"ä🌍\"".as_bytes());
    let number = indexed
        .iter()
        .find(|node| node["kind"] == "number")
        .unwrap();
    assert_eq!(
        number["address"],
        serde_json::json!([{"kind":"value","value":"list"},{"kind":"ordinal","value":0}])
    );
    assert_eq!(
        &bytes
            [number["start"].as_u64().unwrap() as usize..number["end"].as_u64().unwrap() as usize],
        b"9007199254740993"
    );
    assert_eq!(
        indexed.len(),
        3,
        "roots and mapping keys are not editable value entries"
    );
}
#[cfg(feature = "yaml")]
#[test]
fn yaml_uses_native_typed_keys_sequences_and_original_spans() {
    let bytes = "title: Grüße 🌍\r\nlist:\r\n  - value\r\n".as_bytes();
    let indexed = nodes(Profile::Yaml, bytes);
    let title = indexed
        .iter()
        .find(|node| node["address"] == serde_json::json!([{"kind":"value","value":"title"}]))
        .unwrap();
    assert_eq!(title["kind"], "string");
    assert_eq!(
        &bytes[title["start"].as_u64().unwrap() as usize..title["end"].as_u64().unwrap() as usize],
        "Grüße 🌍".as_bytes()
    );
    assert!(indexed.iter().any(|node| node["address"]
        == serde_json::json!([{"kind":"value","value":"list"},{"kind":"ordinal","value":0}])));
}
#[cfg(feature = "toml")]
#[test]
fn toml_uses_native_values_not_a_json_or_yaml_parser() {
    let bytes = b"title = 'value'\r\n[card]\r\ncount = 42\r\n";
    let indexed = nodes(Profile::Toml, bytes);
    assert!(indexed.iter().any(|node|node["kind"]=="number"&&node["address"]==serde_json::json!([{"kind":"value","value":"card"},{"kind":"value","value":"count"}])));
}
#[test]
fn malformed_duplicate_cancelled_and_bounded_input_do_not_return_success() {
    assert!(
        source_index(
            Profile::Json,
            b"{\"a\":1,\"a\":2}",
            "buffer",
            &Limits::bounded(),
            &NeverCancel,
            |_| Ok(())
        )
        .is_err()
    );
    struct Cancel;
    impl regen_core::Cancellation for Cancel {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert!(
        source_index(
            Profile::Json,
            b"{\"a\":1}",
            "buffer",
            &Limits::bounded(),
            &Cancel,
            |_| Ok(())
        )
        .is_err()
    );
    let mut limits = Limits::bounded();
    limits.memory_bytes = 8192;
    assert!(
        source_index(
            Profile::Json,
            b"{\"a\":1}",
            "buffer",
            &limits,
            &NeverCancel,
            |_| Ok(())
        )
        .is_err()
    );
}
