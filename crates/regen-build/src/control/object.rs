// SPDX-License-Identifier: Apache-2.0
//! Closed object reports keep their exact wire carrier and decode array rows
//! independently. Whole-value constraints retain the ordinary bounded decoder.
use super::*;
use regen_core::{Cancellation, contracts::Disposition};
use serde_json::value::RawValue;
use std::collections::BTreeMap;

// Covers the borrowed-value map's nodes, splits and per-entry bookkeeping;
// the separate wire envelope covers decoded keys and serde escape scratch.
const FIELD_STORAGE: u64 = 1024;
type Fields<'a> = BTreeMap<String, &'a RawValue>;

fn fields<'a>(bytes: &'a [u8], maximum: u64) -> Result<Fields<'a>> {
    struct Frame(u64);
    impl<'de> Visitor<'de> for Frame {
        type Value = Fields<'de>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("bounded duplicate-free report object")
        }
        fn visit_map<A: MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut fields = BTreeMap::new();
            while let Some(key) = map.next_key::<String>()? {
                if fields.len() as u64 >= self.0 {
                    return Err(serde::de::Error::custom(
                        "object report framing storage/count",
                    ));
                }
                if key.contains('\0')
                    || fields.contains_key(&key)
                    || [
                        "$serde_json::private::Number",
                        "$serde_json::private::RawValue",
                    ]
                    .contains(&key.as_str())
                {
                    return Err(serde::de::Error::custom(
                        "duplicate/NUL/reserved control key",
                    ));
                }
                fields.insert(key, map.next_value::<&'de RawValue>()?);
            }
            Ok(fields)
        }
    }
    let mut parser = serde_json::Deserializer::from_slice(bytes);
    let fields = serde::Deserializer::deserialize_map(&mut parser, Frame(maximum))
        .map_err(|error| protocol(error.to_string()))?;
    parser.end().map_err(|error| protocol(error.to_string()))?;
    Ok(fields)
}

fn annotation(key: &str) -> bool {
    ["$id", "$schema", "$defs", "description", "$comment"].contains(&key)
}
fn object_schema(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str) == Some("object")
        && schema.get("additionalProperties") == Some(&Value::Bool(false))
        && schema.as_object().is_some_and(|object| {
            object.keys().all(|key| {
                annotation(key)
                    || [
                        "type",
                        "additionalProperties",
                        "properties",
                        "required",
                        "minProperties",
                        "maxProperties",
                    ]
                    .contains(&key.as_str())
            })
        })
}
fn rowwise_array(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str) == Some("array")
        && schema
            .get("uniqueItems")
            .is_none_or(|value| value == &Value::Bool(false))
        && schema.as_object().is_some_and(|object| {
            object.keys().all(|key| {
                annotation(key)
                    || [
                        "type",
                        "items",
                        "prefixItems",
                        "minItems",
                        "maxItems",
                        "uniqueItems",
                    ]
                    .contains(&key.as_str())
            })
        })
}
fn disjoint_schema(schema: &Value) -> bool {
    schema
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind != "object")
        && ["oneOf", "allOf", "if", "then", "else"]
            .iter()
            .all(|key| schema.get(*key).is_none())
}

fn admit_object_fields(
    schema: &Value,
    fields: &Fields<'_>,
    properties: Option<&serde_json::Map<String, Value>>,
) -> Result<()> {
    if schema
        .get("required")
        .and_then(Value::as_array)
        .is_some_and(|names| {
            names
                .iter()
                .any(|name| name.as_str().is_none_or(|name| !fields.contains_key(name)))
        })
        || fields
            .keys()
            .any(|key| !properties.is_some_and(|properties| properties.contains_key(key)))
        || schema
            .get("minProperties")
            .and_then(Value::as_u64)
            .is_some_and(|n| (fields.len() as u64) < n)
        || schema
            .get("maxProperties")
            .and_then(Value::as_u64)
            .is_some_and(|n| fields.len() as u64 > n)
    {
        return Err(protocol("schema object fields/count"));
    }
    Ok(())
}

impl Schemas {
    fn report_schema<'a>(
        &'a self,
        mut root: &'a Value,
        mut schema: &'a Value,
        references: &'a [NamedSchema],
        mut depth: u64,
    ) -> Result<(&'a Value, &'a Value, u64)> {
        loop {
            if depth > 128 {
                return Err(Error::limit("schema reference depth"));
            }
            if schema.is_boolean() {
                return Ok((root, schema, depth));
            }
            condition::form(schema)?;
            let Some(reference) = schema.get("$ref").and_then(Value::as_str) else {
                return Ok((root, schema, depth));
            };
            (root, schema) = self.reference(root, reference, references)?;
            depth += 1;
        }
    }

    /// False requests the existing bounded whole-value parser. Only pure unions
    /// of decomposable closed objects (and type-disjoint alternatives) stream.
    pub(crate) fn supplied_object_bytes(
        &self,
        root: &Value,
        bytes: &[u8],
        references: &[NamedSchema],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
            return Ok(false);
        }
        crate::check_cancel(cancel)?;
        let (base, schema, depth) = self.report_schema(root, root, references, 0)?;
        let mut branches = Vec::new();
        if schema
            .as_object()
            .is_some_and(|object| object.keys().all(|key| annotation(key) || key == "oneOf"))
        {
            let Some(union) = schema.get("oneOf").and_then(Value::as_array) else {
                return Ok(false);
            };
            if union.is_empty() || union.len() > 1024 {
                return Ok(false);
            }
            let storage = (union.len() * 3 * size_of::<(&Value, &Value, u64)>()) as u64;
            if storage > limits.memory_bytes / 8 {
                return Err(Error::limit("object report schema branches"));
            }
            branches
                .try_reserve_exact(union.len())
                .map_err(|_| Error::limit("object report schema branches"))?;
            for branch in union {
                branches.push(self.report_schema(base, branch, references, depth + 1)?);
            }
        } else {
            branches.push((base, schema, depth));
        }
        for (_, branch, _) in &branches {
            if !object_schema(branch) && !disjoint_schema(branch) {
                return Ok(false);
            }
        }
        self.validate_conditions(base, schema, references)?;
        if bytes.len() as u64 > limits.control_bytes {
            return Err(Error::limit("object report wire bytes"));
        }
        // Reserve the original wire plus string/key/escape scratch before any
        // framing allocation. Container storage is charged separately below.
        let retained = (bytes.len() as u64)
            .checked_mul(8)
            .and_then(|bytes| {
                bytes.checked_add(
                    (branches.capacity() * 3 * size_of::<(&Value, &Value, u64)>()) as u64,
                )
            })
            .filter(|bytes| *bytes < limits.memory_bytes / 2)
            .ok_or_else(|| Error::limit("object report wire storage"))?;
        let maximum = ((limits.memory_bytes / 2 - retained) / FIELD_STORAGE).min(limits.units);
        let fields = fields(bytes, maximum)?;
        let retained = retained + fields.len() as u64 * FIELD_STORAGE;
        let mut matches = 0;
        for (base, branch, depth) in branches {
            crate::check_cancel(cancel)?;
            if !object_schema(branch) {
                continue;
            } // Explicit non-object type.
            match self.report_object(
                (base, branch, depth),
                &fields,
                references,
                limits,
                retained,
                cancel,
            ) {
                Ok(_) => matches += 1,
                Err(error) if error.disposition == Disposition::ProtocolError => (),
                Err(error) => return Err(error),
            }
        }
        if matches != 1 {
            return Err(protocol("schema object branch mismatch"));
        }
        crate::check_cancel(cancel)?;
        Ok(true)
    }

    /// Decode small leaves normally. A plan node or resource set can contain
    /// the entire site's inventory; frame its closed object before visiting
    /// the child arrays rather than materializing all their rows at once.
    fn report_field(
        &self,
        selected: (&Value, &Value, u64),
        bytes: &[u8],
        references: &[NamedSchema],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<u64> {
        let (root, schema, depth) = selected;
        if bytes.len() > 65_536 && bytes.first() == Some(&b'{') {
            let selected = self.report_schema(root, schema, references, depth)?;
            if object_schema(selected.1) {
                // Raw values borrow the enclosing wire. Charge this frame's
                // owned keys and map in addition to the still-live parent.
                let keys = bytes.len() as u64;
                let available = (limits.memory_bytes / 2)
                    .checked_sub(keys)
                    .ok_or_else(|| Error::limit("nested object report storage"))?;
                let fields = fields(bytes, (available / FIELD_STORAGE).min(limits.units))?;
                let retained = keys + fields.len() as u64 * FIELD_STORAGE;
                return self.report_object(selected, &fields, references, limits, retained, cancel);
            }
        }
        let (value, _, count) = parse_accounted(bytes, limits)?;
        self.validate(root, schema, &value, depth, references)?;
        Ok(count)
    }

    fn report_object(
        &self,
        selected: (&Value, &Value, u64),
        fields: &Fields<'_>,
        references: &[NamedSchema],
        limits: &Limits,
        retained: u64,
        cancel: &dyn Cancellation,
    ) -> Result<u64> {
        let (root, schema, depth) = selected;
        let properties = schema.get("properties").and_then(Value::as_object);
        admit_object_fields(schema, fields, properties)?;
        let remaining = (limits.memory_bytes / 2)
            .checked_sub(retained)
            .ok_or_else(|| Error::limit("object report retained storage"))?;
        let mut selected = *limits;
        selected.memory_bytes = remaining.saturating_mul(2);
        let mut units = 1u64;
        if units > limits.units {
            return Err(count_depth("metadata count/depth"));
        }
        for (key, raw) in fields {
            crate::check_cancel(cancel)?;
            let property = properties
                .expect("closed properties admitted")
                .get(key)
                .expect("closed field admitted");
            let (base, property, property_depth) =
                self.report_schema(root, property, references, depth + 1)?;
            selected.units = limits
                .units
                .checked_sub(units)
                .ok_or_else(|| count_depth("metadata count/depth"))?;
            selected.depth = limits
                .depth
                .checked_sub(1)
                .ok_or_else(|| count_depth("metadata count/depth"))?;
            let count = if rowwise_array(property) && raw.get().as_bytes().first() == Some(&b'[') {
                let rows = ArrayRows::new(raw.get().as_bytes(), &selected)?;
                self.array_head(base, property, rows.len(), references)?;
                let index_storage = rows.retained_bytes() - raw.get().len() as u64;
                let mut row_limits = selected;
                row_limits.memory_bytes = remaining
                    .checked_sub(index_storage)
                    .ok_or_else(|| Error::limit("object report row index storage"))?
                    .saturating_mul(2);
                let mut count = 1u64;
                if count > selected.units {
                    return Err(count_depth("metadata count/depth"));
                }
                for (index, bytes) in rows.iter().enumerate() {
                    crate::check_cancel(cancel)?;
                    row_limits.depth = selected
                        .depth
                        .checked_sub(1)
                        .ok_or_else(|| count_depth("metadata count/depth"))?;
                    row_limits.units = selected
                        .units
                        .checked_sub(count)
                        .ok_or_else(|| count_depth("metadata count/depth"))?;
                    let item = property
                        .get("prefixItems")
                        .and_then(Value::as_array)
                        .and_then(|items| items.get(index))
                        .or_else(|| property.get("items"));
                    let nodes = if let Some(item) = item {
                        self.report_field(
                            (base, item, property_depth + 1),
                            bytes,
                            references,
                            &row_limits,
                            cancel,
                        )?
                    } else {
                        parse_accounted(bytes, &row_limits)?.2
                    };
                    count = count
                        .checked_add(nodes)
                        .ok_or_else(|| count_depth("metadata count/depth"))?;
                }
                count
            } else {
                self.report_field(
                    (base, property, property_depth),
                    raw.get().as_bytes(),
                    references,
                    &selected,
                    cancel,
                )?
            };
            units = units
                .checked_add(count)
                .filter(|count| *count <= limits.units)
                .ok_or_else(|| count_depth("metadata count/depth"))?;
        }
        crate::check_cancel(cancel)?;
        Ok(units)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::NeverCancel;
    use serde_json::json;
    use std::cell::Cell;

    fn schema(rows: Value) -> Value {
        json!({"type":"object","additionalProperties":false,"required":["kind","rows","tail"],
            "properties":{"kind":{"const":"report"},"rows":rows,"tail":{"const":false}}})
    }
    fn integers() -> Value {
        schema(
            json!({"type":"array","minItems":1,"maxItems":4,"items":{"type":"integer","minimum":0}}),
        )
    }
    fn admit(schemas: &Schemas, schema: &Value, bytes: &[u8], limits: &Limits) -> Result<()> {
        if schemas.supplied_object_bytes(schema, bytes, &[], limits, &NeverCancel)? {
            return Ok(());
        }
        schemas.supplied(schema, &parse(bytes, limits)?, &[])
    }

    #[test]
    fn object_report_keeps_closed_fields_and_wire_authority() {
        let schemas = Schemas::new().unwrap();
        let selected = integers();
        for bytes in [
            br#"{"kind":"report","rows":[0,1],"tail":false}"#.as_slice(),
            br#"{"k\u0069nd":"report","rows":[0],"tail":false}"#,
        ] {
            assert!(
                schemas
                    .supplied_object_bytes(&selected, bytes, &[], &Limits::bounded(), &NeverCancel)
                    .unwrap()
            );
        }
        for bytes in [
            br#"{"kind":"report","rows":[0],"tail":false,"extra":0}"#.as_slice(),
            br#"{"kind":"report","rows":[0]}"#,
            br#"{"kind":"report","rows":[0],"tail":false,"t\u0061il":false}"#,
            br#"{"kind":"report","rows":[{"x":0,"x":1}],"tail":false}"#,
            br#"{"kind":"report\u0000","rows":[0],"tail":false}"#,
            br#"{"kind":"report","rows":[0],"tail":false,"$serde_json::private::Number":"0"}"#,
            br#"{"kind":"report","rows":[0],"tail":false} trailing"#,
            br#"{"kind":"report","rows":[0],"tail":false"#,
            br#"{"kind":"report","rows":[],"tail":false}"#,
            br#"{"kind":"report","rows":[0,1,2,3,4],"tail":false}"#,
            br#"{"kind":"report","rows":[0,-1],"tail":false}"#,
            br#"{"kind":"report","rows":[0],"tail":true}"#,
        ] {
            assert!(
                admit(&schemas, &selected, bytes, &Limits::bounded()).is_err(),
                "{:?}",
                bytes
            );
        }
        let mut bounded = selected.clone();
        bounded["minProperties"] = json!(4);
        assert!(
            admit(
                &schemas,
                &bounded,
                br#"{"kind":"report","rows":[0],"tail":false}"#,
                &Limits::bounded()
            )
            .is_err()
        );
        bounded["minProperties"] = json!(0);
        bounded["maxProperties"] = json!(2);
        assert!(
            admit(
                &schemas,
                &bounded,
                br#"{"kind":"report","rows":[0],"tail":false}"#,
                &Limits::bounded()
            )
            .is_err()
        );
    }

    #[test]
    fn object_union_matches_complete_branches_not_individual_rows() {
        let schemas = Schemas::new().unwrap();
        let a = schema(json!({"type":"array","items":{"const":"a"}}));
        let b = schema(json!({"type":"array","items":{"const":"b"}}));
        let selected = json!({"oneOf":[a,b,{"type":"array"}]});
        for (bytes, valid) in [
            (
                br#"{"kind":"report","rows":["a","a"],"tail":false}"#.as_slice(),
                true,
            ),
            (br#"{"kind":"report","rows":["b"],"tail":false}"#, true),
            (br#"{"kind":"report","rows":["a","b"],"tail":false}"#, false),
            (br#"{"kind":"report","rows":[],"tail":false}"#, false),
        ] {
            assert_eq!(
                admit(&schemas, &selected, bytes, &Limits::bounded()).is_ok(),
                valid
            );
        }
        let ambiguous = json!({"oneOf":[integers(),integers()]});
        assert!(
            admit(
                &schemas,
                &ambiguous,
                br#"{"kind":"report","rows":[0],"tail":false}"#,
                &Limits::bounded()
            )
            .is_err()
        );
        let nested = json!({"oneOf":[integers(),{"type":"array","oneOf":[{"unknown":true}]}]});
        assert!(
            !schemas
                .supplied_object_bytes(&nested, b"{}", &[], &Limits::bounded(), &NeverCancel)
                .unwrap()
        );
    }

    #[test]
    fn object_reports_keep_whole_value_constraints_on_bounded_parser() {
        let schemas = Schemas::new().unwrap();
        let bytes = br#"{"kind":"report","rows":[1,1],"tail":false}"#;
        for rows in [
            json!({"type":"array","uniqueItems":true}),
            json!({"type":"array","const":[2]}),
            json!({"type":"array","enum":[[2],[3]]}),
            json!({"type":"array","allOf":[{"items":{"const":2}}]}),
            json!({"type":"array","oneOf":[{"items":{"const":2}},{"items":{"const":3}}]}),
            json!({"type":"array","if":{"minItems":1},"then":{"items":{"const":2}},"else":false}),
        ] {
            assert!(admit(&schemas, &schema(rows), bytes, &Limits::bounded()).is_err());
        }
        for (key, constraint) in [
            ("const", json!({})),
            ("enum", json!([{}])),
            ("allOf", json!([{"required":["absent"]}])),
            ("if", json!({"required":["kind"]})),
        ] {
            let mut selected = integers();
            selected[key] = constraint;
            if key == "if" {
                selected["then"] = json!(false);
            }
            assert!(
                !schemas
                    .supplied_object_bytes(&selected, bytes, &[], &Limits::bounded(), &NeverCancel)
                    .unwrap()
            );
            assert!(admit(&schemas, &selected, bytes, &Limits::bounded()).is_err());
        }
        let malformed = schema(json!({"type":"array","items":{
            "if":{"required":["absent"],"properties":{"field":{"unknown":true}}},"then":false,"else":true}}));
        assert_eq!(
            admit(&schemas, &malformed, bytes, &Limits::bounded())
                .unwrap_err()
                .disposition,
            Disposition::Unsupported
        );
        let tuples = schema(
            json!({"type":"array","prefixItems":[{"const":"tag"},{"const":7}],"items":false}),
        );
        assert!(
            admit(
                &schemas,
                &tuples,
                br#"{"kind":"report","rows":["tag",7],"tail":false}"#,
                &Limits::bounded()
            )
            .is_ok()
        );
        assert!(
            admit(
                &schemas,
                &tuples,
                br#"{"kind":"report","rows":["tag",7,8],"tail":false}"#,
                &Limits::bounded()
            )
            .is_err()
        );
    }

    #[test]
    fn object_report_references_keep_each_owning_root() {
        let schemas = Schemas::new().unwrap();
        let selected = json!({"$ref":"#/$defs/Report","$defs":{"Report":schema(json!({"$ref":"urn:test:rows"}))}});
        let documents = [NamedSchema {
            id: "urn:test:rows".into(),
            value: json!({
            "$id":"urn:test:rows","type":"array","items":{"$ref":"#/$defs/Item"},"$defs":{"Item":{"const":7}}}),
        }];
        let bytes = br#"{"kind":"report","rows":[7],"tail":false}"#;
        assert!(
            schemas
                .supplied_object_bytes(
                    &selected,
                    bytes,
                    &documents,
                    &Limits::bounded(),
                    &NeverCancel
                )
                .unwrap()
        );
        assert!(
            schemas
                .supplied_object_bytes(
                    &selected,
                    br#"{"kind":"report","rows":[8],"tail":false}"#,
                    &documents,
                    &Limits::bounded(),
                    &NeverCancel
                )
                .is_err()
        );
        assert!(
            schemas
                .supplied_object_bytes(&selected, bytes, &[], &Limits::bounded(), &NeverCancel)
                .is_err()
        );
    }

    #[test]
    fn object_report_aggregates_all_properties_and_checks_cancel_depth_memory() {
        let schemas = Schemas::new().unwrap();
        let selected = integers();
        let bytes = br#"{"kind":"report","rows":[0,1],"tail":false}"#;
        let mut limits = Limits::bounded();
        limits.units = 6; // Object, two scalars, array and two rows.
        limits.depth = 2;
        assert!(admit(&schemas, &selected, bytes, &limits).is_ok());
        limits.units = 5;
        assert!(admit(&schemas, &selected, bytes, &limits).is_err());
        limits.units = 6;
        limits.depth = 1;
        assert!(admit(&schemas, &selected, bytes, &limits).is_err());
        limits = Limits::bounded();
        limits.memory_bytes = 1024;
        assert!(admit(&schemas, &selected, bytes, &limits).is_err());
        // A fallback leaf must fit beside the still-retained wire and frame,
        // not merely pass when decoded in isolation.
        let leaf = vec![0u64; 200];
        let leaf_bytes = serde_json::to_vec(&leaf).unwrap();
        let leaf_storage = decoding_storage(&leaf_bytes).unwrap();
        let whole = serde_json::to_vec(&json!({"kind":"report","rows":leaf,"tail":false})).unwrap();
        let constrained = schema(json!({"type":"array","uniqueItems":true}));
        limits.memory_bytes = leaf_storage * 2;
        assert!(parse(&leaf_bytes, &limits).is_ok());
        assert_eq!(
            admit(&schemas, &constrained, &whole, &limits)
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
        limits = Limits::bounded();
        limits.control_bytes = bytes.len() as u64 - 1;
        assert!(admit(&schemas, &selected, bytes, &limits).is_err());
        struct Cancel(Cell<usize>);
        impl Cancellation for Cancel {
            fn is_cancelled(&self) -> bool {
                let remaining = self.0.get();
                self.0.set(remaining.saturating_sub(1));
                remaining == 0
            }
        }
        for checks in [0, 5] {
            assert_eq!(
                schemas
                    .supplied_object_bytes(
                        &selected,
                        bytes,
                        &[],
                        &Limits::bounded(),
                        &Cancel(Cell::new(checks))
                    )
                    .unwrap_err()
                    .disposition,
                Disposition::Cancelled
            );
        }
        let empty = json!({"type":"object","additionalProperties":false});
        limits = Limits::bounded();
        limits.units = 1;
        limits.depth = 0;
        assert!(admit(&schemas, &empty, b"{}", &limits).is_ok());
        limits.units = 0;
        assert!(admit(&schemas, &empty, b"{}", &limits).is_err());
        let two = json!({"type":"object","additionalProperties":false,"required":["a","b"],
            "properties":{"a":{"type":"array","items":{"type":"integer"}},"b":{"type":"array","items":{"type":"integer"}}}});
        limits = Limits::bounded();
        limits.units = 6;
        assert!(admit(&schemas, &two, br#"{"a":[0,1],"b":[2,3]}"#, &limits).is_err());
        limits.units = 7;
        assert!(admit(&schemas, &two, br#"{"a":[0,1],"b":[2,3]}"#, &limits).is_ok());
        let nested =
            schema(json!({"type":"array","items":{"type":"array","items":{"type":"integer"}}}));
        limits.depth = 2;
        assert!(
            admit(
                &schemas,
                &nested,
                br#"{"kind":"report","rows":[[0]],"tail":false}"#,
                &limits
            )
            .is_err()
        );
        limits.depth = 3;
        assert!(
            admit(
                &schemas,
                &nested,
                br#"{"kind":"report","rows":[[0]],"tail":false}"#,
                &limits
            )
            .is_ok()
        );
    }
}
