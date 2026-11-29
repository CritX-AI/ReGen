// SPDX-License-Identifier: Apache-2.0
//! Authored Cut Aperture study. Corporate artwork is supplied separately, never redrawn here.
use crate::{
    Declaration, Emitted,
    contracts::*,
    example::{DiagnosticRecord, MAX_REVISION, ResultRecord, Selection},
    model_io::{OutputBudget, emit_document, load},
    wire,
};
use regen_core::{ArtifactReader, Cancellation, Error, OutputSink, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt::Write};
pub const MODEL: &[u8] = include_bytes!("../contracts/logo/model.json");
pub const STATE_SCHEMA: &[u8] = include_bytes!("../contracts/logo/state.schema.json");
pub const COMMAND_SCHEMA: &[u8] = include_bytes!("../contracts/logo/command.schema.json");
pub const PROJECTION_SCHEMA: &[u8] = include_bytes!("../contracts/logo/projection.schema.json");
pub const SNAPSHOT_SCHEMA: &[u8] = include_bytes!("../contracts/logo/snapshot.schema.json");
pub const NUMERIC: &[u8] = include_bytes!("../contracts/logo/numeric.json");
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub weight: u8,
    pub aperture: u8,
    pub cut: u8,
    pub twist: i8,
}
impl Default for Geometry {
    fn default() -> Self {
        Self {
            weight: 10,
            aperture: 28,
            cut: 10,
            twist: 0,
        }
    }
}
impl Geometry {
    fn validate(&self) -> Result<()> {
        if !(6..=18).contains(&self.weight)
            || !(16..=40).contains(&self.aperture)
            || !(4..=20).contains(&self.cut)
            || !(-20..=20).contains(&self.twist)
        {
            return Err(Error::invalid(
                "logo_geometry",
                "Weight 6–18, aperture 16–40, cut 4–20 and twist −20–20 require integer values",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub format: String,
    pub revision: u64,
    pub geometry_revision: u64,
    pub palette_revision: u64,
    pub name: String,
    pub geometry: Geometry,
    pub colors: [String; 4],
    pub mapping: [u8; 4],
}
impl Default for State {
    fn default() -> Self {
        Self {
            format: "regen.logo-state/1".into(),
            revision: 0,
            geometry_revision: 0,
            palette_revision: 0,
            name: "Cut Aperture".into(),
            geometry: Geometry::default(),
            colors: ["#D2A7EF", "#92D8CF", "#CCDBE7", "#B997F2"].map(str::to_owned),
            mapping: [0, 1, 2, 3],
        }
    }
}
fn valid_name(name: &str) -> bool {
    name.len() <= 256 && name.chars().count() <= 64 && !name.chars().any(char::is_control)
}
fn valid_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}
fn valid_mapping(mapping: &[u8; 4]) -> bool {
    let mut seen = 0u8;
    for &role in mapping {
        if role > 3 || seen & (1 << role) != 0 {
            return false;
        }
        seen |= 1 << role;
    }
    seen == 15
}
impl State {
    pub fn validate(&self) -> Result<()> {
        if self.format != "regen.logo-state/1"
            || self.revision > MAX_REVISION
            || self.geometry_revision > self.revision
            || self.palette_revision > self.revision
            || !valid_name(&self.name)
            || !self.colors.iter().all(|c| valid_color(c))
            || !valid_mapping(&self.mapping)
        {
            return Err(Error::invalid(
                "logo_state",
                "Invalid logo state, revision, name, four-color palette or role bijection",
            ));
        }
        self.geometry.validate()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    Mark,
    Avatar,
    Signature,
}
impl Context {
    fn index(self) -> usize {
        match self {
            Self::Mark => 0,
            Self::Avatar => 1,
            Self::Signature => 2,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Geometry { geometry: Geometry },
    Palette { colors: [String; 4] },
    Mapping { mapping: [u8; 4] },
    Rename { name: String },
    Capture { id: String, context: Context },
    Select { id: String },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub context: Context,
    pub svg: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Projection {
    pub authored_revision: u64,
    pub geometry_revision: u64,
    pub palette_revision: u64,
    pub name: String,
    pub marks: [Mark; 3],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub id: String,
    pub context: Context,
    pub authored_revision: u64,
    pub geometry_revision: u64,
    pub palette_revision: u64,
    pub name: String,
    pub selection: Selection,
    pub svg: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshots {
    pub model: wire::Identity,
    pub revision: u64,
    pub snapshots: Vec<Snapshot>,
}
fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
/// Integer-controlled cubic ribbon geometry; no random source, remote font, script or active SVG content.
/// This independently authored study is not CritX artwork.
pub fn svg(state: &State, context: Context) -> Result<String> {
    state.validate()?;
    let size = match context {
        Context::Signature => "0 0 640 160",
        _ => "0 0 160 160",
    };
    let label = escape(&state.name);
    let mut out = String::with_capacity(3500 + label.len());
    write!(out,"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{size}\" role=\"img\" aria-label=\"{label}\"><title>{label}</title><desc>Authored Cut Aperture study; revision {}. Transparent, static vector projection.</desc><defs>",state.revision).map_err(|_|Error::invalid("logo_svg","SVG formatting failed"))?;
    for i in 0..4 {
        let color = &state.colors[usize::from(state.mapping[i])];
        write!(out,"<linearGradient id=\"ink-{i}\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"><stop stop-color=\"{color}\"/><stop offset=\"1\" stop-color=\"{color}\" stop-opacity=\"0.62\"/></linearGradient>").map_err(|_|Error::invalid("logo_svg","SVG formatting failed"))?;
    }
    out.push_str("</defs>");
    if context == Context::Avatar {
        out.push_str("<g transform=\"translate(16 16) scale(0.8)\">");
    } else {
        out.push_str("<g>");
    }
    let g = &state.geometry;
    let a = i32::from(g.aperture);
    let w = i32::from(g.weight);
    let c = i32::from(g.cut);
    let t = i32::from(g.twist);
    // One continuous closed ribbon per role. Rotate the same construction about its exact center.
    // Bounds keep every control point within the 160-unit canvas and all four inner apertures open.
    for (i, &role) in state.mapping.iter().enumerate() {
        let start = 80 + c;
        let end = 80 - c;
        let bend = 118 + t;
        let turn = 42 + t;
        let inset = 142 - w;
        let terminal = 80 - c - w;
        let inner_turn = 80 - a;
        let top = 18 + w;
        let inner_start = 80 + c + w;
        let inner_bend = 80 + a;
        write!(out,"<g data-segment=\"{i}\" data-role=\"{role}\" transform=\"rotate({angle} 80 80)\"><path d=\"M{start} 18 C{bend} 18 142 {turn} 142 {end} L{inset} {terminal} C{inset} {inner_turn} {inner_bend} {top} {inner_start} {top} Z\" fill=\"url(#ink-{i})\"/><path d=\"M{start} 20 C{bend} 20 140 {turn} 140 {end}\" fill=\"none\" stroke=\"#FFFFFF\" stroke-opacity=\"0.3\" stroke-width=\"0.7\"/></g>",angle=i*90)
            .map_err(|_|Error::invalid("logo_svg","SVG formatting failed"))?;
    }
    out.push_str("</g>");
    if context == Context::Signature && !state.name.is_empty() {
        write!(out,"<text x=\"186\" y=\"92\" fill=\"{}\" font-family=\"Space Grotesk, sans-serif\" font-size=\"28\" font-weight=\"600\" textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\">{label}</text>",state.colors[0],(state.name.chars().count()*17).min(430)).map_err(|_|Error::invalid("logo_svg","SVG formatting failed"))?;
    }
    out.push_str("</svg>");
    Ok(out)
}
pub fn project(state: &State) -> Result<Projection> {
    Ok(Projection {
        authored_revision: state.revision,
        geometry_revision: state.geometry_revision,
        palette_revision: state.palette_revision,
        name: state.name.clone(),
        marks: [
            Mark {
                context: Context::Mark,
                svg: svg(state, Context::Mark)?,
            },
            Mark {
                context: Context::Avatar,
                svg: svg(state, Context::Avatar)?,
            },
            Mark {
                context: Context::Signature,
                svg: svg(state, Context::Signature)?,
            },
        ],
    })
}
impl Snapshots {
    fn validate(&self, state: &State, identity: &wire::Identity) -> Result<()> {
        if &self.model != identity {
            return Err(wire::mismatch());
        }
        if self.revision > MAX_REVISION || self.snapshots.len() > 32 {
            return Err(Error::limit("logo snapshot count/revision"));
        }
        let mut ids = BTreeSet::new();
        let mut selected = 0;
        let mut render: [Option<String>; 3] = [None, None, None];
        for snapshot in &self.snapshots {
            if !regen_core::valid_id(&snapshot.id)
                || !ids.insert(&snapshot.id)
                || snapshot.authored_revision > state.revision
                || snapshot.geometry_revision != state.geometry_revision
                || snapshot.palette_revision != state.palette_revision
                || (snapshot.context == Context::Signature && snapshot.name != state.name)
            {
                return Err(Error::invalid(
                    "stale_snapshot",
                    "Logo snapshot dependencies differ from authored state",
                ));
            }
            // Render with the original authored basis: display-only revision metadata is retained exactly.
            let index = snapshot.context.index();
            if render[index].is_none() {
                let mut basis = state.clone();
                basis.revision = snapshot.authored_revision;
                if snapshot.context != Context::Signature {
                    basis.name = snapshot.name.clone();
                }
                render[index] = Some(svg(&basis, snapshot.context)?);
            }
            // Different capture revisions can coexist for unaffected contexts.
            let expected = render[index]
                .as_ref()
                .ok_or_else(|| Error::invalid("snapshot", "Missing projection"))?;
            if snapshot.svg != *expected {
                let mut basis = state.clone();
                basis.revision = snapshot.authored_revision;
                if snapshot.context != Context::Signature {
                    basis.name = snapshot.name.clone();
                }
                if snapshot.svg != svg(&basis, snapshot.context)? {
                    return Err(Error::invalid(
                        "stale_snapshot",
                        "Snapshot SVG differs from exact model projection",
                    ));
                }
            }
            selected += usize::from(snapshot.selection == Selection::Selected);
        }
        if selected > 1 {
            return Err(Error::invalid(
                "snapshot_selection",
                "At most one logo snapshot may be selected",
            ));
        }
        Ok(())
    }
}
fn increment(n: u64) -> Result<u64> {
    if n >= MAX_REVISION {
        Err(Error::invalid(
            "revision_overflow",
            "Logo revision exhausted",
        ))
    } else {
        Ok(n + 1)
    }
}
pub struct Logo<'a> {
    identity: &'a ModelIdentity<'a>,
}
impl<'a> Logo<'a> {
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
                "Logo evaluation cancelled",
            ));
        }
        let identity = wire::Identity::from_view(self.identity)?;
        if wire::Identity::from_view(call.model)? != identity {
            return Err(wire::mismatch());
        }
        if declarations.len() != 4 {
            return Err(Error::invalid(
                "output_declaration",
                "Logo model requires four declared output roles",
            ));
        }
        let find = |role: &str, schema: &regen_core::BindingStorage| -> Result<&Declaration> {
            let declaration = declarations
                .iter()
                .find(|d| d.role == role)
                .ok_or_else(|| Error::invalid("output_declaration", role))?;
            let kind = if role == "model-result" {
                crate::DeclarationKind::Report
            } else {
                crate::DeclarationKind::PrimaryOptional
            };
            if declaration.media_type != "application/json"
                || &declaration.profile != schema
                || declaration.kind != kind
            {
                return Err(Error::invalid("output_profile", role));
            }
            Ok(declaration)
        };
        let result_decl = find("model-result", &identity.model)?;
        let state_decl = find("model-state", &identity.state_schema)?;
        let projection_decl = find("model-projection", &identity.projection_schema)?;
        let snapshot_decl = find("model-snapshots", &identity.snapshot_schema)?;
        let mut state: State = wire::decode_limited(
            &load(
                call.state,
                &identity.state_schema,
                reader,
                crate::MAX_BUNDLE,
                call.limits,
                cancel,
            )?,
            call.limits,
        )?;
        state.validate()?;
        let mut snapshots: Snapshots = match call.prior_snapshot {
            Some(document) => wire::decode_limited(
                &load(
                    document,
                    &identity.snapshot_schema,
                    reader,
                    crate::MAX_BUNDLE,
                    call.limits,
                    cancel,
                )?,
                call.limits,
            )?,
            None => Snapshots {
                model: identity.clone(),
                revision: 0,
                snapshots: Vec::new(),
            },
        };
        snapshots.validate(&state, &identity)?;
        let mut result = ResultRecord {
            format: "regen.model-result/1".into(),
            disposition: "completed".into(),
            state: Some(wire::Document::from_view(call.state)?),
            projection: None,
            snapshot: call
                .prior_snapshot
                .map(wire::Document::from_view)
                .transpose()?,
            semantic_changed: false,
            invalidated_snapshots: Vec::new(),
            diagnostics: Vec::new(),
        };
        let command = call
            .command
            .map(|d| {
                load(
                    d,
                    &identity.command_schema,
                    reader,
                    crate::MAX_CONTROL,
                    call.limits,
                    cancel,
                )
                .and_then(|b| wire::decode_limited::<Command>(&b, call.limits))
            })
            .transpose();
        let mut state_changed = false;
        let mut snapshots_changed = false;
        let action = (|| -> Result<()> {
            match call.operation {
                ModelCallOperation::Reduce | ModelCallOperation::ClassifyChange => {
                    let mut all = false;
                    let mut names = false;
                    match command?.ok_or_else(|| {
                        Error::invalid("command_required", "Logo edit command required")
                    })? {
                        Command::Geometry { geometry } => {
                            geometry.validate()?;
                            if geometry != state.geometry {
                                state.geometry = geometry;
                                state.geometry_revision = increment(state.geometry_revision)?;
                                all = true;
                            }
                        }
                        Command::Palette { colors } => {
                            if !colors.iter().all(|c| valid_color(c)) {
                                return Err(Error::invalid(
                                    "logo_palette",
                                    "Four #RRGGBB colors required",
                                ));
                            }
                            if colors
                                .iter()
                                .zip(&state.colors)
                                .any(|(next, current)| !next.eq_ignore_ascii_case(current))
                            {
                                state.colors = colors.map(|color| color.to_ascii_uppercase());
                                state.palette_revision = increment(state.palette_revision)?;
                                all = true;
                            }
                        }
                        Command::Mapping { mapping } => {
                            if !valid_mapping(&mapping) {
                                return Err(Error::invalid(
                                    "logo_mapping",
                                    "Each of the four roles must occur exactly once",
                                ));
                            }
                            if mapping != state.mapping {
                                state.mapping = mapping;
                                state.palette_revision = increment(state.palette_revision)?;
                                all = true;
                            }
                        }
                        Command::Rename { name } => {
                            if !valid_name(&name) {
                                return Err(Error::invalid(
                                    "logo_name",
                                    "Name requires at most 64 Unicode scalars and no control characters",
                                ));
                            }
                            if name != state.name {
                                state.name = name;
                                names = true;
                            }
                        }
                        _ => {
                            return Err(Error::invalid(
                                "invalid_command",
                                "Capture/select require snapshot operation",
                            ));
                        }
                    }
                    state_changed = all || names;
                    if state_changed {
                        state.revision = increment(state.revision)?;
                        result.semantic_changed = true;
                        snapshots.snapshots.retain(|s| {
                            if all || (names && s.context == Context::Signature) {
                                result.invalidated_snapshots.push(s.id.clone());
                                false
                            } else {
                                true
                            }
                        });
                        snapshots_changed = !result.invalidated_snapshots.is_empty();
                    }
                }
                ModelCallOperation::Snapshot => match command?.ok_or_else(|| {
                    Error::invalid("command_required", "Capture or select required")
                })? {
                    Command::Capture { id, context } => {
                        if !regen_core::valid_id(&id)
                            || snapshots.snapshots.iter().any(|s| s.id == id)
                        {
                            return Err(Error::invalid(
                                "snapshot_id",
                                "A fresh valid snapshot ID is required",
                            ));
                        }
                        if snapshots.snapshots.len() == 32 {
                            return Err(Error::limit("32 logo snapshots"));
                        }
                        snapshots.snapshots.push(Snapshot {
                            id,
                            context,
                            authored_revision: state.revision,
                            geometry_revision: state.geometry_revision,
                            palette_revision: state.palette_revision,
                            name: state.name.clone(),
                            selection: Selection::Preview,
                            svg: svg(&state, context)?,
                        });
                        snapshots_changed = true;
                    }
                    Command::Select { id } => {
                        if !snapshots.snapshots.iter().any(|s| s.id == id) {
                            return Err(Error::invalid("snapshot_id", "Unknown snapshot"));
                        }
                        for s in &mut snapshots.snapshots {
                            let selection = if s.id == id {
                                Selection::Selected
                            } else {
                                Selection::Preview
                            };
                            snapshots_changed |= selection != s.selection;
                            s.selection = selection;
                        }
                    }
                    _ => {
                        return Err(Error::invalid(
                            "invalid_command",
                            "Snapshot requires capture or select",
                        ));
                    }
                },
                ModelCallOperation::Validate | ModelCallOperation::Project => {
                    if call.command.is_some() {
                        return Err(Error::invalid(
                            "unexpected_command",
                            "Read-only logo operation rejects commands",
                        ));
                    }
                }
            }
            if snapshots_changed {
                snapshots.revision = increment(snapshots.revision)?;
            }
            Ok(())
        })();
        let disposition = match action {
            Ok(()) => Disposition::Completed,
            Err(e) if e.disposition == Disposition::InvalidInput && e.code != "model_mismatch" => {
                result.disposition = "invalid_input".into();
                result.semantic_changed = false;
                result.invalidated_snapshots.clear();
                result.diagnostics.push(DiagnosticRecord {
                    code: e.code.into(),
                    severity: "error".into(),
                    message: e.message,
                    phase: "operation".into(),
                    related_ids: Vec::new(),
                    spans: Vec::new(),
                    units: Vec::new(),
                });
                Disposition::InvalidInput
            }
            Err(e) => return Err(e),
        };
        let mut outputs = Vec::new();
        let mut budget = OutputBudget::new(call.limits);
        if disposition == Disposition::Completed {
            if state_changed && call.operation == ModelCallOperation::Reduce {
                result.state = Some(emit_document(
                    state_decl,
                    &identity.state_schema,
                    &state,
                    &mut outputs,
                    &mut budget,
                )?);
            }
            if snapshots_changed && call.operation != ModelCallOperation::ClassifyChange {
                result.snapshot = Some(emit_document(
                    snapshot_decl,
                    &identity.snapshot_schema,
                    &snapshots,
                    &mut outputs,
                    &mut budget,
                )?);
            }
            if call.operation == ModelCallOperation::Project {
                result.projection = Some(emit_document(
                    projection_decl,
                    &identity.projection_schema,
                    &project(&state)?,
                    &mut outputs,
                    &mut budget,
                )?);
            }
        }
        outputs.push(budget.emit(result_decl, &result)?);
        Ok((disposition, outputs))
    }
}
pub fn supported(identity: &wire::Identity) -> Result<()> {
    identity.validate()?;
    for (binding, id, bytes) in [
        (&identity.model, "regen.logo.cut-aperture", MODEL),
        (
            &identity.state_schema,
            "urn:regen:logo:state:1",
            STATE_SCHEMA,
        ),
        (
            &identity.command_schema,
            "urn:regen:logo:command:1",
            COMMAND_SCHEMA,
        ),
        (
            &identity.projection_schema,
            "urn:regen:logo:projection:1",
            PROJECTION_SCHEMA,
        ),
        (
            &identity.snapshot_schema,
            "urn:regen:logo:snapshots:1",
            SNAPSHOT_SCHEMA,
        ),
        (
            &identity.numeric_policy,
            "regen.logo.integer-policy",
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
impl PureModel for Logo<'_> {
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
            Err(e) => e.disposition,
        }
    }
}
