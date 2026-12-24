// SPDX-License-Identifier: Apache-2.0
//! The two measurement contracts and their fixtures.
//!
//! The fixtures are an independent statement of the definitions: the three
//! `example.*` instances were derived from the retained records of one landing
//! generation by a script that shares no code with the product, and the two
//! further instances were derived from those by rule (a listing budget of 24
//! elements a layer with 2 per stratum; the two transformations of one adapter
//! as a set of their own). Product code never writes these files. A product
//! record that differs from a fixture is resolved by reviewing the definition.
#[path = "support/measure_check.rs"]
mod check;
use serde_json::Value;

const METRICS: &[u8] = regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES;
const TRACE: &[u8] = regen_core::ELEMENT_TRACE_SCHEMA_BYTES;
fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("closed JSON")
}
fn fixture(name: &str) -> Value {
    parse(
        &std::fs::read(format!(
            "{}/contracts/fixtures/measure/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap_or_else(|error| panic!("{name}: {error}")),
    )
}
/// The compact serialization the digests of the contract are taken over: member order as written, no insignificant space.
fn canonical(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[test]
fn both_schemas_load_and_are_closed() {
    for (bytes, id, formats) in [
        (
            METRICS,
            "urn:regen:transformation-metrics:1",
            vec![
                "regen.transformation-metrics/1",
                "regen.transformation-metrics-set/1",
                "regen.transformation-metrics/2",
                "regen.transformation-metrics-set/2",
            ],
        ),
        (
            TRACE,
            "urn:regen:element-trace:1",
            vec!["regen.element-trace/1", "regen.element-trace/2"],
        ),
    ] {
        let schema = parse(bytes);
        assert_eq!(schema["$id"], id);
        check::schema_loads(&schema).unwrap();
        let text = std::str::from_utf8(bytes).unwrap();
        for format in formats {
            assert!(
                text.contains(&format!("\"{format}\"")),
                "{id} declares {format}"
            );
        }
    }
}
#[test]
fn every_fixture_satisfies_its_schema_and_the_native_rules() {
    let (metrics, trace) = (parse(METRICS), parse(TRACE));
    for name in [
        "example.convert.metrics.json",
        "example.landing.metrics-set.json",
        "example.cases.metrics-set.json",
    ] {
        let document = fixture(name);
        check::conforms(&metrics, &document).unwrap_or_else(|error| panic!("{name}: {error}"));
        check::metrics_document_holds(&document).unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    for name in [
        "example.landing.element-trace.json",
        "example.landing.sampled.element-trace.json",
    ] {
        let document = fixture(name);
        check::conforms(&trace, &document).unwrap_or_else(|error| panic!("{name}: {error}"));
        check::trace_holds(&document).unwrap_or_else(|error| panic!("{name}: {error}"));
    }
}
#[test]
fn the_landing_fixtures_agree_with_each_other() {
    let (set, trace, sampled, convert, cases) = (
        fixture("example.landing.metrics-set.json"),
        fixture("example.landing.element-trace.json"),
        fixture("example.landing.sampled.element-trace.json"),
        fixture("example.convert.metrics.json"),
        fixture("example.cases.metrics-set.json"),
    );
    let digest = regen_core::sha256(&canonical(&set));
    check::trace_matches_set(&trace, &set, &digest).unwrap();
    check::trace_matches_set(&sampled, &set, &digest).unwrap();
    // The single record is the set's Convert member, and the cases set repeats two members unchanged.
    let member = |id: &str| {
        set["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["id"] == id)
            .unwrap()
    };
    assert_eq!(&convert, member("convert"));
    for record in cases["records"].as_array().unwrap() {
        assert_eq!(record, member(record["id"].as_str().unwrap()));
    }
    // Layer identities are the identities the records bind.
    let layer = |id: &str| {
        trace["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|layer| layer["id"] == id)
            .unwrap()
    };
    assert_eq!(
        layer("formatted")["artifact"]["sha256"],
        convert["inputs"][0]["sha256"]
    );
    assert_eq!(
        layer("toml")["artifact"]["sha256"],
        convert["output"]["sha256"]
    );
    // The sampled trace keeps every exact total of the complete one and lists less.
    for (complete, reduced) in trace["steps"]
        .as_array()
        .unwrap()
        .iter()
        .zip(sampled["steps"].as_array().unwrap())
    {
        assert_eq!(
            (&complete["totals"], &complete["scope"]),
            (&reduced["totals"], &reduced["scope"])
        );
        assert_eq!(
            complete["rules"].as_array().unwrap().len(),
            reduced["rules"].as_array().unwrap().len()
        );
    }
    assert_eq!(
        (
            sampled["listing"]["mode"].as_str(),
            sampled["listing"]["per_stratum"].as_u64()
        ),
        (Some("sampled"), Some(2))
    );
    assert!(
        sampled["listing"]["elements_listed"].as_u64()
            < trace["listing"]["elements_listed"].as_u64()
            && sampled["listing"]["elements_total"] == trace["listing"]["elements_total"]
    );
    // One value followed from the first source to the report, by links alone.
    let steps = trace["steps"].as_array().unwrap();
    let position = |layer_id: &str, address: &str| {
        layer(layer_id)["elements"]
            .as_array()
            .unwrap()
            .iter()
            .position(|element| element["address"] == address && element["role"] == "value")
            .unwrap() as u64
    };
    let (mut at, mut current, mut path) = (
        "input".to_owned(),
        position("input", "/service/port"),
        Vec::new(),
    );
    for step in steps {
        if step["sources"][0] != at.as_str() {
            continue;
        }
        let Some(link) = step["links"].as_array().unwrap().iter().find(|link| {
            link.get("source").is_none_or(|source| source == 0) && link["from"] == current
        }) else {
            break;
        };
        (at, current) = (
            step["target"].as_str().unwrap().to_owned(),
            link["to"].as_u64().unwrap(),
        );
        let element = &layer(&at)["elements"][current as usize];
        path.push(format!(
            "{at}:{} ({})",
            element["address"].as_str().unwrap(),
            element["kind"].as_str().unwrap()
        ));
    }
    assert_eq!(
        path,
        [
            "formatted:/service/port (number)",
            "toml:/service/port (integer)",
            "rebuilt:/service/port (number)",
            "report:406-410 (html text)"
        ]
    );
}
#[test]
fn records_that_break_a_contract_are_refused() {
    let (metrics, trace) = (parse(METRICS), parse(TRACE));
    let convert = fixture("example.convert.metrics.json");
    let closed: [fn(&mut Value); 6] = [
        |record| record["extra"] = Value::from(1),
        |record| record["metrics"][0]["id"] = Value::from("coverage.everything"),
        |record| record["metrics"][0]["basis"] = Value::from("test"),
        |record| {
            record.as_object_mut().unwrap().remove("measured");
        },
        |record| record["metrics"][0]["score"] = Value::from(97),
        |record| record["id"] = Value::from("Convert step"),
    ];
    for (index, mutate) in closed.iter().enumerate() {
        let mut broken = convert.clone();
        mutate(&mut broken);
        assert!(
            check::conforms(&metrics, &broken).is_err(),
            "closed mutation {index} was accepted"
        );
    }
    let native: [fn(&mut Value); 5] = [
        |record| record["metrics"][0]["value"] = Value::from(33),
        |record| {
            record["metrics"][0].as_object_mut().unwrap().remove("unit");
        },
        |record| record["metrics"][5]["parts"][0]["rule"] = Value::from(16),
        |record| record["kinds"][0]["mapped"] = Value::from(2),
        |record| {
            record["metrics"][4]["state"] = Value::from("unsupported");
        },
    ];
    for (index, mutate) in native.iter().enumerate() {
        let mut broken = convert.clone();
        mutate(&mut broken);
        check::conforms(&metrics, &broken).unwrap_or_else(|error| {
            panic!("native mutation {index} must stay schema-valid: {error}")
        });
        assert!(
            check::metrics_document_holds(&broken).is_err(),
            "native mutation {index} was accepted"
        );
    }
    let landing = fixture("example.landing.element-trace.json");
    let broken_trace: [fn(&mut Value); 6] = [
        |trace| trace["steps"][1]["links"][0]["rule"] = Value::from(13),
        |trace| trace["steps"][1]["totals"]["links"] = Value::from(31),
        |trace| trace["steps"][1]["ends"][0]["count"] = Value::from(48),
        |trace| trace["steps"][3]["scope"]["outside"] = Value::from(19),
        |trace| trace["layers"][2]["elements"][1]["span"]["end"] = Value::from(280),
        |trace| trace["listing"]["mode"] = Value::from("complete"),
    ];
    for (index, mutate) in broken_trace.iter().enumerate() {
        let mut broken = landing.clone();
        mutate(&mut broken);
        check::conforms(&trace, &broken).unwrap_or_else(|error| {
            panic!("trace mutation {index} must stay schema-valid: {error}")
        });
        assert!(
            check::trace_holds(&broken).is_err(),
            "trace mutation {index} was accepted"
        );
    }
    let mut unknown = landing.clone();
    unknown["steps"][0]["links"][0]["weight"] = Value::from(1);
    assert!(check::conforms(&trace, &unknown).is_err());
}
#[test]
fn a_caveat_is_one_the_contract_names() {
    // `pairs_by_address`: a pair measured without its conversion's records links by address, so a value a requirements
    // conversion moved reads as ended at its address and another as carried there.
    let metrics = parse(METRICS);
    let mut record = fixture("example.convert.metrics.json");
    for caveat in [
        "pairs_by_address",
        "opaque_not_validated",
        "unresolved_references:3",
    ] {
        record["caveats"] = serde_json::json!([
            "single_input",
            "correlated_parser",
            "no_independent_oracle",
            caveat
        ]);
        check::conforms(&metrics, &record).unwrap_or_else(|error| panic!("{caveat}: {error}"));
    }
    for refused in [
        "pairs_by_addresses",
        "moved_by_address",
        "unresolved_references:0",
    ] {
        record["caveats"] = serde_json::json!(["single_input", refused]);
        assert!(
            check::conforms(&metrics, &record).is_err(),
            "{refused} was accepted"
        );
    }
}

#[test]
fn version_two_schemas_forbid_v1_run_metadata() {
    let (metrics, trace) = (parse(METRICS), parse(TRACE));
    let mut record = fixture("example.convert.metrics.json");
    record["format"] = Value::from("regen.transformation-metrics/2");
    // Retaining v1 implementation or backing evidence must fail /2 schema validation.
    assert!(check::conforms(&metrics, &record).is_err());
    record.as_object_mut().unwrap().remove("implementation");
    record["evidence"] = serde_json::json!([]);
    check::conforms(&metrics, &record).unwrap();
    record["timing"] = serde_json::json!({
        "clock": "monotonic",
        "span": "evaluation",
        "repeats": 1,
        "nanos_min": 1,
        "nanos_median": 1,
        "nanos_max": 1
    });
    assert!(check::conforms(&metrics, &record).is_err());

    let mut tr = fixture("example.landing.element-trace.json");
    tr["format"] = Value::from("regen.element-trace/2");
    // Backing dispositions/provenance evidence must fail /2 schema validation.
    assert!(check::conforms(&trace, &tr).is_err());
    for step in tr["steps"].as_array_mut().unwrap() {
        step["evidence"] = serde_json::json!([]);
    }
    check::conforms(&trace, &tr).unwrap();
}
