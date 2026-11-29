// SPDX-License-Identifier: Apache-2.0
//! Independently authored literal stimuli and expectations. No provider determines an oracle.
use serde_json::{Value, json};

pub const COMBINED: &[u8] = br#"{"f":false,"n":null,"s":"","a":[],"o":{}}"#;
pub const WITH_ZERO: &[u8] = br#"{"f":false,"n":null,"s":"","a":[],"o":{},"z":0}"#;
pub const LARGE: &[u8] = br#"{"n":9007199254740993}"#;
pub const LEXICAL: &[u8] = b" {\"a\":1.0}\r\n";

pub struct Case {
    pub id: String,
    pub named: &'static str,
    pub label: String,
    pub input_name: &'static str,
    pub input: &'static [u8],
    pub output: &'static [u8],
    /// None selects the actual FormatProvider. Other modes are deliberate F challenges only.
    pub challenge: Option<&'static str>,
    pub spelling: bool,
    pub semantic: &'static str,
}
pub fn selected() -> Vec<Case> {
    let mut out = Vec::with_capacity(26);
    for (i, (name, source)) in [
        ("false", b"false".as_slice()),
        ("null", b"null"),
        ("zero", b"0"),
        ("empty-string", b"\"\""),
        ("empty-array", b"[]"),
        ("empty-object", b"{}"),
    ]
    .into_iter()
    .enumerate()
    {
        for (j, path) in ["identity", "parse/serialize"].into_iter().enumerate() {
            let label = match name {
                "zero" => "0",
                "empty-string" => "\"\"",
                "empty-array" => "[]",
                "empty-object" => "{}",
                _ => name,
            };
            out.push(Case {
                id: format!("TA01/d01/v{:03}", i * 2 + j + 1),
                named: "TA01",
                label: format!("{path} root {label}"),
                input_name: name,
                input: source,
                output: source,
                challenge: None,
                spelling: false,
                semantic: "pass",
            });
        }
    }
    let deletions: [(&str, &str, &[u8]); 5] = [
        ("f", "delete-f", br#"{"n":null,"s":"","a":[],"o":{}}"#),
        ("n", "delete-n", br#"{"f":false,"s":"","a":[],"o":{}}"#),
        ("s", "delete-s", br#"{"f":false,"n":null,"a":[],"o":{}}"#),
        ("a", "delete-a", br#"{"f":false,"n":null,"s":"","o":{}}"#),
        ("o", "delete-o", br#"{"f":false,"n":null,"s":"","a":[]}"#),
    ];
    out.push(Case {
        id: "TA01/d02/v001".into(),
        named: "TA01",
        label: "combined members unchanged".into(),
        input_name: "combined",
        input: COMBINED,
        output: COMBINED,
        challenge: None,
        spelling: false,
        semantic: "pass",
    });
    for (i, (key, mode, output)) in deletions.into_iter().enumerate() {
        out.push(Case {
            id: format!("TA01/d02/v{:03}", i + 2),
            named: "TA01",
            label: format!("delete combined member {key}"),
            input_name: "combined",
            input: COMBINED,
            output,
            challenge: Some(mode),
            spelling: false,
            semantic: "fail",
        });
    }
    out.push(Case {
        id: "TA01/d02/v007".into(),
        named: "TA01",
        label: "combined members with explicit zero unchanged".into(),
        input_name: "combined-zero",
        input: WITH_ZERO,
        output: WITH_ZERO,
        challenge: None,
        spelling: false,
        semantic: "pass",
    });
    out.push(Case {
        id: "TA01/d02/v008".into(),
        named: "TA01",
        label: "delete explicit zero member".into(),
        input_name: "combined-zero",
        input: WITH_ZERO,
        output: COMBINED,
        challenge: Some("delete-z"),
        spelling: false,
        semantic: "fail",
    });
    for (i, (name, source, label)) in [
        ("empty-array", b"[]".as_slice(), "omit root empty array"),
        ("empty-object", b"{}", "omit root empty object"),
    ]
    .into_iter()
    .enumerate()
    {
        out.push(Case {
            id: format!("TA01/d03/v{:03}", i + 1),
            named: "TA01",
            label: label.into(),
            input_name: name,
            input: source,
            output: b"",
            challenge: Some("omit-root"),
            spelling: false,
            semantic: "not_run",
        });
    }
    out.push(Case {
        id: "TA02/d01/v001".into(),
        named: "TA02",
        label: "9007199254740993 unchanged".into(),
        input_name: "large-integer",
        input: LARGE,
        output: LARGE,
        challenge: None,
        spelling: false,
        semantic: "pass",
    });
    out.push(Case {
        id: "TA02/d02/v001".into(),
        named: "TA02",
        label: "9007199254740993 rounded to 9007199254740992".into(),
        input_name: "large-integer",
        input: LARGE,
        output: br#"{"n":9007199254740992}"#,
        challenge: Some("round-one"),
        spelling: false,
        semantic: "fail",
    });
    for (i, spelling) in [false, true].into_iter().enumerate() {
        out.push(Case {
            id: format!("TA03/d{:02}/v001", i + 1),
            named: "TA03",
            label: if spelling {
                "same bytes under exact-spelling relation"
            } else {
                "original space-prefixed 1.0/CRLF to normalized 1 under numeric-value relation"
            }
            .into(),
            input_name: "lexical",
            input: LEXICAL,
            output: br#"{"a":1}"#,
            challenge: Some("normalize-number"),
            spelling,
            semantic: if spelling { "fail" } else { "pass" },
        });
    }
    out
}

/// Literal logical inventories, not candidate extraction or a replacement grammar.
/// All strings/numbers remain source spellings; null, false, zero and missing are distinct.
/// Actual full UnitRef and lexical inventories are independently emitted by FormatProvider.
pub fn inventory(case: &Case) -> Value {
    let atom = |pointer: &str, kind: &str, spelling: &str| json!({"pointer":pointer,"kind":kind,"source_spelling":spelling,"present":true});
    let (root, mut nodes) = match case.input_name {
        "false" => ("boolean", vec![atom("", "boolean", "false")]),
        "null" => ("null", vec![atom("", "null", "null")]),
        "zero" => ("number", vec![atom("", "number", "0")]),
        "empty-string" => ("string", vec![atom("", "string", "\"\"")]),
        "empty-array" => ("array", vec![atom("", "array", "[]")]),
        "empty-object" => ("object", vec![atom("", "object", "{}")]),
        "combined" | "combined-zero" => (
            "object",
            vec![
                atom(
                    "",
                    "object",
                    std::str::from_utf8(case.input).expect("literal UTF-8"),
                ),
                atom("/f", "boolean", "false"),
                atom("/n", "null", "null"),
                atom("/s", "string", "\"\""),
                atom("/a", "array", "[]"),
                atom("/o", "object", "{}"),
            ],
        ),
        "large-integer" => (
            "object",
            vec![
                atom("", "object", "{\"n\":9007199254740993}"),
                atom("/n", "number", "9007199254740993"),
            ],
        ),
        "lexical" => (
            "object",
            vec![
                atom("", "object", "{\"a\":1.0}"),
                atom("/a", "number", "1.0"),
            ],
        ),
        _ => unreachable!("closed literal catalog"),
    };
    if case.input_name == "combined-zero" {
        nodes.push(atom("/z", "number", "0"));
    }
    let source = std::str::from_utf8(case.input).expect("literal UTF-8");
    let mut members = Vec::new();
    let mut typed_keys = Vec::new();
    for node in &mut nodes {
        let pointer = node["pointer"].as_str().expect("literal pointer");
        let spelling = node["source_spelling"].as_str().expect("literal spelling");
        let start = if pointer.is_empty() {
            source.find(spelling).expect("literal root")
        } else {
            let key = &pointer[1..];
            let token = format!("\"{key}\":");
            let key_start = source.find(&token).expect("unique literal member");
            let value_start = key_start + token.len();
            members.push(json!({"key":key,"key_span":{"start":key_start,"end":value_start-1},"member_span":{"start":key_start,"end":value_start+spelling.len()},"value_pointer":pointer}));
            typed_keys.push(json!({"member":key,"kind":"string-key","decoded":key,"source_spelling":format!("\"{key}\""),"source_span":{"start":key_start,"end":value_start-1},"present":true}));
            value_start
        };
        node["source_span"] = json!({"start":start,"end":start+spelling.len()});
    }
    // These finite ASCII literals need no candidate/parser execution to enumerate
    // their original byte denominator. CR and LF remain two distinct byte leaves.
    let byte_leaves: Vec<_> = case
        .input
        .iter()
        .enumerate()
        .map(|(i, b)| json!({"start":i,"end":i+1,"octet":b}))
        .collect();
    json!({"format":"regen.example.format-original-inventory/1","root_kind":root,"root_count":1,
        "document_span":{"start":0,"end":case.input.len()},"members_in_order":members,
        "typed_nodes":nodes,"typed_keys":typed_keys,
        "containers":nodes.iter().filter(|n|n["kind"]=="object"||n["kind"]=="array").collect::<Vec<_>>(),
        "original_byte_partition":byte_leaves,"complete_original_bytes_utf8":source,
        "source_byte_count":case.input.len(),"lexical_loss":if case.input_name=="lexical" {
            json!({"removed_prefix":{"start":0,"end":1,"utf8":" "},
                "number_replaced":{"start":6,"end":9,"from":"1.0","to":"1"},
                "removed_suffix":{"start":10,"end":12,"utf8":"\r\n"}})
        }else{Value::Null},
        "absence_policy":"distinct_from_null; explicit zero is present, never absence",
        "oracle_origin":"literal logical/span/byte authoring before any provider call; complete actual grammar UnitRefs are retained separately, not replaced by this independent inventory"})
}
