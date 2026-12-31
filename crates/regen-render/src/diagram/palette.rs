// SPDX-License-Identifier: Apache-2.0
//! Pure authored presentation colors. Selection is reader state, never runtime evidence.
pub use super::{PREVIEW_POLICY, preview_profile};
use super::{canvas::invalid, *};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
mod numeric {
    use super::{Paint, Result, Style, invalid};
    include!("palette_numeric.rs");
}
pub const PALETTE_SCHEMA: &[u8] = include_bytes!("../../contracts/diagram-palette.schema.json");
pub const PALETTE_NUMERIC: &[u8] = include_bytes!("../../contracts/diagram-palette.numeric.json");
pub const VIEW_CONTEXT_SCHEMA: &[u8] =
    include_bytes!("../../contracts/diagram-view-context.schema.json");
pub const METADATA_SCHEMA: &[u8] = include_bytes!("../../contracts/diagram-metadata.schema.json");
pub const COLORS_SCHEMA: &[u8] = include_bytes!("../../contracts/diagram-colors.schema.json");
pub const DEFAULT_PALETTE: &[u8] = include_bytes!("../../contracts/diagram-palette.default.json");
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub format: String,
    pub id: String,
    pub title: String,
    pub design: Design,
    pub by: Dimension,
    pub tint: u8,
    pub swatches: Vec<SwatchOverride>,
    pub rules: Vec<Rule>,
    pub manual: Vec<ManualOverride>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Design {
    Brand {},
    Literal {
        colors: Vec<String>,
    },
    Harmony {
        base: String,
        scheme: Harmony,
        count: u8,
        spread: u16,
    },
    Seeded {
        base: Vec<String>,
        seed: String,
        amplitude: u8,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Harmony {
    Analogous,
    Complementary,
    SplitComplementary,
    Triadic,
    Tetradic,
    Monochrome,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    Type,
    State,
    Assignment,
    Cluster,
    Layer,
    Selection,
    Vicinity,
    Relation,
}
impl Dimension {
    pub fn field(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::State => "state",
            Self::Assignment => "assignment",
            Self::Cluster => "cluster",
            Self::Layer => "layer",
            Self::Selection => "selected",
            Self::Vicinity => "vicinity",
            Self::Relation => "relation",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwatchOverride {
    pub slot: u8,
    pub color: String,
    #[serde(default)]
    pub label: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Node,
    Edge,
    Both,
}
impl Target {
    fn accepts(self, other: Self) -> bool {
        self == Self::Both || self == other
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PaintSource {
    Slot { slot: u8 },
    Color { color: String },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub label: String,
    pub target: Target,
    pub when: Predicate,
    pub paint: PaintSource,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManualOverride {
    #[serde(default)]
    pub view: Option<String>,
    pub target: Target,
    pub id: String,
    pub paint: PaintSource,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Predicate {
    Eq {
        field: String,
        value: Scalar,
    },
    In {
        field: String,
        values: Vec<Scalar>,
    },
    Exists {
        field: String,
    },
    Compare {
        field: String,
        comparison: Comparison,
        value: i64,
    },
    All {
        conditions: Vec<Predicate>,
    },
    Any {
        conditions: Vec<Predicate>,
    },
    Not {
        condition: Box<Predicate>,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    Lt,
    Lte,
    Gt,
    Gte,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    String(String),
    Bool(bool),
    Integer(i64),
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub assignments: Vec<String>,
    #[serde(default)]
    pub cluster: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub attributes: BTreeMap<String, Scalar>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Selection {
    Node { id: String },
    Edge { id: String },
}
impl Selection {
    pub(super) fn matches(&self, kind: Target, id: &str) -> bool {
        match self {
            Self::Node { id: n } => kind == Target::Node && n == id,
            Self::Edge { id: n } => kind == Target::Edge && n == id,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewContext {
    pub format: String,
    pub view: String,
    #[serde(default)]
    pub selection: Option<Selection>,
    pub appearance: Appearance,
    /// Reader-only display options; never part of the authored palette/configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<crate::viewport::Presentation>,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Paint {
    pub fill: String,
    pub stroke: String,
    pub text: String,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Style {
    pub light: Paint,
    pub dark: Paint,
}
#[derive(Clone, Debug, Serialize)]
pub struct Swatch {
    pub slot: u8,
    pub label: String,
    pub color: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Element {
    pub kind: Target,
    pub id: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Frame {
    pub selection: Option<Selection>,
    pub paints: Vec<usize>,
    pub reasons: Vec<String>,
    #[serde(skip)]
    pub explanations: Vec<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct ViewColors {
    pub id: String,
    pub elements: Vec<Element>,
    pub frames: Vec<Frame>,
    /// Palette key slots in the unselected drawing; literal overrides have no slot.
    #[serde(skip)]
    pub(crate) base_slots: Vec<Option<usize>>,
}
#[derive(Clone, Debug, Serialize)]
pub struct UnmatchedManual {
    pub view: Option<String>,
    pub target: Target,
    pub id: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct CompiledPalette {
    pub format: &'static str,
    pub palette_id: String,
    pub palette_title: String,
    pub by: Dimension,
    pub styles: Vec<Style>,
    pub swatches: Vec<Swatch>,
    pub views: Vec<ViewColors>,
    pub unmatched_manual: Vec<UnmatchedManual>,
}
pub fn default_palette() -> &'static Palette {
    static VALUE: LazyLock<Palette> = LazyLock::new(|| {
        serde_json::from_slice(DEFAULT_PALETTE).expect("source-owned default palette")
    });
    &VALUE
}
fn scalar(value: &Scalar) -> Result<()> {
    match value {
        Scalar::String(s) => label(s, 256, false),
        Scalar::Integer(n) if n.unsigned_abs() > 9_007_199_254_740_991 => {
            Err(invalid("palette integer exceeds exact safe range"))
        }
        _ => Ok(()),
    }
}
pub fn validate_metadata(m: &Metadata) -> Result<()> {
    if m.attributes.len() > 16 || m.assignments.len() > 16 {
        return Err(invalid(
            "metadata permits at most 16 attributes and assignments",
        ));
    }
    for s in [&m.state, &m.cluster, &m.layer]
        .into_iter()
        .flatten()
        .chain(m.assignments.iter())
    {
        label(s, 256, true)?;
    }
    for (k, v) in &m.attributes {
        id(k)?;
        scalar(v)?;
    }
    Ok(())
}
fn field(f: &str) -> Result<()> {
    if [
        "id",
        "type",
        "state",
        "assignment",
        "cluster",
        "layer",
        "selected",
        "vicinity",
        "relation",
    ]
    .contains(&f)
    {
        Ok(())
    } else if let Some(k) = f.strip_prefix("custom.") {
        id(k)
    } else {
        Err(invalid("unsupported palette predicate field"))
    }
}
fn predicate(p: &Predicate, depth: usize, terms: &mut usize) -> Result<()> {
    *terms += 1;
    if depth > 4 || *terms > 64 {
        return Err(invalid("predicate exceeds depth 4 or 64 terms"));
    }
    match p {
        Predicate::Eq { field: f, value } => {
            field(f)?;
            scalar(value)
        }
        Predicate::In { field: f, values } => {
            field(f)?;
            if values.is_empty() || values.len() > 16 {
                return Err(invalid("In requires 1..16 values"));
            }
            for v in values {
                scalar(v)?;
            }
            Ok(())
        }
        Predicate::Exists { field: f } => field(f),
        Predicate::Compare {
            field: f, value, ..
        } => {
            field(f)?;
            scalar(&Scalar::Integer(*value))
        }
        Predicate::All { conditions } | Predicate::Any { conditions } => {
            if conditions.is_empty() {
                return Err(invalid("boolean predicate requires conditions"));
            }
            for c in conditions {
                predicate(c, depth + 1, terms)?;
            }
            Ok(())
        }
        Predicate::Not { condition } => predicate(condition, depth + 1, terms),
    }
}
fn paint_source(p: &PaintSource, count: usize) -> Result<()> {
    match p {
        PaintSource::Slot { slot } if usize::from(*slot) < count => Ok(()),
        PaintSource::Color { color } => numeric::rgb(color).map(|_| ()),
        _ => Err(invalid("palette slot is outside derived swatches")),
    }
}
pub fn validate_palette(p: &Palette) -> Result<()> {
    prepare_palette(p).map(|_| ())
}
fn prepare_palette(p: &Palette) -> Result<Vec<[u8; 3]>> {
    if p.format != "regen.diagram-palette/1" {
        return Err(invalid("expected regen.diagram-palette/1"));
    }
    id(&p.id)?;
    label(&p.title, 80, true)?;
    if p.tint > 40 || p.swatches.len() > 16 || p.rules.len() > 32 || p.manual.len() > 32 {
        return Err(invalid("palette bounds exceeded"));
    }
    if serde_json::to_vec(p)
        .map_err(|e| invalid(e.to_string()))?
        .len()
        > 65_536
    {
        return Err(invalid("palette exceeds 64KiB"));
    }
    let colors = derive(&p.design)?;
    let mut slots = BTreeSet::new();
    for s in &p.swatches {
        if !slots.insert(s.slot) {
            return Err(invalid("duplicate swatch slot"));
        }
        paint_source(&PaintSource::Slot { slot: s.slot }, colors.len())?;
        numeric::rgb(&s.color)?;
        if let Some(l) = &s.label {
            label(l, 80, true)?;
        }
    }
    let mut rules = BTreeSet::new();
    for r in &p.rules {
        id(&r.id)?;
        label(&r.label, 80, true)?;
        if !rules.insert(&r.id) {
            return Err(invalid("duplicate palette rule"));
        }
        predicate(&r.when, 1, &mut 0)?;
        paint_source(&r.paint, colors.len())?;
    }
    for (i, m) in p.manual.iter().enumerate() {
        object_id(&m.id)?;
        if let Some(v) = &m.view {
            object_id(v)?;
        }
        paint_source(&m.paint, colors.len())?;
        for previous in &p.manual[..i] {
            if m.view == previous.view && m.target == previous.target && m.id == previous.id {
                return Err(invalid("duplicate manual override key"));
            }
        }
    }
    Ok(colors)
}
fn derive(design: &Design) -> Result<Vec<[u8; 3]>> {
    let parse = |colors: &[String]| -> Result<Vec<[u8; 3]>> {
        if colors.is_empty() || colors.len() > 16 {
            return Err(invalid("design requires 1..16 colors"));
        }
        colors.iter().map(|s| numeric::rgb(s)).collect()
    };
    match design {
        // Pigment roles from the Mineral palette.
        Design::Brand {} => Ok(vec![
            [101, 65, 142],
            [20, 103, 97],
            [121, 46, 150],
            [40, 83, 169],
            [154, 69, 29],
            [160, 43, 84],
            [22, 107, 70],
            [117, 72, 117],
        ]),
        Design::Literal { colors } => parse(colors),
        Design::Harmony {
            base,
            scheme,
            count,
            spread,
        } => {
            if !(1..=16).contains(count) || *spread > 180 {
                return Err(invalid("harmony count/spread outside bounds"));
            }
            let (h, s, l) = numeric::hsl(numeric::rgb(base)?);
            let arms = match scheme {
                Harmony::Complementary => 2,
                Harmony::SplitComplementary | Harmony::Triadic => 3,
                Harmony::Tetradic => 4,
                _ => i32::from(*count),
            };
            let cycles = (i32::from(*count) + arms - 1) / arms;
            Ok((0..*count)
                .map(|i| {
                    let offset = match scheme {
                        Harmony::Analogous if *count > 1 => {
                            i32::from(i) * i32::from(*spread) / i32::from(*count - 1)
                                - i32::from(*spread) / 2
                        }
                        Harmony::Complementary => i32::from(i % 2) * 180,
                        Harmony::SplitComplementary => [
                            0,
                            180 - i32::from(*spread) / 2,
                            180 + i32::from(*spread) / 2,
                        ][usize::from(i) % 3],
                        Harmony::Triadic => i32::from(i % 3) * 120,
                        Harmony::Tetradic => i32::from(i % 4) * 90,
                        _ => 0,
                    };
                    let lightness = if *scheme == Harmony::Monochrome && *count > 1 {
                        20 + i32::from(i) * 60 / i32::from(*count - 1)
                    } else if cycles > 1 {
                        let low = (l - 20).max(5);
                        let high = (l + 20).min(95);
                        low + (high - low) * (i32::from(i) / arms) / (cycles - 1)
                    } else {
                        l
                    };
                    numeric::from_hsl(h + offset, s, lightness)
                })
                .collect())
        }
        Design::Seeded {
            base,
            seed,
            amplitude,
        } => {
            let colors = parse(base)?;
            if seed.trim().is_empty()
                || seed.chars().count() > 64
                || seed.len() > 256
                || seed.chars().any(char::is_control)
            {
                return Err(invalid("seed/amplitude outside bounds"));
            }
            if *amplitude == 0 {
                return Ok(colors);
            }
            let seed_hash = numeric::hash(seed.as_bytes());
            Ok(colors
                .into_iter()
                .enumerate()
                .map(|(i, color)| {
                    let hash = seed_hash ^ numeric::hash(&(i as u64).to_le_bytes());
                    let (h, s, l) = numeric::hsl(color);
                    let amplitude = i32::from(*amplitude);
                    let delta = |shift: u32| {
                        ((hash >> shift) % ((2 * amplitude + 1) as u64)) as i32 - amplitude
                    };
                    numeric::from_hsl(h + delta(0), s + delta(16) / 2, l + delta(32) / 3)
                })
                .collect())
        }
    }
}
type Facts = BTreeMap<String, Vec<Scalar>>;
fn put(f: &mut Facts, key: &str, value: impl Into<String>) {
    f.entry(key.into())
        .or_default()
        .push(Scalar::String(value.into()));
}
fn enum_name(value: &impl Serialize) -> String {
    serde_json::to_value(value)
        .expect("serializable enum")
        .as_str()
        .unwrap_or("")
        .to_owned()
}
pub(super) fn node_state(n: &Node) -> Option<String> {
    match &n.data {
        NodeData::State { band } => Some(enum_name(band)),
        NodeData::Card { state, .. } => Some(enum_name(state)),
        data => data
            .case()
            .and_then(|element| element.status)
            .map(|status| enum_name(&status)),
    }
}
fn endpoints(e: &Edge) -> impl Iterator<Item = (&str, &str)> {
    fn pair(s: &EdgeState) -> (&str, &str) {
        (s.from.as_str(), s.to.as_str())
    }
    let pairs = if e.before.is_some() || e.after.is_some() {
        [e.before.as_ref().map(pair), e.after.as_ref().map(pair)]
    } else {
        [Some((e.from.as_str(), e.to.as_str())), None]
    };
    pairs.into_iter().flatten()
}
fn relations(e: &Edge) -> impl Iterator<Item = Relation> {
    let values = if e.before.is_some() || e.after.is_some() {
        [
            e.before.as_ref().map(|s| s.relation),
            e.after.as_ref().map(|s| s.relation),
        ]
    } else {
        [Some(e.relation), None]
    };
    values.into_iter().flatten()
}
fn metadata_facts(f: &mut Facts, m: &Metadata) {
    if let Some(s) = &m.state {
        put(f, "state", s);
    }
    for a in &m.assignments {
        put(f, "assignment", a);
    }
    for (key, value) in &m.attributes {
        f.insert(format!("custom.{key}"), vec![value.clone()]);
    }
}
fn base_facts(view: &View) -> Result<Vec<Facts>> {
    let (node_states, edge_states) = spatial_layout::palette_states(view)?;
    let n = view.nodes.len();
    let index: BTreeMap<_, _> = view
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let mut reach = vec![vec![false; n]; n];
    let mut adjacent = vec![vec![false; n]; n];
    for (i, row) in reach.iter_mut().enumerate() {
        row[i] = true;
    }
    for e in &view.edges {
        for (a, b) in endpoints(e) {
            // A GSN challenge to a relationship has no element at its target end.
            let (Some(&a), Some(&b)) = (index.get(a), index.get(b)) else {
                continue;
            };
            reach[a][b] = true;
            adjacent[a][b] = true;
            adjacent[b][a] = true;
        }
    }
    for k in 0..n {
        for i in 0..n {
            for j in 0..n {
                let connected = reach[i][k] && reach[k][j];
                reach[i][j] |= connected;
            }
        }
    }
    let mut components = vec![usize::MAX; n];
    for start in 0..n {
        if components[start] != usize::MAX {
            continue;
        }
        let mut pending = vec![start];
        components[start] = start;
        while let Some(i) = pending.pop() {
            for j in 0..n {
                if adjacent[i][j] && components[j] == usize::MAX {
                    components[j] = start;
                    pending.push(j);
                }
            }
        }
    }
    let clusters: Vec<_> = (0..n)
        .map(|i| {
            view.nodes
                .iter()
                .enumerate()
                .filter(|(j, _)| components[*j] == components[i])
                .map(|(_, n)| n.id.as_str())
                .min()
                .unwrap()
        })
        .collect();
    let scc: Vec<_> = (0..n)
        .map(|i| {
            (0..n)
                .filter(|&j| reach[i][j] && reach[j][i])
                .min()
                .unwrap()
        })
        .collect();
    let mut ranks = vec![0usize; n];
    for _ in 0..n {
        for i in 0..n {
            for j in 0..n {
                if reach[i][j] && scc[i] != scc[j] {
                    ranks[j] = ranks[j].max(ranks[i] + 1);
                }
            }
        }
    }
    let mut facts = Vec::with_capacity(n + view.edges.len());
    for (i, node) in view.nodes.iter().enumerate() {
        let mut f = Facts::new();
        metadata_facts(&mut f, &node.metadata);
        put(&mut f, "id", &node.id);
        let (kind, subtype) = match &node.data {
            NodeData::Component { role } => match node.metadata.attributes.get("bubble_type") {
                Some(Scalar::String(kind))
                    if matches!(view.layout, Layout::BubbleGraph { .. }) && !kind.is_empty() =>
                {
                    (kind.as_str(), None)
                }
                _ => ("component", Some(enum_name(role))),
            },
            NodeData::Host { host_type, .. } => ("host", Some(enum_name(host_type))),
            NodeData::Start {} => ("start", None),
            NodeData::End {} => ("end", None),
            NodeData::Step {} => ("step", None),
            NodeData::Decision {} => ("decision", None),
            NodeData::Merge {} => ("merge", None),
            NodeData::State { .. } => ("state", None),
            NodeData::Class { .. } => ("class", None),
            NodeData::Table { .. } => ("table", None),
            NodeData::Card { .. } => ("card", None),
            NodeData::Part { .. } => ("part", None),
            NodeData::Delta { .. } => ("delta", None),
            NodeData::Participant { actor } => (
                "participant",
                Some(if *actor { "actor" } else { "service" }.into()),
            ),
            NodeData::StageStep { .. } => ("stage_step", None),
            NodeData::LayerBand { .. } => ("layer_band", None),
            NodeData::BitField { .. } => ("bit_field", None),
            NodeData::TraceRow { .. } => ("trace_row", None),
            NodeData::ScheduleTask { .. } => ("schedule_task", None),
            NodeData::SankeyNode { .. } => ("sankey_node", None),
            NodeData::TimingTrack { .. } => ("timing_track", None),
            NodeData::FaultEvent { event_kind, .. } => ("fault_event", Some(enum_name(event_kind))),
            data => (
                data.case()
                    .map_or("component", |element| element.kind.name()),
                None,
            ),
        };
        put(&mut f, "type", kind);
        if let Some(s) = subtype {
            put(&mut f, "type", s);
        }
        if let Some(s) = node_state(node) {
            f.insert("state".into(), vec![Scalar::String(s)]);
        }
        if let Some(state) = node_states.get(&node.id) {
            f.insert(
                "state".into(),
                state
                    .split_whitespace()
                    .map(|s| Scalar::String(s.into()))
                    .collect(),
            );
        }
        if let NodeData::Card { owner, .. } = &node.data {
            put(&mut f, "assignment", owner);
        }
        let (cluster, origin) = if let Some(s) = &node.metadata.cluster {
            (s.clone(), "metadata")
        } else if let Some(s) = &node.group {
            (s.clone(), "authored group")
        } else {
            (
                format!("component:{}", clusters[i]),
                "computed undirected component",
            )
        };
        put(&mut f, "cluster", cluster);
        put(&mut f, "_cluster_origin", origin);
        let (layer, origin) = if let Some(s) = &node.metadata.layer {
            (s.clone(), "metadata")
        } else if let Some(s) = &node.stage {
            (s.clone(), "authored stage")
        } else {
            (format!("rank:{}", ranks[i]), "computed SCC-condensed rank")
        };
        put(&mut f, "layer", layer);
        put(&mut f, "_layer_origin", origin);
        for e in &view.edges {
            if e.before.is_some() || e.after.is_some() {
                for snapshot in [&e.before, &e.after].into_iter().flatten() {
                    if snapshot.from == node.id || snapshot.to == node.id {
                        put(&mut f, "relation", enum_name(&snapshot.relation));
                    }
                }
            } else if e.from == node.id || e.to == node.id {
                put(&mut f, "relation", enum_name(&e.relation));
            }
        }
        facts.push(f);
    }
    for e in &view.edges {
        let mut f = Facts::new();
        metadata_facts(&mut f, &e.metadata);
        put(&mut f, "id", &e.id);
        if let Some(state) = edge_states.get(&e.id) {
            f.insert(
                "state".into(),
                state
                    .split_whitespace()
                    .map(|s| Scalar::String(s.into()))
                    .collect(),
            );
        }
        for relation in relations(e) {
            put(&mut f, "type", enum_name(&relation));
            put(&mut f, "relation", enum_name(&relation));
        }
        for key in ["cluster", "layer"] {
            let authored = if key == "cluster" {
                &e.metadata.cluster
            } else {
                &e.metadata.layer
            };
            if let Some(s) = authored {
                put(&mut f, key, s);
                put(&mut f, &format!("_{key}_origin"), "metadata");
            } else {
                let mut values = BTreeSet::new();
                let mut origins = BTreeSet::new();
                for (a, b) in endpoints(e) {
                    for j in [index.get(a), index.get(b)].into_iter().flatten().copied() {
                        if let Some(v) = facts[j].get(key) {
                            values.extend(v.iter().cloned());
                        }
                        if let Some(v) = facts[j].get(&format!("_{key}_origin")) {
                            origins.extend(v.iter().cloned());
                        }
                    }
                }
                f.insert(key.into(), values.into_iter().collect());
                f.insert(format!("_{key}_origin"), origins.into_iter().collect());
            }
        }
        facts.push(f);
    }
    for f in &mut facts {
        for values in f.values_mut() {
            values.sort();
            values.dedup();
        }
    }
    Ok(facts)
}
fn selected_facts(view: &View, facts: &mut [Facts], selection: Option<&Selection>) {
    let mut distances: BTreeMap<&str, i64> = BTreeMap::new();
    if let Some(selection) = selection {
        match selection {
            Selection::Node { id } => {
                distances.insert(id, 0);
            }
            Selection::Edge { id } => {
                for e in view.edges.iter().filter(|e| e.id == *id) {
                    for (a, b) in endpoints(e) {
                        distances.insert(a, 0);
                        distances.insert(b, 0);
                    }
                }
            }
        }
        for _ in 0..view.nodes.len() {
            for e in &view.edges {
                for (a, b) in endpoints(e) {
                    for (from, to) in [(a, b), (b, a)] {
                        if let Some(d) = distances.get(from).copied() {
                            let entry = distances.entry(to).or_insert(d + 1);
                            *entry = (*entry).min(d + 1);
                        }
                    }
                }
            }
        }
    }
    for (i, f) in facts.iter_mut().enumerate() {
        let (kind, id, distance) = if i < view.nodes.len() {
            let node = &view.nodes[i];
            (
                Target::Node,
                node.id.as_str(),
                distances.get(node.id.as_str()).copied(),
            )
        } else {
            let edge = &view.edges[i - view.nodes.len()];
            let selected = selection.is_some_and(|s| s.matches(Target::Edge, &edge.id));
            let distance = if selected {
                Some(0)
            } else {
                endpoints(edge)
                    .flat_map(|(a, b)| [distances.get(a), distances.get(b)])
                    .flatten()
                    .min()
                    .map(|d| d + 1)
            };
            (Target::Edge, edge.id.as_str(), distance)
        };
        f.insert(
            "selected".into(),
            vec![Scalar::Bool(selection.is_some_and(|s| s.matches(kind, id)))],
        );
        f.remove("vicinity");
        if let Some(d) = distance {
            f.insert("vicinity".into(), vec![Scalar::Integer(d)]);
        }
    }
}
fn matches(predicate: &Predicate, facts: &Facts) -> bool {
    match predicate {
        Predicate::Eq { field, value } => facts.get(field).is_some_and(|v| v.contains(value)),
        Predicate::In { field, values } => facts
            .get(field)
            .is_some_and(|v| v.iter().any(|x| values.contains(x))),
        Predicate::Exists { field } => facts.get(field).is_some_and(|v| !v.is_empty()),
        Predicate::Compare {
            field,
            comparison,
            value,
        } => facts.get(field).is_some_and(|v| {
            v.iter().any(|s| {
                if let Scalar::Integer(n) = s {
                    match comparison {
                        Comparison::Lt => n < value,
                        Comparison::Lte => n <= value,
                        Comparison::Gt => n > value,
                        Comparison::Gte => n >= value,
                    }
                } else {
                    false
                }
            })
        }),
        Predicate::All { conditions } => conditions.iter().all(|p| matches(p, facts)),
        Predicate::Any { conditions } => conditions.iter().any(|p| matches(p, facts)),
        Predicate::Not { condition } => !matches(condition, facts),
    }
}
fn topology_inputs(predicate: &Predicate) -> u8 {
    match predicate {
        Predicate::Eq { field, .. }
        | Predicate::In { field, .. }
        | Predicate::Exists { field }
        | Predicate::Compare { field, .. } => match field.as_str() {
            "cluster" => 1,
            "layer" => 2,
            _ => 0,
        },
        Predicate::All { conditions } | Predicate::Any { conditions } => conditions
            .iter()
            .fold(0, |inputs, p| inputs | topology_inputs(p)),
        Predicate::Not { condition } => topology_inputs(condition),
    }
}
fn bubble_color(kind: &str) -> Option<(usize, &'static str)> {
    Some(match kind {
        "rust" => (0, "Rust source"),
        "docs" => (1, "Documentation & guides"),
        "proof" => (2, "Formal proofs & assurance"),
        "test" => (3, "Tests & fuzzing"),
        "schema" => (4, "Schemas & policy"),
        "tooling" => (5, "Tooling & CI"),
        _ => return None,
    })
}

fn color_explanation(
    kind: Target,
    by: Dimension,
    values: Option<&Vec<Scalar>>,
    bubble_label: Option<&str>,
) -> String {
    if let Some(label) = bubble_label {
        return format!("This bubble uses the color for {label}.");
    }
    let subject = if kind == Target::Node { "node" } else { "edge" };
    let property = match by {
        Dimension::Selection => "selection",
        Dimension::Vicinity => "distance from the selection",
        _ => by.field(),
    };
    let mut words = String::new();
    for value in values.into_iter().flatten() {
        if !words.is_empty() {
            words.push_str(", ");
        }
        match value {
            Scalar::String(s)
                if matches!(by, Dimension::State | Dimension::Type | Dimension::Relation) =>
            {
                words.push_str(&s.replace('_', " "));
            }
            Scalar::String(s) => words.push_str(s),
            Scalar::Bool(selected) => words.push_str(if *selected {
                "selected"
            } else {
                "not selected"
            }),
            Scalar::Integer(n) => words.push_str(&n.to_string()),
        }
    }
    if words.is_empty() {
        format!("This {subject} uses the color for no {property} value.")
    } else {
        format!("This {subject} is colored by {property}: {words}.")
    }
}

pub fn compile(
    book: &Book,
    palette: &Palette,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<CompiledPalette> {
    validate(book, limits, cancel)?;
    let mut colors = prepare_palette(palette)?;
    // The eight Mineral swatches retain their slots in other books. A case also
    // distinguishes a challenge from the Goal or Solution that makes it.
    if matches!(palette.design, Design::Brand {})
        && book
            .views
            .iter()
            .all(|v| matches!(v.layout, Layout::AssuranceCase {}))
    {
        colors.push([177, 47, 40]);
    }
    let mut swatches: Vec<_> = colors
        .iter()
        .enumerate()
        .map(|(slot, c)| Swatch {
            slot: slot as u8,
            label: format!("Color {}", slot + 1),
            color: numeric::hex(*c),
        })
        .collect();
    for swatch in &palette.swatches {
        let slot = usize::from(swatch.slot);
        let (color, entry) = colors
            .get_mut(slot)
            .zip(swatches.get_mut(slot))
            .ok_or_else(|| invalid("palette slot is outside derived swatches"))?;
        *color = numeric::rgb(&swatch.color)?;
        entry.color.clone_from(&swatch.color);
        if let Some(label) = &swatch.label {
            entry.label.clone_from(label);
        }
    }
    let mut output = CompiledPalette {
        format: "regen.diagram-colors/1",
        palette_id: palette.id.clone(),
        palette_title: palette.title.clone(),
        by: palette.by,
        styles: Vec::new(),
        swatches,
        views: Vec::with_capacity(book.views.len()),
        unmatched_manual: Vec::new(),
    };
    let mut pool = BTreeMap::new();
    let mut applied = BTreeSet::new();
    let mut color_styles = BTreeMap::new();
    let mut retained = 0u64;
    for view in &book.views {
        let elements: Vec<_> = view
            .nodes
            .iter()
            .map(|n| Element {
                kind: Target::Node,
                id: n.id.clone(),
            })
            .chain(view.edges.iter().map(|e| Element {
                kind: Target::Edge,
                id: e.id.clone(),
            }))
            .collect();
        let selections = std::iter::once(None).chain(elements.iter().map(|e| {
            Some(match e.kind {
                Target::Node => Selection::Node { id: e.id.clone() },
                _ => Selection::Edge { id: e.id.clone() },
            })
        }));
        let mut facts = base_facts(view)?;
        let type_slots: Vec<_> = view
            .nodes
            .iter()
            .zip(&facts)
            .map(|(n, facts)| {
                if palette.by != Dimension::Type {
                    return None;
                }
                if matches!(view.layout, Layout::BubbleGraph { .. })
                    && let Some([Scalar::String(kind)]) = facts.get("type").map(Vec::as_slice)
                {
                    return bubble_color(kind).map(|(slot, label)| (slot, Some(label)));
                }
                n.data.case().map(|data| {
                    let challenge = view
                        .edges
                        .iter()
                        .any(|e| e.relation == Relation::Challenges && e.from == n.id);
                    (case_outline::kind(data.kind, challenge).2, None)
                })
            })
            .collect();
        let mut frames = Vec::with_capacity(elements.len() + 1);
        let mut base_slots = Vec::with_capacity(elements.len());
        for selection in selections {
            crate::check(cancel)?;
            selected_facts(view, &mut facts, selection.as_ref());
            let mut paints = Vec::with_capacity(elements.len());
            let mut reasons = Vec::with_capacity(elements.len());
            let mut explanations = Vec::with_capacity(elements.len());
            for (i, (element, facts)) in elements.iter().zip(&facts).enumerate() {
                let values = facts.get(palette.by.field());
                let key = serde_json::to_vec(&values).map_err(|e| invalid(e.to_string()))?;
                let (slot, bubble_label) =
                    if let Some((slot, label)) = type_slots.get(i).copied().flatten() {
                        (slot % colors.len(), label)
                    } else {
                        let slot = (numeric::hash(&key) % colors.len() as u64) as usize;
                        (slot, None)
                    };
                let mut color = colors[slot];
                let mut reason = if let Some(label) = bubble_label {
                    format!("{label}, slot {slot}")
                } else if matches!(view.layout, Layout::AssuranceCase {})
                    && palette.by == Dimension::Type
                    && let Some([Scalar::String(kind)]) = values.map(Vec::as_slice)
                {
                    format!("{}, slot {slot}", kind.replace('_', " "))
                } else {
                    format!(
                        "automatic {}={} → slot {slot}",
                        palette.by.field(),
                        String::from_utf8(key).map_err(|_| invalid("fact UTF-8"))?
                    )
                };
                let mut origins = match palette.by {
                    Dimension::Cluster => 1,
                    Dimension::Layer => 2,
                    _ => 0,
                };
                let mut source = None;
                let subject = if element.kind == Target::Node {
                    "node"
                } else {
                    "edge"
                };
                let mut explanation = None;
                for rule in &palette.rules {
                    if rule.target.accepts(element.kind) && matches(&rule.when, facts) {
                        source = Some(&rule.paint);
                        reason = format!("rule {} ({})", rule.id, rule.label);
                        explanation = Some(format!(
                            "The rule ‘{}’ sets this {subject}’s color.",
                            rule.label
                        ));
                        origins = topology_inputs(&rule.when);
                        break;
                    }
                }
                let mut specificity = None;
                for (i, manual) in palette.manual.iter().enumerate() {
                    if manual.view.as_deref().is_none_or(|v| v == view.id)
                        && manual.target.accepts(element.kind)
                        && manual.id == element.id
                    {
                        applied.insert(i);
                        let score = 2 * u8::from(manual.view.is_some())
                            + u8::from(manual.target != Target::Both);
                        if specificity.is_none_or(|previous| score > previous) {
                            specificity = Some(score);
                            explanation = Some(format!(
                                "A manual override sets this {subject}’s color {}.",
                                if manual.view.is_some() {
                                    "in this view"
                                } else {
                                    "across views"
                                }
                            ));
                            source = Some(&manual.paint);
                            origins = 0;
                            reason = format!(
                                "manual {}:{}; scope={}; target={:?}; specificity={score}",
                                view.id,
                                manual.id,
                                manual.view.as_deref().unwrap_or("all views"),
                                manual.target
                            );
                        }
                    }
                }
                if selection.is_none() {
                    base_slots.push(match source {
                        None => Some(slot),
                        Some(PaintSource::Slot { slot }) => Some(usize::from(*slot)),
                        Some(PaintSource::Color { .. }) => None,
                    });
                }
                if let Some(source) = source {
                    color = match source {
                        PaintSource::Slot { slot } => {
                            reason.push_str(&format!(" → slot {slot}"));
                            colors[usize::from(*slot)]
                        }
                        PaintSource::Color { color } => {
                            reason.push_str(&format!(" → {color}"));
                            numeric::rgb(color)?
                        }
                    };
                }
                for (flag, field) in [(1, "cluster"), (2, "layer")] {
                    if origins & flag != 0 {
                        reason.push_str(&format!("; {field} origin: "));
                        if let Some(values) = facts.get(&format!("_{field}_origin")) {
                            for (index, value) in values.iter().enumerate() {
                                if let Scalar::String(value) = value {
                                    if index > 0 {
                                        reason.push_str(", ");
                                    }
                                    reason.push_str(value);
                                }
                            }
                        }
                        reason.push_str("; not deployment evidence");
                    }
                }
                let index = if let Some(index) = color_styles.get(&color) {
                    *index
                } else {
                    let style = numeric::style(color, palette.tint);
                    let index = if let Some(i) = pool.get(&style) {
                        *i
                    } else {
                        let i = output.styles.len();
                        pool.insert(style.clone(), i);
                        output.styles.push(style);
                        i
                    };
                    color_styles.insert(color, index);
                    index
                };
                // 16 assignments × 256 Unicode scalars, JSON escaping and a Card
                // owner all fit this byte bound. Schema/client bounds use the same ceiling.
                if reason.len() > 32_768 {
                    return Err(Error::limit("palette explanation bytes"));
                }
                let explanation = explanation.unwrap_or_else(|| {
                    color_explanation(element.kind, palette.by, values, bubble_label)
                });
                retained += (reason.len() + explanation.len()) as u64 + 32;
                if retained > limits.output_bytes.min(limits.memory_bytes / 32) {
                    return Err(Error::limit("compiled palette selection frames"));
                }
                paints.push(index);
                reasons.push(reason);
                explanations.push(explanation);
            }
            frames.push(Frame {
                selection,
                paints,
                reasons,
                explanations,
            });
        }
        output.views.push(ViewColors {
            id: view.id.clone(),
            elements,
            frames,
            base_slots,
        });
    }
    for (i, manual) in palette.manual.iter().enumerate() {
        if !applied.contains(&i) {
            output.unmatched_manual.push(UnmatchedManual {
                view: manual.view.clone(),
                target: manual.target,
                id: manual.id.clone(),
            });
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::NeverCancel;
    fn fixture() -> Book {
        decode(
            include_bytes!("../../../../examples/diagrams/palette-mappings.json"),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap()
    }
    fn compile_fixture(book: &Book, palette: &Palette) -> CompiledPalette {
        compile(book, palette, &Limits::bounded(), &NeverCancel).unwrap()
    }
    #[test]
    fn guide_and_default_palettes_share_a_drawing_but_no_swatches() -> Result<()> {
        let guide: Palette = serde_json::from_slice(include_bytes!(
            "../../../../examples/documentation/diagram-palette.json"
        ))
        .map_err(|error| invalid(error.to_string()))?;
        let mut book = fixture();
        book.palette = None;
        let default = compile_fixture(&book, default_palette());
        let branded = compile_fixture(&book, &guide);
        for swatch in default.swatches {
            assert!(
                branded
                    .swatches
                    .iter()
                    .all(|other| other.color != swatch.color)
            );
        }
        let drawings = |book: &Book| -> Result<Vec<String>> {
            let html = render_book_fragment_at(
                book,
                "drawing",
                None,
                &crate::viewport::Context::default(),
                2,
                &Limits::bounded(),
                &NeverCancel,
            )?;
            let html = String::from_utf8(html).map_err(|error| invalid(error.to_string()))?;
            let paint = regex::Regex::new(r#"data-rgd-paint="[0-9]+""#)
                .map_err(|error| invalid(error.to_string()))?;
            html.split("<svg ")
                .skip(1)
                .map(|svg| {
                    let (body, _) = svg
                        .split_once("</svg>")
                        .ok_or_else(|| invalid("unclosed drawing"))?;
                    Ok(paint.replace_all(body, "").into_owned())
                })
                .collect()
        };
        let plain = drawings(&book)?;
        assert!(plain.iter().any(|svg| svg.contains("data-node=")));
        book.palette = Some(guide);
        assert_eq!(plain, drawings(&book)?);
        Ok(())
    }
    #[test]
    fn manual_wins_first_rule_wins_and_unmatched_targets_remain_explicit() {
        let book = fixture();
        let palette = book.palette.as_ref().unwrap();
        let compiled = compile_fixture(&book, palette);
        let frame = &compiled.views[0].frames[0];
        assert!(frame.reasons[0].starts_with("rule type "));
        assert!(frame.reasons[4].starts_with("manual overview:layer"));
        assert!(frame.reasons[5].starts_with("automatic vicinity=null"));
        let nearby = compiled.views[0]
            .frames
            .iter()
            .find(|f| {
                f.selection
                    == Some(Selection::Node {
                        id: "nearby".into(),
                    })
            })
            .unwrap();
        assert!(nearby.reasons[5].starts_with("rule vicinity "));
        let selected_edge = compiled.views[0]
            .frames
            .iter()
            .find(|f| {
                f.selection
                    == Some(Selection::Edge {
                        id: "state-owner".into(),
                    })
            })
            .unwrap();
        assert!(selected_edge.reasons[7].starts_with("rule selection "));
        assert!(frame.reasons[8].starts_with("rule relation "));
        assert_eq!(compiled.unmatched_manual.len(), 1);
        assert_eq!(compiled.unmatched_manual[0].id, "not-in-this-book");
        let mut changed = palette.clone();
        changed.rules.insert(
            0,
            Rule {
                id: "first".into(),
                label: "First matching rule".into(),
                target: Target::Node,
                when: Predicate::Eq {
                    field: "id".into(),
                    value: Scalar::String("type".into()),
                },
                paint: PaintSource::Slot { slot: 7 },
            },
        );
        let compiled = compile_fixture(&book, &changed);
        assert!(compiled.views[0].frames[0].reasons[0].starts_with("rule first "));
        changed.manual.push(ManualOverride {
            view: None,
            target: Target::Node,
            id: "layer".into(),
            paint: PaintSource::Slot { slot: 0 },
        });
        validate_palette(&changed).unwrap();
        let compiled = compile_fixture(&book, &changed);
        assert!(compiled.views[0].frames[0].reasons[4].contains("scope=overview"));
        changed.manual.insert(
            0,
            ManualOverride {
                view: Some("overview".into()),
                target: Target::Both,
                id: "layer".into(),
                paint: PaintSource::Slot { slot: 1 },
            },
        );
        changed.manual.insert(
            0,
            ManualOverride {
                view: None,
                target: Target::Both,
                id: "layer".into(),
                paint: PaintSource::Slot { slot: 2 },
            },
        );
        let compiled = compile_fixture(&book, &changed);
        assert!(compiled.views[0].frames[0].reasons[4].contains("specificity=3"));
        assert_eq!(
            compiled.unmatched_manual.len(),
            1,
            "matching but shadowed global overrides are not absent targets"
        );
        changed.manual.push(changed.manual.last().unwrap().clone());
        assert!(
            validate_palette(&changed).is_err(),
            "exact duplicate manual keys refuse"
        );
    }
    #[test]
    fn missing_metadata_is_not_a_value_and_not_is_boolean_negation() {
        let empty = Facts::new();
        for predicate in [
            Predicate::Eq {
                field: "state".into(),
                value: Scalar::String("missing".into()),
            },
            Predicate::In {
                field: "assignment".into(),
                values: vec![Scalar::String("team".into())],
            },
            Predicate::Compare {
                field: "custom.priority".into(),
                comparison: Comparison::Gte,
                value: 0,
            },
            Predicate::Exists {
                field: "state".into(),
            },
        ] {
            assert!(!matches(&predicate, &empty));
            assert!(matches(
                &Predicate::Not {
                    condition: Box::new(predicate)
                },
                &empty
            ));
        }
        let mut book = decode(
            include_bytes!("../../../../examples/diagrams/structured/kanban.json"),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        book.views[0].nodes[0].metadata.state = Some("contradiction".into());
        assert!(validate(&book, &Limits::bounded(), &NeverCancel).is_err());
    }
    #[test]
    fn every_selection_frame_is_complete_and_vicinity_uses_real_endpoints() {
        let mut book = fixture();
        book.palette = None;
        let mut palette = default_palette().clone();
        palette.by = Dimension::Selection;
        let compiled = compile_fixture(&book, &palette);
        let view = &compiled.views[0];
        assert_eq!(view.frames.len(), 1 + view.elements.len());
        assert!(view.frames[0].selection.is_none());
        let mut selections = BTreeSet::new();
        for frame in &view.frames {
            assert_eq!(frame.paints.len(), view.elements.len());
            assert_eq!(frame.reasons.len(), view.elements.len());
            assert!(frame.paints.iter().all(|i| *i < compiled.styles.len()));
            assert!(selections.insert(serde_json::to_string(&frame.selection).unwrap()));
        }
        let mut selected = base_facts(&book.views[0]).unwrap();
        selected_facts(
            &book.views[0],
            &mut selected,
            Some(&Selection::Edge {
                id: "state-owner".into(),
            }),
        );
        assert_eq!(selected[1]["vicinity"], vec![Scalar::Integer(0)]);
        assert_eq!(selected[2]["vicinity"], vec![Scalar::Integer(0)]);
        assert_eq!(selected[0]["vicinity"], vec![Scalar::Integer(1)]);
        assert_eq!(selected[7]["vicinity"], vec![Scalar::Integer(0)]);
        assert_eq!(selected[6]["vicinity"], vec![Scalar::Integer(1)]);
        let mut null = selected;
        selected_facts(&book.views[0], &mut null, None);
        assert!(null.iter().all(|f| !f.contains_key("vicinity")));
        let unique: BTreeSet<_> = compiled.styles.iter().collect();
        assert_eq!(
            unique.len(),
            compiled.styles.len(),
            "style pool is deduplicated"
        );
    }
    #[test]
    fn supplied_facts_and_category_colors_survive_author_order_changes() {
        let mut book = fixture();
        book.palette = None;
        let facts = base_facts(&book.views[0]).unwrap();
        assert_eq!(
            facts[0]["type"],
            vec![
                Scalar::String("component".into()),
                Scalar::String("input".into())
            ]
        );
        assert_eq!(
            facts[1]["state"],
            vec![Scalar::String("illustrative-wait".into())]
        );
        assert_eq!(
            facts[2]["assignment"],
            vec![Scalar::String("design-team".into())]
        );
        assert_eq!(
            facts[3]["cluster"],
            vec![Scalar::String("authoring".into())]
        );
        assert_eq!(
            facts[4]["layer"],
            vec![Scalar::String("presentation".into())]
        );
        assert_eq!(
            facts[3]["relation"],
            vec![
                Scalar::String("flow".into()),
                Scalar::String("reference".into())
            ]
        );
        let first = compile_fixture(&book, default_palette());
        book.views[0].nodes.reverse();
        book.views[0].edges.reverse();
        let reordered = compile_fixture(&book, default_palette());
        for (i, element) in first.views[0].elements.iter().enumerate() {
            let j = reordered.views[0]
                .elements
                .iter()
                .position(|e| e.kind == element.kind && e.id == element.id)
                .unwrap();
            assert_eq!(
                first.styles[first.views[0].frames[0].paints[i]],
                reordered.styles[reordered.views[0].frames[0].paints[j]]
            );
        }
    }
    #[test]
    fn zero_variation_preserves_literal_colors_and_rules_reject_code_fields() {
        let design = Design::Seeded {
            base: vec!["#385f86".into(), "#FF0000".into()],
            seed: "Δ Unicode seed".into(),
            amplitude: 0,
        };
        assert_eq!(derive(&design).unwrap(), vec![[56, 95, 134], [255, 0, 0]]);
        let mut palette = default_palette().clone();
        palette.design = Design::Literal {
            colors: vec!["#385f86".into()],
        };
        validate_palette(&palette).unwrap();
        assert!(serde_json::to_string(&palette).unwrap().contains("#385f86"));
        palette.rules.push(Rule {
            id: "no-code".into(),
            label: "Invalid field".into(),
            target: Target::Both,
            when: Predicate::Exists {
                field: "eval(console.log(1))".into(),
            },
            paint: PaintSource::Slot { slot: 0 },
        });
        assert!(validate_palette(&palette).is_err());
    }
    #[test]
    fn multi_hue_designs_fill_requested_slots_with_distinct_tones() {
        for scheme in [
            Harmony::Complementary,
            Harmony::SplitComplementary,
            Harmony::Triadic,
            Harmony::Tetradic,
        ] {
            let colors = derive(&Design::Harmony {
                base: "#5E447F".into(),
                scheme,
                count: 8,
                spread: 60,
            })
            .unwrap();
            let unique: BTreeSet<_> = colors.into_iter().collect();
            assert_eq!(
                unique.len(),
                8,
                "a requested eight-color palette must not repeat its two-to-four hue anchors"
            );
        }
    }
    #[test]
    fn multivalued_predicates_card_owner_and_topology_origins_are_real() {
        let mut book = decode(
            include_bytes!("../../../../examples/diagrams/structured/kanban.json"),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        book.views[0].nodes[0].metadata.assignments = vec!["design-team".into()];
        let facts = base_facts(&book.views[0]).unwrap();
        assert!(matches(
            &Predicate::In {
                field: "assignment".into(),
                values: vec![Scalar::String("Mina".into())]
            },
            &facts[0]
        ));
        assert!(matches(
            &Predicate::Eq {
                field: "assignment".into(),
                value: Scalar::String("design-team".into())
            },
            &facts[0]
        ));
        assert_eq!(facts[0]["state"], vec![Scalar::String("normal".into())]);
        let mut book = fixture();
        let facts = base_facts(&book.views[0]).unwrap();
        let numeric = Predicate::Compare {
            field: "custom.priority".into(),
            comparison: Comparison::Gt,
            value: 2,
        };
        assert!(matches(
            &Predicate::All {
                conditions: vec![
                    numeric,
                    Predicate::Exists {
                        field: "type".into()
                    }
                ]
            },
            &facts[0]
        ));
        assert_eq!(
            facts[0]["cluster"],
            vec![Scalar::String("component:assignment".into())]
        );
        assert_eq!(facts[3]["layer"], vec![Scalar::String("rank:3".into())]);
        assert_eq!(
            facts[0]["_cluster_origin"],
            vec![Scalar::String("computed undirected component".into())]
        );
        book.views[0].edges.push(
            serde_json::from_value(json!({"id":"cycle","from":"layer","to":"type"})).unwrap(),
        );
        let facts = base_facts(&book.views[0]).unwrap();
        for node in &facts[..4] {
            assert_eq!(node["layer"], vec![Scalar::String("rank:0".into())]);
        }
        book.views[0]
            .nodes
            .push(serde_json::from_value(json!({"id":"isolated","label":"Disconnected"})).unwrap());
        let mut facts = base_facts(&book.views[0]).unwrap();
        selected_facts(
            &book.views[0],
            &mut facts,
            Some(&Selection::Node { id: "type".into() }),
        );
        assert!(!facts[6].contains_key("vicinity"));
    }
    #[test]
    fn delta_relations_stay_paired_with_their_snapshot_endpoints() {
        let mut book = decode(
            include_bytes!("../../../../examples/diagrams/spatial/architecture-delta.json"),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        book.views[0].edges = vec![
            serde_json::from_value(json!({
                "id": "rewired",
                "before": {"from":"storefront","to":"api","relation":"flow"},
                "after": {"from":"queue","to":"worker","relation":"dependency"}
            }))
            .unwrap(),
        ];
        let facts = base_facts(&book.views[0]).unwrap();
        for (index, expected) in [
            (0, "flow"),
            (1, "flow"),
            (3, "dependency"),
            (4, "dependency"),
        ] {
            assert_eq!(
                facts[index]["relation"],
                vec![Scalar::String(expected.into())]
            );
        }
        assert!(!facts[2].contains_key("relation"));
        assert!(!facts[5].contains_key("relation"));
    }

    #[test]
    fn maximum_assignment_metadata_retains_complete_mapping_explanations() {
        let mut book = decode(
            include_bytes!("../../../../examples/diagrams/structured/kanban.json"),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        book.views[0].nodes[0].metadata.assignments = (0..16)
            .map(|i| format!("{i:x}{}", "\u{20000}".repeat(255)))
            .collect();
        validate_metadata(&book.views[0].nodes[0].metadata).unwrap();
        let mut palette = default_palette().clone();
        palette.by = Dimension::Assignment;
        let result = compile_fixture(&book, &palette);
        let reason = &result.views[0].frames[0].reasons[0];
        for assignment in &book.views[0].nodes[0].metadata.assignments {
            assert!(reason.contains(assignment));
        }
        assert!(
            reason.contains("Mina"),
            "the typed card owner must remain in the category"
        );
        assert!(reason.len() <= 32_768);
        let colors = serde_json::to_vec(&result).unwrap();
        let reparsed: serde_json::Value = serde_json::from_slice(&colors).unwrap();
        assert_eq!(reparsed["views"][0]["frames"][0]["reasons"][0], *reason);
    }

    #[test]
    fn bounded_rules_reject_depth_term_slot_and_exact_integer_overflow() {
        let mut palette = default_palette().clone();
        let mut predicate = Predicate::Exists { field: "id".into() };
        for _ in 0..4 {
            predicate = Predicate::Not {
                condition: Box::new(predicate),
            };
        }
        palette.rules.push(Rule {
            id: "bounded".into(),
            label: "Bounded rule".into(),
            target: Target::Both,
            when: predicate,
            paint: PaintSource::Slot { slot: 0 },
        });
        assert!(validate_palette(&palette).is_err());
        palette.rules[0].when = Predicate::Any {
            conditions: vec![Predicate::Exists { field: "id".into() }; 64],
        };
        assert!(validate_palette(&palette).is_err());
        palette.rules[0].when = Predicate::Exists { field: "id".into() };
        palette.rules[0].paint = PaintSource::Slot { slot: 16 };
        assert!(validate_palette(&palette).is_err());
        assert!(
            validate_metadata(&Metadata {
                attributes: BTreeMap::from([(
                    "count".into(),
                    Scalar::Integer(9_007_199_254_740_992)
                )]),
                ..Metadata::default()
            })
            .is_err()
        );
    }
}
