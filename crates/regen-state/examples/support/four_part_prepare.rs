// SPDX-License-Identifier: Apache-2.0
//! Prepare a complete observed FourPart bundle; never discover artwork or authority.
use regen_core::{BindingStorage, sha256};
use regen_state::{
    bundle, capacity::CapacityProfile, contracts::ModelCallOperation, example, four_part, wire,
};
use std::{env, fs, io::Write, path::Path};

use crate::support::resource_inventory;

fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options.open(path)?;
    output.write_all(bytes)?;
    output.sync_all()
}

pub fn prepare(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args.len() != 6 {
        return Err("prepare-four-part ROOT TOOLCHAIN_OBSERVATION WASM_MODULE RESOURCE_INVENTORY INITIAL_STATE NEW_OUTPUT_DIRECTORY".into());
    }
    let capacity = CapacityProfile::LargeV1;
    let root = Path::new(&args[0]).canonicalize()?;
    let output = Path::new(&args[5]);
    let source = crate::model_sources::bytes();
    let toolchain =
        resource_inventory::read(Path::new(&args[1]), capacity.resource_bytes() as u64)?;
    let wasm = resource_inventory::read(Path::new(&args[2]), capacity.resource_bytes() as u64)?;
    let native = resource_inventory::read(&env::current_exe()?, capacity.resource_bytes() as u64)?;
    let dependencies =
        resource_inventory::read(&root.join("Cargo.lock"), capacity.resource_bytes() as u64)?;
    if dependencies != include_bytes!("../../../../Cargo.lock") {
        return Err("dependency inventory differs from this compiled native observer".into());
    }
    let observed_bytes = [&source, &toolchain, &wasm, &native, &dependencies]
        .iter()
        .try_fold(0usize, |sum, bytes| {
            sum.checked_add(bytes.len())
                .ok_or("observation size overflow")
        })?;
    if observed_bytes > capacity.observations_bytes() {
        return Err(
            "complete model observations exceed the explicitly selected LargeV1 profile".into(),
        );
    }
    let binding = |id: &str, bytes: &[u8]| BindingStorage::new(id, "1.0.0", sha256(bytes));
    let identity = wire::Identity {
        model: binding("regen.four-part", four_part::MODEL)?,
        state_schema: binding("urn:regen:four-part:state:1", four_part::STATE_SCHEMA)?,
        command_schema: binding("urn:regen:four-part:command:1", four_part::COMMAND_SCHEMA)?,
        projection_schema: binding(
            "urn:regen:four-part:projection:1",
            four_part::PROJECTION_SCHEMA,
        )?,
        snapshot_schema: binding(
            "urn:regen:four-part:snapshots:1",
            four_part::SNAPSHOT_SCHEMA,
        )?,
        source: Some(wire::BytesIdentity::capture(&source)),
        toolchain: Some(binding("regen.example.toolchain", &toolchain)?),
        native_provider: Some(binding("regen.example.native-provider", &native)?),
        wasm_module: Some(wire::BytesIdentity::capture(&wasm)),
        abi: "regen.model.linear-memory/1".into(),
        numeric_policy: binding("regen.four-part.integer-palette-policy", four_part::NUMERIC)?,
        dependency_inventory: Some(wire::BytesIdentity::capture(&dependencies)),
    };
    identity.validate()?;
    let state = resource_inventory::read(Path::new(&args[4]), four_part::MAX_TOTAL)?;
    let input = crate::support::input_with_inventory(
        &identity,
        ModelCallOperation::Project,
        &state,
        None,
        None,
        Path::new(&args[3]),
        capacity,
    )?;
    let result = bundle::evaluate_with_profile(&input, &identity, capacity)?;
    let result_frame = bundle::decode_with_profile(&result, capacity)?;
    let report: example::ResultRecord = wire::decode(result_frame.metadata)?;
    if report.disposition != "completed" {
        return Err("initial FourPart projection did not complete".into());
    }
    let projection_ref = report
        .projection
        .as_ref()
        .ok_or("initial FourPart projection missing")?;
    let projection = result_frame
        .artifacts
        .iter()
        .find(|(id, _)| *id == projection_ref.artifact.id())
        .map(|(_, bytes)| *bytes)
        .ok_or("initial FourPart projection body missing")?;
    projection_ref.artifact.verify(projection)?;
    let input_frame = bundle::decode_with_profile(&input, capacity)?;
    let call: wire::Call = wire::decode(input_frame.metadata)?;
    // All selected inputs and initial native evaluation precede output creation.
    let mut directory = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(output)?;
    directory.create(output.join("resources"))?;
    for (name, bytes) in [
        ("source.bundle", source.as_slice()),
        ("toolchain.txt", toolchain.as_slice()),
        ("native.bin", native.as_slice()),
        ("model.wasm", wasm.as_slice()),
        ("Cargo.lock", dependencies.as_slice()),
        ("model.json", four_part::MODEL),
        ("state.schema.json", four_part::STATE_SCHEMA),
        ("command.schema.json", four_part::COMMAND_SCHEMA),
        ("projection.schema.json", four_part::PROJECTION_SCHEMA),
        ("snapshot.schema.json", four_part::SNAPSHOT_SCHEMA),
        ("specimen.schema.json", four_part::SPECIMEN_SCHEMA),
        ("recipe.schema.json", four_part::RECIPE_SCHEMA),
        ("numeric.json", four_part::NUMERIC),
        ("common.schema.json", regen_core::COMMON_SCHEMA_BYTES),
        ("capacity-profile.json", capacity.bytes()),
        ("initial-state.json", state.as_slice()),
        ("initial-call.bin", input.as_slice()),
        ("initial-result.bin", result.as_slice()),
        ("initial-projection.json", projection),
    ] {
        write_new(&output.join(name), bytes)?;
    }
    write_new(
        &output.join("identity.json"),
        &serde_json::to_vec_pretty(&identity)?,
    )?;
    write_new(
        &output.join("resources.json"),
        &serde_json::to_vec_pretty(&call.resources)?,
    )?;
    let mut retained = Vec::with_capacity(call.resources.resources.len());
    for (index, resource) in call.resources.resources.iter().enumerate() {
        let bytes = input_frame
            .artifacts
            .iter()
            .find(|(id, _)| *id == resource.artifact.id())
            .map(|(_, bytes)| *bytes)
            .ok_or("declared initial resource body missing")?;
        resource.artifact.verify(bytes)?;
        let path = format!("resources/{index:03}.bin");
        write_new(&output.join(&path), bytes)?;
        retained.push(serde_json::json!({"resource":resource,"path":path}));
    }
    write_new(
        &output.join("PREPARATION.json"),
        &serde_json::to_vec_pretty(&serde_json::json!({
            "format":"regen.four-part-model-preparation/1", "capacity_profile":capacity.id(),
            "source_basis":"exact compiled-in selected model/render/vendor production source closure",
            "observation_bytes":observed_bytes, "initial_evaluation":"completed",
            "resources":retained, "qualification":"not_claimed", "domain_acceptance":"not_established"
        }))?,
    )?;
    Ok(())
}
