// SPDX-License-Identifier: Apache-2.0
//! Stream the existing closed ProvenanceMap, retaining original wire bytes.
//! No alternate carrier, reduced population, or relaxed schema is introduced.
use super::*;
use regen_core::Cancellation;
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire<'a> {
    #[serde(borrow)]
    format: &'a RawValue,
    #[serde(borrow)]
    invocation_sha256: &'a RawValue,
    #[serde(borrow)]
    edges: &'a RawValue,
}
pub(crate) struct ProvenanceRows<'a> {
    header: Value,
    rows: ArrayRows<'a>,
    header_bytes: u64,
}
impl<'a> ProvenanceRows<'a> {
    pub(crate) fn new(bytes: &'a [u8], limits: &Limits, schemas: &Schemas) -> Result<Self> {
        if bytes.len() as u64 > limits.control_bytes || bytes.len() as u64 > limits.memory_bytes / 4
        {
            return Err(Error::limit("provenance report wire storage"));
        }
        let wire: Wire<'_> =
            serde_json::from_slice(bytes).map_err(|error| protocol(error.to_string()))?;
        let (format, format_storage, _) = parse_accounted(wire.format.get().as_bytes(), limits)?;
        let (invocation, invocation_storage, _) =
            parse_accounted(wire.invocation_sha256.get().as_bytes(), limits)?;
        let header = serde_json::json!({"format":format,"invocation_sha256":invocation,"edges":[]});
        schemas.check("ProvenanceMap", &header)?;
        let rows = ArrayRows::new(wire.edges.get().as_bytes(), limits)?;
        let edges = schemas
            .definition("ProvenanceMap")?
            .pointer("/properties/edges")
            .ok_or_else(|| protocol("common provenance edges definition"))?;
        schemas.array_head(schemas.root, edges, rows.len(), &[])?;
        let header_bytes = (bytes.len() - wire.edges.get().len()) as u64
            + format_storage
            + invocation_storage
            + 1024;
        if rows.retained_bytes().saturating_add(header_bytes) > limits.memory_bytes / 2 {
            return Err(Error::limit("provenance framing storage"));
        }
        Ok(Self {
            header,
            rows,
            header_bytes,
        })
    }
    pub(crate) fn invocation(&self) -> &str {
        self.header["invocation_sha256"]
            .as_str()
            .expect("closed frozen header admitted")
    }
    pub(crate) fn visit(
        &self,
        limits: &Limits,
        schemas: &Schemas,
        cancel: &dyn Cancellation,
        mut visit: impl FnMut(Value) -> Result<()>,
    ) -> Result<()> {
        let mut selected = *limits;
        selected.memory_bytes = selected
            .memory_bytes
            .checked_sub(self.header_bytes.saturating_mul(2))
            .ok_or_else(|| Error::limit("provenance header storage"))?;
        // The enclosing object and its two scalar fields are additional nodes;
        // ArrayRows accounts the array and every nested edge node itself.
        selected.units = selected
            .units
            .checked_sub(3)
            .ok_or_else(|| count_depth("metadata count/depth"))?;
        selected.depth = selected
            .depth
            .checked_sub(1)
            .ok_or_else(|| count_depth("metadata count/depth"))?;
        self.rows.values(&selected, cancel, |_, value, _| {
            schemas.check("ProvenanceEdge", &value)?;
            visit(value)
        })
    }
}
impl Schemas {
    pub(crate) fn common_provenance_bytes(
        &self,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        self.supplied_provenance_bytes(
            self.definition("ProvenanceMap")?,
            bytes,
            &[],
            limits,
            cancel,
        )
    }
    /// Only the exact frozen contract (or a provably disjoint top-level union)
    /// uses this optimization. Other selected constraints keep the ordinary
    /// validator; no const/enum/union condition is discarded to enable streaming.
    pub(crate) fn supplied_provenance_bytes(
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
        let (base, selected) = self.array_schema(root, root, references)?;
        let frozen = self.definition("ProvenanceMap")?;
        // Equality of a definition's JSON is insufficient: local $refs may
        // resolve differently in another root. Require the owning definition.
        let mut owner = if std::ptr::eq(selected, frozen) {
            Some(Self {
                contract: self.contract,
                root: self.root,
                common_conditions: self.common_conditions,
            })
        } else {
            Self::owning_definition(base, selected, "ProvenanceMap")?
        };
        if owner.is_none() {
            let Some(object) = selected.as_object() else {
                return Ok(false);
            };
            if object.keys().any(|key| {
                ![
                    "$id",
                    "$schema",
                    "$defs",
                    "description",
                    "$comment",
                    "oneOf",
                ]
                .contains(&key.as_str())
            }) {
                return Ok(false);
            }
            let Some(branches) = object.get("oneOf").and_then(Value::as_array) else {
                return Ok(false);
            };
            if branches.is_empty() || branches.len() > 1024 {
                return Ok(false);
            }
            let mut matches = 0;
            for branch in branches {
                let (base, branch) = self.array_schema(base, branch, references)?;
                if let Some(catalog) = Self::owning_definition(base, branch, "ProvenanceMap")? {
                    owner = Some(catalog);
                    matches += 1;
                    continue;
                }
                let disjoint = branch.get("type").and_then(Value::as_str) == Some("array")
                    || branch.get("type").and_then(Value::as_str) == Some("object")
                        && (branch["required"]
                            .as_array()
                            .is_some_and(|fields| fields.iter().any(|field| field == "format"))
                            && branch["properties"]["format"]["const"]
                                .as_str()
                                .is_some_and(|format| format != "regen.provenance/1")
                            || branch.get("additionalProperties") == Some(&Value::Bool(false))
                                && branch["properties"].as_object().is_some_and(|properties| {
                                    ["format", "invocation_sha256", "edges"]
                                        .iter()
                                        .any(|key| !properties.contains_key(*key))
                                }));
                if !disjoint {
                    return Ok(false);
                }
            }
            if matches != 1 {
                return Ok(false);
            }
        }
        // A different report shape takes its existing selected-schema path.
        let Ok(wire) = serde_json::from_slice::<Wire<'_>>(bytes) else {
            return Ok(false);
        };
        if serde_json::from_str::<String>(wire.format.get())
            .ok()
            .as_deref()
            != Some("regen.provenance/1")
        {
            return Ok(false);
        }
        let owner = owner.ok_or_else(|| protocol("missing validated provenance catalog"))?;
        let report = ProvenanceRows::new(bytes, limits, &owner)?;
        // The common entrypoint already validated against its catalog in
        // ProvenanceRows::new; its definition alone is not a reference root.
        if !std::ptr::eq(root, frozen) {
            self.supplied(root, &report.header, references)?;
        }
        report.visit(limits, &owner, cancel, |_| Ok(()))?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{NeverCancel, contracts::Disposition};
    use serde_json::json;

    fn edge() -> Value {
        let digest = "a".repeat(64);
        let profile = json!({"id":"profile","version":"1.0.0","sha256":digest});
        let artifact = json!({"id":"config","role":"config","media_type":"application/json",
            "profile":profile,"bytes":2,"sha256":digest,"display_name":null});
        json!({"output":{"kind":"unknown","artifact_id":"output","reason":"unlocated output"},
            "sources":[{"kind":"unknown","artifact_id":"input","reason":"unlocated source"}],
            "relation":"normalization","operation":{
                "implementation":{"adapter_id":"provider","version":"1.0.0","package_sha256":digest,
                    "descriptor_sha256":digest,"runtime_closure":{"sha256":digest,"bytes":1}},
                "operation":"serialize","profile":profile,"config":{"artifact":artifact,"schema":profile}},
            "reason":"actual source contributor"})
    }
    fn report(edges: Vec<Value>) -> Value {
        json!({"format":"regen.provenance/1","invocation_sha256":"b".repeat(64),"edges":edges})
    }
    #[test]
    fn bounded_provenance_admits_all_rows_and_refuses_a_late_invalid_binding() {
        let schemas = Schemas::new().unwrap();
        let schema = json!({"oneOf":[{"$ref":"urn:regen:contract:common:1#/$defs/ProvenanceMap"},
            {"$ref":"urn:regen:contract:common:1#/$defs/OutputInventory"},
            {"$ref":"urn:regen:contract:common:1#/$defs/DimensionResult"},{"type":"array"}]});
        let mut value = report(vec![edge(); 600]);
        let mut limits = Limits::bounded();
        limits.control_bytes = limits.report_bytes;
        limits.memory_bytes = 8 * 1024 * 1024;
        let bytes = serde_json::to_vec(&value).unwrap();
        assert_eq!(
            parse(&bytes, &limits).unwrap_err().disposition,
            Disposition::LimitExceeded
        );
        assert!(
            schemas
                .supplied_provenance_bytes(&schema, &bytes, &[], &limits, &NeverCancel)
                .unwrap()
        );
        value["edges"][599]["operation"]["implementation"]["package_sha256"] = json!("forged");
        assert!(
            schemas
                .supplied_provenance_bytes(
                    &schema,
                    &serde_json::to_vec(&value).unwrap(),
                    &[],
                    &limits,
                    &NeverCancel
                )
                .is_err()
        );
    }
    #[test]
    fn identical_provenance_shape_cannot_replace_the_selected_definition_root() {
        let schemas = Schemas::new().unwrap();
        let value = report(vec![edge()]);
        let bytes = serde_json::to_vec(&value).unwrap();
        let mut selected = json!({"$ref":"#/$defs/Map","$defs":schemas.root["$defs"]});
        selected["$defs"]["Map"] = schemas.root["$defs"]["ProvenanceMap"].clone();
        selected["$defs"]["ProvenanceEdge"] = Value::Bool(false);
        assert!(
            !schemas
                .supplied_provenance_bytes(&selected, &bytes, &[], &Limits::bounded(), &NeverCancel)
                .unwrap()
        );
        assert!(schemas.supplied(&selected, &value, &[]).is_err());
    }
    #[test]
    fn exact_common_result_binding_keeps_the_catalog_reference_root() {
        let schemas = Schemas::new().unwrap();
        let bytes = serde_json::to_vec(&report(vec![edge()])).unwrap();
        assert!(
            schemas
                .common_provenance_bytes(&bytes, &Limits::bounded(), &NeverCancel)
                .unwrap()
        );
    }
    #[test]
    fn empty_provenance_still_charges_its_array_root() {
        let schemas = Schemas::new().unwrap();
        let bytes = serde_json::to_vec(&report(Vec::new())).unwrap();
        let selected = json!({"$ref":"urn:regen:contract:common:1#/$defs/ProvenanceMap"});
        let mut limits = Limits::bounded();
        limits.units = 3;
        assert!(
            schemas
                .supplied_provenance_bytes(&selected, &bytes, &[], &limits, &NeverCancel)
                .is_err()
        );
        limits.units = 4;
        assert!(
            schemas
                .supplied_provenance_bytes(&selected, &bytes, &[], &limits, &NeverCancel)
                .unwrap()
        );
    }
    #[test]
    fn provenance_streaming_keeps_whole_object_constraints_and_aggregate_bounds() {
        let schemas = Schemas::new().unwrap();
        let value = report(vec![edge(), edge()]);
        let bytes = serde_json::to_vec(&value).unwrap();
        let selected = json!({"$ref":"urn:regen:contract:common:1#/$defs/ProvenanceMap"});
        let ambiguous = json!({"oneOf":[selected,{"type":"object"}]});
        assert!(
            !schemas
                .supplied_provenance_bytes(
                    &ambiguous,
                    &bytes,
                    &[],
                    &Limits::bounded(),
                    &NeverCancel
                )
                .unwrap()
        );
        assert!(schemas.supplied(&ambiguous, &value, &[]).is_err());
        let restricted = json!({"oneOf":[selected],"const":report(Vec::new())});
        assert!(
            !schemas
                .supplied_provenance_bytes(
                    &restricted,
                    &bytes,
                    &[],
                    &Limits::bounded(),
                    &NeverCancel
                )
                .unwrap()
        );
        assert!(schemas.supplied(&restricted, &value, &[]).is_err());
        let mut limits = Limits::bounded();
        limits.units = 4;
        assert!(
            schemas
                .supplied_provenance_bytes(&selected, &bytes, &[], &limits, &NeverCancel)
                .is_err()
        );
        limits = Limits::bounded();
        limits.depth = 1;
        assert!(
            schemas
                .supplied_provenance_bytes(&selected, &bytes, &[], &limits, &NeverCancel)
                .is_err()
        );
        let duplicate = format!(
            "{{\"format\":\"regen.provenance/1\",\"format\":\"regen.provenance/1\",\"invocation_sha256\":\"{}\",\"edges\":[]}}",
            "b".repeat(64)
        );
        assert!(
            !schemas
                .supplied_provenance_bytes(
                    &selected,
                    duplicate.as_bytes(),
                    &[],
                    &Limits::bounded(),
                    &NeverCancel
                )
                .unwrap()
        );
        assert!(parse(duplicate.as_bytes(), &Limits::bounded()).is_err());
    }
}
