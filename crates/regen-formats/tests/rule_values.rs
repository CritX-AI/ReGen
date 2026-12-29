// SPDX-License-Identifier: Apache-2.0
//! A rule that rewrites the value it carries (`"value": "rewritten"` on its mapped effect) is a mapped rule
//! wherever a table is read: the lookup of an observed pair, the conflict check, the closed form and the
//! contract, the labels and counts of a measurement. Only its records differ: a value that differs at its
//! paired address is the rule's, not a failure (`regen-cli` `measure_cli_tests::carried`).
#![cfg(feature = "json")]
#[path = "../../regen-core/tests/support/measure_check.rs"]
mod check;
use regen_formats::{
    Profile, measure,
    rules::{self, Adapter, Effect, Rule, RuleValue, Table, TableEffect, TableRule},
};
use serde_json::{Value, json};

const RULES: [Rule; 4] = [
    Rule {
        universe: "typed_values",
        source: Some(&["json", "string"]),
        when: "a tag",
        effect: Effect::Rewritten {
            target: &["json", "string"],
        },
    },
    Rule {
        universe: "typed_values",
        source: Some(&["json", "number"]),
        when: "",
        effect: Effect::Mapped {
            target: &["json", "number"],
        },
    },
    Rule {
        universe: "typed_values",
        source: Some(&["json", "null"]),
        when: "",
        effect: Effect::Excluded,
    },
    Rule {
        universe: "syntax",
        source: None,
        when: "",
        effect: Effect::Excluded,
    },
];
const REWRITING: Adapter = Adapter {
    id: "rewriting",
    source: Profile::Json,
    target: Profile::Json,
    rules: &RULES,
    round_trip: None,
    held_by: &[],
};

#[test]
fn round_trip_and_witness_metadata_obey_the_published_character_limits()
-> Result<(), Box<dyn std::error::Error>> {
    let schema: Value = serde_json::from_slice(rules::SCHEMA_BYTES)?;
    let mut doc = serde_json::to_value(Table::of(&REWRITING))?;
    let fields = doc.as_object_mut().ok_or("missing rule table")?;
    fields.insert(
        "held_by".into(),
        json!([{"test":"check","file":"test.rs","corpus":""}]),
    );
    fields.insert(
        "round_trip".into(),
        json!({"inverse":"back","preformatted":"","otherwise":"","except":""}),
    );
    for (field, minimum, limit) in [
        ("/round_trip/inverse", 0, 64),
        ("/round_trip/preformatted", 0, 32),
        ("/round_trip/otherwise", 0, 32),
        ("/round_trip/except", 0, 96),
        ("/held_by/0/test", 1, 96),
        ("/held_by/0/file", 1, 128),
        ("/held_by/0/corpus", 0, 128),
    ] {
        let original = doc.pointer_mut(field).ok_or(field)?.take();
        for size in [0, 1, limit - 1, limit, limit + 1] {
            *doc.pointer_mut(field).ok_or(field)? = json!("é".repeat(size));
            let native = Table::parse(&serde_json::to_vec(&doc)?);
            let schema_check = check::conforms(&schema, &doc);
            let accepted = (minimum..=limit).contains(&size);
            assert_eq!(native.is_ok(), accepted, "{field} at {size}: {native:?}");
            assert_eq!(
                schema_check.is_ok(),
                accepted,
                "{field} at {size}: {schema_check:?}"
            );
        }
        *doc.pointer_mut(field).ok_or(field)? = original;
    }
    Ok(())
}

#[test]
fn a_rule_that_rewrites_its_value_is_a_mapped_rule() {
    // The lookup of an observed pair finds it as it finds a carrying rule; nothing excluded is it.
    assert_eq!(
        REWRITING.observed_at(
            "typed_values",
            &["json", "string"],
            Some(&["json", "string"])
        ),
        Some(0)
    );
    assert!(
        REWRITING
            .observed("typed_values", &["json", "string"], None)
            .is_none()
    );
    assert!(
        RULES[0].effect.is_mapped()
            && RULES[0].effect.rewrites()
            && RULES[1].effect.is_mapped()
            && !RULES[1].effect.rewrites()
            && RULES[2].effect.target().is_none()
    );
    // Its bytes: the member inside the mapped effect; a table without such a rule has no member, so its bytes and digest stay.
    let table = Table::of(&REWRITING);
    let text = String::from_utf8(table.to_bytes()).unwrap();
    assert!(
        text.contains(
            r#""effect":{"kind":"mapped","target":["json","string"],"value":"rewritten"}"#
        ) && text.matches("\"value\"").count() == 1,
        "{text}"
    );
    assert_eq!(
        serde_json::to_string(&RULES[0].effect).unwrap(),
        r#"{"kind":"mapped","target":["json","string"],"value":"rewritten"}"#
    );
    assert!(rules::all().iter().all(|adapter| {
        adapter.rules.iter().any(|rule| rule.effect.rewrites())
            || !String::from_utf8(Table::of(adapter).to_bytes())
                .unwrap()
                .contains("\"value\"")
    }));
    // Read back as closed data: a mapped effect with the member, which the conflict check reads as carrying.
    let parsed = Table::parse(&table.to_bytes()).unwrap();
    assert_eq!(parsed, table);
    assert!(
        parsed.rules[0].rewrites()
            && parsed.rules[0].value == Some(RuleValue::Rewritten)
            && matches!(parsed.rules[0].effect, TableEffect::Mapped { .. })
            && !parsed.rules[1].rewrites()
    );
    assert_eq!(
        parsed.observed(
            "typed_values",
            &["json", "string"],
            Some(&["json", "string"])
        ),
        Some(0)
    );
    let mut twice = parsed.clone();
    twice.rules.push(TableRule {
        when: "again".to_owned(),
        value: None,
        ..parsed.rules[0].clone()
    });
    assert_eq!(
        twice
            .conflicts()
            .iter()
            .map(|conflict| (conflict.code, conflict.rules.clone()))
            .collect::<Vec<_>>(),
        [("duplicate_carried", vec![0, 4])]
    );
    // The contract takes the member on a mapped effect and nowhere else; so does the native reader.
    let schema: Value = serde_json::from_slice(rules::SCHEMA_BYTES).unwrap();
    check::conforms(&schema, &serde_json::from_slice(&table.to_bytes()).unwrap()).unwrap();
    for effect in [
        json!({"kind":"excluded","value":"rewritten"}),
        json!({"kind":"mapped","target":["json","string"],"value":"kept"}),
        json!({"kind":"refused","code":"x","value":"rewritten"}),
    ] {
        let broken = json!({"format":"regen.adapter-rules/2","id":"x","source":"a","target":"b","rules":[{"universe":"typed_values","source":null,"when":"","effect":effect}]});
        assert!(
            check::conforms(&schema, &broken).is_err()
                && Table::parse(&serde_json::to_vec(&broken).unwrap()).is_err(),
            "{broken}"
        );
    }
    // A measurement labels and counts it as a carried rule: the same label and effect as the rule without the member.
    let mut carrying = parsed.clone();
    carrying.rules[0].value = None;
    let fired = [1, 0, 0, 0];
    let row = |table: &Table| {
        measure::adapter_entry(table, None, None, &fired, &fired, &["rule_table"])
            .0
            .rules
            .remove(0)
    };
    let (rewriting, plain) = (row(&parsed), row(&carrying));
    assert_eq!(
        (
            rewriting.effect.as_str(),
            &rewriting.label,
            &rewriting.target
        ),
        ("mapped", &plain.label, &plain.target)
    );
    let (metrics, _) = measure::table_metrics(&parsed, None, None);
    let carried = metrics
        .iter()
        .find(|metric| metric.id == "table.rules")
        .unwrap()
        .parts
        .iter()
        .find(|part| part.key == "carried")
        .unwrap()
        .value;
    assert_eq!(carried, Some(2));
}
