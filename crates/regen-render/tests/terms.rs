// SPDX-License-Identifier: Apache-2.0
//! The shared vectors of the Rust and the browser matcher. `terms/cases.json`
//! holds the inputs: a glossary, page paths and texts. `terms/vectors.json`
//! holds the same inputs with what `regen_render::terms` computes for them:
//! the browser data, each page's excluded entries, every recognition (offsets
//! in Unicode scalar values), the annotated HTML or the refusal, and the
//! explicit references of each text. This test refuses a stale vectors file;
//! `terms/component.test.mjs` checks the browser component against it.
#![cfg(feature = "terms")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::terms::{Found, Glossary, Links, Piece, Record, references};
use serde_json::{Value, json};

const CASES: &str = include_str!("terms/cases.json");
const VECTORS: &str = include_str!("terms/vectors.json");

/// The scalar offset of a byte offset.
fn scalar(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

fn found(text: &str, found: &Found<'_>) -> Value {
    let span =
        |range: &std::ops::Range<usize>| (scalar(text, range.start), scalar(text, range.end));
    match found {
        Found::Term { range, id, form } => {
            let (start, end) = span(range);
            json!({"kind":"term","start":start,"end":end,"id":id,"form":form})
        }
        Found::Protected { range } => {
            let (start, end) = span(range);
            json!({"kind":"protected","start":start,"end":end})
        }
        Found::Ambiguous { range, ids } => {
            let (start, end) = span(range);
            json!({"kind":"ambiguous","start":start,"end":end,"ids":ids})
        }
        Found::Own { range, id } => {
            let (start, end) = span(range);
            json!({"kind":"own","start":start,"end":end,"id":id})
        }
    }
}

fn compute(inputs: &Value) -> Value {
    let bytes = serde_json::to_vec(&inputs["glossary"]).unwrap();
    let glossary = Glossary::decode(&bytes, &Limits::bounded(), &NeverCancel).unwrap();
    let cases: Vec<Value> = inputs["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            let page = glossary.page(case["page"].as_str().unwrap());
            let text = case["text"].as_str().unwrap();
            let own = case["own"].as_str();
            let recognised = match own {
                Some(own) => page.scan_own(text, own),
                None => page.scan(text),
            };
            let mut record = Record::default();
            let links = Links {
                glossary: "glossary.html",
            };
            let annotated = match own {
                Some(own) => page.annotate_own(text, &links, &mut record, own),
                None => page.annotate(text, &links, &mut record),
            };
            let mut value = case.clone();
            value["excluded"] = json!(page.excluded());
            value["found"] = json!(
                recognised
                    .iter()
                    .map(|item| found(text, item))
                    .collect::<Vec<_>>()
            );
            match annotated {
                Ok(html) => {
                    value["html"] = json!(html);
                    value["error"] = json!(false);
                }
                Err(_) => {
                    value["html"] = Value::Null;
                    value["error"] = json!(true);
                }
            }
            value
        })
        .collect();
    let parsed: Vec<Value> = inputs["references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|text| {
            let text = text.as_str().unwrap();
            let pieces = references(text).ok().map(|pieces| {
                pieces
                    .iter()
                    .map(|piece| match piece {
                        Piece::Text(text) => json!({"text":text}),
                        Piece::Reference { id, display } => json!({"id":id,"display":display}),
                    })
                    .collect::<Vec<_>>()
            });
            json!({"text":text,"pieces":pieces})
        })
        .collect();
    json!({"format":"regen.glossary-vectors/1",
        "about":"Computed from cases.json by tests/terms.rs with regen_render::terms; component.test.mjs checks the browser matcher against it. Offsets count Unicode scalar values.",
        "glossary":inputs["glossary"],"data":glossary.data(),"undecided":glossary.undecided(),"cases":cases,"references":parsed})
}

#[test]
fn the_shared_vectors_are_what_the_rust_matcher_computes() {
    let inputs: Value = serde_json::from_str(CASES).unwrap();
    let computed = compute(&inputs);
    let committed: Value = serde_json::from_str(VECTORS).unwrap_or(Value::Null);
    if computed != committed {
        let candidate =
            std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("terms-vectors.json");
        std::fs::write(
            &candidate,
            serde_json::to_string_pretty(&computed).unwrap() + "\n",
        )
        .unwrap();
        panic!(
            "tests/terms/vectors.json is stale; review the recomputed file {} and copy it in place",
            candidate.display()
        );
    }
    // The vectors reach every kind of recognition and both outcomes of annotation.
    let kinds: std::collections::BTreeSet<&str> = computed["cases"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|case| {
            case["found"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["kind"].as_str().unwrap())
        })
        .collect();
    assert_eq!(
        kinds,
        ["ambiguous", "own", "protected", "term"]
            .into_iter()
            .collect()
    );
    assert!(
        computed["cases"]
            .as_array()
            .unwrap()
            .iter()
            .any(|case| case["error"] == true)
    );
    assert_eq!(computed["undecided"].as_array().unwrap().len(), 1);
}
