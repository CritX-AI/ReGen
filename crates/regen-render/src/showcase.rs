// SPDX-License-Identifier: Apache-2.0
//! Static, byte-bound artifact inspection. The host owns computation and source admission.
use super::icons;
use regen_core::{Cancellation, Error, Result, contracts::Limits, sha256};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    io::Write,
};

pub const FORMAT: &str = "regen.static-showcase/1";
pub const SCHEMA_ID: &str = "urn:regen:static-showcase:1";
pub const SCHEMA: &[u8] = include_bytes!("../contracts/static-showcase.schema.json");
pub const COMPONENT_CSS: &str = include_str!("showcase/component.css");
pub const COMPONENT_JS: &str = include_str!("showcase/component.js");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Showcase {
    format: String,
    title: String,
    summary: String,
    artifacts: Vec<Artifact>,
    relations: Vec<Relation>,
    notes: Vec<String>,
    #[serde(default)]
    views: Vec<drill::View>,
    /// Coverage explorer: the retained records it opens on. See `explorer.rs`.
    #[serde(default)]
    explore: Option<Explore>,
}
/// The artifacts that hold an element trace and a metrics record or set.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Explore {
    #[serde(default)]
    trace: Option<String>,
    #[serde(default)]
    metrics: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    id: String,
    label: String,
    role: Role,
    media_type: String,
    #[serde(default, deserialize_with = "present")]
    kind: Option<Kind>,
    #[serde(default, deserialize_with = "present")]
    content: Option<String>,
    #[serde(default, deserialize_with = "present")]
    bytes: Option<u64>,
    sha256: String,
    #[serde(default)]
    href: Option<String>,
}
// Optional typed fields can be omitted. An explicit null is not a typed value.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}
impl Artifact {
    fn byte_len(&self) -> Result<u64> {
        match (&self.content, self.bytes) {
            (Some(content), None) => Ok(content.len() as u64),
            (None, Some(bytes)) if self.href.is_some() => Ok(bytes),
            _ => Err(Error::invalid(
                "showcase_body",
                "choose exact inline content or external bytes with a local href",
            )),
        }
    }
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Input,
    Output,
    Configuration,
    Trace,
    Evidence,
    Reconstruction,
    Source,
}
impl Role {
    fn key(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::Configuration => "configuration",
            Self::Trace => "trace",
            Self::Evidence => "evidence",
            Self::Reconstruction => "reconstruction",
            Self::Source => "source",
        }
    }
    fn group(self) -> &'static str {
        match self {
            Self::Input | Self::Output | Self::Reconstruction => "representation",
            Self::Configuration | Self::Trace => "trace",
            Self::Evidence => "evidence",
            Self::Source => "source",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Input => "Input",
            Self::Output => "Output",
            Self::Configuration => "Configuration",
            Self::Trace => "Trace",
            Self::Evidence => "Evidence",
            Self::Reconstruction => "Reconstruction",
            Self::Source => "Source",
        }
    }
}
/// What the producer computed for one transformation. Absent means unchecked.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Held,
    Refused,
    Failed,
    Unchecked,
}
impl Outcome {
    const ALL: [Self; 4] = [Self::Held, Self::Refused, Self::Failed, Self::Unchecked];
    fn key(self) -> &'static str {
        match self {
            Self::Held => "held",
            Self::Refused => "refused",
            Self::Failed => "failed",
            Self::Unchecked => "unchecked",
        }
    }
    fn word(self) -> &'static str {
        // The property did not hold. That is a result, never a tool failure.
        match self {
            Self::Held => "Held",
            Self::Refused => "Refused",
            Self::Failed => "Not held",
            Self::Unchecked => "Not checked",
        }
    }
    /// One Carbon icon per outcome, each a different shape: check, slashed
    /// circle, cross, dashed ring.
    fn mark(self) -> icons::Icon {
        match self {
            Self::Held => icons::CHECKMARK,
            Self::Refused => icons::ERROR_OUTLINE,
            Self::Failed => icons::CLOSE,
            Self::Unchecked => icons::CIRCLE_DASH,
        }
    }
    fn attributes(self, measure: Option<&Measure>) -> String {
        let partial = if self == Self::Held && measure.is_some_and(Measure::partial) {
            " data-rgs-partial"
        } else {
            ""
        };
        format!(" data-rgs-outcome=\"{}\"{partial}", self.key())
    }
    fn icon(self, measure: Option<&Measure>) -> String {
        self.mark().svg("rgs-icon", &self.attributes(measure), 16)
    }
    fn meaning(self) -> &'static str {
        match self {
            Self::Held => "The producer computed this property and it holds for the inputs shown.",
            Self::Refused => {
                "The transformation declined an input it declares unsupported and produced no output."
            }
            Self::Failed => {
                "The producer computed this property and it does not hold. That is a finding about the inputs; the tool worked."
            }
            Self::Unchecked => "No check was computed for this transformation.",
        }
    }
}
#[derive(PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fact {
    label: String,
    value: String,
}
#[derive(PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Count {
    title: String,
    value: u64,
    outcome: Option<Outcome>,
}
#[derive(PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldGroup {
    title: String,
    fields: Vec<Fact>,
}
#[derive(PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    outcome: Outcome,
    title: String,
    summary: String,
    #[serde(default)]
    evidence: Option<String>,
    #[serde(default)]
    facts: Vec<Fact>,
    /// Claims with absolute totals rather than carried/input shares.
    #[serde(default)]
    counts: Vec<Count>,
    #[serde(default)]
    groups: Vec<FieldGroup>,
    #[serde(default)]
    measure: Option<Measure>,
    #[serde(default)]
    reversible: Option<Reversible>,
    #[serde(default)]
    parts: Vec<Part>,
    /// The drill-down view this transformation opens, by identity.
    #[serde(default)]
    view: Option<String>,
}
/// The share of a transformation's input units that it carried.
#[derive(PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Measure {
    covered: u64,
    total: u64,
    unit: String,
}
impl Measure {
    fn partial(&self) -> bool {
        self.covered < self.total
    }
}
/// A conversion's reversibility or the kind of non-conversion step.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reversible {
    Bytes,
    Values,
    None,
    Manual,
    Compare,
}
impl Reversible {
    const ALL: [Self; 5] = [
        Self::Bytes,
        Self::Values,
        Self::None,
        Self::Manual,
        Self::Compare,
    ];
    #[cfg(test)]
    fn key(self) -> &'static str {
        match self {
            Self::Bytes => "bytes",
            Self::Values => "values",
            Self::None => "none",
            Self::Manual => "manual",
            Self::Compare => "compare",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Bytes => "Reversible to the byte",
            Self::Values => "Values recoverable",
            Self::None => "One-way",
            Self::Manual => "Manual step",
            Self::Compare => "Comparison",
        }
    }
    fn meaning(self) -> &'static str {
        match self {
            Self::Bytes => "The input is reproduced byte for byte.",
            Self::Values => "Every value is recoverable; the original spelling is not.",
            Self::None => "The input cannot be recovered from the output.",
            Self::Manual => "The author supplies additional configuration or content.",
            Self::Compare => "The step checks two artifacts for differences.",
        }
    }
    fn mark(self) -> icons::Icon {
        match self {
            Self::Bytes => icons::ARROWS_HORIZONTAL,
            Self::Values => icons::UNDO,
            Self::None => icons::ARROW_RIGHT,
            Self::Manual => icons::SETTINGS_ADJUST,
            Self::Compare => icons::FLOW_DATA,
        }
    }
    fn icon(self) -> String {
        self.mark().svg("rgs-icon rgs-turn", "", 16)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Carried {
    Carried,
    Omitted,
}
/// Where one part of the input went, or why it was omitted.
#[derive(PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    part: String,
    state: Carried,
    #[serde(default)]
    detail: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Relation {
    from: String,
    to: String,
    label: String,
    #[serde(default)]
    check: Option<Check>,
}
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\0' => out.push_str("&#xfffd;"),
            c => out.push(c),
        }
    }
    out
}
/// Exact content for its `<pre>`: classified by media type where the syntax
/// module knows the language and the content fits its bounds, else plain text.
#[cfg(feature = "highlight")]
fn exact_code(media_type: &str, content: &str) -> String {
    match super::syntax::Language::from_media_type(media_type)
        .and_then(|language| Some((language, super::syntax::highlight(language, content)?)))
    {
        Some((language, html)) => {
            format!("<code data-syntax=\"{}\">{html}</code>", language.name())
        }
        None => format!("<code>{}</code>", escape(content)),
    }
}
/// Without the `highlight` feature exact content stays plain text.
#[cfg(not(feature = "highlight"))]
fn exact_code(_media_type: &str, content: &str) -> String {
    format!("<code>{}</code>", escape(content))
}
fn local_href(href: &str) -> bool {
    !href.is_empty()
        && !href.starts_with('/')
        && !href.contains([':', '?', '#', '\\', '%'])
        && href
            .split('/')
            .all(|part| part == ".." || regen_core::portable_path(part))
}
fn bounded(text: &str, maximum: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= maximum
        && !text.chars().any(char::is_control)
}
/// A reader's word for a media type; unknown types keep their exact name.
fn format_word(media: &str) -> String {
    let essence = media
        .split(';')
        .next()
        .unwrap_or(media)
        .trim()
        .to_ascii_lowercase();
    match essence.as_str() {
        "application/json" => "JSON",
        "application/jsonl" | "application/x-ndjson" => "JSON Lines",
        "application/sql" | "text/x-sql" => "SQL",
        "application/reqif+xml" | "application/x-reqif" => "ReqIF",
        "application/toml" => "TOML",
        "application/yaml" | "text/yaml" => "YAML",
        "text/html" => "HTML",
        "text/plain" => "Plain text",
        "text/markdown" => "Markdown",
        "text/x-rst" => "reStructuredText",
        "text/csv" => "CSV",
        "application/xml" | "text/xml" => "XML",
        "image/svg+xml" => "SVG",
        "application/pdf" => "PDF",
        "text/x-tera" => "Tera template",
        "" => "Unknown format",
        _ => return media.to_owned(),
    }
    .to_owned()
}
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}
fn size_words(bytes: u64) -> String {
    format!(
        "{} {}",
        grouped(bytes),
        if bytes == 1 { "byte" } else { "bytes" }
    )
}

// Keep bounded writer failures in the renderer's existing limit-error channel.
macro_rules! write {
    ($($args:tt)*) => { std::write!($($args)*).map_err(|error| Error::limit(error.to_string())) };
}
mod drill;

const CHIP_HEIGHT: f64 = 46.0;
/// Conservative advance for native placement; text is centered, so slack splits evenly.
fn measure(text: &str, size: f64) -> f64 {
    text.chars()
        .map(|c| {
            if c as u32 >= 0x2e80 {
                1.0
            } else if "MWmw@%&".contains(c) {
                0.92
            } else if c.is_uppercase() || c.is_ascii_digit() {
                0.66
            } else if "ilj.,:;'|! ".contains(c) {
                0.3
            } else if "tfr".contains(c) {
                0.4
            } else {
                0.6
            }
        })
        .sum::<f64>()
        * size
}
/// A name wider than about fourteen characters takes two balanced lines; every chip keeps one height.
fn wrapped(label: &str) -> (Vec<&str>, f64) {
    let mut best = (vec![label], measure(label, 13.0));
    if best.1 > 100.0 {
        for (at, _) in label.match_indices(' ') {
            let (head, tail) = (label[..at].trim_end(), label[at + 1..].trim_start());
            let wide = measure(head, 13.0).max(measure(tail, 13.0));
            if !head.is_empty() && !tail.is_empty() && wide + 0.5 < best.1 {
                best = (vec![head, tail], wide);
            }
        }
    }
    best
}
/// The producer can distinguish content that shares a media type. Evidence
/// and refusal records are determined by the role and outcome alone.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Data,
    Deployment,
    Document,
    Requirements,
    Template,
    #[serde(skip)]
    Evidence,
    #[serde(skip)]
    Refusal,
}
impl Kind {
    const ALL: [Self; 7] = [
        Self::Data,
        Self::Deployment,
        Self::Document,
        Self::Requirements,
        Self::Template,
        Self::Evidence,
        Self::Refusal,
    ];
    fn of(artifact: &Artifact, refused: bool) -> Option<Self> {
        if refused {
            return Some(Self::Refusal);
        }
        if matches!(artifact.role, Role::Evidence) {
            return Some(Self::Evidence);
        }
        if artifact.kind.is_some() {
            return artifact.kind;
        }
        let media = artifact.media_type.as_str();
        let essence = media
            .split(';')
            .next()
            .unwrap_or(media)
            .trim()
            .to_ascii_lowercase();
        if matches!(
            essence.as_str(),
            "application/reqif+xml" | "application/x-reqif"
        ) {
            Some(Self::Requirements)
        } else if essence == "text/x-tera" || essence.contains("template") {
            Some(Self::Template)
        } else if matches!(
            essence.as_str(),
            "application/json"
                | "application/jsonl"
                | "application/x-ndjson"
                | "application/sql"
                | "text/x-sql"
                | "application/toml"
                | "application/yaml"
                | "text/yaml"
                | "text/csv"
                | "application/xml"
                | "text/xml"
        ) || essence.ends_with("+json")
            || essence.ends_with("+xml")
        {
            Some(Self::Data)
        } else if matches!(
            essence.as_str(),
            "text/html" | "text/markdown" | "text/x-rst" | "text/plain" | "application/pdf"
        ) {
            Some(Self::Document)
        } else {
            None
        }
    }
    fn mark(self) -> icons::Icon {
        match self {
            Self::Data => icons::DATA_BASE,
            Self::Deployment => icons::CUBE,
            Self::Document => icons::DOCUMENT,
            Self::Template => icons::TEMPLATE,
            Self::Requirements | Self::Evidence => icons::LIST_CHECKED,
            Self::Refusal => icons::ERROR_OUTLINE,
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Data => "Data",
            Self::Deployment => "Deployment",
            Self::Document => "Document",
            Self::Requirements => "Requirements",
            Self::Template => "Template",
            Self::Evidence => "Evidence",
            Self::Refusal => "Refusal record",
        }
    }
    fn meaning(self) -> &'static str {
        match self {
            Self::Data => {
                "A database schema or structured data such as JSON, TOML, YAML, CSV or XML."
            }
            Self::Deployment => "A manifest that describes how to deploy a workload.",
            Self::Document => "A document or report written to be read.",
            Self::Requirements => "Requirements or the policy used to check them.",
            Self::Template => "A template that shapes an output.",
            Self::Evidence => "A record the producer kept of what it checked.",
            Self::Refusal => "The record of a declared refusal. No output was produced.",
        }
    }
}
#[derive(Clone)]
struct Chip<'a> {
    key: &'a str,
    target: String,
    label: &'a str,
    lines: Vec<&'a str>,
    width: f64,
    quiet: bool,
    kind: Option<Kind>,
}
/// One transformation: every input that shares its target and verb, drawn with one verb.
#[derive(Clone)]
struct Link<'a> {
    step: usize,
    from: Vec<usize>,
    to: usize,
    verb: &'a str,
    outcome: Outcome,
    target: String,
    caption: String,
    spoken: String,
    share: Option<&'a Measure>,
    turn: Option<Reversible>,
    into: Option<String>,
}
impl Link<'_> {
    fn fraction(&self) -> String {
        self.share.map_or(String::new(), |share| {
            format!("{}/{}", grouped(share.covered), grouped(share.total))
        })
    }
    /// Only a folded entry has a single input and its target in column zero.
    fn folded_source(&self, rank: &[usize]) -> Option<usize> {
        match self.from.as_slice() {
            &[from] if rank.get(from) == Some(&0) && rank.get(self.to) == Some(&0) => Some(from),
            _ => None,
        }
    }

    /// The nearest produced input of a join and whether it also takes fresh inputs.
    fn join(&self, links: &[Link<'_>], rank: &[usize]) -> Option<(usize, bool)> {
        if self.from.len() < 2 {
            return None;
        }
        let produced = |input: &usize| links.iter().any(|other| other.to == *input);
        let anchor = self
            .from
            .iter()
            .copied()
            .filter(produced)
            .max_by_key(|&input| rank.get(input))?;
        Some((anchor, !self.from.iter().all(produced)))
    }
}
/// The outcome and step marks share a column beside the verb and fraction.
fn pill(link: &Link<'_>) -> f64 {
    let under = measure(&link.fraction(), 13.0)
        + if link.share.is_some_and(Measure::partial) {
            28.0
        } else {
            0.0
        };
    (measure(link.verb, 13.0).max(under) + 36.0).ceil()
}
fn rise(link: &Link<'_>) -> f64 {
    if link.share.is_some() || link.turn.is_some() {
        42.0
    } else {
        24.0
    }
}
/// Target minimum size for 13px labels in the wide and mobile arrangements.
const TEXT_FLOOR: f64 = 12.0 / 13.0;
/// A figure in a wider frame grows until names and verbs reach 15.6px.
const TEXT_CEILING: f64 = 1.2;
type Area = (f64, f64, f64, f64);
fn clear(area: &Area, placed: &[Area]) -> bool {
    area.0 >= 0.0
        && area.1 >= 0.0
        && !placed.iter().any(|b| {
            area.0 < b.0 + b.2 + 3.0
                && b.0 < area.0 + area.2 + 3.0
                && area.1 < b.1 + b.3 + 3.0
                && b.1 < area.1 + area.3 + 3.0
        })
}
/// One arrangement in natural pixels: a box per chip, then a path, an arrowhead
/// and a label area per transformation.
struct Drawing {
    width: f64,
    height: f64,
    boxes: Vec<Area>,
    edges: Vec<(String, String, Area)>,
    entry: Option<usize>,
}
fn edge(
    out: &mut regen_core::BoundedBytes,
    chips: &[Chip<'_>],
    link: &Link<'_>,
    path: &str,
    head: &str,
    spot: Area,
) -> Result<()> {
    write!(
        out,
        "<a class=\"rgs-edge\" href=\"#{}\" data-rgs-select=\"relation:{}\"{} data-rgs-from=\"{}\" data-rgs-to=\"{}\" tabindex=\"-1\" aria-label=\"{}\" aria-describedby=\"{}\"{}><path class=\"rgs-hit\" d=\"{path}\"/><path class=\"rgs-line\" d=\"{path}\"/><path class=\"rgs-head\" d=\"{head}\"/><g class=\"rgs-verb\"><rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"12\"/>{}<text x=\"{:.1}\" y=\"{:.1}\">{}</text>",
        escape(&link.target),
        link.step,
        link.outcome.attributes(link.share),
        link.from
            .iter()
            .map(|&from| chips[from].key)
            .collect::<Vec<_>>()
            .join(" "),
        chips[link.to].key,
        escape(&link.spoken),
        escape(&link.caption),
        link.into.as_deref().map_or(String::new(), |into| format!(
            " data-rgs-into=\"{}\"",
            escape(into)
        )),
        spot.0,
        spot.1,
        spot.2,
        spot.3,
        link.outcome
            .mark()
            .placed("rgs-glyph", spot.0 + 7.0, spot.1 + 4.0, 16.0),
        spot.0 + 28.0,
        spot.1 + 16.5,
        escape(link.verb)
    )?;
    if let Some(share) = link.share {
        let cursor = spot.0 + 28.0;
        write!(
            out,
            "<text class=\"rgs-share\" x=\"{cursor:.1}\" y=\"{:.1}\">{}</text>",
            spot.1 + 34.5,
            link.fraction()
        )?;
        if share.partial() {
            // A partial share shows as a filled part and an open remainder.
            let cursor = cursor + measure(&link.fraction(), 13.0) + 6.0;
            let Measure { covered, total, .. } = *share;
            let filled = (22.0 * covered as f64 / total as f64).clamp(2.0, 20.0);
            write!(
                out,
                "<rect class=\"rgs-bar\" x=\"{cursor:.1}\" y=\"{:.1}\" width=\"22\" height=\"6\" rx=\"2\"/><rect class=\"rgs-bar-part\" x=\"{cursor:.1}\" y=\"{:.1}\" width=\"{filled:.1}\" height=\"6\" rx=\"2\"/>",
                spot.1 + 27.0,
                spot.1 + 27.0
            )?;
        }
    }
    if let Some(turn) = link.turn {
        write!(
            out,
            "{}",
            turn.mark()
                .placed("rgs-glyph rgs-turn", spot.0 + 7.0, spot.1 + 22.0, 16.0)
        )?;
    }
    write!(out, "</g></a>")
}
fn chip(out: &mut regen_core::BoundedBytes, chip: &Chip<'_>, b: Area, entry: bool) -> Result<()> {
    write!(
        out,
        "<a class=\"rgs-chip{}\" href=\"#{}\" data-rgs-select=\"artifact:{}\" data-rgs-at=\"{:.1},{:.1}\"{} aria-label=\"{}\"><rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"8\"/>",
        if chip.quiet { " rgs-support" } else { "" },
        escape(&chip.target),
        chip.key,
        b.0 + b.2 / 2.0,
        b.1 + b.3 / 2.0,
        if entry { " data-rgs-entry" } else { "" },
        escape(chip.label),
        b.0,
        b.1,
        b.2,
        b.3
    )?;
    // A kind icon sits at the leading edge; the name is centered in what remains.
    let lead = match chip.kind {
        Some(kind) => {
            write!(
                out,
                "{}",
                kind.mark()
                    .placed("rgs-kind", b.0 + 10.0, b.1 + b.3 / 2.0 - 8.0, 16.0)
            )?;
            20.0
        }
        None => 0.0,
    };
    let (centre, middle) = (b.0 + lead + (b.2 - lead) / 2.0, b.1 + b.3 / 2.0);
    match chip.lines.as_slice() {
        [first, second] => write!(
            out,
            "<text x=\"{centre:.1}\" y=\"{:.1}\">{}<tspan x=\"{centre:.1}\" dy=\"16\">{}</tspan></text></a>",
            middle - 3.5,
            escape(first),
            escape(second)
        ),
        _ => write!(
            out,
            "<text x=\"{centre:.1}\" y=\"{:.1}\">{}</text></a>",
            middle + 4.5,
            escape(chip.label)
        ),
    }
}
fn draw(
    out: &mut regen_core::BoundedBytes,
    name: &str,
    label: &str,
    chips: &[Chip<'_>],
    links: &[Link<'_>],
    drawing: &Drawing,
) -> Result<()> {
    write!(
        out,
        "<svg class=\"rgs-svg\" data-rgs-arrangement=\"{name}\" viewBox=\"0 0 {:.1} {:.1}\" width=\"{:.1}\" height=\"{:.1}\" style=\"--rgs-floor-height:{:.0}px\" role=\"group\" aria-label=\"{}\">",
        drawing.width,
        drawing.height,
        drawing.width,
        drawing.height,
        (drawing.height * TEXT_FLOOR).ceil(),
        escape(label)
    )?;
    for (link, (path, head, spot)) in links.iter().zip(&drawing.edges) {
        edge(out, chips, link, path, head, *spot)?;
    }
    for (item, entry) in chips.iter().enumerate() {
        chip(out, entry, drawing.boxes[item], drawing.entry == Some(item))?;
    }
    write!(out, "</svg>")
}
/// Longest-path rank of every chip; cyclic input stays bounded by the chip count.
/// A chip that nothing feeds then moves next to what it feeds.
fn ranks(count: usize, links: &[Link<'_>]) -> Vec<usize> {
    let mut rank = vec![0usize; count];
    for _ in 0..count {
        for link in links {
            for &from in &link.from {
                if rank[link.to] <= rank[from] && rank[from] + 1 < count {
                    rank[link.to] = rank[from] + 1;
                }
            }
        }
    }
    for item in 0..count {
        if links.iter().any(|link| link.to == item) {
            continue;
        }
        if let Some(next) = links
            .iter()
            .filter(|link| link.from.contains(&item))
            .map(|link| rank[link.to])
            .min()
        {
            rank[item] = next.saturating_sub(1);
        }
    }
    rank
}
/// Shorten a long component by one column when its first steps can all
/// descend in place. A fan or join at the entrance still needs its own gap.
fn fold_entries(rank: &mut [usize], part: &[usize], links: &[Link<'_>]) {
    let groups: BTreeSet<_> = rank
        .iter()
        .zip(part)
        .filter_map(|(&column, &group)| (column >= 4).then_some(group))
        .collect();
    for group in groups {
        let mut entries = links
            .iter()
            .filter(|link| part.get(link.to) == Some(&group) && rank.get(link.to) == Some(&1))
            .peekable();
        if entries.peek().is_some()
            && entries.all(|entry| {
                let &[from] = entry.from.as_slice() else {
                    return false;
                };
                rank.get(from) == Some(&0)
                    && !links.iter().any(|link| link.to == from)
                    && links
                        .iter()
                        .filter(|link| link.from.contains(&from))
                        .count()
                        == 1
                    && links.iter().filter(|link| link.to == entry.to).count() == 1
                    && links.iter().any(|link| link.from.contains(&entry.to))
            })
        {
            for (column, &member) in rank.iter_mut().zip(part) {
                if member == group {
                    *column = column.saturating_sub(1);
                }
            }
        }
    }
}
/// The place of every chip in declared order: transformations first to last, inputs before their target.
fn turns(count: usize, links: &[Link<'_>]) -> Vec<usize> {
    let (mut turn, mut next) = (vec![usize::MAX; count], 0);
    for link in links {
        for &end in link.from.iter().chain([&link.to]) {
            if turn[end] == usize::MAX {
                turn[end] = next;
                next += 1;
            }
        }
    }
    turn
}
/// An orthogonal run as a path with eased corners.
fn stroke(points: &[(f64, f64)]) -> String {
    let mut kept: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for &point in points {
        if kept
            .last()
            .is_none_or(|last| (last.0 - point.0).abs() + (last.1 - point.1).abs() > 0.05)
        {
            kept.push(point);
        }
    }
    let mut path = String::new();
    for (index, &(x, y)) in kept.iter().enumerate() {
        if index == 0 {
            path.push_str(&format!("M{x:.1} {y:.1}"));
        } else if index + 1 == kept.len() {
            path.push_str(&format!("L{x:.1} {y:.1}"));
        } else {
            let ease = |other: (f64, f64)| {
                let far = (other.0 - x).abs() + (other.1 - y).abs();
                let part = 6.0f64.min(far / 2.0) / far;
                (x + (other.0 - x) * part, y + (other.1 - y) * part)
            };
            let (before, after) = (ease(kept[index - 1]), ease(kept[index + 1]));
            path.push_str(&format!(
                "L{:.1} {:.1}Q{x:.1} {y:.1} {:.1} {:.1}",
                before.0, before.1, after.0, after.1
            ));
        }
    }
    path
}
/// How one input reaches its transformation's port: in line, from the side of
/// the chip onto a run that passes it, or out of the facing side through a
/// turn in the gap. Under passes below a chain to rejoin it. Back is cyclic
/// input, drawn but never tidy.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Straight,
    Side,
    Exit,
    Under,
    Bypass,
    Back,
}
/// One candidate placement, routed and scored, in flow coordinates (along, across).
struct Plan {
    cost: f64,
    extent: (f64, f64),
    boxes: Vec<Area>,
    runs: Vec<Vec<Vec<(f64, f64)>>>,
    tips: Vec<(f64, f64)>,
    spots: Vec<Area>,
}
/// Places chips on a grid of ranks along the flow and lanes across it, then
/// routes every transformation orthogonally: one run on its target's lane that
/// carries the verb and ends in the arrowhead; inputs in that lane run straight,
/// inputs the run passes drop onto it, the rest leave the facing side and turn
/// once in the gap. The cost counts what makes a figure hard to trace.
fn route(
    chips: &[Chip<'_>],
    links: &[Link<'_>],
    rank: &[usize],
    lanes: &[i32],
    turn: &[usize],
    down: bool,
) -> Plan {
    const PAD: f64 = 4.0;
    const TRACK: f64 = 10.0;
    const HEAD: f64 = 14.0;
    // Two ports fit between the 8 px corners, with 9 px clear of a 42 px pill.
    const CORNER: f64 = 8.0;
    const PORT_PITCH: f64 = CHIP_HEIGHT - 2.0 * CORNER;
    let count = chips.len();
    let mut used = lanes.to_vec();
    used.sort_unstable();
    used.dedup();
    let lane: Vec<usize> = lanes
        .iter()
        .map(|at| used.binary_search(at).unwrap_or(0))
        .collect();
    let depth = rank.iter().max().map_or(0, |last| last + 1);
    let mut cell = vec![usize::MAX; depth * used.len()];
    for item in 0..count {
        cell[rank[item] * used.len() + lane[item]] = item;
    }
    let free = |r: usize, l: usize| cell[r * used.len() + l] == usize::MAX;
    // Sizes along the flow and across it.
    let tag = |index: usize| {
        let (wide, high) = (pill(&links[index]), rise(&links[index]));
        if down { (high, wide) } else { (wide, high) }
    };
    let between: f64 = if down { 16.0 } else { 20.0 };
    let mut broad = vec![0.0f64; used.len()];
    let mut incoming = Vec::with_capacity(count);
    for (item, (chip, &row)) in chips.iter().zip(&lane).enumerate() {
        let into: Vec<_> = links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| (link.to == item).then_some(index))
            .collect();
        let labels = into.iter().map(|&index| tag(index).1).fold(0.0, f64::max);
        // Reserve the distance between the outer ports plus a half-label
        // at either end, before the source lanes determine the port order.
        let (size, spread) = if down && into.len() > 1 {
            // Each run must clear the facing half of the neighboring label.
            let ports = into.iter().map(|_| 1.0).sum::<f64>();
            let width = chip.width.max((labels / 2.0 + 5.0) * ports);
            ((CHIP_HEIGHT, width), width - width / ports)
        } else if down {
            ((CHIP_HEIGHT, chip.width), 0.0)
        } else {
            let spread = into.iter().skip(1).map(|_| PORT_PITCH).sum::<f64>();
            ((chip.width, CHIP_HEIGHT.max(spread + 2.0 * CORNER)), spread)
        };
        broad[row] = broad[row].max(size.1).max(spread + labels);
        incoming.push((into, size));
    }
    // When the near input continues straight into a join, bring an earlier
    // input on that same row under the intervening chips and up to the spine.
    let under = |link: &Link<'_>, from: usize| {
        let (Some(&first), Some(&last)) = (rank.get(from), rank.get(link.to)) else {
            return false;
        };
        !down
            && first + 1 < last
            && lane.get(from) == lane.get(link.to)
            && link.from.iter().any(|&other| {
                lane.get(other) == lane.get(from) && rank.get(other) == Some(&(last - 1))
            })
    };
    let mut gaps = vec![between; used.len()];
    for link in links {
        if link.from.iter().any(|&from| under(link, from))
            && let Some(gap) = lane.get(link.to).and_then(|&row| gaps.get_mut(row))
        {
            *gap = gap.max(36.0);
        }
        if let Some(from) = link.folded_source(rank)
            && let (Some(&top), Some(&bottom)) = (lane.get(from), lane.get(link.to))
            && let Some(space) = gaps.get_mut(top..bottom)
        {
            // Count empty cells between the two chips toward the vertical run.
            let available = space
                .iter()
                .skip(1)
                .map(|gap| gap + CHIP_HEIGHT)
                .sum::<f64>();
            if let Some(first) = space.first_mut() {
                *first = first.max(rise(link) + 72.0 - available);
            }
        }
    }
    // A wrapped branch can pass a chip in the gutter before its target lane.
    let mut rails = Vec::with_capacity(used.len());
    let mut middle = vec![0.0f64; used.len()];
    let mut cursor = PAD;
    for ((mid, width), gap) in middle.iter_mut().zip(broad).zip(gaps) {
        rails.push((cursor - between / 2.0).max(2.0));
        *mid = cursor + width / 2.0;
        cursor += width + gap;
    }
    let breadth = cursor - between + PAD;
    // Entering runs take distinct ports on the facing side, ordered by where they come from; their labels queue toward the target.
    let (mut level, mut queue, mut zone) = (
        vec![0.0f64; links.len()],
        vec![0.0f64; links.len()],
        vec![0.0f64; count],
    );
    for (item, (width, (into, size))) in zone.iter_mut().zip(&mut incoming).enumerate() {
        if into.is_empty() {
            continue;
        }
        let mean = |index: usize| {
            links[index]
                .from
                .iter()
                .map(|&from| middle[lane[from]])
                .sum::<f64>()
                / links[index].from.len().max(1) as f64
        };
        into.sort_by(|&a, &b| mean(a).total_cmp(&mean(b)).then(a.cmp(&b)));
        let ports = into.len() as f64;
        let pitch = if down { size.1 / ports } else { PORT_PITCH };
        for (place, &index) in into.iter().enumerate() {
            level[index] = middle[lane[item]] + (place as f64 - (ports - 1.0) / 2.0) * pitch;
            if place > 0 {
                *width += 6.0;
            }
            if let Some(end) = queue.get_mut(index) {
                *end = *width + HEAD + 4.0;
            }
            *width += tag(index).0;
        }
    }
    let size = |item: usize| incoming[item].1;
    let mut blocked = 0usize;
    let mut ways: Vec<Vec<Way>> = Vec::with_capacity(links.len());
    for (index, link) in links.iter().enumerate() {
        let (b, last) = (lane[link.to], rank[link.to]);
        let mut each = Vec::with_capacity(link.from.len());
        for &from in &link.from {
            let (a, first) = (lane[from], rank[from]);
            each.push(if under(link, from) {
                Way::Under
            } else if first >= last {
                Way::Back
            } else {
                if !(first + 1..last).all(|r| free(r, b)) {
                    if down
                        && link.from.len() == 1
                        && links
                            .iter()
                            .filter(|other| other.from.contains(&from))
                            .count()
                            > 3
                    {
                        each.push(Way::Bypass);
                        continue;
                    }
                    blocked += 1;
                }
                if a == b {
                    if (level[index] - middle[a]).abs() <= size(from).1 / 2.0 - 6.0 {
                        Way::Straight
                    } else {
                        Way::Exit
                    }
                } else {
                    // A run that passes this chip's rank can be met from the chip's side when nothing stands between.
                    let passes =
                        first + 1 < last || link.from.iter().any(|&other| rank[other] < first);
                    if passes && free(first, b) && (a.min(b) + 1..a.max(b)).all(|l| free(first, l))
                    {
                        Way::Side
                    } else {
                        Way::Exit
                    }
                }
            });
        }
        ways.push(each);
    }
    // Ports on the facing side, ordered by where each run goes; a straight run keeps the level of its target port.
    let mut leave: Vec<Vec<f64>> = links
        .iter()
        .map(|link| vec![0.0; link.from.len()])
        .collect();
    let mut along = leave.clone();
    for item in 0..count {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (index, (link, paths)) in links.iter().zip(&ways).enumerate() {
            for (input, (&from, way)) in link.from.iter().zip(paths).enumerate() {
                if from == item && !matches!(way, Way::Side | Way::Under) {
                    out.push((index, input));
                }
            }
        }
        if out.is_empty() {
            continue;
        }
        out.sort_by(|a, b| level[a.0].total_cmp(&level[b.0]).then(a.0.cmp(&b.0)));
        let (mid, half, last) = (middle[lane[item]], size(item).1 / 2.0 - 6.0, out.len() - 1);
        let mut pitch = if last > 0 {
            (2.0 * half / last as f64).min(9.0)
        } else {
            0.0
        };
        let first = match out
            .iter()
            .position(|&(index, input)| ways[index][input] == Way::Straight)
        {
            Some(anchor) => {
                let line = level[out[anchor].0];
                if anchor > 0 {
                    pitch = pitch.min((line - (mid - half)) / anchor as f64);
                }
                if anchor < last {
                    pitch = pitch.min((mid + half - line) / (last - anchor) as f64);
                }
                pitch = pitch.max(0.0);
                line - pitch * anchor as f64
            }
            None => mid - pitch * last as f64 / 2.0,
        };
        for (place, &(index, input)) in out.iter().enumerate() {
            leave[index][input] = first + pitch * place as f64;
        }
    }
    // One turn per transformation in each gap it turns in. Runs that go farther turn nearer their source, so turns nest.
    let mut turns: Vec<Vec<usize>> = vec![Vec::new(); depth];
    for (index, (link, paths)) in links.iter().zip(&ways).enumerate() {
        for (&from, way) in link.from.iter().zip(paths) {
            if *way == Way::Bypass
                && let Some(gap) = rank
                    .get(link.to)
                    .and_then(|row| turns.get_mut(row.saturating_sub(1)))
            {
                gap.push(index);
            }
            if matches!(way, Way::Exit | Way::Bypass)
                && let Some(gap) = rank.get(from).and_then(|&row| turns.get_mut(row))
                && !gap.contains(&index)
            {
                gap.push(index);
            }
        }
    }
    for (gap, set) in turns.iter_mut().enumerate() {
        let key = |index: usize| {
            let from: Vec<f64> = links
                .get(index)
                .into_iter()
                .flat_map(|link| {
                    link.from.iter().enumerate().filter_map(|(input, &from)| {
                        let way = ways.get(index)?.get(input)?;
                        if *way == Way::Bypass && rank.get(link.to) == Some(&(gap + 1)) {
                            rails.get(*lane.get(link.to)?).copied()
                        } else if rank.get(from) == Some(&gap)
                            && matches!(way, Way::Exit | Way::Bypass)
                        {
                            leave.get(index)?.get(input).copied()
                        } else {
                            None
                        }
                    })
                })
                .collect();
            if level[index] < from.iter().sum::<f64>() / from.len().max(1) as f64 {
                (0, level[index])
            } else {
                (1, -level[index])
            }
        };
        set.sort_by(|&a, &b| {
            let (x, y) = (key(a), key(b));
            x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then(a.cmp(&b))
        });
    }
    // Each gap holds its turns, then the labels and arrowheads of what enters the next rank.
    let mut band = vec![0.0f64; depth];
    for item in 0..count {
        band[rank[item]] = band[rank[item]].max(size(item).0);
    }
    if let Some(first) = band.first_mut() {
        for link in links
            .iter()
            .filter(|link| link.folded_source(rank).is_some())
        {
            *first = first.max(pill(link));
        }
    }
    let mut start = vec![PAD];
    let mut position = PAD;
    // At three or more chips per rank, leave room for the separate turn
    // tracks by narrowing horizontal gaps. Keep sparse chains spread out.
    let (lead, trailing) = if down {
        (18.0, 24.0)
    } else if depth >= 4 && count >= 3 * depth {
        (14.0, 22.0)
    } else {
        (32.0, 34.0)
    };
    for (r, (bends, &previous)) in (1..depth).zip(turns.iter().zip(&band)) {
        let mut turning = if bends.is_empty() {
            0.0
        } else {
            12.0 + bends.iter().skip(1).map(|_| TRACK).sum::<f64>()
        };
        if links
            .iter()
            .zip(&ways)
            .any(|(link, paths)| rank.get(link.to) == Some(&r) && paths.contains(&Way::Under))
        {
            turning = if bends.is_empty() {
                20.0
            } else {
                turning + TRACK
            };
        }
        let labels = (0..count)
            .filter(|&item| rank[item] == r)
            .map(|item| zone[item])
            .fold(0.0, f64::max);
        let gap = turning + lead + labels.max(6.0) + trailing;
        // Without turns a longer terminal chip can extend beside the labels
        // in other lanes. Leave the first column intact for centered entries.
        let width = if !down && r > 1 && turning < 0.5 {
            rank.iter()
                .zip(&lane)
                .enumerate()
                .filter(|&(_, (&column, &row))| column == r - 1 && !free(r, row))
                .map(|(item, _)| size(item).0)
                .fold(previous - labels, f64::max)
        } else {
            previous
        };
        position += width + gap;
        start.push(position);
        // Center the entire queue between the last turn and the reserved arrowhead.
        for (link, end) in links.iter().zip(&mut queue) {
            if rank.get(link.to) == Some(&r)
                && let Some(width) = zone.get(link.to)
            {
                *end += (gap - turning - width - HEAD - 4.0) / 2.0;
            }
        }
    }
    let length = position + band.last().copied().unwrap_or_default() + PAD;
    let track = |gap: usize, index: usize| {
        start[gap]
            + band[gap]
            + 10.0
            + TRACK
                * turns[gap]
                    .iter()
                    .position(|&other| other == index)
                    .unwrap_or(0) as f64
    };
    let mut boxes: Vec<Area> = (0..count)
        .map(|item| {
            (
                start[rank[item]],
                middle[lane[item]] - size(item).1 / 2.0,
                size(item).0,
                size(item).1,
            )
        })
        .collect();
    // Both ends of a drop share the center of the first column.
    for link in links {
        if let Some(from) = link.folded_source(rank)
            && let Some(width) = band.first()
        {
            for item in [from, link.to] {
                if let Some(area) = boxes.get_mut(item) {
                    area.0 += (width - area.2) / 2.0;
                }
            }
        }
    }
    // Ports on the two sides across the flow; a run that goes farther leaves nearer the back, so side exits nest too.
    for item in 0..count {
        for toward in [false, true] {
            let mut out: Vec<(usize, usize)> = Vec::new();
            for (index, link) in links.iter().enumerate() {
                for (input, &from) in link.from.iter().enumerate() {
                    if from == item
                        && ways[index][input] == Way::Side
                        && (lane[link.to] > lane[item]) == toward
                    {
                        out.push((index, input));
                    }
                }
            }
            out.sort_by_key(|&(index, _)| {
                (
                    std::cmp::Reverse(lane[links[index].to].abs_diff(lane[item])),
                    index,
                )
            });
            for (place, &(index, input)) in out.iter().enumerate() {
                along[index][input] =
                    boxes[item].0 + boxes[item].2 * (place + 1) as f64 / (out.len() + 1) as f64;
            }
        }
    }
    let (mut runs, mut tips, mut spots) = (
        Vec::with_capacity(links.len()),
        Vec::with_capacity(links.len()),
        Vec::with_capacity(links.len()),
    );
    for (index, (link, &offset)) in links.iter().zip(&queue).enumerate() {
        let (to, line) = (boxes[link.to], level[index]);
        if let Some(own) = link.folded_source(rank).and_then(|from| boxes.get(from)) {
            let (x, top) = (to.0 + to.2 / 2.0, own.1 + own.3);
            let (width, height) = tag(index);
            runs.push(vec![vec![(x, top), (x, to.1 - 2.0)]]);
            tips.push((x, to.1));
            spots.push((x - width / 2.0, (top + to.1 - height) / 2.0, width, height));
            continue;
        }
        let (long, across) = tag(index);
        let label = to.0 - offset - long;
        // Every input reaches the level of its port; the earliest arrival carries the run to the target.
        let mut reach: Vec<Vec<(f64, f64)>> = link
            .from
            .iter()
            .enumerate()
            .map(|(input, &from)| {
                let (own, port) = (boxes[from], leave[index][input]);
                match ways[index][input] {
                    Way::Straight => vec![(own.0 + own.2, line)],
                    Way::Under => {
                        let (x, y) = (own.0 + own.2 / 2.0, own.1 + own.3);
                        let join = label - 26.0;
                        vec![(x, y), (x, y + 18.0), (join, y + 18.0), (join, line)]
                    }
                    Way::Side => vec![
                        (
                            along[index][input],
                            if line > own.1 { own.1 + own.3 } else { own.1 },
                        ),
                        (along[index][input], line),
                    ],
                    Way::Exit => {
                        let at = track(rank[from], index);
                        vec![(own.0 + own.2, port), (at, port), (at, line)]
                    }
                    Way::Bypass => {
                        let rail = lane
                            .get(link.to)
                            .and_then(|&col| rails.get(col))
                            .copied()
                            .unwrap_or(PAD);
                        let depart = track(rank.get(from).copied().unwrap_or(0), index);
                        let arrive = track(
                            rank.get(link.to).copied().unwrap_or(1).saturating_sub(1),
                            index,
                        );
                        vec![
                            (own.0 + own.2, port),
                            (depart, port),
                            (depart, rail),
                            (arrive, rail),
                            (arrive, line),
                        ]
                    }
                    Way::Back => {
                        let (out, rail, back) =
                            (own.0 + own.2 + 8.0, breadth - 1.0, to.0 - HEAD - 2.0);
                        vec![
                            (own.0 + own.2, port),
                            (out, port),
                            (out, rail),
                            (back, rail),
                            (back, line),
                        ]
                    }
                }
            })
            .collect();
        let spine = (0..reach.len())
            .min_by(|&a, &b| {
                reach[a]
                    .last()
                    .map_or(0.0, |point| point.0)
                    .total_cmp(&reach[b].last().map_or(0.0, |point| point.0))
            })
            .unwrap_or(0);
        let mut order: Vec<usize> = (0..reach.len()).collect();
        order.sort_by(|&a, &b| {
            (a != spine)
                .cmp(&(b != spine))
                .then(
                    (leave[index][a] - line)
                        .abs()
                        .total_cmp(&(leave[index][b] - line).abs()),
                )
                .then(a.cmp(&b))
        });
        // Shared parts are drawn once, so a dashed run stays dashed: later inputs stop where they meet what is drawn.
        let mut covered: Vec<(usize, f64, f64)> = Vec::new();
        let mut lines: Vec<Vec<(f64, f64)>> = Vec::with_capacity(reach.len());
        for input in order {
            let mut points = std::mem::take(&mut reach[input]);
            let (gap, port) = (rank[link.from[input]], leave[index][input]);
            if input == spine {
                if ways[index][input] == Way::Exit {
                    covered.push((gap, port.min(line), port.max(line)));
                }
                points.push((to.0 - 2.0, line));
            } else {
                match ways[index][input] {
                    Way::Exit => match covered.iter_mut().find(|part| part.0 == gap) {
                        Some(part) => {
                            points.pop();
                            let at = points.last().map_or(0.0, |point| point.0);
                            if port < part.1 - 0.5 {
                                points.push((at, part.1));
                                part.1 = port;
                            } else if port > part.2 + 0.5 {
                                points.push((at, part.2));
                                part.2 = port;
                            } else {
                                points.push((at, port + (line - port).clamp(-6.0, 6.0)));
                            }
                        }
                        None => {
                            covered.push((gap, port.min(line), port.max(line)));
                            let at = points.last().map_or(0.0, |point| point.0);
                            points.push((at + 6.0, line));
                        }
                    },
                    Way::Side => {
                        let at = points.last().map_or(0.0, |point| point.0);
                        points.push((at + 6.0, line));
                    }
                    Way::Under | Way::Bypass => {}
                    Way::Straight => continue,
                    Way::Back => points.push((to.0 - 2.0, line)),
                }
            }
            lines.push(points);
        }
        runs.push(lines);
        tips.push((to.0, line));
        spots.push((label, line - across / 2.0, long, across));
    }
    // What makes a figure hard to trace, heaviest first: a run through a chip, a label
    // in the way, runs that share a line or cross, turns, length, then size and order.
    let mut cost = 1e4 * blocked as f64 + 0.04 * breadth + 0.01 * length;
    if down {
        cost += (breadth - MID_WIDTH).max(0.0) * 10.0;
    }
    let mut segments: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    for (index, lines) in runs.iter().enumerate() {
        for points in lines {
            cost += 6.0 * points.len().saturating_sub(2) as f64;
            for pair in points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                cost += 0.02 * ((a.0 - b.0).abs() + (a.1 - b.1).abs());
                segments.push((
                    index,
                    a.0.min(b.0),
                    a.1.min(b.1),
                    a.0.max(b.0),
                    a.1.max(b.1),
                ));
            }
        }
    }
    let over = |part: &(usize, f64, f64, f64, f64), area: &Area, margin: f64| {
        part.1 < area.0 + area.2 + margin
            && area.0 - margin < part.3
            && part.2 < area.1 + area.3 + margin
            && area.1 - margin < part.4
    };
    for part in &segments {
        cost += 2000.0 * boxes.iter().filter(|area| over(part, area, 0.0)).count() as f64;
        cost += 400.0
            * spots
                .iter()
                .enumerate()
                .filter(|(index, area)| *index != part.0 && over(part, area, 4.0))
                .count() as f64;
    }
    for (index, spot) in spots.iter().enumerate() {
        let others: Vec<Area> = boxes.iter().chain(&spots[index + 1..]).copied().collect();
        if !clear(spot, &others) {
            cost += 400.0;
        }
    }
    for (at, a) in segments.iter().enumerate() {
        for b in &segments[at + 1..] {
            if a.0 == b.0 {
                continue;
            }
            let (flat_a, flat_b) = (a.2 == a.4, b.2 == b.4);
            if flat_a != flat_b {
                let (flat, tall) = if flat_a { (a, b) } else { (b, a) };
                if tall.1 > flat.1 - 0.5
                    && tall.1 < flat.3 + 0.5
                    && flat.2 > tall.2 - 0.5
                    && flat.2 < tall.4 + 0.5
                {
                    cost += 60.0;
                }
            } else if flat_a {
                if (a.2 - b.2).abs() < 2.0 && a.1 < b.3 - 1.0 && b.1 < a.3 - 1.0 {
                    cost += 250.0;
                }
            } else if (a.1 - b.1).abs() < 2.0 && a.2 < b.4 - 1.0 && b.2 < a.4 - 1.0 {
                cost += 250.0;
            }
        }
    }
    for a in 0..count {
        for b in 0..count {
            if rank[a] == rank[b] && turn[a] < turn[b] && lane[a] > lane[b] {
                cost += 4.0;
            }
        }
    }
    // Keep a chain straight through a comparison. A join with fresh sources
    // instead continues their row above the chain.
    for (index, link) in links.iter().enumerate() {
        if !down && let Some((anchor, fresh)) = link.join(links, rank) {
            if lane.get(link.to).map(|row| row + usize::from(fresh)) != lane.get(anchor).copied() {
                cost += 30.0;
            }
        } else if let Some(input) = link
            .from
            .iter()
            .position(|&from| links.iter().any(|other| other.to == from))
            && ways[index][input] != Way::Straight
        {
            cost += 10.0;
        }
    }
    Plan {
        cost,
        extent: (length, breadth),
        boxes,
        runs,
        tips,
        spots,
    }
}
/// The connected part every chip belongs to, named by its lowest chip.
fn parts(count: usize, links: &[Link<'_>]) -> Vec<usize> {
    let mut part: Vec<usize> = (0..count).collect();
    for _ in 0..count {
        for link in links {
            for &from in &link.from {
                let low = part[from].min(part[link.to]);
                part[from] = low;
                part[link.to] = low;
            }
        }
    }
    part
}
/// A first placement: each connected part takes its own lanes in declared order,
/// a chip sits in line with what first feeds it,
/// siblings below it in relation order, and a chip nothing feeds sits just above
/// the input its target is in line with.
fn seed(
    links: &[Link<'_>],
    rank: &[usize],
    turn: &[usize],
    part: &[usize],
    down: bool,
) -> Vec<i32> {
    const UNSET: i32 = i32::MIN;
    let count = rank.len();
    let fed: Vec<bool> = (0..count)
        .map(|item| links.iter().any(|link| link.to == item))
        .collect();
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|&item| (turn[item], item));
    let mut groups: Vec<usize> = Vec::new();
    for &item in &order {
        if !groups.contains(&part[item]) {
            groups.push(part[item]);
        }
    }
    order.sort_by_key(|&item| (rank[item], turn[item], item));
    let mut lane = vec![UNSET; count];
    let mut base = 0i32;
    for group in groups {
        let members: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&item| part[item] == group)
            .collect();
        let taken = |lane: &[i32], item: usize, at: i32| {
            members
                .iter()
                .any(|&other| other != item && rank[other] == rank[item] && lane[other] == at)
        };
        for &item in &members {
            if fed.get(item) == Some(&false)
                && (rank.get(item) > members.first().and_then(|&first| rank.get(first))
                    || links
                        .iter()
                        .any(|link| link.folded_source(rank) == Some(item)))
            {
                continue;
            }
            let mut at = links
                .iter()
                .filter(|link| link.to == item)
                .flat_map(|link| link.from.iter())
                .map(|&from| lane[from])
                .find(|&known| known != UNSET)
                .unwrap_or(base);
            if !down
                && let Some((anchor, fresh)) = links
                    .iter()
                    .find(|link| link.to == item)
                    .and_then(|link| link.join(links, rank))
                && let Some(&known) = lane.get(anchor)
                && known != UNSET
            {
                at = known - i32::from(fresh);
            }
            while taken(&lane, item, at) {
                at += 1;
            }
            lane[item] = at;
        }
        for &item in members.iter().rev() {
            if lane[item] != UNSET {
                continue;
            }
            let target = links.iter().find(|link| link.from.contains(&item));
            let beside = !down && target.is_some_and(|link| link.join(links, rank).is_some());
            let mut at = target
                .and_then(|link| lane.get(link.to).copied())
                .filter(|&known| known != UNSET)
                .map_or(base, |known| known - i32::from(!beside));
            while taken(&lane, item, at) {
                at -= 1;
            }
            lane[item] = at;
        }
        let low = members.iter().map(|&item| lane[item]).min().unwrap_or(base);
        for &item in &members {
            lane[item] += base - low;
        }
        base = members.iter().map(|&item| lane[item]).max().unwrap_or(base) + 1;
    }
    lane
}
/// The seed placement, then single moves and swaps across the flow while they make the figure easier to trace.
fn settle(
    chips: &[Chip<'_>],
    links: &[Link<'_>],
    rank: &[usize],
    turn: &[usize],
    part: &[usize],
    down: bool,
) -> Plan {
    let count = chips.len();
    let mut lanes = seed(links, rank, turn, part, down);
    let mut best = route(chips, links, rank, &lanes, turn, down);
    for _ in 0..6 {
        let mut better = false;
        for item in 0..count {
            let (low, high) = (
                lanes.iter().copied().min().unwrap_or(0) - 1,
                lanes.iter().copied().max().unwrap_or(0) + 1,
            );
            for lane in low..=high {
                if lane == lanes[item] {
                    continue;
                }
                let mut trial = lanes.clone();
                if let Some(other) =
                    (0..count).find(|&other| rank[other] == rank[item] && trial[other] == lane)
                {
                    trial[other] = trial[item];
                }
                trial[item] = lane;
                if links.iter().any(|link| {
                    link.folded_source(rank)
                        .is_some_and(|from| trial.get(from) >= trial.get(link.to))
                }) {
                    continue;
                }
                let plan = route(chips, links, rank, &trial, turn, down);
                if plan.cost + 1e-6 < best.cost {
                    best = plan;
                    lanes = trial;
                    better = true;
                }
            }
        }
        if !better {
            break;
        }
    }
    best
}
const MID_WIDTH: f64 = 680.0;

/// Give a wide fork two or more balanced rows. Place terminal siblings first
/// so the continuing branches stay next to their joins. Propagate the extra
/// ranks through descendants, keeping late inputs beside their consumers.
fn wrap_forks(chips: &[Chip<'_>], links: &[Link<'_>], rank: &mut [usize]) {
    for parent in 0..chips.len() {
        let mut targets: Vec<_> = links.iter().filter(|link| link.from == [parent]).collect();
        if targets.len() <= 3 {
            continue;
        }
        let width = targets
            .iter()
            .filter_map(|link| {
                chips
                    .get(link.to)
                    .map(|chip| chip.width.max(pill(link)) + 16.0)
            })
            .sum::<f64>()
            - 8.0;
        // Include independent inputs that share the fork's rank.
        let start = rank.get(parent).copied().unwrap_or_default() + 1;
        let peers = chips
            .iter()
            .enumerate()
            .filter(|(item, _)| {
                rank.get(*item) == Some(&start) && !targets.iter().any(|target| target.to == *item)
            })
            .map(|(_, chip)| chip.width + 16.0)
            .sum::<f64>();
        if width + peers <= MID_WIDTH {
            continue;
        }
        targets.sort_by_key(|target| links.iter().any(|link| link.from.contains(&target.to)));
        let rows = targets.len().div_ceil(3);
        for (index, link) in targets.iter().enumerate() {
            if let Some(row) = rank.get_mut(link.to) {
                *row = (*row).max(start + ((index + 1) * rows - 1) / targets.len());
            }
        }
        for _ in 0..chips.len() {
            for link in links {
                let next = link
                    .from
                    .iter()
                    .filter_map(|&from| rank.get(from))
                    .max()
                    .copied()
                    .unwrap_or(0)
                    + 1;
                if let Some(row) = rank.get_mut(link.to) {
                    *row = (*row).max(next.min(chips.len() - 1));
                }
            }
        }
        for item in 0..chips.len() {
            if !links.iter().any(|link| link.to == item)
                && let Some(next) = links
                    .iter()
                    .filter(|link| link.from.contains(&item))
                    .filter_map(|link| rank.get(link.to))
                    .min()
                    .copied()
                && let Some(row) = rank.get_mut(item)
            {
                *row = next.saturating_sub(1);
            }
        }
    }
}

/// Occupied rank and lane intervals in flow coordinates. Reserve the entire
/// corridor of every run, including its arrow and the corners of turns.
fn occupied(plan: &Plan) -> Vec<Area> {
    let mut cells: Vec<_> = plan.boxes.iter().chain(&plan.spots).copied().collect();
    for run in plan.runs.iter().flatten() {
        for pair in run.windows(2) {
            if let &[a, b] = pair {
                cells.push((
                    a.0.min(b.0) - 5.0,
                    a.1.min(b.1) - 5.0,
                    (a.0 - b.0).abs() + 10.0,
                    (a.1 - b.1).abs() + 10.0,
                ));
            }
        }
    }
    cells
}

/// Try every populated rank from the top. Each overlapping rank interval
/// excludes a range of horizontal offsets. The first free offset is either
/// the left margin or the right boundary of one of those ranges.
fn pocket(
    seated: &[Area],
    ranks: &[f64],
    plan: &Plan,
    width: f64,
    extent: (f64, f64),
) -> (f64, f64) {
    let incoming = occupied(plan);
    for &top in ranks {
        let mut excluded = Vec::new();
        for &(y, x, h, w) in &incoming {
            for &(row, left, height, span) in seated {
                if top + y < row + height + 12.0 && row < top + y + h + 12.0 {
                    excluded.push((left - x - w - 12.0, left + span - x + 12.0));
                }
            }
        }
        excluded.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut shift = 0.0;
        for (start, end) in excluded {
            if start < shift && end > shift {
                shift = end;
            }
        }
        if shift + plan.extent.1 <= width {
            return (top, shift);
        }
    }
    // Only a new band below all occupied ranks can move freely across the drawing.
    (extent.0 + 16.0, ((extent.1 - plan.extent.1) / 2.0).max(0.0))
}

impl Plan {
    // Labels on the outermost ports can extend beyond either edge of a chip.
    fn include_labels(&mut self) {
        let mut shift = 0.0_f64;
        for &(_, across, _, size) in &self.spots {
            shift = shift.max(4.0 - across);
            self.extent.1 = self.extent.1.max(across + size + 4.0);
        }
        if shift > 0.0 {
            self.translate(0.0, shift);
        }
    }

    fn translate(&mut self, down: f64, across: f64) {
        for area in self.boxes.iter_mut().chain(&mut self.spots) {
            area.0 += down;
            area.1 += across;
        }
        for point in self
            .runs
            .iter_mut()
            .flatten()
            .flatten()
            .chain(&mut self.tips)
        {
            point.0 += down;
            point.1 += across;
        }
        self.extent.0 += down;
        self.extent.1 += across;
    }
}

/// Route components separately so a wide lower rank never reserves its
/// entire width above it. Keep the original chip and link order in the SVG.
fn packed_down(chips: &[Chip<'_>], links: &[Link<'_>], part: &[usize]) -> Plan {
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for (item, &group) in part.iter().enumerate() {
        groups.entry(group).or_default().push(item);
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    // Keep pipelines in declared order and fill their gaps with isolated pairs last.
    groups.sort_by_key(|items| items.len() <= 2);
    let mut result = Plan {
        cost: 0.0,
        extent: (0.0, 0.0),
        boxes: vec![(0.0, 0.0, 0.0, 0.0); chips.len()],
        runs: vec![Vec::new(); links.len()],
        tips: vec![(0.0, 0.0); links.len()],
        spots: vec![(0.0, 0.0, 0.0, 0.0); links.len()],
    };
    let mut cells = Vec::new();
    let mut rows = Vec::new();
    let mut width = MID_WIDTH;
    for items in groups {
        let local = |item: &usize| items.binary_search(item).ok();
        let subset: Vec<_> = items
            .iter()
            .filter_map(|&i| chips.get(i).cloned())
            .collect();
        let (indices, edges): (Vec<_>, Vec<_>) = links
            .iter()
            .enumerate()
            .filter_map(|(i, link)| {
                Some((
                    i,
                    Link {
                        to: local(&link.to)?,
                        from: link.from.iter().filter_map(local).collect(),
                        ..link.clone()
                    },
                ))
            })
            .unzip();
        let count = subset.len();
        let mut rank = ranks(count, &edges);
        wrap_forks(&subset, &edges, &mut rank);
        let mut plan = settle(
            &subset,
            &edges,
            &rank,
            &turns(count, &edges),
            &vec![0; count],
            true,
        );
        plan.include_labels();
        if cells.is_empty() {
            width = width.max(plan.extent.1);
        } else {
            let (top, shift) = pocket(&cells, &rows, &plan, width, result.extent);
            plan.translate(top, shift);
        }
        rows.extend(plan.boxes.iter().map(|area| area.0 - 4.0));
        rows.sort_by(f64::total_cmp);
        rows.dedup();
        cells.extend(occupied(&plan));
        result.extent.0 = result.extent.0.max(plan.extent.0);
        result.extent.1 = result.extent.1.max(plan.extent.1);
        for (item, area) in items.into_iter().zip(plan.boxes) {
            if let Some(slot) = result.boxes.get_mut(item) {
                *slot = area;
            }
        }
        for (((index, runs), tip), spot) in indices
            .into_iter()
            .zip(plan.runs)
            .zip(plan.tips)
            .zip(plan.spots)
        {
            if let (Some(path), Some(head), Some(label)) = (
                result.runs.get_mut(index),
                result.tips.get_mut(index),
                result.spots.get_mut(index),
            ) {
                *path = runs;
                *head = tip;
                *label = spot;
            }
        }
    }
    result
}

fn layered(chips: &[Chip<'_>], links: &[Link<'_>], down: bool) -> Drawing {
    let count = chips.len();
    let (mut rank, turn, part) = (
        ranks(count, links),
        turns(count, links),
        parts(count, links),
    );
    let entry = turn
        .iter()
        .enumerate()
        .min_by_key(|(_, value)| *value)
        .map(|(index, _)| index);
    let best = if down {
        packed_down(chips, links, &part)
    } else {
        fold_entries(&mut rank, &part, links);
        let mut plan = settle(chips, links, &rank, &turn, &part, false);
        plan.include_labels();
        plan
    };
    layered_drawing(&best, links, &rank, entry, down)
}

fn layered_drawing(
    best: &Plan,
    links: &[Link<'_>],
    rank: &[usize],
    entry: Option<usize>,
    down: bool,
) -> Drawing {
    let flip = |(along, across): (f64, f64)| {
        if down {
            (across, along)
        } else {
            (along, across)
        }
    };
    let area = |a: Area| if down { (a.1, a.0, a.3, a.2) } else { a };
    let edges = best
        .runs
        .iter()
        .zip(&best.tips)
        .zip(&best.spots)
        .zip(links)
        .map(|(((lines, &tip), &spot), link)| {
            let path: String = lines
                .iter()
                .map(|points| stroke(&points.iter().map(|&point| flip(point)).collect::<Vec<_>>()))
                .collect();
            let (x, y) = flip(tip);
            // Arrowheads stop just short of the chip they point at.
            (
                path,
                if down || link.folded_source(rank).is_some() {
                    format!("M{x:.1} {:.1}l-5 -10h10z", y - 1.0)
                } else {
                    format!("M{:.1} {y:.1}l-10 -5v10z", x - 1.0)
                },
                area(spot),
            )
        })
        .collect();
    let (width, height) = flip(best.extent);
    Drawing {
        width,
        height,
        boxes: best.boxes.iter().map(|&b| area(b)).collect(),
        edges,
        entry,
    }
}
/// The same transformations as an indented tree for frames too narrow for
/// layers: each chip on its own row under what produces it, siblings at one
/// indent, the verb directly above its target. A chip that nothing feeds takes
/// the row just above its target. Runs a tree cannot draw as an elbow from the
/// row above use a short rail in the left margin.
fn tree(chips: &[Chip<'_>], links: &[Link<'_>]) -> Drawing {
    const INDENT: f64 = 24.0;
    let count = chips.len();
    let depth = ranks(count, links);
    let late: Vec<bool> = (0..count)
        .map(|item| depth[item] > 0 && !links.iter().any(|link| link.to == item))
        .collect();
    // Rows follow the transformations: a chip appears once everything feeding it has.
    let mut waiting = vec![0usize; count];
    for link in links {
        waiting[link.to] += link.from.iter().filter(|&&from| !late[from]).count();
    }
    let (mut rows, mut stack): (Vec<usize>, Vec<usize>) = (
        Vec::with_capacity(count),
        (0..count)
            .rev()
            .filter(|&item| waiting[item] == 0 && !late[item])
            .collect(),
    );
    let mut seen = vec![false; count];
    while rows.len() < count {
        let item = match stack.pop() {
            Some(item) => item,
            None => match (0..count).find(|&item| !seen[item]) {
                Some(item) => item,
                None => break,
            },
        };
        if seen[item] {
            continue;
        }
        for link in links.iter().filter(|link| link.to == item) {
            for &from in &link.from {
                if late[from] && !seen[from] {
                    seen[from] = true;
                    rows.push(from);
                }
            }
        }
        seen[item] = true;
        rows.push(item);
        for link in links.iter().rev().filter(|link| link.from.contains(&item)) {
            waiting[link.to] = waiting[link.to].saturating_sub(1);
            if waiting[link.to] == 0 && !seen[link.to] {
                stack.push(link.to);
            }
        }
    }
    let mut row = vec![0usize; count];
    for (index, &item) in rows.iter().enumerate() {
        row[item] = index;
    }
    // One input directly above, with only its own descendants between, is the tree parent.
    let parent: Vec<Option<usize>> = links
        .iter()
        .map(|link| match link.from.as_slice() {
            &[from]
                if row[from] < row[link.to]
                    && rows[row[from] + 1..row[link.to]]
                        .iter()
                        .all(|&between| depth[between] > depth[from]) =>
            {
                Some(from)
            }
            _ => None,
        })
        .collect();
    let mut spans: Vec<(usize, usize, usize)> = links
        .iter()
        .enumerate()
        .filter(|(index, _)| parent[*index].is_none())
        .map(|(index, link)| {
            let ends = link
                .from
                .iter()
                .map(|&from| row[from])
                .chain([row[link.to]]);
            (
                index,
                ends.clone().min().unwrap_or(0),
                ends.max().unwrap_or(0),
            )
        })
        .collect();
    spans.sort_by_key(|span| span.2 - span.1);
    let mut rails: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut rail_of = BTreeMap::new();
    for &(index, low, high) in &spans {
        let lane = rails
            .iter()
            .position(|taken| taken.iter().all(|&(a, b)| high < a || b < low))
            .unwrap_or(rails.len());
        if lane == rails.len() {
            rails.push(Vec::new());
        }
        rails[lane].push((low, high));
        rail_of.insert(index, lane);
    }
    let pad = 4.0;
    let margin = pad
        + if rails.is_empty() {
            0.0
        } else {
            6.0 + 12.0 * rails.len() as f64
        };
    let mut top = vec![pad; count];
    for index in 1..rows.len() {
        top[rows[index]] = top[rows[index - 1]]
            + CHIP_HEIGHT
            + links
                .iter()
                .filter(|link| link.to == rows[index])
                .map(|link| rise(link) + 12.0)
                .fold(14.0, f64::max);
    }
    let boxes: Vec<Area> = (0..count)
        .map(|item| {
            (
                margin + depth[item] as f64 * INDENT,
                top[item],
                chips[item].width,
                CHIP_HEIGHT,
            )
        })
        .collect();
    let mut queue: Vec<f64> = (0..count).map(|item| boxes[item].0).collect();
    let mut width = boxes.iter().map(|b| b.0 + b.2).fold(0.0, f64::max);
    let mut edges = Vec::with_capacity(links.len());
    let (mut left, mut hung) = (vec![0usize; count], vec![0.0f64; count]);
    for (index, link) in links.iter().enumerate() {
        let to = boxes[link.to];
        let (level, arrive) = (to.1 + to.3 / 2.0, to.0 - 2.0);
        let mut path = String::new();
        if let Some(from) = parent[index] {
            // Siblings hang from one trunk; each draws only the part below the sibling above, in its own outcome.
            let trunk = boxes[from].0 + 12.0;
            let hang = if hung[from] > 0.0 && hung[from] < level - 6.0 {
                hung[from]
            } else {
                boxes[from].1 + boxes[from].3
            };
            hung[from] = level - 6.0;
            path.push_str(&format!(
                "M{trunk:.1} {hang:.1}V{:.1}Q{trunk:.1} {level:.1} {:.1} {level:.1}H{arrive:.1}",
                level - 6.0,
                trunk + 6.0
            ));
        } else {
            let rail = margin - 8.0 - 12.0 * rail_of.get(&index).copied().unwrap_or(0) as f64;
            // The input farthest from the target draws the rail; the others join it with a stub.
            let far = link.from.iter().copied().max_by(|&a, &b| {
                (boxes[a].1 - level)
                    .abs()
                    .total_cmp(&(boxes[b].1 - level).abs())
            });
            for &from in &link.from {
                // A chip's left side gives each run its own port: the arrow that enters keeps the middle.
                let turn = if level > boxes[from].1 + boxes[from].3 / 2.0 {
                    6.0
                } else {
                    -6.0
                };
                let start = boxes[from].1
                    + boxes[from].3 / 2.0
                    + 1.5
                        * turn
                        * (left[from] + usize::from(links.iter().any(|other| other.to == from)))
                            as f64;
                left[from] += 1;
                if Some(from) == far {
                    path.push_str(&format!("M{:.1} {start:.1}H{:.1}Q{rail:.1} {start:.1} {rail:.1} {:.1}V{:.1}Q{rail:.1} {level:.1} {:.1} {level:.1}H{arrive:.1}", boxes[from].0, rail + 6.0, start + turn, level - turn, rail + 6.0));
                } else {
                    path.push_str(&format!("M{:.1} {start:.1}H{rail:.1}", boxes[from].0));
                }
            }
        }
        let spot = (
            queue[link.to],
            to.1 - 6.0 - rise(link),
            pill(link),
            rise(link),
        );
        queue[link.to] = spot.0 + spot.2 + 6.0;
        width = width.max(spot.0 + spot.2);
        edges.push((
            path,
            format!("M{:.1} {level:.1}l-8 -4.5v9z", to.0 - 1.0),
            spot,
        ));
    }
    Drawing {
        width: width + pad,
        height: rows
            .last()
            .map_or(pad, |&item| boxes[item].1 + boxes[item].3)
            + pad,
        boxes,
        edges,
        entry: rows.first().copied(),
    }
}

/// Render inline UTF-8 artifacts and host-owned external artifact declarations.
/// Inline digests bind exact content, not producer claims. The host captures and
/// inventory-binds external bytes; this component never reads or validates them.
pub fn render_fragment(
    source: &[u8],
    scope: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    render_fragment_with_palette(source, scope, None, limits, cancel)
}

/// As [`render_fragment`]. A supplied `regen.diagram-palette/1` is admitted and
/// validated; the lineage itself stays neutral and paints only check outcomes,
/// which hosts restyle through the `--rgs-*` custom properties.
pub fn render_fragment_with_palette(
    source: &[u8],
    scope: &str,
    palette: Option<&[u8]>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    render(source, scope, palette, None, limits, cancel)
}

/// Render a showcase whose explorer trace is supplied separately from the control
/// document. Its external artifact must bind these exact bytes; no href is read.
///
/// # Errors
/// Returns an error for an invalid showcase, an unbound trace or a resource outside the selected limits.
pub fn render_fragment_with_trace(
    source: &[u8],
    scope: &str,
    trace: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    render(source, scope, None, Some(trace), limits, cancel)
}

fn render(
    source: &[u8],
    scope: &str,
    palette: Option<&[u8]>,
    external_trace: Option<&[u8]>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    // Relations that share a target and a verb are one transformation with several inputs.
    struct Step<'a> {
        from: Vec<usize>,
        to: usize,
        label: &'a str,
        check: Option<&'a Check>,
    }
    impl Step<'_> {
        fn outcome(&self) -> Outcome {
            self.check.map_or(Outcome::Unchecked, |check| check.outcome)
        }
        fn measure(&self) -> Option<&Measure> {
            self.check.and_then(|check| check.measure.as_ref())
        }
        fn title(&self) -> &str {
            self.check.map_or(self.label, |check| check.title.as_str())
        }
        fn summary(&self) -> &str {
            self.check
                .map_or("No check was computed for this transformation.", |check| {
                    check.summary.as_str()
                })
        }
        /// "30 of 30 typed values, reversible to the byte", as far as the producer assessed.
        fn assessed(&self) -> String {
            let Some(check) = self.check else {
                return String::new();
            };
            check
                .measure
                .iter()
                .map(|measure| {
                    format!(
                        "{} of {} {}",
                        grouped(measure.covered),
                        grouped(measure.total),
                        escape(&measure.unit)
                    )
                })
                .chain(
                    check
                        .reversible
                        .iter()
                        .map(|turn| turn.word().to_lowercase()),
                )
                .collect::<Vec<_>>()
                .join(", ")
        }
        /// The first three omitted parts by name, then a count of the rest; reasons stay in the record.
        fn omitted(&self) -> String {
            let parts: Vec<&Part> = self
                .check
                .iter()
                .flat_map(|check| &check.parts)
                .filter(|part| part.state == Carried::Omitted)
                .collect();
            if parts.is_empty() {
                return String::new();
            }
            let mut text = format!(
                "Omitted: {}",
                parts
                    .iter()
                    .take(3)
                    .map(|part| escape(&part.part))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            if parts.len() > 3 {
                text.push_str(&format!(", +{} more", parts.len() - 3));
            }
            text
        }
    }
    limits.validate()?;
    super::check(cancel)?;
    if !regen_core::valid_id(scope) || source.len() as u64 > limits.control_bytes {
        return Err(Error::invalid(
            "showcase",
            "invalid scope or oversized source",
        ));
    }
    if let Some(palette) = palette {
        if palette.len() > 65_536 {
            return Err(Error::invalid(
                "showcase_palette",
                "lineage palette exceeds 64KiB",
            ));
        }
        regen_formats::json::Document::parse_with_cancel(palette, limits, cancel)?;
        let palette: super::diagram::palette::Palette = serde_json::from_slice(palette)
            .map_err(|e| Error::invalid("showcase_palette", e.to_string()))?;
        super::diagram::validate_palette(&palette)?;
    }
    regen_formats::json::Document::parse_with_cancel(source, limits, cancel)?;
    let case: Showcase =
        serde_json::from_slice(source).map_err(|e| Error::invalid("showcase", e.to_string()))?;
    if case.format != FORMAT
        || case.title.is_empty()
        || case.artifacts.is_empty()
        || case.artifacts.len() > 32
        || case.relations.len() > 12
        || case.notes.len() > 32
    {
        return Err(Error::invalid(
            "showcase",
            "invalid format or artifact/relation/note population",
        ));
    }
    let mut ids = BTreeMap::new();
    let mut positions = BTreeMap::new();
    for (position, artifact) in case.artifacts.iter().enumerate() {
        super::check(cancel)?;
        let bytes = artifact.byte_len()?;
        if !regen_core::valid_id(&artifact.id)
            || artifact.label.is_empty()
            || !regen_core::valid_digest(&artifact.sha256)
            || bytes > limits.input_resource_bytes
            || artifact
                .content
                .as_deref()
                .is_some_and(|content| artifact.sha256 != sha256(content.as_bytes()))
            || artifact
                .href
                .as_deref()
                .is_some_and(|href| !local_href(href))
        {
            return Err(Error::invalid(
                "showcase_artifact",
                "duplicate/unsafe identity, invalid digest/body size or nonlocal download",
            ));
        }
        match ids.entry(artifact.id.as_str()) {
            Entry::Vacant(entry) => {
                entry.insert(sha256(artifact.id.as_bytes()));
            }
            Entry::Occupied(_) => {
                return Err(Error::invalid(
                    "showcase_artifact",
                    "duplicate artifact identity",
                ));
            }
        }
        positions.insert(artifact.id.as_str(), position);
    }
    let primary = |position: usize| case.artifacts[position].role.group() == "representation";
    let mut steps: Vec<Step<'_>> = Vec::new();
    let mut evidence: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); case.artifacts.len()];
    for relation in &case.relations {
        if !ids.contains_key(relation.from.as_str())
            || !ids.contains_key(relation.to.as_str())
            || relation.from == relation.to
            || relation.label.is_empty()
            || relation.label.chars().count() > 14
        {
            return Err(Error::invalid(
                "showcase_relation",
                "relation must name distinct retained artifacts with a label of 1–14 characters",
            ));
        }
        let (from, to) = (
            positions[relation.from.as_str()],
            positions[relation.to.as_str()],
        );
        for (near, far) in [(from, to), (to, from)] {
            if matches!(case.artifacts[far].role, Role::Evidence | Role::Trace) {
                evidence[near].insert(far);
            }
        }
        if let Some(check) = &relation.check {
            if !bounded(&check.title, 64)
                || !bounded(&check.summary, 280)
                || check.facts.len() > 6
                || check
                    .facts
                    .iter()
                    .any(|fact| !bounded(&fact.label, 40) || !bounded(&fact.value, 120))
            {
                return Err(Error::invalid(
                    "showcase_check",
                    "check needs a title of 1–64 characters, a summary of 1–280 and at most six bounded facts",
                ));
            }
            if check.counts.len() > 8
                || check.counts.iter().any(|row| {
                    !bounded(&row.title, 40)
                        || !matches!(row.outcome, None | Some(Outcome::Held | Outcome::Failed))
                })
                || (!check.counts.is_empty()
                    && (check.measure.is_some()
                        || check.reversible.is_some()
                        || check.outcome
                            != if check
                                .counts
                                .iter()
                                .any(|row| row.outcome == Some(Outcome::Failed))
                            {
                                Outcome::Failed
                            } else if check.counts.iter().any(|row| row.outcome.is_some()) {
                                Outcome::Held
                            } else {
                                Outcome::Unchecked
                            }))
                || check.groups.len() > 16
                || check.groups.iter().any(|group| {
                    !bounded(&group.title, 80)
                        || group.fields.is_empty()
                        || group.fields.len() > 24
                        || group
                            .fields
                            .iter()
                            .any(|field| !bounded(&field.label, 40) || !bounded(&field.value, 120))
                })
            {
                return Err(Error::invalid(
                    "showcase_check",
                    "use bounded field groups and counted claims; the step holds when every counted claim holds",
                ));
            }
            if check.measure.as_ref().is_some_and(|measure| {
                measure.total == 0 || measure.covered > measure.total || !bounded(&measure.unit, 24)
            }) {
                return Err(Error::invalid(
                    "showcase_check",
                    "measure needs covered ≤ total, a total of at least 1 and a unit of 1–24 characters",
                ));
            }
            if check.parts.len() > 64
                || check.parts.iter().any(|part| {
                    !bounded(&part.part, 80)
                        || part.detail.chars().count() > 160
                        || part.detail.chars().any(char::is_control)
                })
            {
                return Err(Error::invalid(
                    "showcase_check",
                    "check lists at most 64 parts, each named in 1–80 characters with a detail of at most 160",
                ));
            }
            if let Some(record) = &check.evidence {
                let Some(&record) = positions.get(record.as_str()) else {
                    return Err(Error::invalid(
                        "showcase_check",
                        "check evidence must name a retained artifact",
                    ));
                };
                for end in [from, to] {
                    if end != record {
                        evidence[end].insert(record);
                    }
                }
            }
        }
        match steps
            .iter_mut()
            .find(|step| step.to == to && step.label == relation.label)
        {
            Some(step) => {
                if !step.from.contains(&from) {
                    step.from.push(from);
                }
                match (step.check, &relation.check) {
                    (Some(known), Some(check)) if known != check => {
                        return Err(Error::invalid(
                            "showcase_check",
                            "relations that share a target and a label are one transformation and may carry one check; give a separately checked relation its own label",
                        ));
                    }
                    (None, Some(check)) => step.check = Some(check),
                    _ => {}
                }
            }
            None => steps.push(Step {
                from: vec![from],
                to,
                label: &relation.label,
                check: relation.check.as_ref(),
            }),
        }
    }
    // A check may open a view of its transformation; views lead on to further views.
    let levels = drill::Levels::new(
        scope,
        &case.views,
        &steps
            .iter()
            .map(|step| step.check.and_then(|check| check.view.as_deref()))
            .collect::<Vec<_>>(),
    )?;
    let opens = |check: Option<&Check>| {
        check
            .and_then(|check| check.view.as_deref())
            .and_then(|view| levels.opens(view))
    };
    // Coverage explorer (explorer.rs): where the showcase names its records, their scene travels with the
    // lineage and the lineage offers one entry. Without `explore` nothing below writes a byte.
    if let Some(bytes) = external_trace {
        // A trace expands into a typed scene in memory, unlike an opaque download.
        if bytes.len() as u64 > limits.memory_bytes / 256 {
            return Err(Error::limit(
                "external showcase trace exceeds the selected attachment budget",
            ));
        }
        let trace = case.explore.as_ref().and_then(|e| e.trace.as_ref());
        if !case.artifacts.iter().any(|a| {
            Some(&a.id) == trace && a.bytes == Some(bytes.len() as u64) && a.sha256 == sha256(bytes)
        }) {
            return Err(Error::invalid(
                "showcase_explore",
                "supply the bytes bound by the external trace artifact",
            ));
        }
    }
    let scene = match &case.explore {
        Some(explore) => {
            let record = |id: &Option<String>| match id {
                Some(id) => case
                    .artifacts
                    .iter()
                    .find(|artifact| artifact.id == *id)
                    .and_then(|artifact| {
                        artifact.content.as_deref().map(str::as_bytes).or_else(|| {
                            external_trace.filter(|_| explore.trace.as_ref() == Some(id))
                        })
                    })
                    .map(Some)
                    .ok_or_else(|| {
                        Error::invalid(
                            "showcase_explore",
                            "explore names a retained artifact with inline content",
                        )
                    }),
                None => Ok(None),
            };
            let checks: Vec<super::explorer::Check> = steps
                .iter()
                .filter_map(|step| step.check)
                .filter_map(|check| {
                    Some(super::explorer::Check {
                        view: check.view.clone()?,
                        outcome: match check.outcome {
                            Outcome::Held => super::explorer::Outcome::Held,
                            Outcome::Refused => super::explorer::Outcome::Refused,
                            Outcome::Failed => super::explorer::Outcome::Failed,
                            Outcome::Unchecked => super::explorer::Outcome::Unchecked,
                        },
                        title: check.title.clone(),
                        summary: check.summary.clone(),
                        // The coverage scene records only conversion grades.
                        reversible: check.reversible.and_then(|turn| match turn {
                            Reversible::Bytes => Some(super::explorer::Reversible::Bytes),
                            Reversible::Values => Some(super::explorer::Reversible::Values),
                            Reversible::None => Some(super::explorer::Reversible::None),
                            Reversible::Manual | Reversible::Compare => None,
                        }),
                    })
                })
                .collect();
            // A step shows the count its check states on the page, so the scene and the lineage never disagree.
            let counts: Vec<(String, super::explorer::Headline)> = steps
                .iter()
                .filter_map(|step| step.check)
                .filter_map(|check| {
                    Some((
                        check.view.clone()?,
                        check
                            .measure
                            .as_ref()
                            .map(|measure| super::explorer::Headline {
                                value: measure.covered,
                                of: measure.total,
                                unit: measure.unit.clone(),
                            })?,
                    ))
                })
                .collect();
            let html = case
                .artifacts
                .iter()
                .filter(|a| a.media_type == "text/html")
                .filter_map(|a| Some((a.sha256.as_str(), a.content.as_deref()?)))
                .collect();
            super::explorer::from_records_with_html(
                record(&explore.trace)?,
                record(&explore.metrics)?,
                &checks,
                &html,
            )?
            .map(|scene| scene.with_headlines(&counts))
            .map(|scene| {
                scene
                    .embedded()
                    .map(|block| format!("{block}{}", scene.tables()))
            })
            .transpose()?
        }
        None => None,
    };
    // Every transformation is listed and drawn, in declared order.
    let shown: Vec<usize> = (0..steps.len()).collect();
    let anchor = |position: usize| format!("{scope}-{}", case.artifacts[position].id);
    let key = |position: usize| ids[case.artifacts[position].id.as_str()].as_str();
    let names = |members: &[usize]| {
        let labels: Vec<String> = members
            .iter()
            .map(|&position| escape(&case.artifacts[position].label))
            .collect();
        match labels.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => labels.concat(),
        }
    };
    let plain = |position: usize| {
        let artifact = &case.artifacts[position];
        Ok::<_, Error>(format!(
            "{}, {}, {}",
            artifact.role.label(),
            escape(&format_word(&artifact.media_type)),
            size_words(artifact.byte_len()?)
        ))
    };
    let mut out = regen_core::BoundedBytes::new(limits.output_bytes.min(limits.memory_bytes / 8));
    // Checked transformations take one row each, in flow order; the rest share one quiet line.
    let (rows, rest): (Vec<usize>, Vec<usize>) = shown
        .iter()
        .partition(|&&index| steps[index].outcome() != Outcome::Unchecked);
    let mut results = Vec::new();
    for &index in &rows {
        let step = steps
            .get(index)
            .ok_or_else(|| Error::missing("result step"))?;
        match step.check {
            Some(check) if !check.counts.is_empty() => {
                results.extend(
                    check
                        .counts
                        .iter()
                        .map(|row| (index, step, row.outcome, Some(row))),
                );
            }
            _ => results.push((index, step, Some(step.outcome()), None)),
        }
    }
    let listed: Vec<_> = results
        .iter()
        .filter_map(|&(_, step, outcome, _)| Some((outcome?, step.measure())))
        .chain(std::iter::repeat_n((Outcome::Unchecked, None), rest.len()))
        .collect();
    let has_outcome = |outcome| {
        listed.iter().any(|&(result, _)| result == outcome)
            || steps.iter().any(|step| step.outcome() == outcome)
    };
    write!(
        out,
        "<section class=\"regen-showcase\" data-regen-showcase id=\"{scope}\" aria-label=\"{}\"><div class=\"rgs-layout\"><div class=\"rgs-intro\"><header data-rgs-part=\"header\"><h2>{}</h2><p>{}</p>",
        escape(&case.title),
        escape(&case.title),
        escape(&case.summary)
    )?;
    if !shown.is_empty() {
        // The meter repeats the list order: rows first, then the unchecked.
        write!(
            out,
            "<p class=\"rgs-coverage\" data-rgs-checked=\"{}\" data-rgs-total=\"{}\"><svg class=\"rgs-meter\" viewBox=\"0 0 {} 8\" width=\"{}\" height=\"8\" role=\"img\" aria-label=\"{}\" focusable=\"false\">",
            listed.len() - rest.len(),
            listed.len(),
            listed.len() * 26 - 2,
            listed.len() * 26 - 2,
            listed
                .iter()
                .map(|(outcome, _)| outcome.word())
                .collect::<Vec<_>>()
                .join(", ")
        )?;
        for (slot, &(outcome, measure)) in listed.iter().enumerate() {
            write!(
                out,
                "<rect{} x=\"{}\" width=\"24\" height=\"8\" rx=\"2\"/>",
                outcome.attributes(measure),
                slot * 26
            )?;
        }
        let mut tally: Vec<(Outcome, usize)> = Vec::new();
        for &(outcome, _) in &listed {
            match tally.iter_mut().find(|entry| entry.0 == outcome) {
                Some(entry) => entry.1 += 1,
                None => tally.push((outcome, 1)),
            }
        }
        write!(
            out,
            "</svg><span><strong>{}</strong></span></p>",
            tally
                .iter()
                .map(|(outcome, count)| format!("{count} {}", outcome.word().to_lowercase()))
                .collect::<Vec<_>>()
                .join(", ")
        )?;
    }
    write!(
        out,
        "</header></div><div class=\"rgs-reader\"><div class=\"rgs-viewport\" data-rgs-part=\"drawing\">"
    )?;
    let mut meanings: Vec<(String, &str)> = Vec::new();
    if !steps.is_empty() {
        // One figure of every related artifact, placed natively in up to three arrangements.
        let mut members: Vec<usize> = Vec::new();
        for step in &steps {
            for &end in step.from.iter().chain([&step.to]) {
                if !members.contains(&end) {
                    members.push(end);
                }
            }
        }
        members.sort_unstable();
        let chips: Vec<Chip<'_>> = members
            .iter()
            .map(|&position| {
                let artifact = case
                    .artifacts
                    .get(position)
                    .ok_or_else(|| Error::missing("flow artifact"))?;
                let label = artifact.label.as_str();
                if label.chars().count() > 80 {
                    return Err(Error::invalid(
                        "showcase_artifact",
                        "a related artifact label exceeds 80 characters",
                    ));
                }
                let kind = Kind::of(
                    artifact,
                    steps
                        .iter()
                        .any(|step| step.to == position && step.outcome() == Outcome::Refused),
                );
                let (lines, wide) = wrapped(label);
                Ok(Chip {
                    key: key(position),
                    target: anchor(position),
                    quiet: !primary(position),
                    label,
                    lines,
                    kind,
                    width: (wide + 24.0 + if kind.is_some() { 20.0 } else { 0.0 })
                        .ceil()
                        .max(64.0),
                })
            })
            .collect::<Result<_>>()?;
        let place = |position: &usize| {
            members
                .iter()
                .position(|member| member == position)
                .ok_or_else(|| Error::invalid("showcase_relation", "flow closure"))
        };
        let mut links = Vec::with_capacity(steps.len());
        for (index, step) in steps.iter().enumerate() {
            links.push(Link {
                step: index,
                from: step.from.iter().map(place).collect::<Result<Vec<_>>>()?,
                to: place(&step.to)?,
                verb: step.label,
                outcome: step.outcome(),
                target: format!("{scope}~relation-{index}"),
                caption: format!("{scope}~caption-{index}"),
                share: step.measure(),
                turn: step.check.and_then(|check| check.reversible),
                into: opens(step.check),
                spoken: format!(
                    "{}: {} to {}. {}, {}{}",
                    step.label,
                    names(&step.from),
                    names(&[step.to]),
                    step.title(),
                    step.outcome().word(),
                    if step.assessed().is_empty() {
                        String::new()
                    } else {
                        format!(". {}", step.assessed())
                    }
                ),
            });
        }
        super::check(cancel)?;
        // Layers left to right, layers top down, then the single-column tree. An arrangement
        // is kept only when it is clearly narrower than the one before it.
        let mut drawings: Vec<(&str, Drawing)> = vec![("wide", layered(&chips, &links, false))];
        for (name, drawing) in [
            ("mid", layered(&chips, &links, true)),
            ("tall", tree(&chips, &links)),
        ] {
            if drawings
                .last()
                .is_some_and(|kept| drawing.width + 24.0 < kept.1.width)
            {
                drawings.push((name, drawing));
            }
        }
        let title = "Every transformation between the retained artifacts";
        write!(
            out,
            "<div class=\"rgs-flows\"{}><figure class=\"rgs-flow\">",
            if levels.any() { " data-rgs-levels" } else { "" }
        )?;
        for (name, drawing) in &drawings {
            draw(&mut out, name, title, &chips, &links, drawing)?;
        }
        write!(out, "</figure><style>")?;
        // Keep the tree for narrow columns. The mid arrangement scales to fit
        // until there is room for the wide one at the normal text floor.
        for (index, (name, drawing)) in drawings.iter().enumerate().rev() {
            let natural = (drawing.width * TEXT_FLOOR).ceil() + 26.0;
            // Keep the queries ordered even for a short chain whose wide
            // arrangement would itself fit inside a narrow column.
            let breakpoint = match (*name, drawings.get(index + 1).map(|(next, _)| *next)) {
                ("mid", Some("tall")) => 520.0,
                (_, Some("mid" | "tall")) => natural.max(520.0),
                _ => natural,
            };
            let rule = format!(
                "[id=\"{scope}\"] [data-rgs-arrangement=\"{name}\"]{{display:block;width:min(100cqi - var(--rgs-gutter),{:.0}px){}}}",
                (drawing.width * TEXT_CEILING).floor(),
                if index + 1 == drawings.len() {
                    format!(";min-width:{:.0}px", (drawing.width * TEXT_FLOOR).ceil())
                } else {
                    String::new()
                }
            );
            if index + 1 == drawings.len() {
                write!(out, "{rule}")?;
            } else {
                write!(
                    out,
                    "@container rgs-flows (min-width:{}px){{{rule}[id=\"{scope}\"] [data-rgs-arrangement=\"{}\"]{{display:none}}}}",
                    breakpoint,
                    drawings[index + 1].0
                )?;
            }
            // Size the page slot before enhancement from the arrangement that will open.
            let size = format!(
                "[id=\"{scope}\"] .rgs-reader{{--rgs-map-height:{:.0}px}}",
                (drawing.height * TEXT_FLOOR).ceil()
            );
            if index + 1 == drawings.len() {
                write!(out, "{size}")?;
            } else {
                write!(out, "@container rgs (min-width:{breakpoint}px){{{size}}}")?;
            }
        }
        levels.styles(&mut out)?;
        write!(out, "</style>")?;
        write!(
            out,
            "</div><dialog class=\"rgs-over\" data-rgs-over id=\"{scope}~over\" aria-label=\"Transformation\"></dialog>"
        )?;
        // What each mark means, for the marks that occur, with the reading notes.
        for outcome in Outcome::ALL {
            if has_outcome(outcome) {
                meanings.push((
                    format!("{}{}", outcome.icon(None), outcome.word()),
                    outcome.meaning(),
                ));
            }
        }
        for turn in Reversible::ALL {
            if steps
                .iter()
                .any(|step| step.check.and_then(|check| check.reversible) == Some(turn))
            {
                meanings.push((format!("{}{}", turn.icon(), turn.word()), turn.meaning()));
            }
        }
        if links.iter().any(|link| link.share.is_some()) {
            meanings.push((
                "30/30".to_owned(),
                "The share of this transformation's input units that it carried.",
            ));
        }
        for kind in Kind::ALL {
            if chips.iter().any(|chip| chip.kind == Some(kind)) {
                meanings.push((
                    format!(
                        "{}{}",
                        kind.mark().svg("rgs-icon rgs-kind", "", 16),
                        kind.word()
                    ),
                    kind.meaning(),
                ));
            }
        }
    }
    write!(
        out,
        "<dialog class=\"rgs-sheet\" data-rgs-detail id=\"{scope}~detail\" aria-label=\"Detail\"></dialog></div>"
    )?;
    if !steps.is_empty() {
        write!(
            out,
            "<ul class=\"rgs-legend\" data-rgs-part=\"key\" aria-label=\"Marks in this figure\">"
        )?;
        for outcome in Outcome::ALL {
            if has_outcome(outcome) {
                write!(
                    out,
                    "<li title=\"{}\">{}{}</li>",
                    outcome.meaning(),
                    outcome.icon(None),
                    outcome.word()
                )?;
            }
        }
        for turn in Reversible::ALL {
            if steps
                .iter()
                .any(|step| step.check.and_then(|check| check.reversible) == Some(turn))
            {
                let label = match turn {
                    Reversible::Bytes => "Bytes back",
                    Reversible::Values => "Values back",
                    Reversible::None | Reversible::Manual | Reversible::Compare => turn.word(),
                };
                write!(
                    out,
                    "<li title=\"{}\">{}{label}</li>",
                    turn.word(),
                    turn.icon()
                )?;
            }
        }
        write!(out, "</ul>")?;
    }
    write!(
        out,
        "<p class=\"rgs-switch\" data-rgs-part=\"tools\">{}<button type=\"button\" data-rgs-trace aria-label=\"Trace raw bytes\" title=\"Trace raw bytes\" aria-pressed=\"false\" hidden>{}</button></p></div>",
        if scene.is_some() {
            super::explorer::ENTRY
        } else {
            ""
        },
        icons::DOCUMENT.svg("rgs-icon", "", 16)
    )?;
    if !shown.is_empty() {
        write!(
            out,
            "<div class=\"rgs-result-slot\"><div class=\"rgs-outcomes\" data-rgs-part=\"results\">"
        )?;
        if !rows.is_empty() {
            // A unit shows only where the rows of this lineage count different things; one shared unit needs no word beside each count.
            let units: BTreeSet<&str> = listed
                .iter()
                .filter_map(|(_, measure)| measure.map(|m| m.unit.trim()))
                .collect();
            write!(
                out,
                "<ol class=\"rgs-results\"{} aria-label=\"Transformation results\">",
                if units.len() > 1 {
                    " data-rgs-units"
                } else {
                    ""
                }
            )?;
            for &(index, step, outcome, row) in &results {
                // The row's accessible name and print text state the outcome, measure and
                // step mode in words. The compact cells repeat them for sighted readers.
                write!(
                    out,
                    "<li><a class=\"rgs-result\" href=\"#{scope}~relation-{index}\" data-rgs-select=\"relation:{index}\"{} aria-describedby=\"{scope}~caption-{index}\">{}<span class=\"rgs-result-title\">{}</span> <span class=\"rgs-said\">{}{}</span>",
                    outcome.map_or_else(
                        || " data-rgs-outcome=\"count\"".into(),
                        |o| o.attributes(step.measure())
                    ),
                    outcome.map_or_else(|| "<span></span>".into(), |o| o.icon(step.measure())),
                    escape(row.map_or_else(|| step.title(), |r| r.title.as_str())),
                    outcome.map_or("", Outcome::word),
                    if step.assessed().is_empty() {
                        String::new()
                    } else {
                        format!(". {}", step.assessed())
                    }
                )?;
                if let Some(row) = row {
                    write!(
                        out,
                        "<span class=\"rgs-count\">{}</span>",
                        grouped(row.value)
                    )?;
                }
                if let Some(measure) = step.measure() {
                    write!(
                        out,
                        "<span class=\"rgs-count\" aria-hidden=\"true\"><span>{}</span><span>/{}</span></span>",
                        grouped(measure.covered),
                        grouped(measure.total)
                    )?;
                    if units.len() > 1 {
                        write!(
                            out,
                            "<span class=\"rgs-unit\" aria-hidden=\"true\">{}</span>",
                            escape(measure.unit.trim())
                        )?;
                    }
                }
                if let Some(turn) = step.check.and_then(|check| check.reversible) {
                    write!(out, "<span class=\"rgs-marks\">{}</span>", turn.icon())?;
                }
                write!(out, "</a></li>")?;
            }
            write!(out, "</ol>")?;
        }
        if !rest.is_empty() {
            write!(
                out,
                "<p class=\"rgs-unchecked\" data-rgs-outcome=\"unchecked\">{}<span>{}:</span> ",
                Outcome::Unchecked.icon(None),
                Outcome::Unchecked.word()
            )?;
            for (place, &index) in rest.iter().enumerate() {
                let step = &steps[index];
                // A repeated verb is told apart by the artifacts it connects.
                let name = if rest
                    .iter()
                    .filter(|&&other| steps[other].title() == step.title())
                    .count()
                    == 1
                {
                    escape(step.title())
                } else {
                    format!("{} → {}", names(&step.from), names(&[step.to]))
                };
                write!(
                    out,
                    "{}<a class=\"rgs-quiet\" href=\"#{scope}~relation-{index}\" data-rgs-select=\"relation:{index}\">{name}</a>",
                    if place == 0 { "" } else { ", " }
                )?;
            }
            write!(out, "</p>")?;
        }
        write!(out, "</div></div>")?;
    }
    if levels.any() {
        write!(out, "<div class=\"rgs-levels\" data-rgs-part=\"levels\">")?;
        levels.blocks(&mut out)?;
        write!(out, "</div>")?;
    }
    write!(out, "</div>")?;
    if let Some(scene) = &scene {
        write!(out, "{scene}")?;
    }
    write!(
        out,
        "<details class=\"rgs-browse\" data-rgs-browse data-rgs-traced><summary>All {} retained artifacts</summary>",
        case.artifacts.len()
    )?;
    for (role, heading) in [
        (Role::Input, "Inputs"),
        (Role::Output, "Outputs"),
        (Role::Reconstruction, "Reconstructions"),
        (Role::Evidence, "Evidence"),
        (Role::Trace, "Traces"),
        (Role::Configuration, "Configuration"),
        (Role::Source, "Sources"),
    ] {
        let members: Vec<usize> = (0..case.artifacts.len())
            .filter(|&position| case.artifacts[position].role.key() == role.key())
            .collect();
        if members.is_empty() {
            continue;
        }
        write!(out, "<h3>{heading}</h3><ul>")?;
        for position in members {
            let artifact = &case.artifacts[position];
            write!(
                out,
                "<li><a href=\"#{}\" data-rgs-select=\"artifact:{}\">{}</a><span>{}, {}</span><code class=\"rgs-digest\">{}</code>",
                escape(&anchor(position)),
                key(position),
                escape(&artifact.label),
                escape(&format_word(&artifact.media_type)),
                size_words(artifact.byte_len()?),
                artifact.sha256
            )?;
            if let Some(href) = &artifact.href {
                write!(
                    out,
                    "<a href=\"{}\" download aria-label=\"Download {}\">Download</a>",
                    escape(href),
                    escape(&artifact.label)
                )?;
            }
            write!(out, "</li>")?;
        }
        write!(out, "</ul>")?;
    }
    write!(
        out,
        "</details><details class=\"rgs-notes\" data-rgs-traced><summary>How to read these results</summary><p>With an artifact focused, arrow keys follow the flow. Escape closes the detail.</p>"
    )?;
    if !meanings.is_empty() {
        write!(out, "<dl class=\"rgs-glossary\">")?;
        for (mark, meaning) in &meanings {
            write!(out, "<dt>{mark}</dt><dd>{meaning}</dd>")?;
        }
        write!(out, "</dl>")?;
    }
    if !case.notes.is_empty() {
        write!(out, "<ul>")?;
        for note in &case.notes {
            write!(out, "<li>{}</li>", escape(note))?;
        }
        write!(out, "</ul>")?;
    }
    write!(
        out,
        "</details><div class=\"rgs-records\" data-rgs-records>"
    )?;
    for (index, step) in steps.iter().enumerate() {
        // The verb names the step in the overlay's breadcrumb where the step has no view of its own.
        write!(
            out,
            "<section class=\"rgs-record\" data-rgs-record=\"relation:{index}\"{} id=\"{scope}~relation-{index}\" data-rgs-verb=\"{}\"><h3 tabindex=\"-1\">{}{}</h3><p class=\"rgs-line\"><span class=\"rgs-word\">{}</span>. {}: ",
            step.outcome().attributes(step.measure()),
            escape(step.label),
            step.outcome().icon(step.measure()),
            escape(step.title()),
            step.outcome().word(),
            escape(step.label)
        )?;
        for (place, &end) in step.from.iter().chain([&step.to]).enumerate() {
            write!(
                out,
                "{}<a href=\"#{}\" data-rgs-select=\"artifact:{}\">{}</a>",
                if place == 0 {
                    ""
                } else if place == step.from.len() {
                    " → "
                } else {
                    ", "
                },
                escape(&anchor(end)),
                key(end),
                escape(&case.artifacts[end].label)
            )?;
        }
        write!(
            out,
            "</p><p class=\"rgs-summary\" id=\"{scope}~caption-{index}\">{}</p>",
            escape(step.summary())
        )?;
        if !step.omitted().is_empty() {
            write!(out, "<p class=\"rgs-omitted\">{}</p>", step.omitted())?;
        }
        if let Some(level) = opens(step.check) {
            write!(
                out,
                "<p><a class=\"rgs-into\" href=\"#{}\" data-rgs-into=\"{}\">Open {}</a></p>",
                escape(&level),
                escape(&level),
                escape(step.label)
            )?;
        }
        if !step.assessed().is_empty() {
            write!(out, "<p class=\"rgs-assessed\">{}</p>", step.assessed())?;
        }
        if let Some(check) = step.check.filter(|check| !check.parts.is_empty()) {
            write!(
                out,
                "<table class=\"rgs-parts\"><thead><tr><th scope=\"col\">Part</th><th scope=\"col\">State</th><th scope=\"col\">Detail</th></tr></thead><tbody>"
            )?;
            for part in &check.parts {
                write!(
                    out,
                    "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                    escape(&part.part),
                    if part.state == Carried::Carried {
                        "Carried"
                    } else {
                        "Omitted"
                    },
                    escape(&part.detail)
                )?;
            }
            write!(out, "</tbody></table>")?;
        }
        if let Some(check) = step.check {
            if !check.facts.is_empty() || !check.counts.is_empty() {
                write!(out, "<dl class=\"rgs-facts\">")?;
                for row in &check.counts {
                    write!(
                        out,
                        "<dt>{}</dt><dd>{}{}</dd>",
                        escape(&row.title),
                        grouped(row.value),
                        row.outcome
                            .map_or_else(String::new, |result| format!(" ({})", result.word()))
                    )?;
                }
                for fact in &check.facts {
                    write!(
                        out,
                        "<dt>{}</dt><dd>{}</dd>",
                        escape(&fact.label),
                        escape(&fact.value)
                    )?;
                }
                write!(out, "</dl>")?;
            }
            for group in &check.groups {
                write!(
                    out,
                    "<h4>{}</h4><dl class=\"rgs-facts\">",
                    escape(&group.title)
                )?;
                for field in &group.fields {
                    write!(
                        out,
                        "<dt>{}</dt><dd>{}</dd>",
                        escape(&field.label),
                        escape(&field.value)
                    )?;
                }
                write!(out, "</dl>")?;
            }
            if let Some(record) = check.evidence.as_deref().map(|record| positions[record]) {
                write!(
                    out,
                    "<p><a href=\"#{}\" data-rgs-select=\"artifact:{}\">Evidence: {}</a></p>",
                    escape(&anchor(record)),
                    key(record),
                    escape(&case.artifacts[record].label)
                )?;
            }
        }
        write!(out, "</section>")?;
    }
    for (position, artifact) in case.artifacts.iter().enumerate() {
        super::check(cancel)?;
        write!(
            out,
            "<section class=\"rgs-record\" data-rgs-record=\"artifact:{}\" data-rgs-role=\"{}\" data-showcase-artifact=\"{}\" data-showcase-body=\"{}\" id=\"{}\"><h3 tabindex=\"-1\">{}</h3><p class=\"rgs-line\">{}</p><p class=\"rgs-digest-line\"><span>SHA-256</span> <code class=\"rgs-digest\">{}</code></p>",
            key(position),
            artifact.role.key(),
            escape(&artifact.id),
            if artifact.content.is_some() {
                "inline"
            } else {
                "external"
            },
            escape(&anchor(position)),
            escape(&artifact.label),
            plain(position)?,
            artifact.sha256
        )?;
        if let Some(href) = &artifact.href {
            write!(
                out,
                "<p class=\"rgs-actions\"><a href=\"{}\" download>Download exact artifact</a></p>",
                escape(href)
            )?;
        }
        let (comes, leads): (Vec<usize>, Vec<usize>) = (
            (0..steps.len())
                .filter(|&index| steps[index].to == position)
                .collect(),
            (0..steps.len())
                .filter(|&index| steps[index].from.contains(&position))
                .collect(),
        );
        if !comes.is_empty() || !leads.is_empty() {
            write!(out, "<dl class=\"rgs-links\">")?;
            for (title, members, inward) in
                [("Comes from", &comes, true), ("Leads to", &leads, false)]
            {
                if members.is_empty() {
                    continue;
                }
                write!(out, "<dt>{title}</dt>")?;
                for &index in members.iter() {
                    let step = &steps[index];
                    write!(out, "<dd>")?;
                    for (place, &other) in (if inward {
                        step.from.as_slice()
                    } else {
                        std::slice::from_ref(&step.to)
                    })
                    .iter()
                    .enumerate()
                    {
                        write!(
                            out,
                            "{}<a href=\"#{}\" data-rgs-select=\"artifact:{}\">{}</a>",
                            if place == 0 { "" } else { ", " },
                            escape(&anchor(other)),
                            key(other),
                            escape(&case.artifacts[other].label)
                        )?;
                    }
                    write!(
                        out,
                        " <a class=\"rgs-via\" href=\"#{scope}~relation-{index}\" data-rgs-select=\"relation:{index}\">{}{}, {}</a></dd>",
                        step.outcome().icon(step.measure()),
                        escape(step.label),
                        escape(if step.check.is_some() {
                            step.title()
                        } else {
                            step.outcome().word()
                        })
                    )?;
                }
            }
            write!(out, "</dl>")?;
        }
        if !evidence[position].is_empty() {
            write!(
                out,
                "<details class=\"rgs-evidence\"><summary>Evidence ({})</summary><ul>",
                evidence[position].len()
            )?;
            for &record in &evidence[position] {
                write!(
                    out,
                    "<li><a href=\"#{}\" data-rgs-select=\"artifact:{}\">{}</a><span>{}</span></li>",
                    escape(&anchor(record)),
                    key(record),
                    escape(&case.artifacts[record].label),
                    plain(record)?
                )?;
            }
            write!(out, "</ul></details>")?;
        }
        write!(
            out,
            "<details class=\"rgs-content\"><summary>Exact content</summary><div data-showcase-reading>"
        )?;
        if let Some(content) = &artifact.content {
            if artifact.media_type == "text/html" {
                let document = super::html::parse(
                    content.as_bytes(),
                    &artifact.id,
                    &super::html::ParsePolicy::document_recovery(),
                    limits,
                    cancel,
                )?;
                let preview = super::html::inert::render(
                    &document,
                    &super::html::inert::Policy::TextOnlyV1,
                    limits,
                    cancel,
                )?;
                write!(
                    out,
                    "<p>Reading view; original HTML and excluded markup remain available in the full record.</p><div class=\"regen-showcase-preview\">"
                )?;
                // Only renderer-owned provenance identifies explanatory markup.
                // An authored string resembling an explanation remains content.
                let mut cursor = 0;
                for record in preview.provenance().iter().filter(|record| {
                    matches!(
                        record.representation,
                        super::html::inert::Representation::ExplainedSubtree
                    )
                }) {
                    out.write_all(&preview.bytes()[cursor..record.output.start])
                        .map_err(|error| Error::limit(error.to_string()))?;
                    cursor = record.output.end;
                }
                out.write_all(&preview.bytes()[cursor..])
                    .map_err(|error| Error::limit(error.to_string()))?;
                let lineage = super::json(
                    &json!({"source":preview.source(),"policy":preview.policy_binding(),
                    "output_sha256":sha256(preview.bytes()),"output_bytes":preview.bytes().len(),
                    "reading":"The reading view omits explained_subtree output ranges. The complete bound native projection is retained separately.",
                    "losses":preview.losses(),"provenance":preview.provenance(),"native_diagnostics":preview.native_diagnostic_count()}),
                    limits.report_bytes,
                )?;
                write!(
                    out,
                    "</div></div><details data-showcase-source><summary>Exact original HTML</summary><pre tabindex=\"0\" aria-label=\"{} exact content\">{}</pre></details><details><summary>Native projection and excluded markup</summary><pre tabindex=\"0\"><code>{}</code></pre></details><details><summary>Reading projection lineage and losses</summary><pre tabindex=\"0\"><code>{}</code></pre></details>",
                    escape(&artifact.label),
                    exact_code(&artifact.media_type, content),
                    escape(
                        std::str::from_utf8(preview.bytes()).map_err(|_| Error::invalid(
                            "showcase",
                            "non-UTF-8 reading projection"
                        ))?
                    ),
                    escape(
                        std::str::from_utf8(&lineage).map_err(|_| Error::invalid(
                            "showcase",
                            "non-UTF-8 projection lineage"
                        ))?
                    )
                )?;
            } else {
                write!(
                    out,
                    "<pre tabindex=\"0\" aria-label=\"{} exact content\">{}</pre></div>",
                    escape(&artifact.label),
                    exact_code(&artifact.media_type, content)
                )?;
            }
        } else {
            write!(
                out,
                "<p>Body not embedded. Exact artifact available as a download. The producing host captures and inventory-binds its bytes; this component does not fetch or validate external content.</p></div>"
            )?;
        }
        write!(
            out,
            "<dl class=\"rgs-identity\"><dt>MIME</dt><dd>{}</dd><dt>Binding</dt><dd>{}</dd></dl></details></section>",
            escape(&artifact.media_type),
            if artifact.content.is_some() {
                "Native-verified exact inline UTF-8 content"
            } else {
                "Host-declared external bytes; not validated by this component"
            }
        )?;
    }
    write!(out, "</div></section>")?;
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source() -> serde_json::Value {
        json!({"format":"regen.static-showcase/1","title":"Exact input","summary":"Native records",
        "artifacts":[{"id":"input","label":"Input","role":"input","media_type":"text/plain","content":"<script>\r\n","sha256":sha256(b"<script>\r\n")}],"relations":[],"notes":[]})
    }
    fn attempt(case: &serde_json::Value) -> Result<Vec<u8>> {
        render_fragment(
            &serde_json::to_vec(case).unwrap(),
            "case-1",
            &Limits::bounded(),
            &regen_core::NeverCancel,
        )
    }
    fn render(case: &serde_json::Value) -> String {
        String::from_utf8(attempt(case).unwrap()).unwrap()
    }
    fn lineage() -> serde_json::Value {
        let artifact = |id: &str, label: &str, role: &str| {
            json!({"id":id,"label":label,"role":role,
            "media_type":"application/json","content":id,"sha256":sha256(id.as_bytes())})
        };
        json!({"format":"regen.static-showcase/1","title":"Lineage","summary":"Declared relations",
            "artifacts":[artifact("in","Input","input"),artifact("out","Output","output"),artifact("back","Rebuilt","reconstruction"),
                artifact("report","Report","output"),artifact("null","Null input","input"),artifact("check","Check","evidence"),
                artifact("refusal","Refusal","evidence"),artifact("template","Template","source"),artifact("spare","Spare","trace")],
            "relations":[{"from":"in","to":"out","label":"Convert"},
                {"from":"out","to":"back","label":"Reconstruct","check":{"outcome":"held","title":"Reversible","summary":"Every value matches the original.",
                    "evidence":"check","facts":[{"label":"Values equal","value":"yes"},{"label":"Bytes identical","value":"no"}]}},
                {"from":"back","to":"report","label":"Render"},
                {"from":"null","to":"refusal","label":"Refuse null","check":{"outcome":"refused","title":"Refused as declared","summary":"TOML has no null; no output is produced."}},
                {"from":"back","to":"check","label":"Compare"},
                {"from":"template","to":"report","label":"Template"}],"notes":["Read me"]})
    }
    fn between<'a>(html: &'a str, start: &str, end: &str) -> &'a str {
        html.split_once(start).unwrap().1.split_once(end).unwrap().0
    }
    #[test]
    fn exact_content_is_escaped_and_bound() {
        let html = render(&source());
        assert!(html.contains("&lt;script&gt;\r\n"));
        assert!(!html.contains("<script>"));
        let reading = between(&html, "<div data-showcase-reading>", "</div>");
        assert!(reading.contains("&lt;script&gt;\r\n") && !reading.contains("SHA-256"));
        // Exact bytes stay behind one closed disclosure with their identity.
        assert!(html.contains("<details class=\"rgs-content\"><summary>Exact content</summary><div data-showcase-reading><pre"));
        assert!(html.contains("<p class=\"rgs-line\">Input, Plain text, 10 bytes</p>"));
        let mut bad = source();
        bad["artifacts"][0]["content"] = json!("changed");
        assert!(attempt(&bad).is_err());
    }
    #[cfg(feature = "highlight")]
    #[test]
    fn exact_content_is_classified_by_media_type_without_changing_a_byte() {
        // The text of a classified element is its content, escaped once.
        let text = |code: &str| {
            code.replace("</span>", "")
                .split("<span class=\"tk-")
                .enumerate()
                .map(|(index, part)| {
                    if index == 0 {
                        part
                    } else {
                        part.split_once("\">").unwrap().1
                    }
                })
                .collect::<String>()
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace("&amp;", "&")
        };
        for (media, syntax, content, run) in [
            (
                "application/json",
                "json",
                "{\"name\": \"<b>\",\r\n \"on\": [true, 1.5]}",
                "<span class=\"tk-key\">&quot;name&quot;</span>: <span class=\"tk-str\">&quot;&lt;b&gt;&quot;</span>",
            ),
            (
                "application/toml",
                "toml",
                "[site]\nname = 'it''s' # note\n",
                "[<span class=\"tk-section\">site</span>]\n<span class=\"tk-key\">name</span> <span class=\"tk-op\">=</span>",
            ),
            (
                "text/x-tera",
                "tera",
                "<p class=\"a\">{{ page.title | safe }}</p>\n",
                "{{ <span class=\"tk-var\">page</span>.<span class=\"tk-var\">title</span> <span class=\"tk-op\">|</span> <span class=\"tk-fn\">safe</span> }}",
            ),
        ] {
            let mut case = source();
            case["artifacts"][0]["media_type"] = json!(media);
            case["artifacts"][0]["content"] = json!(content);
            case["artifacts"][0]["sha256"] = json!(sha256(content.as_bytes()));
            let html = render(&case);
            let code = between(
                &html,
                &format!(
                    "<pre tabindex=\"0\" aria-label=\"Input exact content\"><code data-syntax=\"{syntax}\">"
                ),
                "</code></pre>",
            );
            assert!(code.contains(run), "{media}: {code}");
            assert_eq!(text(code), content);
        }
        // An original HTML document is classified too; plain text stays as it was.
        let mut case = source();
        let original = "<!doctype html><title>Report</title><p id=\"a\">Actual &amp; exact</p>";
        case["artifacts"][0]["media_type"] = json!("text/html");
        case["artifacts"][0]["content"] = json!(original);
        case["artifacts"][0]["sha256"] = json!(sha256(original.as_bytes()));
        let html = render(&case);
        let code = between(
            &html,
            "<summary>Exact original HTML</summary><pre tabindex=\"0\" aria-label=\"Input exact content\"><code data-syntax=\"html\">",
            "</code></pre>",
        );
        assert!(code.contains("&lt;<span class=\"tk-tag\">p</span> <span class=\"tk-attr\">id</span><span class=\"tk-op\">=</span><span class=\"tk-str\">&quot;a&quot;</span>&gt;Actual <span class=\"tk-esc\">&amp;amp;</span> exact"));
        assert_eq!(text(code), original);
        assert!(render(&source()).contains("<pre tabindex=\"0\" aria-label=\"Input exact content\"><code>&lt;script&gt;\r\n</code></pre>"));
    }
    #[test]
    fn records_keep_full_artifact_ids_and_stable_presentation_bindings() {
        let original = format!("input.v1:/{}", "x".repeat(118));
        let mut case = source();
        case["artifacts"][0]["id"] = json!(&original);
        case["artifacts"].as_array_mut().unwrap().push(json!({
            "id":"output.v1","label":"Output","role":"output","media_type":"text/plain",
            "content":"out","sha256":sha256(b"out")
        }));
        case["relations"] = json!([{"from":&original,"to":"output.v1","label":"Derive"}]);
        let node = sha256(original.as_bytes());
        for reverse in [false, true] {
            if reverse {
                case["artifacts"].as_array_mut().unwrap().reverse();
            }
            let html = String::from_utf8(
                render_fragment(
                    &serde_json::to_vec(&case).unwrap(),
                    "case:catalog/1",
                    &Limits::bounded(),
                    &regen_core::NeverCancel,
                )
                .unwrap(),
            )
            .unwrap();
            assert!(html.contains(&format!("data-showcase-artifact=\"{original}\"")));
            assert!(html.contains(&format!("data-rgs-record=\"artifact:{node}\"")));
            // Each arrangement of the flow carries the same binding on its chip.
            assert_eq!(html.matches(&format!("<a class=\"rgs-chip\" href=\"#case:catalog/1-{original}\" data-rgs-select=\"artifact:{node}\"")).count(), html.matches("<svg class=\"rgs-svg\"").count());
        }
    }
    #[test]
    fn unknown_controls_and_remote_downloads_refuse() {
        let mut bad = source();
        bad["execute"] = json!("anything");
        assert!(attempt(&bad).is_err());
        let mut bad = source();
        bad["artifacts"][0]["href"] = json!("https://example.com/input");
        assert!(attempt(&bad).is_err());
    }
    #[test]
    fn html_reading_projection_never_imports_active_browser_content() {
        let original = "<!doctype html><html><head><title>Report</title></head><body><h1 id=\"report\" onclick=\"alert('no')\">Actual report</h1><p>Authored [removed subtree: keep this text]</p><script>alert('no')</script><img src=\"https://example.invalid/private\"></body></html>";
        let mut case = source();
        case["artifacts"][0]["media_type"] = json!("text/html");
        case["artifacts"][0]["content"] = json!(original);
        case["artifacts"][0]["sha256"] = json!(sha256(original.as_bytes()));
        let html = render(&case);
        assert!(html.contains("<h1>Actual report</h1>"));
        assert!(!html.contains("<script>") && !html.contains("<img ") && !html.contains("srcdoc="));
        // Highlighting is optional; neither presentation imports the original script.
        let escaped_script = if cfg!(feature = "highlight") {
            "&lt;<span class=\"tk-tag\">script</span>&gt;"
        } else {
            "&lt;script&gt;"
        };
        assert!(html.contains(escaped_script) && html.contains("output_sha256"));
        let reading = between(
            &html,
            "<div data-showcase-reading>",
            "<details data-showcase-source>",
        );
        assert!(
            reading.contains("<h1>Actual report</h1>")
                && !reading.contains("id=\"report\"")
                && !reading.contains("onclick=\"")
        );
        assert!(!reading.contains("output_sha256"));
        assert!(reading.contains("Authored [removed subtree: keep this text]"));
        assert!(!reading.contains("alert('no')") && !reading.contains("example.invalid/private"));
    }
    #[test]
    fn external_body_keeps_host_metadata_without_loading_or_implying_validation() {
        let mut case = source();
        case["artifacts"][0]
            .as_object_mut()
            .unwrap()
            .remove("content");
        case["artifacts"][0]["bytes"] = json!(721684);
        case["artifacts"][0]["href"] = json!("../assets/exact-trace.json");
        let html = render(&case);
        assert!(!html.contains("721684") && html.contains("data-showcase-body=\"external\""));
        assert!(html.contains("<p class=\"rgs-line\">Input, Plain text, 721,684 bytes</p>"));
        assert!(html.contains(
            "<a href=\"../assets/exact-trace.json\" download>Download exact artifact</a>"
        ));
        assert!(!html.contains("<pre") && !html.contains("&lt;script&gt;"));
        let reading = between(&html, "<div data-showcase-reading>", "</div>");
        assert!(reading.contains("Body not embedded") && !reading.contains("SHA-256"));
    }
    #[test]
    fn an_external_explorer_trace_must_match_its_bound_bytes() -> Result<()> {
        let mut model = source();
        model
            .as_object_mut()
            .ok_or_else(|| Error::missing("test showcase"))?
            .insert("explore".to_owned(), json!({"trace":"trace"}));
        model
            .get_mut("artifacts")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| Error::missing("test artifacts"))?
            .push(json!({"id":"trace","role":"trace","label":"Trace",
            "media_type":"application/json","bytes":2,"sha256":sha256(b"{}"),"href":"trace.json"}));
        let refuses = |model: &serde_json::Value| -> Result<()> {
            let source =
                serde_json::to_vec(model).map_err(|e| Error::invalid("test", e.to_string()))?;
            let result = render_fragment_with_trace(
                &source,
                "case-1",
                b"[]",
                &Limits::bounded(),
                &regen_core::NeverCancel,
            );
            assert!(result.is_err_and(|e| {
                e.code == "showcase_explore"
                    && e.message
                        .contains("bytes bound by the external trace artifact")
            }));
            Ok(())
        };
        refuses(&model)?;
        let artifacts = model
            .get_mut("artifacts")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| Error::missing("test artifacts"))?;
        let trace = artifacts
            .last_mut()
            .ok_or_else(|| Error::missing("test trace"))?;
        trace["sha256"] = json!(sha256(b"[]"));
        trace["bytes"] = json!(3);
        refuses(&model)?;
        let artifacts = model
            .get_mut("artifacts")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| Error::missing("test artifacts"))?;
        artifacts.push(json!({"id":"other","role":"trace","label":"Other",
            "media_type":"application/json","bytes":2,"sha256":sha256(b"[]"),"href":"other.json"}));
        refuses(&model)?;
        Ok(())
    }
    #[test]
    fn external_active_documents_have_only_download_links() {
        let mut case = source();
        let artifact = case["artifacts"][0].as_object_mut().unwrap();
        let content = artifact.remove("content").unwrap();
        artifact.insert("bytes".into(), json!(content.as_str().unwrap().len()));
        artifact.insert("media_type".into(), json!("text/html"));
        artifact.insert("href".into(), json!("payload.html"));
        let html = render(&case);
        let anchors: Vec<_> = html
            .split("<a ")
            .skip(1)
            .map(|rest| rest.split_once('>').unwrap().0)
            .collect();
        // Same-page fragment links move between records; they never open captured bytes.
        assert!(
            anchors
                .iter()
                .all(|attributes| attributes.contains(" download")
                    || attributes.contains("href=\"#case-1-")),
            "captured active documents must not become ordinary navigation"
        );
        assert_eq!(
            anchors
                .iter()
                .filter(|attributes| attributes.contains(" download"))
                .count(),
            2
        );
    }
    #[test]
    fn body_forms_are_exclusive_and_missing_external_bindings_refuse() {
        let mut external = source();
        external["artifacts"][0]
            .as_object_mut()
            .unwrap()
            .remove("content");
        external["artifacts"][0]["bytes"] = json!(0);
        external["artifacts"][0]["href"] = json!("empty.txt");
        for (field, value) in [
            ("kind", json!("refusal")),
            ("kind", serde_json::Value::Null),
            ("content", json!("invented preview")),
            ("content", serde_json::Value::Null),
            ("bytes", serde_json::Value::Null),
            ("bytes", json!(-1)),
            ("href", json!("/absolute")),
            ("href", json!("https://example.invalid/trace")),
            ("href", json!("a%2fb")),
            ("href", serde_json::Value::Null),
            ("sha256", json!("invalid")),
            ("bytes", json!(1073741825_u64)),
        ] {
            let mut bad = external.clone();
            bad["artifacts"][0][field] = value;
            assert!(attempt(&bad).is_err());
        }
        let mut bad = external;
        bad["artifacts"][0].as_object_mut().unwrap().remove("bytes");
        assert!(attempt(&bad).is_err());
    }
    #[test]
    fn results_list_every_transformation_with_its_declared_outcome() {
        let html = render(&lineage());
        let results = between(&html, "<ol class=\"rgs-results\"", "</ol>");
        // Checked transformations take a row each; the rest share one quiet line. Evidence and source relations count too.
        assert_eq!(results.matches("<li>").count(), 2);
        // A row is one line: icon and claim. The outcome word is the row's tip and part of its name; its sentence is in the record it is described by.
        assert!(results.contains("data-rgs-select=\"relation:1\" data-rgs-outcome=\"held\" aria-describedby=\"case-1~caption-1\"><svg class=\"rgs-icon\" data-rgs-outcome=\"held\"")
            && results.contains("</svg><span class=\"rgs-result-title\">Reversible</span> <span class=\"rgs-said\">Held</span></a></li>"));
        assert!(results.contains("<span class=\"rgs-result-title\">Refused as declared</span> <span class=\"rgs-said\">Refused</span></a></li>") && !results.contains("Every value matches") && !results.contains("→"));
        assert!(html.contains("4 not checked</strong></span></p></header>"));
        assert!(html.contains("</ol><p class=\"rgs-unchecked\""));
        assert!(!html.contains("rgs-caption") && !html.contains("<figcaption>"));
        assert!(!html.contains("data-rgs-lead"));
        assert!(
            between(&html, "data-rgs-part=\"header\">", "</header>")
                .contains("<h2>Lineage</h2><p>Declared relations</p>")
        );
        assert!(between(&html, "data-rgs-record=\"relation:1\"", "</section>").contains("<p class=\"rgs-summary\" id=\"case-1~caption-1\">Every value matches the original.</p>"));
        assert!(html.contains("data-rgs-record=\"relation:1\" data-rgs-outcome=\"held\" id=\"case-1~relation-1\" data-rgs-verb=\"Reconstruct\"><h3 tabindex=\"-1\">"));
        assert!(between(&html, "data-rgs-record=\"relation:0\"", "</section>").contains("<p class=\"rgs-summary\" id=\"case-1~caption-0\">No check was computed for this transformation.</p>"));
        // The overlay that shows a selected step is one empty dialog after the figure's frame.
        assert_eq!(html.matches("</div><dialog class=\"rgs-over\" data-rgs-over id=\"case-1~over\" aria-label=\"Transformation\"></dialog>").count(), 1);
        let quiet = between(
            &html,
            "<p class=\"rgs-unchecked\" data-rgs-outcome=\"unchecked\">",
            "</p>",
        );
        assert!(quiet.contains("<span>Not checked:</span> <a class=\"rgs-quiet\" href=\"#case-1~relation-0\" data-rgs-select=\"relation:0\">Convert</a>, ") && quiet.matches("<a ").count() == 4);
        // A tally by outcome in list order replaces a coverage ratio; the meter repeats that order as text.
        assert!(
            html.contains("<p class=\"rgs-coverage\" data-rgs-checked=\"2\" data-rgs-total=\"6\">")
                && html.contains("<strong>1 held, 1 refused, 4 not checked</strong>")
        );
        // The tally stands alone: no boundary sentence beside it.
        assert!(
            html.contains("<strong>1 held, 1 refused, 4 not checked</strong></span></p>")
                && !html.contains("rgs-boundary")
                && !html.contains("A person still decides")
        );
        assert!(html.contains("role=\"img\" aria-label=\"Held, Refused, Not checked, Not checked, Not checked, Not checked\""));
        // One legend line names what occurs; there is no disclosure of meanings beside it.
        let legend = between(&html, "<ul class=\"rgs-legend\"", "</ul>");
        assert!(
            legend.contains("Held</li>")
                && legend.contains("Refused</li>")
                && legend.contains("Not checked</li>")
                && !legend.contains("Not held")
        );
        assert!(!html.contains("rgs-meanings") && !html.contains("What the marks mean"));
        // The reading notes, shown while raw bytes are traced, explain the marks that occur: outcomes, then kinds of artifact.
        let meanings = between(&html, "<dl class=\"rgs-glossary\">", "</dl>");
        assert!(
            meanings.matches("<dt>").count() == 6
                && meanings.contains("Not checked</dt>")
                && !meanings.contains("Not held</dt>")
                && !meanings.contains("One-way</dt>")
                && !meanings.contains("30/30")
                && meanings.contains("Evidence</dt>")
                && meanings.contains("Refusal record</dt>")
                && !meanings.contains("Template</dt>")
        );
        let record = between(&html, "data-rgs-record=\"relation:1\"", "</section>");
        assert!(record.contains("Reversible</h3>") && record.contains("<dl class=\"rgs-facts\"><dt>Values equal</dt><dd>yes</dd><dt>Bytes identical</dt><dd>no</dd></dl>"));
        assert!(record.contains(&format!(
            "data-rgs-select=\"artifact:{}\">Evidence: Check</a>",
            sha256(b"check")
        )));
        // A property that did not hold is a finding about the material, never a failure of the tool.
        let mut failed = lineage();
        failed["relations"][1]["check"]["outcome"] = json!("failed");
        let html = render(&failed);
        assert!(
            html.contains("<strong>1 not held, 1 refused, 4 not checked</strong>")
                && html.contains("Not held</li>")
        );
        assert!(
            html.contains("Reversible</span> <span class=\"rgs-said\">Not held</span>")
                && html.contains("<span class=\"rgs-word\">Not held</span>. Reconstruct:")
                && !html.contains("Failed")
        );
        let mut single = lineage();
        single["relations"] = json!([{"from":"back","to":"report","label":"Render"}]);
        let html = render(&single);
        assert!(!html.contains("rgs-results") && html.contains("<span>Not checked:</span> <a class=\"rgs-quiet\" href=\"#case-1~relation-0\" data-rgs-select=\"relation:0\">Render</a></p>"));
        assert!(html.contains("data-rgs-part=\"results\"><p class=\"rgs-unchecked\""));
        let mut repeated = lineage();
        repeated["relations"] = json!([{"from":"in","to":"out","label":"Copy"},{"from":"null","to":"back","label":"Copy"}]);
        assert!(render(&repeated).contains(">Input → Output</a>, <a class=\"rgs-quiet\" href=\"#case-1~relation-1\" data-rgs-select=\"relation:1\">Null input → Rebuilt</a>"));
        let mut none = lineage();
        none["relations"] = json!([]);
        let html = render(&none);
        assert!(
            !html.contains("rgs-results")
                && !html.contains("rgs-flow")
                && html.contains("All 9 retained artifacts")
        );
    }
    #[test]
    fn assessments_show_on_rows_edges_and_records_and_stay_closed() {
        let mut case = lineage();
        case["relations"][1]["check"]["measure"] =
            json!({"covered":30,"total":30,"unit":"typed values"});
        case["relations"][1]["check"]["reversible"] = json!("bytes");
        case["relations"][2]["check"] = json!({"outcome":"held","title":"Rendered","summary":"Most parts reach the report.","reversible":"none",
            "measure":{"covered":9,"total":11,"unit":"parts"},"parts":[{"part":"title","state":"carried","detail":"heading"},
                {"part":"a","state":"omitted","detail":"unused"},{"part":"b","state":"omitted"},{"part":"c","state":"omitted","detail":""},{"part":"d","state":"omitted","detail":"empty"}]});
        let html = render(&case);
        // A row shows the share as covered/total and one ink mark for its reversibility. Every word stays in the row's
        // name as its tip; the compact cells are for the eye only. These rows count different things, so each keeps its unit.
        let results = between(&html, "<ol class=\"rgs-results\"", "</ol>");
        assert!(results.contains(&format!("Reversible</span> <span class=\"rgs-said\">Held. 30 of 30 typed values, reversible to the byte</span><span class=\"rgs-count\" aria-hidden=\"true\"><span>30</span><span>/30</span></span><span class=\"rgs-unit\" aria-hidden=\"true\">typed values</span><span class=\"rgs-marks\">{}</span></a></li>", Reversible::Bytes.icon())));
        assert!(results.contains(&format!("<span class=\"rgs-said\">Held. 9 of 11 parts, one-way</span><span class=\"rgs-count\" aria-hidden=\"true\"><span>9</span><span>/11</span></span><span class=\"rgs-unit\" aria-hidden=\"true\">parts</span><span class=\"rgs-marks\">{}</span></a></li>", Reversible::None.icon())));
        assert!(html.contains(
            "Most parts reach the report.</p><p class=\"rgs-omitted\">Omitted: a, b, c, +1 more</p>"
        ));
        // A row without a measure or a reversibility has no compact cell for it, and nothing in a row is a word but its claim.
        assert!(
            results.contains(
                "Refused as declared</span> <span class=\"rgs-said\">Refused</span></a></li>"
            ) && !results.contains("rgs-word")
                && !results.contains("rgs-assessed")
        );
        // Every mark a row uses is named exactly once in the legend line, and the legend names only marks that occur.
        let legend = between(&html, "<ul class=\"rgs-legend\"", "</ul>");
        for outcome in Outcome::ALL {
            assert_eq!(
                legend.matches(&outcome.icon(None)).count(),
                usize::from(outcome != Outcome::Failed),
                "{}",
                outcome.key()
            );
            assert!(
                outcome == Outcome::Failed
                    || outcome == Outcome::Unchecked
                    || results.contains(&outcome.icon(None)),
                "{}",
                outcome.key()
            );
        }
        for turn in Reversible::ALL {
            assert_eq!(
                legend.matches(&turn.icon()).count(),
                results.matches(&turn.icon()).count(),
                "{}",
                turn.key()
            );
        }
        // Where every measured row counts the same thing, the unit leaves the rows and stays in each name.
        let mut uniform = case.clone();
        uniform["relations"][2]["check"]["measure"]["unit"] = json!("typed values");
        let same = render(&uniform);
        let same = between(&same, "<ol class=\"rgs-results\"", "</ol>");
        assert!(html.contains("<ol class=\"rgs-results\" data-rgs-units aria-label=\"Transformation results\">") && !render(&uniform).contains("data-rgs-units") && !same.contains("rgs-unit") && same.contains("<span class=\"rgs-said\">Held. 9 of 11 typed values, one-way</span><span class=\"rgs-count\" aria-hidden=\"true\"><span>9</span><span>/11</span></span><span class=\"rgs-marks\">"));
        // Each verb carries its share and reversibility mark in every arrangement; only a partial share draws the bar.
        let drawn = html.matches("<svg class=\"rgs-svg\"").count();
        assert_eq!(html.matches("<text class=\"rgs-share\"").count(), 2 * drawn);
        assert!(html.contains(">30/30</text>") && html.contains(">9/11</text>"));
        assert_eq!(html.matches("<rect class=\"rgs-bar\"").count(), drawn);
        assert_eq!(
            html.matches("<svg class=\"rgs-glyph rgs-turn\"").count(),
            2 * drawn
        );
        let figure = between(&html, "<figure class=\"rgs-flow\">", "</figure>");
        let partial = r#"data-rgs-outcome="held" data-rgs-partial"#;
        let selected = format!(r#"data-rgs-select="relation:2" {partial}"#);
        assert_eq!(figure.matches(&selected).count(), drawn);
        assert!(results.contains(&selected));
        assert!(results.contains(&format!(r#"<svg class="rgs-icon" {partial}"#)));
        let meter = between(&html, r#"<svg class="rgs-meter""#, "</svg>");
        assert!(meter.contains(&format!(r#"<rect {partial} x="26""#)));
        assert_eq!(meter.matches("data-rgs-partial").count(), 1);
        assert!(html.contains(&format!(r#"data-rgs-record="relation:2" {partial}"#)));
        assert!(
            figure.contains(&format!("{}</svg>", icons::ARROWS_HORIZONTAL.body))
                && figure.contains(&format!("{}</svg>", icons::ARROW_RIGHT.body))
                && !figure.contains(icons::UNDO.body)
        );
        assert!(
            legend.contains("Bytes back</li>")
                && legend.contains("One-way</li>")
                && !legend.contains("Values recoverable")
        );
        // The record lists every part, carried or omitted.
        let record = between(&html, "data-rgs-record=\"relation:2\"", "</section>");
        assert!(
            record.contains("<p class=\"rgs-assessed\">9 of 11 parts, one-way</p>")
                && record.contains("<tr><td>title</td><td>Carried</td><td>heading</td></tr>")
                && record.matches("<td>Omitted</td>").count() == 4
        );
        for (field, value) in [
            ("measure", json!({"covered":31,"total":30,"unit":"values"})),
            ("measure", json!({"covered":0,"total":0,"unit":"values"})),
            ("measure", json!({"covered":1,"total":2,"unit":""})),
            (
                "measure",
                json!({"covered":1,"total":2,"unit":"x".repeat(25)}),
            ),
            ("measure", json!({"covered":1,"total":2})),
            (
                "measure",
                json!({"covered":1,"total":2,"unit":"v","ratio":0.5}),
            ),
            ("measure", json!({"covered":-1,"total":2,"unit":"v"})),
            ("reversible", json!("lossless")),
            ("reversible", json!(true)),
            ("parts", json!([{"part":"a","state":"dropped"}])),
            ("parts", json!([{"part":"","state":"carried"}])),
            (
                "parts",
                json!([{"part":"a","state":"carried","detail":"x".repeat(161)}]),
            ),
            ("parts", json!([{"part":"a","state":"carried","why":"x"}])),
            (
                "parts",
                json!(vec![json!({"part":"a","state":"carried"}); 65]),
            ),
        ] {
            let mut bad = lineage();
            bad["relations"][1]["check"][field] = value;
            assert!(attempt(&bad).is_err(), "{field}");
        }
    }
    #[test]
    fn a_shortfall_keeps_the_refused_or_failed_outcome_color() -> Result<()> {
        let mut case = lineage();
        for outcome in ["refused", "failed"] {
            *case
                .pointer_mut("/relations/1/check")
                .ok_or_else(|| Error::missing("reconstruction check"))? = json!({
                "outcome": outcome, "title": "All values recovered", "summary": "One value is missing.",
                "measure": {"covered": 9, "total": 10, "unit": "values"}
            });
            let html = render(&case);
            assert!(!html.contains("data-rgs-partial"), "{outcome}");
            assert!(html.contains(&format!(
                r#"data-rgs-record="relation:1" data-rgs-outcome="{outcome}""#
            )));
        }
        Ok(())
    }
    #[test]
    fn schema_declares_the_same_closed_check_contract() {
        let schema: serde_json::Value = serde_json::from_slice(SCHEMA).unwrap();
        let check = &schema["$defs"]["check"];
        assert_eq!(
            check["properties"]["outcome"]["enum"],
            json!(Outcome::ALL.map(Outcome::key))
        );
        assert_eq!(check["required"], json!(["outcome", "title", "summary"]));
        assert_eq!(check["additionalProperties"], false);
        assert_eq!(
            (
                &check["properties"]["title"]["maxLength"],
                &check["properties"]["summary"]["maxLength"],
                &check["properties"]["facts"]["maxItems"]
            ),
            (&json!(64), &json!(280), &json!(6))
        );
        assert_eq!(
            schema["$defs"]["fact"]["properties"]["value"]["maxLength"],
            120
        );
        assert_eq!(
            check["properties"]["reversible"]["enum"],
            json!(Reversible::ALL.map(Reversible::key))
        );
        assert_eq!(
            (
                &check["properties"]["measure"]["required"],
                &check["properties"]["measure"]["properties"]["unit"]["maxLength"],
                &check["properties"]["measure"]["properties"]["total"]["minimum"]
            ),
            (&json!(["covered", "total", "unit"]), &json!(24), &json!(1))
        );
        assert_eq!(
            (
                &check["properties"]["parts"]["maxItems"],
                &check["properties"]["parts"]["items"]["properties"]["state"]["enum"],
                &check["properties"]["parts"]["items"]["properties"]["detail"]["maxLength"]
            ),
            (&json!(64), &json!(["carried", "omitted"]), &json!(160))
        );
        // The check is optional: earlier inputs remain valid.
        assert_eq!(
            schema["$defs"]["relation"]["required"],
            json!(["from", "to", "label"])
        );
        assert_eq!(
            schema["$defs"]["relation"]["properties"]["check"]["$ref"],
            "#/$defs/check"
        );
    }
    #[test]
    fn checks_are_closed_and_bound_to_retained_artifacts() {
        let mut explicit = lineage();
        explicit["relations"][0]["check"] = json!({"outcome":"unchecked","title":"Awaiting check","summary":"Not computed in this build."});
        assert!(render(&explicit).contains("data-rgs-select=\"relation:0\">Awaiting check</a>, "));
        for (pointer, value) in [
            ("/outcome", json!("passed")),
            ("/outcome", serde_json::Value::Null),
            ("/title", json!("")),
            ("/title", json!("x".repeat(65))),
            ("/summary", json!(" ")),
            ("/summary", json!("x".repeat(281))),
            ("/evidence", json!("absent")),
            ("/accepted", json!(true)),
            ("/facts", json!(vec![json!({"label":"a","value":"b"}); 7])),
            ("/facts", json!([{"label":"a"}])),
            ("/facts", json!([{"label":"a","value":"b","unit":"c"}])),
            ("/facts", json!([{"label":"","value":"b"}])),
        ] {
            let mut bad = lineage();
            let check = bad["relations"][1]["check"].as_object_mut().unwrap();
            check.insert(pointer[1..].to_owned(), value);
            assert!(attempt(&bad).is_err(), "{pointer}");
        }
        let mut bad = lineage();
        bad["relations"][1]["check"]
            .as_object_mut()
            .unwrap()
            .remove("summary");
        assert!(attempt(&bad).is_err());
    }
    #[test]
    fn relations_sharing_a_target_and_verb_are_one_transformation() {
        let mut joined = lineage();
        joined["relations"] = json!([{"from":"in","to":"out","label":"Prepare"},{"from":"null","to":"out","label":"Prepare"},
            {"from":"out","to":"back","label":"Rebuild","check":{"outcome":"held","title":"Reversible","summary":"Every value matches."}}]);
        let html = render(&joined);
        // One row or quiet entry, one coverage unit, one verb in each arrangement, both inputs named.
        assert!(html.contains("data-rgs-checked=\"1\" data-rgs-total=\"2\"") && html.contains("<span>Not checked:</span> <a class=\"rgs-quiet\" href=\"#case-1~relation-0\" data-rgs-select=\"relation:0\">Prepare</a></p>"));
        assert_eq!(
            html.matches(">Prepare</text>").count(),
            html.matches("<svg class=\"rgs-svg\"").count()
        );
        assert!(html.contains(&format!(
            "data-rgs-from=\"{} {}\" data-rgs-to=\"{}\"",
            sha256(b"in"),
            sha256(b"null"),
            sha256(b"out")
        )));
        let record = between(&html, "data-rgs-record=\"relation:0\"", "</section>");
        assert!(
            record.contains(">Input</a>, <a ")
                && record.contains(">Null input</a> → <a ")
                && record.contains(">Output</a></p>")
        );
        assert_eq!(
            html.matches("<section class=\"rgs-record\" data-rgs-record=\"relation:")
                .count(),
            2
        );
        // The same check on every member is one check; two different checks are refused by name.
        let check = json!({"outcome":"held","title":"Complete","summary":"Nothing is missing."});
        joined["relations"][0]["check"] = check.clone();
        assert!(render(&joined).contains("data-rgs-checked=\"2\" data-rgs-total=\"2\""));
        joined["relations"][1]["check"] = check;
        assert!(render(&joined).contains("data-rgs-checked=\"2\" data-rgs-total=\"2\""));
        joined["relations"][1]["check"]["title"] = json!("Partial");
        assert!(
            attempt(&joined)
                .unwrap_err()
                .to_string()
                .contains("may carry one check")
        );
    }
    /// The drawings of one figure by arrangement name, widest first.
    fn drawings(html: &str) -> Vec<(&str, &str)> {
        between(html, "<figure class=\"rgs-flow\">", "</figure>")
            .split("<svg class=\"rgs-svg\" data-rgs-arrangement=\"")
            .skip(1)
            .map(|drawing| drawing.split_once('"').unwrap())
            .collect()
    }
    fn areas(drawing: &str, marker: &str) -> Vec<Area> {
        drawing
            .split(marker)
            .skip(1)
            .map(|rest| {
                let rect = rest.split_once("<rect ").unwrap().1;
                let value = |name: &str| {
                    rect.split_once(&format!("{name}=\""))
                        .unwrap()
                        .1
                        .split_once('"')
                        .unwrap()
                        .0
                        .parse::<f64>()
                        .unwrap()
                };
                (value("x"), value("y"), value("width"), value("height"))
            })
            .collect()
    }
    /// Every run of every transformation in a layered drawing, as its points; a corner is the middle point of each `Q`.
    fn runs(drawing: &str) -> Vec<Vec<Vec<(f64, f64)>>> {
        drawing
            .split("<path class=\"rgs-line\" d=\"")
            .skip(1)
            .map(|rest| {
                rest.split_once('"')
                    .unwrap()
                    .0
                    .split('M')
                    .skip(1)
                    .map(|run| {
                        let numbers: Vec<f64> = run
                            .split([' ', 'L', 'Q'])
                            .filter(|number| !number.is_empty())
                            .map(|number| number.parse().unwrap())
                            .collect();
                        numbers.chunks(2).map(|pair| (pair[0], pair[1])).collect()
                    })
                    .collect()
            })
            .collect()
    }
    /// Checks that layered runs are orthogonal with at most two bends,
    /// that vertical runs of different transformations never overlap, that no run crosses
    /// a chip or another transformation's label, and that labels touch neither chips nor other labels.
    fn traceable(drawing: &str) {
        let (verbs, chips) = (
            areas(drawing, "<g class=\"rgs-verb\">"),
            areas(drawing, "<a class=\"rgs-chip"),
        );
        for (index, verb) in verbs.iter().enumerate() {
            let others: Vec<Area> = verbs
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, area)| *area)
                .chain(chips.iter().copied())
                .collect();
            assert!(clear(verb, &others), "{verb:?}");
        }
        let lines = drawing
            .split("<path class=\"rgs-line\" d=\"")
            .skip(1)
            .map(|rest| rest.split_once('"').unwrap().0);
        let mut vertical: Vec<(usize, f64, f64, f64)> = Vec::new();
        for (index, (line, parts)) in lines.zip(runs(drawing)).enumerate() {
            assert!(
                line.split('M')
                    .skip(1)
                    .all(|run| run.matches('Q').count() <= 2),
                "{line}"
            );
            for points in parts {
                for pair in points.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    assert!(
                        (a.0 - b.0).abs() < 0.11 || (a.1 - b.1).abs() < 0.11,
                        "{line}"
                    );
                    if (a.0 - b.0).abs() < 0.11 {
                        let (top, bottom) = (a.1.min(b.1), a.1.max(b.1));
                        for &(other, x, low, high) in &vertical {
                            assert!(
                                index == other
                                    || (a.0 - x).abs() > 0.11
                                    || top >= high
                                    || bottom <= low,
                                "overlapping vertical runs at {x} on edges {index} and {other}"
                            );
                        }
                        vertical.push((index, a.0, top, bottom));
                    }
                    let inside = |area: &Area, margin: f64| {
                        a.0.min(b.0) < area.0 + area.2 + margin
                            && area.0 - margin < a.0.max(b.0)
                            && a.1.min(b.1) < area.1 + area.3 + margin
                            && area.1 - margin < a.1.max(b.1)
                    };
                    assert!(
                        !chips.iter().any(|area| inside(area, 0.0))
                            && !verbs
                                .iter()
                                .enumerate()
                                .any(|(other, area)| other != index && inside(area, 4.0)),
                        "{line}"
                    );
                }
            }
        }
    }

    fn test_chip(label: &str) -> Chip<'_> {
        Chip {
            key: label,
            target: label.into(),
            label,
            lines: vec![label],
            width: 80.0,
            quiet: false,
            kind: None,
        }
    }

    #[test]
    fn underpass_preserves_the_folded_entry_and_clears_two_exit_turns()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let chips = ["Raw", "Clean", "First", "Last", "Both", "Up", "Down"].map(test_chip);
        let links: Vec<_> = [
            (vec![0], 1, "Fold"),
            (vec![1], 2, "Read"),
            (vec![2], 3, "Edit"),
            (vec![2, 3], 4, "Compare versions"),
            (vec![3], 5, "Save"),
            (vec![3], 6, "Send"),
        ]
        .into_iter()
        .enumerate()
        .map(|(step, (from, to, verb))| Link {
            step,
            from,
            to,
            verb,
            outcome: Outcome::Unchecked,
            target: String::new(),
            caption: String::new(),
            spoken: String::new(),
            share: None,
            turn: None,
            into: None,
        })
        .collect();
        // Pin the lanes before optimization. The wide comparison runs below Last
        // on Raw's row, then rises beside the turns to Up and Down.
        let rank = [0, 0, 1, 2, 3, 3, 3];
        let lanes = [0, 1, 0, 0, 0, -1, 1];
        let plan = route(
            &chips,
            &links,
            &rank,
            &lanes,
            &turns(chips.len(), &links),
            false,
        );
        let drawing = layered_drawing(&plan, &links, &rank, Some(0), false);
        let mut out = regen_core::BoundedBytes::new(Limits::bounded().output_bytes);
        draw(&mut out, "wide", "Comparison", &chips, &links, &drawing)?;
        let svg = String::from_utf8(out.into_bytes())?;
        traceable(&svg);
        let [raw, clean, ..] = drawing.boxes.as_slice() else {
            return Err("missing folded chips".into());
        };
        let (_, head, pill) = drawing.edges.first().ok_or("missing fold")?;
        assert!(raw.1 + raw.3 + 24.0 <= pill.1 && pill.1 + pill.3 + 26.0 <= clean.1);
        assert!(head.ends_with("l-5 -10h10z"));
        Ok(())
    }

    #[test]
    fn figure_draws_every_related_artifact_in_each_arrangement()
    -> std::result::Result<(), &'static str> {
        let html = render(&lineage());
        let figure = between(&html, "<figure class=\"rgs-flow\">", "</figure>");
        // Layers left to right, layers top down and the tree; nothing switches views.
        let shown = drawings(&html);
        let [("wide", _), ("mid", mid), ("tall", _)] = shown.as_slice() else {
            return Err("expected wide, mid and tall arrangements");
        };
        traceable(mid);
        // Eight related artifacts and six transformations, once per arrangement.
        assert_eq!(figure.matches("<a class=\"rgs-chip").count(), 24);
        assert_eq!(figure.matches("<a class=\"rgs-edge\"").count(), 18);
        assert!(!html.contains("data-rgs-view") && !html.contains("data-rgs-toggle"));
        // Evidence and source chips are marked as supporting; representations are not.
        assert_eq!(
            figure.matches("<a class=\"rgs-chip rgs-support\"").count(),
            9
        );
        assert!(
            figure.contains(">Check</text>")
                && figure.contains(">Refusal</text>")
                && figure.contains(">Template</text>")
        );
        // Each chip carries its kind icon and keeps the label as its accessible name.
        assert_eq!(figure.matches("<svg class=\"rgs-kind\"").count(), 24);
        assert!(
            figure.contains(" aria-label=\"Null input\"><rect ")
                && figure.contains(&format!("{}</svg><text", icons::LIST_CHECKED.body))
        );
        // Raw bytes are traced on request: one control, off by default, and both disclosures belong to it.
        assert!(html.contains("data-rgs-trace aria-label=\"Trace raw bytes\" title=\"Trace raw bytes\" aria-pressed=\"false\" hidden>"));
        assert_eq!(html.matches(" data-rgs-traced>").count(), 2);
        // One rule per wider arrangement; the narrowest shows by default and never shrinks below 12px.
        assert_eq!(html.matches("@container rgs-flows (min-width:").count(), 2);
        assert!(html.contains("<style>[id=\"case-1\"] [data-rgs-arrangement=\"tall\"]{display:block;width:min(100cqi - var(--rgs-gutter),") && html.contains("px);min-width:"));
        assert_eq!(html.matches(" data-rgs-entry ").count(), 3);
        // Unrelated records never enter the figure; they stay in the list of all artifacts.
        assert!(
            !figure.contains(">Spare<")
                && between(&html, "<details class=\"rgs-browse\"", "</details>")
                    .contains(">Spare</a><span>JSON, 5 bytes</span>")
        );
        // An all-data chain keeps the same mark on every chip.
        let plain = render(&fans(["Prepare"; 4]));
        for (_, drawing) in drawings(&plain) {
            assert_eq!(
                drawing.matches(icons::DATA_BASE.body).count(),
                drawing.matches("<a class=\"rgs-chip").count()
            );
        }
        assert!(between(&plain, "<dl class=\"rgs-glossary\">", "</dl>").contains("Data</dt>"));
        let mut long = lineage();
        long["artifacts"][0]["label"] = json!("x".repeat(81));
        assert!(attempt(&long).is_err());
        Ok(())
    }

    /// Four inputs prepared into one packet, three examinations out of it, one analysis each.
    fn fans(verbs: [&str; 4]) -> serde_json::Value {
        let artifact = |id: &str, label: &str, role: &str| json!({"id":id,"label":label,"role":role,"media_type":"application/json","content":id,"sha256":sha256(id.as_bytes())});
        let finding = |title: String| json!({"outcome":"failed","title":title,"summary":"The record lists what is missing."});
        let mut artifacts: Vec<_> = [
            ("intent", "Intent"),
            ("candidate", "Candidate"),
            ("baseline", "Baseline"),
            ("planned", "Planned checks"),
        ]
        .into_iter()
        .map(|(id, label)| artifact(id, label, "input"))
        .collect();
        let mut relations: Vec<_> = ["intent", "candidate", "baseline", "planned"]
            .into_iter()
            .zip(verbs)
            .map(|(input, verb)| json!({"from":input,"to":"packet","label":verb}))
            .collect();
        artifacts.push(artifact("packet", "Review packet", "output"));
        for state in ["Unexamined", "Partial", "Complete"] {
            let (examination, analysis) = (
                format!("{}-examination", state.to_lowercase()),
                format!("{}-analysis", state.to_lowercase()),
            );
            artifacts.push(artifact(
                &examination,
                &format!("{state} examination"),
                "output",
            ));
            artifacts.push(artifact(&analysis, &format!("{state} analysis"), "output"));
            relations.push(json!({"from":"packet","to":examination,"label":"Examine","check":finding(format!("{state}: fully examined"))}));
            relations.push(json!({"from":examination,"to":analysis,"label":"Analyze","check":finding(format!("{state}: obligations met"))}));
        }
        json!({"format":"regen.static-showcase/1","title":"Fans","summary":"Fan-in, fan-out and parallel runs","artifacts":artifacts,"relations":relations,"notes":[]})
    }
    #[test]
    fn fans_merge_at_the_target_and_leave_by_distinct_ports()
    -> std::result::Result<(), &'static str> {
        // Four separate verbs need four clear runs into the same packet.
        let distinct = render(&fans(["Read", "Load", "Check", "Plan"]));
        let (_, wide) = drawings(&distinct)
            .into_iter()
            .find(|(name, _)| *name == "wide")
            .ok_or("missing wide arrangement")?;
        traceable(wide);
        let html = render(&fans(["Prepare"; 4]));
        assert_eq!(
            between(&html, "<ol class=\"rgs-results\"", "</ol>")
                .matches("<span class=\"rgs-said\">Not held</span>")
                .count(),
            6
        );
        assert!(html.contains("<span>Not checked:</span> <a class=\"rgs-quiet\" href=\"#case-1~relation-0\" data-rgs-select=\"relation:0\">Prepare</a></p>"));
        assert!(
            html.contains("<strong>6 not held, 1 not checked</strong>")
                && html
                    .contains("<span class=\"rgs-result-title\">Unexamined: fully examined</span>")
        );
        let shown = drawings(&html);
        assert_eq!(
            shown.iter().map(|drawing| drawing.0).collect::<Vec<_>>(),
            ["wide", "mid", "tall"]
        );
        let middle = |area: &Area| area.1 + area.3 / 2.0;
        let centre = |area: &Area| area.0 + area.2 / 2.0;
        for (name, drawing) in &shown {
            let (verbs, chips) = (
                areas(drawing, "<g class=\"rgs-verb\">"),
                areas(drawing, "<a class=\"rgs-chip"),
            );
            assert_eq!((verbs.len(), chips.len()), (7, 11));
            if *name == "tall" {
                // No verb touches another verb or a chip.
                for (index, verb) in verbs.iter().enumerate() {
                    let others: Vec<Area> = verbs
                        .iter()
                        .enumerate()
                        .filter(|(other, _)| *other != index)
                        .map(|(_, area)| *area)
                        .chain(chips.iter().copied())
                        .collect();
                    assert!(clear(verb, &others), "{verb:?}");
                }
                continue;
            }
            traceable(drawing);
            // Along the flow the position is x in layers left to right and y in layers top down; across it the other.
            let wide = *name == "wide";
            let along = |area: &Area| if wide { area.0 } else { area.1 };
            let across = |area: &Area| if wide { middle(area) } else { centre(area) };
            let lines = runs(drawing);
            // The four inputs are one transformation: one verb in line with the packet, and their runs end on one shared line before it.
            assert!(
                (across(&verbs[0]) - across(&chips[4])).abs() < 0.6
                    && along(&verbs[0]) > along(&chips[3])
                    && along(&verbs[0]) < along(&chips[4])
            );
            assert_eq!(lines[0].len(), 4);
            // Each examination leaves the packet by its own port, in target order, and its verb sits in line with its target.
            let ports: Vec<f64> = (0..3)
                .map(|state| {
                    let first = lines[1 + 2 * state][0][0];
                    if wide { first.1 } else { first.0 }
                })
                .collect();
            assert!(
                ports[0] + 3.0 < ports[1] && ports[1] + 3.0 < ports[2],
                "{ports:?}"
            );
            for state in 0..3 {
                let (examine, examination, analysis) = (
                    &verbs[1 + 2 * state],
                    &chips[5 + 2 * state],
                    &chips[6 + 2 * state],
                );
                assert!(
                    (across(examine) - across(examination)).abs() < 0.6
                        && along(examine) < along(examination)
                );
                // An analysis is in line with its examination and joined by one straight run.
                assert!(
                    (across(examination) - across(analysis)).abs() < 0.6
                        && lines[2 + 2 * state].len() == 1
                        && lines[2 + 2 * state][0].len() == 2
                );
            }
            // Siblings keep relation order across the flow.
            assert!(across(&chips[5]) < across(&chips[7]) && across(&chips[7]) < across(&chips[9]));
        }
        // Tree: siblings share an indent, children sit one indent under their parent, and each verb sits directly above its target.
        let tall = shown[2].1;
        let (verbs, chips) = (
            areas(tall, "<g class=\"rgs-verb\">"),
            areas(tall, "<a class=\"rgs-chip"),
        );
        assert!(
            chips[..4].iter().all(|chip| chip.0 == chips[0].0) && chips[4].0 == chips[0].0 + 24.0
        );
        for state in 0..3 {
            assert!(
                chips[5 + 2 * state].0 == chips[4].0 + 24.0
                    && chips[6 + 2 * state].0 == chips[4].0 + 48.0
            );
            let (verb, target) = (&verbs[1 + 2 * state], &chips[5 + 2 * state]);
            assert!(
                verb.0 == target.0
                    && verb.1 + verb.3 <= target.1
                    && target.1 - (verb.1 + verb.3) < 8.0
            );
        }
        assert!(chips[5].1 < chips[7].1 && chips[7].1 < chips[9].1);
        let natural = |drawing: &str| {
            drawing
                .split_once("width=\"")
                .unwrap()
                .1
                .split_once('"')
                .unwrap()
                .0
                .parse::<f64>()
                .unwrap()
        };
        assert!(natural(tall) * 12.0 / 13.0 <= 288.0, "{}", natural(tall));
        // The tree gives way at 520px. Wide still needs its natural text floor.
        for (name, drawing) in &shown[..2] {
            assert!(html.contains(&format!("@container rgs-flows (min-width:{}px){{[id=\"case-1\"] [data-rgs-arrangement=\"{name}\"]{{display:block;width:min(100cqi - var(--rgs-gutter),{:.0}px)}}", if *name == "mid" { 520.0 } else { (natural(drawing) * 12.0 / 13.0).ceil() + 26.0 }, (natural(drawing) * 1.2).floor())), "{name}");
        }
        Ok(())
    }

    #[test]
    fn adjacent_lanes_clear_measured_labels_on_multiple_ports()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let chips = ["a", "b", "c"].map(test_chip);
        let measure = Measure {
            covered: 2,
            total: 2,
            unit: "records".into(),
        };
        let links: Vec<_> = [
            (1, "Check schema"),
            (1, "Verify rules"),
            (2, "Transform it"),
        ]
        .into_iter()
        .enumerate()
        .map(|(step, (to, verb))| Link {
            step,
            from: vec![0],
            to,
            verb,
            outcome: Outcome::Held,
            target: String::new(),
            caption: String::new(),
            spoken: String::new(),
            share: Some(&measure),
            turn: None,
            into: None,
        })
        .collect();
        // Keep b next to c so the optimizer cannot insert a lane between them.
        let rank = [0, 1, 1];
        let lanes = [0, 1, 0];
        let turn = turns(chips.len(), &links);
        for (name, down) in [("wide", false), ("mid", true)] {
            let plan = route(&chips, &links, &rank, &lanes, &turn, down);
            let drawing = layered_drawing(&plan, &links, &rank, Some(0), down);
            let mut out = regen_core::BoundedBytes::new(Limits::bounded().output_bytes);
            draw(&mut out, name, "Checks", &chips, &links, &drawing)?;
            traceable(&String::from_utf8(out.into_bytes())?);
        }
        Ok(())
    }

    #[test]
    fn wide_keeps_its_text_floor_without_a_mid_arrangement()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        // A broad join makes the top-down layout wider than the horizontal one.
        let mut case = lineage();
        let mut relations: Vec<_> = ["in", "out", "back", "null", "refusal", "template", "spare"]
            .into_iter()
            .map(|from| json!({"from":from,"to":"report","label":"Collect"}))
            .collect();
        relations.push(json!({"from":"report","to":"check","label":"Verify"}));
        *case.get_mut("relations").ok_or("missing relations")? =
            serde_json::Value::Array(relations);
        let html = render(&case);
        let shown = drawings(&html);
        let [("wide", wide), ("tall", _)] = shown.as_slice() else {
            return Err("expected only wide and tall arrangements".into());
        };
        let width = between(wide, "width=\"", "\"").parse::<f64>()?;
        let natural = (width * TEXT_FLOOR).ceil() + 26.0;
        assert!(natural > 520.0);
        assert!(html.contains(&format!(
            "@container rgs-flows (min-width:{natural}px){{[id=\"case-1\"] [data-rgs-arrangement=\"wide\"]"
        )));
        Ok(())
    }

    const DEPLOYMENT: &str =
        include_str!("../../../examples/documentation/showcase/deployment-review.json");

    fn guide_lineage(record: &str) -> std::result::Result<String, Box<dyn std::error::Error>> {
        let mut case: serde_json::Value = serde_json::from_str(record)?;
        let model = case.get_mut("model").ok_or("missing showcase")?;
        // Only the lineage is under test. The external explorer trace is separate.
        model.as_object_mut().ok_or("model")?.remove("explore");
        Ok(String::from_utf8(attempt(model)?)?)
    }

    #[test]
    fn deployment_review_marks_every_chip_by_artifact_type()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let html = guide_lineage(DEPLOYMENT)?;
        let expected = [
            ("SQLite", icons::DATA_BASE),
            ("PostgreSQL", icons::DATA_BASE),
            ("Podman Pod", icons::CUBE),
            ("Compose", icons::CUBE),
            ("Kubernetes", icons::CUBE),
            ("Podman Quadlet", icons::CUBE),
            ("CommonMark", icons::DOCUMENT),
            ("RST", icons::DOCUMENT),
            ("Standard HTML", icons::DOCUMENT),
            ("Regulated HTML", icons::DOCUMENT),
            ("Sphinx-Needs", icons::LIST_CHECKED),
            ("ReqIF", icons::LIST_CHECKED),
            ("CERT policy", icons::LIST_CHECKED),
        ];
        for (layout, drawing) in drawings(&html) {
            assert_eq!(
                drawing.matches("<a class=\"rgs-chip").count(),
                expected.len()
            );
            for (name, icon) in expected {
                let chip = between(drawing, &format!("aria-label=\"{name}\""), "</a>");
                let kind = between(chip, "<svg class=\"rgs-kind\"", "</svg>");
                assert!(kind.ends_with(icon.body), "{layout}: {name}");
            }
        }
        Ok(())
    }

    #[test]
    fn deployment_review_marks_every_verb_and_its_result()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let html = guide_lineage(DEPLOYMENT)?;
        let results = between(&html, "<ol class=\"rgs-results\"", "</ol>");
        let legend = between(&html, "<ul class=\"rgs-legend\"", "</ul>");
        let steps = [
            ("Migrate", Reversible::Values),
            ("Configure", Reversible::Manual),
            ("Cluster", Reversible::Values),
            ("Host", Reversible::Values),
            ("Publish", Reversible::Values),
            ("Prepare", Reversible::Values),
            ("Enrich", Reversible::Manual),
            ("Export", Reversible::Bytes),
            ("Derive", Reversible::None),
            ("Render", Reversible::None),
            ("Compare", Reversible::Compare),
        ];
        assert_eq!(results.matches("class=\"rgs-result\"").count(), steps.len());
        assert_eq!(results.matches("class=\"rgs-marks\"").count(), steps.len());
        for (layout, drawing) in drawings(&html) {
            assert_eq!(
                drawing.matches("class=\"rgs-glyph rgs-turn\"").count(),
                steps.len()
            );
            for (verb, mode) in steps {
                let edge = drawing
                    .split("</a>")
                    .find(|edge| edge.contains(&format!(">{verb}</text>")))
                    .ok_or(verb)?;
                let turn = between(edge, "<svg class=\"rgs-glyph rgs-turn\"", "</svg>");
                assert!(turn.ends_with(mode.mark().body), "{layout}: {verb}");
                let key = between(edge, "data-rgs-select=\"", "\"");
                let row = between(results, &format!("data-rgs-select=\"{key}\""), "</a>");
                assert!(
                    between(row, "class=\"rgs-marks\">", "</span>").contains(&mode.icon()),
                    "{verb}"
                );
                assert!(
                    between(row, "class=\"rgs-said\">", "</span>")
                        .ends_with(&mode.word().to_lowercase()),
                    "{verb}"
                );
            }
        }
        for (icon, label) in [
            (icons::ARROWS_HORIZONTAL, "Bytes back"),
            (icons::UNDO, "Values back"),
            (icons::ARROW_RIGHT, "One-way"),
            (icons::SETTINGS_ADJUST, "Manual step"),
            (icons::FLOW_DATA, "Comparison"),
        ] {
            assert_eq!(legend.matches(icon.body).count(), 1, "{label}");
            assert!(legend.contains(&format!("{}</svg>{label}</li>", icon.body)));
        }
        Ok(())
    }

    #[test]
    fn guide_columns_pack_the_refusal_and_wrap_the_deployment_fork()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        for (record, deployment) in [
            (
                include_str!("../../../examples/documentation/showcase/document-engine.json"),
                false,
            ),
            (DEPLOYMENT, true),
        ] {
            let html = guide_lineage(record)?;
            let shown = drawings(&html);
            let [("wide", wide), ("mid", mid), ..] = shown.as_slice() else {
                return Err("missing wide or mid arrangement".into());
            };
            traceable(wide);
            traceable(mid);
            assert!(between(mid, "width=\"", "\"").parse::<f64>()? <= MID_WIDTH);
            assert!(html.contains("@container rgs-flows (min-width:520px)"));
            let positions = areas(mid, "<a class=\"rgs-chip");
            if deployment {
                assert_eq!(positions.len(), 13);
                let height = between(mid, "height=\"", "\"").parse::<f64>()?;
                assert!(height <= 560.0, "deployment height {height}");
                let &[sqlite] = areas(mid, "aria-label=\"SQLite\"").as_slice() else {
                    return Err("missing SQLite".into());
                };
                let &[commonmark] = areas(mid, "aria-label=\"CommonMark\"").as_slice() else {
                    return Err("missing CommonMark".into());
                };
                assert!(sqlite.0 < commonmark.0);
                let width = between(wide, "width=\"", "\"").parse::<f64>()?;
                assert!(width <= 1080.0, "deployment width {width}");
            } else {
                let [original, _, _, _, _, null, refusal, ..] = positions.as_slice() else {
                    return Err("refusal".into());
                };
                assert!((null.1 - original.1).abs() < 0.1 && null.1 < refusal.1);
                assert!(between(mid, "height=\"", "\"").parse::<f64>()? <= 740.0);
            }
        }
        Ok(())
    }

    /// A chain, a join with two late sources, a comparison that reaches back over two ranks, and a separate refusal.
    fn chain() -> serde_json::Value {
        let artifact = |id: &str, label: &str, role: &str, media: &str| json!({"id":id,"label":label,"role":role,"media_type":media,"content":id,"sha256":sha256(id.as_bytes())});
        let held = |title: &str, turn: &str| json!({"outcome":"held","title":title,"summary":"Every value arrives.","measure":{"covered":32,"total":32,"unit":"typed values"},"reversible":turn});
        json!({"format":"regen.static-showcase/1","title":"Chain","summary":"A chain, a join, a long comparison and a refusal",
            "artifacts":[artifact("input","Original JSON","input","application/json"),artifact("formatted","Formatted JSON","output","application/json"),artifact("toml","Converted TOML","output","application/toml"),
                artifact("back","Reconstructed JSON","reconstruction","application/json"),artifact("checks","Reconstruction checks","evidence","application/json"),artifact("null","JSON containing null","input","application/json"),
                artifact("refusal","Null conversion refused","evidence","application/json"),artifact("report","Generated report","output","text/html"),
                artifact("template","Report template","source","text/x-tera"),artifact("summary","Reusable summary template","source","text/x-tera")],
            "relations":[{"from":"input","to":"formatted","label":"Format","check":held("All values kept","values")},{"from":"formatted","to":"toml","label":"Convert","check":held("All values carried","values")},
                {"from":"toml","to":"back","label":"Reconstruct","check":held("All values carried","bytes")},
                {"from":"back","to":"report","label":"Render","check":{"outcome":"failed","title":"All values rendered","summary":"One value is left out.","measure":{"covered":11,"total":12,"unit":"scalar values"},"reversible":"none",
                    "parts":[{"part":"/owner","state":"omitted","detail":"No template expression reads this value."}]}},
                {"from":"template","to":"report","label":"Render"},{"from":"summary","to":"report","label":"Render"},
                {"from":"null","to":"refusal","label":"Refuse null","check":{"outcome":"refused","title":"Refused as declared","summary":"TOML has no null value."}},
                {"from":"formatted","to":"checks","label":"Compare","check":{"outcome":"held","title":"Round trip reversible","summary":"Every value returns.","reversible":"values"}},
                {"from":"back","to":"checks","label":"Compare"}],"notes":[]})
    }
    fn chain_layout(name: &str, drawing: &str) -> std::result::Result<(), &'static str> {
        traceable(drawing);
        let chips = areas(drawing, "<a class=\"rgs-chip");
        let lines = runs(drawing);
        let [
            original,
            formatted,
            toml,
            rebuilt,
            checks,
            null,
            refusal,
            report,
            template,
            summary,
        ] = chips.as_slice()
        else {
            return Err("missing chain chips");
        };
        let [entry, convert, reconstruct, join, reject, comparison] = lines.as_slice() else {
            return Err("missing chain runs");
        };
        let wide = name == "wide";
        let center = |area: &Area| area.0 + area.2 / 2.0;
        let across = |area: &Area| {
            if wide {
                area.1 + area.3 / 2.0
            } else {
                center(area)
            }
        };
        let along = |area: &Area| if wide { area.0 } else { area.1 };
        let follows =
            |a: &Area, b: &Area| (across(a) - across(b)).abs() < 0.6 && along(a) < along(b);
        assert!(follows(formatted, toml) && follows(toml, rebuilt));
        assert!(
            [entry, convert, reconstruct, reject]
                .iter()
                .all(|paths| matches!(paths.as_slice(), [run] if run.len() == 2))
        );
        assert!(follows(null, refusal));
        assert!(
            [template, summary]
                .iter()
                .all(|chip| (along(chip) - along(rebuilt)).abs() < 0.6)
        );
        assert_eq!(join.len(), 3);
        assert_eq!(comparison.len(), 2);

        if !wide {
            // The refusal fits beside the entry, above the wider join.
            assert!(follows(original, formatted) && follows(rebuilt, report));
            assert!((across(checks) - across(original)).abs() > 40.0);
            assert!(comparison.iter().all(|run| run.len() == 5));
            assert!((along(null) - along(original)).abs() < 0.6);
            return Ok(());
        }
        assert!(follows(rebuilt, checks));
        let verbs = areas(drawing, "<g class=\"rgs-verb\">");
        let [format, _, _, render, _, _] = verbs.as_slice() else {
            return Err("missing chain verbs");
        };
        let x = center(formatted);
        assert!((center(original) - x).abs() < 0.6 && (center(format) - x).abs() < 0.6);
        assert!(
            original.1 + original.3 + 24.0 <= format.1 && format.1 + format.3 + 26.0 <= formatted.1
        );
        assert!(entry.iter().flatten().all(|p| (p.0 - x).abs() < 0.6));
        assert!(drawing.contains(&format!("M{x:.1} {:.1}l-5 -10h10z", formatted.1 - 1.0)));
        assert_eq!(drawing.matches("l-10 -5v10z").count(), 5);

        assert!(
            [template, summary, render, report]
                .iter()
                .all(|area| area.1 + area.3 < rebuilt.1)
        );
        assert!((render.1 + render.3 / 2.0 - (report.1 + report.3 / 2.0)).abs() < 0.6);
        // The long input passes below both chips before joining the short straight run.
        assert!(comparison.iter().any(|run| run.len() == 2));
        assert!(comparison.iter().flat_map(|run| run.windows(2)).any(|pair| {
            matches!(pair, [a, b] if a.0 < toml.0 && b.0 > rebuilt.0 + rebuilt.2 && a.1 > rebuilt.1 + rebuilt.3)
        }));
        for (verb, paths) in verbs.iter().zip(lines).skip(1) {
            // The final point is nine pixels beyond the base of the arrowhead.
            assert!(
                paths.iter().any(|run| {
                    matches!(run.as_slice(), [.., a, b]
                        if a.0 + 20.0 <= verb.0 && verb.0 + verb.2 + 20.0 <= b.0 - 9.0
                            && (a.1 - (verb.1 + verb.3 / 2.0)).abs() < 0.6)
                }),
                "{verb:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn layers_keep_a_chain_straight_and_join_close_to_the_target()
    -> std::result::Result<(), &'static str> {
        let html = render(&chain());
        let shown = drawings(&html);
        assert_eq!(
            shown.iter().map(|drawing| drawing.0).collect::<Vec<_>>(),
            ["wide", "mid", "tall"]
        );
        for (name, drawing) in shown.iter().take(2) {
            chain_layout(name, drawing)?;
        }
        // A long name takes two lines in a chip of the common height.
        let wide = shown[0].1;
        let width = between(wide, "width=\"", "\"").parse::<f64>();
        assert!(width.is_ok_and(|px| (1040.0..=1160.0).contains(&px)));
        assert!(
            wide.contains(" aria-label=\"Reconstructed JSON\"><rect ")
                && wide.contains(">Reconstructed<tspan ")
                && wide.contains(" dy=\"16\">JSON</tspan></text>")
                && wide.contains(">Original JSON</text>")
        );
        assert!(
            areas(wide, "<a class=\"rgs-chip")
                .iter()
                .all(|chip| chip.3 == 46.0)
        );
        // Data, document, template, evidence and refusal record each carry their own icon, explained once.
        for icon in [
            icons::DATA_BASE,
            icons::DOCUMENT,
            icons::TEMPLATE,
            icons::LIST_CHECKED,
            icons::ERROR_OUTLINE,
        ] {
            assert!(
                wide.contains("<svg class=\"rgs-kind\"") && wide.contains(icon.body),
                "{}",
                icon.name
            );
        }
        let meanings = between(&html, "<dl class=\"rgs-glossary\">", "</dl>");
        for kind in [
            Kind::Data,
            Kind::Document,
            Kind::Template,
            Kind::Evidence,
            Kind::Refusal,
        ] {
            assert!(
                meanings.contains(&format!("{}</dt><dd>{}</dd>", kind.word(), kind.meaning())),
                "{}",
                kind.word()
            );
        }
        assert!(
            meanings.contains("<dt>30/30</dt>")
                && meanings.contains(
                    "Not held</dt><dd>The producer computed this property and it does not hold."
                )
        );
        // The finding's record carries its sentence and the part it left out.
        assert!(
            html.contains("One value is left out.</p><p class=\"rgs-omitted\">Omitted: /owner</p>")
        );
        // The tree keeps each late source on the row just above the report it feeds.
        let rows = areas(shown[2].1, "<a class=\"rgs-chip");
        assert!(
            rows[8].1 < rows[9].1
                && rows[9].1 < rows[7].1
                && rows[7].1 - rows[9].1 < 120.0
                && rows[3].1 < rows[8].1
        );
        Ok(())
    }
    #[test]
    fn output_without_script_holds_every_transformation_and_artifact() {
        let html = render(&lineage());
        assert_eq!(
            html.matches("<section class=\"rgs-record\" data-rgs-record=\"relation:")
                .count(),
            6
        );
        assert_eq!(
            html.matches("<section class=\"rgs-record\" data-rgs-record=\"artifact:")
                .count(),
            9
        );
        // Only the script-owned trace control starts hidden; the overlay and the detail sheet are closed dialogs.
        assert_eq!(html.matches(" hidden").count(), 1);
        assert!(html.contains("<dialog class=\"rgs-sheet\" data-rgs-detail id=\"case-1~detail\" aria-label=\"Detail\"></dialog>") && html.contains("<div class=\"rgs-records\" data-rgs-records>"));
        assert!(html.contains(&format!("<p class=\"rgs-digest-line\"><span>SHA-256</span> <code class=\"rgs-digest\">{}</code></p>", sha256(b"back"))) && !html.contains(" bytes</dd>"));
        // The outcome mark sits on the verb, after the artifact it connects.
        let rebuilt = between(
            &html,
            &format!("data-rgs-record=\"artifact:{}\"", sha256(b"back")),
            "</section>",
        );
        assert!(rebuilt.contains("<dt>Comes from</dt><dd><a href=\"#case-1-out\"") && rebuilt.contains(">Output</a> <a class=\"rgs-via\" href=\"#case-1~relation-1\" data-rgs-select=\"relation:1\"><svg class=\"rgs-icon\" data-rgs-outcome=\"held\""));
        assert!(
            rebuilt.contains("Reconstruct, Reversible</a></dd>")
                && rebuilt.contains("<dt>Leads to</dt>")
                && rebuilt.contains("Render, Not checked</a>")
        );
        assert!(
            rebuilt.contains("<details class=\"rgs-evidence\"><summary>Evidence (1)</summary>")
                && rebuilt.contains(">Check</a><span>Evidence, JSON, 5 bytes</span>")
        );
        assert!(
            between(
                &html,
                &format!("data-rgs-record=\"artifact:{}\"", sha256(b"out")),
                "</section>"
            )
            .contains("<summary>Evidence (1)</summary>")
        );
        let help = between(
            &html,
            "<details class=\"rgs-notes\" data-rgs-traced><summary>How to read these results</summary>",
            "</details>",
        );
        assert!(
            help.contains("arrow keys follow the flow")
                && help.ends_with("<ul><li>Read me</li></ul>")
        );
        let browse = between(&html, "<details class=\"rgs-browse\"", "</details>");
        assert!(
            browse.contains("<summary>All 9 retained artifacts</summary><h3>Inputs</h3>")
                && browse.contains("<h3>Traces</h3>")
                && !browse.contains("<h3>Configuration</h3>")
                && browse.contains(&format!(
                    "<span>JSON, 2 bytes</span><code class=\"rgs-digest\">{}</code>",
                    sha256(b"in")
                ))
        );
    }
    #[test]
    fn supplied_palette_is_validated_and_the_lineage_stays_neutral() {
        let source = serde_json::to_vec(&lineage()).unwrap();
        let palette = br##"{"format":"regen.diagram-palette/1","id":"host","title":"Host","design":{"kind":"literal","colors":["#385F86"]},"by":"type","tint":10,"swatches":[],"rules":[],"manual":[]}"##;
        let html = render_fragment_with_palette(
            &source,
            "case-1",
            Some(palette),
            &Limits::bounded(),
            &regen_core::NeverCancel,
        )
        .unwrap();
        assert_eq!(html, attempt(&lineage()).unwrap());
        assert!(!String::from_utf8(html).unwrap().contains("#385F86"));
        for bad in [&b"{}"[..], &br##"{"format":"regen.diagram-palette/1","id":"host","title":"Host","design":{"kind":"literal","colors":["red"]},"by":"type","tint":10,"swatches":[],"rules":[],"manual":[]}"##[..]] {
            assert!(render_fragment_with_palette(&source, "case-1", Some(bad), &Limits::bounded(), &regen_core::NeverCancel).is_err());
        }
    }
}
