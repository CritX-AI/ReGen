// SPDX-License-Identifier: Apache-2.0
use super::{NamedSchema, Schemas, parse, protocol};
use regen_core::{
    BindingStorage, CommonContract, Result,
    capacity::SiteCapacity,
    contracts::{Disposition, Limits},
    sha256,
};
use serde::Deserialize;
use serde_json::{Value, json};

// Captured unmodified from `regen site --root tiny --config site.json --output public
// --capacity bounded --json` with the ReGen 2.0.0 release and a one-page fixture.
const RETAINED: &[u8] = include_bytes!("fixtures/site-2.0.0-receipt.json");
const CONFIG_SCHEMA: &[u8] = include_bytes!("fixtures/site.schema.json");
const INVENTORY_SCHEMA: &[u8] = include_bytes!("fixtures/site-static-inventory.schema.json");
const RENDER_SCHEMA: &[u8] = include_bytes!("fixtures/results.schema.json");
const SITE_RESULTS_SCHEMA: &[u8] = include_bytes!("fixtures/site-results.schema.json");

fn field<'a>(value: &'a Value, pointer: &str) -> Result<&'a Value> {
    value
        .pointer(pointer)
        .ok_or_else(|| protocol(format!("retained fixture missing {pointer}")))
}

fn string<'a>(value: &'a Value, pointer: &str) -> Result<&'a str> {
    field(value, pointer)?
        .as_str()
        .ok_or_else(|| protocol(format!("retained fixture requires a string at {pointer}")))
}

fn resources(receipt: &Value) -> Result<impl Iterator<Item = &Value>> {
    Ok(field(receipt, "/plan/nodes/0/resources/resources")?
        .as_array()
        .ok_or_else(|| protocol("retained resource array"))?
        .iter()
        .filter(|entry| entry.get("kind").is_some_and(|kind| kind == "schema")))
}

fn schema_binding(receipt: &Value, id: &str) -> Result<BindingStorage> {
    let profile = resources(receipt)?
        .filter_map(|entry| entry.pointer("/artifact/profile"))
        .find(|profile| profile.get("id").is_some_and(|value| value == id))
        .ok_or_else(|| protocol(format!("retained receipt did not bind schema {id}")))?;
    BindingStorage::deserialize(profile).map_err(|error| protocol(error.to_string()))
}

fn retained_schema(receipt: &Value, bytes: &[u8], limits: &Limits) -> Result<NamedSchema> {
    let value = parse(bytes, limits)?;
    let id = string(&value, "/$id")?.to_owned();
    assert_eq!(
        schema_binding(receipt, &id)?.digest(),
        sha256(bytes),
        "{id}"
    );
    Ok(NamedSchema { id, value })
}

#[test]
fn validates_a_retained_2_0_site_receipt_against_its_contract() -> Result<()> {
    let limits = Limits::bounded();
    let mut receipt = parse(RETAINED, &limits)?;
    let binding = schema_binding(&receipt, CommonContract::V1.id())?;
    let contract = binding.with_view(CommonContract::from_binding)?;
    assert_eq!(contract, CommonContract::V1);
    let generation = field(&receipt, "/site/generation")?;
    let capacity = SiteCapacity::from_id(string(generation, "/capacity")?)?;
    assert_eq!(capacity, SiteCapacity::BoundedV1);
    let selected_limits =
        serde_json::to_value(capacity.limits()).map_err(|error| protocol(error.to_string()))?;
    assert_eq!(field(generation, "/limits")?, &selected_limits);

    let schemas = Schemas::for_contract(contract)?;
    schemas.check("BuildPlan", field(&receipt, "/plan")?)?;
    schemas.check("OutputInventory", field(&receipt, "/inventory")?)?;
    let dependencies = [
        retained_schema(&receipt, CONFIG_SCHEMA, &limits)?,
        retained_schema(&receipt, INVENTORY_SCHEMA, &limits)?,
        retained_schema(&receipt, RENDER_SCHEMA, &limits)?,
    ];
    let schema = retained_schema(&receipt, SITE_RESULTS_SCHEMA, &limits)?;
    let site = receipt
        .get_mut("site")
        .ok_or_else(|| protocol("retained receipt site"))?;
    assert_eq!(
        string(site, "/configuration/profile/sha256")?,
        sha256(CONFIG_SCHEMA)
    );
    schemas.supplied(&schema.value, site, &dependencies)?;

    let unknown = "future-capacity/3";
    *site
        .pointer_mut("/generation/capacity")
        .ok_or_else(|| protocol("retained site generation capacity"))? = json!(unknown);
    let error = schemas
        .supplied(&schema.value, site, &dependencies)
        .err()
        .ok_or_else(|| protocol("expected refusal of unknown retained site capacity"))?;
    assert_eq!(error.disposition, Disposition::InvalidInput);
    assert_eq!(error.code, "site_capacity");
    assert!(error.message.contains(unknown), "{error}");
    assert!(
        error
            .message
            .contains("read it with a ReGen release that knows it")
    );
    Ok(())
}

#[test]
fn supplied_capacity_like_enum_is_an_ordinary_union_branch() -> Result<()> {
    let schema = br#"{
        "$id": "urn:regen:site:results:4",
        "$defs": {
            "generation": {
                "type": "object",
                "properties": {"capacity": {"enum": ["regen.site-capacity.bounded/1"]}}
            }
        },
        "oneOf": [
            {"enum": ["regen.site-capacity.bounded/1"]},
            {"type": "string", "const": "regen.site-capacity.foreign/9"}
        ]
    }"#;
    crate::validate_report_schema(
        schema,
        br#""regen.site-capacity.foreign/9""#,
        &Limits::bounded(),
    )
}

#[test]
fn versioned_references_select_their_own_cardinality_not_the_callers() -> Result<()> {
    let v1 = Schemas::for_contract(CommonContract::V1)?;
    let v2 = Schemas::for_contract(CommonContract::V2)?;
    let large = serde_json::to_value(SiteCapacity::BoundedV2.limits())
        .map_err(|error| protocol(error.to_string()))?;
    let reference =
        |contract: CommonContract| json!({"$ref": format!("{}#/$defs/Limits", contract.id())});
    v1.supplied(&reference(CommonContract::V2), &large, &[])?;
    assert!(
        v2.supplied(&reference(CommonContract::V1), &large, &[])
            .is_err()
    );

    let unknown = "urn:regen:contract:common:3";
    let error = v2
        .supplied(
            &serde_json::json!({"$ref": format!("{unknown}#/$defs/Limits")}),
            &large,
            &[],
        )
        .err()
        .ok_or_else(|| protocol("expected refusal of unknown common contract"))?;
    assert!(error.message.contains(unknown));
    assert!(
        error
            .message
            .contains("read it with a ReGen release that knows it")
    );
    Ok(())
}
