// SPDX-License-Identifier: Apache-2.0
//! Render coverage and the metrics of one template render, computed from the
//! engine's own observations (contract `regen.transformation-metrics/1`).
//!
//! A render is measured over the scalar values of its context: a value is
//! carried when an output expression that read it directly wrote report bytes.
//! Member names, containers and the document are outside the measure, neither
//! carried nor lost. Each recorded range is read back and compared with the
//! value's own text; nothing here says the report is a faithful rendering of
//! anything beyond those ranges.
use crate::template::{NODE_RULES, Observation, Rendered, Writes};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use regen_formats::measure::record::{
    AdapterEntry, Artifact, Evidence, HeldBy, KindRow, Metric, Part, Record, RuleRow, TableInfo,
};
use regen_formats::measure::{Bound, METRICS_FORMAT, Retained, trace};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The coverage record's format; it predates the metrics contract and stays as the documentation producer wrote it.
pub const COVERAGE_FORMAT: &str = "regen.documentation-render-coverage/1";
/// Why an omitted value has no report range, by reason code.
pub const REASONS: [(&str, &str, &str); 3] = [
    (
        "not_referenced",
        "Omitted: not referenced",
        "No template expression reads this value.",
    ),
    (
        "read_not_written",
        "Omitted: read but not written",
        "no report bytes are attributed to it.",
    ),
    (
        "container_only",
        "Omitted: only inside a container",
        "Only its enclosing array or object is written as a whole; it has no report range of its own.",
    ),
];
const UNIVERSE: &str = "Every string, number, boolean and null of the context document. Member names, arrays, objects and JSON syntax are outside it: the template supplies labels and markup.";
/// One report range an output expression wrote for a value.
#[derive(Clone, Debug)]
pub struct Written {
    pub start: usize,
    pub end: usize,
    /// The template expression that wrote it.
    pub template: Option<crate::SourceSpan>,
    /// Whether the range, read back as the report's text, is the value's own text.
    pub read_back: bool,
}
/// One scalar value of the context and what the render did with it.
#[derive(Clone, Debug)]
pub struct ValueCoverage {
    pub pointer: String,
    pub kind: &'static str,
    pub span: (usize, usize),
    /// The value's own text: string content, number lexeme, true, false or null.
    pub text: String,
    pub outputs: Vec<Written>,
    /// Index into [`REASONS`] for an omitted value.
    pub reason: Option<usize>,
    /// The node kinds that read the value.
    pub read_by: Vec<&'static str>,
}
/// Render coverage, derived from the template observations alone.
#[derive(Clone, Debug)]
pub struct Coverage {
    /// The retained coverage record.
    pub record: Value,
    pub values: Vec<ValueCoverage>,
    pub member_names_outside: u64,
    pub containers_outside: u64,
    pub html: bool,
}
impl Coverage {
    pub fn covered(&self) -> u64 {
        self.values
            .iter()
            .filter(|value| !value.outputs.is_empty())
            .count() as u64
    }
    /// Values every recorded range of which reads back as the value.
    pub fn exact(&self) -> u64 {
        self.values
            .iter()
            .filter(|value| {
                !value.outputs.is_empty() && value.outputs.iter().all(|output| output.read_back)
            })
            .count() as u64
    }
    pub fn reversible(&self) -> &'static str {
        if self.covered() == self.values.len() as u64 && self.exact() == self.values.len() as u64 {
            "values"
        } else {
            "none"
        }
    }
    pub fn method(&self) -> &'static str {
        if self.html { "html_text" } else { "plain_text" }
    }
}
struct Scalar {
    pointer: String,
    span: (usize, usize),
    kind: &'static str,
    text: String,
    containers: Vec<(usize, usize)>,
}
struct Walk {
    nodes: BTreeMap<(usize, usize), String>,
    scalars: Vec<Scalar>,
    containers: Vec<(usize, usize)>,
    names: u64,
    structures: u64,
}
impl Walk {
    fn visit(&mut self, node: &regen_formats::json::Node<'_>, pointer: &str) {
        use regen_formats::json::Kind;
        let span = (node.span.start, node.span.end);
        self.nodes.insert(span, pointer.to_owned());
        let (kind, text) = match &node.kind {
            Kind::Null => ("null", "null".to_owned()),
            Kind::Bool(value) => ("boolean", value.to_string()),
            Kind::Number(token) => ("number", (*token).to_owned()),
            Kind::String(value) => ("string", value.to_string()),
            Kind::Array(_) | Kind::Object(_) => {
                self.structures += 1;
                self.containers.push(span);
                match &node.kind {
                    Kind::Array(items) => {
                        for (index, item) in items.iter().enumerate() {
                            self.visit(item, &format!("{pointer}/{index}"));
                        }
                    }
                    Kind::Object(members) => {
                        for member in members {
                            self.names += 1;
                            self.visit(
                                &member.value,
                                &format!(
                                    "{pointer}/{}",
                                    member.key.replace('~', "~0").replace('/', "~1")
                                ),
                            );
                        }
                    }
                    _ => {}
                }
                self.containers.pop();
                return;
            }
        };
        self.scalars.push(Scalar {
            pointer: pointer.to_owned(),
            span,
            kind,
            text,
            containers: self.containers.clone(),
        });
    }
}
/// The text a reader recovers from one recorded report range. HTML text is
/// decoded by the native HTML parser; markup in the range recovers nothing.
fn read_back(
    bytes: &[u8],
    html: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Option<String>> {
    use crate::html::{DomNode, Fragment, NodeValue, ParsePolicy, parse};
    if !html || bytes.is_empty() {
        return Ok(std::str::from_utf8(bytes).ok().map(str::to_owned));
    }
    fn text(node: &DomNode, depth: usize, out: &mut String) -> bool {
        match &node.value {
            NodeValue::Text { text } => {
                out.push_str(text);
                true
            }
            // Only the document and the fragment's own root may enclose the text.
            NodeValue::Document | NodeValue::Element { .. } if depth < 2 => node
                .children
                .iter()
                .all(|child| text(child, depth + 1, out)),
            _ => false,
        }
    }
    let policy = ParsePolicy {
        fragment: Some(Fragment {
            namespace: "http://www.w3.org/1999/xhtml".into(),
            local: "div".into(),
            attributes: Vec::new(),
            scripting: false,
            form_ancestor: false,
        }),
        ..ParsePolicy::document_recovery()
    };
    let mut recovered = String::new();
    Ok(text(
        parse(bytes, "report", &policy, limits, cancel)?.tree(),
        0,
        &mut recovered,
    )
    .then_some(recovered))
}
fn entered(events: &[Observation], id: usize) -> Option<(&crate::SourceSpan, &'static str)> {
    match events.get(id) {
        Some(Observation::Enter { span, kind, .. }) => Some((span, *kind)),
        _ => None,
    }
}
/// Render coverage of one context document. `html` says the output context is HTML text.
pub fn coverage(
    context: &[u8],
    context_id: &str,
    rendered: &Rendered,
    html: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Coverage> {
    let bad = |message: &str| Error::invalid("render_coverage", message);
    let document = regen_formats::json::Document::parse(context, limits)?;
    let mut walk = Walk {
        nodes: BTreeMap::new(),
        scalars: Vec::new(),
        containers: Vec::new(),
        names: 0,
        structures: 0,
    };
    walk.visit(document.root(), "");
    if walk.scalars.is_empty() {
        return Err(bad("render context has no scalar value to measure"));
    }
    let events = &rendered.observations;
    // Every read of a context value, by the value's exact source span.
    type Reads = BTreeMap<(usize, usize), Vec<(usize, Option<usize>)>>;
    let mut reads: Reads = BTreeMap::new();
    for (id, event) in events.iter().enumerate() {
        if let Observation::Lookup {
            direct: Some(origin),
            consumer,
            ..
        } = event
            && origin.span.artifact_id == context_id
        {
            let span = (origin.span.start, origin.span.end);
            if walk.nodes.get(&span).is_none_or(|pointer| {
                origin
                    .pointer
                    .as_ref()
                    .is_some_and(|observed| observed != pointer)
            }) {
                return Err(bad("render observation does not address a context value"));
            }
            reads.entry(span).or_default().push((id, *consumer));
        }
    }
    // The bytes each output expression wrote, by the reads that expression made itself.
    let mut written: BTreeMap<usize, Vec<(usize, usize, usize)>> = BTreeMap::new();
    for event in events {
        if let Observation::Emit {
            start,
            end,
            occurrences,
            contributor_events,
        } = event
            && let Some(&writer) = occurrences.last()
            && entered(events, writer).is_some_and(|(_, kind)| kind == "interpolation")
        {
            for id in contributor_events {
                if matches!(events.get(*id), Some(Observation::Lookup { consumer: Some(consumer), .. }) if *consumer == writer)
                {
                    written.entry(*id).or_default().push((*start, *end, writer));
                }
            }
        }
    }
    let (mut values, mut records) = (Vec::new(), Vec::new());
    for scalar in &walk.scalars {
        crate::check(cancel)?;
        let own = reads.get(&scalar.span).map_or(&[][..], Vec::as_slice);
        let mut outputs: Vec<(usize, usize, usize)> = own
            .iter()
            .filter_map(|(id, _)| written.get(id))
            .flatten()
            .copied()
            .collect();
        outputs.sort_unstable();
        outputs.dedup();
        let readers: BTreeSet<&'static str> = own
            .iter()
            .filter_map(|(_, consumer)| consumer.and_then(|consumer| entered(events, consumer)))
            .map(|(_, kind)| kind)
            .collect();
        let mut sites = Vec::new();
        for (start, end, writer) in &outputs {
            let bytes = rendered
                .bytes
                .get(*start..*end)
                .ok_or_else(|| bad("render observation outside the report"))?;
            let same =
                read_back(bytes, html, limits, cancel)?.as_deref() == Some(scalar.text.as_str());
            sites.push(Written {
                start: *start,
                end: *end,
                template: entered(events, *writer).map(|(span, _)| span.clone()),
                read_back: same,
            });
        }
        let reason = outputs.is_empty().then(|| {
            if !own.is_empty() {
                1
            } else if scalar.containers.iter().any(|span| {
                reads
                    .get(span)
                    .is_some_and(|reads| reads.iter().any(|(id, _)| written.contains_key(id)))
            }) {
                2
            } else {
                0
            }
        });
        records.push(json!({"pointer":scalar.pointer,"kind":scalar.kind,"source":{"start":scalar.span.0,"end":scalar.span.1},
            "state":if outputs.is_empty() { "omitted" } else { "carried" },"reason":reason.map(|reason| REASONS[reason].0),"read_by":readers,
            "outputs":sites.iter().map(|site| json!({"start":site.start,"end":site.end,"template":site.template,"read_back":site.read_back})).collect::<Vec<_>>()}));
        values.push(ValueCoverage {
            pointer: scalar.pointer.clone(),
            kind: scalar.kind,
            span: scalar.span,
            text: scalar.text.clone(),
            outputs: sites,
            reason,
            read_by: readers.into_iter().collect(),
        });
    }
    let mut coverage = Coverage {
        record: Value::Null,
        values,
        member_names_outside: walk.names,
        containers_outside: walk.structures,
        html,
    };
    coverage.record = json!({"format":COVERAGE_FORMAT,
        "context":{"artifact_id":context_id,"sha256":regen_core::sha256(context)},"output_sha256":regen_core::sha256(&rendered.bytes),
        "implementation":rendered.implementation,"offsets":"UTF-8 byte offsets, end exclusive",
        "universe":{"id":"scalar_values","definition":UNIVERSE,"member_names_outside":walk.names,"containers_outside":walk.structures},
        "states":{"carried":"An output expression read the value directly and wrote the recorded report byte ranges.","omitted":"No report byte range is attributed to the value; reason says why."},
        "reasons":{"not_referenced":REASONS[0].2,"read_not_written":"A template tag or expression read the value (read_by), but no report bytes are attributed to it.","container_only":REASONS[2].2},
        "read_back":{"method":coverage.method(),
            "meaning":"Each recorded range is decoded as the report's text and compared with the value's own text: string content, number lexeme, true, false or null."},
        "measure":{"covered":coverage.covered(),"total":coverage.values.len(),"unit":"scalar values"},"reversible":coverage.reversible(),"values":records});
    Ok(coverage)
}
fn reason_text(reason: usize) -> &'static str {
    if reason == 1 {
        "A template tag or expression read the value (read_by), but no report bytes are attributed to it."
    } else {
        REASONS[reason].2
    }
}

/// A template or another side input of a render.
#[derive(Clone, Copy)]
pub struct SideInput<'a> {
    pub artifact: &'a str,
    pub label: &'a str,
    pub media_type: &'a str,
    pub bytes: &'a [u8],
}
impl std::fmt::Debug for SideInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SideInput")
            .field("media_type", &self.media_type)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
/// The rendered report with the identity its layer has.
#[derive(Clone, Copy)]
pub struct Report<'a> {
    pub layer: &'a str,
    pub artifact: &'a str,
    pub label: &'a str,
    pub rank: u64,
    pub lane: u64,
    pub media_type: &'a str,
    pub bytes: &'a [u8],
}
impl std::fmt::Debug for Report<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Report")
            .field("media_type", &self.media_type)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
/// One executed render and the identities its record and trace step use.
pub struct RenderInput<'a> {
    pub id: &'a str,
    pub label: &'a str,
    /// The context document, as the layer the render is measured over.
    pub context: Bound<'a>,
    /// The templates, in the order their layers are listed; the artifact id is the layer id.
    pub templates: &'a [SideInput<'a>],
    /// Further side inputs that are not layers, for example the rendering policy.
    pub side_inputs: &'a [SideInput<'a>],
    pub report: Report<'a>,
    pub rendered: &'a Rendered,
    pub html: bool,
    /// The id the coverage record is retained under.
    pub coverage_id: &'a str,
    /// The retained observation record: the serialized render result.
    pub observations: Retained<'a>,
}
impl std::fmt::Debug for RenderInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderInput")
            .field("html", &self.html)
            .field("templates", &self.templates.len())
            .field("side_inputs", &self.side_inputs.len())
            .finish_non_exhaustive()
    }
}
pub struct RenderMeasured {
    pub coverage: Coverage,
    /// The coverage record as retained: compact JSON.
    pub coverage_bytes: Vec<u8>,
    pub measured: regen_formats::measure::Measured,
    /// The template layers, in input order; the report layer is `measured.target`.
    pub templates: Vec<trace::Layer>,
    /// The renderer as an adapter of a set: its node rules and how this render exercised them.
    pub adapter: AdapterEntry,
}
impl std::fmt::Debug for RenderMeasured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderMeasured")
            .field("coverage_bytes", &self.coverage_bytes.len())
            .field("templates", &self.templates.len())
            .finish_non_exhaustive()
    }
}
fn clip(text: &str, maximum: usize) -> String {
    if text.chars().count() <= maximum {
        text.to_owned()
    } else {
        text.chars()
            .take(maximum - 1)
            .chain(std::iter::once('…'))
            .collect()
    }
}
/// Measure one executed render: its coverage record, its metrics record and its trace step.
pub fn measure(
    input: &RenderInput<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<RenderMeasured> {
    let bad = |message: &str| Error::invalid("render_measure", message);
    let (report, events) = (&input.rendered.bytes, &input.rendered.observations);
    if report.as_slice() != input.report.bytes {
        return Err(bad("the report bytes are not the render result"));
    }
    let coverage = coverage(
        input.context.bytes,
        input.context.artifact,
        input.rendered,
        input.html,
        limits,
        cancel,
    )?;
    let coverage_bytes = crate::json(
        &coverage.record,
        limits.report_bytes.min(limits.memory_bytes / 8),
    )?;
    let context = regen_formats::measure::layer_of(&input.context, limits, cancel)?;
    let word = if input.html {
        "html text"
    } else {
        "plain text"
    };
    let context_word = if input.html {
        "HTML text"
    } else {
        "plain text"
    };
    // Template layers: every node the engine entered, once, in source order.
    let mut templates = Vec::new();
    let mut kinds_seen: BTreeMap<&str, u64> = BTreeMap::new();
    for template in input.templates {
        let nodes: BTreeSet<(usize, usize, &'static str)> = events
            .iter()
            .filter_map(|event| match event {
                Observation::Enter { span, kind, .. } if span.artifact_id == template.artifact => {
                    Some((span.start, span.end, *kind))
                }
                _ => None,
            })
            .collect();
        let mut elements = Vec::new();
        let (mut texts, mut text_bytes) = (0, 0);
        for (start, end, kind) in &nodes {
            let kind = *kind;
            let body = String::from_utf8_lossy(
                template
                    .bytes
                    .get(*start..*end)
                    .ok_or_else(|| bad("a template node lies outside its template"))?,
            )
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
            let is_text = kind == "text";
            if is_text {
                texts += 1;
                text_bytes += (end - start) as u64;
            }
            *kinds_seen.entry(kind).or_default() += 1;
            elements.push(trace::Element {
                address: format!("{start}-{end}"),
                role: "node".to_owned(),
                kind: if is_text {
                    "template text".to_owned()
                } else {
                    kind.to_owned()
                },
                class: Some("markup".to_owned()),
                label: if is_text {
                    format!("text {start}–{end}")
                } else {
                    clip(if body.is_empty() { kind } else { body.as_str() }, 48)
                },
                text: Some(clip(&body, 48)),
                group: is_text.then_some(0),
                span: Some(trace::Span {
                    start: *start as u64,
                    end: *end as u64,
                }),
            });
        }
        templates.push(trace::Layer {
            id: template.artifact.to_owned(),
            label: clip(template.label, 80),
            role: "side_input".to_owned(),
            rank: input.context.rank,
            lane: input.context.lane,
            artifact: trace::LayerArtifact {
                id: template.artifact.to_owned(),
                media_type: template.media_type.to_owned(),
                profile: None,
                bytes: template.bytes.len() as u64,
                sha256: regen_core::sha256(template.bytes),
            },
            universe: "template_nodes".to_owned(),
            unit: "template nodes".to_owned(),
            totals: trace::Totals {
                elements: elements.len() as u64,
                listed: elements.len() as u64,
            },
            groups: vec![trace::Group {
                label: "template text".to_owned(),
                parent: None,
                address: None,
                kind: Some("template text".to_owned()),
                element: None,
                elements: texts,
                listed: texts,
                bytes: Some(text_bytes),
            }],
            elements,
        });
    }
    // Template text: emitted runs whose innermost writer is a text node, by the template that holds the node.
    let mut runs: Vec<(u64, u64)> = vec![(0, 0); input.templates.len()];
    for event in events {
        if let Observation::Emit {
            start,
            end,
            occurrences,
            ..
        } = event
            && let Some((span, "text")) = occurrences
                .last()
                .and_then(|writer| entered(events, *writer))
            && let Some(at) = input
                .templates
                .iter()
                .position(|template| template.artifact == span.artifact_id)
        {
            runs[at].0 += 1;
            runs[at].1 += (end - start) as u64;
        }
    }
    let (text_runs, text_bytes) = runs
        .iter()
        .fold((0, 0), |sum, run| (sum.0 + run.0, sum.1 + run.1));
    let position: BTreeMap<(u64, u64), usize> = context
        .elements
        .iter()
        .enumerate()
        .filter(|(_, element)| element.role == "value")
        .filter_map(|(index, element)| element.span.map(|span| ((span.start, span.end), index)))
        .collect();
    let (mut ends, mut pending) = (Vec::new(), Vec::new());
    for (index, value) in coverage.values.iter().enumerate() {
        let source = *position
            .get(&(value.span.0 as u64, value.span.1 as u64))
            .ok_or_else(|| bad("a measured value is not an element of the context layer"))?;
        if context.elements[source].address != value.pointer {
            return Err(bad(
                "a measured value sits at another address in the context layer",
            ));
        }
        match value.reason {
            Some(reason) => ends.push(trace::Terminal {
                element: Some(source as u64),
                state: "omitted".to_owned(),
                rule: None,
                count: 1,
                reason: Some(clip(reason_text(reason), 200)),
                ..trace::Terminal::default()
            }),
            None => pending.extend(
                value
                    .outputs
                    .iter()
                    .map(|output| (output.start, output.end, source, index, output)),
            ),
        }
    }
    pending.sort_by_key(|entry| (entry.0, entry.1, entry.2));
    // Each template expression that wrote a value is a rule of this run, with the site where it is written.
    let (mut sites, mut elements, mut links) = (
        Vec::<((&str, usize, usize), u64)>::new(),
        Vec::<trace::Element>::new(),
        Vec::<trace::Link>::new(),
    );
    for (start, end, source, index, output) in &pending {
        let (value, span) = (
            &coverage.values[*index],
            output
                .template
                .as_ref()
                .ok_or_else(|| bad("a written range has no template expression"))?,
        );
        let key = (span.artifact_id.as_str(), span.start, span.end);
        let rule = match sites
            .iter_mut()
            .enumerate()
            .find(|(_, (site, _))| *site == key)
        {
            Some((at, (_, count))) => {
                *count += 1;
                at
            }
            None => {
                sites.push((key, 1));
                sites.len() - 1
            }
        };
        let written = report
            .get(*start..*end)
            .ok_or_else(|| bad("a written range lies outside the report"))?;
        let mut same = Vec::new();
        if output.read_back {
            same.push("value".to_owned());
        }
        if value.kind == "string" {
            same.push("class".to_owned());
        }
        if written == value.text.as_bytes() {
            same.push("lexeme".to_owned());
        }
        elements.push(trace::Element {
            address: format!("{start}-{end}"),
            role: "range".to_owned(),
            kind: word.to_owned(),
            class: Some("string".to_owned()),
            label: context.elements[*source].label.clone(),
            text: Some(clip(&String::from_utf8_lossy(written), 48)),
            group: Some(0),
            span: Some(trace::Span {
                start: *start as u64,
                end: *end as u64,
            }),
        });
        links.push(trace::Link {
            source: None,
            from: *source as u64,
            to: elements.len() as u64 - 1,
            rule: rule as u64,
            same,
        });
    }
    if sites.len() + 1 + NODE_RULES.len() > 64 {
        return Err(Error::limit(
            "a render with more than 58 writing expressions exceeds the rules of one trace step",
        ));
    }
    let value_bytes: u64 = elements
        .iter()
        .filter_map(|element| element.span)
        .map(|span| span.end - span.start)
        .sum();
    let report_layer = trace::Layer {
        id: input.report.layer.to_owned(),
        label: clip(input.report.label, 80),
        role: "target".to_owned(),
        rank: input.report.rank,
        lane: input.report.lane,
        artifact: trace::LayerArtifact {
            id: input.report.artifact.to_owned(),
            media_type: input.report.media_type.to_owned(),
            profile: None,
            bytes: report.len() as u64,
            sha256: regen_core::sha256(report),
        },
        universe: "report_bytes".to_owned(),
        unit: "byte ranges".to_owned(),
        totals: trace::Totals {
            elements: elements.len() as u64 + text_runs,
            listed: elements.len() as u64,
        },
        groups: vec![
            trace::Group {
                label: "context values".to_owned(),
                parent: None,
                address: None,
                kind: Some(word.to_owned()),
                element: None,
                elements: elements.len() as u64,
                listed: elements.len() as u64,
                bytes: Some(value_bytes),
            },
            trace::Group {
                label: "markup and labels".to_owned(),
                parent: None,
                address: None,
                kind: Some("template text".to_owned()),
                element: None,
                elements: text_runs,
                listed: 0,
                bytes: Some(text_bytes),
            },
        ],
        elements,
    };
    let mut rules = Vec::new();
    for ((artifact, start, end), count) in &sites {
        let (layer, template) = templates
            .iter()
            .zip(input.templates)
            .find(|(layer, _)| layer.id == *artifact)
            .ok_or_else(|| bad("a writing expression is in no supplied template"))?;
        let node = layer
            .elements
            .iter()
            .position(|element| {
                element.span
                    == Some(trace::Span {
                        start: *start as u64,
                        end: *end as u64,
                    })
            })
            .ok_or_else(|| bad("a writing expression is not a node of its template"))?;
        let written = String::from_utf8_lossy(&template.bytes[*start..*end]).into_owned();
        rules.push(trace::Rule {
            label: clip(
                if written.is_empty() {
                    "expression"
                } else {
                    &written
                },
                48,
            ),
            effect: "mapped".to_owned(),
            basis: "run".to_owned(),
            target_kind: Some(word.to_owned()),
            general: Some(format!("interpolation: escaped as {context_word}")),
            site: Some(trace::Site {
                layer: (*artifact).to_owned(),
                element: node as u64,
            }),
            count: *count,
            ..trace::Rule::default()
        });
    }
    let text_rule = rules.len() as u64;
    rules.push(trace::Rule {
        label: "template text: copied unchanged".to_owned(),
        effect: "mapped".to_owned(),
        basis: "table".to_owned(),
        source_kind: Some("text".to_owned()),
        target_kind: Some("the same bytes".to_owned()),
        count: text_runs,
        ..trace::Rule::default()
    });
    let silent = |kind: &str| format!("{{% {kind} %}}: writes nothing itself");
    for rule in NODE_RULES
        .iter()
        .filter(|rule| rule.writes == Writes::Nothing)
    {
        rules.push(trace::Rule {
            label: silent(rule.kind),
            effect: "silent".to_owned(),
            basis: "table".to_owned(),
            source_kind: Some(rule.kind.to_owned()),
            count: kinds_seen.get(rule.kind).copied().unwrap_or(0),
            ..trace::Rule::default()
        });
    }
    let bundles: Vec<trace::Bundle> = runs
        .iter()
        .enumerate()
        .filter(|(_, run)| run.0 > 0)
        .map(|(at, run)| trace::Bundle {
            source: Some(1 + at as u64),
            from_group: 0,
            to_group: 1,
            rule: text_rule,
            count: run.0,
            bytes: Some(run.1),
        })
        .collect();
    let (total, outside) = (
        coverage.values.len() as u64,
        context.elements.len() as u64 - coverage.values.len() as u64,
    );
    let carried = coverage.covered();
    let evidence = vec![
        Evidence::of("render_coverage", input.coverage_id, &coverage_bytes),
        Evidence::of(
            "observations",
            input.observations.id,
            input.observations.bytes,
        ),
    ];
    let adapter = input.rendered.implementation;
    let step = trace::Step {
        id: input.id.to_owned(),
        label: clip(input.label, 14),
        disposition: "completed".to_owned(),
        sources: std::iter::once(input.context.layer.to_owned())
            .chain(
                input
                    .templates
                    .iter()
                    .map(|template| template.artifact.to_owned()),
            )
            .collect(),
        target: Some(input.report.layer.to_owned()),
        adapter: adapter.to_owned(),
        scope: trace::Scope {
            universe: "scalar_values".to_owned(),
            measured: total,
            outside,
            reason: Some(clip(UNIVERSE, 200)),
        },
        totals: trace::StepTotals {
            links: links.len() as u64 + text_runs,
            carried,
            ended: ends.len() as u64,
            started: 0,
        },
        rules,
        links,
        bundles: Some(bundles),
        ends,
        starts: Vec::new(),
        evidence: evidence.clone(),
    };
    // The metrics: counted per value, with the ranges behind each count as a part.
    let links = &step.links;
    let mut by_value: BTreeMap<u64, Vec<&trace::Link>> = BTreeMap::new();
    for link in links {
        by_value.entry(link.from).or_default().push(link);
    }
    let all_have = |flag: &str| {
        by_value
            .values()
            .filter(|group| {
                group
                    .iter()
                    .all(|link| link.same.iter().any(|same| same == flag))
            })
            .count() as u64
    };
    let ranges = |flag: &str| {
        links
            .iter()
            .filter(|link| link.same.iter().any(|same| same == flag))
            .count() as u64
    };
    let fired = |kind: &str| match kind {
        "text" => text_runs,
        "interpolation" => links.len() as u64,
        other => kinds_seen.get(other).copied().unwrap_or(0),
    };
    // Kind pairs in the order the report presents them, each counted once per value.
    let kind_of: BTreeMap<u64, &'static str> = pending
        .iter()
        .map(|(_, _, source, index, _)| (*source as u64, coverage.values[*index].kind))
        .collect();
    let mut pairs: Vec<Part> = Vec::new();
    for link in links {
        let key = format!("json/{} → {word}", kind_of[&link.from]);
        if !pairs.iter().any(|part| part.key == key) {
            pairs.push(
                Part::count(key, 0).with_note(if kind_of[&link.from] == "string" {
                    "same"
                } else {
                    "class_changed"
                }),
            );
        }
    }
    for source in by_value.keys() {
        let key = format!("json/{} → {word}", kind_of[source]);
        if let Some(part) = pairs.iter_mut().find(|part| part.key == key) {
            *part.value.get_or_insert(0) += 1;
        }
    }
    let template_bytes: u64 = input
        .templates
        .iter()
        .map(|template| template.bytes.len() as u64)
        .sum();
    let roles: Vec<&str> = evidence.iter().map(|entry| entry.role.as_str()).collect();
    let metrics = vec![
        Metric::share("coverage.scalars", carried, total, "scalar values")
            .from(&["render_coverage", "observations"]),
        Metric::count("loss.units", total - carried, "scalar values")
            .from(&["render_coverage"])
            .parts(REASONS.iter().enumerate().map(|(index, reason)| {
                Part::count(
                    reason.0,
                    coverage
                        .values
                        .iter()
                        .filter(|value| value.reason == Some(index))
                        .count() as u64,
                )
            })),
        Metric::share(
            "fidelity.value",
            all_have("value"),
            carried,
            "scalar values",
        )
        .by("comparator")
        .from(&["render_coverage", "output_bytes"])
        .relation(coverage.method())
        .parts([Part::share(
            "report ranges that read back as the value",
            ranges("value"),
            links.len() as u64,
        )]),
        Metric::share("fidelity.type", all_have("class"), carried, "scalar values")
            .from(&["render_coverage", "format_model"])
            .parts(pairs),
        Metric::share(
            "fidelity.lexeme",
            all_have("lexeme"),
            carried,
            "scalar values",
        )
        .from(&["render_coverage", "source_bytes", "output_bytes"])
        .parts([Part::share(
            "report ranges equal to the value's own text",
            ranges("lexeme"),
            links.len() as u64,
        )]),
        Metric::share(
            "bytes.target_from_source",
            value_bytes,
            report.len() as u64,
            "bytes",
        )
        .from(&["observations", "output_bytes"])
        .parts([
            Part::count("written for context values", value_bytes),
            Part::count("template text", text_bytes),
        ]),
        Metric::grade("roundtrip.grade", coverage.reversible())
            .by("comparator")
            .from(&["render_coverage"]),
        Metric::share(
            "exercise.rules",
            NODE_RULES
                .iter()
                .filter(|rule| fired(rule.kind) > 0)
                .count() as u64,
            NODE_RULES.len() as u64,
            "node rules",
        )
        .from(&["observations", "rule_table"])
        .step(input.id)
        .adapter(adapter)
        .parts(NODE_RULES.iter().enumerate().map(|(index, rule)| {
            Part::count(rule.kind, fired(rule.kind))
                .with_rule(Some(index))
                .with_note(if fired(rule.kind) > 0 {
                    "fired"
                } else {
                    "unfired"
                })
        })),
        Metric::count(
            "size.source_bytes",
            input.context.bytes.len() as u64,
            "bytes",
        )
        .from(&["source_bytes"])
        .parts([
            Part::count("context", input.context.bytes.len() as u64),
            Part::count("templates", template_bytes),
        ]),
        Metric::count("size.target_bytes", report.len() as u64, "bytes").from(&["output_bytes"]),
        Metric::count(
            "size.record_bytes",
            evidence.iter().map(|entry| entry.bytes).sum(),
            "bytes",
        )
        .from(&roles)
        .parts(
            evidence
                .iter()
                .map(|entry| Part::count(entry.role.clone(), entry.bytes)),
        ),
    ]
    .into_iter()
    .map(|metric| {
        if metric.anchor.is_some() {
            metric
        } else {
            metric.step(input.id)
        }
    })
    .collect();
    // A value no expression wrote is in no disposition: nothing recorded excludes it, and it did not fail.
    let mut kinds: Vec<KindRow> = Vec::new();
    for value in &coverage.values {
        let kind = format!("json/{}", value.kind);
        let at = kinds
            .iter()
            .position(|row| row.kind == kind)
            .unwrap_or_else(|| {
                kinds.push(KindRow {
                    kind,
                    class: value.kind.to_owned(),
                    universe: "scalar_values".to_owned(),
                    ..KindRow::default()
                });
                kinds.len() - 1
            });
        kinds[at].total += 1;
        if !value.outputs.is_empty() {
            kinds[at].mapped += 1;
        }
    }
    let node_rows: Vec<RuleRow> = NODE_RULES
        .iter()
        .enumerate()
        .map(|(index, rule)| RuleRow {
            index: index as u64,
            universe: "program_branches".to_owned(),
            source: Some(rule.kind.to_owned()),
            when: if rule.reads {
                "reads a value"
            } else {
                "reads nothing"
            }
            .to_owned(),
            effect: if rule.writes == Writes::Nothing {
                "silent"
            } else {
                "mapped"
            }
            .to_owned(),
            target: match rule.writes {
                Writes::Template => Some("the same bytes".to_owned()),
                Writes::Value => Some(format!("the value as {context_word}")),
                Writes::Nothing => None,
            },
            code: None,
            label: match rule.writes {
                Writes::Template => "template text: copied unchanged".to_owned(),
                Writes::Value => format!("{{{{ expression }}}}: escaped as {context_word}"),
                Writes::Nothing => silent(rule.kind),
            },
            fired: fired(rule.kind),
            inputs: None,
        })
        .collect();
    let side = |side: &SideInput<'_>| Artifact {
        id: side.artifact.to_owned(),
        label: Some(clip(side.label, 80)),
        role: "side_input".to_owned(),
        profile: None,
        media_type: side.media_type.to_owned(),
        bytes: side.bytes.len() as u64,
        sha256: regen_core::sha256(side.bytes),
    };
    let record = Record {
        format: METRICS_FORMAT.to_owned(),
        id: input.id.to_owned(),
        label: clip(input.label, 14),
        operation: "render".to_owned(),
        disposition: "completed".to_owned(),
        conversion: None,
        implementation: None,
        inputs: std::iter::once(Artifact {
            id: input.context.artifact.to_owned(),
            label: Some(clip(input.context.label, 80)),
            role: "source".to_owned(),
            profile: Some(input.context.profile.id().to_owned()),
            media_type: input.context.media_type.to_owned(),
            bytes: input.context.bytes.len() as u64,
            sha256: regen_core::sha256(input.context.bytes),
        })
        .chain(input.templates.iter().chain(input.side_inputs).map(side))
        .collect(),
        output: Some(Artifact {
            id: input.report.artifact.to_owned(),
            label: Some(clip(input.report.label, 80)),
            role: "output".to_owned(),
            profile: None,
            media_type: input.report.media_type.to_owned(),
            bytes: report.len() as u64,
            sha256: regen_core::sha256(report),
        }),
        evidence,
        measured: regen_formats::measure::record::MeasuredOver {
            universe: "scalar_values".to_owned(),
            unit: "scalar values".to_owned(),
            relation: Some(coverage.method().to_owned()),
            denominators: "independent".to_owned(),
            oracle: "none".to_owned(),
        },
        reference: None,
        metrics,
        kinds,
        rules: node_rows.clone(),
        timing: None,
        caveats: [
            "single_input",
            "scalar_universe_only",
            "no_independent_oracle",
        ]
        .iter()
        .map(|caveat| (*caveat).to_owned())
        .collect(),
    };
    let table_bytes = crate::json(&NODE_RULES, limits.control_bytes)?;
    let writing = NODE_RULES
        .iter()
        .filter(|rule| rule.writes != Writes::Nothing)
        .count() as u64;
    let adapter_entry = AdapterEntry {
        id: adapter.to_owned(),
        source: format!("{} context and Tera templates", input.context.profile.id()),
        target: input.report.media_type.to_owned(),
        table: TableInfo {
            rules: NODE_RULES.len() as u64,
            sha256: Some(regen_core::sha256(&table_bytes)),
            round_trip: None,
            held_by: vec![HeldBy {
                test: "template_rules".to_owned(),
                file: "crates/regen-render/tests/template_rules.rs".to_owned(),
                corpus: None,
            }],
        },
        metrics: vec![
            Metric::count("table.rules", NODE_RULES.len() as u64, "node rules")
                .declared("table", "adapter", "declared")
                .from(&["rule_table"])
                .adapter(adapter)
                .parts([
                    Part::count("write report bytes", writing),
                    Part::count(
                        "write nothing themselves",
                        NODE_RULES.len() as u64 - writing,
                    ),
                ]),
        ],
        rules: node_rows,
        kinds: Vec::new(),
    };
    let fired_counts = NODE_RULES.iter().map(|rule| fired(rule.kind)).collect();
    Ok(RenderMeasured {
        coverage,
        coverage_bytes,
        measured: regen_formats::measure::Measured {
            record,
            step,
            source: context,
            target: Some(report_layer),
            fired: fired_counts,
            table: None,
        },
        templates,
        adapter: adapter_entry,
    })
}
