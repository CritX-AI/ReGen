// SPDX-License-Identifier: Apache-2.0
//! Instance-independent condition syntax admission; no catalog-wide assumptions.
use super::*;
use regen_core::contracts::Disposition;

pub(super) struct Form<'a> {
    pub(super) minimum: Option<i64>,
    pub(super) maximum: Option<i64>,
    pub(super) kind: Option<&'a str>,
    pub(super) pattern: Option<Pattern<'a>>,
}

fn unsupported(code: &'static str, message: &'static str) -> Error {
    Error::new(Disposition::Unsupported, code, message)
}

pub(super) fn form(schema: &Value) -> Result<Form<'_>> {
    let object = schema
        .as_object()
        .ok_or_else(|| unsupported("schema_shape", "schema must be an object or boolean"))?;
    for key in object.keys() {
        if ![
            "$ref",
            "$id",
            "$schema",
            "$defs",
            "description",
            "$comment",
            "type",
            "properties",
            "required",
            "additionalProperties",
            "items",
            "prefixItems",
            "minItems",
            "maxItems",
            "uniqueItems",
            "minProperties",
            "maxProperties",
            "minimum",
            "maximum",
            "minLength",
            "maxLength",
            "pattern",
            "oneOf",
            "allOf",
            "if",
            "then",
            "else",
            "enum",
            "const",
        ]
        .contains(&key.as_str())
        {
            return Err(Error::new(Disposition::Unsupported, "schema_keyword", key));
        }
    }
    for key in [
        "$ref",
        "$id",
        "$schema",
        "description",
        "$comment",
        "type",
        "pattern",
    ] {
        if schema.get(key).is_some_and(|value| !value.is_string()) {
            return Err(unsupported(
                "schema_shape",
                "unsupported schema keyword shape",
            ));
        }
    }
    let bound = |key| {
        schema
            .get(key)
            .map(|value| {
                signed_integer(value).ok_or_else(|| {
                    unsupported(
                        "schema_numeric_profile",
                        "numeric bounds require exact safe signed integers",
                    )
                })
            })
            .transpose()
    };
    let minimum = bound("minimum")?;
    let maximum = bound("maximum")?;
    for key in [
        "minLength",
        "maxLength",
        "minItems",
        "maxItems",
        "minProperties",
        "maxProperties",
    ] {
        if schema
            .get(key)
            .is_some_and(|value| value.as_u64().is_none())
        {
            return Err(unsupported(
                "schema_numeric_profile",
                "schema bounds require unsigned exact counter integers",
            ));
        }
    }
    if schema
        .get("uniqueItems")
        .is_some_and(|value| !value.is_boolean())
        || ["oneOf", "allOf", "enum", "required", "prefixItems"]
            .iter()
            .any(|key| schema.get(*key).is_some_and(|value| !value.is_array()))
        || ["properties", "$defs"]
            .iter()
            .any(|key| schema.get(*key).is_some_and(|value| !value.is_object()))
        || ["items", "additionalProperties", "if", "then", "else"]
            .iter()
            .any(|key| {
                schema
                    .get(*key)
                    .is_some_and(|value| !value.is_object() && !value.is_boolean())
            })
        || ["oneOf", "allOf", "enum"].iter().any(|key| {
            schema
                .get(*key)
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty)
        })
        || schema
            .get("required")
            .and_then(Value::as_array)
            .is_some_and(|names| names.iter().any(|name| !name.is_string()))
    {
        return Err(unsupported(
            "schema_shape",
            "malformed offline schema shape",
        ));
    }
    if schema.get("$ref").is_some()
        && object.keys().any(|key| {
            !["$ref", "$id", "$schema", "$defs", "description", "$comment"].contains(&key.as_str())
        })
    {
        return Err(unsupported(
            "schema_ref_siblings",
            "reference siblings outside the supported frozen subset",
        ));
    }
    let kind = schema.get("type").and_then(Value::as_str);
    if kind.is_some_and(|kind| {
        !["object", "array", "string", "boolean", "null", "integer"].contains(&kind)
    }) {
        return Err(unsupported(
            "schema_type",
            "unsupported offline schema type",
        ));
    }
    let pattern = schema
        .get("pattern")
        .and_then(Value::as_str)
        .map(Pattern::parse)
        .transpose()?;
    Ok(Form {
        minimum,
        maximum,
        kind,
        pattern,
    })
}

pub(super) enum Pattern<'a> {
    Digest,
    HexBytes,
    TableId,
    Id,
    Version,
    PortablePath,
    FileName,
    MediaType,
    JsonPointer,
    Digits { empty: bool },
    Prefix(&'a str),
}
impl<'a> Pattern<'a> {
    fn parse(pattern: &'a str) -> Result<Self> {
        Ok(match pattern {
            "^[0-9a-f]{64}$" | "^[a-f0-9]{64}$" => Self::Digest,
            "^([0-9a-f]{2})*$" => Self::HexBytes,
            "^table-[0-9a-f]{64}$" => Self::TableId,
            "^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$" => Self::Id,
            r"^[0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9.-]+)?$" => Self::Version,
            r"^(?!/)(?!.*(?:^|/)\.{1,2}(?:/|$))(?!.*//)(?!.*[\\:\x00])[A-Za-z0-9._@+/-]+$" => {
                Self::PortablePath
            }
            r"^[^/\\\x00-\x1f\x7f]*$" => Self::FileName,
            r"^[a-z0-9][a-z0-9!#$&^_.+-]*/[a-z0-9][a-z0-9!#$&^_.+-]*$" => Self::MediaType,
            r"^(?:/(?:[^~/]|~[01])*)*$" => Self::JsonPointer,
            "^[0-9]+$" => Self::Digits { empty: false },
            "^([0-9]+)?$" => Self::Digits { empty: true },
            _ => match pattern.strip_prefix('^').filter(|prefix| {
                !prefix
                    .bytes()
                    .any(|byte| b"\\.^$|?*+()[]{}".contains(&byte))
            }) {
                Some(prefix) => Self::Prefix(prefix),
                None => {
                    return Err(unsupported(
                        "schema_pattern",
                        "unsupported offline schema pattern",
                    ));
                }
            },
        })
    }
    pub(super) fn matches(&self, value: &str) -> bool {
        match self {
            Self::Digest => regen_core::valid_digest(value),
            Self::HexBytes => {
                value.len().is_multiple_of(2)
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            }
            Self::TableId => value
                .strip_prefix("table-")
                .is_some_and(regen_core::valid_digest),
            Self::Id => regen_core::valid_id(value),
            Self::Version => regen_core::valid_version(value),
            Self::PortablePath => regen_core::portable_path(value),
            Self::FileName => !value
                .chars()
                .any(|c| c == '/' || c == '\\' || (c as u32) < 32 || c == '\u{7f}'),
            Self::MediaType => {
                let token = |text: &str| {
                    !text.is_empty()
                        && text.as_bytes()[0].is_ascii_alphanumeric()
                        && text.bytes().all(|byte| {
                            byte.is_ascii_lowercase()
                                || byte.is_ascii_digit()
                                || b"!#$&^_.+-".contains(&byte)
                        })
                };
                value
                    .split_once('/')
                    .is_some_and(|(a, b)| token(a) && token(b))
            }
            Self::JsonPointer => {
                value.is_empty()
                    || (value.starts_with('/')
                        && value
                            .as_bytes()
                            .windows(2)
                            .all(|p| p[0] != b'~' || p[1] == b'0' || p[1] == b'1')
                        && !value.ends_with('~'))
            }
            Self::Digits { empty } => {
                (*empty || !value.is_empty()) && value.bytes().all(|byte| byte.is_ascii_digit())
            }
            Self::Prefix(prefix) => value.starts_with(prefix),
        }
    }
}

/// The immutable compiled catalog may contain data-codec patterns outside the
/// control subset. Only the presence of conditions is indexed here, not support
/// for every unused definition. Literal const/enum bodies are never schemas.
pub(super) fn has_conditions(schema: &Value) -> bool {
    schema.get("if").is_some()
        || ["$defs", "properties"].iter().any(|key| {
            schema
                .get(*key)
                .and_then(Value::as_object)
                .is_some_and(|children| children.values().any(has_conditions))
        })
        || ["oneOf", "allOf", "prefixItems"].iter().any(|key| {
            schema
                .get(*key)
                .and_then(Value::as_array)
                .is_some_and(|children| children.iter().any(has_conditions))
        })
        || ["items", "additionalProperties", "then", "else"]
            .iter()
            .any(|key| schema.get(*key).is_some_and(has_conditions))
}

impl Schemas {
    /// Once per supplied-value/stream entry, before instance mismatches can
    /// select an else branch. Fixed stack storage; no schema or value clones.
    pub(super) fn validate_conditions(
        &self,
        root: &Value,
        schema: &Value,
        references: &[NamedSchema],
    ) -> Result<()> {
        let mut active = [(std::ptr::null::<Value>(), false); 129];
        let mut work = 1_000_000u64;
        self.condition_at(root, schema, references, 0, false, &mut active, &mut work)
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: recursive schema walk carrying its traversal state"
    )]
    fn condition_at(
        &self,
        root: &Value,
        schema: &Value,
        references: &[NamedSchema],
        depth: usize,
        predicate: bool,
        active: &mut [(*const Value, bool); 129],
        work: &mut u64,
    ) -> Result<()> {
        if depth > 128 || *work == 0 {
            return Err(Error::limit("condition schema traversal"));
        }
        *work -= 1;
        if !predicate && std::ptr::eq(root, self.root) && !self.common_conditions {
            return Ok(());
        }
        let pointer = schema as *const Value;
        if active[..depth]
            .iter()
            .any(|(known, strict)| *known == pointer && (*strict || !predicate))
        {
            return Ok(()); // Recursive declaration, not a value-validation verdict.
        }
        active[depth] = (pointer, predicate);
        if schema.is_boolean() {
            return Ok(());
        }
        let object = schema
            .as_object()
            .ok_or_else(|| unsupported("schema_shape", "schema must be an object or boolean"))?;
        if predicate || object.contains_key("$ref") {
            form(schema)?;
        }
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let (selected, target) = self.reference(root, reference, references)?;
            return self.condition_at(
                selected,
                target,
                references,
                depth + 1,
                predicate,
                active,
                work,
            );
        }
        // $defs are reached only by an actual $ref. Do not reject unrelated
        // data-codec definitions or interpret literal artifact data as syntax.
        if let Some(properties) = schema.get("properties") {
            for child in properties
                .as_object()
                .ok_or_else(|| unsupported("schema_shape", "schema map shape"))?
                .values()
            {
                self.condition_at(root, child, references, depth + 1, predicate, active, work)?;
            }
        }
        for key in ["items", "additionalProperties", "then", "else"] {
            if let Some(child) = schema.get(key) {
                self.condition_at(root, child, references, depth + 1, predicate, active, work)?;
            }
        }
        for key in ["oneOf", "allOf", "prefixItems"] {
            if let Some(children) = schema.get(key) {
                for child in children
                    .as_array()
                    .ok_or_else(|| unsupported("schema_shape", "schema sequence shape"))?
                {
                    self.condition_at(root, child, references, depth + 1, predicate, active, work)?;
                }
            }
        }
        if let Some(condition) = schema.get("if") {
            self.condition_at(root, condition, references, depth + 1, true, active, work)?;
        }
        Ok(())
    }
}
