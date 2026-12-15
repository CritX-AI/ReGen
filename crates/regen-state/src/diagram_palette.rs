// SPDX-License-Identifier: Apache-2.0
//! Page-memory palette authoring. No native store, authentication or execution authority.
use crate::{
    Declaration, DeclarationKind, Emitted,
    contracts::*,
    example::{MAX_REVISION, ResultRecord},
    model_io::{OutputBudget, emit_document, load},
    wire,
};
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, Cancellation, Error, OutputSink, Result,
};
use regen_render::diagram::{
    self,
    palette::{self, Palette, PreviewContext},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub const MODEL_ID: &str = "regen.diagram-palette-studio";
pub const MODEL: &[u8] = include_bytes!("../contracts/diagram-palette/model.json");
pub const STATE_SCHEMA: &[u8] = include_bytes!("../contracts/diagram-palette/state.schema.json");
pub const COMMAND_SCHEMA: &[u8] =
    include_bytes!("../contracts/diagram-palette/command.schema.json");
pub const PROJECTION_SCHEMA: &[u8] =
    include_bytes!("../contracts/diagram-palette/projection.schema.json");
pub const SNAPSHOT_SCHEMA: &[u8] =
    include_bytes!("../contracts/diagram-palette/snapshot.schema.json");
pub const NUMERIC: &[u8] = include_bytes!("../contracts/diagram-palette/numeric.json");
pub const MAX_STATE: usize = 1_048_576;
pub const MAX_BOOK: usize = 262_144;
pub const CONTEXT_ID: &str = "urn:regen:diagram:view-context:1";

const INITIAL_BOOK: &str = include_str!("../contracts/architecture.json");

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub format: String,
    pub revision: u64,
    pub book_json: String,
    pub configuration: diagram::Config,
}
impl Default for State {
    fn default() -> Self {
        Self {
            format: "regen.diagram-studio-state/1".into(),
            revision: 0,
            book_json: INITIAL_BOOK.into(),
            configuration: diagram::Config {
                format: "regen.diagram-config/1".into(),
                theme: "critx-ai-2026".into(),
                appearance: diagram::Appearance::System,
                background: diagram::Background::Transparent,
                view: None,
                palette: Some(palette::default_palette().clone()),
            },
        }
    }
}
impl State {
    fn admit(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<diagram::Book> {
        if self.format != "regen.diagram-studio-state/1" || self.revision > MAX_REVISION {
            return Err(Error::invalid(
                "diagram_studio_state",
                "Unknown state format or unsafe authored revision",
            ));
        }
        if self.book_json.len() > MAX_BOOK {
            return Err(Error::limit("palette workbench diagram exceeds 256KiB"));
        }
        let book = diagram::decode(self.book_json.as_bytes(), limits, cancel)?;
        if self.configuration.format != "regen.diagram-config/1"
            || self.configuration.theme != "critx-ai-2026"
            || self
                .configuration
                .view
                .as_ref()
                .is_some_and(|id| !book.views.iter().any(|v| &v.id == id))
        {
            return Err(Error::invalid(
                "diagram_configuration",
                "Unknown configuration format, theme or initial view",
            ));
        }
        let effective = self
            .configuration
            .palette
            .as_ref()
            .or(book.palette.as_ref())
            .unwrap_or(palette::default_palette());
        palette::validate_palette(effective)?;
        crate::json_bounded(self, MAX_STATE as u64, limits.memory_bytes)?;
        Ok(book)
    }
    pub fn validate(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<diagram::Book> {
        let book = self.admit(limits, cancel)?;
        let effective = self
            .configuration
            .palette
            .as_ref()
            .or(book.palette.as_ref())
            .unwrap_or(palette::default_palette());
        palette::compile(&book, effective, limits, cancel)?;
        Ok(book)
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    SetPalette { palette: Palette },
    SetConfiguration { configuration: diagram::Config },
    ReplaceBook { book_json: String },
    Noop {},
}

pub fn context_profile() -> Result<BindingStorage> {
    BindingStorage::new(
        CONTEXT_ID,
        "1.0.0",
        regen_core::sha256(palette::VIEW_CONTEXT_SCHEMA),
    )
}
fn profile_matches(expected: &BindingStorage, actual: &Binding<'_>) -> bool {
    expected.id() == actual.id.0
        && expected.version() == actual.version.0
        && expected.digest() == actual.sha256.0
}
fn schema_resources(
    call: &ModelCall<'_>,
    reader: &dyn ArtifactReader,
    cancel: &dyn Cancellation,
) -> Result<()> {
    for (name, id, bytes) in [
        (
            "state-schema",
            "urn:regen:diagram-studio:state:1",
            STATE_SCHEMA,
        ),
        (
            "command-schema",
            "urn:regen:diagram-studio:command:1",
            COMMAND_SCHEMA,
        ),
        (
            "projection-schema",
            "urn:regen:diagram-studio:projection:1",
            PROJECTION_SCHEMA,
        ),
        (
            "snapshot-schema",
            "urn:regen:diagram-studio:snapshots:1",
            SNAPSHOT_SCHEMA,
        ),
        (
            "common-schema",
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        ),
        ("model-contract", MODEL_ID, MODEL),
        (
            "numeric-policy",
            "regen.diagram-studio.integer-policy",
            NUMERIC,
        ),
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
            CONTEXT_ID,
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
        let resource = call
            .resources
            .resources
            .iter()
            .find(|r| r.logical_id.0 == name)
            .ok_or_else(|| Error::invalid("diagram_schema_resource", name))?;
        let digest = regen_core::sha256(bytes);
        if resource.kind != ResourceKind::Schema
            || resource.base.is_some()
            || resource.artifact.media_type != "application/json"
            || resource.artifact.profile.id.0 != id
            || resource.artifact.profile.version.0 != "1.0.0"
            || resource.artifact.profile.sha256.0 != digest
            || resource.artifact.sha256.0 != digest
        {
            return Err(wire::mismatch());
        }
        crate::verify_exact(
            resource.artifact,
            reader,
            crate::MAX_CONTROL as u64,
            call.limits.memory_bytes,
            cancel,
        )?;
    }
    Ok(())
}
fn context(
    call: &ModelCall<'_>,
    reader: &dyn ArtifactReader,
    cancel: &dyn Cancellation,
    book: &diagram::Book,
) -> Result<PreviewContext> {
    let expected = context_profile()?;
    let schema = call
        .resources
        .resources
        .iter()
        .find(|r| r.logical_id.0 == "diagram-view-context-schema")
        .ok_or_else(|| {
            Error::invalid(
                "diagram_context_schema",
                "Exact preview context schema is required",
            )
        })?;
    if schema.kind != ResourceKind::Schema
        || !profile_matches(&expected, schema.artifact.profile)
        || schema.artifact.sha256.0 != expected.digest()
        || schema.artifact.media_type != "application/json"
        || schema.base.is_some()
    {
        return Err(wire::mismatch());
    }
    crate::verify_exact(
        schema.artifact,
        reader,
        crate::MAX_CONTROL as u64,
        call.limits.memory_bytes,
        cancel,
    )?;
    let Some(resource) = call
        .resources
        .resources
        .iter()
        .find(|r| r.logical_id.0 == "diagram-view-context")
    else {
        return Ok(PreviewContext {
            format: "regen.diagram-view/1".into(),
            view: book.root.clone(),
            selection: None,
            appearance: diagram::Appearance::Light,
            presentation: None,
        });
    };
    if resource.kind != ResourceKind::Data
        || resource.base.is_some()
        || !profile_matches(&expected, resource.artifact.profile)
        || resource.artifact.media_type != "application/json"
    {
        return Err(wire::mismatch());
    }
    wire::decode_limited(
        &crate::read_exact(
            resource.artifact,
            reader,
            4096.min(call.limits.stream_bytes),
            cancel,
        )?,
        call.limits,
    )
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Projection {
    pub format: String,
    pub revision: u64,
    pub configuration: diagram::Config,
    pub export_json: String,
    pub preview_html: String,
    pub preview_svg: String,
    pub mapping: Value,
    pub products: Vec<ArtifactStorage>,
    pub controls: Controls,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub label: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub kind: String,
    pub id: String,
    pub label: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Swatch {
    pub slot: u8,
    pub label: String,
    pub color: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controls {
    pub schemes: Vec<Choice>,
    pub dimensions: Vec<Choice>,
    pub views: Vec<Choice>,
    pub elements: Vec<Element>,
    pub swatches: Vec<Swatch>,
}
fn choices(entries: &[(&str, &str)]) -> Vec<Choice> {
    entries
        .iter()
        .map(|(id, label)| Choice {
            id: (*id).into(),
            label: (*label).into(),
        })
        .collect()
}
fn project(
    state: &State,
    book: &diagram::Book,
    context: &PreviewContext,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Projection> {
    let mut configuration = state.configuration.clone();
    let mut palette = configuration
        .palette
        .take()
        .or_else(|| book.palette.clone())
        .unwrap_or_else(|| palette::default_palette().clone());
    if matches!(palette.design, palette::Design::Brand {}) {
        let default = palette::default_palette();
        palette.design = default.design.clone();
        if palette.id == "critx-ai-2026" {
            palette.id.clone_from(&default.id);
        }
        if palette.title == "CritX.AI 2026 Mineral" {
            palette.title.clone_from(&default.title);
        }
    }
    configuration.palette = Some(palette);
    let authored_view = configuration.view.take();
    let export = serde_json::to_vec_pretty(&configuration).map_err(wire::json_error)?;
    configuration.view = authored_view;
    let preview = diagram::render_view_preview(
        state.book_json.as_bytes(),
        &configuration,
        context,
        limits,
        cancel,
    )?;
    let view = book
        .views
        .iter()
        .find(|v| v.id == context.view)
        .ok_or_else(|| Error::invalid("diagram_view", "Unknown preview view"))?;
    let mut elements = Vec::with_capacity(view.nodes.len() + view.edges.len());
    for node in &view.nodes {
        elements.push(Element {
            kind: "node".into(),
            id: node.id.clone(),
            label: node.label.clone(),
        });
    }
    for edge in &view.edges {
        elements.push(Element {
            kind: "edge".into(),
            id: edge.id.clone(),
            label: if edge.label.is_empty() {
                edge.id.clone()
            } else {
                edge.label.clone()
            },
        });
    }
    let swatches =
        serde_json::from_value(
            preview.mapping.get("swatches").cloned().ok_or_else(|| {
                Error::invalid("diagram_mapping", "Native mapping omitted swatches")
            })?,
        )
        .map_err(wire::json_error)?;
    let products = vec![
        ArtifactStorage::capture(
            "diagram-palette-config",
            "diagram-configuration",
            "application/json",
            BindingStorage::new(
                diagram::CONFIG_ID,
                "1.0.0",
                regen_core::sha256(diagram::CONFIG_SCHEMA),
            )?,
            &export,
        )?,
        ArtifactStorage::capture(
            "diagram-palette-preview",
            "diagram-preview",
            "text/html",
            diagram::preview_profile()?,
            &preview.html,
        )?,
        ArtifactStorage::capture(
            "diagram-palette-viewport",
            "diagram-preview-image",
            "image/svg+xml",
            diagram::preview_profile()?,
            &preview.svg,
        )?,
    ];
    let projection = Projection {
        format: "regen.diagram-studio-projection/1".into(),
        revision: state.revision,
        configuration,
        export_json: String::from_utf8(export)
            .map_err(|_| Error::invalid("utf8", "Native configuration UTF-8"))?,
        preview_html: String::from_utf8(preview.html)
            .map_err(|_| Error::invalid("utf8", "Native preview UTF-8"))?,
        preview_svg: String::from_utf8(preview.svg)
            .map_err(|_| Error::invalid("utf8", "Native preview SVG UTF-8"))?,
        mapping: preview.mapping,
        products,
        controls: Controls {
            schemes: choices(&[
                ("literal", "Literal colors"),
                ("analogous", "Analogous"),
                ("complementary", "Complementary"),
                ("split_complementary", "Split complementary"),
                ("triadic", "Triadic"),
                ("tetradic", "Tetradic"),
                ("monochrome", "Monochrome"),
                ("seeded", "Seeded"),
            ]),
            dimensions: choices(&[
                ("type", "Type"),
                ("state", "State"),
                ("assignment", "Assignment"),
                ("cluster", "Cluster"),
                ("layer", "Layer"),
                ("selection", "Selection"),
                ("vicinity", "Vicinity"),
                ("relation", "Relation"),
            ]),
            views: book
                .views
                .iter()
                .map(|v| Choice {
                    id: v.id.clone(),
                    label: v.title.clone(),
                })
                .collect(),
            elements,
            swatches,
        },
    };
    Ok(projection)
}

pub struct DiagramPalette<'a> {
    identity: &'a ModelIdentity<'a>,
}
impl<'a> DiagramPalette<'a> {
    pub fn new(identity: &'a ModelIdentity<'a>) -> Result<Self> {
        supported(&wire::Identity::from_view(identity)?)?;
        Ok(Self { identity })
    }
    pub(crate) fn run(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        cancel: &dyn Cancellation,
        declarations: &[Declaration],
    ) -> Result<(Disposition, Vec<Emitted>)> {
        if cancel.is_cancelled() {
            return Err(Error::new(
                Disposition::Cancelled,
                "cancelled",
                "Palette evaluation cancelled",
            ));
        }
        let identity = wire::Identity::from_view(self.identity)?;
        if wire::Identity::from_view(call.model)? != identity {
            return Err(wire::mismatch());
        }
        if declarations.len() != 3 {
            return Err(Error::invalid(
                "output_declaration",
                "Palette model requires exactly three independent output declarations",
            ));
        }
        let find = |role: &str, profile: &BindingStorage, media: &str| -> Result<&Declaration> {
            let d = declarations
                .iter()
                .find(|d| d.role == role)
                .ok_or_else(|| Error::invalid("output_declaration", role))?;
            if &d.profile != profile
                || d.media_type != media
                || d.kind
                    != if role == "model-result" {
                        DeclarationKind::Report
                    } else {
                        DeclarationKind::PrimaryOptional
                    }
            {
                return Err(Error::invalid("output_profile", role));
            }
            Ok(d)
        };
        let result_decl = find("model-result", &identity.model, "application/json")?;
        let state_decl = find("model-state", &identity.state_schema, "application/json")?;
        let projection_decl = find(
            "model-projection",
            &identity.projection_schema,
            "application/json",
        )?;
        schema_resources(call, reader, cancel)?;
        let bytes = load(
            call.state,
            &identity.state_schema,
            reader,
            MAX_STATE,
            call.limits,
            cancel,
        )?;
        let mut state: State = wire::decode_limited(&bytes, call.limits)?;
        let mut book = if call.operation == ModelCallOperation::Project {
            state.admit(call.limits, cancel)?
        } else {
            state.validate(call.limits, cancel)?
        };
        let mut result = ResultRecord {
            format: "regen.model-result/1".into(),
            disposition: "completed".into(),
            state: Some(wire::Document::from_view(call.state)?),
            projection: None,
            snapshot: None,
            semantic_changed: false,
            invalidated_snapshots: Vec::new(),
            diagnostics: Vec::new(),
        };
        let mut outputs = Vec::new();
        let mut budget = OutputBudget::new(call.limits);
        if matches!(
            call.operation,
            ModelCallOperation::Snapshot | ModelCallOperation::ClassifyChange
        ) {
            result.disposition = "unsupported".into();
            outputs.push(budget.emit(result_decl, &result)?);
            return Ok((Disposition::Unsupported, outputs));
        }
        match call.operation {
            ModelCallOperation::Reduce => {
                let document = call.command.ok_or_else(|| {
                    Error::invalid("command_required", "Palette edit command required")
                })?;
                let command: Command = wire::decode_limited(
                    &load(
                        document,
                        &identity.command_schema,
                        reader,
                        MAX_STATE,
                        call.limits,
                        cancel,
                    )?,
                    call.limits,
                )?;
                let previous = serde_json::to_vec(&state).map_err(wire::json_error)?;
                match command {
                    Command::SetPalette { palette } => {
                        state.configuration.palette = Some(palette);
                    }
                    Command::SetConfiguration { configuration } => {
                        state.configuration = configuration;
                    }
                    Command::ReplaceBook { book_json } => {
                        state.book_json = book_json;
                    }
                    Command::Noop {} => {}
                }
                book = state.validate(call.limits, cancel)?;
                if previous != serde_json::to_vec(&state).map_err(wire::json_error)? {
                    if state.revision == MAX_REVISION {
                        return Err(Error::invalid(
                            "revision_overflow",
                            "Palette revision exhausted",
                        ));
                    }
                    state.revision += 1;
                    result.semantic_changed = true;
                    result.state = Some(emit_document(
                        state_decl,
                        &identity.state_schema,
                        &state,
                        &mut outputs,
                        &mut budget,
                    )?);
                }
            }
            ModelCallOperation::Validate | ModelCallOperation::Project => {
                if call.command.is_some() {
                    return Err(Error::invalid(
                        "unexpected_command",
                        "Read-only operation rejects commands",
                    ));
                }
            }
            _ => unreachable!(),
        }
        if call.operation == ModelCallOperation::Project {
            let context = context(call, reader, cancel, &book)?;
            let projection = project(&state, &book, &context, call.limits, cancel)?;
            result.projection = Some(emit_document(
                projection_decl,
                &identity.projection_schema,
                &projection,
                &mut outputs,
                &mut budget,
            )?);
        }
        outputs.push(budget.emit(result_decl, &result)?);
        Ok((Disposition::Completed, outputs))
    }
}
pub fn supported(identity: &wire::Identity) -> Result<()> {
    identity.validate()?;
    for (binding, id, bytes) in [
        (&identity.model, MODEL_ID, MODEL),
        (
            &identity.state_schema,
            "urn:regen:diagram-studio:state:1",
            STATE_SCHEMA,
        ),
        (
            &identity.command_schema,
            "urn:regen:diagram-studio:command:1",
            COMMAND_SCHEMA,
        ),
        (
            &identity.projection_schema,
            "urn:regen:diagram-studio:projection:1",
            PROJECTION_SCHEMA,
        ),
        (
            &identity.snapshot_schema,
            "urn:regen:diagram-studio:snapshots:1",
            SNAPSHOT_SCHEMA,
        ),
        (
            &identity.numeric_policy,
            "regen.diagram-studio.integer-policy",
            NUMERIC,
        ),
    ] {
        if binding.id() != id
            || binding.version() != "1.0.0"
            || binding.digest() != regen_core::sha256(bytes)
        {
            return Err(wire::mismatch());
        }
    }
    Ok(())
}
impl PureModel for DiagramPalette<'_> {
    fn identity(&self) -> &ModelIdentity<'_> {
        self.identity
    }
    fn evaluate(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        cancel: &dyn Cancellation,
        sink: &mut dyn OutputSink,
    ) -> Disposition {
        let declarations = match crate::declarations(call, reader) {
            Ok(d) => d,
            Err(e) => return e.disposition,
        };
        match self.run(call, reader, cancel, &declarations) {
            Ok((disposition, outputs)) => {
                if cancel.is_cancelled() {
                    return Disposition::Cancelled;
                }
                for output in outputs {
                    let Some(declaration) =
                        declarations.iter().find(|d| d.id == output.artifact.id())
                    else {
                        return Disposition::ProviderError;
                    };
                    if declaration
                        .with_view(|d| {
                            let stream = sink.begin(d)?;
                            sink.write(stream, &output.bytes)?;
                            sink.end(stream)
                        })
                        .is_err()
                    {
                        return Disposition::ProviderError;
                    }
                }
                disposition
            }
            Err(error) => error.disposition,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_context_changes_only_projection_not_authored_export() {
        let limits = crate::capacity::CapacityProfile::BoundedV1.limits();
        let state = State::default();
        let before = serde_json::to_vec(&state).unwrap();
        let book = state.validate(&limits, &regen_core::NeverCancel).unwrap();
        let mut context = PreviewContext {
            format: "regen.diagram-view/1".into(),
            view: book.root.clone(),
            selection: None,
            appearance: diagram::Appearance::Light,
            presentation: None,
        };
        let light = project(&state, &book, &context, &limits, &regen_core::NeverCancel).unwrap();
        context.appearance = diagram::Appearance::Dark;
        context.selection = Some(palette::Selection::Node {
            id: "renderer".into(),
        });
        let dark = project(&state, &book, &context, &limits, &regen_core::NeverCancel).unwrap();
        assert_eq!(light.export_json, dark.export_json);
        assert_eq!(light.revision, dark.revision);
        assert_eq!(before, serde_json::to_vec(&state).unwrap());
        assert_ne!(light.preview_html, dark.preview_html);
        context.presentation = Some(serde_json::from_value(serde_json::json!({"labels":"compact","relations":false,"minimap":false,"expanded":true})).unwrap());
        let display = project(&state, &book, &context, &limits, &regen_core::NeverCancel).unwrap();
        assert_eq!(display.export_json, light.export_json);
        assert_eq!(display.revision, light.revision);
        assert_eq!(before, serde_json::to_vec(&state).unwrap());
        assert_ne!(display.preview_svg, dark.preview_svg);
        assert_eq!(display.products.len(), 3);
        assert_eq!(display.mapping["viewport"]["options"]["labels"], "compact");
        assert_eq!(display.mapping["viewport"]["options"]["minimap"], false);
        assert_eq!(
            state.book_json,
            include_str!("../contracts/architecture.json")
        );
        let reusable: diagram::Config = wire::decode(light.export_json.as_bytes()).unwrap();
        assert!(reusable.view.is_none());
        assert!(reusable.palette.is_some());
    }
    #[test]
    fn a_full_argument_has_a_control_and_viewport_entry_for_every_view() -> Result<()> {
        let limits = crate::capacity::CapacityProfile::BoundedV1.limits();
        let views = (1..=128).map(|i| serde_json::json!({
            "id":format!("part-{i}"),"title":format!("Part {i}"),"description":"Argument",
            "layout":{"kind":"assurance_case"},"size":"fit","edges":[],
            "nodes":[{"id":format!("G{i}"),"label":"Claim","data":{"kind":"goal","statement":"Claim","undeveloped":true}}]
        })).collect::<Vec<_>>();
        let state = State {
            book_json: serde_json::json!({"format":"regen.diagram/1","id":"book","root":"part-1","title":"Case","description":"Example","views":views}).to_string(),
            ..State::default()
        };
        let book = state.validate(&limits, &regen_core::NeverCancel)?;
        let context = PreviewContext {
            format: "regen.diagram-view/1".into(),
            view: "part-128".into(),
            selection: None,
            appearance: diagram::Appearance::Light,
            presentation: None,
        };
        let controls =
            project(&state, &book, &context, &limits, &regen_core::NeverCancel)?.controls;
        assert!(
            controls
                .views
                .iter()
                .map(|v| &v.id)
                .eq(book.views.iter().map(|v| &v.id))
        );
        for (schema, pointer) in [
            (
                PROJECTION_SCHEMA,
                "/properties/controls/properties/views/maxItems",
            ),
            (
                regen_render::viewport::CONTEXT_SCHEMA,
                "/properties/views/maxProperties",
            ),
        ] {
            let contract: Value = wire::decode(schema)?;
            assert_eq!(contract.pointer(pointer).and_then(Value::as_u64), Some(128));
        }
        Ok(())
    }

    #[test]
    fn projection_admits_every_element_one_colored_view_admits() {
        let colors: serde_json::Value = serde_json::from_slice(palette::COLORS_SCHEMA).unwrap();
        let projection: serde_json::Value = serde_json::from_slice(PROJECTION_SCHEMA).unwrap();
        let cap = &colors["properties"]["views"]["items"]["properties"]["elements"]["maxItems"];
        assert!(
            cap.as_u64().is_some_and(|cap| cap >= 28),
            "an assurance_case view colors 12 elements and 16 relations"
        );
        for pointer in [
            "/properties/mapping/properties/elements/maxItems",
            "/properties/mapping/properties/paints/maxItems",
            "/properties/mapping/properties/reasons/maxItems",
            "/properties/controls/properties/elements/maxItems",
        ] {
            assert_eq!(projection.pointer(pointer), Some(cap), "{pointer}");
        }
    }
    #[test]
    fn command_and_state_are_closed_and_book_bound_is_native() {
        assert!(wire::decode::<Command>(br#"{"kind":"noop","selection":null}"#).is_err());
        let state = State {
            book_json: " ".repeat(MAX_BOOK + 1),
            ..State::default()
        };
        assert!(
            state
                .validate(
                    &crate::capacity::CapacityProfile::BoundedV1.limits(),
                    &regen_core::NeverCancel
                )
                .is_err()
        );
        assert!(wire::decode::<PreviewContext>(br#"{"format":"regen.diagram-view/1","view":"overview","selection":null,"appearance":"light","command":{"kind":"noop"}}"#).is_err());
    }
}
