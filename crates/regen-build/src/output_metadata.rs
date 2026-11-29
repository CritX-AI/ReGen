// SPDX-License-Identifier: Apache-2.0
//! Opt-in descriptive names, never byte authority or a filesystem grant.
use crate::{AcceptedGeneration, assurance::metadata::InventoryStorage, control};
use regen_core::{Result, contracts::*};
use std::collections::BTreeSet;

/// Call only after every Report has passed the selected result schema. This
/// does not reinterpret unrelated historical OutputInventory reports.
pub(crate) fn finalize(
    request: &str,
    generation: &mut AcceptedGeneration,
    limits: &Limits,
) -> Result<()> {
    let mut reports = generation
        .outputs
        .iter()
        .filter(|a| a.kind == "report" && a.metadata.role() == "output-metadata");
    let Some(report) = reports.next() else {
        return Ok(());
    };
    if reports.next().is_some() {
        return Err(control::protocol("ambiguous output-metadata Report"));
    }
    let mut selected = *limits;
    selected.control_bytes = limits.report_bytes;
    let bytes = report.read_bytes(limits.report_bytes, &regen_core::NeverCancel)?;
    let value = control::parse(&bytes, &selected)?;
    control::Schemas::new()?.check("OutputInventory", &value)?;
    let inventory: InventoryStorage =
        serde_json::from_value(value).map_err(|e| control::protocol(e.to_string()))?;
    if inventory.format != "regen.outputs/1" || inventory.request_id != request {
        return Err(control::protocol("output-metadata request/format mismatch"));
    }
    let expected = generation
        .outputs
        .iter()
        .filter(|a| a.kind != "report")
        .count();
    if inventory.entries.len() != expected
        || inventory.entries.len() as u64 > limits.outputs
        || (inventory.entries.len() as u64).saturating_mul(4096) > limits.memory_bytes / 8
    {
        return Err(control::protocol(
            "output-metadata must cover exactly primary/support outputs",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut finalized = Vec::with_capacity(inventory.entries.len());
    for entry in inventory.entries {
        entry
            .artifact
            .validate()
            .map_err(|e| control::protocol(e.message))?;
        if !seen.insert(entry.artifact.id().to_owned()) {
            return Err(control::protocol("duplicate output-metadata identity"));
        }
        let index = generation
            .outputs
            .iter()
            .position(|a| a.kind != "report" && a.metadata.id() == entry.artifact.id())
            .ok_or_else(|| control::protocol("foreign output-metadata identity"))?;
        let actual = &generation.outputs[index];
        let kind_matches = matches!(
            (actual.kind.as_str(), entry.kind),
            ("primary_required", OutputEntryKind::PrimaryRequired)
                | ("primary_optional", OutputEntryKind::PrimaryOptional)
                | ("inverse_support", OutputEntryKind::InverseSupport)
        );
        let binding_matches = actual.metadata.with_view(|observed| {
            entry.artifact.with_view(|desired| {
                crate::artifact_equal(
                    observed,
                    &ArtifactRef {
                        display_name: observed.display_name,
                        ..*desired
                    },
                )
            })
        });
        if !kind_matches || !binding_matches {
            return Err(control::protocol(
                "output-metadata differs from completed payload observation",
            ));
        }
        finalized.push((index, entry.artifact));
    }
    // Do not attach even the first name until every binding/kind has matched.
    // Moving the complete validated metadata avoids copying names/other fields;
    // its non-name fields are exactly equal to host-observed completed bytes.
    drop(bytes);
    for (index, metadata) in finalized {
        generation.outputs[index].metadata = metadata;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AcceptedArtifact, payload::Payload};
    use regen_core::{ArtifactStorage, BindingStorage, NeverCancel};
    use serde_json::{Value, json};

    fn artifact(
        id: &str,
        kind: &str,
        bytes: &[u8],
        custody: &regen_core::ByteLedger,
    ) -> AcceptedArtifact {
        let profile = BindingStorage::new(
            "urn:regen:contract:common:1",
            "1.0.0",
            crate::COMMON_SCHEMA_SHA256,
        )
        .unwrap();
        AcceptedArtifact {
            metadata: ArtifactStorage::capture(
                id,
                if kind == "report" {
                    "output-metadata"
                } else {
                    "payload"
                },
                "application/json",
                profile,
                bytes,
            )
            .unwrap(),
            payload: Payload::evidence(
                bytes.to_vec(),
                &crate::PayloadStore::memory_shared(&Limits::bounded(), custody.clone()),
            )
            .unwrap(),
            kind: kind.into(),
        }
    }
    fn observed() -> AcceptedGeneration {
        let custody = regen_core::ByteLedger::new(Limits::bounded().spool_bytes);
        AcceptedGeneration {
            request_id: "current".into(),
            report_maximum: Limits::bounded().report_bytes,
            outputs: vec![
                artifact("first", "primary_required", b"false", &custody),
                artifact("second", "inverse_support", b"false", &custody),
            ],
            custody,
        }
    }
    fn inventory(generation: &AcceptedGeneration) -> Value {
        let mut value: Value =
            serde_json::from_slice(&generation.inventory_json().unwrap()).unwrap();
        for entry in value["entries"].as_array_mut().unwrap() {
            entry["artifact"]["display_name"] = json!("Same bytes 😀");
        }
        value
    }
    fn append(generation: &mut AcceptedGeneration, value: &Value) {
        let bytes = serde_json::to_vec(value).unwrap();
        generation
            .outputs
            .push(artifact("names", "report", &bytes, &generation.custody));
    }
    #[test]
    fn exact_complete_names_keep_byte_bindings_and_duplicate_labels() {
        let mut generation = observed();
        let value = inventory(&generation);
        append(&mut generation, &value);
        let report_digest = generation
            .get("names")
            .unwrap()
            .metadata
            .digest()
            .to_owned();
        finalize("current", &mut generation, &Limits::bounded()).unwrap();
        for output in &generation.outputs[..2] {
            output
                .metadata
                .with_view(|a| assert_eq!(a.display_name, Some("Same bytes 😀")));
            output.verify(&NeverCancel).unwrap();
        }
        assert_eq!(
            generation.get("names").unwrap().metadata.digest(),
            report_digest
        );
        let final_inventory: Value =
            serde_json::from_slice(&generation.inventory_json().unwrap()).unwrap();
        assert_eq!(
            final_inventory["entries"][0]["artifact"]["display_name"],
            "Same bytes 😀"
        );
    }
    #[test]
    fn every_mismatched_binding_rejects_atomically() {
        let cases: &[fn(&mut Value)] = &[
            |v| v["request_id"] = json!("replayed"),
            |v| v["entries"][1]["artifact"]["id"] = json!("foreign"),
            |v| v["entries"][1]["artifact"]["id"] = json!("first"),
            |v| v["entries"][1]["artifact"]["role"] = json!("other"),
            |v| v["entries"][1]["artifact"]["media_type"] = json!("text/plain"),
            |v| v["entries"][1]["artifact"]["profile"]["id"] = json!("other"),
            |v| v["entries"][1]["artifact"]["profile"]["version"] = json!("2.0.0"),
            |v| v["entries"][1]["artifact"]["profile"]["sha256"] = json!("0".repeat(64)),
            |v| v["entries"][1]["artifact"]["bytes"] = json!(4),
            |v| v["entries"][1]["artifact"]["sha256"] = json!("0".repeat(64)),
            |v| v["entries"][1]["kind"] = json!("primary_optional"),
            |v| {
                v["entries"].as_array_mut().unwrap().pop();
            },
            |v| {
                let extra = v["entries"][0].clone();
                v["entries"].as_array_mut().unwrap().push(extra);
            },
            |v| v["entries"][1]["artifact"]["display_name"] = json!("../path"),
            |v| v["entries"][1]["artifact"]["display_name"] = json!("back\\slash"),
            |v| v["entries"][1]["artifact"]["display_name"] = json!("line\nbreak"),
            |v| v["entries"][1]["artifact"]["display_name"] = json!("x".repeat(257)),
        ];
        for mutate in cases {
            let mut generation = observed();
            let mut value = inventory(&generation);
            mutate(&mut value);
            append(&mut generation, &value);
            assert!(finalize("current", &mut generation, &Limits::bounded()).is_err());
            for output in &generation.outputs[..2] {
                output
                    .metadata
                    .with_view(|a| assert!(a.display_name.is_none()));
            }
            assert_eq!(
                generation
                    .get("names")
                    .unwrap()
                    .read_bytes(1 << 20, &NeverCancel)
                    .unwrap()
                    .as_ref(),
                serde_json::to_vec(&value).unwrap()
            );
        }
    }
    #[test]
    fn only_explicit_unambiguous_report_role_opts_in() {
        let mut generation = observed();
        let mut report = artifact(
            "historical",
            "report",
            b"unrelated body",
            &generation.custody,
        );
        report.metadata = report
            .metadata
            .with_view(|a| {
                ArtifactStorage::from_view(&ArtifactRef {
                    role: &Id("output-inventory"),
                    ..*a
                })
            })
            .unwrap();
        generation.outputs.push(report);
        finalize("current", &mut generation, &Limits::bounded()).unwrap();
        let mut selected = observed();
        let value = inventory(&selected);
        append(&mut selected, &value);
        selected.outputs.push(artifact(
            "second-names",
            "report",
            &serde_json::to_vec(&value).unwrap(),
            &selected.custody,
        ));
        assert!(finalize("current", &mut selected, &Limits::bounded()).is_err());
        assert!(
            selected.outputs[0]
                .metadata
                .with_view(|a| a.display_name.is_none())
        );
    }
}
