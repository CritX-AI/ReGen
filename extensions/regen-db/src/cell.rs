// SPDX-License-Identifier: Apache-2.0
use crate::{
    Budget, COMMON, PG, Result, SQLITE, invalid,
    json::{Json, minimal_integer},
    limit, unsupported,
};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Losses {
    pub nan_payload: bool,
}
impl Losses {
    pub fn merge(&mut self, other: Self) {
        self.nan_payload |= other.nan_payload;
    }
}
pub fn row(
    value: &mut Json,
    table: &Json,
    profile: &str,
    budget: &Budget<'_>,
    decode: bool,
) -> Result<Losses> {
    budget.check()?;
    let Json::Array(cells) = value else {
        return Err(invalid("canonicalization_mismatch", "row must be array"));
    };
    let columns = table.get("columns")?.as_array()?;
    if cells.len() != columns.len() {
        return Err(invalid("inconsistent_snapshot", "row arity"));
    }
    let mut losses = Losses::default();
    for (v, col) in cells.iter_mut().zip(columns) {
        losses.merge(cell(v, col, profile, budget, decode)?);
    }
    Ok(losses)
}
pub fn validate_row(
    value: &Json,
    table: &Json,
    profile: &str,
    budget: &Budget<'_>,
) -> Result<Losses> {
    budget.check()?;
    let cells = value.as_array()?;
    let columns = table.get("columns")?.as_array()?;
    if cells.len() != columns.len() {
        return Err(invalid("inconsistent_snapshot", "row arity"));
    }
    let mut losses = Losses::default();
    for (value, column) in cells.iter().zip(columns) {
        losses.merge(canonical_cell(value, column, profile, budget)?);
    }
    Ok(losses)
}
pub(crate) fn canonical_cell(
    value: &Json,
    column: &Json,
    profile: &str,
    budget: &Budget<'_>,
) -> Result<Losses> {
    validate_cell(value, column, profile, budget, true)
}
fn integer(s: &str, max: u64) -> Result<()> {
    if !minimal_integer(s) {
        return Err(invalid(
            "canonicalization_mismatch",
            "nonminimal signed integer",
        ));
    }
    if s.trim_start_matches('-').len() as u64 > max {
        return Err(limit());
    }
    Ok(())
}
fn int64(s: &str) -> Result<i64> {
    integer(s, 19)?;
    s.parse()
        .map_err(|_| invalid("inconsistent_snapshot", "signed integer overflow"))
}
fn decimal(v: &Json, budget: &Budget<'_>) -> Result<()> {
    integer(v.get("c")?.as_str()?, budget.limits.coefficient_digits)?;
    if v.get("e")?.as_i64()?.unsigned_abs() > budget.limits.exponent_abs {
        return Err(limit());
    }
    Ok(())
}
pub fn cell(
    v: &mut Json,
    col: &Json,
    profile: &str,
    budget: &Budget<'_>,
    decode: bool,
) -> Result<Losses> {
    let losses = validate_cell(v, col, profile, budget, decode)?;
    if !decode && losses.nan_payload {
        let canonical = if v.get("width")?.as_i64()? == 32 {
            "7fc00000"
        } else {
            "7ff8000000000000"
        };
        if v.get("bits")?.as_str()? != canonical
            && let Json::Object(m) = v
        {
            m.insert("bits".into(), Json::string(canonical));
        }
    }
    Ok(losses)
}
fn validate_cell(
    v: &Json,
    col: &Json,
    profile: &str,
    budget: &Budget<'_>,
    decode: bool,
) -> Result<Losses> {
    let tag = v.get("t")?.as_str()?;
    let mut losses = Losses::default();
    match tag {
        "null" => {
            v.fields(&["t"])?;
            crate::semantic_profile(profile)?;
            if !col.get("nullable")?.as_bool()? {
                return Err(invalid(
                    "inconsistent_snapshot",
                    "NULL in nonnullable column",
                ));
            }
            return Ok(losses);
        }
        "bool" => {
            v.fields(&["t", "v"])?;
            v.get("v")?.as_bool()?;
        }
        "int" => {
            v.fields(&["t", "v"])?;
            int64(v.get("v")?.as_str()?)?;
        }
        "decimal" => {
            v.fields(&["c", "e", "t"])?;
            decimal(v, budget)?;
        }
        "float" => {
            v.fields(&["bits", "t", "width"])?;
            let width = v.get("width")?.as_i64()?;
            let text = v.get("bits")?.as_str()?;
            if ![32, 64].contains(&width)
                || text.len() != width as usize / 4
                || !text
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(invalid("canonicalization_mismatch", "IEEE bit spelling"));
            }
            let bits = u64::from_str_radix(text, 16)
                .map_err(|_| invalid("canonicalization_mismatch", "IEEE bits"))?;
            let (exp, mant, canonical) = if width == 32 {
                (bits & 0x7f800000, bits & 0x007fffff, "7fc00000")
            } else {
                (
                    bits & 0x7ff0000000000000,
                    bits & 0x000fffffffffffff,
                    "7ff8000000000000",
                )
            };
            let maxexp = if width == 32 {
                0x7f800000
            } else {
                0x7ff0000000000000
            };
            if profile == SQLITE && exp == maxexp {
                return Err(unsupported(
                    "unsupported_type",
                    "SQLite real must be finite",
                ));
            }
            if exp == maxexp && mant != 0 {
                if decode && text != canonical {
                    return Err(invalid("canonicalization_mismatch", "noncanonical NaN"));
                }
                losses.nan_payload = true;
            }
        }
        "text" => {
            v.fields(&["t", "v"])?;
            bounded_text(v.get("v")?.as_str()?, budget)?;
        }
        "bytes" => {
            v.fields(&["t", "v"])?;
            base64(v.get("v")?.as_str()?, budget)?;
        }
        "uuid" => {
            v.fields(&["t", "v"])?;
            let s = v.get("v")?.as_str()?;
            if s.len() != 36
                || !s.bytes().enumerate().all(|(i, b)| {
                    if [8, 13, 18, 23].contains(&i) {
                        b == b'-'
                    } else {
                        b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
                    }
                })
            {
                return Err(invalid("canonicalization_mismatch", "UUID spelling"));
            }
        }
        "date" => {
            v.fields(&["days", "t"])?;
            let n = int64(v.get("days")?.as_str()?)?;
            if !(-2_451_545..=2_145_031_948).contains(&n) {
                return Err(unsupported("unsupported_type", "finite PG date range"));
            }
        }
        "timestamp" | "instant" => {
            v.fields(&["t", "us"])?;
            let n = int64(v.get("us")?.as_str()?)?;
            if !(-211_813_488_000_000_000..9_223_371_331_200_000_000i64).contains(&n) {
                return Err(unsupported("unsupported_type", "finite PG timestamp range"));
            }
        }
        "json" => {
            v.fields(&["t", "v"])?;
            let s = v.get("v")?.as_str()?;
            bounded_text(s, budget)?;
            // RawValue validates JSON syntax without converting numeric values,
            // dropping duplicate keys, or changing the original lexical bytes.
            validate_pg_json(s, budget)?;
        }
        "jsonb" => {
            v.fields(&["t", "v"])?;
            jsonb(v.get("v")?, budget)?;
        }
        _ => return Err(unsupported("unsupported_type", "unknown cell tag")),
    }
    let ty = col.get("native_type")?;
    if profile == PG {
        let native = ty.get("name")?.as_str()?;
        let expected = match native {
            "bool" => "bool",
            "int2" | "int4" | "int8" => "int",
            "numeric" => "decimal",
            "float4" | "float8" => "float",
            "text" | "varchar" => "text",
            "bytea" => "bytes",
            "uuid" => "uuid",
            "date" => "date",
            "timestamp" => "timestamp",
            "timestamptz" => "instant",
            "json" => "json",
            "jsonb" => "jsonb",
            _ => return Err(unsupported("unsupported_type", "native type")),
        };
        if tag != expected {
            return Err(invalid(
                "inconsistent_snapshot",
                "cell/native type mismatch",
            ));
        }
        match native {
            "int2" | "int4" => {
                let n = int64(v.get("v")?.as_str()?)?;
                if (native == "int2" && i16::try_from(n).is_err())
                    || (native == "int4" && i32::try_from(n).is_err())
                {
                    return Err(invalid("inconsistent_snapshot", "native integer width"));
                }
            }
            "float4" | "float8" => {
                if v.get("width")?.as_i64()? != if native == "float4" { 32 } else { 64 } {
                    return Err(invalid("inconsistent_snapshot", "native IEEE width"));
                }
            }
            "text" | "varchar" | "json" => {
                if v.get("v")?.as_str()?.contains('\0') {
                    return Err(unsupported("unsupported_type", "PG text contains NUL"));
                }
                if native == "varchar"
                    && let Json::Integer(n) = ty.get("length")?
                    && v.get("v")?.as_str()?.chars().count() as i64 > *n
                {
                    return Err(invalid("inconsistent_snapshot", "varchar character length"));
                }
            }
            "numeric" => {
                if let (Json::Integer(p), Json::Integer(s)) =
                    (ty.get("precision")?, ty.get("scale")?)
                {
                    let c = v.get("c")?.as_str()?.trim_start_matches('-');
                    let e = v.get("e")?.as_i64()?;
                    if e != -*s || c.len() as i64 > *p {
                        return Err(invalid("inconsistent_snapshot", "numeric precision/scale"));
                    }
                }
            }
            "timestamp" | "timestamptz" => {
                let precision = ty.get("precision")?.as_i64()?;
                let n = int64(v.get("us")?.as_str()?)?;
                if n % 10_i64.pow((6 - precision) as u32) != 0 {
                    return Err(invalid("inconsistent_snapshot", "timestamp precision"));
                }
            }
            _ => {}
        }
    } else if profile == SQLITE {
        if !["int", "float", "text", "bytes"].contains(&tag) {
            return Err(unsupported("unsupported_type", "SQLite storage class"));
        }
        if tag == "float" && v.get("width")?.as_i64()? != 64 {
            return Err(invalid("inconsistent_snapshot", "SQLite real width"));
        }
        if let Json::String(strict) = ty.get("strict_type")? {
            let valid = match strict.as_str() {
                "ANY" => true,
                "INT" | "INTEGER" => tag == "int",
                "REAL" => tag == "float",
                "TEXT" => tag == "text",
                "BLOB" => tag == "bytes",
                _ => false,
            };
            if !valid {
                return Err(invalid(
                    "inconsistent_snapshot",
                    "SQLite STRICT storage class",
                ));
            }
        }
    } else if profile == COMMON {
        crate::semantic_profile(profile)?;
        let expected = match ty.get("name")?.as_str()? {
            "int64" => "int",
            "text" => "text",
            "binary" => "bytes",
            _ => return Err(unsupported("unsupported_type", "common type")),
        };
        if tag != expected {
            return Err(unsupported("unsupported_type", "noncommon conversion"));
        }
        if tag == "text" && v.get("v")?.as_str()?.contains('\0') {
            return Err(unsupported(
                "unsupported_type",
                "NUL text is not shared PG/SQLite content",
            ));
        }
    } else {
        return Err(unsupported("unsupported_type", "semantic profile"));
    }
    Ok(losses)
}
fn bounded_text(s: &str, budget: &Budget<'_>) -> Result<()> {
    if s.len() as u64 > budget.limits.decoded_cell_bytes {
        return Err(limit());
    }
    Ok(())
}
/// The exact byte length that canonical padded base64 decodes to.
pub(crate) fn base64_decoded_len(s: &str) -> u64 {
    let pad = if s.ends_with("==") {
        2
    } else {
        u64::from(s.ends_with('='))
    };
    (s.len() as u64 / 4 * 3).saturating_sub(pad)
}
fn base64(s: &str, budget: &Budget<'_>) -> Result<()> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(4) {
        return Err(invalid("canonicalization_mismatch", "base64 padding"));
    }
    let pad = if b.ends_with(b"==") {
        2
    } else if b.ends_with(b"=") {
        1
    } else {
        0
    };
    if b.len() < pad {
        return Err(limit());
    }
    if base64_decoded_len(s) > budget.limits.decoded_cell_bytes {
        return Err(limit());
    }
    fn digit(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    if !b[..b.len() - pad].iter().all(|c| digit(*c).is_some()) || pad > 0 && b.len() < 4 {
        return Err(invalid("canonicalization_mismatch", "base64 alphabet"));
    }
    if pad > 0 {
        let d = digit(b[b.len() - pad - 1])
            .ok_or_else(|| invalid("canonicalization_mismatch", "base64 padding"))?;
        if d & if pad == 2 { 15 } else { 3 } != 0 {
            return Err(invalid("canonicalization_mismatch", "base64 unused bits"));
        }
    }
    Ok(())
}
fn validate_pg_json(s: &str, budget: &Budget<'_>) -> Result<()> {
    // Preflight nesting before serde's recursion limit and allocations.
    let mut depth = 0u64;
    let mut string = false;
    let mut escape = false;
    for b in s.bytes() {
        if string {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                string = false;
            }
        } else {
            match b {
                b'"' => string = true,
                b'[' | b'{' => {
                    depth += 1;
                    if depth > budget.limits.depth {
                        return Err(limit());
                    }
                }
                b']' | b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    serde_json::from_str::<&serde_json::value::RawValue>(s).map_err(|_| {
        invalid(
            "canonicalization_mismatch",
            "invalid PG JSON lexical content",
        )
    })?;
    Ok(())
}

struct JsonbFrame<'a> {
    items: std::slice::Iter<'a, Json>,
    object: bool,
    previous_key: Option<&'a str>,
    total: u64,
}

impl<'a> JsonbFrame<'a> {
    fn next_child(&mut self) -> Result<Option<&'a Json>> {
        let Some(item) = self.items.next() else {
            return Ok(None);
        };
        if !self.object {
            return Ok(Some(item));
        }
        item.fields(&["key", "value"])?;
        let key = item.get("key")?.as_str()?;
        if key.contains('\0') {
            return Err(unsupported("unsupported_type", "PG JSONB NUL key"));
        }
        if self.previous_key.is_some_and(|previous| previous >= key) {
            return Err(invalid(
                "duplicate_identity",
                "JSONB object keys must be unique UTF-8 sorted",
            ));
        }
        self.previous_key = Some(key);
        // Charge the key now, but check the aggregate only after the child.
        self.total = self.total.checked_add(key.len() as u64).ok_or_else(limit)?;
        Ok(Some(item.get("value")?))
    }
}

fn jsonb(mut v: &Json, budget: &Budget<'_>) -> Result<()> {
    let mut parents = Vec::new();
    'node: loop {
        if parents.len() as u64 > budget.limits.depth {
            return Err(limit());
        }
        budget.check()?;
        let kind = v.get("kind")?.as_str()?;
        let mut bytes = match kind {
            "null" => {
                v.fields(&["kind"])?;
                0
            }
            "bool" => {
                v.fields(&["kind", "value"])?;
                v.get("value")?.as_bool()?;
                1
            }
            "string" => {
                v.fields(&["kind", "value"])?;
                let s = v.get("value")?.as_str()?;
                if s.contains('\0') {
                    return Err(unsupported("unsupported_type", "PG JSONB NUL"));
                }
                s.len() as u64
            }
            "decimal" => {
                v.fields(&["kind", "value"])?;
                let value = v.get("value")?;
                value.fields(&["c", "e"])?;
                decimal(value, budget)?;
                value.get("c")?.as_str()?.len() as u64
            }
            "array" | "object" => {
                v.fields(&["kind", "value"])?;
                let mut parent = JsonbFrame {
                    items: v.get("value")?.as_array()?.iter(),
                    object: kind == "object",
                    previous_key: None,
                    total: 0,
                };
                if let Some(child) = parent.next_child()? {
                    parents.try_reserve(1).map_err(|_| limit())?;
                    parents.push(parent);
                    v = child;
                    continue 'node;
                }
                0
            }
            _ => return Err(unsupported("unsupported_type", "JSONB node kind")),
        };
        if bytes > budget.limits.decoded_cell_bytes {
            return Err(limit());
        }
        while let Some(parent) = parents.last_mut() {
            parent.total = parent.total.checked_add(bytes).ok_or_else(limit)?;
            if parent.total > budget.limits.decoded_cell_bytes {
                return Err(limit());
            }
            if let Some(child) = parent.next_child()? {
                v = child;
                continue 'node;
            }
            bytes = parent.total;
            parents.pop();
        }
        return Ok(());
    }
}
