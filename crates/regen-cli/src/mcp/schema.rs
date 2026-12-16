// SPDX-License-Identifier: Apache-2.0
//! The closed subset of JSON Schema the tool input contracts use, applied to
//! the arguments of a call before anything reads them. A contract that uses a
//! keyword outside the subset, or leaves an object open, does not load, so an
//! authored file cannot state a rule this server skips. A contract may define
//! a shape once under `$defs` and name it with `$ref`; `examples` is an
//! annotation and is not applied.
use serde_json::Value;

const KEYWORDS: [&str; 20] = [
    "$schema",
    "$id",
    "title",
    "description",
    "type",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "minItems",
    "maxItems",
    "minLength",
    "maxLength",
    "minimum",
    "maximum",
    "enum",
    "pattern",
    "$defs",
    "$ref",
    "examples",
];
/// Why arguments do not satisfy a contract: their shape, or a size bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Violation {
    Shape,
    Limit { observed: u64, allowed: u64 },
}
/// Where arguments stop satisfying a contract: a pointer made of members the contract names and of indices,
/// and the keyword that failed. A member the contract does not name is reported at its parent, so a fault
/// holds nothing the caller wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fault {
    pub(super) kind: Violation,
    pub(super) pointer: String,
    pub(super) keyword: &'static str,
}
/// The schema a node stands for: itself, or the definition its `$ref` names in the contract.
fn resolved<'a>(root: &'a Value, node: &'a Value) -> Option<&'a Value> {
    match node.get("$ref") {
        None => Some(node),
        Some(name) => root
            .get("$defs")?
            .get(name.as_str()?.strip_prefix("#/$defs/")?),
    }
}

/// One character class of a pattern: its ranges and the least and most repetitions.
type Class = (Vec<(char, char)>, usize, usize);
/// One anchored pattern of the shape the contracts use: character classes, each with an optional `{n}` or `{m,n}`.
fn classes(pattern: &str) -> Option<Vec<Class>> {
    let body: Vec<char> = pattern
        .strip_prefix('^')?
        .strip_suffix('$')?
        .chars()
        .collect();
    let (mut parts, mut at) = (Vec::new(), 0);
    while at < body.len() {
        if body[at] != '[' {
            return None;
        }
        let close = at + body[at..].iter().position(|c| *c == ']')?;
        let (mut ranges, mut inner) = (Vec::new(), at + 1);
        while inner < close {
            if inner + 2 < close && body[inner + 1] == '-' {
                ranges.push((body[inner], body[inner + 2]));
                inner += 3;
            } else {
                ranges.push((body[inner], body[inner]));
                inner += 1;
            }
        }
        at = close + 1;
        let (mut low, mut high) = (1, 1);
        if body.get(at) == Some(&'{') {
            let end = at + body[at..].iter().position(|c| *c == '}')?;
            let bounds: String = body[at + 1..end].iter().collect();
            (low, high) = match bounds.split_once(',') {
                Some((low, high)) => (low.parse().ok()?, high.parse().ok()?),
                None => (bounds.parse().ok()?, bounds.parse().ok()?),
            };
            at = end + 1;
        }
        parts.push((ranges, low, high));
    }
    Some(parts)
}
fn matches(pattern: &str, text: &str) -> bool {
    fn run(parts: &[Class], text: &[char]) -> bool {
        let Some(((ranges, low, high), rest)) = parts.split_first() else {
            return text.is_empty();
        };
        let most = text
            .iter()
            .take(*high)
            .take_while(|c| ranges.iter().any(|(first, last)| first <= *c && *c <= last))
            .count();
        (*low..=most).rev().any(|taken| run(rest, &text[taken..]))
    }
    classes(pattern).is_some_and(|parts| run(&parts, &text.chars().collect::<Vec<_>>()))
}
/// Whether `conforms` applies every keyword of `schema` and every object in it is closed.
pub(super) fn loads(schema: &Value) -> bool {
    fn sound(root: &Value, schema: &Value, top: bool) -> bool {
        let Some(node) = schema.as_object() else {
            return false;
        };
        // A reference stands for its definition and adds at most a description.
        if node.contains_key("$ref") {
            return node.keys().all(|key| key == "$ref" || key == "description")
                && resolved(root, schema).is_some_and(|target| {
                    !target
                        .as_object()
                        .is_some_and(|target| target.contains_key("$ref"))
                });
        }
        let kind = node.get("type").and_then(Value::as_str);
        let each = |key: &str| {
            node.get(key).is_none_or(|members| {
                members.as_object().is_some_and(|members| {
                    members.values().all(|member| sound(root, member, false))
                })
            })
        };
        node.keys().all(|key| KEYWORDS.contains(&key.as_str()))
            && (top
                || !["$defs", "examples", "$schema", "$id"]
                    .iter()
                    .any(|key| node.contains_key(*key)))
            && matches!(
                kind,
                None | Some("object" | "array" | "string" | "integer" | "boolean")
            )
            && (kind != Some("object")
                || node.get("additionalProperties") == Some(&Value::Bool(false)))
            && each("properties")
            && each("$defs")
            && node.get("required").is_none_or(|required| {
                required.as_array().is_some_and(|names| {
                    names.iter().all(|name| {
                        name.as_str().is_some_and(|name| {
                            node.get("properties")
                                .is_some_and(|properties| properties.get(name).is_some())
                        })
                    })
                })
            })
            && node
                .get("items")
                .is_none_or(|items| sound(root, items, false))
            && node.get("enum").is_none_or(Value::is_array)
            && node.get("examples").is_none_or(Value::is_array)
            && node.get("pattern").is_none_or(|pattern| {
                pattern
                    .as_str()
                    .is_some_and(|pattern| classes(pattern).is_some())
            })
            && [
                "minItems",
                "maxItems",
                "minLength",
                "maxLength",
                "minimum",
                "maximum",
            ]
            .iter()
            .all(|key| node.get(*key).is_none_or(|bound| bound.as_u64().is_some()))
    }
    sound(schema, schema, true)
}
/// Hold `value` to `schema`. Members a schema does not name are refused; a size bound that fails is reported apart from a wrong shape.
pub(super) fn conforms(schema: &Value, value: &Value) -> Result<(), Fault> {
    fn held(root: &Value, schema: &Value, value: &Value, pointer: &str) -> Result<(), Fault> {
        let fault = |kind: Violation, keyword: &'static str| Fault {
            kind,
            pointer: pointer.to_owned(),
            keyword,
        };
        let schema = resolved(root, schema).ok_or_else(|| fault(Violation::Shape, "$ref"))?;
        let bound = |key: &str| schema.get(key).and_then(Value::as_u64);
        let within = |size: u64, least: &'static str, most: &'static str| {
            if bound(least).is_some_and(|least| size < least) {
                Err(fault(Violation::Shape, least))
            } else if let Some(allowed) = bound(most).filter(|max| size > *max) {
                Err(fault(
                    Violation::Limit {
                        observed: size,
                        allowed,
                    },
                    most,
                ))
            } else {
                Ok(())
            }
        };
        let typed = match schema.get("type").and_then(Value::as_str) {
            None => true,
            Some("object") => value.is_object(),
            Some("array") => value.is_array(),
            Some("string") => value.is_string(),
            Some("boolean") => value.is_boolean(),
            Some("integer") => value.as_u64().is_some(),
            Some(_) => false,
        };
        if !typed {
            return Err(fault(Violation::Shape, "type"));
        }
        if schema
            .get("enum")
            .and_then(Value::as_array)
            .is_some_and(|allowed| !allowed.contains(value))
        {
            return Err(fault(Violation::Shape, "enum"));
        }
        match value {
            Value::Object(members) => {
                let properties = schema.get("properties").and_then(Value::as_object);
                if schema
                    .get("required")
                    .and_then(Value::as_array)
                    .is_some_and(|required| {
                        required.iter().any(|name| {
                            name.as_str().is_none_or(|name| !members.contains_key(name))
                        })
                    })
                {
                    return Err(fault(Violation::Shape, "required"));
                }
                members.iter().try_for_each(|(name, member)| {
                    held(
                        root,
                        properties
                            .and_then(|properties| properties.get(name))
                            .ok_or_else(|| fault(Violation::Shape, "additionalProperties"))?,
                        member,
                        &format!("{pointer}/{name}"),
                    )
                })
            }
            Value::Array(items) => {
                within(items.len() as u64, "minItems", "maxItems")?;
                items.iter().enumerate().try_for_each(|(index, item)| {
                    schema.get("items").map_or(Ok(()), |each| {
                        held(root, each, item, &format!("{pointer}/{index}"))
                    })
                })
            }
            Value::String(text) => {
                within(text.chars().count() as u64, "minLength", "maxLength")?;
                if schema
                    .get("pattern")
                    .and_then(Value::as_str)
                    .is_some_and(|pattern| !matches(pattern, text))
                {
                    Err(fault(Violation::Shape, "pattern"))
                } else {
                    Ok(())
                }
            }
            Value::Number(number) => within(
                number
                    .as_u64()
                    .ok_or_else(|| fault(Violation::Shape, "type"))?,
                "minimum",
                "maximum",
            ),
            _ => Ok(()),
        }
    }
    held(schema, schema, value, "")
}
