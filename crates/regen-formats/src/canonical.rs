// SPDX-License-Identifier: Apache-2.0
//! Unique-key JSON, preserving numeric tokens until the schema has checked
//! them. Reject serde's private map keys before any generic deserialization.
use crate::json::{Kind, Node};
use regen_core::{Error, Result};
use serde_json::Value;

fn invalid() -> Error {
    Error::invalid(
        "json_value",
        "use bounded unique-key JSON without private serializer keys",
    )
}
pub(crate) fn json_value(n: &Node<'_>) -> Result<Value> {
    Ok(match &n.kind {
        Kind::Null => Value::Null,
        Kind::Bool(x) => Value::Bool(*x),
        Kind::String(x) if x.len() <= 8 << 20 => Value::String(x.to_string()),
        Kind::Number(x) => Value::Number(x.parse().map_err(|_number| invalid())?),
        Kind::Array(xs) if xs.len() <= 1 << 20 => {
            Value::Array(xs.iter().map(json_value).collect::<Result<_>>()?)
        }
        Kind::Object(fields) if fields.len() <= 1 << 20 => {
            let mut out = serde_json::Map::new();
            for member in fields {
                if member.key.starts_with("$serde_json::private::")
                    || member.key.len() > 8 << 20
                    || out
                        .insert(member.key.to_string(), json_value(&member.value)?)
                        .is_some()
                {
                    return Err(invalid());
                }
            }
            Value::Object(out)
        }
        _ => return Err(invalid()),
    })
}
pub(crate) fn canonical(mut v: Value) -> Result<Vec<u8>> {
    v.sort_all_objects();
    serde_json::to_vec(&v).map_err(|_json| invalid())
}

/// RFC 8785 uses UTF-16 keys and ECMAScript binary64 number spelling.
/// Foundation byte binders instead use the wire reader's integral JSON
/// representation, which also admits exact 64-bit lengths.
pub(crate) fn jcs(v: &Value) -> Result<String> {
    fn write(value: &Value, out: &mut String) -> Result<()> {
        match value {
            Value::Object(o) => {
                let mut fields: Vec<_> = o.iter().collect();
                fields.sort_unstable_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
                out.push('{');
                for (i, (k, x)) in fields.into_iter().enumerate() {
                    if i != 0 {
                        out.push(',');
                    }
                    out.push_str(&serde_json::to_string(k).map_err(|_encoding| invalid())?);
                    out.push(':');
                    write(x, out)?;
                }
                out.push('}');
            }
            Value::Array(xs) => {
                out.push('[');
                for (i, x) in xs.iter().enumerate() {
                    if i != 0 {
                        out.push(',');
                    }
                    write(x, out)?;
                }
                out.push(']');
            }
            Value::Number(n) => {
                let x = n.as_f64().filter(|n| n.is_finite()).ok_or_else(invalid)?;
                if x == 0.0 {
                    out.push('0');
                } else {
                    let repr = serde_json::Number::from_f64(x)
                        .ok_or_else(invalid)?
                        .to_string();
                    let (mantissa, exp) =
                        repr.split_once('e').map_or((repr.as_str(), 0), |(m, e)| {
                            (m, e.parse::<i32>().unwrap_or_default())
                        });
                    if !(1e-6..1e21).contains(&x.abs()) {
                        let mut digits = mantissa.trim_start_matches('-').replace('.', "");
                        let point = mantissa
                            .trim_start_matches('-')
                            .split('.')
                            .next()
                            .unwrap_or_default()
                            .len();
                        let leading = digits.len() - digits.trim_start_matches('0').len();
                        let exponent = exp + i32::try_from(point).map_err(|_int| invalid())?
                            - i32::try_from(leading).map_err(|_int| invalid())?
                            - 1;
                        digits = digits.trim_matches('0').to_owned();
                        if digits.len() > 1 {
                            digits.insert(1, '.');
                        }
                        if x < 0.0 {
                            out.push('-');
                        }
                        out.push_str(&digits);
                        out.push('e');
                        if exponent >= 0 {
                            out.push('+');
                        }
                        out.push_str(&exponent.to_string());
                    } else if exp == 0 {
                        out.push_str(mantissa.strip_suffix(".0").unwrap_or(mantissa));
                    } else {
                        out.push_str(&x.to_string());
                    }
                }
            }
            _ => out.push_str(&value.to_string()),
        }
        Ok(())
    }
    let mut out = String::new();
    write(v, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn canonical_numbers_and_surrogate_pair_order() -> regen_core::Result<()> {
        let v = crate::edit::parse(
            r#"{"\ue000":1.0,"\ud800\udc00":[-0,1e30,1e-6,1e-7,1e20,4.50,2e-3]}"#,
        )?;
        assert_eq!(
            super::jcs(&v)?,
            r#"{"𐀀":[0,1e+30,0.000001,1e-7,100000000000000000000,4.5,0.002],"":1}"#
        );
        Ok(())
    }
}
