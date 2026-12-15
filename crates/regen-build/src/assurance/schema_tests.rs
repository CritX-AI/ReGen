// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_core::BorrowedReader;
use serde_json::{Value, json};

#[test]
fn assurance_rejects_table_declarations_even_beside_individual_declarations() {
    let result = individual_declarations(
        [
            crate::OUTPUT_DECLARATION_ROLE,
            crate::OUTPUT_DECLARATION_TABLE_ROLE,
        ]
        .into_iter(),
    );
    assert!(matches!(result, Err(error) if error.code == "output_declaration_table"));
}

fn with_schemas<T>(
    documents: &[Value],
    limits: &Limits,
    action: impl FnOnce(&Binding<'_>, &ResourceSet<'_>, &dyn ArtifactReader) -> T,
) -> T {
    let bytes: Vec<_> = documents
        .iter()
        .map(|value| serde_json::to_vec(value).unwrap())
        .collect();
    let profile =
        BindingStorage::new("json-rfc8259-unique-utf8", "1.0.0", crate::PROFILES_SHA256).unwrap();
    let artifacts: Vec<_> = bytes
        .iter()
        .enumerate()
        .map(|(index, bytes)| {
            ArtifactStorage::capture(
                &format!("schema-{index}"),
                "schema",
                "application/json",
                profile.clone(),
                bytes,
            )
            .unwrap()
        })
        .collect();
    let mut reader = BorrowedReader::default();
    for (artifact, bytes) in artifacts.iter().zip(&bytes) {
        reader.insert(artifact, bytes).unwrap();
    }
    let refs: Vec<_> = artifacts.iter().collect();
    let binding = BindingStorage::new("urn:test:root", "1.0.0", artifacts[0].digest()).unwrap();
    regen_core::with_artifact_views(&refs, |views| {
        let names: Vec<_> = views
            .iter()
            .map(|artifact| regen_core::contracts::Path(artifact.id.0))
            .collect();
        let resources: Vec<_> = views
            .iter()
            .zip(&names)
            .map(|(artifact, logical_id)| Resource {
                logical_id,
                artifact,
                kind: ResourceKind::Schema,
                base: None,
            })
            .collect();
        let resources: Vec<_> = resources.iter().collect();
        let digest = Digest("0000000000000000000000000000000000000000000000000000000000000000");
        let set = ResourceSet {
            format: ResourceSetFormat,
            resolution: ResourceSetResolution,
            resources: &resources,
            closure_sha256: &digest,
        };
        assert!(set.resources.len() as u64 <= limits.resources);
        binding.with_view(|binding| action(binding, &set, &reader))
    })
}
fn root() -> Value {
    json!({"$id":"urn:test:root","$ref":"urn:test:child#/$defs/node","$defs":{"value":{"const":"wrong-root"}}})
}
fn child(value: &str) -> Value {
    json!({"$id":"urn:test:child","$defs":{"node":{"$ref":"#/$defs/value"},"value":{"const":value}}})
}

#[test]
fn external_definitions_use_the_referenced_document_and_actual_bytes() {
    let limits = Limits::bounded();
    let schemas = control::Schemas::new().unwrap();
    with_schemas(
        &[root(), child("expected")],
        &limits,
        |binding, resources, reader| {
            let loaded = load_report_schema(binding, resources, reader, &limits, &schemas).unwrap();
            loaded.validate(&schemas, &json!("expected")).unwrap();
            for wrong in [json!("wrong-root"), json!("changed"), json!(null)] {
                assert_eq!(
                    loaded.validate(&schemas, &wrong).unwrap_err().disposition,
                    Disposition::ProtocolError
                );
            }
        },
    );
}
#[test]
fn missing_ambiguous_and_misidentified_schemas_reject_before_reports() {
    let limits = Limits::bounded();
    let schemas = control::Schemas::new().unwrap();
    with_schemas(&[root()], &limits, |binding, resources, reader| {
        assert_eq!(
            load_report_schema(binding, resources, reader, &limits, &schemas)
                .err()
                .unwrap()
                .disposition,
            Disposition::DependencyIncomplete
        );
    });
    with_schemas(
        &[root(), child("one"), child("two")],
        &limits,
        |binding, resources, reader| {
            assert_eq!(
                load_report_schema(binding, resources, reader, &limits, &schemas)
                    .err()
                    .unwrap()
                    .disposition,
                Disposition::InvalidInput
            );
        },
    );
    with_schemas(
        &[json!({"$id":"urn:test:wrong","type":"string"})],
        &limits,
        |binding, resources, reader| {
            assert_eq!(
                load_report_schema(binding, resources, reader, &limits, &schemas)
                    .err()
                    .unwrap()
                    .disposition,
                Disposition::InvalidInput
            );
        },
    );
}
#[test]
fn literal_reference_data_does_not_request_an_external_document() {
    let limits = Limits::bounded();
    let schemas = control::Schemas::new().unwrap();
    let literal = json!({"$ref":"https://unavailable.invalid/not-a-schema"});
    let document = json!({"$id":"urn:test:root","type":"object","const":literal});
    with_schemas(&[document], &limits, |binding, resources, reader| {
        let loaded = load_report_schema(binding, resources, reader, &limits, &schemas).unwrap();
        loaded.validate(&schemas, &literal).unwrap();
        assert_eq!(
            loaded
                .validate(&schemas, &json!({"$ref":"changed"}))
                .unwrap_err()
                .disposition,
            Disposition::ProtocolError
        );
    });
}
#[test]
fn retained_closure_limits_include_every_predeclared_branch() {
    let mut limits = Limits::bounded();
    limits.memory_bytes = 1 << 20;
    let schemas = control::Schemas::new().unwrap();
    let root = json!({"$id":"urn:test:root","oneOf":[{"$ref":"urn:test:a#/$defs/value"},{"$ref":"urn:test:b#/$defs/value"}]});
    let documents = [
        root,
        json!({"$id":"urn:test:a","description":"x".repeat(32768),"$defs":{"value":{"const":1}}}),
        json!({"$id":"urn:test:b","description":"x".repeat(32768),"$defs":{"value":{"const":2}}}),
    ];
    with_schemas(&documents, &limits, |binding, resources, reader| {
        assert_eq!(
            load_report_schema(binding, resources, reader, &limits, &schemas)
                .err()
                .unwrap()
                .disposition,
            Disposition::LimitExceeded
        );
    });
}
#[test]
fn distinct_dependency_closures_cannot_share_result_validation() {
    let limits = Limits::bounded();
    let schemas = control::Schemas::new().unwrap();
    let first = with_schemas(
        &[root(), child("one")],
        &limits,
        |binding, resources, reader| {
            (
                report_schema_key(binding, resources),
                load_report_schema(binding, resources, reader, &limits, &schemas).unwrap(),
            )
        },
    );
    let second = with_schemas(
        &[root(), child("two")],
        &limits,
        |binding, resources, reader| {
            (
                report_schema_key(binding, resources),
                load_report_schema(binding, resources, reader, &limits, &schemas).unwrap(),
            )
        },
    );
    assert_ne!(first.0, second.0);
    first.1.validate(&schemas, &json!("one")).unwrap();
    second.1.validate(&schemas, &json!("two")).unwrap();
    assert_eq!(
        second
            .1
            .validate(&schemas, &json!("one"))
            .unwrap_err()
            .disposition,
        Disposition::ProtocolError
    );
}
#[test]
fn object_cardinality_hex_and_schema_declared_document_maps_are_enforced() {
    let schemas = control::Schemas::new().unwrap();
    let object = json!({"type":"object","minProperties":1,"maxProperties":1,"additionalProperties":{"type":"string","pattern":"^([0-9a-f]{2})*$"}});
    schemas
        .supplied(&object, &json!({"entry":"00af"}), &[])
        .unwrap();
    for wrong in [
        json!({}),
        json!({"a":"00","b":"ff"}),
        json!({"a":"0"}),
        json!({"a":"GG"}),
    ] {
        assert_eq!(
            schemas
                .supplied(&object, &wrong, &[])
                .unwrap_err()
                .disposition,
            Disposition::ProtocolError
        );
    }
    let map = json!({"type":"object","additionalProperties":{"$ref":"urn:regen:contract:common:1#/$defs/BoundDocument"}});
    let value = json!({"first":{"artifact":"first"},"second":{"artifact":"second"}});
    let selected = schemas.bound_documents(Some(&map), &value).unwrap();
    assert_eq!(selected, vec![&value["first"], &value["second"]]);
    assert!(
        schemas
            .bound_documents(
                Some(&json!({"type":"object","additionalProperties":true})),
                &value
            )
            .unwrap()
            .is_empty()
    );
}

#[test]
fn whole_document_dependencies_preserve_their_own_local_definitions() {
    let limits = Limits::bounded();
    let schemas = control::Schemas::new().unwrap();
    let root = json!({"$id":"urn:test:root","type":"object","required":["value"],"additionalProperties":false,"properties":{"value":{"$ref":"urn:test:child"}}});
    let child = json!({"$id":"urn:test:child","type":"object","required":["message"],"additionalProperties":false,"properties":{"message":{"$ref":"#/$defs/message"}},"$defs":{"message":{"const":"expected"}}});
    with_schemas(&[root, child], &limits, |binding, resources, reader| {
        let loaded = load_report_schema(binding, resources, reader, &limits, &schemas).unwrap();
        loaded
            .validate(&schemas, &json!({"value":{"message":"expected"}}))
            .unwrap();
        for value in [
            json!({"value":{"message":"changed"}}),
            json!({"value":"expected"}),
            json!({"value":{}}),
        ] {
            assert_eq!(
                loaded.validate(&schemas, &value).unwrap_err().disposition,
                Disposition::ProtocolError
            );
        }
    });
}

#[test]
fn supplied_text_bounds_are_not_replaced_by_an_unrelated_byte_ceiling() {
    let schemas = control::Schemas::new().unwrap();
    let schema = json!({"type":"string","maxLength":65537});
    let value = json!("x".repeat(65537));
    schemas.supplied(&schema, &value, &[]).unwrap();
    assert_eq!(
        schemas.check("Text", &value).unwrap_err().disposition,
        Disposition::ProtocolError
    );
    assert_eq!(
        schemas
            .supplied(&schema, &json!("x".repeat(65538)), &[])
            .unwrap_err()
            .disposition,
        Disposition::ProtocolError
    );
    let unicode = json!({"type":"string","maxLength":2});
    schemas.supplied(&unicode, &json!("éé"), &[]).unwrap();
    assert_eq!(
        schemas
            .supplied(&unicode, &json!("ééé"), &[])
            .unwrap_err()
            .disposition,
        Disposition::ProtocolError
    );
}

/// The result schema of a provider that may write the compact carriers, with the carrier contracts it refers to.
fn carriers() -> Vec<Value> {
    let parse = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap();
    vec![
        json!({"$id":"urn:test:root","oneOf":[
            {"type":"array","maxItems":1000000,"items":{"$ref":"urn:regen:contract:common:1#/$defs/UnitRef"}},
            {"$ref":"urn:regen:contract:common:1#/$defs/ProvenanceMap"},
            {"$ref":"urn:regen:compact-source-units:2"},{"$ref":"urn:regen:compact-dispositions:2"},{"$ref":"urn:regen:compact-provenance:1"}]}),
        parse(regen_core::COMPACT_SOURCE_UNITS_SCHEMA_BYTES),
        parse(regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES),
        parse(regen_core::COMPACT_PROVENANCE_SCHEMA_BYTES),
    ]
}
fn carrier_artifact(id: &str) -> Value {
    json!({"id":id,"role":"source","media_type":"application/json","profile":{"id":"json-rfc8259-unique-utf8","version":"1.0.0","sha256":crate::PROFILES_SHA256},
        "bytes":12,"sha256":regen_core::sha256(id.as_bytes()),"display_name":null})
}
fn carrier_operation() -> Value {
    let binding =
        json!({"id":"json-rfc8259-unique-utf8","version":"1.0.0","sha256":crate::PROFILES_SHA256});
    json!({"implementation":{"adapter_id":"fixture","version":"1.0.0","package_sha256":"1".repeat(64),"descriptor_sha256":"2".repeat(64),"runtime_closure":{"sha256":"3".repeat(64),"bytes":1}},
        "operation":"serialize","profile":binding,"config":{"artifact":carrier_artifact("config"),"schema":binding}})
}
#[test]
fn compact_provenance_is_a_closed_carrier_of_units_spans_and_unknowns() {
    let limits = Limits::bounded();
    let schemas = control::Schemas::new().unwrap();
    let record = json!([
        "regen.provenance.compact/1",
        "1.0.0",
        "4".repeat(64),
        [carrier_artifact("input")],
        [carrier_artifact("result")],
        [carrier_operation()],
        ["contributors", "unresolved"],
        ["0/3/2", ["0/3/2"], "normalization", 0, 0],
        ["0/1/7", [[0, 0, 12, ""]], "normalization", 0, 0],
        [[0, 0, 12, null], [[0, 0, 12, null]], "derived", 0, 0],
        [[0, 1], [], "generated", 0, 1]
    ]);
    with_schemas(&carriers(), &limits, |binding, resources, reader| {
        let loaded = load_report_schema(binding, resources, reader, &limits, &schemas).unwrap();
        let mut report_limits = limits;
        report_limits.control_bytes = limits.report_bytes;
        let admit = |value: &Value| {
            loaded.validate_bytes(
                &schemas,
                &serde_json::to_vec(value).unwrap(),
                &report_limits,
                &regen_core::NeverCancel,
            )
        };
        admit(&record).unwrap();
        // Every member is closed: an unknown relation, a third kind of location, a foreign index or a sixth
        // member of a row is no record of this carrier, and neither is a carrier without its dictionaries.
        for (row, member, wrong) in [
            (7, 2, json!("copied")),
            (7, 0, json!([0, 0, 12])),
            (7, 0, json!({"unit":"0/3/2"})),
            (7, 3, json!(16)),
            (7, 4, json!(4096)),
            (8, 1, json!([[0, 0, 12, 7]])),
            (9, 0, json!([1024, 0, 12, null])),
            (10, 0, json!([0, -1])),
            (0, 0, json!("regen.provenance.compact/2")),
            (5, 0, json!("operation")),
        ] {
            let mut changed = record.clone();
            if row < 7 && changed[row].is_array() {
                changed[row][member] = wrong;
            } else if row < 7 {
                changed[row] = wrong;
            } else {
                changed[row][member] = wrong;
            }
            assert_eq!(
                admit(&changed).unwrap_err().disposition,
                Disposition::ProtocolError,
                "row {row} member {member}"
            );
        }
        let mut longer = record.clone();
        longer[7].as_array_mut().unwrap().push(json!(0));
        assert_eq!(
            admit(&longer).unwrap_err().disposition,
            Disposition::ProtocolError
        );
        let headless = json!([
            "regen.provenance.compact/1",
            "1.0.0",
            "4".repeat(64),
            [],
            []
        ]);
        assert_eq!(
            admit(&headless).unwrap_err().disposition,
            Disposition::ProtocolError
        );
    });
}
#[test]
fn a_tabular_carrier_row_is_one_unit_and_a_record_of_objects_is_counted_by_its_values() {
    let mut limits = Limits::bounded();
    limits.units = 200;
    let schemas = control::Schemas::new().unwrap();
    let owner = carrier_artifact("input");
    let table = |rows: usize| {
        let mut table = vec![
            json!("regen.source-units.compact/2"),
            owner.clone(),
            json!("1.0.0"),
        ];
        table.extend((0..rows).map(|row| json!([3, row, [0, 12], ["json", "string"]])));
        Value::Array(table)
    };
    let listed = |rows: usize| {
        Value::Array((0..rows).map(|row| json!({"id":format!("u-{row}"),"universe":"typed_values","universe_version":"1.0.0",
        "span":{"artifact_id":"input","sha256":regen_core::sha256(b"input"),"start":0,"end":12},"occurrence":row,"path":["json","string"]})).collect())
    };
    with_schemas(&carriers(), &limits, |binding, resources, reader| {
        let mut schema_limits = Limits::bounded();
        schema_limits.units = 1_000_000;
        let loaded =
            load_report_schema(binding, resources, reader, &schema_limits, &schemas).unwrap();
        let mut report_limits = limits;
        report_limits.control_bytes = limits.report_bytes;
        let admit = |value: &Value| {
            loaded.validate_bytes(
                &schemas,
                &serde_json::to_vec(value).unwrap(),
                &report_limits,
                &regen_core::NeverCancel,
            )
        };
        // 200 unit rows hold 1,600 JSON values: the carrier is bounded by its units, as the inventory it states is.
        admit(&table(200)).unwrap();
        let over = admit(&table(201)).unwrap_err();
        assert_eq!(
            (
                over.disposition,
                over.message.contains("tabular report unit rows")
            ),
            (Disposition::LimitExceeded, true),
            "{}",
            over.message
        );
        // The same units as objects cost 13 values each, and stay counted by their values.
        admit(&listed(15)).unwrap();
        assert_eq!(
            admit(&listed(16)).unwrap_err().disposition,
            Disposition::ProtocolError
        );
    });
}
