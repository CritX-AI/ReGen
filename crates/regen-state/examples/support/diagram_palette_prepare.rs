// SPDX-License-Identifier: Apache-2.0
//! Explicit opt-in native observation; consumes an already-built WASM module.
use crate::support::resource_inventory;
use regen_core::{BindingStorage, sha256};
use regen_render::diagram::{self, palette::PreviewContext};
use regen_state::{
    bundle, capacity::CapacityProfile, contracts::ModelCallOperation, diagram_palette as palette,
    example, wire,
};
use std::{env, fs, io::Write, path::Path};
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
// Keep only catalog bindings in memory; release each native preview before rendering the next.
fn prepare_gallery(
    root: &Path,
    output: &Path,
    identity: &wire::Identity,
    configuration: &diagram::Config,
    capacity: CapacityProfile,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let capture = |path: &str, bytes: &[u8]| {
        serde_json::json!({
            "path":path, "bytes":bytes.len(), "sha256":sha256(bytes)
        })
    };
    fs::create_dir(output.join("previews"))?;
    let config_bytes = serde_json::to_vec_pretty(configuration)?;
    write_new(&output.join("gallery-config.json"), &config_bytes)?;
    let mut samples = Vec::with_capacity(crate::model_sources::DIAGRAM_SOURCES.len());
    let limits = capacity.limits();
    for &(source_path, compiled) in crate::model_sources::DIAGRAM_SOURCES {
        let bytes = resource_inventory::read(&root.join(source_path), palette::MAX_BOOK as u64)?;
        if bytes != compiled {
            return Err(
                format!("gallery source differs from compiled observer: {source_path}").into(),
            );
        }
        let book = diagram::decode(&bytes, &limits, &regen_core::NeverCancel)?;
        let view = book
            .views
            .iter()
            .find(|view| view.id == book.root)
            .ok_or("gallery root view missing")?;
        let path = source_path
            .strip_prefix("examples/diagrams/")
            .ok_or("gallery source path")?;
        let id = Path::new(path)
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or("gallery source ID")?;
        let kind_label = if id == "uml-class" {
            "UML class".into()
        } else {
            let words = id.replace('-', " ");
            let mut chars = words.chars();
            format!(
                "{}{}",
                chars.next().ok_or("gallery label")?.to_uppercase(),
                chars.as_str()
            )
        };
        let retained = format!("examples/{path}");
        fs::create_dir_all(
            output
                .join(&retained)
                .parent()
                .ok_or("gallery source parent")?,
        )?;
        write_new(&output.join(&retained), &bytes)?;
        let mut previews = serde_json::Map::new();
        // Appearance is reader context; retain the exact initial authored configuration unchanged.
        for (appearance, name) in [
            (diagram::Appearance::Light, "light"),
            (diagram::Appearance::Dark, "dark"),
        ] {
            let context = PreviewContext {
                format: "regen.diagram-view/1".into(),
                view: book.root.clone(),
                selection: None,
                appearance,
                presentation: None,
            };
            let preview = diagram::render_view_preview(
                &bytes,
                configuration,
                &context,
                &limits,
                &regen_core::NeverCancel,
            )?;
            let path = format!("previews/{id}-{name}.svg");
            write_new(&output.join(&path), &preview.svg)?;
            let mut product = capture(&path, &preview.svg);
            product["media_type"] = "image/svg+xml".into();
            product["context"] = serde_json::to_value(&context)?;
            previews.insert(name.into(), product);
        }
        samples.push(serde_json::json!({
            "id":id, "label":format!("{kind_label}: {}", book.title),
            "type_label":kind_label, "description":book.description, "kind":view.layout.kind(),
            "view_count":book.views.len(), "root":book.root,
            "source":source_path, "artifact":capture(&retained, &bytes), "previews":previews
        }));
    }
    let gallery = serde_json::to_vec_pretty(&serde_json::json!({
        "format":"regen.diagram-studio-gallery/1", "model":identity,
        "capacity_profile":capacity.id(), "configuration":capture("gallery-config.json", &config_bytes),
        "samples":samples
    }))?;
    write_new(&output.join("GALLERY.json"), &gallery)?;
    Ok(capture("GALLERY.json", &gallery))
}
pub fn prepare(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args.len() != 4 {
        return Err(
            "prepare-diagram-palette ROOT TOOLCHAIN_OBSERVATION WASM_MODULE NEW_OUTPUT_DIRECTORY"
                .into(),
        );
    }
    let root = std::path::absolute(&args[0])?;
    let output = Path::new(&args[3]);
    let source = crate::model_sources::bytes();
    let capacity = CapacityProfile::BoundedV1;
    let maximum = capacity.observations_bytes() as u64;
    let toolchain = resource_inventory::read(Path::new(&args[1]), maximum)?;
    let wasm = resource_inventory::read(Path::new(&args[2]), maximum)?;
    let native = resource_inventory::read(&env::current_exe()?, maximum)?;
    let dependencies = resource_inventory::read(&root.join("Cargo.lock"), maximum)?;
    if dependencies != include_bytes!("../../../../Cargo.lock") {
        return Err("dependency inventory differs from this compiled observer".into());
    }
    let observed_bytes = [&source, &toolchain, &wasm, &native, &dependencies]
        .iter()
        .try_fold(0usize, |sum, bytes| {
            sum.checked_add(bytes.len())
                .ok_or("observation size overflow")
        })?;
    if observed_bytes > capacity.observations_bytes() {
        return Err("complete palette observations exceed BoundedV1 observation capacity".into());
    }
    let binding = |id: &str, bytes: &[u8]| BindingStorage::new(id, "1.0.0", sha256(bytes));
    let identity = wire::Identity {
        model: binding(palette::MODEL_ID, palette::MODEL)?,
        state_schema: binding("urn:regen:diagram-studio:state:1", palette::STATE_SCHEMA)?,
        command_schema: binding(
            "urn:regen:diagram-studio:command:1",
            palette::COMMAND_SCHEMA,
        )?,
        projection_schema: binding(
            "urn:regen:diagram-studio:projection:1",
            palette::PROJECTION_SCHEMA,
        )?,
        snapshot_schema: binding(
            "urn:regen:diagram-studio:snapshots:1",
            palette::SNAPSHOT_SCHEMA,
        )?,
        source: Some(wire::BytesIdentity::capture(&source)),
        toolchain: Some(binding("regen.example.toolchain", &toolchain)?),
        native_provider: Some(binding("regen.example.native-provider", &native)?),
        wasm_module: Some(wire::BytesIdentity::capture(&wasm)),
        abi: "regen.model.linear-memory/1".into(),
        numeric_policy: binding("regen.diagram-studio.integer-policy", palette::NUMERIC)?,
        dependency_inventory: Some(wire::BytesIdentity::capture(&dependencies)),
    };
    identity.validate()?;
    let state = serde_json::to_vec(&palette::State::default())?;
    let input = crate::support::input(&identity, ModelCallOperation::Project, &state, None, None)?;
    let result = bundle::evaluate(&input, &identity)?;
    let frame = bundle::decode(&result)?;
    let report: example::ResultRecord = wire::decode(frame.metadata)?;
    if report.disposition != "completed" {
        return Err("initial palette native projection did not complete".into());
    }
    let projection_ref = report
        .projection
        .as_ref()
        .ok_or("initial palette projection missing")?;
    let projection = frame
        .artifacts
        .iter()
        .find(|(id, _)| *id == projection_ref.artifact.id())
        .map(|(_, bytes)| *bytes)
        .ok_or("initial palette projection body missing")?;
    projection_ref.artifact.verify(projection)?;
    let call_frame = bundle::decode(&input)?;
    let call: wire::Call = wire::decode(call_frame.metadata)?;
    // No output is created until the complete native call and all observations exist.
    let mut directory = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(output)?;
    directory.create(output.join("resources"))?;
    directory.create(output.join("products"))?;
    for (name, bytes) in [
        ("source.bundle", source.as_slice()),
        ("toolchain.txt", toolchain.as_slice()),
        ("native.bin", native.as_slice()),
        ("model.wasm", wasm.as_slice()),
        ("Cargo.lock", dependencies.as_slice()),
        ("model.json", palette::MODEL),
        ("state.schema.json", palette::STATE_SCHEMA),
        ("command.schema.json", palette::COMMAND_SCHEMA),
        ("projection.schema.json", palette::PROJECTION_SCHEMA),
        ("snapshot.schema.json", palette::SNAPSHOT_SCHEMA),
        ("numeric.json", palette::NUMERIC),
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
        let bytes = call_frame
            .artifacts
            .iter()
            .find(|(id, _)| *id == resource.artifact.id())
            .map(|(_, bytes)| *bytes)
            .ok_or("initial resource body missing")?;
        resource.artifact.verify(bytes)?;
        let path = format!("resources/{index:03}.bin");
        write_new(&output.join(&path), bytes)?;
        retained.push(serde_json::json!({"resource":resource,"path":path}));
    }
    let projection: palette::Projection = wire::decode(projection)?;
    let mut products = Vec::new();
    for product in &projection.products {
        let bytes = match product.id() {
            "diagram-palette-config" => projection.export_json.as_bytes(),
            "diagram-palette-preview" => projection.preview_html.as_bytes(),
            "diagram-palette-viewport" => projection.preview_svg.as_bytes(),
            _ => return Err("unknown native palette product".into()),
        };
        product.verify(bytes)?;
        let path = format!("products/{}.bin", product.id());
        write_new(&output.join(&path), bytes)?;
        products.push(serde_json::json!({"artifact":product,"path":path}));
    }
    let gallery = prepare_gallery(
        &root,
        output,
        &identity,
        &projection.configuration,
        capacity,
    )?;
    write_new(
        &output.join("PREPARATION.json"),
        &serde_json::to_vec_pretty(&serde_json::json!({
            "format":"regen.diagram-palette-model-preparation/1", "capacity_profile":capacity.id(),
            "source_basis":"exact compiled-in complete model/render/vendor/source closure", "observation_bytes":observed_bytes,
            "initial_evaluation":"completed", "resources":retained, "products":products, "gallery":gallery,
            "qualification":"not_claimed", "domain_acceptance":"not_established"
        }))?,
    )?;
    Ok(())
}
