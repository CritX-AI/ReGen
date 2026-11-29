// SPDX-License-Identifier: Apache-2.0
//! DB03 is selected independently of DB02. Equality is determined from typed
//! fields, not DB02 output hashes, logical digests or re-encoded round trips.
use crate::{Budget, Result, cell, codec::read_row, invalid, json::Json, limit, schema::Schema};
use std::{collections::btree_map, io::BufRead, iter::Zip, slice};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub schema_equal: bool,
    pub rows_equal: bool,
    pub compared_rows: u64,
    pub first_difference: Option<u64>,
}
pub fn schemas(left: &Schema, right: &Schema, budget: &Budget<'_>) -> Result<bool> {
    let live_bytes = left
        .value
        .memory_bytes()
        .checked_add(right.value.memory_bytes())
        .ok_or_else(limit)?;
    Ok(left.profile()? == right.profile()?
        && typed_equal(
            &left.value,
            &right.value,
            budget,
            budget.limits.depth,
            live_bytes,
        )?)
}
/// Typed comparison has no serializer/hash dependency. Envelope maps are
/// keyed data, arrays retain order; decimal coefficient/exponent and IEEE
/// bits (including sign-zero) remain distinct. Native JSON text is lexical data.
fn typed_equal<'a>(
    mut a: &'a Json,
    mut b: &'a Json,
    budget: &Budget<'_>,
    maximum_depth: u64,
    live_bytes: u64,
) -> Result<bool> {
    enum Frame<'tree> {
        Array(Zip<slice::Iter<'tree, Json>, slice::Iter<'tree, Json>>),
        Object(
            btree_map::Iter<'tree, String, Json>,
            btree_map::Iter<'tree, String, Json>,
        ),
    }

    let frame_bytes = crate::json::frame_bytes::<Frame<'_>>(maximum_depth)?;
    if live_bytes
        .checked_add(frame_bytes)
        .is_none_or(|bytes| bytes > budget.working_bytes().unwrap_or(0))
    {
        return Err(limit());
    }
    let mut parents = crate::json::frame_stack(maximum_depth)?;
    'node: loop {
        let frame = match (a, b) {
            (Json::Null, Json::Null) => None,
            (Json::Bool(a), Json::Bool(b)) if a == b => None,
            (Json::Integer(a), Json::Integer(b)) if a == b => None,
            (Json::String(a), Json::String(b)) if a.as_bytes() == b.as_bytes() => None,
            (Json::Unsigned(a), Json::Unsigned(b)) if a == b => None,
            (Json::Integer(a), Json::Unsigned(b)) | (Json::Unsigned(b), Json::Integer(a))
                if u64::try_from(*a).is_ok_and(|a| a == *b) =>
            {
                None
            }
            (Json::Array(a), Json::Array(b)) if a.len() == b.len() => {
                (!a.is_empty()).then(|| Frame::Array(a.iter().zip(b)))
            }
            (Json::Object(a), Json::Object(b)) if a.len() == b.len() => {
                (!a.is_empty()).then(|| Frame::Object(a.iter(), b.iter()))
            }
            _ => return Ok(false),
        };
        if let Some(frame) = frame {
            if parents.len() as u64 == maximum_depth {
                return Err(limit());
            }
            parents.push(frame);
        }
        while let Some(parent) = parents.last_mut() {
            let next = match parent {
                Frame::Array(items) => items.next(),
                Frame::Object(a, b) => match (a.next(), b.next()) {
                    (Some((ka, a)), Some((kb, b))) if ka == kb => Some((a, b)),
                    (None, None) => None,
                    _ => return Ok(false),
                },
            };
            if let Some((next_a, next_b)) = next {
                a = next_a;
                b = next_b;
                continue 'node;
            }
            parents.pop();
        }
        return Ok(true);
    }
}
/// Inputs are canonical row streams. Both complete streams are validated even
/// after inequality; invalid trailing data never becomes a successful mismatch.
pub fn rows(
    left: &mut dyn BufRead,
    right: &mut dyn BufRead,
    left_table: &Json,
    right_table: &Json,
    profile: &str,
    budget: &Budget<'_>,
) -> Result<Comparison> {
    crate::semantic_profile(profile)?;
    let local =
        budget.with_reserved(left_table.memory_bytes() + right_table.memory_bytes() + 16384)?;
    let budget = &local;
    let schema_equal = typed_equal(left_table, right_table, budget, budget.limits.depth, 0)?;
    let row_depth = crate::json::row_depth(budget)?;
    let mut result = Comparison {
        schema_equal,
        rows_equal: true,
        compared_rows: 0,
        first_difference: None,
    };
    let mut previous_left: Option<Vec<u8>> = None;
    let mut previous_right: Option<Vec<u8>> = None;
    let mut total = 0u64;
    let mut input_rows = 0u64;
    loop {
        budget.check()?;
        let right_live = previous_right.as_ref().map_or(0, |r| r.capacity() as u64);
        let l = next(
            left,
            &mut previous_left,
            left_table,
            profile,
            budget,
            right_live,
        )?;
        let left_live = l.as_ref().map_or(0, |row| row.2);
        let r = next(
            right,
            &mut previous_right,
            right_table,
            profile,
            budget,
            left_live,
        )?;
        if l.is_none() && r.is_none() {
            break;
        }
        result.compared_rows = result.compared_rows.checked_add(1).ok_or_else(limit)?;
        if result.compared_rows > budget.limits.rows {
            return Err(limit());
        }
        for row in [&l, &r].into_iter().flatten() {
            input_rows = input_rows.checked_add(1).ok_or_else(limit)?;
            total = total.checked_add(row.0.len() as u64).ok_or_else(limit)?;
            if input_rows > budget.limits.rows || total > budget.limits.input_resource_bytes {
                return Err(limit());
            }
        }
        let equal = match (&l, &r) {
            (Some((_, a, a_live)), Some((_, b, b_live))) => typed_equal(
                a,
                b,
                budget,
                row_depth,
                a_live.checked_add(*b_live).ok_or_else(limit)?,
            )?,
            _ => false,
        };
        if !equal {
            result.rows_equal = false;
            if result.first_difference.is_none() {
                result.first_difference = Some(result.compared_rows - 1);
            }
        }
        previous_left = l.map(|(raw, _, _)| raw);
        previous_right = r.map(|(raw, _, _)| raw);
    }
    Ok(result)
}
fn next(
    reader: &mut dyn BufRead,
    previous: &mut Option<Vec<u8>>,
    table: &Json,
    profile: &str,
    budget: &Budget<'_>,
    other_live: u64,
) -> Result<Option<(Vec<u8>, Json, u64)>> {
    let reading = budget.with_reserved(
        other_live
            .checked_add(previous.as_ref().map_or(0, |r| r.capacity() as u64))
            .ok_or_else(limit)?,
    )?;
    let raw = read_row(reader, &reading)?;
    if let Some(raw) = &raw
        && previous.as_ref().is_some_and(|p| p > raw)
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "comparator input row order",
        ));
    }
    drop(previous.take());
    let Some(raw) = raw else {
        return Ok(None);
    };
    let parsing = budget.with_reserved(other_live)?;
    let mut value = crate::json::parse_row(&raw, &parsing, true)?;
    cell::row(&mut value, table, profile, &parsing, true)?;
    let live_bytes = (raw.capacity() as u64)
        .checked_add(value.memory_bytes())
        .ok_or_else(limit)?;
    if live_bytes > parsing.working_bytes().unwrap_or(0) {
        return Err(limit());
    }
    Ok(Some((raw, value, live_bytes)))
}
