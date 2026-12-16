// SPDX-License-Identifier: Apache-2.0
//! Test-host observations over the independent synthetic public four-tile data.
//! Not an E1/native/WASM qualification observation.
#![allow(
    dead_code,
    reason = "shared by the four_part and four_part_projection tests, each using a subset"
)]
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, NeverCancel, ReadError, Result,
    contracts::{ArtifactRef, Limits},
};
use regen_state::{
    Declaration, DeclarationKind, bundle, contracts::ModelCallOperation, four_part::*,
    four_part_projection as projector, wire,
};
use serde::{Deserialize, Serialize};

const DEMO: &[u8] =
    include_bytes!("../../../../examples/logo-studio/four-part/four-part-demo.json");
const SVG: &[u8] =
    include_bytes!("../../../../examples/logo-studio/four-part/four-part-demo.svg.tera");
const CSS: &[u8] =
    include_bytes!("../../../../examples/logo-studio/four-part/four-part-demo.css.tera");
#[derive(Deserialize)]
struct Demo {
    title: String,
    specimen: DemoSpecimen,
    svg_namespace: String,
    views: [ViewInstance; 7],
    material: Material,
}
#[derive(Deserialize)]
struct DemoSpecimen {
    id: String,
    parts: [NamedSlot; 4],
    roles: [NamedSlot; 4],
    default_mapping: [u8; 4],
    palettes: Vec<PalettePreset>,
    default_palette: String,
}
#[derive(Serialize)]
struct SourceMap {
    format: &'static str,
    sources: Vec<ArtifactStorage>,
    spans: Vec<Span>,
}
#[derive(Serialize)]
struct Span {
    template: &'static str,
    template_start: u64,
    template_end: u64,
    source: &'static str,
    source_start: Option<u64>,
    source_end: Option<u64>,
    relation: &'static str,
}
pub fn binding(id: &str, bytes: &[u8]) -> BindingStorage {
    BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes)).unwrap()
}
pub struct Fixture {
    pub identity: wire::Identity,
    pub state: State,
    pub resources: wire::Resources,
    pub artifacts: Vec<(ArtifactStorage, Vec<u8>)>,
}
impl ArtifactReader for Fixture {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        out: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let (ref_, bytes) = self
            .artifacts
            .iter()
            .find(|(a, _)| a.id() == artifact.id.0)
            .ok_or(ReadError::UnknownHandle)?;
        if !ref_.matches(artifact) {
            return Err(ReadError::ChangedBytes);
        }
        let offset = usize::try_from(offset).map_err(|_| ReadError::OutOfBounds)?;
        if offset > bytes.len() {
            return Err(ReadError::OutOfBounds);
        }
        let n = out.len().min(bytes.len() - offset);
        out[..n].copy_from_slice(&bytes[offset..offset + n]);
        Ok(n)
    }
}
impl Fixture {
    pub fn add(
        &mut self,
        id: &str,
        bytes: &[u8],
        mime: &str,
        profile: BindingStorage,
        kind: wire::Kind,
    ) -> ArtifactStorage {
        let artifact =
            ArtifactStorage::capture(id, "model-resource", mime, profile, bytes).unwrap();
        self.resources.resources.push(wire::Resource {
            logical_id: id.into(),
            artifact: artifact.clone(),
            kind,
            base: None,
        });
        self.artifacts.push((artifact.clone(), bytes.to_vec()));
        artifact
    }
    pub fn finish(&mut self) {
        self.resources.closure_sha256 = self
            .resources
            .with_view(regen_state::resource_closure)
            .unwrap()
            .unwrap();
    }
    pub fn state_document(&mut self) -> wire::Document {
        let bytes = serde_json::to_vec(&self.state).unwrap();
        let artifact = ArtifactStorage::capture(
            "test-authored-state",
            "model-input",
            "application/json",
            self.identity.state_schema.clone(),
            &bytes,
        )
        .unwrap();
        self.artifacts.retain(|(a, _)| a.id() != artifact.id());
        self.artifacts.push((artifact.clone(), bytes));
        wire::Document {
            artifact,
            schema: self.identity.state_schema.clone(),
        }
    }
    pub fn projection(&mut self) -> Result<Projection> {
        let document = self.state_document();
        self.resources.with_view(|resources| {
            projector::project(
                &self.state,
                &self.identity,
                &document,
                resources,
                self,
                &Limits::bounded(),
                &NeverCancel,
            )
        })?
    }
    pub fn input(
        &self,
        operation: ModelCallOperation,
        command: Option<&[u8]>,
        prior: Option<&[u8]>,
    ) -> Result<Vec<u8>> {
        let mut artifacts = self.artifacts.clone();
        artifacts.retain(|(a, _)| a.id() != "test-authored-state");
        let state_bytes = serde_json::to_vec(&self.state).unwrap();
        let document = |artifacts: &mut Vec<(ArtifactStorage, Vec<u8>)>,
                        id: &str,
                        schema: &BindingStorage,
                        bytes: &[u8]|
         -> Result<wire::Document> {
            let artifact = ArtifactStorage::capture(
                id,
                "model-input",
                "application/json",
                schema.clone(),
                bytes,
            )?;
            artifacts.push((artifact.clone(), bytes.to_vec()));
            Ok(wire::Document {
                artifact,
                schema: schema.clone(),
            })
        };
        let state = document(
            &mut artifacts,
            "test-authored-state",
            &self.identity.state_schema,
            &state_bytes,
        )?;
        let command = command
            .map(|bytes| {
                document(
                    &mut artifacts,
                    "test-command",
                    &self.identity.command_schema,
                    bytes,
                )
            })
            .transpose()?;
        let prior_snapshot = prior
            .map(|bytes| {
                document(
                    &mut artifacts,
                    "test-snapshots",
                    &self.identity.snapshot_schema,
                    bytes,
                )
            })
            .transpose()?;
        let call = wire::Call {
            format: "regen.model-call/1".into(),
            operation,
            model: self.identity.clone(),
            state,
            command,
            prior_snapshot,
            resources: self.resources.clone(),
            limits: Limits::bounded(),
        };
        let metadata = serde_json::to_vec(&call).unwrap();
        let artifacts: Vec<_> = artifacts
            .iter()
            .map(|(a, b)| (a.id(), b.as_slice()))
            .collect();
        bundle::encode(&metadata, &artifacts)
    }
}
pub fn fixture() -> Fixture {
    let d: Demo = serde_json::from_slice(DEMO).unwrap();
    let executable = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let identity = wire::Identity {
        model: binding("regen.four-part", MODEL),
        state_schema: binding("urn:regen:four-part:state:1", STATE_SCHEMA),
        command_schema: binding("urn:regen:four-part:command:1", COMMAND_SCHEMA),
        projection_schema: binding("urn:regen:four-part:projection:1", PROJECTION_SCHEMA),
        snapshot_schema: binding("urn:regen:four-part:snapshots:1", SNAPSHOT_SCHEMA),
        source: Some(wire::BytesIdentity::capture(include_bytes!(
            "../../src/four_part.rs"
        ))),
        toolchain: Some(binding(
            "regen.four-part.test-toolchain",
            include_bytes!("../../../../rust-toolchain.toml"),
        )),
        native_provider: Some(binding("regen.four-part.test-provider", &executable)),
        wasm_module: None,
        abi: "regen.model.linear-memory/1".into(),
        numeric_policy: binding("regen.four-part.integer-palette-policy", NUMERIC),
        dependency_inventory: Some(wire::BytesIdentity::capture(include_bytes!(
            "../../../../Cargo.lock"
        ))),
    };
    let empty = State {
        format: "regen.four-part-state/1".into(),
        revision: 0,
        specimen: binding("unbound", b""),
        recipe: binding("unbound", b""),
        title: String::new(),
        mapping: [0, 1, 2, 3],
        palette: PaletteRecipe::Literal {
            colors: [[0; 3]; 4],
        },
    };
    let mut f = Fixture {
        identity,
        state: empty,
        resources: wire::Resources {
            format: "regen.resources/1".into(),
            resolution: "portable-relative-exact/1".into(),
            resources: Vec::new(),
            closure_sha256: String::new(),
        },
        artifacts: Vec::new(),
    };
    for (id, bytes, profile) in [
        ("model-contract", MODEL, f.identity.model.clone()),
        (
            "state-schema",
            STATE_SCHEMA,
            f.identity.state_schema.clone(),
        ),
        (
            "command-schema",
            COMMAND_SCHEMA,
            f.identity.command_schema.clone(),
        ),
        (
            "projection-schema",
            PROJECTION_SCHEMA,
            f.identity.projection_schema.clone(),
        ),
        (
            "snapshot-schema",
            SNAPSHOT_SCHEMA,
            f.identity.snapshot_schema.clone(),
        ),
        ("numeric-policy", NUMERIC, f.identity.numeric_policy.clone()),
        (
            "common-schema",
            regen_core::COMMON_SCHEMA_BYTES,
            binding(
                "urn:regen:contract:common:1",
                regen_core::COMMON_SCHEMA_BYTES,
            ),
        ),
        (
            "four-part-specimen-schema",
            SPECIMEN_SCHEMA,
            binding("urn:regen:four-part:specimen:1", SPECIMEN_SCHEMA),
        ),
        (
            "four-part-recipe-schema",
            RECIPE_SCHEMA,
            binding("urn:regen:four-part:recipe:1", RECIPE_SCHEMA),
        ),
    ] {
        f.add(id, bytes, "application/json", profile, wire::Kind::Schema);
    }
    for (name, role, profile) in [
        ("state", "model-state", f.identity.state_schema.clone()),
        (
            "projection",
            "model-projection",
            f.identity.projection_schema.clone(),
        ),
        (
            "snapshots",
            "model-snapshots",
            f.identity.snapshot_schema.clone(),
        ),
        ("result", "model-result", f.identity.model.clone()),
    ] {
        let declaration = Declaration {
            id: format!("output-{name}"),
            role: role.into(),
            media_type: "application/json".into(),
            profile,
            kind: if name == "result" {
                DeclarationKind::Report
            } else {
                DeclarationKind::PrimaryOptional
            },
            maximum_bytes: MAX_TOTAL,
        };
        let bytes = serde_json::to_vec(&declaration).unwrap();
        let id = format!("declare-{name}");
        let artifact = ArtifactStorage::capture(
            &id,
            "output-declaration",
            "application/json",
            binding(
                "urn:regen:contract:common:1",
                regen_core::COMMON_SCHEMA_BYTES,
            ),
            &bytes,
        )
        .unwrap();
        f.resources.resources.push(wire::Resource {
            logical_id: id,
            artifact: artifact.clone(),
            kind: wire::Kind::Data,
            base: None,
        });
        f.artifacts.push((artifact, bytes));
    }
    let source_profile = binding(
        "regen.four-part.test-inert-source",
        b"independent synthetic input; not E1",
    );
    let sources = vec![
        f.add(
            "synthetic-definition",
            DEMO,
            "application/json",
            source_profile.clone(),
            wire::Kind::Data,
        ),
        f.add(
            "synthetic-geometry",
            SVG,
            "text/plain",
            source_profile.clone(),
            wire::Kind::Data,
        ),
        f.add(
            "synthetic-css-source",
            CSS,
            "text/plain",
            source_profile.clone(),
            wire::Kind::Data,
        ),
    ];
    let svg_ref = f.add(
        "four-part-svg-template",
        SVG,
        "text/plain",
        source_profile.clone(),
        wire::Kind::Template,
    );
    let css_ref = f.add(
        "four-part-css-template",
        CSS,
        "text/plain",
        source_profile.clone(),
        wire::Kind::Template,
    );
    let map = SourceMap {
        format: "regen.four-part-source-map/1",
        sources: sources.clone(),
        spans: vec![
            Span {
                template: "four-part-svg-template",
                template_start: 0,
                template_end: SVG.len() as u64,
                source: "synthetic-geometry",
                source_start: Some(0),
                source_end: Some(SVG.len() as u64),
                relation: "copy",
            },
            Span {
                template: "four-part-css-template",
                template_start: 0,
                template_end: CSS.len() as u64,
                source: "synthetic-css-source",
                source_start: Some(0),
                source_end: Some(CSS.len() as u64),
                relation: "copy",
            },
        ],
    };
    let map_bytes = serde_json::to_vec(&map).unwrap();
    let map_ref = f.add(
        "four-part-source-map",
        &map_bytes,
        "application/json",
        source_profile.clone(),
        wire::Kind::Data,
    );
    let template_policy = f.add(
        "four-part-template-policy",
        projector::TEMPLATE_POLICY,
        "application/json",
        source_profile.clone(),
        wire::Kind::Data,
    );
    let svg_policy = f.add(
        "four-part-svg-policy",
        projector::SVG_POLICY,
        "application/json",
        source_profile.clone(),
        wire::Kind::Data,
    );
    let css_policy = f.add(
        "four-part-css-policy",
        projector::CSS_POLICY,
        "application/json",
        source_profile,
        wire::Kind::Data,
    );
    let specimen = Specimen {
        format: "regen.four-part-specimen/1".into(),
        id: d.specimen.id,
        parts: d.specimen.parts,
        roles: d.specimen.roles,
        default_mapping: d.specimen.default_mapping,
        palettes: d.specimen.palettes,
        default_palette: d.specimen.default_palette,
        source_bindings: sources,
        source_map: "four-part-source-map".into(),
    };
    let specimen_bytes = serde_json::to_vec(&specimen).unwrap();
    let specimen_binding = binding(&specimen.id, &specimen_bytes);
    f.add(
        &specimen.id,
        &specimen_bytes,
        "application/json",
        binding("urn:regen:four-part:specimen:1", SPECIMEN_SCHEMA),
        wire::Kind::Data,
    );
    let resource = |a: &ArtifactStorage| ResourceBinding {
        logical_id: a.id().into(),
        binding: BindingStorage::new(a.id(), "1.0.0", a.digest()).unwrap(),
    };
    let recipe = ProjectionRecipe {
        format: "regen.four-part-projection-recipe/1".into(),
        specimen: specimen_binding.clone(),
        svg_template: resource(&svg_ref),
        css_template: resource(&css_ref),
        template_policy: resource(&template_policy),
        svg_namespace: d.svg_namespace,
        views: d.views,
        material: d.material,
        source_map: resource(&map_ref),
        svg_policy: resource(&svg_policy),
        css_policy: resource(&css_policy),
    };
    let recipe_bytes = serde_json::to_vec(&recipe).unwrap();
    let recipe_id = format!("{}-recipe", specimen.id);
    let recipe_binding = binding(&recipe_id, &recipe_bytes);
    f.add(
        &recipe_id,
        &recipe_bytes,
        "application/json",
        binding("urn:regen:four-part:recipe:1", RECIPE_SCHEMA),
        wire::Kind::Data,
    );
    f.state = State::initial(&specimen, specimen_binding, recipe_binding, d.title).unwrap();
    f.finish();
    f
}
