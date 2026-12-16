// SPDX-License-Identifier: Apache-2.0
use super::{Json as J, Result, bad};
use std::fmt::Write as _;

pub(super) fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len().saturating_mul(2));
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}
pub(super) fn unhex(s: &str) -> Result<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return Err(bad("odd hex length"));
    }
    s.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| {
            std::str::from_utf8(p)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .filter(|_| p.iter().all(u8::is_ascii_hexdigit))
                .ok_or_else(|| bad("expected hex byte"))
        })
        .collect()
}
const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
fn regroup(
    input: impl Iterator<Item = Result<u8>>,
    from: u32,
    to: u32,
    mut emit: impl FnMut(u8),
    pad: bool,
) -> Result<()> {
    let (mut acc, mut bits) = (0u32, 0);
    let mask = (1u32 << to) - 1;
    for v in input {
        acc = (acc << from) | u32::from(v?);
        bits += from;
        while bits >= to {
            bits -= to;
            emit(((acc >> bits) & mask).to_le_bytes()[0]);
        }
    }
    if pad && bits > 0 {
        emit(((acc << (to - bits)) & mask).to_le_bytes()[0]);
    }
    Ok(())
}
#[cfg(test)]
pub(super) fn bytes_cell(bytes: &[u8]) -> Result<J> {
    base64_cell(bytes.iter().copied().map(Ok), bytes.len())
}
/// The bytes of hex text as a cell, encoded straight into base64 without the bytes between.
pub(super) fn hex_cell(s: &str) -> Result<J> {
    if !s.len().is_multiple_of(2) {
        return Err(bad("odd hex length"));
    }
    base64_cell(
        s.as_bytes().as_chunks::<2>().0.iter().map(|p| {
            std::str::from_utf8(p)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .filter(|_| p.iter().all(u8::is_ascii_hexdigit))
                .ok_or_else(|| bad("expected hex byte"))
        }),
        s.len() / 2,
    )
}
fn base64_cell(bytes: impl Iterator<Item = Result<u8>>, length: usize) -> Result<J> {
    let mut s = String::new();
    s.try_reserve_exact(length.div_ceil(3).saturating_mul(4))
        .map_err(|_reserve| crate::limit())?;
    regroup(
        bytes,
        8,
        6,
        |v| {
            s.push(char::from(match v {
                0..=25 => b'A' + v,
                26..=51 => b'a' + (v - 26),
                52..=61 => b'0' + (v - 52),
                62 => b'+',
                _ => b'/',
            }));
        },
        true,
    )?;
    while !s.len().is_multiple_of(4) {
        s.push('=');
    }
    Ok(tag("bytes", J::string(s)))
}
pub(super) fn unbase64(s: &str) -> Result<Vec<u8>> {
    let mut out = vec![];
    regroup(
        s.trim_end_matches('=').bytes().map(|b| {
            ABC.iter()
                .position(|v| *v == b)
                .and_then(|v| u8::try_from(v).ok())
                .ok_or_else(|| bad("invalid base64"))
        }),
        6,
        8,
        |v| out.push(v),
        false,
    )?;
    Ok(out)
}
pub(super) fn tag(t: &str, v: J) -> J {
    J::object([("t", J::string(t)), ("v", v)])
}
/// Reuse the two-field scalar and its short string across adjacent rows.
/// Drop large buffers so different columns cannot retain a row's worth each.
pub(super) fn set_string(cell: &mut J, kind: &str, text: &str) {
    if let J::Object(map) = cell
        && map.len() == 2
        && matches!(map.get("t"), Some(J::String(t)) if t == kind)
        && let Some(J::String(s)) = map.get_mut("v")
        && s.capacity() <= 4096
    {
        s.clear();
        s.push_str(text);
    } else {
        *cell = tag(kind, J::string(text));
    }
}

pub(super) fn null() -> J {
    J::object([("t", J::string("null"))])
}
fn integer(s: &str) -> Result<i64> {
    s.parse()
        .map_err(|cause| bad(format!("invalid integer: {cause}")))
}

pub(super) fn stored_scale(v: &J) -> Result<()> {
    if v.get("e")?.as_i64()? > 0 {
        return Err(bad(
            "PostgreSQL stores this positive exponent at scale zero",
        ));
    }
    Ok(())
}
pub(super) fn decimal(s: &str) -> Result<J> {
    let (mant, exp) = if let Some((m, e)) = s.split_once(['E', 'e']) {
        (m, integer(e)?)
    } else {
        (s, 0)
    };
    let unsigned = mant.trim_start_matches(['-', '+']);
    if mant.len() - unsigned.len() > 1 {
        return Err(bad("invalid decimal sign"));
    }
    let (whole, frac) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(bad("invalid decimal"));
    }
    let digits = format!("{whole}{frac}");
    let compact = digits.trim_start_matches('0');
    let c = if compact.is_empty() {
        "0".into()
    } else if mant.starts_with('-') {
        format!("-{compact}")
    } else {
        compact.into()
    };
    let e = exp
        .checked_sub(i64::try_from(frac.len()).map_err(|_overflow| crate::limit())?)
        .ok_or_else(crate::limit)?;
    Ok(J::object([("c", J::string(c)), ("e", J::Integer(e))]))
}
fn leap(y: i64) -> bool {
    y.rem_euclid(4) == 0 && (y.rem_euclid(100) != 0 || y.rem_euclid(400) == 0)
}
/// An unsigned field of `min` to `max` ASCII digits: no sign, space or other spelling, so
/// that what is accepted means what PostgreSQL reads.
fn field(s: &str, min: usize, max: usize, what: &str) -> Result<i64> {
    if !(min..=max).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad(format!(
            "expected {what} as {min} to {max} digits, found {s:?}; this spelling is not read"
        )));
    }
    integer(s)
}
/// PostgreSQL's first date, 4714-11-24 BC, and last, 5874897-12-31, as day numbers.
const FIRST_DAY: i64 = -2_451_545;
const LAST_DAY: i64 = 2_145_031_948;
/// PostgreSQL's last timestamp day, 294276-12-31.
const TIMESTAMP_LAST_DAY: i64 = 106_751_982;
// Gregorian 400-year eras, March origin; day 730425 is 2000-01-01.
fn days(s: &str, bc: bool) -> Result<i64> {
    let mut parts = s.split('-');
    // A year of fewer than four digits PostgreSQL reads with its own century rules.
    let mut y = field(parts.next().unwrap_or(""), 4, 7, "a year")?;
    let m = field(parts.next().unwrap_or(""), 1, 2, "a month")?;
    let d = field(parts.next().unwrap_or(""), 1, 2, "a day")?;
    if y < 1 || parts.next().is_some() {
        return Err(bad("invalid ISO year"));
    }
    if bc {
        y = 1 - y;
    }
    if !(1..=12).contains(&m)
        || d < 1
        || d > match m {
            2 => 28 + i64::from(leap(y)),
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    {
        return Err(bad("invalid ISO date"));
    }
    y -= i64::from(m <= 2);
    let yy = y.rem_euclid(400);
    let mm = if m <= 2 { m + 9 } else { m - 3 };
    let day = y.div_euclid(400) * 146_097 + 365 * yy + yy / 4 - yy / 100 + (153 * mm + 2) / 5 + d
        - 1
        - 730_425;
    if !(FIRST_DAY..=LAST_DAY).contains(&day) {
        return Err(bad(
            "date outside PostgreSQL's range, 4714-11-24 BC to 5874897-12-31",
        ));
    }
    Ok(day)
}
/// A UTC offset after its sign, as PostgreSQL reads it: `HH`, `HH:MM`, `HH:MM:SS`, or four
/// digits `HHMM`. Other compact widths PostgreSQL reads by rules of its own, so they are not read.
fn offset(o: &str) -> Result<i64> {
    let (h, m, sec) = if o.contains(':') {
        let mut parts = o.split(':');
        let h = field(parts.next().unwrap_or(""), 1, 2, "offset hours")?;
        let m = field(parts.next().unwrap_or(""), 2, 2, "offset minutes")?;
        let sec = match parts.next() {
            Some(s) => field(s, 2, 2, "offset seconds")?,
            None => 0,
        };
        if parts.next().is_some() {
            return Err(bad("invalid UTC offset"));
        }
        (h, m, sec)
    } else if o.len() == 4 {
        let (h, m) = o.split_at(2);
        (
            field(h, 2, 2, "offset hours")?,
            field(m, 2, 2, "offset minutes")?,
            0,
        )
    } else {
        (
            field(o, 1, 2, "offset hours as HH, HH:MM, HH:MM:SS or HHMM")?,
            0,
            0,
        )
    };
    if !(0..16).contains(&h) || !(0..60).contains(&m) || !(0..60).contains(&sec) {
        return Err(bad("invalid UTC offset"));
    }
    Ok(h * 3600 + m * 60 + sec)
}
fn iso(day: i64) -> (String, &'static str) {
    let z = day + 730_425;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yy = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yy + yy / 4 - yy / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = era * 400 + yy + i64::from(m <= 2);
    (
        format!("{:04}-{m:02}-{d:02}", if y <= 0 { 1 - y } else { y }),
        if y <= 0 { " BC" } else { "" },
    )
}
const DAY: i64 = 86_400_000_000;
fn time(s: &str, zone: bool) -> Result<i64> {
    let (s, bc) = s.strip_suffix(" BC").map_or((s, false), |s| (s, true));
    let (date, clock) = s
        .split_once(' ')
        .ok_or_else(|| bad("expected ISO timestamp"))?;
    let (clock, offset) = if zone {
        let split = clock
            .find(['+', '-'])
            .ok_or_else(|| bad("expected numeric UTC offset"))?;
        let (clock, offset_text) = clock.split_at(split);
        let (sign, offset_text) = offset_text.split_at(1);
        (
            clock,
            (if sign == "-" { -1 } else { 1 }) * offset(offset_text)?,
        )
    } else {
        (clock, 0)
    };
    let mut parts = clock.split(':');
    let h = field(parts.next().unwrap_or(""), 1, 2, "hours")?;
    let m = field(parts.next().unwrap_or(""), 1, 2, "minutes")?;
    let s = parts.next().unwrap_or("");
    let (s, f) = s.split_once('.').unwrap_or((s, ""));
    let sec = field(s, 1, 2, "seconds")?;
    if !(0..24).contains(&h)
        || !(0..60).contains(&m)
        || !(0..60).contains(&sec)
        || parts.next().is_some()
        || f.len() > 6
        || !f.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad("invalid ISO clock"));
    }
    let frac = f
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(6)
        .fold(0i64, |n, b| n * 10 + i64::from(b - b'0'));
    let day = days(date, bc)?;
    if day > TIMESTAMP_LAST_DAY {
        return Err(bad(
            "timestamp outside PostgreSQL's range, which ends at 294276-12-31",
        ));
    }
    i64::try_from(
        i128::from(day) * i128::from(DAY)
            + i128::from((h * 3600 + m * 60 + sec - offset) * 1_000_000 + frac),
    )
    .map_err(|cause| bad(format!("timestamp out of range: {cause}")))
}
/// One PostgreSQL value from its text; the caller has charged the text, and a JSONB value's
/// tree is charged to `work` as it is decoded.
pub(super) fn pg_cell(s: &str, ty: &J, work: &mut super::budget::Work) -> Result<J> {
    let n = ty.get("name")?.as_str()?;
    Ok(match n {
        "bool" => tag(
            "bool",
            J::Bool(match s {
                "t" | "true" => true,
                "f" | "false" => false,
                _ => return Err(bad("invalid boolean")),
            }),
        ),
        "int2" | "int4" | "int8" => tag("int", J::string(integer(s)?.to_string())),
        "numeric" => {
            if let Some(v) = nonfinite(s) {
                return Ok(v);
            }
            let mut v = decimal(s)?;
            if ty.get("scale")? == &J::Null {
                stored_scale(&v)?;
            }
            if let J::Object(m) = &mut v {
                if let J::Integer(scale) = ty.get("scale")?
                    && *scale < 0
                    && m.get("e") == Some(&J::Integer(0))
                {
                    let c = m
                        .get("c")
                        .ok_or_else(|| bad("decimal coefficient"))?
                        .as_str()?;
                    let n = usize::try_from(-scale).map_err(|_overflow| crate::limit())?;
                    let c = if c == "0" {
                        "0"
                    } else {
                        let (coefficient, zeros) = c.split_at(c.len().saturating_sub(n));
                        if coefficient.is_empty()
                            || zeros.len() != n
                            || !zeros.bytes().all(|b| b == b'0')
                        {
                            return Err(bad("invalid negative scale"));
                        }
                        coefficient
                    };
                    m.insert("c".into(), J::string(c));
                    m.insert("e".into(), J::Integer(-scale));
                }
                m.insert("t".into(), J::string("decimal"));
            }
            v
        }
        "float4" | "float8" => float(s, n == "float4")?,
        "text" | "varchar" => tag("text", J::string(s)),
        "uuid" | "json" => tag(n, J::string(s)),
        "jsonb" => tag(n, super::jsonb::decode(s, work)?),
        "bytea" => hex_cell(
            s.strip_prefix("\\x")
                .ok_or_else(|| bad("expected hex bytea"))?,
        )?,
        "date" => {
            let (s, bc) = s.strip_suffix(" BC").map_or((s, false), |s| (s, true));
            J::object([
                ("t", J::string(n)),
                ("days", J::string(days(s, bc)?.to_string())),
            ])
        }
        "timestamp" | "timestamptz" => J::object([
            ("t", J::string(if n == "timestamp" { n } else { "instant" })),
            ("us", J::string(time(s, n == "timestamptz")?.to_string())),
        ]),
        _ => return Err(bad("unsupported PostgreSQL type")),
    })
}
pub(super) fn float(s: &str, small: bool) -> Result<J> {
    let bits = if small {
        format!(
            "{:08x}",
            s.parse::<f32>()
                .map_err(|cause| bad(format!("invalid real: {cause}")))?
                .to_bits()
        )
    } else {
        format!(
            "{:016x}",
            s.parse::<f64>()
                .map_err(|cause| bad(format!("invalid double: {cause}")))?
                .to_bits()
        )
    };
    Ok(J::object([
        ("t", J::string("float")),
        ("width", J::Integer(if small { 32 } else { 64 })),
        ("bits", J::string(bits)),
    ]))
}
pub(super) fn plain(v: &J) -> Result<String> {
    let t = v.get("t")?.as_str()?;
    Ok(match t {
        "bool" => v.get("v")?.as_bool()?.to_string(),
        "int" | "text" | "json" | "uuid" | NONFINITE => v.get("v")?.as_str()?.into(),
        "bytes" => format!("\\x{}", hex(&unbase64(v.get("v")?.as_str()?)?)),
        "decimal" => positional(v)?,
        "jsonb" => super::jsonb::encode(v.get("v")?)?,
        "float" => {
            let bits = v.get("bits")?.as_str()?;
            let s = if v.get("width")?.as_i64()? == 32 {
                let b = u32::from_str_radix(bits, 16)
                    .map_err(|cause| bad(format!("bad float bits: {cause}")))?;
                format!("{:?}", f32::from_bits(b))
            } else {
                let b = u64::from_str_radix(bits, 16)
                    .map_err(|cause| bad(format!("bad double bits: {cause}")))?;
                format!("{:?}", f64::from_bits(b))
            };
            match s.as_str() {
                "inf" => "Infinity".into(),
                "-inf" => "-Infinity".into(),
                _ => s,
            }
        }
        "date" => {
            let (s, bc) = iso(integer(v.get("days")?.as_str()?)?);
            format!("{s}{bc}")
        }
        "timestamp" | "instant" => {
            let us = integer(v.get("us")?.as_str()?)?;
            let (s, bc) = iso(us.div_euclid(DAY));
            let r = us.rem_euclid(DAY);
            format!(
                "{s} {:02}:{:02}:{:02}.{:06}{}{bc}",
                r / 3_600_000_000,
                r / 60_000_000 % 60,
                r / 1_000_000 % 60,
                r % 1_000_000,
                if t == "instant" { "+00" } else { "" }
            )
        }
        _ => return Err(bad("unknown scalar")),
    })
}
/// Coefficient and exponent, the spelling of a number inside JSONB text.
pub(super) fn decimal_text(v: &J) -> Result<String> {
    Ok(format!(
        "{}e{}",
        v.get("c")?.as_str()?,
        v.get("e")?.as_i64()?
    ))
}
/// The positional spelling of a finite decimal with its scale, as PostgreSQL prints it:
/// `3.140`, `-0.001`, `0.000`; a positive exponent appends zeros.
pub(super) fn positional(v: &J) -> Result<String> {
    let coefficient = v.get("c")?.as_str()?;
    let exponent = v.get("e")?.as_i64()?;
    let (sign, digits) = coefficient
        .strip_prefix('-')
        .map_or(("", coefficient), |rest| ("-", rest));
    if exponent >= 0 {
        if digits == "0" {
            return Ok("0".into());
        }
        let zeros = usize::try_from(exponent).map_err(|_overflow| crate::limit())?;
        return Ok(format!("{sign}{digits}{}", "0".repeat(zeros)));
    }
    let scale = usize::try_from(exponent.unsigned_abs()).map_err(|_overflow| crate::limit())?;
    let (whole, fraction) = if digits.len() > scale {
        let (whole, fraction) = digits.split_at(digits.len() - scale);
        (whole.to_owned(), fraction.to_owned())
    } else {
        (
            "0".to_owned(),
            format!("{}{digits}", "0".repeat(scale - digits.len())),
        )
    };
    Ok(format!("{sign}{whole}.{fraction}"))
}
/// The tag of a PostgreSQL numeric that is not a finite decimal. The capture profile has no
/// such cell; it exists only in the dump's row model.
pub const NONFINITE: &str = "decimal-nonfinite";
pub(super) fn nonfinite(s: &str) -> Option<J> {
    matches!(s, "NaN" | "Infinity" | "-Infinity").then(|| tag(NONFINITE, J::string(s)))
}
