// SPDX-License-Identifier: Apache-2.0
//! Each embedded declaration must identify the contract its producer uses.

use crate::{self as formats, measure, measure::elements, model, records, rules};
use regen_core::{self as core, CommonContract, compact};
use serde_json::Value;

fn schema(bytes: &[u8], id: &str) -> serde_json::Result<Value> {
    let contract: Value = serde_json::from_slice(bytes)?;
    assert_eq!(contract.get("$id").and_then(Value::as_str), Some(id));
    Ok(contract)
}

fn document(bytes: &[u8], id: &str, format: &str) -> serde_json::Result<()> {
    let contract = schema(bytes, id)?;
    assert_eq!(
        contract
            .pointer("/properties/format/const")
            .and_then(Value::as_str),
        Some(format),
        "{id}"
    );
    Ok(())
}

#[test]
fn embedded_schema_versions_match_their_producers() -> serde_json::Result<()> {
    schema(core::COMMON_SCHEMA_BYTES, CommonContract::V1.id())?;
    schema(core::COMMON_SCHEMA_V2_BYTES, CommonContract::V2.id())?;
    schema(formats::CONFIG_SCHEMA_BYTES, "urn:regen:formats:config:1")?;
    schema(formats::RESULT_SCHEMA_BYTES, "urn:regen:formats:results:1")?;
    schema(
        records::COMPACT_RESULT_SCHEMA_BYTES,
        records::COMPACT_RESULT_SCHEMA_ID,
    )?;
    document(
        core::EMPTY_INVENTORIES_SCHEMA_BYTES,
        "urn:regen:source:empty-inventories:1",
        "regen.empty-source-inventories/1",
    )?;
    document(
        formats::CONVERSION_SCHEMA_BYTES,
        "urn:regen:formats:conversion:1",
        "regen.format-conversion/1",
    )?;
    document(
        formats::SQL_CONVERSION_SCHEMA_BYTES,
        "urn:regen:formats:sql-conversion:1",
        "regen.format-conversion/1",
    )?;
    document(
        formats::LOSS_SCHEMA_BYTES,
        "urn:regen:formats:loss:1",
        "regen.format-loss/1",
    )?;
    document(
        rules::SCHEMA_BYTES,
        "urn:regen:formats:adapter-rules:2",
        rules::FORMAT,
    )?;
    document(
        model::SCHEMA_BYTES,
        "urn:regen:formats:format-model:2",
        model::FORMAT,
    )?;
    document(
        measure::CASES_SCHEMA_BYTES,
        "urn:regen:formats:measure-cases:2",
        measure::CASES_FORMAT,
    )?;
    document(
        elements::SCHEMA_BYTES,
        "urn:regen:formats:element-list:1",
        elements::FORMAT,
    )?;
    document(
        elements::RULE_TRACE_SCHEMA_BYTES,
        "urn:regen:formats:rule-trace:2",
        elements::RULE_TRACE_FORMAT,
    )?;
    for (bytes, id, format) in [
        (
            core::COMPACT_SOURCE_UNITS_SCHEMA_BYTES,
            "urn:regen:compact-source-units:2",
            compact::UNITS_FORMAT,
        ),
        (
            core::COMPACT_DISPOSITIONS_SCHEMA_BYTES,
            "urn:regen:compact-dispositions:2",
            compact::DISPOSITIONS_FORMAT,
        ),
        (
            core::COMPACT_PROVENANCE_SCHEMA_BYTES,
            "urn:regen:compact-provenance:1",
            compact::PROVENANCE_FORMAT,
        ),
    ] {
        assert_eq!(
            schema(bytes, id)?
                .pointer("/prefixItems/0/const")
                .and_then(Value::as_str),
            Some(format)
        );
    }
    measurement_schemas()
}

fn measurement_schemas() -> serde_json::Result<()> {
    let metrics = schema(
        core::TRANSFORMATION_METRICS_SCHEMA_BYTES,
        "urn:regen:transformation-metrics:1",
    )?;
    let trace = schema(
        core::ELEMENT_TRACE_SCHEMA_BYTES,
        "urn:regen:element-trace:1",
    )?;
    for (contract, format) in [
        (
            metrics.pointer("/$defs/transformation"),
            measure::METRICS_FORMAT,
        ),
        (metrics.pointer("/$defs/set"), measure::METRICS_SET_FORMAT),
        (Some(&trace), measure::TRACE_FORMAT),
    ] {
        assert!(
            contract
                .and_then(|schema| schema.pointer("/properties/format/enum"))
                .and_then(Value::as_array)
                .is_some_and(|options| options.iter().any(|value| value == format)),
            "{format}"
        );
    }
    Ok(())
}

#[cfg(feature = "requirements")]
#[test]
fn requirements_resources_have_distinct_contracts() -> serde_json::Result<()> {
    use formats::requirements::{loss, mapping};
    document(
        include_bytes!("../contracts/requirements/requirements-loss.schema.json"),
        "urn:regen:formats:requirements-loss:2",
        loss::FORMAT,
    )?;
    document(
        include_bytes!("../contracts/requirements/records-mapping.schema.json"),
        "urn:regen:formats:reversible-records-mapping:2",
        mapping::RECORDS_FORMAT,
    )?;
    document(
        include_bytes!("../contracts/requirements/table-mapping.schema.json"),
        "urn:regen:formats:records-mapping:2",
        mapping::TABLE_FORMAT,
    )?;
    document(
        include_bytes!("../contracts/requirements/requirements-mapping.schema.json"),
        "urn:regen:formats:requirements-mapping:1",
        mapping::FORMAT,
    )?;
    let limits = regen_core::contracts::Limits::bounded();
    let mapping = |version, minted: &str| {
        format!(
            r#"{{"format":"regen.records-mapping/{version}","sets":[{{"records":"","id":"id","type":"req"}}]{minted}}}"#
        )
    };
    assert!(mapping::Records::parse(mapping(1, "").as_bytes(), &limits).is_ok());
    assert!(mapping::Records::parse(mapping(2, r#","minted":{}"#).as_bytes(), &limits).is_ok());
    assert!(mapping::Records::parse(mapping(2, "").as_bytes(), &limits).is_err());
    Ok(())
}
