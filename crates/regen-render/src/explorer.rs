// SPDX-License-Identifier: Apache-2.0
//! Coverage explorer: a transformation graph, one per artifact,
//! with every element traced across the space between them.
//!
//! The browser component draws and highlights one closed model, the
//! `regen.coverage-scene/1` [`Scene`], and computes nothing about a run. The
//! loaders here fill it from records a measuring host computed and retained as
//! showcase artifacts: a `regen.element-trace/1` (layers of elements; steps with
//! links, bundles, ends, starts and rules) and a `regen.transformation-metrics/1`
//! record or `-set/1`. With a trace the scene holds one cell per listed element
//! and one per group or run of units that the trace totals but does not list;
//! with metrics alone it holds plain layers and one ribbon per rule that fired,
//! and nothing can be traced. Every count comes from a record; the one sum made
//! here is the count of a closed row that stands for several listed ends.
use super::icons;
use regen_core::{Error, NeverCancel, Result, contracts::Limits};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

mod evidence;

pub const FORMAT: &str = "regen.coverage-scene/1";
pub const SCHEMA_ID: &str = "urn:regen:coverage-scene:1";
pub const SCHEMA: &[u8] = include_bytes!("../contracts/coverage-scene.schema.json");
pub const COMPONENT_CSS: &str = include_str!("explorer/component.css");
pub const COMPONENT_JS: &str = include_str!("explorer/component.js");
/// The lineage's one way in. It stays hidden until the component has mounted,
/// so a page without script, and a printed page, never offer it.
pub const ENTRY: &str = "<button type=\"button\" data-rgx-entry hidden>Explore</button>";

/// The whole model: every artifact that takes part as a layer, every
/// transformation as a step with its rules and its links between cells.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub format: String,
    pub title: String,
    pub summary: String,
    /// Whether single elements can be followed. Without a trace they cannot:
    /// layers hold no cells and a link is a ribbon, one per rule that fired.
    pub tracing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<Listing>,
    pub layers: Vec<Layer>,
    pub steps: Vec<Step>,
    /// Metrics about the whole set of transformations.
    pub measures: Vec<Measure>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListingMode {
    Complete,
    Grouped,
    Sampled,
}
/// How the listed elements and links were chosen where the trace totals more than it lists.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub mode: ListingMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_stratum: Option<u64>,
    pub elements_listed: u64,
    pub elements_total: u64,
    pub links_listed: u64,
    pub links_total: u64,
}
/// Where a layer stands: on the main axis, beside it as a further input of a
/// step, or on a side branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Chain,
    Support,
    Branch,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Data,
    Document,
    Template,
    Evidence,
}
/// One artifact. `rank` counts along the main axis from the first source;
/// `lane` is 0 on the axis, negative above it and positive below.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    pub place: Place,
    pub rank: u32,
    pub lane: i32,
    /// What its elements are counted in, for example typed values.
    pub unit: String,
    /// Exact number of elements, whatever is listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub cells: Vec<Cell>,
}
/// How many elements a container holds and how many of them are listed as cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holds {
    pub total: u64,
    pub listed: u64,
}
/// Half-open UTF-8 byte range, where the trace records one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub start: u64,
    pub end: u64,
}
/// One listed element of an artifact, or `count` elements or units the trace
/// names only together. `within` names the cell that contains it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub id: String,
    pub label: String,
    /// Its type in the artifact's format, in a reader's words; may be empty.
    pub kind: String,
    pub count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<Holds>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Held,
    Refused,
    Failed,
    Unchecked,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reversible {
    Bytes,
    Values,
    None,
}
/// What a rule does with what it reads. A silent rule writes nothing itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Mapped,
    Excluded,
    Refused,
    Silent,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleBasis {
    Table,
    Run,
}
/// What became of the units on a link: carried; ended at the step (excluded to
/// unknown); or begun at it (generated, template, normalized).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Mapped,
    Excluded,
    Omitted,
    Refused,
    NotWritten,
    Consumed,
    Failed,
    Unknown,
    Generated,
    Template,
    Normalized,
}
impl State {
    fn begins(self) -> bool {
        matches!(self, Self::Generated | Self::Template | Self::Normalized)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Same {
    Value,
    Class,
    Address,
    Lexeme,
}
/// What a step measured: its universe, how many units of its source lie inside
/// it and how many outside. A unit outside is neither carried nor lost.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub universe: String,
    pub measured: u64,
    pub outside: u64,
    pub reason: String,
}
/// Exact totals of a step, from the complete records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Totals {
    pub links: u64,
    pub carried: u64,
    pub ended: u64,
    pub started: u64,
}
/// One transformation: its inputs, its target where it wrote one, what the
/// producer found, its rules and its links.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub label: String,
    pub from: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub outcome: Outcome,
    pub title: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reversible: Option<Reversible>,
    /// The count the showcase's own check states for this step, so scene and lineage never disagree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headline: Option<Headline>,
    /// The adapter or conversion whose rules applied.
    pub adapter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totals: Option<Totals>,
    pub rules: Vec<Rule>,
    pub links: Vec<Link>,
    pub measures: Vec<Measure>,
}
/// `value` of `of` units, as a check's measure states them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Headline {
    pub value: u64,
    pub of: u64,
    pub unit: String,
}
/// One rule of the adapter's table, or one this run supplied (a template
/// expression, with the cell where it is written). `count` is exact; a rule
/// the run did not exercise is present with 0.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub label: String,
    pub effect: Effect,
    pub basis: RuleBasis,
    pub when: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub general: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    pub count: u64,
}
/// `count` units between two cells. Without `to` they end at the step; without
/// `from` they begin at it. In a scene that cannot be traced a link names no
/// cell: it is the ribbon of its rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<usize>,
    pub state: State,
    pub count: u64,
    /// Why the units end or begin here, in the record's words; may be empty.
    pub reason: String,
    /// The trace identifies this end as units rather than elements of the measured source.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside_elements: bool,
    /// What the host found unchanged across a carried link.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub same: Vec<Same>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    Count,
    Share,
    Verdict,
    Grade,
}
/// What kind of statement a metric is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Observation,
    Table,
    Specification,
}
/// What a metric speaks about. It is never restated with a wider scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    Input,
    Set,
    Adapter,
    Format,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckedBy {
    Host,
    Comparator,
    Producer,
    Declared,
}
/// One entry of a metrics record, as recorded: a named value with its unit and,
/// for a share, its denominator; a verdict's state or a grade otherwise. It
/// always carries what kind of statement it is, what it speaks about and who
/// produced the number.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measure {
    pub id: String,
    pub question: String,
    pub form: Form,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<u64>,
    pub unit: String,
    /// A verdict's state or a grade, in the record's word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<String>,
    /// Why the metric stands as it does, in the record's words; an unsupported verdict always says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub basis: Basis,
    pub scope: Reach,
    pub checked_by: CheckedBy,
    /// Whether the producer named it among the step's headline metrics.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub headline: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<String>,
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
/// A count as the component writes it: digits in groups of three.
fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
fn state_word(state: State) -> &'static str {
    match state {
        State::Mapped => "Carried",
        State::Excluded => "Excluded",
        State::Omitted => "Omitted",
        State::Refused => "Refused",
        State::NotWritten => "Not written",
        State::Consumed => "Consumed",
        State::Failed => "Failed",
        State::Unknown => "Unknown",
        State::Generated => "Generated",
        State::Template => "From the template",
        State::Normalized => "Normalized",
    }
}
/// A metric's identifier in a reader's words, as the component words it.
fn titled(id: &str) -> String {
    let (family, rest) = id.split_once('.').unwrap_or((id, ""));
    let name = match family {
        "coverage" => "Coverage",
        "fidelity" => "Fidelity",
        "roundtrip" => "Round trip",
        "exercise" => "Rules exercised",
        "loss" => "Loss",
        "bytes" => "Bytes",
        "accounting" => "Accounting",
        "normalize" => "Normal form",
        "table" => "Rule table",
        "acceptance" => "Accepted",
        "refusal" => "Refusal",
        "agreement" => "Agreement",
        "spec" => "Specification",
        "size" => "Size",
        other => return format!("{}{}", other.replace('_', " "), tail(rest)),
    };
    format!("{name}{}", tail(rest))
}
fn tail(rest: &str) -> String {
    let words = rest.replace(['.', '_'], " ");
    if words.is_empty() || words == "rules" {
        String::new()
    } else {
        format!(": {words}")
    }
}
fn refuse(message: impl Into<String>) -> Error {
    Error::invalid("coverage_scene", message)
}
fn text(value: &str, maximum: usize) -> bool {
    !value.trim().is_empty() && loose(value, maximum)
}
fn loose(value: &str, maximum: usize) -> bool {
    value.chars().count() <= maximum && !value.chars().any(|c| c.is_control() && c != '\n')
}

impl Scene {
    /// The bounds and references the schema cannot state: unique identities,
    /// links that join cells of their step's layers, nesting without a cycle.
    pub fn validate(&self) -> Result<()> {
        if self.format != FORMAT
            || !text(&self.title, 200)
            || !loose(&self.summary, 600)
            || self.layers.is_empty()
            || self.layers.len() > 16
            || self.steps.len() > 16
        {
            return Err(refuse(
                "a scene needs its format, a title, 1–16 layers and at most 16 steps",
            ));
        }
        if self.listing.as_ref().is_some_and(|listing| {
            listing.elements_listed > listing.elements_total
                || listing.links_listed > listing.links_total
        }) {
            return Err(refuse("a listing lists no more than it totals"));
        }
        let mut layers = BTreeSet::new();
        let mut cells: BTreeMap<&str, &str> = BTreeMap::new();
        for layer in &self.layers {
            if !regen_core::valid_id(&layer.id)
                || !layers.insert(layer.id.as_str())
                || !text(&layer.label, 120)
                || !loose(&layer.unit, 40)
                || layer.rank > 31
                || layer.lane.unsigned_abs() > 15
                || layer.cells.len() > 8192
                || (!self.tracing && !layer.cells.is_empty())
            {
                return Err(refuse(
                    "a layer needs a unique identity, a label, a rank below 32, a lane within 15 and at most 8192 cells, and none where nothing is traced",
                ));
            }
            for (place, cell) in layer.cells.iter().enumerate() {
                if cell.id.is_empty()
                    || cell.id.len() > 200
                    || cell.id.chars().any(|c| c.is_control() || c.is_whitespace())
                    || cells.insert(cell.id.as_str(), layer.id.as_str()).is_some()
                    || !text(&cell.label, 200)
                    || !loose(&cell.kind, 80)
                    || cell.count == 0
                    || cell.holds.is_some_and(|holds| holds.listed > holds.total)
                    || cell
                        .address
                        .as_deref()
                        .is_some_and(|address| !loose(address, 400))
                    || cell.text.as_deref().is_some_and(|text| !loose(text, 200))
                {
                    return Err(refuse(
                        "a cell needs a scene-unique identity without spaces, a label, a count of at least 1 and no more listed than it holds",
                    ));
                }
                // A container is declared before what it contains, in the same layer.
                if cell.span.is_some_and(|span| {
                    span.start > span.end || layer.bytes.is_some_and(|size| span.end > size)
                }) {
                    return Err(refuse("an element span must lie within its artifact"));
                }
                if cell.within.as_deref().is_some_and(|outer| {
                    !layer.cells[..place].iter().any(|other| other.id == outer)
                }) {
                    return Err(refuse(
                        "a cell lies within a cell declared before it in the same layer",
                    ));
                }
            }
        }
        let mut steps = BTreeSet::new();
        for step in &self.steps {
            if !regen_core::valid_id(&step.id)
                || !steps.insert(step.id.as_str())
                || !text(&step.label, 80)
                || !text(&step.title, 120)
                || !loose(&step.summary, 600)
                || !loose(&step.adapter, 120)
                || step.from.is_empty()
                || step.from.len() > 8
                || step
                    .from
                    .iter()
                    .chain(&step.to)
                    .any(|end| !layers.contains(end.as_str()))
                || step.to.as_ref().is_some_and(|to| step.from.contains(to))
                || step
                    .headline
                    .as_ref()
                    .is_some_and(|count| count.value > count.of || !loose(&count.unit, 40))
                || step.rules.len() > 64
                || step.links.len() > 16384
                || step
                    .scope
                    .as_ref()
                    .is_some_and(|scope| !loose(&scope.universe, 40) || !loose(&scope.reason, 600))
            {
                return Err(refuse(
                    "a step needs a unique identity, a label, a title, declared layers that differ and at most 64 rules and 16384 links",
                ));
            }
            for rule in &step.rules {
                if !text(&rule.label, 200)
                    || !loose(&rule.when, 200)
                    || rule.code.as_deref().is_some_and(|code| !loose(code, 80))
                    || rule
                        .general
                        .as_deref()
                        .is_some_and(|general| !loose(general, 200))
                    || rule
                        .site
                        .as_deref()
                        .is_some_and(|site| !cells.contains_key(site))
                {
                    return Err(refuse(
                        "a rule needs a bounded label and condition, and a site that is a cell of the scene",
                    ));
                }
            }
            for link in &step.links {
                let own = |cell: &Option<String>| {
                    cell.as_deref().is_none_or(|cell| {
                        cells.get(cell).is_some_and(|layer| {
                            step.from.iter().chain(&step.to).any(|end| end == layer)
                        })
                    })
                };
                let ruled = match link.rule {
                    Some(rule) => step.rules.get(rule).is_some_and(|rule| {
                        (rule.effect == Effect::Mapped) == (link.state == State::Mapped)
                            || link.state.begins()
                    }),
                    None => link.state != State::Mapped || !self.tracing,
                };
                // Carried units leave one cell and arrive at another; units that end name where they were; units that begin name where they are.
                let joined = if !self.tracing {
                    link.from.is_none() && link.to.is_none() && link.rule.is_some()
                } else if link.state == State::Mapped {
                    link.from.is_some() && link.to.is_some()
                } else if link.state.begins() {
                    link.from.is_none() && link.to.is_some()
                } else {
                    link.from.is_some() && link.to.is_none()
                };
                if link.count == 0
                    || !ruled
                    || !joined
                    || (link.outside_elements && (link.from.is_none() || link.to.is_some()))
                    || !own(&link.from)
                    || !own(&link.to)
                    || (link.from.is_some() && link.from == link.to)
                    || !loose(&link.reason, 600)
                    || link.same.len() > 4
                {
                    return Err(refuse(
                        "a link joins cells of its step's layers under a rule of matching effect: carried from one to another, ended with a source alone, begun with a target alone",
                    ));
                }
            }
            Self::measures(&step.measures)?;
        }
        Self::measures(&self.measures)
    }
    fn measures(measures: &[Measure]) -> Result<()> {
        if measures.len() > 96 {
            return Err(refuse("at most 96 measures in one place"));
        }
        for measure in measures {
            let formed = match measure.form {
                Form::Share => {
                    measure.value.is_some()
                        && measure
                            .of
                            .is_some_and(|of| measure.value.is_some_and(|value| value <= of))
                }
                Form::Count => measure.value.is_some() && measure.of.is_none(),
                Form::Verdict | Form::Grade => measure.word.is_some(),
            };
            if !text(&measure.id, 80)
                || !loose(&measure.question, 40)
                || !loose(&measure.unit, 80)
                || !formed
                || measure.word.as_deref().is_some_and(|word| !text(word, 40))
                || measure
                    .reason
                    .as_deref()
                    .is_some_and(|reason| !text(reason, 600))
                || measure.parts.len() > 64
                || measure.parts.iter().any(|part| {
                    !text(&part.key, 280)
                        || part.word.as_deref().is_some_and(|word| !text(word, 40))
                })
            {
                return Err(refuse(
                    "a measure needs an identity and what its form requires: a share its value and denominator, a count its value, a verdict or grade its word",
                ));
            }
        }
        Ok(())
    }
    /// What the explorer alone knows, as static content for a page without script and for print: the record's
    /// totals with its listing statement, the paths of a bounded number of listed source elements, and every
    /// metric with its basis, scope and who checked it. Words and numbers are the ones the scene shows.
    pub fn tables(&self) -> String {
        const PATHS: usize = 48;
        // Totals and the listing statement stand first; the long tables are closed disclosures, each in a frame that scrolls sideways.
        let mut out =
            String::from("<section class=\"rgx-tables\" data-rgx-tables><h3>Coverage records</h3>");
        let layer_of = |cell: &str| {
            self.layers
                .iter()
                .find(|layer| layer.cells.iter().any(|known| known.id == cell))
        };
        let cell_of = |cell: &str| {
            self.layers
                .iter()
                .flat_map(|layer| &layer.cells)
                .find(|known| known.id == cell)
        };
        if let Some(listing) = self
            .listing
            .as_ref()
            .filter(|listing| listing.mode != ListingMode::Complete)
        {
            out.push_str(&format!("<p>{} {} of {} elements and {} of {} links are listed one by one; the rest stand in their groups with exact counts.</p>",
                match (listing.mode, listing.per_stratum) { (ListingMode::Sampled, Some(each)) => format!("Sampled listing: the first {} elements of each rule and end state in a group, in document order.", grouped(each)), (ListingMode::Sampled, None) => "Sampled listing.".to_owned(), _ => "Grouped listing.".to_owned() },
                grouped(listing.elements_listed), grouped(listing.elements_total), grouped(listing.links_listed), grouped(listing.links_total)));
        }
        if !self.tracing {
            out.push_str("<p>This producer supplied counts per rule, not element links; single elements cannot be followed.</p>");
        }
        if self.steps.iter().any(|step| step.totals.is_some()) {
            out.push_str("<div class=\"rgx-wide\" tabindex=\"0\" role=\"group\" aria-label=\"Totals of each transformation\"><table class=\"rgs-parts\"><caption>Totals of each transformation, from the complete records</caption><thead><tr><th scope=\"col\">Transformation</th><th scope=\"col\">Checked</th><th scope=\"col\">Measured</th><th scope=\"col\">Carried</th><th scope=\"col\">Ended</th><th scope=\"col\">Begun</th><th scope=\"col\">Outside the measure</th></tr></thead><tbody>");
            for step in &self.steps {
                if let (Some(totals), Some(scope)) = (&step.totals, &step.scope) {
                    let _ = write!(
                        out,
                        "<tr><td>{}</td><td>{}</td><td>{} {}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                        esc(&step.label),
                        step.headline.as_ref().map_or_else(
                            || "–".to_owned(),
                            |count| format!(
                                "{} of {} {}",
                                grouped(count.value),
                                grouped(count.of),
                                esc(&count.unit)
                            )
                        ),
                        grouped(scope.measured),
                        esc(&scope.universe),
                        grouped(totals.carried),
                        grouped(totals.ended),
                        grouped(totals.started),
                        grouped(scope.outside)
                    );
                }
            }
            out.push_str("</tbody></table></div>");
        }
        // Paths: every hop of the first listed elements of each first source, in document order.
        let sources: Vec<&Cell> = self
            .layers
            .iter()
            .filter(|layer| layer.rank == 0 && layer.place != Place::Support)
            .flat_map(|layer| &layer.cells)
            .filter(|cell| {
                cell.address.is_some()
                    || (cell.within.is_none() && cell.holds.is_some() && cell.count == 1)
            })
            .collect();
        if self.tracing && !sources.is_empty() {
            out.push_str(&format!("<details><summary>Paths of {} listed source elements, hop by hop</summary><div class=\"rgx-wide\" tabindex=\"0\" role=\"group\" aria-label=\"Paths\"><table class=\"rgs-parts\"><thead><tr><th scope=\"col\">Artifact</th><th scope=\"col\">Address</th><th scope=\"col\">Rule</th><th scope=\"col\">Outcome</th></tr></thead><tbody>",
                if sources.len() > PATHS { format!("the first {PATHS} of {}", grouped(sources.len() as u64)) } else { format!("the {}", grouped(sources.len() as u64)) }));
            for source in sources.iter().take(PATHS) {
                let (mut queue, mut seen) = (
                    vec![source.id.as_str()],
                    BTreeSet::from([source.id.as_str()]),
                );
                while let Some(at) = queue.pop() {
                    let (Some(layer), Some(cell)) = (layer_of(at), cell_of(at)) else {
                        continue;
                    };
                    let place = format!(
                        "<td>{}</td><td>{}{}{}</td>",
                        esc(&layer.label),
                        esc(cell
                            .address
                            .as_deref()
                            .filter(|address| !address.is_empty())
                            .unwrap_or(&cell.label)),
                        if cell.kind.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", esc(&cell.kind))
                        },
                        cell.span.map_or_else(String::new, |s| format!(
                            " (bytes {}..{})",
                            s.start, s.end
                        ))
                    );
                    let mut left = false;
                    for step in &self.steps {
                        for link in step
                            .links
                            .iter()
                            .filter(|link| link.from.as_deref() == Some(at))
                        {
                            left = true;
                            let rule = link
                                .rule
                                .and_then(|rule| step.rules.get(rule))
                                .map_or_else(|| "–".to_owned(), |rule| esc(&rule.label));
                            let outcome = match link
                                .to
                                .as_deref()
                                .and_then(|to| Some((layer_of(to)?, cell_of(to)?)))
                            {
                                Some((target, arrived)) => {
                                    if seen.insert(arrived.id.as_str()) && seen.len() < 64 {
                                        queue.push(arrived.id.as_str());
                                    }
                                    format!(
                                        "Carried by {} to {}: {}",
                                        esc(&step.label),
                                        esc(&target.label),
                                        esc(arrived
                                            .address
                                            .as_deref()
                                            .filter(|address| !address.is_empty())
                                            .unwrap_or(&arrived.label))
                                    )
                                }
                                None => format!(
                                    "{} at {}{}",
                                    state_word(link.state),
                                    esc(&step.label),
                                    if link.reason.is_empty() {
                                        String::new()
                                    } else {
                                        format!(": {}", esc(&link.reason))
                                    }
                                ),
                            };
                            out.push_str(&format!(
                                "<tr>{place}<td>{rule}</td><td>{outcome}</td></tr>"
                            ));
                        }
                    }
                    // An element a reading step does not measure is outside it: neither carried nor lost.
                    if !left {
                        for step in self.steps.iter().filter(|step| {
                            step.from.first() == Some(&layer.id)
                                && step.scope.as_ref().is_some_and(|scope| scope.outside > 0)
                        }) {
                            let _ = write!(
                                out,
                                "<tr>{place}<td>–</td><td>Outside what {} measures: neither carried nor lost</td></tr>",
                                esc(&step.label)
                            );
                        }
                    }
                }
            }
            out.push_str("</tbody></table></div></details>");
        }
        if self.has_measures() {
            evidence::key(&mut out);
        }
        let mut metrics = |caption: String, measures: &[Measure]| {
            if measures.is_empty() {
                return;
            }
            let _ = write!(
                out,
                "<details><summary>{caption} ({})</summary><div class=\"rgx-wide rgx-metrics\" tabindex=\"0\" role=\"group\" aria-label=\"{caption}\"><table class=\"rgs-parts\"><thead><tr><th scope=\"col\">Metric</th><th scope=\"col\">Value</th><th scope=\"col\">Evidence</th></tr></thead><tbody>",
                grouped(measures.len() as u64)
            );
            for measure in measures {
                let value = match measure.form {
                    Form::Share => format!(
                        "{} of {} {}",
                        grouped(measure.value.unwrap_or(0)),
                        grouped(measure.of.unwrap_or(0)),
                        esc(&measure.unit)
                    ),
                    Form::Count => format!(
                        "{} {}",
                        grouped(measure.value.unwrap_or(0)),
                        esc(&measure.unit)
                    ),
                    Form::Verdict | Form::Grade => {
                        esc(&measure.word.as_deref().unwrap_or("").replace('_', " "))
                    }
                };
                let _ = write!(
                    out,
                    "<tr><td>{} <code>{}</code></td><td>{}",
                    esc(&titled(&measure.id)),
                    esc(&measure.id),
                    value.trim()
                );
                if let Some(reason) = &measure.reason {
                    let _ = write!(out, ". {}", esc(reason));
                }
                out.push_str("</td><td>");
                evidence::row(&mut out, measure);
                out.push_str("</td></tr>");
            }
            out.push_str("</tbody></table></div></details>");
        };
        for step in &self.steps {
            metrics(format!("Metrics of {}", esc(&step.label)), &step.measures);
        }
        metrics(
            "Metrics of the set of transformations".to_owned(),
            &self.measures,
        );
        out.push_str("</section>");
        out
    }
    fn has_measures(&self) -> bool {
        !self.measures.is_empty() || self.steps.iter().any(|step| !step.measures.is_empty())
    }
    /// The scene with, on each step whose identity a check's view bears, the count that check states on the page.
    pub fn with_headlines(mut self, counts: &[(String, Headline)]) -> Self {
        for step in &mut self.steps {
            if let Some((_, count)) = counts.iter().find(|(view, _)| *view == step.id) {
                step.headline = Some(count.clone());
            }
        }
        self
    }
    /// The scene as one inert data block for a page, with the icons the component draws:
    /// `<`, `>` and `&` never appear raw in the data.
    pub fn embedded(&self) -> Result<String> {
        self.validate()?;
        let json = serde_json::to_string(self).map_err(|error| refuse(error.to_string()))?;
        let mut out = String::with_capacity(json.len() + 64);
        out.push_str("<script type=\"application/json\" data-rgx-scene>");
        for c in json.chars() {
            match c {
                '<' => out.push_str("\\u003c"),
                '>' => out.push_str("\\u003e"),
                '&' => out.push_str("\\u0026"),
                '\u{2028}' => out.push_str("\\u2028"),
                '\u{2029}' => out.push_str("\\u2029"),
                c => out.push(c),
            }
        }
        out.push_str("</script><template data-rgx-icons>");
        // The marks the component draws, as native geometry: outcomes, reversibility and artifact kinds.
        for (key, icon) in [
            ("held", icons::CHECKMARK),
            ("refused", icons::ERROR_OUTLINE),
            ("failed", icons::CLOSE),
            ("unchecked", icons::CIRCLE_DASH),
            ("bytes", icons::ARROWS_HORIZONTAL),
            ("values", icons::UNDO),
            ("none", icons::ARROW_RIGHT),
            ("data", icons::DATA_BASE),
            ("document", icons::DOCUMENT),
            ("template", icons::TEMPLATE),
            ("evidence", icons::LIST_CHECKED),
        ] {
            out.push_str(&icon.svg("rgs-icon", &format!(" data-rgx-icon=\"{key}\""), 16));
        }
        if self.has_measures() {
            evidence::key(&mut out);
        }
        out.push_str("</template>");
        Ok(out)
    }
}

// What the loaders read of the two records. Their contracts are closed and are validated where the
// records are produced; here members this component does not draw are ignored, and every reference
// is checked before it is followed.
#[derive(Deserialize)]
struct Trace {
    title: String,
    #[serde(default)]
    summary: String,
    layers: Vec<TraceLayer>,
    steps: Vec<TraceStep>,
    listing: Listing,
}
#[derive(Deserialize)]
struct TraceLayer {
    id: String,
    label: String,
    role: String,
    rank: u32,
    #[serde(default)]
    lane: i32,
    artifact: TraceArtifact,
    unit: String,
    totals: TraceCount,
    #[serde(default)]
    groups: Vec<TraceGroup>,
    #[serde(default)]
    elements: Vec<TraceElement>,
}
#[derive(Deserialize)]
struct TraceArtifact {
    media_type: String,
    bytes: u64,
    #[serde(default)]
    sha256: String,
}
#[derive(Deserialize)]
struct TraceCount {
    elements: u64,
}
#[derive(Deserialize)]
struct TraceGroup {
    label: String,
    #[serde(default)]
    parent: Option<usize>,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    element: Option<usize>,
    elements: u64,
    listed: u64,
}
#[derive(Deserialize)]
struct TraceElement {
    #[serde(default)]
    span: Option<Span>,
    address: String,
    kind: String,
    label: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    group: Option<usize>,
}
#[derive(Deserialize)]
struct TraceStep {
    id: String,
    label: String,
    disposition: String,
    sources: Vec<String>,
    #[serde(default)]
    target: Option<String>,
    adapter: String,
    scope: TraceScope,
    rules: Vec<TraceRule>,
    #[serde(default)]
    links: Vec<TraceLink>,
    #[serde(default)]
    bundles: Vec<TraceBundle>,
    #[serde(default)]
    ends: Vec<TraceTerminal>,
    #[serde(default)]
    starts: Vec<TraceTerminal>,
    totals: Totals,
}
#[derive(Deserialize)]
struct TraceScope {
    universe: String,
    measured: u64,
    outside: u64,
    #[serde(default)]
    reason: String,
}
#[derive(Deserialize)]
struct TraceRule {
    label: String,
    effect: Effect,
    basis: RuleBasis,
    #[serde(default)]
    when: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    general: Option<String>,
    #[serde(default)]
    site: Option<TraceSite>,
    count: u64,
}
#[derive(Deserialize)]
struct TraceSite {
    layer: String,
    element: usize,
}
#[derive(Deserialize)]
struct TraceLink {
    #[serde(default)]
    source: usize,
    from: usize,
    to: usize,
    rule: usize,
    #[serde(default)]
    same: Vec<Same>,
}
#[derive(Deserialize)]
struct TraceBundle {
    #[serde(default)]
    source: usize,
    from_group: usize,
    to_group: usize,
    rule: usize,
    count: u64,
}
#[derive(Deserialize)]
struct TraceTerminal {
    #[serde(default)]
    source: usize,
    #[serde(default)]
    element: Option<usize>,
    #[serde(default)]
    group: Option<usize>,
    #[serde(default)]
    units: Option<TraceUnits>,
    state: State,
    #[serde(default)]
    rule: Option<usize>,
    count: u64,
    #[serde(default)]
    reason: String,
}
#[derive(Deserialize)]
struct TraceUnits {
    universe: String,
    label: String,
}
#[derive(Deserialize)]
struct Tagged {
    format: String,
}
#[derive(Deserialize)]
struct MetricsSet {
    #[serde(default)]
    title: String,
    #[serde(default)]
    members: Vec<MetricsMember>,
    #[serde(default)]
    records: Vec<MetricsRecord>,
    #[serde(default)]
    metrics: Vec<Metric>,
}
#[derive(Deserialize)]
struct MetricsMember {
    id: String,
    #[serde(default)]
    headline: Vec<MetricName>,
}
#[derive(Deserialize)]
struct MetricName {
    id: String,
}
#[derive(Deserialize)]
struct MetricsRecord {
    id: String,
    label: String,
    disposition: String,
    #[serde(default)]
    conversion: Option<String>,
    inputs: Vec<MetricsArtifact>,
    #[serde(default)]
    output: Option<MetricsArtifact>,
    metrics: Vec<Metric>,
    #[serde(default)]
    rules: Vec<MetricsRule>,
}
#[derive(Deserialize)]
struct MetricsArtifact {
    id: String,
    #[serde(default)]
    label: Option<String>,
    role: String,
    media_type: String,
    bytes: u64,
}
#[derive(Deserialize)]
struct MetricsRule {
    label: String,
    effect: Effect,
    #[serde(default)]
    when: Option<String>,
    #[serde(default)]
    code: Option<String>,
    fired: u64,
}
#[derive(Deserialize)]
struct Metric {
    id: String,
    question: String,
    form: Form,
    #[serde(default)]
    value: Option<u64>,
    #[serde(default)]
    of: Option<u64>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    grade: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    basis: Basis,
    scope: Reach,
    checked_by: CheckedBy,
    #[serde(default)]
    parts: Vec<MetricPart>,
}
#[derive(Deserialize)]
struct MetricPart {
    key: String,
    #[serde(default)]
    value: Option<u64>,
    #[serde(default)]
    of: Option<u64>,
    #[serde(default)]
    state: Option<String>,
}

/// What the showcase's own check says about the transformation whose view bears a step's identity.
#[derive(Clone, Debug)]
pub struct Check {
    pub view: String,
    pub outcome: Outcome,
    pub title: String,
    pub summary: String,
    pub reversible: Option<Reversible>,
}

fn kind_of(media: &str) -> Option<Kind> {
    let essence = media
        .split(';')
        .next()
        .unwrap_or(media)
        .trim()
        .to_ascii_lowercase();
    if essence == "text/x-tera" || essence.contains("template") {
        Some(Kind::Template)
    } else if matches!(
        essence.as_str(),
        "application/json"
            | "application/toml"
            | "application/yaml"
            | "text/yaml"
            | "text/csv"
            | "application/xml"
            | "text/xml"
    ) || essence.ends_with("+json")
        || essence.ends_with("+xml")
    {
        Some(Kind::Data)
    } else if matches!(
        essence.as_str(),
        "text/html" | "text/markdown" | "text/plain" | "application/pdf"
    ) {
        Some(Kind::Document)
    } else {
        None
    }
}
fn words(universe: &str) -> String {
    universe.replace('_', " ")
}
fn measure(metric: &Metric, headline: bool) -> Measure {
    Measure {
        id: metric.id.clone(),
        question: metric.question.clone(),
        form: metric.form,
        value: metric.value,
        of: metric.of,
        unit: metric.unit.clone().unwrap_or_default(),
        word: metric.state.clone().or_else(|| metric.grade.clone()),
        reason: metric.reason.clone(),
        basis: metric.basis,
        scope: metric.scope,
        checked_by: metric.checked_by,
        headline,
        parts: metric
            .parts
            .iter()
            .map(|part| Part {
                key: part.key.clone(),
                value: part.value,
                of: part.of,
                word: part.state.clone(),
            })
            .collect(),
    }
}
/// A step as far as a record names it: its check where the showcase holds one, else its disposition.
fn step(
    id: &str,
    label: &str,
    disposition: &str,
    adapter: &str,
    checks: &[Check],
    record: Option<(&MetricsRecord, &[String])>,
) -> Step {
    let check = checks.iter().find(|check| check.view == id);
    Step {
        id: id.to_owned(),
        label: label.to_owned(),
        from: Vec::new(),
        to: None,
        outcome: check.map_or(
            if disposition == "unsupported" {
                Outcome::Refused
            } else {
                Outcome::Unchecked
            },
            |check| check.outcome,
        ),
        title: check.map_or_else(|| label.to_owned(), |check| check.title.clone()),
        summary: check.map_or_else(String::new, |check| check.summary.clone()),
        reversible: check.and_then(|check| check.reversible),
        headline: None,
        adapter: adapter.to_owned(),
        scope: None,
        totals: None,
        rules: Vec::new(),
        links: Vec::new(),
        measures: record.map_or_else(Vec::new, |(record, headline)| {
            record
                .metrics
                .iter()
                .map(|metric| measure(metric, headline.contains(&metric.id)))
                .collect()
        }),
    }
}
/// Further inputs stand above the axis: level with their step's source where that place is free, else just before it.
fn above(taken: &mut BTreeSet<(u32, i32)>, rank: u32) -> (u32, i32) {
    let spot = (1..16)
        .flat_map(|lane| {
            (rank.saturating_sub(2)..=rank)
                .rev()
                .map(move |rank| (rank, -lane))
        })
        .find(|spot| !taken.contains(spot))
        .unwrap_or((rank, -15));
    taken.insert(spot);
    spot
}

/// The scene of the records a showcase names under `explore`: a trace with or
/// without metrics, or metrics alone. `None` where it names neither.
/// Each record admits up to 4 MiB, 64 levels of nesting and 1,000,000 JSON values.
pub fn from_records(
    trace: Option<&[u8]>,
    metrics: Option<&[u8]>,
    checks: &[Check],
) -> Result<Option<Scene>> {
    from_records_with_html(trace, metrics, checks, &BTreeMap::new())
}

// The trace has room for 48 characters. When the showcase also retains the
// matching HTML, show complete short blocks using their recorded byte ranges.
fn block_text<'a>(element: &TraceElement, html: Option<&'a str>) -> Option<&'a str> {
    let prefix = element.text.as_deref()?.strip_suffix('…')?;
    let span = element.span?;
    let block = html?.get(usize::try_from(span.start).ok()?..usize::try_from(span.end).ok()?)?;
    (block.len() <= 800 && block.starts_with(prefix) && loose(block, 200)).then_some(block)
}

pub(super) fn from_records_with_html(
    trace: Option<&[u8]>,
    metrics: Option<&[u8]>,
    checks: &[Check],
    html: &BTreeMap<&str, &str>,
) -> Result<Option<Scene>> {
    // Check both records, including fields serde will skip, before allocating either model.
    let mut limits = Limits::bounded();
    limits.input_resource_bytes = super::diagram::transformation::input_maximum(&limits);
    for bytes in [trace, metrics].into_iter().flatten() {
        regen_formats::json::check(bytes, &limits, &NeverCancel)?;
    }
    let bad = |error: serde_json::Error| refuse(error.to_string());
    let (mut title, mut records, mut headlines, mut whole) =
        (String::new(), Vec::new(), BTreeMap::new(), Vec::new());
    if let Some(bytes) = metrics {
        match serde_json::from_slice::<Tagged>(bytes)
            .map_err(bad)?
            .format
            .as_str()
        {
            // The set as 2.0 wrote it and as 2.1 delivers it: the same members, the run's metadata left out.
            "regen.transformation-metrics-set/1" | "regen.transformation-metrics-set/2" => {
                let set: MetricsSet = serde_json::from_slice(bytes).map_err(bad)?;
                headlines = set
                    .members
                    .into_iter()
                    .map(|member| {
                        (
                            member.id,
                            member
                                .headline
                                .into_iter()
                                .map(|metric| metric.id)
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect();
                (title, records, whole) = (
                    set.title,
                    set.records,
                    set.metrics
                        .iter()
                        .map(|metric| measure(metric, false))
                        .collect(),
                );
            }
            "regen.transformation-metrics/1" | "regen.transformation-metrics/2" => {
                records.push(serde_json::from_slice::<MetricsRecord>(bytes).map_err(bad)?)
            }
            _ => {
                return Err(refuse(
                    "explore names metrics that are neither a regen.transformation-metrics record (/1 or /2) nor a set",
                ));
            }
        }
    }
    let record = |id: &str| {
        records
            .iter()
            .find(|record| record.id == id)
            .map(|record| (record, headlines.get(id).map_or(&[][..], Vec::as_slice)))
    };
    let Some(trace) = trace else {
        if metrics.is_none() {
            return Ok(None);
        }
        // Metrics alone: plain layers in the order the records name them, and one ribbon per rule that fired.
        let (mut layers, mut taken, mut steps, mut branch) = (
            Vec::<Layer>::new(),
            BTreeSet::<(u32, i32)>::new(),
            Vec::<Step>::new(),
            0i32,
        );
        for record in &records {
            let source = record
                .inputs
                .iter()
                .find(|input| input.role == "source")
                .or(record.inputs.first())
                .ok_or_else(|| refuse("a metrics record names no input"))?;
            let put = |artifact: &MetricsArtifact,
                       place: Place,
                       rank: u32,
                       lane: i32,
                       layers: &mut Vec<Layer>| {
                layers.push(Layer {
                    id: artifact.id.clone(),
                    label: artifact
                        .label
                        .clone()
                        .unwrap_or_else(|| artifact.id.clone()),
                    kind: kind_of(&artifact.media_type),
                    place,
                    rank,
                    lane,
                    unit: String::new(),
                    total: None,
                    bytes: Some(artifact.bytes),
                    cells: Vec::new(),
                })
            };
            let spot = |layers: &[Layer], id: &str| {
                layers
                    .iter()
                    .find(|layer| layer.id == id)
                    .map(|layer| (layer.rank, layer.lane))
            };
            let (rank, lane) = match spot(&layers, &source.id) {
                Some(spot) => spot,
                None => {
                    let lane = if layers.is_empty() {
                        0
                    } else {
                        branch += 1;
                        branch
                    };
                    taken.insert((0, lane));
                    put(
                        source,
                        if lane == 0 {
                            Place::Chain
                        } else {
                            Place::Branch
                        },
                        0,
                        lane,
                        &mut layers,
                    );
                    (0, lane)
                }
            };
            let mut next = step(
                &record.id,
                &record.label,
                &record.disposition,
                record.conversion.as_deref().unwrap_or(""),
                checks,
                Some((
                    record,
                    headlines.get(&record.id).map_or(&[][..], Vec::as_slice),
                )),
            );
            next.from.push(source.id.clone());
            for input in record.inputs.iter().filter(|input| input.id != source.id) {
                if spot(&layers, &input.id).is_none() {
                    let (rank, lane) = above(&mut taken, rank);
                    put(input, Place::Support, rank, lane, &mut layers);
                }
                next.from.push(input.id.clone());
            }
            if let Some(output) = &record.output {
                if spot(&layers, &output.id).is_none() {
                    let lane = (lane..16)
                        .find(|&lane| !taken.contains(&(rank + 1, lane)))
                        .unwrap_or(15);
                    if lane > branch && lane != 0 {
                        branch = lane;
                    }
                    taken.insert((rank + 1, lane));
                    put(
                        output,
                        if lane == 0 {
                            Place::Chain
                        } else {
                            Place::Branch
                        },
                        rank + 1,
                        lane,
                        &mut layers,
                    );
                }
                next.to = Some(output.id.clone());
            }
            for (index, rule) in record.rules.iter().enumerate() {
                next.rules.push(Rule {
                    label: rule.label.clone(),
                    effect: rule.effect,
                    basis: RuleBasis::Table,
                    when: rule.when.clone().unwrap_or_default(),
                    code: rule.code.clone(),
                    general: None,
                    site: None,
                    count: rule.fired,
                });
                let state = match rule.effect {
                    Effect::Mapped => State::Mapped,
                    Effect::Excluded => State::Excluded,
                    Effect::Refused => State::Refused,
                    Effect::Silent => continue,
                };
                if rule.fired > 0 {
                    next.links.push(Link {
                        from: None,
                        to: None,
                        rule: Some(index),
                        state,
                        count: rule.fired,
                        reason: String::new(),
                        outside_elements: false,
                        same: Vec::new(),
                    });
                }
            }
            steps.push(next);
        }
        let scene = Scene {
            format: FORMAT.to_owned(),
            title: if title.is_empty() {
                "Coverage".to_owned()
            } else {
                title
            },
            summary: String::new(),
            tracing: false,
            listing: None,
            layers,
            steps,
            measures: whole,
        };
        scene.validate()?;
        return Ok(Some(scene));
    };
    let trace: Trace = serde_json::from_slice(trace).map_err(bad)?;
    let mut taken: BTreeSet<(u32, i32)> = trace
        .layers
        .iter()
        .filter(|layer| layer.role != "side_input")
        .map(|layer| (layer.rank, layer.lane))
        .collect();
    let cell = |layer: &TraceLayer, element: usize| {
        if element < layer.elements.len() {
            Ok(format!("{}/{element}", layer.id))
        } else {
            Err(refuse(
                "a reference names an element its layer does not list",
            ))
        }
    };
    // A group stands for itself where no element is its container.
    let whole_of = |layer: &TraceLayer, group: usize| match layer.groups.get(group) {
        Some(found) => match found.element {
            Some(element) => cell(layer, element),
            None => Ok(format!("{}/g{group}", layer.id)),
        },
        None => Err(refuse("a reference names a group its layer does not hold")),
    };
    let mut layers = Vec::with_capacity(trace.layers.len());
    for layer in &trace.layers {
        let document = html.get(layer.artifact.sha256.as_str()).copied();
        let (place, rank, lane) = if layer.role == "side_input" {
            let (rank, lane) = above(&mut taken, layer.rank);
            (Place::Support, rank, lane)
        } else {
            (
                if layer.lane == 0 {
                    Place::Chain
                } else {
                    Place::Branch
                },
                layer.rank,
                layer.lane,
            )
        };
        let mut cells: Vec<Cell> = Vec::with_capacity(layer.elements.len() + layer.groups.len());
        let mut made = vec![false; layer.groups.len()];
        let mut ensure = |cells: &mut Vec<Cell>, group: usize| -> Result<()> {
            // The groups above a group come first, outermost first.
            let mut chain = Vec::new();
            let mut at = Some(group);
            while let Some(index) = at {
                let Some(found) = layer.groups.get(index) else {
                    return Err(refuse(
                        "an element or group names a group its layer does not hold",
                    ));
                };
                if chain.len() > layer.groups.len() {
                    return Err(refuse("groups nest in a cycle"));
                }
                chain.push(index);
                at = found.parent;
            }
            for &index in chain.iter().rev() {
                let found = &layer.groups[index];
                if found.element.is_some() || made[index] {
                    continue;
                }
                if found.elements == 0 {
                    return Err(refuse(
                        "a group without a container element holds at least one element",
                    ));
                }
                made[index] = true;
                cells.push(Cell {
                    id: format!("{}/g{index}", layer.id),
                    label: found.label.clone(),
                    kind: found.kind.clone(),
                    count: found.elements,
                    address: None,
                    text: None,
                    span: None,
                    within: match found.parent {
                        Some(parent) => Some(whole_of(layer, parent)?),
                        None => None,
                    },
                    holds: Some(Holds {
                        total: found.elements,
                        listed: found.listed,
                    }),
                });
            }
            Ok(())
        };
        for (index, element) in layer.elements.iter().enumerate() {
            if let Some(group) = element.group {
                ensure(&mut cells, group)?;
            }
            cells.push(Cell {
                id: format!("{}/{index}", layer.id),
                label: element.label.clone(),
                kind: element.kind.clone(),
                count: 1,
                address: Some(element.address.clone()).filter(|address| !address.is_empty()),
                text: block_text(element, document)
                    .or(element.text.as_deref())
                    .map(str::to_owned),
                span: element.span,
                within: match element.group {
                    Some(group) => Some(whole_of(layer, group)?),
                    None => None,
                },
                holds: layer
                    .groups
                    .iter()
                    .find(|group| group.element == Some(index))
                    .map(|group| Holds {
                        total: group.elements,
                        listed: group.listed,
                    }),
            });
        }
        for group in 0..layer.groups.len() {
            ensure(&mut cells, group)?;
        }
        layers.push(Layer {
            id: layer.id.clone(),
            label: layer.label.clone(),
            kind: kind_of(&layer.artifact.media_type),
            place,
            rank,
            lane,
            unit: layer.unit.clone(),
            total: Some(layer.totals.elements),
            bytes: Some(layer.artifact.bytes),
            cells,
        });
    }
    let at = |id: &str| {
        trace
            .layers
            .iter()
            .position(|layer| layer.id == id)
            .ok_or_else(|| refuse("a step names a layer the trace does not hold"))
    };
    let mut steps = Vec::with_capacity(trace.steps.len());
    for entry in &trace.steps {
        let mut next = step(
            &entry.id,
            &entry.label,
            &entry.disposition,
            &entry.adapter,
            checks,
            record(&entry.id),
        );
        let sources = entry
            .sources
            .iter()
            .map(|id| at(id))
            .collect::<Result<Vec<_>>>()?;
        let target = match &entry.target {
            Some(id) => Some(at(id)?),
            None => None,
        };
        let source = |index: usize| {
            sources
                .get(index)
                .copied()
                .ok_or_else(|| refuse("a link names a source its step does not read"))
        };
        (next.from, next.to) = (entry.sources.clone(), entry.target.clone());
        next.scope = Some(Scope {
            universe: words(&entry.scope.universe),
            measured: entry.scope.measured,
            outside: entry.scope.outside,
            reason: entry.scope.reason.clone(),
        });
        next.totals = Some(entry.totals);
        for rule in &entry.rules {
            let site = match &rule.site {
                Some(site) => Some(cell(&trace.layers[at(&site.layer)?], site.element)?),
                None => None,
            };
            next.rules.push(Rule {
                label: rule.label.clone(),
                effect: rule.effect,
                basis: rule.basis,
                when: rule.when.clone().unwrap_or_default(),
                code: rule.code.clone(),
                general: rule.general.clone(),
                site,
                count: rule.count,
            });
        }
        let arrive = || {
            target
                .map(|target| &trace.layers[target])
                .ok_or_else(|| refuse("a step without a target carries and begins nothing"))
        };
        for link in &entry.links {
            next.links.push(Link {
                from: Some(cell(&trace.layers[source(link.source)?], link.from)?),
                to: Some(cell(arrive()?, link.to)?),
                rule: Some(link.rule),
                state: State::Mapped,
                count: 1,
                reason: String::new(),
                outside_elements: false,
                same: link.same.clone(),
            });
        }
        for bundle in &entry.bundles {
            next.links.push(Link {
                from: Some(whole_of(
                    &trace.layers[source(bundle.source)?],
                    bundle.from_group,
                )?),
                to: Some(whole_of(arrive()?, bundle.to_group)?),
                rule: Some(bundle.rule),
                state: State::Mapped,
                count: bundle.count,
                reason: String::new(),
                outside_elements: false,
                same: Vec::new(),
            });
        }
        // Ends and starts that are units, not elements, become rows of their layer: one per end, under one closed row where there are several.
        for (ends, terminals) in [(true, &entry.ends), (false, &entry.starts)] {
            let side = |terminal: &TraceTerminal| {
                if ends {
                    source(terminal.source)
                } else {
                    target.ok_or_else(|| refuse("a step without a target begins nothing"))
                }
            };
            let mut units: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for (index, terminal) in terminals.iter().enumerate() {
                if terminal.units.is_some() {
                    units.entry(side(terminal)?).or_default().push(index);
                }
            }
            let mut rows: BTreeMap<usize, String> = BTreeMap::new();
            for (&layer, members) in &units {
                let word = if ends { "ends" } else { "starts" };
                let outer = (members.len() > 1)
                    .then(|| format!("{}/{word}-{}", trace.layers[layer].id, entry.id));
                if let Some(id) = &outer {
                    layers[layer].cells.push(Cell {
                        id: id.clone(),
                        label: if ends {
                            "Units outside the elements".to_owned()
                        } else {
                            "Units written anew".to_owned()
                        },
                        kind: String::new(),
                        count: members
                            .iter()
                            .map(|&index| terminals[index].count)
                            .try_fold(0u64, u64::checked_add)
                            .ok_or_else(|| refuse("terminal unit counts exceed u64"))?
                            .max(1),
                        address: None,
                        text: None,
                        span: None,
                        within: None,
                        holds: None,
                    });
                }
                for &index in members {
                    let Some(named) = &terminals[index].units else {
                        continue;
                    };
                    let id = format!("{}/{word}-{}-{index}", trace.layers[layer].id, entry.id);
                    layers[layer].cells.push(Cell {
                        id: id.clone(),
                        label: named.label.clone(),
                        kind: words(&named.universe),
                        count: terminals[index].count.max(1),
                        address: None,
                        text: None,
                        span: None,
                        within: outer.clone(),
                        holds: None,
                    });
                    rows.insert(index, id);
                }
            }
            for (index, terminal) in terminals.iter().enumerate() {
                if ends == terminal.state.begins() || terminal.state == State::Mapped {
                    return Err(refuse(
                        "an end names a state that ends and a start one that begins",
                    ));
                }
                let layer = &trace.layers[side(terminal)?];
                let row = match (rows.get(&index), terminal.element, terminal.group) {
                    (Some(row), _, _) => row.clone(),
                    (None, Some(element), _) => cell(layer, element)?,
                    (None, None, Some(group)) => whole_of(layer, group)?,
                    (None, None, None) => {
                        return Err(refuse("an end or start names an element, a group or units"));
                    }
                };
                let (from, to) = if ends {
                    (Some(row), None)
                } else {
                    (None, Some(row))
                };
                next.links.push(Link {
                    from,
                    to,
                    rule: terminal.rule,
                    state: terminal.state,
                    count: terminal.count,
                    reason: terminal.reason.clone(),
                    outside_elements: ends && terminal.units.is_some(),
                    same: Vec::new(),
                });
            }
        }
        steps.push(next);
    }
    let scene = Scene {
        format: FORMAT.to_owned(),
        title: trace.title,
        summary: trace.summary,
        tracing: true,
        listing: Some(trace.listing),
        layers,
        steps,
        measures: whole,
    };
    scene.validate()?;
    Ok(Some(scene))
}

#[cfg(test)]
mod tests;
