// SPDX-License-Identifier: Apache-2.0
//! Supplied pairs: a source and a candidate output no adapter of this build
//! produced. Two formats it reads need no conversion between them; a format
//! it cannot read is measured from the caller's own element list
//! (`regen.element-list/1`), and what rests on that list is stated as
//! declared. The INI example is the worked one of `examples/transformations`:
//! its expectations here were counted by hand from the 104 bytes of
//! `service.ini`, not taken from a run.
#![cfg(all(feature = "toml", feature = "yaml"))]
#[path = "../../regen-core/tests/support/measure_check.rs"]
mod check;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::measure::{
    self, ElementList, Measured, Pair, PairSide, Reading, Refusal, RuleTrace, Supplied, elements,
    trace::Trace,
};
use regen_formats::{Profile, model::Model, rules::Table};
use serde_json::{Value, json};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
fn file(path: &str) -> Vec<u8> {
    std::fs::read(format!("{ROOT}/{path}")).unwrap_or_else(|error| panic!("{path}: {error}"))
}
fn example(name: &str) -> Vec<u8> {
    file(&format!("examples/transformations/inputs/ini/{name}"))
}
fn value(document: &impl serde::Serialize) -> Value {
    serde_json::to_value(document).unwrap()
}
fn named<'a>(items: &'a Value, key: &str, id: &str) -> &'a Value {
    items
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item[key] == id)
        .unwrap_or_else(|| panic!("no {key} {id}"))
}
fn holds(measured: &Measured) -> Value {
    let record = value(&measured.record);
    check::conforms(
        &serde_json::from_slice(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES).unwrap(),
        &record,
    )
    .unwrap();
    check::metrics_document_holds(&record).unwrap();
    record
}
fn share(record: &Value, id: &str) -> (u64, u64) {
    let metric = named(&record["metrics"], "id", id);
    (
        metric["value"].as_u64().unwrap(),
        metric["of"].as_u64().unwrap(),
    )
}
fn side<'a>(
    layer: &'a str,
    artifact: &'a str,
    role: &'a str,
    rank: u64,
    media_type: &'a str,
    bytes: &'a [u8],
    reading: Reading<'a>,
) -> PairSide<'a> {
    PairSide {
        layer,
        artifact,
        label: if rank == 0 { "Input" } else { "Output" },
        role,
        rank,
        lane: 0,
        media_type,
        bytes,
        reading,
    }
}
/// The worked example: the INI source, the candidate a script outside this crate wrote, and that script's own records.
struct Ini {
    source: Vec<u8>,
    candidate: Vec<u8>,
    list_bytes: Vec<u8>,
    list: ElementList,
    table_bytes: Vec<u8>,
    table: Table,
    trace_bytes: Vec<u8>,
    trace: RuleTrace,
    model_bytes: Vec<u8>,
    model: Model,
}
fn ini() -> Ini {
    let (source, list_bytes, table_bytes, trace_bytes, model_bytes) = (
        example("service.ini"),
        example("service.elements.json"),
        example("ini-to-json.rules.json"),
        example("service.rule-trace.json"),
        example("ini.model.json"),
    );
    Ini {
        list: ElementList::parse(&list_bytes, &source).unwrap(),
        table: Table::parse(&table_bytes).unwrap(),
        trace: RuleTrace::parse(&trace_bytes).unwrap(),
        model: Model::parse(&model_bytes).unwrap(),
        candidate: example("service.json"),
        source,
        list_bytes,
        table_bytes,
        trace_bytes,
        model_bytes,
    }
}
/// The INI pair with as much of the candidate's own material as asked.
fn ini_pair<'a>(
    ini: &'a Ini,
    list: &'a ElementList,
    list_bytes: &'a [u8],
    table: bool,
    trace: bool,
) -> Pair<'a> {
    Pair {
        id: "convert",
        label: "Convert",
        operation: "transform",
        conversion: None,
        source: side(
            "input",
            "input",
            "source",
            0,
            "application/octet-stream",
            &ini.source,
            Reading::Listed(Supplied {
                id: "source-elements",
                bytes: list_bytes,
                value: list,
            }),
        ),
        target: side(
            "output",
            "result.json",
            "target",
            1,
            "application/json",
            &ini.candidate,
            Reading::Host(Profile::Json),
        ),
        table: table.then_some(Supplied {
            id: "rule-table",
            bytes: &ini.table_bytes,
            value: &ini.table,
        }),
        claims: trace.then_some(Supplied {
            id: "rule-trace",
            bytes: &ini.trace_bytes,
            value: &ini.trace,
        }),
        source_model: table.then_some(Supplied {
            id: "source-model",
            bytes: &ini.model_bytes,
            value: &ini.model,
        }),
        target_model: None,
    }
}
fn measured(pair: &Pair<'_>) -> Measured {
    measure::pair(pair, &Limits::bounded(), &NeverCancel).unwrap()
}
fn refused(pair: &Pair<'_>) -> &'static str {
    measure::pair(pair, &Limits::bounded(), &NeverCancel)
        .err()
        .expect("the pair is refused")
        .code
}

#[test]
fn two_formats_this_build_reads_need_no_conversion_between_them() {
    // YAML to TOML is no conversion of this build. The candidate changes one value and writes the members in another order.
    let (source, candidate) = (
        b"server:\n  host: example.org\n  port: 8080\n  debug: true\ntags: [a, b]\n".as_slice(),
        b"tags = [\"a\", \"b\"]\n\n[server]\nhost = \"example.org\"\nport = 8081\n".as_slice(),
    );
    let pair = Pair {
        id: "convert",
        label: "Convert",
        operation: "transform",
        conversion: None,
        source: side(
            "input",
            "input",
            "source",
            0,
            "application/yaml",
            source,
            Reading::Host(Profile::Yaml),
        ),
        target: side(
            "output",
            "result.toml",
            "target",
            1,
            "application/toml",
            candidate,
            Reading::Host(Profile::Toml),
        ),
        table: None,
        claims: None,
        source_model: None,
        target_model: None,
    };
    let found = measured(&pair);
    let record = holds(&found);
    // Counted by hand: 14 YAML elements (document, 2 maps, 1 sequence, 5 names, 5 scalars); `debug` and its name have no counterpart.
    assert_eq!(
        (
            share(&record, "coverage.typed_values"),
            share(&record, "coverage.scalars"),
            share(&record, "coverage.names"),
            share(&record, "coverage.containers")
        ),
        ((12, 14), (4, 5), (4, 5), (3, 3))
    );
    // 8 carried leaves; the port differs. The root map's members stand in another order; `server` and `tags` keep theirs.
    assert_eq!(
        (
            share(&record, "fidelity.value"),
            share(&record, "fidelity.type"),
            share(&record, "fidelity.structure"),
            share(&record, "fidelity.order")
        ),
        ((7, 8), (12, 12), (12, 12), (2, 3))
    );
    assert_eq!(
        named(&record["metrics"], "id", "fidelity.value")["relation"],
        "canonical-text"
    );
    // No adapter ran and none is named; the host read both sides itself.
    assert_eq!(
        (
            &record["conversion"],
            &record["implementation"],
            &record["measured"]["denominators"],
            &record["evidence"]
        ),
        (
            &Value::Null,
            &Value::Null,
            &json!("independent"),
            &json!([])
        )
    );
    assert_eq!(
        record["caveats"],
        json!(["single_input", "correlated_parser", "no_independent_oracle"])
    );
    assert!(
        record["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .all(|metric| metric["checked_by"] == "host")
    );
    for id in ["exercise.rules", "exercise.undeclared"] {
        let metric = named(&record["metrics"], "id", id);
        assert_eq!(
            (&metric["state"], metric["reason"].as_str()),
            (
                &json!("unsupported"),
                Some(
                    "this build declares no conversion between the two formats and no rule table was supplied"
                )
            )
        );
    }
    assert!(found.table.is_none() && found.fired.is_empty());
    // A side its own format rejects is a counted outcome over the source's elements, not a measurement.
    let broken = Pair {
        target: PairSide {
            bytes: b"tags = [",
            ..pair.target
        },
        ..pair
    };
    let error = measure::pair(&broken, &Limits::bounded(), &NeverCancel)
        .err()
        .unwrap();
    let text = error.to_string();
    let stopped = measure::pair_refusal(
        &broken,
        &Refusal {
            disposition: "invalid_input",
            code: error.code,
            message: &text,
            offset: error.offset,
            evidence: None,
        },
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let record = holds(&stopped);
    assert_eq!(
        (
            record["disposition"].as_str(),
            share(&record, "coverage.typed_values"),
            &record["output"],
            &record["conversion"]
        ),
        (Some("invalid_input"), (0, 14), &Value::Null, &Value::Null)
    );
}

#[test]
fn a_supplied_list_is_declared_and_the_record_says_what_the_host_checked() {
    let ini = ini();
    let found = measured(&ini_pair(&ini, &ini.list, &ini.list_bytes, false, false));
    let record = holds(&found);
    // The document contains the root file; the file contains both sections and their names.
    assert_eq!(
        found
            .source
            .groups
            .iter()
            .map(|group| (group.elements, group.listed))
            .collect::<Vec<_>>(),
        [(15, 15), (14, 14), (6, 6), (4, 4)]
    );
    // Counted by hand from service.ini: 16 elements (document, file, 2 sections, 2 section names, 5 keys, 5 values).
    // The candidate leaves out the empty `note` and its key.
    assert_eq!(
        (
            share(&record, "coverage.typed_values"),
            share(&record, "coverage.scalars"),
            share(&record, "coverage.names"),
            share(&record, "coverage.containers")
        ),
        ((14, 16), (4, 5), (6, 7), (3, 3))
    );
    // 10 carried leaves hold the same canonical text; `8080` and `true` are spelled alike on both sides (4 bytes each).
    assert_eq!(
        (
            share(&record, "fidelity.value"),
            share(&record, "fidelity.type"),
            share(&record, "fidelity.structure"),
            share(&record, "fidelity.order"),
            share(&record, "fidelity.lexeme")
        ),
        ((10, 10), (14, 14), (14, 14), (3, 3), (2, 10))
    );
    assert_eq!(
        (
            share(&record, "bytes.source_carried"),
            share(&record, "bytes.target_from_source")
        ),
        ((8, 104), (8, 87))
    );
    // The record says whose denominators these are, and no number that rests on the list is the host's.
    assert_eq!(
        (
            &record["measured"]["denominators"],
            &record["implementation"],
            &record["conversion"]
        ),
        (&json!("supplied"), &Value::Null, &Value::Null)
    );
    assert_eq!(
        record["evidence"],
        json!([{"role":"source_elements","id":"source-elements","bytes":ini.list_bytes.len(),"sha256":regen_core::sha256(&ini.list_bytes),"supplied_by":"examples/transformations/candidate/ini_to_json.py"}])
    );
    assert_eq!(
        record["caveats"],
        json!([
            "single_input",
            "correlated_parser",
            "no_independent_oracle",
            "supplied_elements"
        ])
    );
    for metric in record["metrics"].as_array().unwrap() {
        let rests = metric["from"]
            .as_array()
            .is_some_and(|from| from.iter().any(|source| source == "source_elements"));
        match metric["id"].as_str().unwrap() {
            // Bytes are bytes, and the reconciliation is the host's own statement that it could not reconcile.
            "size.source_bytes" | "size.target_bytes" => {
                assert_eq!((rests, &metric["checked_by"]), (false, &json!("host")))
            }
            "accounting.reconciled" => assert_eq!(
                (&metric["state"], &metric["checked_by"], &metric["from"]),
                (
                    &json!("unknown"),
                    &json!("host"),
                    &json!(["source_elements", "source_bytes"])
                )
            ),
            "exercise.rules" | "exercise.undeclared" => assert_eq!(metric["state"], "unsupported"),
            id => assert_eq!(
                (rests, &metric["checked_by"]),
                (true, &json!("declared")),
                "{id}"
            ),
        }
    }
    // What the host could check: 12 leaves with spans; the one number is its bytes; the other 11 stand verbatim (7 names, 2 strings,
    // `true`, and the empty value); 59 of 104 bytes lie inside a leaf, in 9 runs between them.
    let parts = &named(&record["metrics"], "id", "accounting.reconciled")["parts"];
    let part = |key: &str| {
        let part = named(parts, "key", key);
        (part["value"].as_u64().unwrap(), part["of"].as_u64())
    };
    assert_eq!(
        (
            part("source list: leaves that state a span"),
            part("source list: numbers and datetimes whose bytes are their stated value"),
            part("source list: other leaves whose stated value stands verbatim at their span"),
            part("source list: artifact bytes inside a listed leaf"),
            part("source list: runs of bytes outside every listed leaf"),
            part("output: typed values no source element corresponds to")
        ),
        (
            (12, Some(12)),
            (1, Some(1)),
            (11, Some(11)),
            (59, Some(104)),
            (9, None),
            (0, None)
        )
    );
    assert_eq!(
        part("source list: unlisted at byte 0: ; Service settings ["),
        (20, None)
    );
    // The trace shows the list as a layer that says so, and it holds the trace contract.
    let trace = value(
        &Trace::assemble(
            "ini to json",
            "A supplied pair.",
            None,
            vec![found.source.clone(), found.target.clone().unwrap()],
            vec![found.step.clone()],
        )
        .unwrap(),
    );
    check::conforms(
        &serde_json::from_slice(regen_core::ELEMENT_TRACE_SCHEMA_BYTES).unwrap(),
        &trace,
    )
    .unwrap();
    check::trace_holds(&trace).unwrap();
    assert_eq!(
        (
            trace["layers"][0]["label"].as_str(),
            trace["layers"][0]["totals"]["elements"].as_u64(),
            trace["steps"][0]["totals"]["links"].as_u64()
        ),
        (
            Some("Input: elements supplied by examples/transformations/candidate/ini_to_json.py"),
            Some(16),
            Some(14)
        )
    );
    assert!(
        trace["steps"][0]["scope"]["reason"]
            .as_str()
            .unwrap()
            .starts_with("The source elements are a list supplied by")
    );
}

#[test]
fn a_list_is_held_to_its_artifact_and_an_omission_stays_visible() {
    let ini = ini();
    let original: Value = serde_json::from_slice(&ini.list_bytes).unwrap();
    let altered = |change: &dyn Fn(&mut Value)| {
        let mut list = original.clone();
        change(&mut list);
        serde_json::to_vec(&list).unwrap()
    };
    let code = |bytes: &[u8]| {
        ElementList::parse(bytes, &ini.source)
            .err()
            .map(|error| error.code)
    };
    assert_eq!(code(&ini.list_bytes), None);
    // Another artifact, a boolean in a word of its own, a number that is not its bytes, a span outside, two leaves on the same bytes, an address twice,
    // a member before its container, an unknown class, a container with a value, an open member.
    assert_eq!(
        ElementList::parse(&ini.list_bytes, b"[other]\n")
            .err()
            .map(|error| error.code),
        Some("element_list")
    );
    let changes: [&dyn Fn(&mut Value); 10] = [
        &|list| list["elements"][9]["value"] = json!("yes"),
        &|list| list["elements"][7]["value"] = json!("8081"),
        &|list| list["elements"][13]["span"]["end"] = json!(105),
        &|list| list["elements"][5]["span"] = json!({"start":28,"end":40}),
        &|list| {
            let copy = list["elements"][5].clone();
            list["elements"].as_array_mut().unwrap().push(copy);
        },
        &|list| list["elements"].as_array_mut().unwrap().swap(3, 4),
        &|list| list["elements"][5]["class"] = json!("text"),
        &|list| list["elements"][3]["value"] = json!("server"),
        &|list| list["note"] = json!("more"),
        &|list| {
            list["elements"].as_array_mut().unwrap().remove(0);
        },
    ];
    for (index, change) in changes.iter().enumerate() {
        assert_eq!(
            code(&altered(*change)),
            Some("element_list"),
            "change {index}"
        );
    }
    // A list is for the format it names, and it is held to the model supplied for that format.
    let renamed = altered(&|list| list["elements"][7]["kind"] = json!("ini/number"));
    let other = ElementList::parse(&renamed, &ini.source).unwrap();
    assert_eq!(
        refused(&ini_pair(&ini, &other, &renamed, true, false)),
        "element_list"
    );

    // A list that leaves out what the candidate dropped reports complete coverage. The host cannot refute it;
    // it shows the bytes the list does not name, and the digest of a frozen population changes with the list.
    let flattering = altered(&|list| {
        list["elements"]
            .as_array_mut()
            .unwrap()
            .retain(|element| element["address"] != "/paths/note")
    });
    let list = ElementList::parse(&flattering, &ini.source).unwrap();
    let record = holds(&measured(&ini_pair(&ini, &list, &flattering, false, false)));
    assert_eq!(
        (
            share(&record, "coverage.typed_values"),
            named(&record["metrics"], "id", "coverage.typed_values")["checked_by"].as_str(),
            named(&record["metrics"], "id", "accounting.reconciled")["state"].as_str()
        ),
        ((14, 14), Some("declared"), Some("unknown"))
    );
    let parts = &named(&record["metrics"], "id", "accounting.reconciled")["parts"];
    assert_eq!(
        (
            named(parts, "key", "source list: unlisted at byte 97: note =")["value"].as_u64(),
            named(
                parts,
                "key",
                "source list: artifact bytes inside a listed leaf"
            )["value"]
                .as_u64()
        ),
        (Some(6), Some(55))
    );
    let frozen = |list: &[u8]| {
        measure::manifest_sha256(
            [(
                "service",
                Some("a"),
                None,
                Some(regen_core::sha256(list)).as_deref(),
            )]
            .into_iter(),
        )
    };
    assert_ne!(frozen(&ini.list_bytes), frozen(&flattering));
    assert_ne!(
        frozen(&ini.list_bytes),
        measure::manifest_sha256([("service", Some("a"), None, None)].into_iter())
    );
    // What `checked` counts on the honest list, directly.
    let checked = ini.list.checked(&ini.source);
    assert_eq!(
        (
            checked.leaves,
            checked.spans,
            checked.lexemes,
            checked.texts,
            checked.bytes,
            checked.unlisted.len(),
            checked.unlisted[0]
        ),
        (12, 12, (1, 1), (11, 11), 59, 9, (0, 20))
    );
}

#[test]
fn an_element_cannot_impersonate_the_document() -> Result<(), Box<dyn std::error::Error>> {
    let ini = ini();
    for (pointer, replacement) in [
        ("/profile", json!("-ini")),
        ("/elements/1/kind", json!("document")),
        ("/elements/5/span", Value::Null),
    ] {
        let mut list = value(&ini.list);
        *list.pointer_mut(pointer).ok_or("missing field")? = replacement;
        let parsed = ElementList::parse(&serde_json::to_vec(&list)?, &ini.source);
        assert_eq!(parsed.err().map(|error| error.code), Some("element_list"));
    }
    let mut changed = ini.source;
    *changed.get_mut(54).ok_or("missing port")? = b'9';
    assert_eq!(ini.list.checked(&changed).lexemes, (0, 1));
    Ok(())
}

#[test]
fn listed_text_is_measured_in_characters_but_located_in_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let kind = format!("{}/{}", "é".repeat(31), "界".repeat(32));
    let text = "é".repeat(65_536);
    let bytes = [b"\xff[".as_slice(), text.as_bytes(), b"]\xfe"].concat();
    let model = |name: &str| {
        Model::parse(
            json!({"format":"regen.format-model/2","profile":"custom","kinds":[
                {"kind":"document","class":"document","universe":"typed_values"},
                {"kind":"file","class":"map","universe":"typed_values"},
                {"kind":name,"class":"string","universe":"typed_values"}
            ]})
            .to_string()
            .as_bytes(),
        )
    };
    let list = |address: &str, value: &str| {
        ElementList::parse(
            json!({"format":"regen.element-list/1","profile":"custom","supplied_by":"test",
            "artifact_sha256":regen_core::sha256(&bytes),"elements":[
                {"address":"","role":"document","kind":"document","class":"document"},
                {"address":"","role":"value","kind":"file","class":"map"},
                {"address":address,"role":"value","kind":kind,"class":"string",
                 "value":value,"span":{"start":0,"end":bytes.len()}}
            ]})
            .to_string()
            .as_bytes(),
            &bytes,
        )
    };
    let listed = list("/~0~1", &text)?;
    listed.conforms(&model(&kind)?)?;
    assert_eq!(listed.checked(&bytes).texts, (1, 1));
    let mut split = bytes.clone();
    *split.get_mut(100).ok_or("missing text")? = 0xff;
    assert_eq!(listed.checked(&split).texts, (0, 1));
    assert!(model(&format!("{kind}a")).is_err());
    assert!(list("/item", &format!("{text}a")).is_err());
    for address in ["/~", "/a~2"] {
        assert!(list(address, "a").is_err());
    }
    Ok(())
}

#[test]
fn a_trace_cannot_name_an_impossible_table_or_rule() {
    let parse = |digest: &str, rule: u64| {
        RuleTrace::parse(
            json!({"format":"regen.rule-trace/2","table_sha256":digest,"supplied_by":"test",
                "claims":[{"address":"","role":"document","rule":rule}]})
            .to_string()
            .as_bytes(),
        )
    };
    let digest = regen_core::sha256(&example("ini-to-json.rules.json"));
    assert!(parse(&digest, 63).is_ok());
    assert!(parse(&digest, 64).is_err());
    assert!(parse(&"z".repeat(64), 0).is_err());
}

#[test]
fn a_candidate_table_is_exercised_only_by_claims_that_fit() {
    let ini = ini();
    // The table as data, with no trace: its own metrics are stated, which rules fired is not guessed.
    let record = holds(&measured(&ini_pair(
        &ini,
        &ini.list,
        &ini.list_bytes,
        true,
        false,
    )));
    let count = |record: &Value, id: &str| {
        named(&record["metrics"], "id", id)["value"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(
        (
            count(&record, "table.rules"),
            share(&record, "table.source_kinds"),
            share(&record, "table.target_kinds"),
            count(&record, "table.kind_collapses"),
            count(&record, "exercise.undeclared")
        ),
        (11, (10, 10), (6, 8), 3, 0)
    );
    let exercise = named(&record["metrics"], "id", "exercise.rules");
    assert_eq!(
        (
            exercise["state"].as_str(),
            exercise["reason"]
                .as_str()
                .is_some_and(|reason| reason.starts_with("the candidate supplied no rule trace")),
            record["conversion"].as_str()
        ),
        (Some("unsupported"), true, Some("ini-to-json-candidate"))
    );
    assert!(
        record["rules"]
            .as_array()
            .unwrap()
            .iter()
            .all(|rule| rule["fired"] == 0)
            && record["caveats"]
                .as_array()
                .unwrap()
                .iter()
                .all(|caveat| caveat != "producer_asserted_mapping")
    );
    // With the candidate's own trace: 10 of 11 rules, the float rule unfired, both exclusions claimed. It stays the producer's statement.
    let found = measured(&ini_pair(&ini, &ini.list, &ini.list_bytes, true, true));
    let record = holds(&found);
    let exercise = named(&record["metrics"], "id", "exercise.rules");
    assert_eq!(
        (
            share(&record, "exercise.rules"),
            &exercise["checked_by"],
            &exercise["from"],
            named(&exercise["parts"], "note", "unfired")["rule"].as_u64()
        ),
        (
            (10, 11),
            &json!("producer"),
            &json!(["rule_trace", "rule_table"]),
            Some(7)
        )
    );
    assert_eq!(
        (
            named(
                &exercise["parts"],
                "key",
                "source elements the rule trace names no rule for"
            )["value"]
                .as_u64(),
            named(
                &exercise["parts"],
                "key",
                "claims that do not fit what the table and the pair show"
            )["value"]
                .as_u64()
        ),
        (Some(0), Some(0))
    );
    assert_eq!(found.fired, [1, 1, 2, 2, 4, 2, 1, 0, 1, 1, 1]);
    assert!(
        record["caveats"]
            .as_array()
            .unwrap()
            .contains(&json!("producer_asserted_mapping"))
    );
    let kind = |name: &str| {
        let row = named(&record["kinds"], "kind", name);
        (
            row["mapped"].as_u64().unwrap(),
            row["excluded"].as_u64().unwrap(),
            row["unknown"].as_u64().unwrap(),
            row["status"].as_str().unwrap().to_owned(),
        )
    };
    assert_eq!(
        (kind("ini/key"), kind("ini/empty")),
        (
            (4, 1, 0, "conditional".to_owned()),
            (0, 1, 0, "excluded".to_owned())
        )
    );
    assert_eq!(
        record["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["role"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "source_elements",
            "rule_table",
            "rule_trace",
            "format_model"
        ]
    );
    // A claim that contradicts what is seen fires nothing and is named: the integer claimed under the string rule, an
    // exclusion claimed for a value the candidate wrote, a claim for an element the list does not hold.
    let mut claims: Value = serde_json::from_slice(&ini.trace_bytes).unwrap();
    claims["claims"][7]["rule"] = json!(5);
    claims["claims"][5]["rule"] = json!(9);
    claims["claims"]
        .as_array_mut()
        .unwrap()
        .push(json!({"address":"/server/nowhere","role":"value","rule":5}));
    let (bytes, altered) = (
        serde_json::to_vec(&claims).unwrap(),
        RuleTrace::parse(&serde_json::to_vec(&claims).unwrap()).unwrap(),
    );
    let pair = Pair {
        claims: Some(Supplied {
            id: "rule-trace",
            bytes: &bytes,
            value: &altered,
        }),
        ..ini_pair(&ini, &ini.list, &ini.list_bytes, true, true)
    };
    let record = holds(&measured(&pair));
    let exercise = named(&record["metrics"], "id", "exercise.rules");
    assert_eq!(
        (
            share(&record, "exercise.rules"),
            named(
                &exercise["parts"],
                "key",
                "claims that do not fit what the table and the pair show"
            )["value"]
                .as_u64(),
            named(
                &exercise["parts"],
                "key",
                "source elements the rule trace names no rule for"
            )["value"]
                .as_u64()
        ),
        ((9, 11), Some(3), Some(2))
    );
    assert_eq!(
        named(
            &exercise["parts"],
            "key",
            "does not fit: rule 5 for value /server/port"
        )["state"],
        "fail"
    );
    // Material that does not belong together stops the measurement; it is never counted as an outcome of the pair.
    let mut elsewhere = altered.clone();
    elsewhere.table_sha256 = "0".repeat(64);
    assert_eq!(
        refused(&Pair {
            claims: Some(Supplied {
                id: "rule-trace",
                bytes: &bytes,
                value: &elsewhere
            }),
            ..pair
        }),
        "rule_trace"
    );
    assert_eq!(
        refused(&Pair {
            table: None,
            source_model: None,
            ..pair
        }),
        "rule_trace"
    );
    let mut beyond = altered.clone();
    beyond.claims[0].rule = 11;
    assert_eq!(
        refused(&Pair {
            claims: Some(Supplied {
                id: "rule-trace",
                bytes: &bytes,
                value: &beyond
            }),
            ..pair
        }),
        "rule_trace"
    );
    let mut foreign = ini.table.clone();
    foreign.source = "toml11".to_owned();
    assert_eq!(
        refused(&Pair {
            table: Some(Supplied {
                id: "rule-table",
                bytes: &ini.table_bytes,
                value: &foreign
            }),
            claims: None,
            ..pair
        }),
        "rule_table"
    );
    let mut doubled = ini.table.clone();
    doubled.rules.push(doubled.rules[5].clone());
    assert_eq!(
        refused(&Pair {
            table: Some(Supplied {
                id: "rule-table",
                bytes: &ini.table_bytes,
                value: &doubled
            }),
            claims: None,
            ..pair
        }),
        "rule_conflict"
    );
    // A model is supplied only for a format this build declares none for.
    assert_eq!(
        refused(&Pair {
            target_model: pair.source_model,
            ..pair
        }),
        "format_model"
    );
}

#[test]
fn the_contracts_hold_their_fixtures() {
    for (schema, fixture, example_name) in [
        (
            elements::SCHEMA_BYTES,
            "service.element-list.json",
            "service.elements.json",
        ),
        (
            elements::RULE_TRACE_SCHEMA_BYTES,
            "service.rule-trace.json",
            "service.rule-trace.json",
        ),
    ] {
        let (schema, bytes): (Value, Vec<u8>) = (
            serde_json::from_slice(schema).unwrap(),
            file(&format!(
                "crates/regen-formats/contracts/fixtures/measure/{fixture}"
            )),
        );
        check::schema_loads(&schema).unwrap();
        check::conforms(&schema, &serde_json::from_slice(&bytes).unwrap()).unwrap();
        // The fixture is the worked example's own record.
        assert_eq!(bytes, example(example_name), "{fixture}");
    }
    // The example's case manifest names each case's list and trace, and holds the manifest contract.
    let (cases_schema, cases): (Value, Value) = (
        serde_json::from_slice(measure::CASES_SCHEMA_BYTES).unwrap(),
        serde_json::from_slice(&example("cases.json")).unwrap(),
    );
    check::schema_loads(&cases_schema).unwrap();
    check::conforms(&cases_schema, &cases).unwrap();
    assert_eq!(
        (
            cases["cases"][0]["input_elements"].as_str(),
            cases["cases"][1]["rule_trace"].as_str()
        ),
        (
            Some("inputs/ini/service.elements.json"),
            Some("inputs/ini/limits.rule-trace.json")
        )
    );
    let (source, list) = (
        file("crates/regen-formats/contracts/fixtures/measure/service.ini"),
        file("crates/regen-formats/contracts/fixtures/measure/service.element-list.json"),
    );
    assert_eq!(source, example("service.ini"));
    let parsed = ElementList::parse(&list, &source).unwrap();
    assert_eq!(
        (
            parsed.format.as_str(),
            parsed.profile.as_str(),
            parsed.elements.len(),
            serde_json::from_slice::<Value>(&list).unwrap()
        ),
        (elements::FORMAT, "ini", 16, value(&parsed))
    );
    let trace = RuleTrace::parse(&file(
        "crates/regen-formats/contracts/fixtures/measure/service.rule-trace.json",
    ))
    .unwrap();
    assert_eq!(
        (
            trace.format.as_str(),
            trace.claims.len(),
            trace.table_sha256
        ),
        (
            elements::RULE_TRACE_FORMAT,
            16,
            regen_core::sha256(&example("ini-to-json.rules.json"))
        )
    );
    for broken in [
        r#"{"format":"regen.rule-trace/2","table_sha256":"00","supplied_by":"x","claims":[]}"#,
        r#"{"format":"regen.rule-trace/3","table_sha256":"0000000000000000000000000000000000000000000000000000000000000000","supplied_by":"x","claims":[]}"#,
        r#"{"format":"regen.rule-trace/2","table_sha256":"0000000000000000000000000000000000000000000000000000000000000000","supplied_by":"x","claims":[{"address":"","role":"value","rule":0,"why":"x"}]}"#,
    ] {
        assert_eq!(
            RuleTrace::parse(broken.as_bytes())
                .err()
                .map(|error| error.code),
            Some("rule_trace"),
            "{broken}"
        );
    }
}
