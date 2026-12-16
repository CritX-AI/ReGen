// SPDX-License-Identifier: Apache-2.0
use super::{Json as J, Result, Tokens, bad, budget::Work, scalar};

fn string(t: &str) -> Result<String> {
    t.strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .map(|s| s.replace("''", "'"))
        .ok_or_else(|| bad("expected SQL string"))
}
fn unistr(s: &str) -> Result<String> {
    let mut chars = s.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let k = chars
            .next()
            .ok_or_else(|| bad("incomplete unistr escape"))?;
        if k == '\\' {
            out.push(k);
            continue;
        }
        let (mut value, count) = match k {
            'u' => (0, 4),
            'U' => (0, 8),
            '+' => (0, 6),
            c => (
                c.to_digit(16).ok_or_else(|| bad("invalid unistr escape"))?,
                3,
            ),
        };
        for _ in 0..count {
            value = (value << 4)
                | chars
                    .next()
                    .and_then(|c| c.to_digit(16))
                    .ok_or_else(|| bad("invalid unistr digits"))?;
        }
        out.push(char::from_u32(value).ok_or_else(|| bad("invalid Unicode scalar"))?);
    }
    Ok(out)
}
/// Common unescaped scalar spellings can fill an existing cell. All other
/// spellings use the full decoder, including nonminimal integers and REAL affinity.
fn simple(s: &str, ty: &J, pg: bool, quoted: bool, cell: &mut J) -> Result<bool> {
    let kind = if pg {
        ty.get("name")?.as_str()?
    } else {
        ty.get("affinity")?.as_str()?
    };
    if quoted && (!pg || matches!(kind, "text" | "varchar")) {
        scalar::set_string(cell, "text", s);
    } else if (if pg {
        matches!(kind, "int2" | "int4" | "int8")
    } else {
        !quoted && kind != "REAL"
    }) && crate::json::minimal_integer(s)
        && s.parse::<i64>().is_ok()
    {
        scalar::set_string(cell, "int", s);
    } else {
        return Ok(false);
    }
    Ok(true)
}

pub(super) fn insert_into(
    t: &mut Tokens<'_, '_>,
    pg: bool,
    ty: &J,
    work: &mut Work,
    cell: &mut J,
) -> Result<()> {
    if let Some(raw) = t.0.first() {
        let quoted = raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\''));
        if quoted.is_none_or(|s| !s.contains('\''))
            && simple(quoted.unwrap_or(raw), ty, pg, quoted.is_some(), cell)?
        {
            t.pop()?;
            return Ok(());
        }
    }
    *cell = insert(t, pg, ty, work)?;
    Ok(())
}

fn insert(t: &mut Tokens<'_, '_>, pg: bool, ty: &J, work: &mut Work) -> Result<J> {
    if t.eat("null") {
        return Ok(scalar::null());
    }
    if pg {
        let raw = t.pop()?;
        return if raw.starts_with('\'') {
            scalar::pg_cell(&string(raw)?, ty, work)
        } else if matches!(
            ty.get("name")?.as_str()?,
            "bool" | "int2" | "int4" | "int8" | "float4" | "float8" | "numeric"
        ) {
            // PostgreSQL casts the exact numeric constant, which has no signed zero.
            let raw = if matches!(ty.get("name")?.as_str()?, "float4" | "float8")
                && raw.strip_prefix('-').is_some_and(|s| {
                    let mantissa = s.split(['e', 'E']).next().unwrap_or("");
                    mantissa.contains('0') && mantissa.bytes().all(|b| matches!(b, b'0' | b'.'))
                }) {
                "0"
            } else {
                raw
            };
            scalar::pg_cell(raw, ty, work)
        } else {
            Err(bad("expected quoted PostgreSQL literal"))
        };
    }
    if t.eat("unistr") {
        t.need("(")?;
        let s = unistr(&string(t.pop()?)?)?;
        t.need(")")?;
        return Ok(scalar::tag("text", J::string(s)));
    }
    let cast = t.eat("cast");
    if cast {
        t.need("(")?;
        t.need("x")?;
    }
    if cast || t.eat("x") {
        let hex = string(t.pop()?)?;
        if !cast {
            return scalar::hex_cell(&hex);
        }
        let bytes = scalar::unhex(&hex)?;
        drop(hex);
        t.need("as")?;
        t.need("text")?;
        t.need(")")?;
        return Ok(scalar::tag(
            "text",
            J::string(
                String::from_utf8(bytes)
                    .map_err(|cause| bad(format!("invalid UTF-8 in text literal: {cause}")))?,
            ),
        ));
    }
    let raw = t.pop()?;
    if raw.starts_with('\'') {
        Ok(scalar::tag("text", J::string(string(raw)?)))
    } else if let Ok(v) = raw.parse::<i64>() {
        if ty.get("affinity")?.as_str()? == "REAL" {
            // sqlite3 .dump can spell a stored REAL as an integer.
            return scalar::float(if v == 0 { "0" } else { raw }, false);
        }
        Ok(scalar::tag("int", J::string(v.to_string())))
    } else {
        scalar::float(raw, false)
    }
}
pub(super) fn copy_into(s: &str, ty: &J, work: &mut Work, cell: &mut J) -> Result<()> {
    if !s.contains('\\') && simple(s, ty, true, true, cell)? {
        return Ok(());
    }
    *cell = copy(s, ty, work)?;
    Ok(())
}

fn copy(s: &str, ty: &J, work: &mut Work) -> Result<J> {
    if s == "\\N" {
        return Ok(scalar::null());
    }
    if !s.contains('\\') {
        return scalar::pg_cell(s, ty, work);
    }
    // A bytea field is hex after its escaped backslash: encoded straight from the line.
    if ty.get("name")?.as_str()? == "bytea"
        && let Some(hex) = s.strip_prefix("\\\\x")
        && !hex.contains('\\')
    {
        return scalar::hex_cell(hex);
    }
    let mut bytes = s.bytes().peekable();
    let mut out = vec![];
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        let b = bytes.next().ok_or_else(|| bad("incomplete COPY escape"))?;
        out.push(match b {
            b'b' => 8,
            b'f' => 12,
            b'n' => 10,
            b'r' => 13,
            b't' => 9,
            b'v' => 11,
            b'0'..=b'7' => {
                let mut n = b - b'0';
                for _ in 0..2 {
                    if let Some(c) = bytes.next_if(|b| (b'0'..=b'7').contains(b)) {
                        n = (n << 3) | (c - b'0');
                    } else {
                        break;
                    }
                }
                n
            }
            b'x' => {
                let mut n = 0u8;
                let mut count = 0;
                for _ in 0..2 {
                    if let Some(c) = bytes.next_if(u8::is_ascii_hexdigit) {
                        n = (n << 4)
                            | u8::try_from(char::from(c).to_digit(16).unwrap_or_default())
                                .unwrap_or_default();
                        count += 1;
                    } else {
                        break;
                    }
                }
                if count == 0 { b'x' } else { n }
            }
            c => c,
        });
    }
    let text = String::from_utf8(out)
        .map_err(|cause| bad(format!("invalid UTF-8 in COPY field: {cause}")))?;
    // Text is moved into its cell rather than copied beside the unescaped field.
    if matches!(ty.get("name")?.as_str()?, "text" | "varchar") {
        return Ok(scalar::tag("text", J::string(text)));
    }
    scalar::pg_cell(&text, ty, work)
}
pub(super) fn sqlite_storage(cell: &J, ty: &J) -> Result<()> {
    let tag = cell.get("t")?.as_str()?;
    let affinity = ty.get("affinity")?.as_str()?;
    let converts = match (affinity, tag) {
        ("REAL" | "TEXT", "int") | ("TEXT", "float") => true,
        ("INTEGER" | "NUMERIC", "float") => {
            let bits = u64::from_str_radix(cell.get("bits")?.as_str()?, 16)
                .map_err(|e| bad(format!("invalid real: {e}")))?;
            let n = f64::from_bits(bits);
            // SQLite leaves both endpoint reals alone (2^63 cannot be an i64).
            n.fract() == 0.0 && n.abs() < 9_223_372_036_854_775_808.0
        }
        ("REAL", "float") => cell.get("bits")?.as_str()? == "8000000000000000",
        ("INTEGER" | "NUMERIC" | "REAL", "text") => {
            let text = cell.get("v")?.as_str()?;
            let s = text
                .split('\0')
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
            s.trim_start_matches(['+', '-'])
                .starts_with(|c: char| c == '.' || c.is_ascii_digit())
                && s.parse::<f64>().is_ok()
        }
        _ => false,
    };
    if converts {
        return Err(bad(format!(
            "SQLite {affinity} affinity changes the supplied {tag} cell"
        )));
    }
    Ok(())
}
/// The only value-to-SQL boundary. PG emits COPY text, SQLite emits SQL literals.
pub(super) fn write(out: &mut String, cell: &J, pg: bool, ty: &J) -> Result<()> {
    let tag = cell.get("t")?.as_str()?;
    if tag == "null" {
        out.push_str(if pg { "\\N" } else { "NULL" });
        return Ok(());
    }
    if pg {
        if tag == "decimal" && ty.get("scale")? == &J::Null {
            scalar::stored_scale(cell)?;
        }
        let owned;
        let s = match tag {
            "text" | "int" | "json" | "uuid" => cell.get("v")?.as_str()?,
            _ => {
                owned = scalar::plain(cell)?;
                &owned
            }
        };
        let mut start = 0;
        for (i, b) in s.bytes().enumerate() {
            let escape = match b {
                0 => return Err(bad("PostgreSQL text contains NUL")),
                b'\\' => "\\\\",
                b'\t' => "\\t",
                b'\n' => "\\n",
                b'\r' => "\\r",
                _ => continue,
            };
            out.push_str(s.get(start..i).ok_or_else(crate::limit)?);
            out.push_str(escape);
            start = i + 1;
        }
        out.push_str(s.split_at(start).1);
    } else {
        sqlite_storage(cell, ty)?;
        match tag {
            "int" => out.push_str(cell.get("v")?.as_str()?),
            "float" => match cell.get("bits")?.as_str()? {
                "7ff0000000000000" => out.push_str("9e+999"),
                "fff0000000000000" => out.push_str("-9e+999"),
                _ => out.push_str(&scalar::plain(cell)?),
            },
            "text" => {
                let s = cell.get("v")?.as_str()?;
                if s.contains(['\0', '\r', '\n']) {
                    out.push_str("CAST(X'");
                    out.push_str(&scalar::hex(s.as_bytes()));
                    out.push_str("' AS TEXT)");
                } else {
                    out.push('\'');
                    for part in s.split_inclusive('\'') {
                        out.push_str(part);
                        if part.ends_with('\'') {
                            out.push('\'');
                        }
                    }
                    out.push('\'');
                }
            }
            "bytes" => {
                out.push_str("X'");
                out.push_str(&scalar::hex(&scalar::unbase64(cell.get("v")?.as_str()?)?));
                out.push('\'');
            }
            _ => return Err(bad("unsupported SQLite storage class")),
        }
    }
    Ok(())
}
