// SPDX-License-Identifier: Apache-2.0
use super::{Json as J, Result, bad, budget::JSONB_NODE as NODE, budget::Work, scalar};
use std::collections::BTreeMap;

const SPACE: [char; 4] = [' ', '\n', '\r', '\t'];
enum Frame {
    Array(Vec<J>),
    Object(BTreeMap<String, J>, String),
}
fn node(kind: &str, value: J) -> J {
    J::object([("kind", J::string(kind)), ("value", value)])
}
/// Parse the JSON string at the start of `s` and charge its decoded length.
fn string(s: &mut &str, work: &mut Work) -> Result<String> {
    let mut de = serde_json::Deserializer::from_str(s).into_iter::<String>();
    let v = de
        .next()
        .and_then(std::result::Result::ok)
        .ok_or_else(|| bad("expected JSON string"))?;
    *s = s.split_at(de.byte_offset()).1.trim_start_matches(SPACE);
    work.charge(v.len() as u64)?;
    Ok(v)
}
fn take(s: &mut &str, c: char) -> bool {
    if let Some(t) = s.strip_prefix(c) {
        *s = t.trim_start_matches(SPACE);
        true
    } else {
        false
    }
}
fn key(s: &mut &str, work: &mut Work) -> Result<String> {
    let k = string(s, work)?;
    if !take(s, ':') {
        return Err(bad("expected JSON colon"));
    }
    Ok(k)
}
fn object(m: BTreeMap<String, J>) -> J {
    node(
        "object",
        J::Array(
            m.into_iter()
                .map(|(k, v)| J::object([("key", J::string(k)), ("value", v)]))
                .collect(),
        ),
    )
}
/// Decode JSONB text into its tree, charging each node, string and key to the row's
/// working memory before it is allocated.
pub(super) fn decode(s: &str, work: &mut Work) -> Result<J> {
    let mut s = s.trim_matches(SPACE);
    let mut stack = vec![];
    'value: loop {
        if stack.len() > regen_core::contracts::DB_JSONB_DEPTH_LIMIT {
            return Err(regen_core::Error::new(
                regen_core::contracts::Disposition::LimitExceeded,
                "limit_exceeded",
                format!(
                    "SQL dump conversion: nesting of one JSONB value above {}; this JSONB value must be flatter",
                    regen_core::contracts::DB_JSONB_DEPTH_LIMIT
                ),
            ));
        }
        work.charge(NODE)?;
        let mut v = if take(&mut s, '[') {
            if take(&mut s, ']') {
                node("array", J::Array(vec![]))
            } else {
                stack.push(Frame::Array(vec![]));
                continue;
            }
        } else if take(&mut s, '{') {
            if take(&mut s, '}') {
                object(BTreeMap::new())
            } else {
                let k = key(&mut s, work)?;
                stack.push(Frame::Object(BTreeMap::new(), k));
                continue;
            }
        } else if s.starts_with('"') {
            node("string", J::string(string(&mut s, work)?))
        } else {
            let i = s
                .find(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | ']' | '}'))
                .unwrap_or(s.len());
            let (raw, rest) = s.split_at(i);
            s = rest.trim_start_matches(SPACE);
            match raw {
                "true" | "false" => node("bool", J::Bool(raw == "true")),
                "null" => J::object([("kind", J::string("null"))]),
                _ => {
                    serde_json::from_str::<serde_json::Number>(raw)
                        .map_err(|cause| bad(format!("invalid JSON number: {cause}")))?;
                    let decimal = scalar::decimal(raw)?;
                    scalar::stored_scale(&decimal)?;
                    work.charge(decimal.get("c")?.as_str()?.len() as u64)?;
                    node("decimal", decimal)
                }
            }
        };
        loop {
            v = match stack.pop() {
                None => {
                    if !s.is_empty() {
                        return Err(bad("trailing JSON"));
                    }
                    return Ok(v);
                }
                Some(Frame::Array(mut a)) => {
                    a.push(v);
                    if take(&mut s, ',') {
                        stack.push(Frame::Array(a));
                        continue 'value;
                    }
                    if !take(&mut s, ']') {
                        return Err(bad("unclosed JSON array"));
                    }
                    node("array", J::Array(a))
                }
                Some(Frame::Object(mut m, k)) => {
                    if m.insert(k, v).is_some() {
                        return Err(bad("duplicate JSONB key"));
                    }
                    if take(&mut s, ',') {
                        let k = key(&mut s, work)?;
                        stack.push(Frame::Object(m, k));
                        continue 'value;
                    }
                    if !take(&mut s, '}') {
                        return Err(bad("unclosed JSON object"));
                    }
                    object(m)
                }
            };
        }
    }
}
/// What [`decode`] charges for `tree`, from the decoded tree: the same on every route.
pub(super) fn charge_of(tree: &J) -> Result<u64> {
    let mut total = 0u64;
    let mut stack = vec![tree];
    while let Some(v) = stack.pop() {
        total = total.saturating_add(NODE);
        match v.get("kind")?.as_str()? {
            "string" => total = total.saturating_add(v.get("value")?.as_str()?.len() as u64),
            "decimal" => {
                total = total.saturating_add(v.get("value")?.get("c")?.as_str()?.len() as u64);
            }
            "array" => stack.extend(v.get("value")?.as_array()?),
            "object" => {
                for entry in v.get("value")?.as_array()? {
                    total = total.saturating_add(entry.get("key")?.as_str()?.len() as u64);
                    stack.push(entry.get("value")?);
                }
            }
            _ => {}
        }
    }
    Ok(total)
}
fn quote(s: &str) -> Result<String> {
    serde_json::to_string(s).map_err(|cause| bad(format!("invalid JSON string: {cause}")))
}
pub(super) fn encode(v: &J) -> Result<String> {
    let mut out = String::new();
    let mut stack = vec![];
    let mut current = Some(v);
    loop {
        if let Some(v) = current.take() {
            match v.get("kind")?.as_str()? {
                "null" => out.push_str("null"),
                "bool" => out.push_str(if v.get("value")?.as_bool()? {
                    "true"
                } else {
                    "false"
                }),
                "string" => out.push_str(&quote(v.get("value")?.as_str()?)?),
                "decimal" => {
                    let decimal = v.get("value")?;
                    scalar::stored_scale(decimal)?;
                    out.push_str(&scalar::decimal_text(decimal)?);
                }
                kind @ ("array" | "object") => {
                    let obj = kind == "object";
                    out.push(if obj { '{' } else { '[' });
                    stack.push((obj, v.get("value")?.as_array()?.iter().enumerate()));
                }
                _ => return Err(bad("unexpected JSONB kind")),
            }
        }
        let Some((obj, items)) = stack.last_mut() else {
            return Ok(out);
        };
        if let Some((i, item)) = items.next() {
            if i > 0 {
                out.push(',');
            }
            current = Some(if *obj {
                out.push_str(&quote(item.get("key")?.as_str()?)?);
                out.push(':');
                item.get("value")?
            } else {
                item
            });
        } else {
            out.push(if *obj { '}' } else { ']' });
            stack.pop();
        }
    }
}
