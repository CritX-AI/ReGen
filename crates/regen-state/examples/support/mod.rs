// SPDX-License-Identifier: Apache-2.0
use regen_core::{ArtifactStorage, BindingStorage};
use regen_state::capacity::CapacityProfile;
use regen_state::{Declaration, DeclarationKind, bundle, contracts::*, example, logo, wire};
use std::path::Path;
pub(crate) mod resource_inventory;
pub fn input(
    identity: &wire::Identity,
    operation: ModelCallOperation,
    state: &[u8],
    command: Option<&[u8]>,
    prior: Option<&[u8]>,
) -> regen_core::Result<Vec<u8>> {
    input_inner(
        identity,
        operation,
        state,
        command,
        prior,
        None,
        CapacityProfile::BoundedV1,
    )
}
#[cfg(feature = "four-part")]
#[cfg_attr(
    test,
    expect(
        dead_code,
        reason = "J-TEST: only model_native uses the fixture inventory path"
    )
)]
pub fn input_with_inventory(
    identity: &wire::Identity,
    operation: ModelCallOperation,
    state: &[u8],
    command: Option<&[u8]>,
    prior: Option<&[u8]>,
    inventory: &Path,
    capacity: CapacityProfile,
) -> regen_core::Result<Vec<u8>> {
    input_inner(
        identity,
        operation,
        state,
        command,
        prior,
        Some(inventory),
        capacity,
    )
}
fn input_inner(
    identity: &wire::Identity,
    operation: ModelCallOperation,
    state: &[u8],
    command: Option<&[u8]>,
    prior: Option<&[u8]>,
    inventory: Option<&Path>,
    capacity: CapacityProfile,
) -> regen_core::Result<Vec<u8>> {
    let mut artifacts: Vec<(ArtifactStorage, Vec<u8>)> = Vec::new();
    let state = document(&mut artifacts, "input-state", &identity.state_schema, state)?;
    let command = command
        .map(|bytes| {
            document(
                &mut artifacts,
                "input-command",
                &identity.command_schema,
                bytes,
            )
        })
        .transpose()?;
    let prior_snapshot = prior
        .map(|bytes| {
            document(
                &mut artifacts,
                "input-snapshots",
                &identity.snapshot_schema,
                bytes,
            )
        })
        .transpose()?;
    let common = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        regen_core::sha256(regen_core::COMMON_SCHEMA_BYTES),
    )?;
    let mut resources = Vec::new();
    #[cfg(feature = "four-part")]
    let four_part_schemas = (identity.model.id() == "regen.four-part").then_some([
        regen_state::four_part::STATE_SCHEMA,
        regen_state::four_part::COMMAND_SCHEMA,
        regen_state::four_part::PROJECTION_SCHEMA,
        regen_state::four_part::SNAPSHOT_SCHEMA,
        regen_state::four_part::MODEL,
        regen_state::four_part::NUMERIC,
    ]);
    let schemas = if identity.model.id() == "regen.logo.cut-aperture" {
        [
            logo::STATE_SCHEMA,
            logo::COMMAND_SCHEMA,
            logo::PROJECTION_SCHEMA,
            logo::SNAPSHOT_SCHEMA,
            logo::MODEL,
            logo::NUMERIC,
        ]
    } else {
        [
            example::STATE_SCHEMA,
            example::COMMAND_SCHEMA,
            example::PROJECTION_SCHEMA,
            example::SNAPSHOT_SCHEMA,
            example::MODEL,
            example::NUMERIC,
        ]
    };
    #[cfg(feature = "four-part")]
    let schemas = four_part_schemas.unwrap_or(schemas);
    #[cfg(feature = "diagram-palette")]
    let schemas = if identity.model.id() == regen_state::diagram_palette::MODEL_ID {
        use regen_state::diagram_palette as palette;
        [
            palette::STATE_SCHEMA,
            palette::COMMAND_SCHEMA,
            palette::PROJECTION_SCHEMA,
            palette::SNAPSHOT_SCHEMA,
            palette::MODEL,
            palette::NUMERIC,
        ]
    } else {
        schemas
    };
    for (name, schema, bytes) in [
        ("state-schema", &identity.state_schema, schemas[0]),
        ("command-schema", &identity.command_schema, schemas[1]),
        ("projection-schema", &identity.projection_schema, schemas[2]),
        ("snapshot-schema", &identity.snapshot_schema, schemas[3]),
        ("common-schema", &common, regen_core::COMMON_SCHEMA_BYTES),
        ("model-contract", &identity.model, schemas[4]),
        ("numeric-policy", &identity.numeric_policy, schemas[5]),
    ] {
        let artifact = ArtifactStorage::capture(
            name,
            "model-resource",
            "application/json",
            schema.clone(),
            bytes,
        )?;
        artifacts.push((artifact.clone(), bytes.to_vec()));
        resources.push(wire::Resource {
            logical_id: name.into(),
            artifact,
            kind: wire::Kind::Schema,
            base: None,
        });
    }
    #[cfg(feature = "diagram-palette")]
    if identity.model.id() == regen_state::diagram_palette::MODEL_ID {
        use regen_render::diagram::{self, palette};
        for (name, id, bytes) in [
            (
                "diagram-configuration-schema",
                diagram::CONFIG_ID,
                diagram::CONFIG_SCHEMA,
            ),
            (
                "diagram-book-schema",
                diagram::DATA_ID,
                diagram::DATA_SCHEMA,
            ),
            (
                "diagram-palette-schema",
                "urn:regen:diagram:palette:1",
                palette::PALETTE_SCHEMA,
            ),
            (
                "diagram-view-context-schema",
                regen_state::diagram_palette::CONTEXT_ID,
                palette::VIEW_CONTEXT_SCHEMA,
            ),
            (
                "diagram-metadata-schema",
                "urn:regen:diagram:metadata:1",
                palette::METADATA_SCHEMA,
            ),
            (
                "diagram-colors-schema",
                "urn:regen:diagram:colors:1",
                palette::COLORS_SCHEMA,
            ),
        ] {
            let profile = BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes))?;
            let artifact = ArtifactStorage::capture(
                name,
                "model-resource",
                "application/json",
                profile,
                bytes,
            )?;
            artifacts.push((artifact.clone(), bytes.to_vec()));
            resources.push(wire::Resource {
                logical_id: name.into(),
                artifact,
                kind: wire::Kind::Schema,
                base: None,
            });
        }
    }
    for (name, role, profile) in [
        ("state", "model-state", &identity.state_schema),
        (
            "projection",
            "model-projection",
            &identity.projection_schema,
        ),
        ("snapshots", "model-snapshots", &identity.snapshot_schema),
        ("result", "model-result", &identity.model),
    ] {
        #[cfg(feature = "diagram-palette")]
        if identity.model.id() == regen_state::diagram_palette::MODEL_ID && name == "snapshots" {
            continue;
        }
        let declaration = Declaration {
            id: format!("output-{name}"),
            role: role.into(),
            media_type: "application/json".into(),
            profile: profile.clone(),
            kind: if name == "result" {
                DeclarationKind::Report
            } else {
                DeclarationKind::PrimaryOptional
            },
            maximum_bytes: regen_state::MAX_BUNDLE as u64,
        };
        let bytes = serde_json::to_vec(&declaration).map_err(wire::json_error)?;
        let id = format!("declare-{name}");
        let artifact = ArtifactStorage::capture(
            &id,
            "output-declaration",
            "application/json",
            common.clone(),
            &bytes,
        )?;
        artifacts.push((artifact.clone(), bytes));
        resources.push(wire::Resource {
            logical_id: id,
            artifact,
            kind: wire::Kind::Data,
            base: None,
        });
    }
    if let Some(path) = inventory {
        for loaded in resource_inventory::load(path, &resources)? {
            artifacts.push((loaded.resource.artifact.clone(), loaded.bytes));
            resources.push(loaded.resource);
        }
    }
    let mut resources = wire::Resources {
        format: "regen.resources/1".into(),
        resolution: "portable-relative-exact/1".into(),
        resources,
        closure_sha256: String::new(),
    };
    resources.closure_sha256 = resources.with_view(regen_state::resource_closure)??;
    let call = wire::Call {
        format: "regen.model-call/1".into(),
        operation,
        model: identity.clone(),
        state,
        command,
        prior_snapshot,
        resources,
        limits: capacity.limits(),
    };
    let metadata = serde_json::to_vec(&call).map_err(wire::json_error)?;
    let refs: Vec<_> = artifacts
        .iter()
        .map(|(a, b)| (a.id(), b.as_slice()))
        .collect();
    bundle::encode_with_profile(&metadata, &refs, capacity)
}
fn document(
    artifacts: &mut Vec<(ArtifactStorage, Vec<u8>)>,
    id: &str,
    schema: &BindingStorage,
    bytes: &[u8],
) -> regen_core::Result<wire::Document> {
    let artifact =
        ArtifactStorage::capture(id, "model-input", "application/json", schema.clone(), bytes)?;
    artifacts.push((artifact.clone(), bytes.to_vec()));
    Ok(wire::Document {
        artifact,
        schema: schema.clone(),
    })
}
pub fn result(bytes: &[u8]) -> regen_core::Result<example::ResultRecord> {
    wire::decode(bundle::decode(bytes)?.metadata)
}
pub fn emitted<'a>(bytes: &'a [u8], role: &str) -> regen_core::Result<Option<&'a [u8]>> {
    let frame = bundle::decode(bytes)?;
    let result: example::ResultRecord = wire::decode(frame.metadata)?;
    let d = match role {
        "state" => result.state,
        "projection" => result.projection,
        "snapshot" => result.snapshot,
        _ => None,
    };
    Ok(d.and_then(|d| {
        frame
            .artifacts
            .iter()
            .find(|(id, _)| *id == d.artifact.id())
            .map(|(_, b)| *b)
    }))
}
