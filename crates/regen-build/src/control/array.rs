// SPDX-License-Identifier: Apache-2.0
//! Borrowed array framing and one-record-at-a-time control/schema admission.
//! Whole-array equality/uniqueness and nested unions retain the ordinary path.
use super::*;
use regen_core::{Cancellation, contracts::Disposition};
use serde_json::value::RawValue;
mod compact;

pub(crate) struct ArrayRows<'a> {
    rows: Vec<&'a RawValue>,
    wire_bytes: u64,
}
/// The most rows a tabular carrier states before its unit rows: its marker and dictionaries.
pub(crate) const CARRIER_HEADER_ROWS: u64 = 16;
/// What one streamed row counts against `Limits::units`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowCount {
    /// Every JSON value of the row: the ordinary count of decoded metadata.
    Values,
    /// One unit: a closed tuple row of a tabular carrier states one unit. Its own values stay bounded by
    /// the same limit a row, and all rows by the bytes of the report.
    Unit,
    /// Nothing: a marker or dictionary row of a tabular carrier, bounded by its own schema.
    Header,
}
impl<'a> ArrayRows<'a> {
    pub(crate) fn new(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        struct Rows<'l>(&'l Limits, &'l mut bool);
        impl<'de> Visitor<'de> for Rows<'_> {
            type Value = Vec<&'de RawValue>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("bounded control array")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut sequence: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut rows = Vec::new();
                while let Some(row) = sequence.next_element::<&'de RawValue>()? {
                    // A carrier of `units` unit rows also states its header rows; what a row counts is decided as it is read.
                    if rows.len() as u64 >= self.0.units.saturating_add(CARRIER_HEADER_ROWS) {
                        *self.1 = true;
                        return Err(serde::de::Error::custom("array report unit bound"));
                    }
                    if rows.len() == rows.capacity() {
                        let capacity = rows.capacity().max(2).checked_mul(2).ok_or_else(|| {
                            serde::de::Error::custom("array report index overflow")
                        })?;
                        if (capacity as u64).saturating_mul(3 * size_of::<&RawValue>() as u64)
                            > self.0.memory_bytes / 8
                        {
                            return Err(serde::de::Error::custom("array report index storage"));
                        }
                        rows.try_reserve_exact(capacity - rows.len()).map_err(|_| {
                            serde::de::Error::custom("array report index allocation")
                        })?;
                    }
                    rows.push(row);
                }
                Ok(rows)
            }
        }
        if bytes.len() as u64 > limits.control_bytes || bytes.len() as u64 > limits.memory_bytes / 4
        {
            return Err(Error::limit("array report wire storage"));
        }
        let mut parser = serde_json::Deserializer::from_slice(bytes);
        let mut exceeded = false;
        let rows = serde::Deserializer::deserialize_seq(&mut parser, Rows(limits, &mut exceeded))
            .map_err(|e| scan_error(&e, exceeded))?;
        parser.end().map_err(|error| protocol(error.to_string()))?;
        Ok(Self {
            rows,
            wire_bytes: bytes.len() as u64,
        })
    }
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }
    pub(crate) fn get(&self, index: usize) -> Option<&'a [u8]> {
        self.rows.get(index).map(|row| row.get().as_bytes())
    }
    pub(super) fn iter(&self) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.rows.iter().map(|row| row.get().as_bytes())
    }
    pub(crate) fn retained_bytes(&self) -> u64 {
        self.wire_bytes
            .saturating_add((self.rows.capacity() * size_of::<&RawValue>()) as u64)
    }
    pub(crate) fn values(
        &self,
        limits: &Limits,
        cancel: &dyn Cancellation,
        mut visit: impl FnMut(usize, Value, u64) -> Result<()>,
    ) -> Result<()> {
        self.values_as(limits, cancel, |index, value, storage| {
            visit(index, value, storage).map(|()| RowCount::Values)
        })
    }
    /// [`ArrayRows::values`], where the visitor says what the row it admitted counts. Rows counted by their
    /// values share one bound with the array itself, as before; unit rows are bounded by `Limits::units` as
    /// units. Either way one row is decoded at a time under the same value and depth limits.
    pub(crate) fn values_as(
        &self,
        limits: &Limits,
        cancel: &dyn Cancellation,
        mut visit: impl FnMut(usize, Value, u64) -> Result<RowCount>,
    ) -> Result<()> {
        self.walk(limits, cancel, |index, bytes, selected| {
            let (value, storage, count) = parse_accounted(bytes, selected)?;
            Ok((visit(index, value, storage)?, count))
        })
    }

    fn walk(
        &self,
        limits: &Limits,
        cancel: &dyn Cancellation,
        mut visit: impl FnMut(usize, &[u8], &Limits) -> Result<(RowCount, u64)>,
    ) -> Result<()> {
        let remaining = (limits.memory_bytes / 2)
            .checked_sub(self.retained_bytes())
            .ok_or_else(|| Error::limit("array report retained storage"))?;
        if !self.rows.is_empty() && limits.depth == 0 {
            return Err(count_depth("metadata count/depth"));
        }
        let mut selected = *limits;
        selected.memory_bytes = remaining.saturating_mul(2);
        selected.depth = limits.depth.saturating_sub(1);
        let (mut values, mut units, mut headers) = (1u64, 0u64, 0u64);
        if values > limits.units {
            return Err(count_depth("metadata count/depth"));
        }
        for (index, bytes) in self.iter().enumerate() {
            crate::check_cancel(cancel)?;
            let (kind, count) = visit(index, bytes, &selected)?;
            match kind {
                RowCount::Values => {
                    values = values
                        .checked_add(count)
                        .filter(|count| *count <= limits.units)
                        .ok_or_else(|| count_depth("metadata count/depth"))?;
                }
                RowCount::Unit => {
                    units = units
                        .checked_add(1)
                        .filter(|count| *count <= limits.units)
                        .ok_or_else(|| Error::limit("tabular report unit rows"))?;
                }
                RowCount::Header => {
                    headers = headers
                        .checked_add(1)
                        .filter(|count| *count <= CARRIER_HEADER_ROWS)
                        .ok_or_else(|| protocol("tabular report header rows"))?;
                }
            }
        }
        crate::check_cancel(cancel)
    }
}
/// The header rows of a tabular carrier, where the array schema is one: a tuple of marker and dictionaries
/// (`prefixItems`) followed by closed tuple rows (`items` is an array schema whose own `items` is `false`).
fn tabular_header(schema: &Value) -> Option<usize> {
    let header = schema.get("prefixItems")?.as_array()?.len();
    let row = schema.get("items")?;
    (header as u64 <= CARRIER_HEADER_ROWS
        && row.get("type") == Some(&Value::String("array".into()))
        && row.get("items") == Some(&Value::Bool(false))
        && row.get("prefixItems").is_some_and(Value::is_array)
        && row.get("maxItems").is_some_and(Value::is_u64))
    .then_some(header)
}
impl Schemas {
    pub(super) fn array_schema<'a>(
        &'a self,
        mut root: &'a Value,
        mut schema: &'a Value,
        references: &'a [NamedSchema],
    ) -> Result<(&'a Value, &'a Value)> {
        for _ in 0..=128 {
            let Some(reference) = schema.get("$ref").and_then(Value::as_str) else {
                return Ok((root, schema));
            };
            if schema.as_object().is_none_or(|object| {
                object.keys().any(|key| {
                    !["$ref", "$id", "$schema", "$defs", "description", "$comment"]
                        .contains(&key.as_str())
                })
            }) {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "schema_ref_siblings",
                    "reference siblings outside the supported frozen subset",
                ));
            }
            if ["$ref", "$id", "$schema", "description", "$comment"]
                .iter()
                .any(|key| schema.get(*key).is_some_and(|value| !value.is_string()))
                || schema.get("$defs").is_some_and(|value| !value.is_object())
            {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "schema_shape",
                    "malformed reference annotation",
                ));
            }
            (root, schema) = self.reference(root, reference, references)?;
        }
        Err(Error::limit("schema reference depth"))
    }
    pub(super) fn array_head(
        &self,
        root: &Value,
        schema: &Value,
        count: usize,
        references: &[NamedSchema],
    ) -> Result<()> {
        if schema.is_boolean() {
            return self.validate(root, schema, &Value::Array(Vec::new()), 0, references);
        }
        let object = schema
            .as_object()
            .ok_or_else(|| protocol("unavailable schema"))?;
        if object.get("$defs").is_some_and(|value| !value.is_object()) {
            return Err(protocol("malformed offline schema shape"));
        }
        // References still resolve against the original root; do not clone its
        // definition catalog or item schemas for the small array-header check.
        let mut head = object
            .iter()
            .filter(|(key, _)| !["$defs", "items", "prefixItems", "oneOf"].contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<serde_json::Map<_, _>>();
        for (key, minimum) in [("minItems", true), ("maxItems", false)] {
            if let Some(bound) = head.remove(key) {
                let bound = bound
                    .as_u64()
                    .ok_or_else(|| protocol("schema array bound shape"))?;
                if if minimum {
                    (count as u64) < bound
                } else {
                    count as u64 > bound
                } {
                    return Err(protocol("schema array count"));
                }
            }
        }
        self.validate(
            root,
            &Value::Object(head),
            &Value::Array(Vec::new()),
            0,
            references,
        )
    }
    /// True means the complete original array was admitted. False requests the
    /// ordinary bounded decoder; unsupported constraints are never discarded.
    #[expect(
        clippy::too_many_lines,
        reason = "J-INTERFACE: keep branch admission, compact dispatch and the ordinary decoder on the same row budget"
    )]
    pub(crate) fn supplied_array_bytes(
        &self,
        root: &Value,
        bytes: &[u8],
        references: &[NamedSchema],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'[') {
            return Ok(false);
        }
        let (base, schema) = self.array_schema(root, root, references)?;
        let streamable = |schema: &Value, union: bool| {
            schema.get("const").is_none()
                && schema.get("enum").is_none()
                && schema
                    .get("uniqueItems")
                    .is_none_or(|value| value == &Value::Bool(false))
                && schema.get("prefixItems").is_none_or(Value::is_array)
                && ["allOf", "if", "then", "else"]
                    .iter()
                    .all(|key| schema.get(*key).is_none())
                && (union || schema.get("oneOf").is_none())
        };
        if !streamable(schema, true) {
            return Ok(false);
        }
        self.validate_conditions(base, schema, references)?;
        let mut branches = Vec::new();
        if let Some(union) = schema.get("oneOf") {
            let Some(union) = union.as_array() else {
                return Ok(false);
            };
            if schema.get("items").is_some() || schema.get("prefixItems").is_some() {
                return Ok(false);
            }
            if union.is_empty() || union.len() > 1024 {
                return Ok(false);
            }
            for branch in union {
                let selected = self.array_schema(base, branch, references)?;
                if !streamable(selected.1, false) {
                    return Ok(false);
                }
                branches.push(selected);
            }
        } else {
            branches.push((base, schema));
        }
        let rows = ArrayRows::new(bytes, limits)?;
        self.array_head(base, schema, rows.len(), references)?;
        let mut alive = Vec::with_capacity(branches.len());
        for (base, branch) in &branches {
            match self.array_head(base, branch, rows.len(), references) {
                Ok(()) => alive.push(true),
                Err(error) if error.disposition == Disposition::ProtocolError => alive.push(false),
                Err(error) => return Err(error),
            }
        }
        let headers: Vec<Option<usize>> = branches
            .iter()
            .map(|(_, branch)| tabular_header(branch))
            .collect();
        let compact: Vec<_> = branches
            .iter()
            .map(|(base, branch)| {
                // In the provenance carrier the owning schema also owns the local Location definition.
                std::ptr::eq(*base, *branch)
                    .then(|| compact::Shape::of(branch))
                    .flatten()
            })
            .collect();
        rows.walk(limits, cancel, |index, bytes, selected| {
            let mut active = alive.iter().enumerate().filter(|(_, admits)| **admits);
            if let Some((branch, _)) = active.next()
                && active.next().is_none()
                && headers
                    .get(branch)
                    .copied()
                    .flatten()
                    .is_some_and(|header| index >= header)
                && compact
                    .get(branch)
                    .copied()
                    .flatten()
                    .is_some_and(|shape| shape.admits(bytes, selected))
            {
                return Ok((RowCount::Unit, 0));
            }
            let (value, _, count) = parse_accounted(bytes, selected)?;
            for ((base, branch), alive) in branches.iter().zip(&mut alive) {
                if !*alive {
                    continue;
                }
                let item = branch
                    .get("prefixItems")
                    .and_then(Value::as_array)
                    .and_then(|items| items.get(index))
                    .or_else(|| branch.get("items"));
                if let Some(item) = item {
                    match self.validate(base, item, &value, 1, references) {
                        Ok(()) => (),
                        Err(error) if error.disposition == Disposition::ProtocolError => {
                            *alive = false;
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
            // A row is a unit only where every branch that still admits the report is a tabular carrier.
            let mut remaining = headers
                .iter()
                .zip(&alive)
                .filter(|(_, alive)| **alive)
                .map(|(header, _)| *header);
            let kind = match remaining.next() {
                Some(Some(header)) if remaining.all(|other| other == Some(header)) => {
                    if index < header {
                        RowCount::Header
                    } else {
                        RowCount::Unit
                    }
                }
                _ => RowCount::Values,
            };
            Ok((kind, count))
        })?;
        if alive.iter().filter(|alive| **alive).count() != 1 {
            return Err(protocol("schema array branch mismatch"));
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::NeverCancel;
    use serde_json::json;

    #[test]
    fn compact_disposition_rows_keep_exact_numbers_and_refuse_nul() -> Result<()> {
        let limits = Limits::bounded();
        let schemas = Schemas::new()?;
        let schema = parse(regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES, &limits)?;
        for (reference, reason, accepts) in [
            ("0/3/0", "0", true),
            ("0/3/0", "0e0", true),
            ("0/3/0", "9007199254740992", false),
            (r"0/3/\u0000", "0", false),
        ] {
            let bytes = format!(
                r#"["regen.dispositions.compact/2","1.0.0",[],[],["reason"],["{reference}","mapped",[],null,{reason}]]"#
            );
            let admitted =
                schemas.supplied_array_bytes(&schema, bytes.as_bytes(), &[], &limits, &NeverCancel);
            if accepts {
                assert!(admitted?, "{bytes}");
            } else {
                assert!(admitted.is_err(), "{bytes}");
            }
        }
        Ok(())
    }

    #[test]
    fn policy_binding_requires_an_object_with_unique_closed_fields() -> Result<()> {
        let limits = Limits::bounded();
        let schemas = Schemas::new()?;
        let schema = parse(regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES, &limits)?;
        let digest = regen_core::sha256(b"policy");
        let binding = format!(r#"{{"id":"syntax","version":"1.0.0","sha256":"{digest}"}}"#);
        for (policy, accepts) in [
            (binding.clone(), true),
            (binding.replace("syntax", "?"), false),
            (binding.replace("1.0.0", "v1"), false),
            (binding.replace(&digest, "short"), false),
            (binding.replace('{', r#"{"id":"duplicate","#), false),
            (format!(r#"["syntax","1.0.0","{digest}"]"#), false),
        ] {
            let bytes = format!(
                r#"["regen.dispositions.compact/2","1.0.0",[],[],["reason"],["0/3/0","excluded",[],{policy},0]]"#
            );
            let result =
                schemas.supplied_array_bytes(&schema, bytes.as_bytes(), &[], &limits, &NeverCancel);
            assert_eq!(result.is_ok_and(|admitted| admitted), accepts, "{policy}");
        }
        Ok(())
    }

    #[test]
    fn array_union_uses_one_whole_branch_not_one_branch_per_row() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"oneOf":[
            {"type":"array","minItems":1,"maxItems":4,"items":{"type":"object","additionalProperties":false,"required":["tag"],"properties":{"tag":{"const":"a"}}}},
            {"type":"array","minItems":1,"maxItems":4,"items":{"type":"object","additionalProperties":false,"required":["tag"],"properties":{"tag":{"const":"b"}}}},
            {"type":"object","required":["report"]}
        ]});
        for (input, valid) in [
            (r#"[{"tag":"a"},{"tag":"a"}]"#, true),
            (r#"[{"tag":"b"}]"#, true),
            (r#"[{"tag":"a"},{"tag":"b"}]"#, false),
            ("[]", false),
            (r#"[{"tag":"a","tag":"a"}]"#, false),
            (r#"[{"tag":"a","t\u0061g":"a"}]"#, false),
            (r#"[{"tag":"a\u0000"}]"#, false),
            (r#"[{"tag":"a"}] trailing"#, false),
        ] {
            let result = schemas.supplied_array_bytes(
                &schema,
                input.as_bytes(),
                &[],
                &Limits::bounded(),
                &NeverCancel,
            );
            assert_eq!(result.is_ok_and(|streamed| streamed), valid, "{input}");
        }
        let ambiguous = json!({"oneOf":[{"type":"array"},{"type":"array"}]});
        assert!(
            schemas
                .supplied_array_bytes(&ambiguous, b"[]", &[], &Limits::bounded(), &NeverCancel)
                .is_err()
        );
    }

    #[test]
    fn array_tuples_references_and_aggregate_count_keep_original_bounds() {
        let schemas = Schemas::new().unwrap();
        let documents = [NamedSchema {
            id: "urn:test:array-item".into(),
            value: json!({"$id":"urn:test:array-item","type":"integer","minimum":0}),
        }];
        let schema = json!({"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"const":"span"},{"$ref":"urn:test:array-item"}],"items":false});
        assert!(
            schemas
                .supplied_array_bytes(
                    &schema,
                    br#"["span",7]"#,
                    &documents,
                    &Limits::bounded(),
                    &NeverCancel
                )
                .unwrap()
        );
        for bytes in [
            br#"["span",-1]"#.as_slice(),
            br#"["span"]"#,
            br#"["span",7,8]"#,
        ] {
            assert!(
                schemas
                    .supplied_array_bytes(
                        &schema,
                        bytes,
                        &documents,
                        &Limits::bounded(),
                        &NeverCancel
                    )
                    .is_err()
            );
        }
        assert!(
            schemas
                .supplied_array_bytes(
                    &schema,
                    br#"["span",7]"#,
                    &[],
                    &Limits::bounded(),
                    &NeverCancel
                )
                .is_err()
        );
        let mut limits = Limits::bounded();
        limits.units = 4;
        let integers = json!({"type":"array","items":{"type":"integer"}});
        assert!(
            schemas
                .supplied_array_bytes(&integers, b"[1,2,3]", &[], &limits, &NeverCancel)
                .unwrap()
        );
        assert!(
            schemas
                .supplied_array_bytes(&integers, b"[1,2,3,4]", &[], &limits, &NeverCancel)
                .is_err()
        );
        limits.depth = 0;
        assert!(
            schemas
                .supplied_array_bytes(&integers, b"[]", &[], &limits, &NeverCancel)
                .unwrap()
        );
        assert!(
            schemas
                .supplied_array_bytes(&integers, b"[1]", &[], &limits, &NeverCancel)
                .is_err()
        );
    }

    #[test]
    fn large_report_validates_late_records_without_whole_value_storage() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"type":"array","items":{"type":"object","additionalProperties":false,"required":["id","span"],
            "properties":{"id":{"type":"string"},"span":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}}}}});
        let mut records = (0..6000)
            .map(|index| json!({"id":format!("source-unit-{index}"),"span":[index,index+1]}))
            .collect::<Vec<_>>();
        let bytes = serde_json::to_vec(&records).unwrap();
        let mut limits = Limits::bounded();
        limits.memory_bytes = 4 * 1024 * 1024;
        limits.control_bytes = limits.report_bytes;
        assert!(super::super::parse(&bytes, &limits).is_err());
        assert!(
            schemas
                .supplied_array_bytes(&schema, &bytes, &[], &limits, &NeverCancel)
                .unwrap()
        );
        records.last_mut().unwrap()["span"] = json!([0, -1]);
        assert!(
            schemas
                .supplied_array_bytes(
                    &schema,
                    &serde_json::to_vec(&records).unwrap(),
                    &[],
                    &limits,
                    &NeverCancel
                )
                .is_err()
        );
        let unknown = json!({"type":"array","items":{"unsupported_keyword":true}});
        assert_eq!(
            schemas
                .supplied_array_bytes(&unknown, b"[0]", &[], &limits, &NeverCancel)
                .unwrap_err()
                .disposition,
            Disposition::Unsupported
        );
    }

    #[test]
    fn whole_array_constraints_remain_on_the_original_validator() {
        let schemas = Schemas::new().unwrap();
        for (schema, bytes) in [
            (
                json!({"type":"array","uniqueItems":true}),
                b"[1,1]".as_slice(),
            ),
            (json!({"type":"array","const":[true]}), b"[false]"),
            (
                json!({"oneOf":[{"type":"array"}],"items":{"const":true}}),
                b"[false]",
            ),
            (
                json!({"type":"array","allOf":[{"items":{"type":"integer"}}]}),
                br#"["bad"]"#,
            ),
            (
                json!({"type":"array","if":{"minItems":1},"then":{"items":{"type":"integer"}},
                "else":{"items":{"type":"string"}}}),
                br#"["bad"]"#,
            ),
        ] {
            assert!(
                !schemas
                    .supplied_array_bytes(&schema, bytes, &[], &Limits::bounded(), &NeverCancel)
                    .unwrap()
            );
            assert!(
                schemas
                    .supplied(
                        &schema,
                        &super::super::parse(bytes, &Limits::bounded()).unwrap(),
                        &[]
                    )
                    .is_err()
            );
        }
    }

    #[test]
    fn reference_annotations_match_streamed_and_ordinary_admission() {
        let schemas = Schemas::new().unwrap();
        let mut schema = json!({"$ref":"#/$defs/Rows","$comment":"annotation only",
            "$defs":{"Rows":{"type":"array","items":{"type":"integer"}}}});
        schemas.supplied(&schema, &json!([1]), &[]).unwrap();
        assert!(
            schemas
                .supplied_array_bytes(&schema, b"[1]", &[], &Limits::bounded(), &NeverCancel)
                .unwrap()
        );
        assert!(
            schemas
                .supplied_array_bytes(
                    &schema,
                    br#"["bad"]"#,
                    &[],
                    &Limits::bounded(),
                    &NeverCancel
                )
                .is_err()
        );
        schema["$comment"] = json!(false);
        assert_eq!(
            schemas
                .supplied(&schema, &json!([1]), &[])
                .unwrap_err()
                .code,
            "schema_shape"
        );
        assert_eq!(
            schemas
                .supplied_array_bytes(&schema, b"[1]", &[], &Limits::bounded(), &NeverCancel)
                .unwrap_err()
                .code,
            "schema_shape"
        );
    }

    #[test]
    fn streamed_rows_admit_condition_forms_before_instance_mismatches() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"type":"array","items":{
            "if":{"required":["absent"],"properties":{"field":{"unknown":true}}},
            "then":false,"else":true}});
        assert_eq!(
            schemas
                .supplied_array_bytes(
                    &schema,
                    br#"[{"field":"x"}]"#,
                    &[],
                    &Limits::bounded(),
                    &NeverCancel
                )
                .unwrap_err()
                .disposition,
            Disposition::Unsupported
        );
    }
}
