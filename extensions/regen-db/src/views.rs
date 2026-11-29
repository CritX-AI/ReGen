// SPDX-License-Identifier: Apache-2.0
//! Conversions use the shared frozen borrowed Db* declarations. The internal
//! exact-integer tree is validated storage, not a parallel borrowed facade.
use crate::{Budget, Result, cell, invalid, json::Json, limit, schema::Schema};
use regen_core::{BoundedBytes, contracts::*};
use std::{
    io::{self, Write},
    slice,
};
fn record_bytes(
    value: &impl serde::Serialize,
    budget: &Budget<'_>,
    maximum: u64,
) -> Result<Vec<u8>> {
    let maximum = maximum.min(budget.working_bytes()? / 2);
    let mut bytes = BoundedBytes::new(maximum);
    serde_json::to_writer(&mut bytes, value).map_err(|_| limit())?;
    Ok(bytes.into_bytes())
}
fn record(value: &impl serde::Serialize, budget: &Budget<'_>, maximum: u64) -> Result<Json> {
    crate::json::parse(&record_bytes(value, budget, maximum)?, budget, false)
}
pub fn schema(value: &DbSchema<'_>, budget: &Budget<'_>) -> Result<Schema> {
    Schema::admit(
        record(value, budget, budget.limits.schema_bytes)?,
        budget,
        false,
    )
}
/// Owns the exact shared snapshot wire record; byte/reference closure is checked
/// separately by codec::verify_package, never asserted by serialization alone.
pub fn snapshot(value: &DbSnapshot<'_>, budget: &Budget<'_>) -> Result<Json> {
    let value = record(value, budget, budget.limits.control_bytes)?;
    value.fields(&[
        "format",
        "profile",
        "layout",
        "codec_policy",
        "schema",
        "tables",
        "logical_digest",
        "omissions",
        "capture_receipt",
    ])?;
    Ok(value)
}
pub fn row(
    value: &DbRow<'_>,
    table: &Json,
    profile: &str,
    budget: &Budget<'_>,
) -> Result<(Vec<u8>, cell::Losses)> {
    if value.0.len() as u64 > budget.limits.columns {
        return Err(limit());
    }
    for cell in value.0 {
        if let DbCell::V13(jsonb) = cell {
            borrowed_depth(jsonb.v, budget)?;
        }
    }
    let maximum = budget
        .limits
        .encoded_row_bytes
        .min(budget.working_bytes()? / 2);
    let mut bytes = BoundedBytes::new(maximum);
    write_row(&mut bytes, value).map_err(|_| limit())?;
    let mut value = crate::json::parse_row(&bytes.into_bytes(), budget, false)?;
    let losses = cell::row(&mut value, table, profile, budget, false)?;
    Ok((
        value.canonical_row_bounded(budget, budget.limits.encoded_row_bytes)?,
        losses,
    ))
}
enum Children<'a> {
    Array(slice::Iter<'a, &'a JsonbNode<'a>>),
    Object(slice::Iter<'a, &'a JsonbEntry<'a>>),
}
impl<'a> Children<'a> {
    fn of(node: &'a JsonbNode<'a>) -> Option<Self> {
        match node {
            JsonbNode::V4(array) => Some(Self::Array(array.value.iter())),
            JsonbNode::V5(object) => Some(Self::Object(object.value.iter())),
            _ => None,
        }
    }

    fn next(&mut self) -> Option<(Option<&'a str>, &'a JsonbNode<'a>)> {
        match self {
            Self::Array(iter) => iter.next().map(|&node| (None, node)),
            Self::Object(iter) => iter.next().map(|entry| (Some(entry.key), entry.value)),
        }
    }
}
fn borrowed_depth<'a>(mut node: &'a JsonbNode<'a>, budget: &Budget<'_>) -> Result<()> {
    let maximum = budget.limits.depth.min(DB_JSONB_DEPTH_LIMIT as u64);
    let mut stack = Vec::new();
    stack
        .try_reserve_exact(maximum as usize + 1)
        .map_err(|_| limit())?;
    loop {
        budget.check()?;
        if stack.len() as u64 > maximum {
            return Err(limit());
        }
        if let Some(children) = Children::of(node) {
            stack.push(children);
        }
        node = loop {
            let Some(children) = stack.last_mut() else {
                return Ok(());
            };
            if let Some((_, child)) = children.next() {
                break child;
            }
            stack.pop();
        };
    }
}

fn write_row(bytes: &mut BoundedBytes, value: &DbRow<'_>) -> io::Result<()> {
    bytes.write_all(b"[")?;
    for (i, cell) in value.0.iter().enumerate() {
        if i != 0 {
            bytes.write_all(b",")?;
        }
        if let DbCell::V13(jsonb) = cell {
            bytes.write_all(br#"{"t":"jsonb","v":"#)?;
            write_jsonb(bytes, jsonb.v)?;
            bytes.write_all(b"}")?;
        } else {
            serde_json::to_writer(&mut *bytes, cell)?;
        }
    }
    bytes.write_all(b"]")
}

// Only the recursive wrappers are written here; Serde still spells all leaf
// values and keys. These tokens match the shared record field order.
fn write_jsonb<'a>(bytes: &mut BoundedBytes, mut node: &'a JsonbNode<'a>) -> io::Result<()> {
    let mut stack = Vec::new();
    loop {
        let mut after_child = if let Some(children) = Children::of(node) {
            bytes.write_all(match children {
                Children::Array(_) => br#"{"kind":"array","value":["#,
                Children::Object(_) => br#"{"kind":"object","value":["#,
            })?;
            stack.push(children);
            false
        } else {
            serde_json::to_writer(&mut *bytes, node)?;
            true
        };
        node = loop {
            let Some(children) = stack.last_mut() else {
                return Ok(());
            };
            if after_child && matches!(children, Children::Object(_)) {
                bytes.write_all(b"}")?;
            }
            if let Some((key, child)) = children.next() {
                if after_child {
                    bytes.write_all(b",")?;
                }
                if let Some(key) = key {
                    bytes.write_all(br#"{"key":"#)?;
                    serde_json::to_writer(&mut *bytes, key)?;
                    bytes.write_all(br#","value":"#)?;
                }
                break child;
            }
            bytes.write_all(b"]}")?;
            stack.pop();
            after_child = true;
        };
    }
}
/// Lends a complete exact shared DbRow, including arbitrary bounded JSONB trees.
/// The callback cannot retain borrowed views; exact type admission precedes it.
pub fn with_row(
    value: &Json,
    table: &Json,
    profile: &str,
    budget: &Budget<'_>,
    consume: impl FnMut(&DbRow<'_>) -> Result<()>,
) -> Result<()> {
    cell::validate_row(value, table, profile, budget)?;
    with_admitted_row(value, budget, consume)
}
pub(crate) fn with_admitted_row(
    value: &Json,
    budget: &Budget<'_>,
    mut consume: impl FnMut(&DbRow<'_>) -> Result<()>,
) -> Result<()> {
    let cells = value.as_array()?;
    if cells.len() as u64 > budget.limits.columns {
        return Err(limit());
    }
    if value
        .memory_bytes()
        .checked_add(value.node_count().checked_mul(512).ok_or_else(limit)?)
        .is_none_or(|n| n > budget.working_bytes().unwrap_or(0))
    {
        return Err(limit());
    }
    let mut jsonb_count = 0usize;
    for cell in cells {
        if cell.get("t")?.as_str()? == "jsonb" {
            jsonb_count = jsonb_count.checked_add(1).ok_or_else(limit)?;
        }
    }
    let mut jsonb_values = Vec::new();
    jsonb_values
        .try_reserve_exact(jsonb_count)
        .map_err(|_| limit())?;
    for cell in cells {
        if cell.get("t")?.as_str()? == "jsonb" {
            jsonb_values.push(cell.get("v")?);
        }
    }
    with_jsonbs(&jsonb_values, |jsonbs| {
        let mut storage = CellLayer::default();
        let refs = build_cells(cells, jsonbs, &mut storage)?;
        consume(&DbRow(refs))
    })
}
enum CellNode<'a> {
    Null(DbNull),
    Bool(DbBool<'a>),
    Int(DbInt<'a>),
    Decimal(DbDecimal<'a>),
    Float32(DbFloat32<'a>),
    Float64(DbFloat64<'a>),
    Text(DbText<'a>),
    Bytes(DbBytes<'a>),
    Uuid(DbUuid<'a>),
    Date(DbDate<'a>),
    Timestamp(DbTimestamp<'a>),
    Instant(DbInstant<'a>),
    Json(DbJson<'a>),
    Jsonb(DbJsonb<'a>),
}

impl CellNode<'_> {
    fn view(&self) -> DbCell<'_> {
        match self {
            Self::Null(value) => DbCell::V0(value),
            Self::Bool(value) => DbCell::V1(value),
            Self::Int(value) => DbCell::V2(value),
            Self::Decimal(value) => DbCell::V3(value),
            Self::Float32(value) => DbCell::V4(value),
            Self::Float64(value) => DbCell::V5(value),
            Self::Text(value) => DbCell::V6(value),
            Self::Bytes(value) => DbCell::V7(value),
            Self::Uuid(value) => DbCell::V8(value),
            Self::Date(value) => DbCell::V9(value),
            Self::Timestamp(value) => DbCell::V10(value),
            Self::Instant(value) => DbCell::V11(value),
            Self::Json(value) => DbCell::V12(value),
            Self::Jsonb(value) => DbCell::V13(value),
        }
    }
}

#[derive(Default)]
struct CellLayer<'a> {
    booleans: Vec<Bool>,
    coefficients: Vec<DecimalInteger<'a>>,
    owned: Vec<CellNode<'a>>,
    views: Vec<DbCell<'a>>,
    refs: Vec<&'a DbCell<'a>>,
}

fn build_cells<'a>(
    values: &'a [Json],
    jsonbs: &'a [&'a JsonbNode<'a>],
    slot: &'a mut CellLayer<'a>,
) -> Result<&'a [&'a DbCell<'a>]> {
    let mut boolean_count = 0usize;
    let mut coefficient_count = 0usize;
    for value in values {
        match value.get("t")?.as_str()? {
            "bool" => boolean_count = boolean_count.checked_add(1).ok_or_else(limit)?,
            "decimal" => {
                coefficient_count = coefficient_count.checked_add(1).ok_or_else(limit)?;
            }
            _ => {}
        }
    }
    slot.booleans
        .try_reserve_exact(boolean_count)
        .map_err(|_| limit())?;
    slot.coefficients
        .try_reserve_exact(coefficient_count)
        .map_err(|_| limit())?;
    slot.owned
        .try_reserve_exact(values.len())
        .map_err(|_| limit())?;
    slot.views
        .try_reserve_exact(values.len())
        .map_err(|_| limit())?;
    slot.refs
        .try_reserve_exact(values.len())
        .map_err(|_| limit())?;
    for value in values {
        match value.get("t")?.as_str()? {
            "bool" => slot.booleans.push(Bool(value.get("v")?.as_bool()?)),
            "decimal" => slot
                .coefficients
                .push(DecimalInteger(value.get("c")?.as_str()?)),
            _ => {}
        }
    }

    let mut boolean = 0usize;
    let mut coefficient = 0usize;
    let mut jsonb = 0usize;
    for value in values {
        slot.owned.push(match value.get("t")?.as_str()? {
            "null" => CellNode::Null(DbNull { t: DbNullT }),
            "bool" => {
                let backing = slot.booleans.get(boolean).ok_or_else(limit)?;
                boolean += 1;
                CellNode::Bool(DbBool {
                    t: DbBoolT,
                    v: backing,
                })
            }
            "int" => CellNode::Int(DbInt {
                t: DbIntT,
                v: value.get("v")?.as_str()?,
            }),
            "decimal" => {
                let backing = slot.coefficients.get(coefficient).ok_or_else(limit)?;
                coefficient += 1;
                CellNode::Decimal(DbDecimal {
                    t: DbDecimalT,
                    c: backing,
                    e: value.get("e")?.as_i64()?,
                })
            }
            "float" if value.get("width")?.as_i64()? == 32 => CellNode::Float32(DbFloat32 {
                t: DbFloat32T,
                width: DbFloat32Width,
                bits: value.get("bits")?.as_str()?,
            }),
            "float" => CellNode::Float64(DbFloat64 {
                t: DbFloat64T,
                width: DbFloat64Width,
                bits: value.get("bits")?.as_str()?,
            }),
            "text" => CellNode::Text(DbText {
                t: DbTextT,
                v: value.get("v")?.as_str()?,
            }),
            "bytes" => CellNode::Bytes(DbBytes {
                t: DbBytesT,
                v: value.get("v")?.as_str()?,
            }),
            "uuid" => CellNode::Uuid(DbUuid {
                t: DbUuidT,
                v: value.get("v")?.as_str()?,
            }),
            "date" => CellNode::Date(DbDate {
                t: DbDateT,
                days: value.get("days")?.as_str()?,
            }),
            "timestamp" => CellNode::Timestamp(DbTimestamp {
                t: DbTimestampT,
                us: value.get("us")?.as_str()?,
            }),
            "instant" => CellNode::Instant(DbInstant {
                t: DbInstantT,
                us: value.get("us")?.as_str()?,
            }),
            "json" => CellNode::Json(DbJson {
                t: DbJsonT,
                v: value.get("v")?.as_str()?,
            }),
            "jsonb" => {
                let backing = *jsonbs.get(jsonb).ok_or_else(limit)?;
                jsonb += 1;
                CellNode::Jsonb(DbJsonb {
                    t: DbJsonbT,
                    v: backing,
                })
            }
            _ => {
                return Err(invalid(
                    "canonicalization_mismatch",
                    "unvalidated borrowed cell",
                ));
            }
        });
    }
    if boolean != slot.booleans.len()
        || coefficient != slot.coefficients.len()
        || jsonb != jsonbs.len()
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "borrowed row backing closure",
        ));
    }
    slot.views.extend(slot.owned.iter().map(CellNode::view));
    slot.refs.extend(slot.views.iter());
    Ok(&slot.refs)
}

enum Node<'a> {
    Null(JsonbNull),
    Bool(JsonbBool<'a>),
    String(JsonbString<'a>),
    Decimal(JsonbDecimal<'a>),
    Array(JsonbArray<'a>),
    Object(JsonbObject<'a>),
}
impl Node<'_> {
    fn view(&self) -> JsonbNode<'_> {
        match self {
            Self::Null(v) => JsonbNode::V0(v),
            Self::Bool(v) => JsonbNode::V1(v),
            Self::String(v) => JsonbNode::V2(v),
            Self::Decimal(v) => JsonbNode::V3(v),
            Self::Array(v) => JsonbNode::V4(v),
            Self::Object(v) => JsonbNode::V5(v),
        }
    }
}
fn with_jsonbs<R>(
    values: &[&Json],
    consume: impl FnOnce(&[&JsonbNode<'_>]) -> Result<R>,
) -> Result<R> {
    // Discover children in wire order before constructing any borrowed nodes.
    let mut levels = vec![values.to_vec()];
    loop {
        let mut next = Vec::new();
        for node in levels.last().ok_or_else(limit)? {
            match node.get("kind")?.as_str()? {
                "array" => next.extend(node.get("value")?.as_array()?.iter()),
                "object" => {
                    for entry in node.get("value")?.as_array()? {
                        next.push(entry.get("value")?);
                    }
                }
                _ => {}
            }
        }
        if next.is_empty() {
            break;
        }
        if levels.len() > DB_JSONB_DEPTH_LIMIT {
            return Err(limit());
        }
        levels.push(next);
    }
    let mut storage = Vec::with_capacity(levels.len());
    storage.resize_with(levels.len(), Layer::default);
    let mut children: &[&JsonbNode<'_>] = &[];
    // Slots are disjoint and cannot move after a layer lends its contents.
    for (values, slot) in levels.iter().zip(storage.iter_mut()).rev() {
        children = build(values, children, slot)?;
    }
    consume(children)
}

#[derive(Default)]
struct Layer<'a> {
    booleans: Vec<Bool>,
    coefficients: Vec<DecimalInteger<'a>>,
    decimals: Vec<JsonbDecimalValue<'a>>,
    objects: Vec<Vec<JsonbEntry<'a>>>,
    object_refs: Vec<Vec<&'a JsonbEntry<'a>>>,
    owned: Vec<Node<'a>>,
    views: Vec<JsonbNode<'a>>,
    refs: Vec<&'a JsonbNode<'a>>,
}
fn build<'a>(
    values: &[&'a Json],
    children: &'a [&'a JsonbNode<'a>],
    slot: &'a mut Layer<'a>,
) -> Result<&'a [&'a JsonbNode<'a>]> {
    let Layer {
        booleans,
        coefficients,
        decimals,
        objects,
        object_refs,
        owned,
        views,
        refs,
    } = slot;
    for value in values {
        let kind = value.get("kind")?.as_str()?;
        booleans.push(Bool(if kind == "bool" {
            value.get("value")?.as_bool()?
        } else {
            false
        }));
        coefficients.push(DecimalInteger(if kind == "decimal" {
            value.get("value")?.get("c")?.as_str()?
        } else {
            "0"
        }));
    }
    for (i, value) in values.iter().enumerate() {
        decimals.push(JsonbDecimalValue {
            c: &coefficients[i],
            e: if value.get("kind")?.as_str()? == "decimal" {
                value.get("value")?.get("e")?.as_i64()?
            } else {
                0
            },
        });
    }
    let mut ranges = Vec::new();
    let mut at = 0usize;
    for value in values {
        let kind = value.get("kind")?.as_str()?;
        let count = if matches!(kind, "array" | "object") {
            value.get("value")?.as_array()?.len()
        } else {
            0
        };
        let end = at.checked_add(count).ok_or_else(limit)?;
        let selected = children.get(at..end).ok_or_else(limit)?;
        ranges.push(selected);
        let mut entries = Vec::new();
        if kind == "object" {
            for (entry, child) in value.get("value")?.as_array()?.iter().zip(selected) {
                entries.push(JsonbEntry {
                    key: entry.get("key")?.as_str()?,
                    value: child,
                });
            }
        }
        objects.push(entries);
        at = end;
    }
    if at != children.len() {
        return Err(invalid(
            "canonicalization_mismatch",
            "borrowed JSONB child closure",
        ));
    }
    *object_refs = objects
        .iter()
        .map(|o| o.iter().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    for (i, value) in values.iter().enumerate() {
        owned.push(match value.get("kind")?.as_str()? {
            "null" => Node::Null(JsonbNull {
                kind: JsonbNullKind,
            }),
            "bool" => Node::Bool(JsonbBool {
                kind: JsonbBoolKind,
                value: &booleans[i],
            }),
            "string" => Node::String(JsonbString {
                kind: JsonbStringKind,
                value: value.get("value")?.as_str()?,
            }),
            "decimal" => Node::Decimal(JsonbDecimal {
                kind: JsonbDecimalKind,
                value: &decimals[i],
            }),
            "array" => Node::Array(JsonbArray {
                kind: JsonbArrayKind,
                value: ranges[i],
            }),
            "object" => Node::Object(JsonbObject {
                kind: JsonbObjectKind,
                value: &object_refs[i],
            }),
            _ => return Err(invalid("canonicalization_mismatch", "borrowed JSONB kind")),
        });
    }
    *views = owned.iter().map(Node::view).collect();
    *refs = views.iter().collect();
    Ok(refs)
}
