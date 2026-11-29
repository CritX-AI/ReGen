// SPDX-License-Identifier: Apache-2.0
//! Compare-only evidence about preselected input pairs, never F output provenance.
use crate::{
    assurance::{
        compact::{UnitOwnerMatch, decode_units},
        metadata::UnitStorage,
        validate_units,
    },
    control::{Schemas, number, protocol, text},
};
use regen_core::{ArtifactStorage, Error, InvocationContext, Result, contracts::*};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Units = [(ArtifactStorage, Vec<UnitStorage>)];
type Index<'a> = BTreeMap<&'a str, (&'a ArtifactStorage, &'a UnitStorage)>;

pub(super) fn validate(
    context: &InvocationContext<'_>,
    report: &Value,
    limits: &Limits,
    schemas: &Schemas,
    validate_span: impl Fn(&Value) -> Result<()>,
) -> Result<()> {
    let inputs = context.invocation.inputs;
    let originals = inputs
        .iter()
        .take_while(|a| a.role.0 == "mapping-original")
        .count();
    let outputs = inputs[originals..]
        .iter()
        .take_while(|a| a.role.0 == "mapping-output")
        .count();
    let data = originals + outputs;
    if originals == 0
        || inputs.len()
            != data
                .checked_mul(2)
                .and_then(|n| n.checked_add(3))
                .ok_or_else(|| Error::limit("mapping context count"))?
    {
        return Err(protocol("checked mapping input group/cardinality"));
    }
    for index in 0..data {
        let (prefix, local) = if index < originals {
            ("mapping-source-units", index)
        } else {
            ("mapping-output-units", index - originals)
        };
        if inputs[data + index].role.0 != prefix
            || !inputs[data + index]
                .id
                .0
                .strip_prefix(prefix)
                .and_then(|id| id.strip_prefix('-'))
                .is_some_and(|id| {
                    id.parse::<usize>().ok() == Some(local)
                        && id.len()
                            == if local == 0 {
                                1
                            } else {
                                local.ilog10() as usize + 1
                            }
                })
        {
            return Err(protocol("checked mapping ledger group/order"));
        }
    }
    for (index, role) in [
        "mapping-dispositions",
        "mapping-provenance",
        "mapping-manifest",
    ]
    .iter()
    .enumerate()
    {
        if inputs[2 * data + index].role.0 != *role || inputs[2 * data + index].id.0 != *role {
            return Err(protocol("checked mapping auxiliary group/order"));
        }
    }
    if inputs.iter().map(|a| a.id.0).collect::<BTreeSet<_>>().len() != inputs.len() {
        return Err(protocol("checked mapping input IDs collide"));
    }
    let mut ledgers = Vec::with_capacity(data);
    let mut metadata_memory = 0u64;
    let mut unit_count = 0u64;
    for index in 0..data {
        crate::check_cancel(context.cancellation)?;
        let artifact = ArtifactStorage::from_view(inputs[index])?;
        let input = inputs[data + index];
        let maximum = limits.report_bytes.min(limits.memory_bytes / 8);
        if input.bytes > maximum
            || metadata_memory.saturating_add(input.bytes) > limits.memory_bytes / 2
        {
            return Err(Error::limit("aggregate contextual ledger storage"));
        }
        let bytes = crate::read(context.reader, input, maximum)?;
        let mut admission = *limits;
        admission.control_bytes = limits.report_bytes;
        // Leave the already retained independent ledgers outside this decoder's
        // half-memory working region; no physical input/profile limit is raised.
        admission.memory_bytes = limits
            .memory_bytes
            .saturating_sub(metadata_memory.saturating_mul(2));
        let decoded = decode_units(
            &bytes,
            &[&artifact],
            UnitOwnerMatch::MappingAlias,
            &admission,
            schemas,
            context.cancellation,
        )?;
        drop(bytes);
        metadata_memory = metadata_memory
            .checked_add(decoded.memory_bytes)
            .filter(|bytes| *bytes <= limits.memory_bytes / 2)
            .ok_or_else(|| Error::limit("aggregate contextual ledger storage"))?;
        let units = decoded.units;
        unit_count = unit_count
            .checked_add(units.len() as u64)
            .ok_or_else(|| Error::limit("mapping unit count"))?;
        if unit_count > limits.units {
            return Err(Error::limit("aggregate contextual ledger units"));
        }
        let universes: Vec<_> = units
            .iter()
            .map(|u| u.universe)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        validate_units(&units, &[&artifact], &universes, limits)?;
        ledgers.push((artifact, units));
    }
    let (source, target) = ledgers.split_at(originals);
    let source_index = index(source)?;
    let target_index = index(target)?;
    let mut pairs = BTreeSet::new();
    for edge in report["edges"]
        .as_array()
        .ok_or_else(|| protocol("checked mapping edges"))?
    {
        crate::check_cancel(context.cancellation)?;
        let sources = edge["sources"]
            .as_array()
            .ok_or_else(|| protocol("checked mapping sources"))?;
        if sources.len() != 1
            || !matches!(edge["relation"].as_str(), Some("copy" | "normalization"))
        {
            return Err(protocol(
                "checked mapping must name one selected input pair",
            ));
        }
        let a = endpoint(&sources[0], source, &source_index, &validate_span)?;
        let b = endpoint(&edge["output"], target, &target_index, &validate_span)?;
        if let (Some(a), Some(b)) = (a, b)
            && (a.universe != b.universe || !pairs.insert((a.id.as_str(), b.id.as_str())))
        {
            return Err(protocol("checked mapping universe or duplicate pair"));
        }
    }
    Ok(())
}
fn index(ledgers: &Units) -> Result<Index<'_>> {
    let mut index = BTreeMap::new();
    for (artifact, units) in ledgers {
        for unit in units {
            if index.insert(unit.id.as_str(), (artifact, unit)).is_some() {
                return Err(protocol("duplicate contextual ledger unit identity"));
            }
        }
    }
    Ok(index)
}
fn endpoint<'a>(
    location: &Value,
    ledgers: &'a Units,
    index: &Index<'a>,
    validate_span: &impl Fn(&Value) -> Result<()>,
) -> Result<Option<&'a UnitStorage>> {
    let known = location["kind"] == "known";
    let span = &location["selector"]["span"];
    let id = if known {
        text(span, "artifact_id")?
    } else {
        text(location, "artifact_id")?
    };
    let artifact = &ledgers
        .iter()
        .find(|(a, _)| a.id() == id)
        .ok_or_else(|| {
            protocol("checked mapping endpoint is outside its selected source/target group")
        })?
        .0;
    if !known {
        return Ok(None);
    }
    if span["sha256"] != artifact.digest()
        || number(span, "start")? > number(span, "end")?
        || number(span, "end")? > artifact.len()
    {
        return Err(protocol("checked mapping endpoint byte binding/range"));
    }
    validate_span(span)?;
    let value = &location["unit"];
    if value.is_null() {
        return Ok(None);
    }
    let (owner, unit) = index
        .get(text(value, "id")?)
        .ok_or_else(|| protocol("unknown contextual ledger unit"))?;
    if owner.id() != artifact.id() || !unit.matches_json(value) {
        return Err(protocol(
            "rebound contextual unit identity/universe/version/ownership",
        ));
    }
    if let Some(owned) = &unit.span {
        if !owned.matches_json(span) {
            return Err(protocol(
                "checked mapping selector differs from exact owned unit range",
            ));
        }
    } else if number(span, "start")? != 0 || number(span, "end")? != artifact.len() {
        return Err(protocol(
            "nullable unit requires its real full contextual artifact range, not an invented owned location",
        ));
    }
    Ok(Some(unit))
}
