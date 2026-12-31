// SPDX-License-Identifier: Apache-2.0
//! The measurement core against the W0 fixtures (`regen-core/contracts/fixtures/measure`).
//! The fixtures were derived from retained records by a script that shares no
//! code with this crate. Here the landing inputs are converted by the library
//! and measured in pair mode: no disposition record exists, so every link is
//! the host's own finding at the same semantic address. The run-mode half of
//! the comparison (producer coverage, losses, record sizes) is `regen-cli`'s.
//! A difference from a fixture is listed here with the decision that resolves
//! it; a fixture is never rewritten.
#![cfg(feature = "toml")]
#[path = "../../regen-core/tests/support/measure_check.rs"]
mod check;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::measure::{
    self, Bound, Measured, Origin, Refusal, Subject, laws,
    record::{Record, Set},
    trace::{self, Trace},
};
use regen_formats::{Profile, model, rules};
use serde_json::{Value, json};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
fn fixture(name: &str) -> Value {
    serde_json::from_slice(
        &std::fs::read(format!(
            "{ROOT}/crates/regen-core/contracts/fixtures/measure/{name}"
        ))
        .unwrap(),
    )
    .unwrap()
}
fn file(path: &str) -> Vec<u8> {
    std::fs::read(format!("{ROOT}/{path}")).unwrap_or_else(|error| panic!("{path}: {error}"))
}
fn value(document: &impl serde::Serialize) -> Value {
    serde_json::to_value(document).unwrap()
}
fn limits() -> Limits {
    Limits::bounded()
}
fn with_newline(mut bytes: Vec<u8>) -> Vec<u8> {
    if !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    bytes
}
/// The landing chain's artifacts, produced by the library conversions the CLI's providers call.
struct Chain {
    input: Vec<u8>,
    formatted: Vec<u8>,
    toml: Vec<u8>,
    rebuilt: Vec<u8>,
    null: Vec<u8>,
}
fn chain() -> Chain {
    let (limits, input) = (
        limits(),
        file("examples/documentation/showcase/deployment.json"),
    );
    let formatted =
        regen_formats::serialize(Profile::Json, &input, &limits, &NeverCancel, true).unwrap();
    let toml = with_newline(
        regen_formats::toml::from_json_checked(
            &regen_formats::json::Document::parse(&formatted, &limits).unwrap(),
            &limits,
            &NeverCancel,
        )
        .unwrap(),
    );
    let rebuilt = with_newline(
        regen_formats::toml::Document::parse(&toml, &limits)
            .unwrap()
            .to_json_checked(&limits, &NeverCancel)
            .unwrap(),
    );
    Chain {
        input,
        formatted,
        toml,
        rebuilt,
        null: file("examples/transformations/inputs/null.json"),
    }
}
fn bound<'a>(
    layer: &'a str,
    artifact: &'a str,
    label: &'a str,
    role: &'a str,
    rank: u64,
    profile: Profile,
    bytes: &'a [u8],
) -> Bound<'a> {
    Bound {
        layer,
        artifact,
        label,
        role,
        rank,
        lane: 0,
        profile,
        media_type: if profile == Profile::Toml {
            "application/toml"
        } else {
            "application/json"
        },
        bytes,
    }
}
fn layers(chain: &Chain) -> [Bound<'_>; 4] {
    [
        bound(
            "input",
            "input",
            "Original JSON",
            "source",
            0,
            Profile::Json,
            &chain.input,
        ),
        bound(
            "formatted",
            "formatted",
            "Formatted JSON",
            "intermediate",
            1,
            Profile::Json,
            &chain.formatted,
        ),
        bound(
            "toml",
            "forward-result",
            "TOML",
            "intermediate",
            2,
            Profile::Toml,
            &chain.toml,
        ),
        bound(
            "rebuilt",
            "inverse-result",
            "Rebuilt JSON",
            "intermediate",
            3,
            Profile::Json,
            &chain.rebuilt,
        ),
    ]
}
const STEPS: [(&str, &str, &str); 3] = [
    ("format", "Format", "same-profile"),
    ("convert", "Convert", "json-to-toml-checked"),
    ("reconstruct", "Reconstruct", "toml-to-json-checked"),
];
fn pair(chain: &Chain, index: usize) -> Measured {
    let (layers, (id, label, conversion)) = (layers(chain), STEPS[index]);
    measure::conversion(
        &Subject {
            id,
            label,
            conversion,
            operation: "serialize",
            source: layers[index],
            target: Some(layers[index + 1]),
            target_profile: None,
        },
        None,
        &limits(),
        &NeverCancel,
    )
    .unwrap()
}
fn named<'a>(items: &'a Value, key: &str, id: &str) -> &'a Value {
    items
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item[key] == id)
        .unwrap_or_else(|| panic!("no {key} {id}"))
}
/// Decision: the product omits an empty breakdown; the fixtures write `"parts": []` for a metric with nothing to list.
fn pruned(mut value: Value) -> Value {
    fn walk(value: &mut Value) {
        match value {
            Value::Object(members) => {
                if members
                    .get("parts")
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty)
                    && members.contains_key("id")
                {
                    members.remove("parts");
                }
                members.values_mut().for_each(walk);
            }
            Value::Array(items) => items.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut value);
    value
}
fn conforms(schema: &[u8], document: &Value) {
    check::conforms(&serde_json::from_slice(schema).unwrap(), document).unwrap();
}

#[test]
fn the_types_are_the_contract() {
    // Every fixture reads into the typed members and writes back as the same document.
    for name in [
        "example.landing.metrics-set.json",
        "example.cases.metrics-set.json",
    ] {
        let document = fixture(name);
        assert_eq!(
            value(
                &serde_json::from_value::<Set>(document.clone())
                    .unwrap_or_else(|error| panic!("{name}: {error}"))
            ),
            pruned(document),
            "{name}"
        );
    }
    let convert = fixture("example.convert.metrics.json");
    assert_eq!(
        value(&serde_json::from_value::<Record>(convert.clone()).unwrap()),
        pruned(convert)
    );
    for name in [
        "example.landing.element-trace.json",
        "example.landing.sampled.element-trace.json",
    ] {
        let document = fixture(name);
        assert_eq!(
            value(
                &serde_json::from_value::<Trace>(document.clone())
                    .unwrap_or_else(|error| panic!("{name}: {error}"))
            ),
            document,
            "{name}"
        );
    }
    // The catalogue is the schema's closed list, in its order.
    let schema: Value =
        serde_json::from_slice(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES).unwrap();
    let ids: Vec<&str> = schema["$defs"]["metric"]["properties"]["id"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    assert_eq!(
        measure::record::CATALOGUE
            .iter()
            .map(|(id, _)| *id)
            .collect::<Vec<_>>(),
        ids
    );
}
#[test]
fn reduction_reproduces_the_sampled_fixture() {
    let complete: Trace =
        serde_json::from_value(fixture("example.landing.element-trace.json")).unwrap();
    // The fixture was reduced by an independent implementation of the same rule: 24 elements a layer, 2 per stratum.
    let reduced = trace::reduce(&complete, 24, 2).unwrap();
    assert_eq!(
        value(&reduced),
        fixture("example.landing.sampled.element-trace.json")
    );
    check::trace_holds(&value(&reduced)).unwrap();
    conforms(regen_core::ELEMENT_TRACE_SCHEMA_BYTES, &value(&reduced));
    // A trace inside its budget is returned as it is; a budget nothing fits is refused, never met by dropping totals.
    assert_eq!(
        trace::reduce(
            &complete,
            trace::DEFAULT_MAX_ELEMENTS,
            trace::DEFAULT_PER_STRATUM
        )
        .unwrap(),
        complete
    );
    assert_eq!(
        trace::reduce(&complete, 12, 1).unwrap_err().disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
    // Reduction is a function of the trace: the same input gives the same bytes, and reducing again changes nothing listed.
    assert_eq!(
        trace::reduce(&complete, 24, 2).unwrap().to_bytes().unwrap(),
        reduced.to_bytes().unwrap()
    );
    for (before, after) in complete.steps.iter().zip(&reduced.steps) {
        assert_eq!((before.totals, &before.scope), (after.totals, &after.scope));
    }
    // Chain survival is counted by walking links on the complete listing only.
    assert_eq!(complete.survival("input", "report"), Some((11, 12)));
    assert_eq!(reduced.survival("input", "report"), None);
}
#[test]
fn the_landing_chain_gives_the_fixture_artifacts_layers_and_links() {
    let (chain, landing) = (chain(), fixture("example.landing.element-trace.json"));
    assert_eq!(
        chain.formatted, chain.rebuilt,
        "the reconstruction of the formatted input is the formatted input"
    );
    for (index, &(id, ..)) in STEPS.iter().enumerate() {
        let measured = pair(&chain, index);
        let expected = named(&landing["steps"], "id", id);
        let (source, target) = (
            named(
                &landing["layers"],
                "id",
                expected["sources"][0].as_str().unwrap(),
            ),
            named(
                &landing["layers"],
                "id",
                expected["target"].as_str().unwrap(),
            ),
        );
        // Layers: every element with its address, kind, class, label, text, group and span.
        assert_eq!(&value(&measured.source), source, "{id}: source layer");
        assert_eq!(
            &value(measured.target.as_ref().unwrap()),
            target,
            "{id}: target layer"
        );
        // Links: the host's address correspondence is what the adapter's disposition records state, link for link.
        assert_eq!(
            value(&measured.step.links),
            expected["links"],
            "{id}: links"
        );
        assert_eq!(
            (measured.step.totals.links, measured.step.totals.carried),
            (
                expected["totals"]["links"].as_u64().unwrap(),
                expected["totals"]["carried"].as_u64().unwrap()
            )
        );
        assert_eq!(value(&measured.step.scope), expected["scope"]);
        // Rules: table order, and every carried rule counts what the fixture counts. Pair mode has no record of an exclusion, so excluding rules stay unfired.
        for (rule, wanted) in measured
            .step
            .rules
            .iter()
            .zip(expected["rules"].as_array().unwrap())
        {
            let mut wanted = wanted.clone();
            if wanted["effect"] == "excluded" {
                wanted["count"] = json!(0);
            }
            assert_eq!(value(rule), wanted, "{id}: rule {}", rule.label);
        }
        let step = value(&measured.step);
        let mut document = json!({"format":"regen.element-trace/1","title":"t","summary":"s","metrics_sha256":null,"layers":[measured.source, measured.target],"steps":[step],"listing":{"mode":"complete","method":"all",
            "elements_listed":64,"elements_total":64,"links_listed":32,"links_total":32}});
        conforms(regen_core::ELEMENT_TRACE_SCHEMA_BYTES, &document);
        check::trace_holds(&document).unwrap();
        document["steps"][0]["totals"]["carried"] = json!(31);
        assert!(check::trace_holds(&document).is_err());
    }
}
#[test]
fn host_checked_metrics_equal_the_fixture() {
    let (chain, landing) = (chain(), fixture("example.landing.metrics-set.json"));
    for (index, &(id, ..)) in STEPS.iter().enumerate() {
        let measured = pair(&chain, index);
        let (record, expected) = (
            value(&measured.record),
            named(&landing["records"], "id", id),
        );
        conforms(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES, &record);
        check::record_holds(&record).unwrap();
        // Recomputed from the bytes at both ends of every link: equal in every member, parts included.
        for metric in [
            "fidelity.value",
            "fidelity.structure",
            "fidelity.order",
            "fidelity.lexeme",
            "bytes.source_carried",
            "bytes.target_from_source",
            "size.source_bytes",
            "size.target_bytes",
            "exercise.undeclared",
        ] {
            let (found, mut wanted) = (
                named(&record["metrics"], "id", metric).clone(),
                named(&expected["metrics"], "id", metric).clone(),
            );
            // Decision: `from` names what the number was computed from; without disposition records that is the two artifacts.
            wanted["from"] = found["from"].clone();
            assert_eq!(found, wanted, "{id}: {metric}");
        }
        // Type fidelity: the same pairs, counts, rules and notes.
        let (found, wanted) = (
            named(&record["metrics"], "id", "fidelity.type"),
            named(&expected["metrics"], "id", "fidelity.type"),
        );
        assert_eq!(
            (&found["value"], &found["of"], &found["parts"]),
            (&wanted["value"], &wanted["of"], &wanted["parts"]),
            "{id}: fidelity.type"
        );
        // Coverage: the same counts; the fixture's are the producer's claim, these are the host's finding.
        for metric in [
            "coverage.typed_values",
            "coverage.scalars",
            "coverage.names",
            "coverage.containers",
        ] {
            let (found, wanted) = (
                named(&record["metrics"], "id", metric),
                named(&expected["metrics"], "id", metric),
            );
            assert_eq!(
                (&found["value"], &found["of"], &found["unit"]),
                (&wanted["value"], &wanted["of"], &wanted["unit"]),
                "{id}: {metric}"
            );
            assert_eq!(
                (found["checked_by"].as_str(), wanted["checked_by"].as_str()),
                (Some("host"), Some("producer"))
            );
        }
        // Kinds: the same rows; the host counts a correspondence as mapped.
        assert_eq!(record["kinds"], expected["kinds"], "{id}: kinds");
        // Every number carries its basis, scope and who checked it; none is a composite.
        for metric in record["metrics"].as_array().unwrap() {
            assert!(
                ["basis", "scope", "checked_by", "question", "form"]
                    .iter()
                    .all(|member| metric[*member].is_string()),
                "{metric}"
            );
            assert!(metric.get("score").is_none() && metric.get("weight").is_none());
        }
        assert_eq!(
            record["implementation"],
            Value::Null,
            "pair mode names no implementation"
        );
        assert!(
            record["caveats"]
                .as_array()
                .unwrap()
                .contains(&json!("correlated_parser"))
                && !record["caveats"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("producer_asserted_mapping"))
        );
    }
}
#[test]
fn the_refused_run_follows_the_convention() {
    let (chain, landing, traced) = (
        chain(),
        fixture("example.landing.metrics-set.json"),
        fixture("example.landing.element-trace.json"),
    );
    let source = Bound {
        layer: "unsupported-input",
        artifact: "unsupported-input",
        label: "JSON with null",
        role: "source",
        rank: 0,
        lane: 1,
        profile: Profile::Json,
        media_type: "application/json",
        bytes: &chain.null,
    };
    let subject = Subject {
        id: "refuse-null",
        label: "Refuse null",
        conversion: "json-to-toml-checked",
        operation: "serialize",
        source,
        target: None,
        target_profile: Some(Profile::Toml),
    };
    // The provider's own refusal, as the library reports it.
    let error = regen_formats::toml::from_json_checked(
        &regen_formats::json::Document::parse(&chain.null, &limits()).unwrap(),
        &limits(),
        &NeverCancel,
    )
    .unwrap_err();
    let text = error.to_string();
    let measured = measure::refusal(
        &subject,
        &Refusal {
            disposition: "unsupported",
            code: error.code,
            message: &text,
            offset: error.offset,
            evidence: None,
        },
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    let (record, expected) = (
        value(&measured.record),
        named(&landing["records"], "id", "refuse-null"),
    );
    conforms(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES, &record);
    check::record_holds(&record).unwrap();
    // The refused unit is failed, every other unit unknown, nothing excluded: metrics, kinds and rule counts equal the fixture.
    assert_eq!(record["metrics"], expected["metrics"]);
    assert_eq!(record["kinds"], expected["kinds"]);
    assert_eq!(record["rules"], expected["rules"]);
    assert_eq!(
        (
            &record["disposition"],
            &record["output"],
            &record["inputs"],
            &record["measured"]
        ),
        (
            &expected["disposition"],
            &expected["output"],
            &expected["inputs"],
            &expected["measured"]
        )
    );
    assert!(
        record["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["excluded"] == 0 && row["mapped"] == 0)
    );
    // Decisions: the fixture's evidence is the documentation producer's own refusal record, which this caller did not retain;
    // the host read the source with the adapter's parser and says so.
    assert_eq!(
        (
            record["evidence"].as_array().unwrap().len(),
            expected["evidence"][0]["role"].as_str()
        ),
        (0, Some("refusal"))
    );
    assert_eq!(
        record["caveats"],
        json!([
            "single_input",
            "correlated_parser",
            "refusal_stops_at_first"
        ])
    );
    let step = named(&traced["steps"], "id", "refuse-null");
    assert_eq!(
        value(&measured.source),
        *named(&traced["layers"], "id", "unsupported-input")
    );
    for member in [
        "ends",
        "rules",
        "links",
        "starts",
        "totals",
        "scope",
        "target",
        "sources",
        "disposition",
        "adapter",
    ] {
        assert_eq!(value(&measured.step)[member], step[member], "{member}");
    }
    // An undeclared refusal code is counted, not hidden; input the source format rejects is recorded as such.
    let undeclared = measure::refusal(
        &subject,
        &Refusal {
            disposition: "unsupported",
            code: "json_toml_surprise",
            message: "x",
            offset: Some(11),
            evidence: None,
        },
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        (
            undeclared.record.metric("refusal.declared").unwrap().value,
            undeclared
                .record
                .metric("exercise.undeclared")
                .unwrap()
                .value
        ),
        (Some(0), Some(1))
    );
    let broken = Subject {
        source: Bound {
            bytes: b"{\"a\":",
            ..source
        },
        ..subject
    };
    let invalid = measure::refusal(
        &broken,
        &Refusal {
            disposition: "invalid_input",
            code: "json_syntax",
            message: "x",
            offset: Some(5),
            evidence: None,
        },
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        (
            invalid.record.disposition.as_str(),
            invalid.record.metrics.len(),
            invalid.source.elements.len()
        ),
        ("invalid_input", 1, 0)
    );
    conforms(
        regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES,
        &value(&invalid.record),
    );
}
#[test]
fn laws_reproduce_the_fixture_verdicts() {
    let (chain, landing, limits) = (
        chain(),
        fixture("example.landing.metrics-set.json"),
        limits(),
    );
    let wanted = |record: &str, metric: &str| {
        named(
            &named(&landing["records"], "id", record)["metrics"],
            "id",
            metric,
        )
        .clone()
    };
    // The producer's comparison record is what these verdicts are computed from in the landing chain.
    let from = ["comparison"];
    let found = laws::normalization(
        Profile::Json,
        &chain.input,
        &chain.formatted,
        "format",
        ["input", "formatted"],
        &from,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        value(&found),
        json!([
            wanted("format", "fidelity.bytes"),
            wanted("format", "normalize.idempotent"),
            wanted("format", "roundtrip.grade")
        ])
    );
    let trip = laws::Trip {
        profile: Profile::Json,
        name: "formatted input",
        source: &chain.formatted,
        back: &chain.rebuilt,
        original: Some(("original input", &chain.input)),
    };
    let (restored, grade) = laws::source_restored(
        &trip,
        "convert",
        &["formatted", "rebuilt"],
        &from,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        value(&restored),
        wanted("convert", "roundtrip.source_restored")
    );
    let again = with_newline(
        regen_formats::toml::from_json_checked(
            &regen_formats::json::Document::parse(&chain.rebuilt, &limits).unwrap(),
            &limits,
            &NeverCancel,
        )
        .unwrap(),
    );
    assert_eq!(
        value(&laws::target_restored(
            &chain.toml,
            &again,
            "convert",
            &["toml"],
            &from
        )),
        wanted("convert", "roundtrip.target_restored")
    );
    assert_eq!(
        value(&laws::grade(grade, "convert", &from)),
        wanted("convert", "roundtrip.grade")
    );
    // Reconstruct: the same verdict, relation and anchor. Decision: the product also lists each relation it evaluated as a part; the fixture's comparison record held none for this step.
    let back = laws::Trip {
        profile: Profile::Toml,
        name: "TOML",
        source: &chain.toml,
        back: &again,
        original: None,
    };
    let (restored, grade) = laws::source_restored(
        &back,
        "reconstruct",
        &["toml"],
        &from,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let (mut found, expected) = (
        value(&restored),
        wanted("reconstruct", "roundtrip.source_restored"),
    );
    assert_eq!(
        found["parts"],
        json!([{"key":"TOML: bytes","state":"pass"},{"key":"TOML: toml-values","state":"pass"}])
    );
    found.as_object_mut().unwrap().remove("parts");
    assert_eq!(
        (found, value(&laws::grade(grade, "reconstruct", &from))),
        (expected, wanted("reconstruct", "roundtrip.grade"))
    );
    // An input that is not in the writer's spelling is restored in values, not in bytes; a changed value is not restored.
    let (restored, grade) = laws::source_restored(
        &laws::Trip {
            profile: Profile::Json,
            name: "input",
            source: &chain.input,
            back: &chain.rebuilt,
            original: None,
        },
        "convert",
        &["input"],
        &from,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        (
            restored.state.as_deref(),
            restored.relation.as_deref(),
            grade
        ),
        (Some("pass"), Some("json-values"), "values")
    );
    let (lost, grade) = laws::source_restored(
        &laws::Trip {
            profile: Profile::Json,
            name: "input",
            source: br#"{"a":1.0}"#,
            back: br#"{"a":1}"#,
            original: None,
        },
        "convert",
        &["input"],
        &from,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    assert_eq!((lost.state.as_deref(), grade), (Some("fail"), "none"));
    assert_eq!(
        laws::canonical_output(
            Profile::Toml,
            &chain.toml,
            "convert",
            &["toml"],
            &from,
            &limits,
            &NeverCancel
        )
        .unwrap()
        .state
        .as_deref(),
        Some("pass")
    );
}
#[test]
fn table_metrics_equal_the_fixture_and_expose_a_deleted_rule() {
    let landing = fixture("example.landing.metrics-set.json");
    let json_model = model::declared(Profile::Json).unwrap();
    // The fixture holds the three tables of JSON and TOML; a requirements format registers its own beside them.
    for adapter in rules::all().iter().filter(|adapter| {
        [
            "same-profile",
            "json-to-toml-checked",
            "toml-to-json-checked",
        ]
        .contains(&adapter.id)
            && matches!(
                (adapter.source, adapter.target),
                (Profile::Json, Profile::Json | Profile::Toml) | (Profile::Toml, Profile::Json)
            )
    }) {
        let (table, expected) = (
            rules::Table::of(adapter),
            named(&landing["adapters"], "id", adapter.id),
        );
        let fired: Vec<u64> = expected["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|rule| rule["fired"].as_u64().unwrap())
            .collect();
        let inputs: Vec<u64> = expected["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|rule| rule["inputs"].as_u64().unwrap())
            .collect();
        // The fixture was derived with only the JSON model declared; that reading is still what a profile without a model gets.
        let only_json = |profile: &str| (profile == json_model.profile).then_some(&json_model);
        let (entry, caveats) = measure::adapter_entry(
            &table,
            only_json(&table.source),
            only_json(&table.target),
            &fired,
            &inputs,
            &["dispositions", "refusal", "rule_table"],
        );
        let entry = value(&entry);
        for metric in [
            "table.rules",
            "table.source_kinds",
            "table.target_kinds",
            "table.kind_collapses",
            "exercise.rules",
        ] {
            assert_eq!(
                *named(&entry["metrics"], "id", metric),
                pruned(named(&expected["metrics"], "id", metric).clone()),
                "{}: {metric}",
                adapter.id
            );
        }
        assert_eq!(
            (
                &entry["rules"],
                &entry["table"]["rules"],
                &entry["table"]["round_trip"],
                &entry["table"]["held_by"],
                &entry["source"],
                &entry["target"]
            ),
            (
                &expected["rules"],
                &expected["table"]["rules"],
                &expected["table"]["round_trip"],
                &expected["table"]["held_by"],
                &expected["source"],
                &expected["target"]
            ),
            "{}",
            adapter.id
        );
        assert_eq!(caveats.len(), usize::from(adapter.id != "same-profile"));
        // Decisions: the product supplies the table digest the fixture left null, and states that specification coverage is unsupported.
        assert_eq!(
            (
                entry["table"]["sha256"].as_str().map(str::len),
                &expected["table"]["sha256"]
            ),
            (Some(64), &Value::Null)
        );
        let spec = named(&entry["metrics"], "id", "spec.constructs_ruled");
        assert_eq!(
            (
                spec["state"].as_str(),
                spec["basis"].as_str(),
                spec["reason"].is_string()
            ),
            (Some("unsupported"), Some("specification"), true)
        );
    }
    // Decision: this build also declares the TOML model, so the same tables read as shares where the fixture could only count.
    let (toml_model, forward, inverse) = (
        model::declared(Profile::Toml).unwrap(),
        rules::Table::of(&regen_formats::toml::JSON_TO_TOML),
        rules::Table::of(&regen_formats::toml::TOML_TO_JSON),
    );
    let (metrics, caveats) = measure::table_metrics(&forward, Some(&json_model), Some(&toml_model));
    let written = metrics
        .iter()
        .find(|metric| metric.id == "table.target_kinds")
        .unwrap();
    assert_eq!(
        (
            written.value,
            written.of,
            written.state.as_deref(),
            caveats.len()
        ),
        (Some(9), Some(15), None, 0)
    );
    let (metrics, _) = measure::table_metrics(&inverse, Some(&toml_model), Some(&json_model));
    let (read, reached) = (
        metrics
            .iter()
            .find(|metric| metric.id == "table.source_kinds")
            .unwrap(),
        metrics
            .iter()
            .find(|metric| metric.id == "table.target_kinds")
            .unwrap(),
    );
    assert_eq!(
        (read.value, read.of, reached.value, reached.of),
        (Some(9), Some(15), Some(7), Some(8))
    );
    assert!(
        read.parts
            .iter()
            .any(|part| part.key == "toml/nan" && part.note.as_deref() == Some("unaddressed"))
            && reached
                .parts
                .iter()
                .any(|part| part.key == "json/null" && part.note.as_deref() == Some("unreachable"))
    );
    // Deleting a rule to raise the exercised share makes its kind unaddressed: the two numbers move against each other.
    let mut pruned = forward.clone();
    pruned
        .rules
        .retain(|rule| rule.source.as_deref() != Some(&["json".to_owned(), "null".to_owned()][..]));
    let (metrics, _) = measure::table_metrics(&pruned, Some(&json_model), Some(&toml_model));
    let kinds = metrics
        .iter()
        .find(|metric| metric.id == "table.source_kinds")
        .unwrap();
    assert_eq!((kinds.value, kinds.of), (Some(7), Some(8)));
    assert!(
        kinds
            .parts
            .iter()
            .any(|part| part.key == "json/null" && part.note.as_deref() == Some("unaddressed"))
    );
}
#[test]
fn a_set_keeps_every_case_in_the_denominator_and_names_collisions() {
    let (chain, limits) = (chain(), limits());
    let convert = |id: &'static str, input: &'static [u8], candidate: &'static [u8]| {
        let source = Bound {
            layer: "input",
            artifact: "input",
            label: "Input",
            role: "source",
            rank: 0,
            lane: 0,
            profile: Profile::Json,
            media_type: "application/json",
            bytes: input,
        };
        let target = Bound {
            layer: "output",
            artifact: "result.toml",
            label: "Output",
            role: "target",
            rank: 1,
            lane: 0,
            profile: Profile::Toml,
            media_type: "application/toml",
            bytes: candidate,
        };
        let measured = measure::conversion(
            &Subject {
                id,
                label: "Convert",
                conversion: "json-to-toml-checked",
                operation: "serialize",
                source,
                target: Some(target),
                target_profile: None,
            },
            None,
            &limits,
            &NeverCancel,
        )
        .unwrap();
        measured
            .member(
                Some(measure::Expectation {
                    completed: true,
                    code: None,
                }),
                false,
                None,
                laws::value_sha256(Profile::Json, input, &limits, &NeverCancel),
            )
            .0
    };
    let refused = {
        let source = Bound {
            layer: "input",
            artifact: "input",
            label: "Input",
            role: "source",
            rank: 0,
            lane: 0,
            profile: Profile::Json,
            media_type: "application/json",
            bytes: &chain.null,
        };
        let subject = Subject {
            id: "null",
            label: "Refuse",
            conversion: "json-to-toml-checked",
            operation: "serialize",
            source,
            target: None,
            target_profile: Some(Profile::Toml),
        };
        let measured = measure::refusal(
            &subject,
            &Refusal {
                disposition: "unsupported",
                code: "json_toml_null",
                message: "refused",
                offset: Some(11),
                evidence: None,
            },
            &limits,
            &NeverCancel,
        )
        .unwrap();
        measured
            .member(
                Some(measure::Expectation {
                    completed: false,
                    code: Some("json_toml_root".to_owned()),
                }),
                false,
                Some("json_toml_null".to_owned()),
                None,
            )
            .0
    };
    // Two inputs with different values and one supplied output: a collision, listed.
    let members = vec![
        convert("one", br#"{"a":1}"#, b"\"a\" = 1\n"),
        convert("two", br#"{"a":2}"#, b"\"a\" = 1\n"),
        refused,
    ];
    let set = measure::set(measure::SetInput {
        title: "Three cases and one that is missing".to_owned(),
        members,
        missing: vec![measure::MissingCase {
            id: "gone".to_owned(),
            label: "gone".to_owned(),
            position: 1,
            expected: true,
        }],
        models: measure::models(),
        adapters: Vec::new(),
        chain: None,
        reference: None,
        caveats: Vec::new(),
    })
    .unwrap();
    let document = value(&set);
    conforms(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES, &document);
    check::metrics_document_holds(&document).unwrap();
    let metric = |id: &str| {
        set.metrics
            .iter()
            .find(|metric| metric.id == id)
            .unwrap_or_else(|| panic!("{id}"))
    };
    // Refused and missing cases stay in the population; refusing input cannot raise the share.
    assert_eq!(
        (
            set.population.cases,
            set.population.completed,
            set.population.refused,
            set.population.missing
        ),
        (4, 2, 1, 1)
    );
    assert_eq!(
        set.members
            .iter()
            .map(|member| member.id.as_str())
            .collect::<Vec<_>>(),
        ["one", "gone", "two", "null"],
        "an unread case keeps its place in the manifest"
    );
    assert_eq!(
        (
            metric("acceptance.inputs").value,
            metric("acceptance.inputs").of
        ),
        (Some(2), Some(4))
    );
    // The refusal came with another code than the manifest expected and the missing case met nothing; the two completions were expected.
    assert_eq!(
        (
            metric("refusal.expected").value,
            metric("refusal.expected").of
        ),
        (Some(2), Some(4))
    );
    let collisions = metric("injectivity.sample");
    assert_eq!(
        (
            collisions.value,
            collisions.of,
            collisions.parts.len(),
            collisions.scope.as_str()
        ),
        (Some(1), Some(1), 1, "set")
    );
    assert_eq!(
        (
            metric("spec.constructs_tested").state.as_deref(),
            metric("spec.suite_cases").state.as_deref(),
            metric("agreement.values").state.as_deref()
        ),
        (Some("unsupported"), Some("not_run"), Some("not_run"))
    );
    // A sample stays a sample: set scope, the caveat, and several inputs lift single_input.
    assert!(
        set.caveats.contains(&"sample_not_population".to_owned())
            && !set.caveats.contains(&"single_input".to_owned())
    );
    assert!(
        set.metrics.iter().all(|metric| metric.scope == "set")
            && set
                .members
                .iter()
                .all(|member| member.record_sha256.is_some() == (member.id != "gone"))
    );
    // The population digest is the canonical list of ids with source and reference digests: a changed input is another population.
    let digest = |input: &[u8]| {
        measure::manifest_sha256(
            [(
                "one",
                Some(regen_core::sha256(input)).as_deref(),
                None,
                None,
            )]
            .into_iter(),
        )
    };
    assert_ne!(digest(br#"{"a":1}"#), digest(br#"{"a":2}"#));
    // The fixture's population digest follows from its members by the same rule.
    let landing = fixture("example.cases.metrics-set.json");
    let lines: Vec<(String, String)> = landing["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| {
            (
                record["id"].as_str().unwrap().to_owned(),
                record["inputs"][0]["sha256"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        json!(measure::manifest_sha256(lines.iter().map(
            |(id, digest)| (id.as_str(), Some(digest.as_str()), None, None)
        ))),
        landing["population"]["manifest_sha256"]
    );
}
#[test]
fn agreement_orders_matched_siblings() -> Result<(), Box<dyn std::error::Error>> {
    let candidate = br#"{"port":7,"rack":{"i":2,"v":4,"extra":9}}"#;
    let reference = br#"{"rack":{"v":1,"missing":0,"i":2},"port":7}"#;
    let output = bound("out", "out", "Out", "target", 1, Profile::Json, candidate);
    let mut record = measure::conversion(
        &Subject {
            id: "normalize",
            label: "Normalize",
            conversion: "same-profile",
            operation: "serialize",
            source: Bound {
                layer: "in",
                artifact: "in",
                role: "source",
                rank: 0,
                ..output
            },
            target: Some(output),
            target_profile: None,
        },
        None,
        &limits(),
        &NeverCancel,
    )?
    .record;
    measure::agreement(
        &mut record,
        &output,
        &Bound {
            layer: "ref",
            artifact: "ref",
            bytes: reference,
            ..output
        },
        &Origin::parse(Some("authored"))?,
        &limits(),
        &NeverCancel,
    )?;
    let metric = record.metric("agreement.elements").ok_or("no agreement")?;
    // Twelve reference elements and two extras. The value, missing pair
    // and both containers fail, not the re-ordered leaves themselves.
    assert_eq!((metric.value, metric.of), (Some(7), Some(14)));
    let keys: Vec<_> = metric.parts.iter().map(|part| part.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "value differs: value /rack/v",
            "missing: name /rack/missing",
            "missing: value /rack/missing",
            "order differs: value (root)",
            "order differs: value /rack",
            "extra: name /rack/extra",
            "extra: value /rack/extra",
        ]
    );
    Ok(())
}

#[test]
fn a_reference_is_never_the_candidate() {
    for refused in [
        "candidate",
        "self",
        "engine:candidate",
        "engine:regen",
        "suite:Output",
    ] {
        assert_eq!(
            Origin::parse(Some(refused)).unwrap_err().code,
            "reference_origin",
            "{refused}"
        );
    }
    assert_eq!(
        Origin::parse(Some("unknown")).unwrap_err().code,
        "reference_origin"
    );
    let (authored, engine, unstated) = (
        Origin::parse(Some("authored")).unwrap(),
        Origin::parse(Some("engine:tomlkit 0.13")).unwrap(),
        Origin::parse(None).unwrap(),
    );
    assert_eq!(
        (
            authored.kind.as_str(),
            engine.kind.as_str(),
            engine.origin.as_deref(),
            unstated.kind.as_str()
        ),
        ("authored", "engine", Some("tomlkit 0.13"), "not_stated")
    );
    let (chain, limits) = (chain(), limits());
    let output = Bound {
        layer: "output",
        artifact: "result.toml",
        label: "Output",
        role: "target",
        rank: 1,
        lane: 0,
        profile: Profile::Toml,
        media_type: "application/toml",
        bytes: &chain.toml,
    };
    let agree = |reference: &[u8], origin: &Origin| {
        let mut record = pair(&chain, 1).record;
        measure::agreement(
            &mut record,
            &output,
            &Bound {
                layer: "reference",
                artifact: "reference.toml",
                lane: 1,
                bytes: reference,
                ..output
            },
            origin,
            &limits,
            &NeverCancel,
        )
        .unwrap();
        conforms(
            regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES,
            &value(&record),
        );
        check::record_holds(&value(&record)).unwrap();
        record
    };
    // The same bytes with a stated origin agree; without one, the record says the origin was not stated.
    let same = agree(&chain.toml, &authored);
    let share = |record: &Record, id: &str| {
        let metric = record.metric(id).unwrap();
        (metric.value.unwrap(), metric.of.unwrap())
    };
    assert_eq!(
        (
            share(&same, "agreement.bytes"),
            share(&same, "agreement.values"),
            share(&same, "agreement.elements")
        ),
        ((1, 1), (1, 1), (32, 32))
    );
    assert!(
        !same
            .caveats
            .contains(&"reference_origin_not_stated".to_owned())
            && agree(&chain.toml, &unstated)
                .caveats
                .contains(&"reference_origin_not_stated".to_owned())
    );
    assert_eq!(
        same.reference
            .as_ref()
            .map(|reference| (reference.kind.as_str(), reference.cases)),
        Some(("authored", 1))
    );
    // Another spelling of the same values agrees in values and elements, not in bytes.
    let respelled = String::from_utf8(chain.toml.clone())
        .unwrap()
        .replace("\"title\" = ", "title   = ");
    let spelled = agree(respelled.as_bytes(), &engine);
    assert_eq!(
        (
            share(&spelled, "agreement.bytes"),
            share(&spelled, "agreement.values"),
            share(&spelled, "agreement.elements")
        ),
        ((0, 1), (1, 1), (32, 32))
    );
    // A changed value, a missing member and an extra one are named by address.
    let changed = String::from_utf8(chain.toml.clone())
        .unwrap()
        .replace("8443", "8444")
        .replace("\"enabled\" = false\n", "")
        .replace("\"owner\"", "\"extra\" = 1\n\"owner\"");
    let differing = agree(changed.as_bytes(), &engine);
    assert_eq!(
        (
            share(&differing, "agreement.bytes"),
            share(&differing, "agreement.values")
        ),
        ((0, 1), (0, 1))
    );
    let keys: Vec<&str> = differing
        .metric("agreement.elements")
        .unwrap()
        .parts
        .iter()
        .map(|part| part.key.as_str())
        .collect();
    assert!(
        keys.contains(&"value differs: value /service/port")
            && keys.contains(&"missing: value /extra")
            && keys.contains(&"extra: value /enabled"),
        "{keys:?}"
    );
}
#[cfg(feature = "rst")]
#[test]
fn a_set_states_the_sum_of_the_counts_its_records_state() {
    use regen_formats::measure::{MemberInput, Pair, PairSide, Reading, SetInput};
    // The manual carries include directives unexpanded; each record of it says how many, and a set of two the sum.
    let manual = file("examples/transformations/inputs/requirements/rst/manual.rst");
    let side = |layer: &'static str, role: &'static str, rank: u64| PairSide {
        layer,
        artifact: layer,
        label: layer,
        role,
        rank,
        lane: 0,
        media_type: "text/x-rst",
        bytes: &manual,
        reading: Reading::Host(Profile::Rst),
    };
    let member = |id: &'static str| {
        let pair = Pair {
            id,
            label: id,
            operation: "transform",
            conversion: None,
            source: side("input", "source", 0),
            target: side("output", "target", 1),
            table: None,
            claims: None,
            source_model: None,
            target_model: None,
        };
        let record = measure::pair(&pair, &limits(), &NeverCancel)
            .unwrap()
            .record;
        MemberInput {
            record,
            adapter: None,
            table: None,
            fired: Vec::new(),
            code: None,
            expectation: None,
            held: false,
            value_sha256: None,
        }
    };
    let (one, two) = (member("one"), member("two"));
    let count = one
        .record
        .caveats
        .iter()
        .find_map(|caveat| caveat.strip_prefix("unexpanded_includes:"))
        .and_then(|count| count.parse::<u64>().ok())
        .expect("the manual carries an include unexpanded");
    let set = measure::set(SetInput {
        title: "The manual twice".to_owned(),
        members: vec![one, two],
        missing: Vec::new(),
        models: measure::models(),
        adapters: Vec::new(),
        chain: None,
        reference: None,
        caveats: Vec::new(),
    })
    .unwrap();
    assert!(
        set.caveats
            .contains(&format!("unexpanded_includes:{}", 2 * count))
            && set.caveats.len() <= 12,
        "{:?}",
        set.caveats
    );
    conforms(
        regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES,
        &value(&set),
    );
}
