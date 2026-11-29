// SPDX-License-Identifier: Apache-2.0
//! Writer member names against the supplied upstream archive, without resolving a schema URL.
#![cfg(feature = "sysml-json")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{Context, requirements::view::Format, sysml::Sysml, sysml_json::SysmlJson};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
fn wire_kind(property: &Value) -> Option<String> {
    if let Some(choices) = property.get("oneOf")?.as_array() {
        let [kind, null] = choices.as_slice() else {
            return None;
        };
        if null.get("type")?.as_str()? != "null" {
            return None;
        }
        return Some(format!("{}?", primitive(kind)?));
    }
    None
}
fn primitive(property: &Value) -> Option<&str> {
    property
        .get("type")
        .and_then(Value::as_str)
        .or_else(|| property.get("$ref")?.as_str()?.rsplit('/').next())
}
fn matches_property(v: &Value, p: &Value) -> bool {
    if let Some(choices) = p.get("oneOf").and_then(Value::as_array) {
        return choices.iter().any(|branch| matches_property(v, branch));
    }
    match primitive(p) {
        Some("array") => v.as_array().is_some_and(|a| {
            p.get("items")
                .is_some_and(|ty| a.iter().all(|v| matches_property(v, ty)))
        }),
        Some("string") => v.is_string() && p.get("const").is_none_or(|c| c == v),
        Some("boolean") => v.is_boolean(),
        Some("number") => v.is_number(),
        Some("integer") => v.is_i64() || v.is_u64(),
        Some("null") => v.is_null(),
        Some("Identified") => v
            .as_object()
            .is_some_and(|o| o.len() == 1 && o.get("@id").is_some_and(Value::is_string)),
        Some("FeatureDirectionKind") => matches!(v.as_str(), Some("in" | "out" | "inout")),
        Some("VisibilityKind") => matches!(v.as_str(), Some("public" | "private" | "protected")),
        Some("PortionKind") => matches!(v.as_str(), Some("timeslice" | "snapshot")),
        Some("RequirementConstraintKind") => {
            matches!(v.as_str(), Some("assumption" | "requirement"))
        }
        _ => false,
    }
}
fn check_field_table(
    class: &str,
    props: &serde_json::Map<String, Value>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut table = std::collections::BTreeMap::new();
    for row in include_str!("../src/sysml_json/members.tsv").lines() {
        let mut fields = row.split('\t');
        let classes = fields.next().ok_or("no metaclasses")?;
        let ty = fields.next().ok_or("no kind")?;
        let names = fields.next().ok_or("no members")?;
        if classes.split_whitespace().any(|c| c == class) {
            for key in names.split_whitespace() {
                assert!(
                    table.insert(key, ty).is_none(),
                    "{class}.{key}: repeated member"
                );
            }
        }
    }
    for (key, prop) in props {
        if matches!(key.as_str(), "@type" | "@id") {
            continue;
        }
        let kind = wire_kind(prop)
            .or_else(|| primitive(prop).map(str::to_owned))
            .ok_or("unknown schema kind")?;
        assert_eq!(
            table.remove(key.as_str()),
            Some(kind.as_str()),
            "{class}.{key}"
        );
    }
    assert!(
        table.is_empty(),
        "{class}: members absent from schema: {table:?}"
    );
    Ok(())
}
#[test]
#[ignore = "requires the pinned Systems Modeling API schemas under REGEN_UPSTREAM_DIR"]
fn written_members_are_required_by_the_metaclass() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::var_os("REGEN_UPSTREAM_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
            PathBuf::from,
        )
        .join("sysml-api/conf/json/schema/metamodel");
    let source = include_bytes!(
        "../../../examples/transformations/inputs/requirements/sysml-json/relationships.sysml"
    );
    let c = Context::default();
    let l = Limits::bounded();
    let view = Sysml::to_view(source, &c, &l, &NeverCancel)?;
    let bytes = SysmlJson::from_view(&view, &c, &l, &NeverCancel)?;
    let graph: Vec<Value> = serde_json::from_slice(&bytes)?;
    let mut by_class = std::collections::BTreeMap::<_, Vec<_>>::new();
    for e in &graph {
        by_class
            .entry(
                e.get("@type")
                    .and_then(Value::as_str)
                    .ok_or("missing @type")?,
            )
            .or_default()
            .push(e);
    }
    for (&class, elements) in &by_class {
        let schema: Value = serde_json::from_slice(&fs::read(root.join(format!("{class}.json")))?)?;
        let branch = schema.pointer("/anyOf/0").unwrap_or(&schema);
        let props = branch
            .get("properties")
            .and_then(Value::as_object)
            .ok_or("missing properties")?;
        let required: BTreeSet<_> = branch
            .get("required")
            .and_then(Value::as_array)
            .ok_or("missing required")?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        check_field_table(class, props)?;
        for e in elements {
            let actual: BTreeSet<_> = e
                .as_object()
                .ok_or("element is not an object")?
                .keys()
                .map(String::as_str)
                .collect();
            assert!(
                required.is_subset(&actual),
                "{class}: missing required member"
            );
            for k in actual {
                let p = props.get(k).ok_or("writer supplies an undeclared member")?;
                assert!(
                    e.get(k).is_some_and(|v| matches_property(v, p)),
                    "{class}.{k}: wrong value kind"
                );
            }
        }
    }
    let manifest: Value =
        serde_json::from_slice(include_bytes!("upstream-requirements/sysml-api/cases.json"))?;
    let expected: BTreeSet<_> = manifest
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("missing schema cases")?
        .iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str))
        .collect();
    assert_eq!(
        by_class.keys().copied().collect::<BTreeSet<_>>(),
        expected,
        "each pinned metaclass must have a writer witness"
    );
    Ok(())
}
