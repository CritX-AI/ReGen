// SPDX-License-Identifier: Apache-2.0
//! The dump's row model. A dump holds what the engines hold; the capture profile admits a
//! closed population. This model is the capture cell encoding wherever the value exists
//! there, plus the non-finite numeric values of PostgreSQL and SQLite's infinite reals. It
//! never enters a capture package: the capture codec and its checks see none of it.
use super::{Budget, Json, Result, scalar::NONFINITE};
use crate::{PG, SQLITE, cell, invalid, unsupported};

/// The nesting limit of a PostgreSQL `json` or `jsonb` value, named on every route: for
/// `json` the arrays and objects open at once, as its validator counts them; for `jsonb` the
/// arrays and objects around any value, as its decoder and validator count them.
fn nesting(v: &Json, b: &Budget<'_>) -> Result<()> {
    let (kind, depth) = match v.get("t").and_then(Json::as_str) {
        Ok("json") => ("JSON", json_depth(v.get("v")?.as_str()?)),
        Ok("jsonb") => ("JSONB", jsonb_depth(v.get("v")?)?),
        _ => return Ok(()),
    };
    if depth > b.limits.depth {
        return Err(regen_core::Error::new(
            regen_core::contracts::Disposition::LimitExceeded,
            "limit_exceeded",
            format!(
                "SQL dump conversion: nesting of one {kind} value above {}; this {kind} value must be flatter",
                b.limits.depth
            ),
        ));
    }
    Ok(())
}
fn json_depth(s: &str) -> u64 {
    let (mut depth, mut most, mut string, mut escape) = (0u64, 0u64, false, false);
    for c in s.bytes() {
        if string {
            if escape {
                escape = false;
            } else if c == b'\\' {
                escape = true;
            } else if c == b'"' {
                string = false;
            }
        } else {
            match c {
                b'"' => string = true,
                b'[' | b'{' => {
                    depth += 1;
                    most = most.max(depth);
                }
                b']' | b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    most
}
pub(super) fn jsonb_depth(tree: &Json) -> Result<u64> {
    let mut most = 0u64;
    let mut stack = vec![(tree, 0u64)];
    while let Some((v, around)) = stack.pop() {
        most = most.max(around);
        match v.get("kind")?.as_str()? {
            "array" => stack.extend(v.get("value")?.as_array()?.iter().map(|c| (c, around + 1))),
            "object" => {
                for entry in v.get("value")?.as_array()? {
                    stack.push((entry.get("value")?, around + 1));
                }
            }
            _ => {}
        }
    }
    Ok(most)
}
/// PostgreSQL numeric: at most 131072 digits before the decimal point and 16383 after it.
const WHOLE_DIGITS: i64 = 131_072;
const FRACTION_DIGITS: i64 = 16_383;
fn numeric_range(v: &Json) -> Result<()> {
    let digits = v.get("c")?.as_str()?.trim_start_matches('-');
    let e = v.get("e")?.as_i64()?;
    let length = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    let whole = if digits == "0" {
        0
    } else {
        length.saturating_add(e)
    };
    // Compared without negating `e`: the minimum exponent has no positive counterpart.
    if whole > WHOLE_DIGITS || e < -FRACTION_DIGITS {
        return Err(unsupported(
            "unsupported_type",
            format!(
                "a PostgreSQL numeric has at most {WHOLE_DIGITS} digits before the point and {FRACTION_DIGITS} after it"
            ),
        ));
    }
    Ok(())
}
/// SQLite stores an overflowing real as an infinity; the capture profile admits only finite
/// reals, so the dump's model admits these two values itself.
fn sqlite_infinity(v: &Json, column: &Json) -> Result<bool> {
    if v.get("t")?.as_str()? != "float"
        || !matches!(
            v.get("bits").and_then(Json::as_str),
            Ok("7ff0000000000000" | "fff0000000000000")
        )
    {
        return Ok(false);
    }
    v.fields(&["bits", "t", "width"])?;
    if v.get("width")?.as_i64()? != 64 {
        return Err(invalid("inconsistent_snapshot", "SQLite real width"));
    }
    match column.get("native_type")?.get("strict_type")? {
        Json::Null => Ok(true),
        Json::String(s) if s == "REAL" || s == "ANY" => Ok(true),
        _ => Err(invalid(
            "inconsistent_snapshot",
            "SQLite STRICT storage class",
        )),
    }
}

/// Admit one cell of a dump row for its column under `profile`.
///
/// # Errors
/// Refuses what neither the capture encoding nor the dump's wider values admit.
pub(crate) fn cell(v: &Json, column: &Json, profile: &str, b: &Budget<'_>) -> Result<()> {
    let tag = v.get("t")?.as_str()?;
    if matches!(tag, "json" | "jsonb") {
        nesting(v, b)?;
    }
    if profile == SQLITE && tag == "float" && sqlite_infinity(v, column)? {
        return Ok(());
    }
    if tag != NONFINITE {
        if profile == PG && tag == "decimal" {
            numeric_range(v)?;
        }
        return cell::canonical_cell(v, column, profile, b).map(drop);
    }
    v.fields(&["t", "v"])?;
    let spelling = v.get("v")?.as_str()?;
    if !matches!(spelling, "NaN" | "Infinity" | "-Infinity") {
        return Err(invalid(
            "canonicalization_mismatch",
            "non-finite decimal is NaN, Infinity or -Infinity",
        ));
    }
    if profile != PG {
        return Err(unsupported(
            "unsupported_type",
            "SQLite has no non-finite decimal value",
        ));
    }
    let ty = column.get("native_type")?;
    if ty.get("name")?.as_str()? != "numeric" {
        return Err(invalid(
            "inconsistent_snapshot",
            "cell/native type mismatch",
        ));
    }
    // PostgreSQL stores NaN in any numeric, the infinities only without precision and scale.
    if spelling != "NaN" && ty.get("precision")? != &Json::Null {
        return Err(invalid(
            "inconsistent_snapshot",
            "a numeric with precision and scale cannot hold an infinite value",
        ));
    }
    Ok(())
}
