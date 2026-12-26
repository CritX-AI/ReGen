// SPDX-License-Identifier: Apache-2.0
//! Pure supplied-resource four-part semantics. Artwork is inert external data.
use crate::{
    Declaration, Emitted,
    contracts::*,
    example::{DiagnosticRecord, MAX_REVISION, ResultRecord, Selection},
    model_io::{OutputBudget, emit_document, load},
    wire,
};
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, Cancellation, Error, OutputSink, Result,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MODEL: &[u8] = include_bytes!("../contracts/four-part/model.json");
pub const STATE_SCHEMA: &[u8] = include_bytes!("../contracts/four-part/state.schema.json");
pub const COMMAND_SCHEMA: &[u8] = include_bytes!("../contracts/four-part/command.schema.json");
pub const PROJECTION_SCHEMA: &[u8] =
    include_bytes!("../contracts/four-part/projection.schema.json");
pub const SNAPSHOT_SCHEMA: &[u8] = include_bytes!("../contracts/four-part/snapshot.schema.json");
pub const SPECIMEN_SCHEMA: &[u8] = include_bytes!("../contracts/four-part/specimen.schema.json");
pub const RECIPE_SCHEMA: &[u8] = include_bytes!("../contracts/four-part/recipe.schema.json");
pub const NUMERIC: &[u8] = include_bytes!("../contracts/four-part/numeric.json");
pub const MAX_RESOURCE: u64 = 1_048_576;
pub const MAX_TOTAL: u64 = 8_388_608;
pub type Colors = [[u8; 3]; 4];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PaletteRecipe {
    Literal {
        colors: Colors,
    },
    Seeded {
        base: Colors,
        seed: String,
        amplitude: u8,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub format: String,
    pub revision: u64,
    pub specimen: BindingStorage,
    pub recipe: BindingStorage,
    pub title: String,
    pub mapping: [u8; 4],
    pub palette: PaletteRecipe,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedSlot {
    pub id: String,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PalettePreset {
    pub id: String,
    pub label: String,
    pub colors: Colors,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Specimen {
    pub format: String,
    pub id: String,
    pub parts: [NamedSlot; 4],
    pub roles: [NamedSlot; 4],
    pub default_mapping: [u8; 4],
    pub palettes: Vec<PalettePreset>,
    pub default_palette: String,
    pub source_bindings: Vec<ArtifactStorage>,
    pub source_map: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceBinding {
    pub logical_id: String,
    pub binding: BindingStorage,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum View {
    Silver,
    All,
    Mono,
    #[serde(rename = "role-0")]
    Role0,
    #[serde(rename = "role-1")]
    Role1,
    #[serde(rename = "role-2")]
    Role2,
    #[serde(rename = "role-3")]
    Role3,
}
pub const VIEWS: [View; 7] = [
    View::Silver,
    View::All,
    View::Mono,
    View::Role0,
    View::Role1,
    View::Role2,
    View::Role3,
];
impl View {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Silver => "silver",
            Self::All => "all",
            Self::Mono => "mono",
            Self::Role0 => "role-0",
            Self::Role1 => "role-1",
            Self::Role2 => "role-2",
            Self::Role3 => "role-3",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewInstance {
    pub view: View,
    pub instance_id: String,
}
/// Opacities are integer thousandths; no platform floating-point dependency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub mono_ink: String,
    pub silver: [String; 4],
    pub surface: String,
    pub detail: String,
    pub signal: String,
    pub surface_opacity: u16,
    pub detail_opacity: u16,
    pub signal_opacity: u16,
    pub gradient_start_opacity: u16,
    pub gradient_end_opacity: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectionRecipe {
    pub format: String,
    pub specimen: BindingStorage,
    pub svg_template: ResourceBinding,
    pub css_template: ResourceBinding,
    pub template_policy: ResourceBinding,
    pub svg_namespace: String,
    pub views: [ViewInstance; 7],
    pub material: Material,
    pub source_map: ResourceBinding,
    pub svg_policy: ResourceBinding,
    pub css_policy: ResourceBinding,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    Artwork,
    Export,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Mapping {
        mapping: [u8; 4],
    },
    Exchange {
        role: u8,
        part: u8,
    },
    ResetMapping {},
    Palette {
        colors: Colors,
    },
    UsePalette {
        id: String,
    },
    SeedPalette {
        base: Colors,
        seed: String,
        amplitude: u8,
    },
    Rename {
        title: String,
    },
    Noop {},
    Capture {
        id: String,
        context: Context,
    },
    Select {
        id: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportPart {
    pub id: String,
    pub role: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRole {
    pub id: String,
    pub color: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportView {
    pub view: View,
    pub prefix: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRecord {
    pub format: String,
    pub authored_revision: u64,
    pub state_sha256: String,
    pub model: wire::Identity,
    pub model_identity_sha256: String,
    pub specimen: BindingStorage,
    pub recipe: BindingStorage,
    pub title: String,
    pub parts: [ExportPart; 4],
    pub roles: [ExportRole; 4],
    pub mapping: [u8; 4],
    pub palette_recipe: PaletteRecipe,
    pub views: [ExportView; 7],
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SvgProduct {
    pub view: View,
    pub prefix: String,
    pub text: String,
}
/// `source` indexes the exact `Projection::map_sources` table. Null intervals
/// retain enclosing/unknown origins, never invented exact source spans.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectionMap {
    pub product: String,
    pub output_start: u64,
    pub output_end: u64,
    pub source: u16,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub source_start: Option<u64>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub source_end: Option<u64>,
    pub relation: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Projection {
    pub format: String,
    pub export: ExportRecord,
    pub controls: ProjectionControls,
    pub json: String,
    pub css: String,
    pub svgs: [SvgProduct; 7],
    pub products: Vec<ArtifactStorage>,
    pub map_sources: Vec<ArtifactStorage>,
    pub maps: Vec<ProjectionMap>,
    pub traces: Vec<ProjectionTrace>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectionControls {
    pub parts: [NamedSlot; 4],
    pub roles: [NamedSlot; 4],
    pub palettes: Vec<PalettePreset>,
    pub default_mapping: [u8; 4],
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectionTrace {
    pub product: String,
    pub context: String,
    pub observations: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotBasis {
    pub model: wire::Identity,
    pub state_document: wire::Document,
    pub state_bytes: String,
    pub state: State,
    pub context: Context,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SnapshotPayload {
    Artwork { svgs: Box<[SvgProduct; 7]> },
    Export { projection: Box<Projection> },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub id: String,
    pub context: Context,
    pub authored_revision: u64,
    pub basis: SnapshotBasis,
    pub dependency_digest: String,
    pub selection: Selection,
    pub payload: SnapshotPayload,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshots {
    pub format: String,
    pub model: wire::Identity,
    pub revision: u64,
    pub snapshots: Vec<Snapshot>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyKind {
    Artwork,
    Export,
}
#[derive(Debug)]
pub struct Transition {
    pub state: Option<State>,
    pub changed_dependencies: Vec<DependencyKind>,
}

pub fn valid_safe_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 48
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}
fn valid_text(s: &str) -> bool {
    s.len() <= 256 && s.chars().count() <= 64 && !s.chars().any(char::is_control)
}
fn valid_title(s: &str) -> bool {
    valid_text(s) && !s.contains(['\u{fffe}', '\u{ffff}'])
}
pub fn valid_mapping(mapping: &[u8; 4]) -> bool {
    let mut seen = 0u8;
    for &r in mapping {
        if r > 3 || seen & (1 << r) != 0 {
            return false;
        }
        seen |= 1 << r;
    }
    seen == 15
}
pub fn validate_seed(seed: &str) -> Result<()> {
    if !valid_text(seed) || !seed.chars().any(|c| !c.is_whitespace()) {
        return Err(Error::invalid(
            "four_part_seed",
            "Seed requires 1–64 scalars, at most 256 UTF-8 bytes, non-whitespace and no controls",
        ));
    }
    Ok(())
}
pub fn color_hex(rgb: &[u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}
pub fn quantize_channel(r: u16, amplitude: u8) -> i64 {
    let n = (2 * i64::from(r) - 65535) * i64::from(amplitude);
    n.signum() * ((n.abs() + 32767) / 65535)
}
pub fn palette_colors(recipe: &PaletteRecipe) -> Colors {
    match recipe {
        PaletteRecipe::Literal { colors } => *colors,
        PaletteRecipe::Seeded {
            base,
            seed,
            amplitude,
        } => {
            let mut hash = regen_core::StreamHasher::new();
            hash.update(b"regen.four-part.palette/1\0");
            hash.update(&(seed.len() as u32).to_be_bytes());
            hash.update(seed.as_bytes());
            for role in base {
                hash.update(role);
            }
            hash.update(&[*amplitude]);
            let digest = hash.finish_bytes();
            std::array::from_fn(|role| {
                std::array::from_fn(|channel| {
                    let offset = (role * 3 + channel) * 2;
                    let r = u16::from_be_bytes([digest[offset], digest[offset + 1]]);
                    (i64::from(base[role][channel]) + quantize_channel(r, *amplitude)).clamp(0, 255)
                        as u8
                })
            })
        }
    }
}
/// Unique-key JSON with lexical integer tokens, stricter than generic metadata's mathematical integers.
pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8], limits: &Limits) -> Result<T> {
    use regen_formats::json::{Document, Kind, Node};
    fn check(node: &Node<'_>) -> Result<()> {
        match &node.kind {
            Kind::Number(n) if n.contains(['.', 'e', 'E']) || *n == "-0" => {
                return Err(Error::invalid(
                    "four_part_integer",
                    "Only lexical integer tokens are admitted",
                ));
            }
            Kind::String(s) if s.contains('\0') => {
                return Err(Error::invalid("nul", "NUL is not admitted"));
            }
            Kind::Array(a) => {
                for n in a {
                    check(n)?;
                }
            }
            Kind::Object(o) => {
                for m in o {
                    if m.key.contains('\0') {
                        return Err(Error::invalid("nul", "NUL field name"));
                    }
                    check(&m.value)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
    if bytes.len() as u64 > MAX_TOTAL.min(limits.stream_bytes).min(limits.memory_bytes) {
        return Err(Error::limit("four-part JSON"));
    }
    let doc = Document::parse(bytes, limits)?;
    check(doc.root())?;
    drop(doc);
    serde_json::from_slice(bytes).map_err(wire::json_error)
}
impl Specimen {
    pub fn validate(&self) -> Result<()> {
        if self.format != "regen.four-part-specimen/1"
            || !regen_core::valid_id(&self.id)
            || !valid_mapping(&self.default_mapping)
            || self.palettes.is_empty()
            || self.palettes.len() > 8
            || self.source_bindings.is_empty()
            || self.source_bindings.len() > 32
            || self.source_map.is_empty()
        {
            return Err(Error::invalid(
                "four_part_specimen",
                "Invalid specimen identity, defaults or source population",
            ));
        }
        for slots in [&self.parts, &self.roles] {
            let mut ids = BTreeSet::new();
            for slot in slots {
                if !valid_safe_id(&slot.id) || !valid_title(&slot.label) || !ids.insert(&slot.id) {
                    return Err(Error::invalid(
                        "four_part_slot",
                        "Four independently unique bounded physical/role slots required",
                    ));
                }
            }
        }
        let mut ids = BTreeSet::new();
        for p in &self.palettes {
            if !valid_safe_id(&p.id) || !valid_title(&p.label) || !ids.insert(&p.id) {
                return Err(Error::invalid(
                    "four_part_preset",
                    "Invalid or duplicate palette preset",
                ));
            }
        }
        if !ids.contains(&self.default_palette) {
            return Err(Error::invalid(
                "four_part_preset",
                "Default palette must name an explicit preset",
            ));
        }
        let mut sources = BTreeSet::new();
        for source in &self.source_bindings {
            source.with_view(regen_core::validate_artifact)?;
            if !sources.insert(source.id()) {
                return Err(Error::invalid(
                    "four_part_source",
                    "Duplicate physical source identity",
                ));
            }
        }
        Ok(())
    }
}
impl ProjectionRecipe {
    pub fn validate(&self) -> Result<()> {
        if self.format != "regen.four-part-projection-recipe/1"
            || !valid_safe_id(&self.svg_namespace)
        {
            return Err(Error::invalid(
                "four_part_recipe",
                "Invalid recipe format/namespace",
            ));
        }
        self.specimen.validate()?;
        let mut views = BTreeSet::new();
        let mut prefixes = BTreeSet::new();
        for v in &self.views {
            if !valid_safe_id(&v.instance_id)
                || !views.insert(v.view.as_str())
                || !prefixes.insert(&v.instance_id)
            {
                return Err(Error::invalid(
                    "four_part_view",
                    "Seven complete views with unique explicit safe prefixes required",
                ));
            }
        }
        if views.len() != VIEWS.len() {
            return Err(Error::invalid("four_part_view", "Incomplete views"));
        }
        let m = &self.material;
        let valid_color = |s: &str| {
            s.len() == 7
                && s.starts_with('#')
                && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        };
        if !m
            .silver
            .iter()
            .chain([&m.mono_ink, &m.surface, &m.detail, &m.signal])
            .all(|c| valid_color(c))
            || [
                m.surface_opacity,
                m.detail_opacity,
                m.signal_opacity,
                m.gradient_start_opacity,
                m.gradient_end_opacity,
            ]
            .iter()
            .any(|v| *v > 1000)
        {
            return Err(Error::invalid(
                "four_part_material",
                "Literal RGB colors and integer thousandth opacities required",
            ));
        }
        Ok(())
    }
}
impl State {
    fn validate_authored(&self, specimen: &Specimen) -> Result<()> {
        self.specimen.validate()?;
        self.recipe.validate()?;
        if self.format != "regen.four-part-state/1"
            || self.revision > MAX_REVISION
            || !valid_title(&self.title)
            || !valid_mapping(&self.mapping)
            || self.specimen.id() != specimen.id
            || self.specimen.version() != "1.0.0"
            || self.recipe.version() != "1.0.0"
        {
            return Err(Error::invalid(
                "four_part_state",
                "Invalid format, revision, source binding, title or role bijection",
            ));
        }
        if let PaletteRecipe::Seeded { seed, .. } = &self.palette {
            validate_seed(seed)?;
        }
        Ok(())
    }
    pub fn validate(&self, specimen: &Specimen, recipe: &ProjectionRecipe) -> Result<()> {
        specimen.validate()?;
        recipe.validate()?;
        self.validate_authored(specimen)?;
        if self.specimen != recipe.specimen {
            return Err(wire::mismatch());
        }
        Ok(())
    }
    pub fn initial(
        specimen: &Specimen,
        specimen_binding: BindingStorage,
        recipe_binding: BindingStorage,
        title: String,
    ) -> Result<Self> {
        specimen.validate()?;
        specimen_binding.validate()?;
        recipe_binding.validate()?;
        if specimen_binding.id() != specimen.id
            || specimen_binding.version() != "1.0.0"
            || recipe_binding.version() != "1.0.0"
        {
            return Err(wire::mismatch());
        }
        let preset = specimen
            .palettes
            .iter()
            .find(|p| p.id == specimen.default_palette)
            .ok_or_else(|| Error::invalid("four_part_preset", "Missing default"))?;
        if !valid_title(&title) {
            return Err(Error::invalid("four_part_title", "Invalid title"));
        }
        Ok(Self {
            format: "regen.four-part-state/1".into(),
            revision: 0,
            specimen: specimen_binding,
            recipe: recipe_binding,
            title,
            mapping: specimen.default_mapping,
            palette: PaletteRecipe::Literal {
                colors: preset.colors,
            },
        })
    }
}
fn increment(n: u64) -> Result<u64> {
    if n >= MAX_REVISION {
        Err(Error::invalid(
            "revision_overflow",
            "Four-part revision exhausted",
        ))
    } else {
        Ok(n + 1)
    }
}
pub fn reduce(state: &State, command: &Command, specimen: &Specimen) -> Result<Transition> {
    specimen.validate()?;
    state.validate_authored(specimen)?;
    let mut mapping = state.mapping;
    let mut palette = None;
    let mut title = None;
    match command {
        Command::Mapping { mapping: next } => {
            if !valid_mapping(next) {
                return Err(Error::invalid(
                    "four_part_mapping",
                    "Complete role bijection required",
                ));
            }
            mapping = *next;
        }
        Command::Exchange { role, part } => {
            if *role > 3 || *part > 3 {
                return Err(Error::invalid(
                    "four_part_index",
                    "Physical part and role indices must be 0–3",
                ));
            }
            let holder = mapping
                .iter()
                .position(|r| r == role)
                .ok_or_else(|| Error::invalid("four_part_mapping", "Missing role"))?;
            mapping.swap(holder, usize::from(*part));
        }
        Command::ResetMapping {} => mapping = specimen.default_mapping,
        Command::Palette { colors } => palette = Some(PaletteRecipe::Literal { colors: *colors }),
        Command::UsePalette { id } => {
            palette = Some(PaletteRecipe::Literal {
                colors: specimen
                    .palettes
                    .iter()
                    .find(|p| &p.id == id)
                    .ok_or_else(|| Error::invalid("four_part_preset", "Unknown explicit preset"))?
                    .colors,
            })
        }
        Command::SeedPalette {
            base,
            seed,
            amplitude,
        } => {
            validate_seed(seed)?;
            if matches!(&state.palette, PaletteRecipe::Seeded { base: old_base, seed: old_seed, amplitude: old_amplitude } if old_base == base && old_seed == seed && old_amplitude == amplitude)
            {
                return Ok(Transition {
                    state: None,
                    changed_dependencies: Vec::new(),
                });
            }
            palette = Some(PaletteRecipe::Seeded {
                base: *base,
                seed: seed.clone(),
                amplitude: *amplitude,
            });
        }
        Command::Rename { title: next } => {
            if !valid_title(next) {
                return Err(Error::invalid(
                    "four_part_title",
                    "Title exceeds scalar/byte bounds or contains controls or XML-forbidden scalars",
                ));
            }
            title = Some(next);
        }
        Command::Noop {} => (),
        _ => {
            return Err(Error::invalid(
                "invalid_command",
                "Capture/select require snapshot operation",
            ));
        }
    }
    let palette_changed = palette.as_ref().is_some_and(|p| p != &state.palette);
    let title_changed = title.is_some_and(|t| t != &state.title);
    if mapping == state.mapping && !palette_changed && !title_changed {
        return Ok(Transition {
            state: None,
            changed_dependencies: Vec::new(),
        });
    }
    let revision = increment(state.revision)?;
    let artwork = mapping != state.mapping
        || palette
            .as_ref()
            .is_some_and(|p| palette_colors(p) != palette_colors(&state.palette));
    let mut next = state.clone();
    next.revision = revision;
    next.mapping = mapping;
    if let Some(p) = palette {
        next.palette = p;
    }
    if let Some(t) = title {
        next.title.clone_from(t);
    }
    Ok(Transition {
        state: Some(next),
        changed_dependencies: if artwork {
            vec![DependencyKind::Artwork, DependencyKind::Export]
        } else {
            vec![DependencyKind::Export]
        },
    })
}

pub fn read_resource(
    reference: &ResourceBinding,
    resources: &ResourceSet<'_>,
    reader: &dyn ArtifactReader,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    reference.binding.validate()?;
    let resource = resources
        .resources
        .iter()
        .find(|r| r.logical_id.0 == reference.logical_id)
        .ok_or_else(|| Error::invalid("four_part_resource", "Missing declared resource"))?;
    if reference.binding.id() != resource.artifact.id.0
        || reference.binding.version() != "1.0.0"
        || reference.binding.digest() != resource.artifact.sha256.0
    {
        return Err(wire::mismatch());
    }
    crate::read_exact(
        resource.artifact,
        reader,
        MAX_RESOURCE
            .min(limits.memory_bytes)
            .min(limits.stream_bytes),
        cancel,
    )
}
pub fn load_resources(
    state: &State,
    resources: &ResourceSet<'_>,
    reader: &dyn ArtifactReader,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Specimen, ProjectionRecipe)> {
    if resources.resources.len() > 32 || resources.resources.len() as u64 > limits.resources {
        return Err(Error::limit("four-part resource count"));
    }
    for (i, r) in resources.resources.iter().enumerate() {
        if !regen_core::portable_path(r.logical_id.0)
            || resources.resources[..i].iter().any(|prior| {
                prior.logical_id.0 == r.logical_id.0 || prior.artifact.id.0 == r.artifact.id.0
            })
        {
            return Err(Error::invalid(
                "four_part_resource",
                "Duplicate or invalid resource identity",
            ));
        }
    }
    let total = resources.resources.iter().try_fold(0u64, |n, r| {
        n.checked_add(r.artifact.bytes)
            .ok_or_else(|| Error::limit("four-part resources"))
    })?;
    if total
        > MAX_TOTAL
            .min(limits.memory_bytes)
            .min(limits.input_resource_bytes)
    {
        return Err(Error::limit("four-part aggregate resource bound"));
    }
    let find = |binding: &BindingStorage| -> Result<ResourceBinding> {
        let r = resources
            .resources
            .iter()
            .find(|r| r.artifact.id.0 == binding.id() && r.artifact.sha256.0 == binding.digest())
            .ok_or_else(|| Error::invalid("four_part_resource", "Missing bound specimen/recipe"))?;
        Ok(ResourceBinding {
            logical_id: r.logical_id.0.to_owned(),
            binding: binding.clone(),
        })
    };
    let specimen_ref = find(&state.specimen)?;
    let recipe_ref = find(&state.recipe)?;
    for (reference, id, bytes) in [
        (
            &specimen_ref,
            "urn:regen:four-part:specimen:1",
            SPECIMEN_SCHEMA,
        ),
        (&recipe_ref, "urn:regen:four-part:recipe:1", RECIPE_SCHEMA),
    ] {
        let expected = BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes))?;
        let r = resources
            .resources
            .iter()
            .find(|r| r.logical_id.0 == reference.logical_id)
            .ok_or_else(|| Error::invalid("four_part_resource", "Missing resource"))?;
        if r.kind != ResourceKind::Data
            || r.artifact.media_type != "application/json"
            || r.artifact.profile.id.0 != expected.id()
            || r.artifact.profile.version.0 != expected.version()
            || r.artifact.profile.sha256.0 != expected.digest()
        {
            return Err(wire::mismatch());
        }
        let schema = resources
            .resources
            .iter()
            .find(|r| {
                r.kind == ResourceKind::Schema
                    && r.artifact.sha256.0 == expected.digest()
                    && r.artifact.profile.id.0 == expected.id()
                    && r.artifact.profile.version.0 == expected.version()
                    && r.artifact.profile.sha256.0 == expected.digest()
            })
            .ok_or_else(|| {
                Error::invalid(
                    "four_part_schema",
                    "Missing exact specimen/recipe schema resource",
                )
            })?;
        crate::verify_exact(
            schema.artifact,
            reader,
            MAX_RESOURCE.min(limits.stream_bytes),
            limits.memory_bytes,
            cancel,
        )?;
    }
    let specimen: Specimen = decode(
        &read_resource(&specimen_ref, resources, reader, limits, cancel)?,
        limits,
    )?;
    let recipe: ProjectionRecipe = decode(
        &read_resource(&recipe_ref, resources, reader, limits, cancel)?,
        limits,
    )?;
    state.validate(&specimen, &recipe)?;
    for (reference, bytes) in [
        (
            &recipe.template_policy,
            crate::four_part_projection::TEMPLATE_POLICY,
        ),
        (&recipe.svg_policy, crate::four_part_projection::SVG_POLICY),
        (&recipe.css_policy, crate::four_part_projection::CSS_POLICY),
    ] {
        if reference.binding.digest() != regen_core::sha256(bytes) {
            return Err(wire::mismatch());
        }
    }
    for (reference, kind) in [
        (&recipe.svg_template, ResourceKind::Template),
        (&recipe.css_template, ResourceKind::Template),
        (&recipe.template_policy, ResourceKind::Data),
        (&recipe.source_map, ResourceKind::Data),
        (&recipe.svg_policy, ResourceKind::Data),
        (&recipe.css_policy, ResourceKind::Data),
    ] {
        let r = resources
            .resources
            .iter()
            .find(|r| r.logical_id.0 == reference.logical_id)
            .ok_or_else(|| Error::invalid("four_part_resource", "Missing recipe dependency"))?;
        if r.kind != kind {
            return Err(Error::invalid(
                "four_part_resource_kind",
                "Wrong recipe resource kind",
            ));
        }
        // Streaming verification: do not retain additional template/map copies.
        if r.artifact.id.0 != reference.binding.id()
            || r.artifact.sha256.0 != reference.binding.digest()
            || reference.binding.version() != "1.0.0"
        {
            return Err(wire::mismatch());
        }
        if kind == ResourceKind::Template {
            let bytes = read_resource(reference, resources, reader, limits, cancel)?;
            regen_render::template::validate_source(&bytes, limits, cancel)?;
        } else {
            crate::verify_exact(
                r.artifact,
                reader,
                MAX_RESOURCE.min(limits.stream_bytes),
                limits.memory_bytes,
                cancel,
            )?;
        }
    }
    if !resources.resources.iter().any(|r| {
        r.logical_id.0 == specimen.source_map
            && r.artifact.sha256.0 == recipe.source_map.binding.digest()
    }) {
        return Err(Error::invalid(
            "four_part_source_map",
            "Specimen origin map differs from recipe source map",
        ));
    }
    for source in &specimen.source_bindings {
        let r = resources
            .resources
            .iter()
            .find(|r| r.artifact.id.0 == source.id())
            .ok_or_else(|| Error::invalid("four_part_source", "Missing exact inert source"))?;
        if !source.matches(r.artifact) || r.kind != ResourceKind::Data {
            return Err(wire::mismatch());
        }
        crate::verify_exact(
            r.artifact,
            reader,
            MAX_TOTAL
                .min(limits.input_resource_bytes)
                .min(limits.stream_bytes),
            limits.memory_bytes,
            cancel,
        )?;
    }
    Ok((specimen, recipe))
}

/// Hash declared semantic dependencies, excluding receipt and reading metadata.
pub fn dependency_digest(
    state: &State,
    identity: &wire::Identity,
    context: Context,
    limits: &Limits,
) -> Result<String> {
    #[derive(Serialize)]
    struct Dependencies<'a> {
        model: &'a wire::Identity,
        specimen: &'a BindingStorage,
        recipe: &'a BindingStorage,
        mapping: [u8; 4],
        colors: Colors,
        #[serde(skip_serializing_if = "Option::is_none")]
        export: Option<(u64, &'a str, &'a PaletteRecipe)>,
    }
    let data = Dependencies {
        model: identity,
        specimen: &state.specimen,
        recipe: &state.recipe,
        mapping: state.mapping,
        colors: palette_colors(&state.palette),
        export: (context == Context::Export).then_some((
            state.revision,
            state.title.as_str(),
            &state.palette,
        )),
    };
    Ok(regen_core::sha256(&crate::json_bounded(
        &data,
        MAX_RESOURCE,
        limits.memory_bytes,
    )?))
}
impl Snapshots {
    pub fn validate(
        &self,
        state: &State,
        identity: &wire::Identity,
        resources: &ResourceSet<'_>,
        reader: &dyn ArtifactReader,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        if self.format != "regen.four-part-snapshots/1" || &self.model != identity {
            return Err(wire::mismatch());
        }
        if self.revision > MAX_REVISION || self.snapshots.len() > 32 {
            return Err(Error::limit("four-part snapshots"));
        }
        let mut ids = BTreeSet::new();
        let mut selected = 0;
        for s in &self.snapshots {
            if cancel.is_cancelled() {
                return Err(Error::new(
                    Disposition::Cancelled,
                    "cancelled",
                    "Snapshot validation cancelled",
                ));
            }
            let b = &s.basis;
            if !regen_core::valid_id(&s.id)
                || !ids.insert(&s.id)
                || s.authored_revision > state.revision
                || s.authored_revision != b.state.revision
                || b.context != s.context
                || &b.model != identity
                || b.state.specimen != state.specimen
                || b.state.recipe != state.recipe
                || b.state_document.schema != identity.state_schema
                || b.state_document.artifact.profile() != &identity.state_schema
                || b.state_document.artifact.media_type() != "application/json"
                || b.state_document.artifact.len() != b.state_bytes.len() as u64
                || b.state_document.artifact.digest()
                    != regen_core::sha256(b.state_bytes.as_bytes())
                || decode::<State>(b.state_bytes.as_bytes(), limits)? != b.state
                || dependency_digest(&b.state, identity, s.context, limits)? != s.dependency_digest
                || dependency_digest(state, identity, s.context, limits)? != s.dependency_digest
            {
                return Err(Error::invalid(
                    "stale_snapshot",
                    "Snapshot basis, identity or exact dependencies differ",
                ));
            }
            b.state_document
                .artifact
                .with_view(regen_core::validate_artifact)?;
            load_resources(&b.state, resources, reader, limits, cancel)?;
            let expected =
                crate::four_part_projection::render_snapshot(b, resources, reader, limits, cancel)?;
            if expected != s.payload {
                return Err(Error::invalid(
                    "stale_snapshot",
                    "Snapshot payload differs from rederived admitted basis",
                ));
            }
            selected += usize::from(s.selection == Selection::Selected);
        }
        if selected > 1 {
            return Err(Error::invalid(
                "snapshot_selection",
                "At most one selected snapshot",
            ));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct FourPart<'a> {
    identity: &'a ModelIdentity<'a>,
}
impl<'a> FourPart<'a> {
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
                "Four-part evaluation cancelled",
            ));
        }
        let identity = wire::Identity::from_view(self.identity)?;
        if wire::Identity::from_view(call.model)? != identity {
            return Err(wire::mismatch());
        }
        if declarations.len() != 4 {
            return Err(Error::invalid(
                "output_declaration",
                "Four output roles required",
            ));
        }
        let find = |role: &str, schema: &BindingStorage| -> Result<&Declaration> {
            let d = declarations
                .iter()
                .find(|d| d.role == role)
                .ok_or_else(|| Error::invalid("output_declaration", role))?;
            let kind = if role == "model-result" {
                crate::DeclarationKind::Report
            } else {
                crate::DeclarationKind::PrimaryOptional
            };
            if d.media_type != "application/json" || &d.profile != schema || d.kind != kind {
                return Err(Error::invalid("output_profile", role));
            }
            Ok(d)
        };
        let result_decl = find("model-result", &identity.model)?;
        let state_decl = find("model-state", &identity.state_schema)?;
        let projection_decl = find("model-projection", &identity.projection_schema)?;
        let snapshot_decl = find("model-snapshots", &identity.snapshot_schema)?;
        let state_bytes = load(
            call.state,
            &identity.state_schema,
            reader,
            MAX_RESOURCE as usize,
            call.limits,
            cancel,
        )?;
        let mut state: State = decode(&state_bytes, call.limits)?;
        let (specimen, _) = load_resources(&state, call.resources, reader, call.limits, cancel)?;
        let mut snapshots: Snapshots = match call.prior_snapshot {
            Some(d) => decode(
                &load(
                    d,
                    &identity.snapshot_schema,
                    reader,
                    MAX_TOTAL as usize,
                    call.limits,
                    cancel,
                )?,
                call.limits,
            )?,
            None => Snapshots {
                format: "regen.four-part-snapshots/1".into(),
                model: identity.clone(),
                revision: 0,
                snapshots: Vec::new(),
            },
        };
        snapshots.validate(
            &state,
            &identity,
            call.resources,
            reader,
            call.limits,
            cancel,
        )?;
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
        let mut state_changed = false;
        let mut snapshots_changed = false;
        let action = (|| -> Result<()> {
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
                    .and_then(|b| decode::<Command>(&b, call.limits))
                })
                .transpose()?;
            match call.operation {
                ModelCallOperation::Validate | ModelCallOperation::Project => {
                    if command.is_some() {
                        return Err(Error::invalid(
                            "unexpected_command",
                            "Read-only operation rejects a command",
                        ));
                    }
                }
                ModelCallOperation::Reduce | ModelCallOperation::ClassifyChange => {
                    let t = reduce(
                        &state,
                        &command.ok_or_else(|| {
                            Error::invalid("command_required", "Edit command required")
                        })?,
                        &specimen,
                    )?;
                    if let Some(next) = t.state {
                        for s in &snapshots.snapshots {
                            let kind = if s.context == Context::Artwork {
                                DependencyKind::Artwork
                            } else {
                                DependencyKind::Export
                            };
                            if t.changed_dependencies.contains(&kind) {
                                result.invalidated_snapshots.push(s.id.clone());
                            }
                        }
                        snapshots_changed = !result.invalidated_snapshots.is_empty();
                        if snapshots_changed {
                            let revision = increment(snapshots.revision)?;
                            snapshots
                                .snapshots
                                .retain(|s| !result.invalidated_snapshots.contains(&s.id));
                            snapshots.revision = revision;
                        }
                        state = next;
                        state_changed = true;
                        result.semantic_changed = true;
                    }
                }
                ModelCallOperation::Snapshot => match command
                    .ok_or_else(|| Error::invalid("command_required", "Capture/select required"))?
                {
                    Command::Capture { id, context } => {
                        if !regen_core::valid_id(&id)
                            || snapshots.snapshots.iter().any(|s| s.id == id)
                        {
                            return Err(Error::invalid(
                                "snapshot_id",
                                "Fresh unique snapshot ID required",
                            ));
                        }
                        if snapshots.snapshots.len() >= 32 {
                            return Err(Error::limit("32 snapshots"));
                        }
                        let revision = increment(snapshots.revision)?;
                        let basis = SnapshotBasis {
                            model: identity.clone(),
                            state_document: wire::Document::from_view(call.state)?,
                            state_bytes: String::from_utf8(state_bytes)
                                .map_err(|_| Error::invalid("utf8", "State UTF-8"))?,
                            state: state.clone(),
                            context,
                        };
                        let dependency_digest =
                            dependency_digest(&state, &identity, context, call.limits)?;
                        let payload = crate::four_part_projection::render_snapshot(
                            &basis,
                            call.resources,
                            reader,
                            call.limits,
                            cancel,
                        )?;
                        snapshots.snapshots.push(Snapshot {
                            id,
                            context,
                            authored_revision: state.revision,
                            basis,
                            dependency_digest,
                            selection: Selection::Preview,
                            payload,
                        });
                        snapshots.revision = revision;
                        snapshots_changed = true;
                    }
                    Command::Select { id } => {
                        let target = snapshots
                            .snapshots
                            .iter()
                            .position(|s| s.id == id)
                            .ok_or_else(|| Error::invalid("snapshot_id", "Unknown snapshot"))?;
                        if snapshots.snapshots[target].selection != Selection::Selected {
                            let revision = increment(snapshots.revision)?;
                            for s in &mut snapshots.snapshots {
                                s.selection = if s.id == id {
                                    Selection::Selected
                                } else {
                                    Selection::Preview
                                };
                            }
                            snapshots.revision = revision;
                            snapshots_changed = true;
                        }
                    }
                    _ => {
                        return Err(Error::invalid(
                            "invalid_command",
                            "Snapshot admits capture/select only",
                        ));
                    }
                },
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
        let mut effective = *call.limits;
        effective.output_bytes = effective.output_bytes.min(MAX_TOTAL);
        let mut budget = OutputBudget::new(&effective);
        let mut outputs = Vec::new();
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
                let projection = crate::four_part_projection::project(
                    &state,
                    &identity,
                    result.state.as_ref().ok_or_else(wire::mismatch)?,
                    call.resources,
                    reader,
                    &effective,
                    cancel,
                )?;
                result.projection = Some(emit_document(
                    projection_decl,
                    &identity.projection_schema,
                    &projection,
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
    for (b, id, bytes) in [
        (&identity.model, "regen.four-part", MODEL),
        (
            &identity.state_schema,
            "urn:regen:four-part:state:1",
            STATE_SCHEMA,
        ),
        (
            &identity.command_schema,
            "urn:regen:four-part:command:1",
            COMMAND_SCHEMA,
        ),
        (
            &identity.projection_schema,
            "urn:regen:four-part:projection:1",
            PROJECTION_SCHEMA,
        ),
        (
            &identity.snapshot_schema,
            "urn:regen:four-part:snapshots:1",
            SNAPSHOT_SCHEMA,
        ),
        (
            &identity.numeric_policy,
            "regen.four-part.integer-palette-policy",
            NUMERIC,
        ),
    ] {
        if b.id() != id || b.version() != "1.0.0" || b.digest() != regen_core::sha256(bytes) {
            return Err(wire::mismatch());
        }
    }
    Ok(())
}
impl PureModel for FourPart<'_> {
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
                    let Some(d) = declarations.iter().find(|d| d.id == output.artifact.id()) else {
                        return Disposition::ProviderError;
                    };
                    if d.with_view(|d| {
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

impl PartialEq for Projection {
    fn eq(&self, other: &Self) -> bool {
        self.format == other.format
            && self.export == other.export
            && self.controls == other.controls
            && self.json == other.json
            && self.css == other.css
            && self.svgs == other.svgs
            && self.products.len() == other.products.len()
            && self
                .products
                .iter()
                .zip(&other.products)
                .all(|(a, b)| b.with_view(|b| a.matches(b)))
            && self.map_sources.len() == other.map_sources.len()
            && self
                .map_sources
                .iter()
                .zip(&other.map_sources)
                .all(|(a, b)| b.with_view(|b| a.matches(b)))
            && self.maps == other.maps
            && self.traces == other.traces
    }
}
impl Eq for Projection {}
