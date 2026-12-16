// SPDX-License-Identifier: Apache-2.0
use regen_core::{
    CommonContract,
    contracts::{Disposition, Limits},
};
use serde_json::Value;

#[test]
fn explicit_native_manual_capacity_admits_complete_reports_with_finite_bounds()
-> regen_core::Result<()> {
    let mut selected = Limits::native_documentation();
    selected.validate()?;
    // Callers may select intermediate capacities rather than only named presets.
    selected.memory_bytes = 536_870_912;
    selected.report_bytes = 33_554_432;
    selected.validate()?;
    let fields: [fn(&mut Limits) -> &mut u64; 2] = [
        |limits| &mut limits.memory_bytes,
        |limits| &mut limits.report_bytes,
    ];
    for field in fields {
        let mut over = CommonContract::V2.max_limits();
        *field(&mut over) += 1;
        assert!(matches!(over.validate(), Err(e) if e.disposition == Disposition::LimitExceeded));
        let mut zero = Limits::native_documentation();
        *field(&mut zero) = 0;
        assert!(matches!(zero.validate(), Err(e) if e.disposition == Disposition::LimitExceeded));
    }
    Ok(())
}

#[test]
fn each_named_contract_uses_its_shipped_hard_limits() -> Result<(), Box<dyn std::error::Error>> {
    for contract in [CommonContract::V1, CommonContract::V2] {
        let schema: Value = serde_json::from_slice(contract.bytes())?;
        assert_eq!(
            schema.get("$id").and_then(Value::as_str),
            Some(contract.id())
        );
        let limits = serde_json::to_value(contract.max_limits())?;
        let fields = limits.as_object().ok_or("limits are not a JSON object")?;
        let properties = schema
            .pointer("/$defs/Limits/properties")
            .and_then(Value::as_object)
            .ok_or("missing limit properties in the shipped schema")?;
        assert_eq!(fields.len(), properties.len());
        for (name, value) in fields {
            assert_eq!(
                Some(value),
                properties
                    .get(name)
                    .and_then(|property| property.get("maximum")),
                "{name}"
            );
        }
    }
    Ok(())
}

#[test]
fn unknown_contracts_name_the_identifier_and_remedy() -> Result<(), Box<dyn std::error::Error>> {
    for rejected in [
        CommonContract::from_id("urn:regen:contract:common:3"),
        CommonContract::from_major(3),
    ] {
        let Err(error) = rejected else {
            return Err("accepted an unknown common contract".into());
        };
        assert!(error.message.contains("urn:regen:contract:common:3"));
        assert!(
            error
                .message
                .contains("read it with a ReGen release that knows it")
        );
    }
    Ok(())
}
