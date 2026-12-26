// SPDX-License-Identifier: Apache-2.0
//! Optional offline graph presentation. No remote font, external runtime, source
//! span invention, effect API or evidence verifier. Native HTML is authoritative
//! for accessibility; SVG is a linked overview of the same exact occurrences.
pub mod provider;
use regen_core::{
    ArtifactStorage, BindingStorage, BoundedBytes, Cancellation, Error, Result,
    contracts::Limits,
    graph::{self, Bounds, Graph, Projection, Subject, Validated},
};
use regen_formats::json::Document;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};
pub const DATA_ID: &str = "urn:regen:graph:data:1";
pub const CONFIG_ID: &str = "urn:regen:graph:config:1";
pub const RESULT_ID: &str = "urn:regen:graph:results:1";
pub const DATA_SCHEMA: &[u8] = include_bytes!("../contracts/graph.schema.json");
pub const CONFIG_SCHEMA: &[u8] = include_bytes!("../contracts/graph-config.schema.json");
pub const RESULT_SCHEMA: &[u8] = include_bytes!("../contracts/graph-results.schema.json");
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub format: String,
    pub bounds: Bounds,
    pub selected: Vec<String>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub path: Option<PathQuery>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathQuery {
    pub from: String,
    pub to: String,
    pub max_hops: usize,
}
pub fn data_profile() -> Result<BindingStorage> {
    BindingStorage::new(DATA_ID, "1.0.0", regen_core::sha256(DATA_SCHEMA))
}
pub fn profile() -> Result<BindingStorage> {
    BindingStorage::new(
        "regen-graph-g01",
        "1.0.0",
        regen_core::sha256(CONFIG_SCHEMA),
    )
}
pub fn result_profile() -> Result<BindingStorage> {
    BindingStorage::new(RESULT_ID, "1.0.0", regen_core::sha256(RESULT_SCHEMA))
}
pub fn html_profile() -> Result<BindingStorage> {
    BindingStorage::new(
        "html-pinned-tree-construction",
        "1.0.0",
        regen_core::sha256(regen_core::PROFILES_BYTES),
    )
}
pub fn svg_profile() -> Result<BindingStorage> {
    BindingStorage::new(
        "asset-inventory-and-opaque-copy",
        "1.0.0",
        regen_core::sha256(regen_core::PROFILES_BYTES),
    )
}
fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("graph_render", message)
}
pub fn decode(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Graph> {
    Document::parse_with_cancel(bytes, limits, cancel)?;
    serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))
}
#[derive(Clone, Debug, Serialize)]
pub struct PlannedOutput {
    pub id: &'static str,
    pub destination: &'static str,
    pub media_type: &'static str,
    pub profile: BindingStorage,
    pub report: bool,
}
pub fn plan_outputs() -> Result<Vec<PlannedOutput>> {
    Ok(vec![
        PlannedOutput {
            id: "graph-full",
            destination: "index.html",
            media_type: "text/html",
            profile: html_profile()?,
            report: false,
        },
        PlannedOutput {
            id: "graph-filtered",
            destination: "filtered.html",
            media_type: "text/html",
            profile: html_profile()?,
            report: false,
        },
        PlannedOutput {
            id: "graph-overview",
            destination: "graph.svg",
            media_type: "image/svg+xml",
            profile: svg_profile()?,
            report: false,
        },
        PlannedOutput {
            id: "graph-data",
            destination: "graph-data.json",
            media_type: "application/json",
            profile: data_profile()?,
            report: false,
        },
        PlannedOutput {
            id: "graph-report",
            destination: "regen-graph.json",
            media_type: "application/json",
            profile: profile()?,
            report: true,
        },
    ])
}
pub struct Product {
    pub destination: &'static str,
    pub artifact: ArtifactStorage,
    pub bytes: Vec<u8>,
    pub report: bool,
}
impl std::fmt::Debug for Product {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Product")
            .field("destination", &self.destination)
            .field("bytes", &self.bytes.len())
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub struct Rendered {
    pub products: Vec<Product>,
}
#[derive(Debug, Serialize)]
pub struct Inventory<'a> {
    pub destination: &'a str,
    pub artifact: &'a ArtifactStorage,
    pub origin: &'static str,
}
#[derive(Serialize)]
struct Report<'a> {
    format: &'static str,
    configuration: &'a ArtifactStorage,
    source: &'a ArtifactStorage,
    graph: &'a Graph,
    full: &'a Projection<'a>,
    filtered: &'a Projection<'a>,
    path: Option<graph::Path<'a>>,
    payloads: Vec<Inventory<'a>>,
    evidence_status: &'static str,
}
/// The most bytes one graph product may hold under `limits`: each page, the
/// overview, the report and the exact copy of the source graph. The source is
/// therefore captured and admitted under the same bound.
pub fn product_maximum(limits: &Limits) -> u64 {
    limits
        .output_bytes
        .min(limits.report_bytes)
        .min(regen_core::capacity::product_bytes(limits) / 8)
}
/// The bytes of each product of one graph drawing, measured before any is produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Sizes {
    pub full: u64,
    pub filtered: u64,
    pub overview: u64,
    pub data: u64,
    pub report: u64,
    /// The most nodes the validity parse of either page builds: an element per
    /// start tag (the pages spell out every element) and at most one text run
    /// before each tag and one after the last.
    pub nodes: u64,
}
impl Sizes {
    /// Whether `limits` admit drawing these products: each within the product
    /// maximum, all together within the product share of the accounted memory,
    /// and each page within the parser admission of its format validator.
    pub fn drawable(&self, limits: &Limits) -> bool {
        let products = [
            self.full,
            self.filtered,
            self.overview,
            self.data,
            self.report,
        ];
        let pages = [("graph-full", self.full), ("graph-filtered", self.filtered)];
        self.nodes <= limits.units
            && products
                .iter()
                .all(|bytes| *bytes <= product_maximum(limits))
            && products
                .iter()
                .try_fold(0u64, |total, bytes| total.checked_add(*bytes))
                .is_some_and(|total| total <= regen_core::capacity::product_bytes(limits))
            && pages.iter().all(|(id, bytes)| {
                usize::try_from(*bytes)
                    .ok()
                    .and_then(|bytes| crate::html::validity_reservation(bytes, id, limits).ok())
                    .is_some_and(|reserved| reserved <= limits.memory_bytes)
            })
    }
}
/// Caller supplies exact captured metadata and bytes; no ambient reads occur.
pub fn render(
    configuration: &ArtifactStorage,
    config_bytes: &[u8],
    source: &ArtifactStorage,
    source_bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Rendered> {
    limits.validate()?;
    crate::check(cancel)?;
    let admitted = |limits: &Limits| {
        config_bytes.len() as u64 <= limits.control_bytes
            && source_bytes.len() as u64 <= product_maximum(limits)
            && (config_bytes.len() + source_bytes.len()) as u64 <= limits.memory_bytes / 32
    };
    if !admitted(limits) {
        return Err(Error::limit(format!(
            "graph configuration/source admission: a source of {} bytes is copied into graph-data.json, and these limits admit {} bytes; {}",
            source_bytes.len(),
            product_maximum(limits).min(limits.memory_bytes / 32),
            regen_core::capacity::admitting(limits, admitted)
        )));
    }
    configuration.verify(config_bytes)?;
    source.verify(source_bytes)?;
    let config_binding =
        BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA))?;
    if configuration.media_type() != "application/json"
        || configuration.profile() != &config_binding
        || source.media_type() != "application/json"
        || source.profile() != &data_profile()?
    {
        return Err(invalid("exact graph config/data profiles required"));
    }
    Document::parse_with_cancel(config_bytes, limits, cancel)?;
    let config: Config =
        serde_json::from_slice(config_bytes).map_err(|e| invalid(e.to_string()))?;
    if config.format != "regen.graph-config/1" {
        return Err(invalid("unknown graph configuration version"));
    }
    let graph = decode(source_bytes, limits, cancel)?;
    let validated = graph.validate(&config.bounds, limits, cancel)?;
    let full = validated.project(&[], cancel)?;
    let filtered = validated.project(&config.selected, cancel)?;
    let path = config
        .path
        .as_ref()
        .map(|query| validated.path(&query.from, &query.to, query.max_hops, cancel))
        .transpose()?;
    let plans = plan_outputs()?;
    if plans.len() as u64 > limits.outputs {
        return Err(Error::limit("complete graph output inventory"));
    }
    // Measure every product before producing any, and refuse a drawing these
    // limits cannot hold, naming the capacity that can.
    let sizes = {
        let overview = svg(&validated, &full, Text::counting(), cancel)?.counted();
        let page = |projection: &Projection<'_>, diagram: Counted, filtered: bool| {
            html(
                &validated,
                projection,
                path.as_ref(),
                Diagram::Size(diagram),
                filtered,
                Text::counting(),
                cancel,
            )
            .map(Text::counted)
        };
        let filtered_overview = if config.selected.is_empty() {
            overview
        } else {
            svg(&validated, &filtered, Text::counting(), cancel)?.counted()
        };
        let (full_page, filtered_page) = (
            page(&full, overview, false)?,
            page(&filtered, filtered_overview, true)?,
        );
        let nodes = full_page.nodes().max(filtered_page.nodes());
        let (full_page, filtered_page, overview) =
            (full_page.bytes, filtered_page.bytes, overview.bytes);
        let measured = [
            full_page,
            filtered_page,
            overview,
            source_bytes.len() as u64,
        ];
        let placeholders = plans
            .iter()
            .filter(|p| !p.report)
            .zip(measured)
            .map(|(planned, bytes)| placeholder(planned, bytes))
            .collect::<Result<Vec<_>>>()?;
        let mut counted = Text::counting();
        let payloads = inventory(
            plans
                .iter()
                .filter(|p| !p.report)
                .map(|p| p.destination)
                .zip(&placeholders),
        );
        serde_json::to_writer(
            &mut counted.0,
            &results(
                configuration,
                source,
                &graph,
                &full,
                &filtered,
                path.clone(),
                payloads,
            ),
        )
        .map_err(|e| Error::limit(e.to_string()))?;
        Sizes {
            full: full_page,
            filtered: filtered_page,
            overview,
            data: source_bytes.len() as u64,
            report: counted.counted().bytes,
            nodes,
        }
    };
    if !sizes.drawable(limits) {
        return Err(Error::limit(format!(
            "graph drawing admission: index.html would be {} bytes, filtered.html {}, graph.svg {}, graph-data.json {} and regen-graph.json {}, a page up to {} parsed nodes; these limits admit {} bytes a product, {} together, units {} and parser admission within memory_bytes {}; {}, or draw a selection (--select)",
            sizes.full,
            sizes.filtered,
            sizes.overview,
            sizes.data,
            sizes.report,
            sizes.nodes,
            product_maximum(limits),
            limits.memory_bytes / 8,
            limits.units,
            limits.memory_bytes,
            regen_core::capacity::admitting(limits, |limits| sizes.drawable(limits))
        )));
    }
    // Retain a bounded complete product set before opening any provider stream.
    let maximum = product_maximum(limits);
    let full_svg = svg(&validated, &full, Text::new(maximum), cancel)?.finish();
    let full_html = html(
        &validated,
        &full,
        path.as_ref(),
        Diagram::Markup(&full_svg),
        false,
        Text::new(maximum),
        cancel,
    )?
    .finish();
    let filtered_html = if config.selected.is_empty() {
        html(
            &validated,
            &filtered,
            path.as_ref(),
            Diagram::Markup(&full_svg),
            true,
            Text::new(maximum),
            cancel,
        )?
        .finish()
    } else {
        let diagram = svg(&validated, &filtered, Text::new(maximum), cancel)?.finish();
        html(
            &validated,
            &filtered,
            path.as_ref(),
            Diagram::Markup(&diagram),
            true,
            Text::new(maximum),
            cancel,
        )?
        .finish()
    };
    let payloads = [full_html, filtered_html, full_svg, source_bytes.to_vec()];
    let mut products = Vec::with_capacity(plans.len());
    let mut total = 0u64;
    for (planned, bytes) in plans.iter().filter(|p| !p.report).zip(payloads) {
        crate::check(cancel)?;
        total = total
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| Error::limit("graph retained products"))?;
        if total > limits.memory_bytes / 8 {
            return Err(Error::limit("graph retained products"));
        }
        let artifact = ArtifactStorage::capture(
            planned.id,
            planned.id,
            planned.media_type,
            planned.profile.clone(),
            &bytes,
        )?;
        products.push(Product {
            destination: planned.destination,
            artifact,
            bytes,
            report: false,
        });
    }
    let report = results(
        configuration,
        source,
        &graph,
        &full,
        &filtered,
        path,
        inventory(products.iter().map(|p| (p.destination, &p.artifact))),
    );
    let bytes = crate::json(&report, maximum)?;
    drop(report);
    if total.saturating_add(bytes.len() as u64) > limits.memory_bytes / 8 {
        return Err(Error::limit("graph report retention"));
    }
    let planned = plans
        .last()
        .ok_or_else(|| invalid("missing report declaration"))?;
    let artifact = ArtifactStorage::capture(
        planned.id,
        planned.id,
        planned.media_type,
        planned.profile.clone(),
        &bytes,
    )?;
    products.push(Product {
        destination: planned.destination,
        artifact,
        bytes,
        report: true,
    });
    Ok(Rendered { products })
}
fn results<'a>(
    configuration: &'a ArtifactStorage,
    source: &'a ArtifactStorage,
    graph: &'a Graph,
    full: &'a Projection<'a>,
    filtered: &'a Projection<'a>,
    path: Option<graph::Path<'a>>,
    payloads: Vec<Inventory<'a>>,
) -> Report<'a> {
    Report {
        format: "regen.graph-results/1",
        configuration,
        source,
        graph,
        full,
        filtered,
        path,
        payloads,
        evidence_status: "supplied_findings_not_independently_verified",
    }
}
fn inventory<'a>(
    payloads: impl Iterator<Item = (&'static str, &'a ArtifactStorage)>,
) -> Vec<Inventory<'a>> {
    payloads
        .map(|(destination, artifact)| Inventory {
            destination,
            artifact,
            origin: if destination == "graph-data.json" {
                "exact_input_copy"
            } else {
                "generated_graph_projection"
            },
        })
        .collect()
}
/// The metadata of a product not yet produced: its exact length and a digest of
/// the same length, so the report it enters can be measured byte for byte.
fn placeholder(planned: &PlannedOutput, bytes: u64) -> Result<ArtifactStorage> {
    use regen_core::contracts::{ArtifactRef, Digest, Id};
    let digest = "0".repeat(64);
    planned.profile.with_view(|profile| {
        ArtifactStorage::from_view(&ArtifactRef {
            id: &Id(planned.id),
            role: &Id(planned.id),
            media_type: planned.media_type,
            profile,
            bytes,
            sha256: &Digest(&digest),
            display_name: None,
        })
    })
}
/// What the size pass counts of markup: its bytes, its `<` bytes (an upper
/// bound on its tags: escaped text never holds one) and its `</` pairs (end
/// tags; a pair split across two writes is missed, which only raises the bound).
#[derive(Clone, Copy, Default)]
struct Counted {
    bytes: u64,
    tags: u64,
    ends: u64,
    open: bool,
}
impl Counted {
    fn nodes(&self) -> u64 {
        self.tags
            .saturating_sub(self.ends)
            .saturating_add(self.tags)
            .saturating_add(1)
    }
}
/// Where markup goes: bounded bytes, or only their count (the size pass).
enum Sink {
    Bytes(BoundedBytes),
    Count(Counted),
}
impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Sink::Bytes(out) => out.write(bytes),
            Sink::Count(count) => {
                count.bytes = count.bytes.saturating_add(bytes.len() as u64);
                for byte in bytes {
                    if *byte == b'<' {
                        count.tags = count.tags.saturating_add(1);
                    } else if *byte == b'/' && count.open {
                        count.ends = count.ends.saturating_add(1);
                    }
                    count.open = *byte == b'<';
                }
                Ok(bytes.len())
            }
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
/// The overview a page embeds: its markup, or in the size pass its length.
enum Diagram<'a> {
    Markup(&'a [u8]),
    Size(Counted),
}
struct Text(Sink);
impl Text {
    fn new(maximum: u64) -> Self {
        Self(Sink::Bytes(BoundedBytes::new(maximum)))
    }
    fn counting() -> Self {
        Self(Sink::Count(Counted::default()))
    }
    fn raw(&mut self, text: &str) -> Result<()> {
        self.0
            .write_all(text.as_bytes())
            .map_err(|_| Error::limit("graph markup bytes"))
    }
    fn text(&mut self, text: &str) -> Result<()> {
        // Stream escaping: no intermediate unbounded replacement strings.
        for part in text.split_inclusive(['&', '<', '>', '\"', '\'']) {
            if let Some(last) = part.as_bytes().last() {
                let escaped = match last {
                    b'&' => Some("&amp;"),
                    b'<' => Some("&lt;"),
                    b'>' => Some("&gt;"),
                    b'\"' => Some("&quot;"),
                    b'\'' => Some("&#39;"),
                    _ => None,
                };
                if let Some(escaped) = escaped {
                    self.raw(&part[..part.len() - 1])?;
                    self.raw(escaped)?;
                } else {
                    self.raw(part)?;
                }
            }
        }
        Ok(())
    }
    fn number(&mut self, n: usize) -> Result<()> {
        write!(&mut self.0, "{n}").map_err(|_| Error::limit("graph markup bytes"))
    }
    fn anchor(&mut self, prefix: &str, id: &str) -> Result<()> {
        self.raw(prefix)?;
        for byte in id.bytes() {
            write!(&mut self.0, "{byte:02x}").map_err(|_| Error::limit("graph anchor"))?;
        }
        Ok(())
    }
    fn embed(&mut self, diagram: &Diagram<'_>) -> Result<()> {
        match (diagram, &mut self.0) {
            (Diagram::Markup(bytes), _) => {
                self.raw(std::str::from_utf8(bytes).map_err(|_| invalid("SVG encoding"))?)
            }
            (Diagram::Size(overview), Sink::Count(count)) => {
                count.bytes = count.bytes.saturating_add(overview.bytes);
                count.tags = count.tags.saturating_add(overview.tags);
                count.ends = count.ends.saturating_add(overview.ends);
                count.open = false;
                Ok(())
            }
            (Diagram::Size(_), Sink::Bytes(_)) => Err(invalid(
                "a measured overview cannot be embedded in produced markup",
            )),
        }
    }
    fn finish(self) -> Vec<u8> {
        match self.0 {
            Sink::Bytes(out) => out.into_bytes(),
            Sink::Count(_) => Vec::new(),
        }
    }
    fn counted(self) -> Counted {
        match self.0 {
            Sink::Count(count) => count,
            Sink::Bytes(_) => Counted::default(),
        }
    }
}
fn layer(layer: graph::Layer) -> &'static str {
    match layer {
        graph::Layer::Capability => "Capability paths (declarations)",
        graph::Layer::Planned => "Planned artifact DAG (not execution)",
        graph::Layer::Observed => "Observed lineage (supplied observations)",
        graph::Layer::Domain => "Domain state graph",
        graph::Layer::Engine => "Engine-owned observations (read-only)",
    }
}
fn availability(value: graph::Availability) -> &'static str {
    match value {
        graph::Availability::Available => "available",
        graph::Availability::Unavailable => "unavailable",
        graph::Availability::Unknown => "unknown",
        graph::Availability::Unsupported => "unsupported",
    }
}
fn binding(out: &mut Text, value: &BindingStorage) -> Result<()> {
    out.text(value.id())?;
    out.raw(" @ ")?;
    out.text(value.version())?;
    out.raw(" / ")?;
    out.text(value.digest())
}
fn artifact(out: &mut Text, value: &ArtifactStorage) -> Result<()> {
    out.raw("<dl><dt>Artifact ID</dt><dd>")?;
    out.text(value.id())?;
    out.raw("</dd><dt>Role / media</dt><dd>")?;
    out.text(value.role())?;
    out.raw(" / ")?;
    out.text(value.media_type())?;
    out.raw("</dd><dt>Profile</dt><dd>")?;
    binding(out, value.profile())?;
    out.raw("</dd><dt>Bytes / SHA-256</dt><dd>")?;
    out.number(value.len() as usize)?;
    out.raw(" / ")?;
    out.text(value.digest())?;
    out.raw("</dd></dl>")
}
fn node_link(out: &mut Text, id: &str) -> Result<()> {
    out.raw("<a href=\"#")?;
    out.anchor("node-", id)?;
    out.raw("\">")?;
    out.text(id)?;
    out.raw("</a>")
}
fn html(
    validated: &Validated<'_>,
    projection: &Projection<'_>,
    path: Option<&graph::Path<'_>>,
    diagram: Diagram<'_>,
    filtered: bool,
    mut out: Text,
    cancel: &dyn Cancellation,
) -> Result<Text> {
    let graph = validated.source();
    out.raw("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'sha256-9RsLMnuXH/BjVz6JETAI6HfJjk5kZqPE+hNvn5Srj+s='; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'none'\"><title>")?;
    out.text(&graph.title)?;
    out.raw(": graph</title><style>")?;
    out.raw(STYLE)?;
    out.raw("</style></head><body><a class=\"skip\" href=\"#ledger\">Skip to exact graph ledger</a><main><header><h1>")?;
    out.text(&graph.title)?;
    out.raw("</h1><p>")?;
    out.text(layer(graph.layer))?;
    out.raw("</p><p>Read-only. Supplied findings, not independent verification or execution authority.</p></header><nav aria-label=\"Graph filter\"><a href=\"index.html\"")?;
    if !filtered {
        out.raw(" aria-current=\"page\"")?;
    }
    out.raw(">All occurrences</a><a href=\"filtered.html\"")?;
    if filtered {
        out.raw(" aria-current=\"page\"")?;
    }
    out.raw(">Selected with prerequisites</a></nav><nav class=\"sections\" aria-label=\"On this page\"><a href=\"#overview-title\">Overview</a><a href=\"#ledger\">Exact ledger</a>")?;
    if path.is_some() {
        out.raw("<a href=\"#path-title\">Path &amp; prerequisites</a>")?;
    }
    out.raw("</nav><section aria-labelledby=\"overview-title\"><h2 id=\"overview-title\">Occurrence overview</h2><div class=\"diagram\" data-ledger-figure style=\"--rows:")?;
    out.number(graph_height(
        projection.nodes.len() + projection.transformations.len(),
    ))?;
    out.raw("\"><div class=\"diagram-track\">")?;
    out.embed(&diagram)?;
    out.raw("</div></div><p>Supplementary diagram; crossings and overlaps are not junctions.</p><p class=\"counts\">Subjects: ")?;
    out.number(projection.nodes.len())?;
    out.raw(" displayed, ")?;
    out.number(projection.hidden_nodes)?;
    out.raw(" hidden; transformations: ")?;
    out.number(projection.transformations.len())?;
    out.raw(" displayed, ")?;
    out.number(projection.hidden_transformations)?;
    out.raw(" hidden; edge declarations: ")?;
    out.number(projection.hidden_edges)?;
    out.raw(" hidden.</p>")?;
    if projection.nodes.is_empty() {
        out.raw("<p>No graph occurrences were declared. Inspect the exact source graph; no path or conversion is implied.</p>")?;
    }
    out.raw("</section><section id=\"ledger\" tabindex=\"-1\" aria-labelledby=\"ledger-title\"><h2 id=\"ledger-title\">Exact graph ledger</h2><h3>Occurrences</h3><ol class=\"occurrences\">")?;
    for projected in &projection.nodes {
        crate::check(cancel)?;
        let node = validated
            .node(projected.id)
            .ok_or_else(|| invalid("projection node closure"))?;
        out.raw("<li id=\"")?;
        out.anchor("node-", &node.id)?;
        out.raw("\"><h4>")?;
        out.text(&node.label)?;
        out.raw("</h4><p><strong>Occurrence ")?;
        out.text(&node.id)?;
        out.raw("</strong>: ")?;
        out.text(availability(node.availability))?;
        if projected.boundary {
            out.raw(". Boundary occurrence; ")?;
            out.number(projected.hidden_incoming)?;
            out.raw(" incoming edge declarations are hidden. Inspect the relation type for prerequisite versus reference meaning; use All occurrences to expand.")?;
        }
        out.raw("</p>")?;
        match &node.subject {
            Subject::Artifact { artifact: value } => {
                out.raw("<details><summary>Exact artifact metadata</summary>")?;
                artifact(&mut out, value)?;
                out.raw("</details>")?;
            }
            Subject::Capability { profile } => {
                out.raw("<details><summary>Declared capability binding</summary><p>Declared capability: ")?;
                binding(&mut out, profile)?;
                out.raw("</p></details>")?;
            }
            Subject::Domain { model, state } => {
                out.raw("<p>State: ")?;
                out.text(state)?;
                out.raw("</p><details><summary>Exact model binding</summary><p>Model: ")?;
                binding(&mut out, model)?;
                out.raw("</p></details>")?;
            }
            Subject::Engine {
                owner,
                observation,
                native_id,
            } => {
                out.raw("<p>Native observation ID: ")?;
                out.text(native_id)?;
                out.raw("</p><details><summary>Exact engine owner and observation bindings</summary><p>Engine owner: ")?;
                binding(&mut out, owner)?;
                out.raw("</p>")?;
                artifact(&mut out, observation)?;
                out.raw("</details>")?;
            }
        }
        out.raw("</li>")?;
    }
    out.raw("</ol><h3>Edges, prerequisites and evidence</h3><ol class=\"edges\">")?;
    let shown: BTreeSet<_> = projection.edges.iter().copied().collect();
    let mut edges: Vec<_> = graph
        .edges
        .iter()
        .filter(|e| shown.contains(e.id.as_str()))
        .collect();
    edges.sort_by(|a, b| a.id.cmp(&b.id));
    for edge in edges {
        crate::check(cancel)?;
        out.raw("<li id=\"")?;
        out.anchor("edge-", &edge.id)?;
        out.raw("\"><h4>")?;
        out.text(&edge.id)?;
        out.raw("</h4><p>")?;
        node_link(&mut out, &edge.from)?;
        out.raw(" (port ")?;
        out.text(&edge.from_port)?;
        out.raw(") → ")?;
        node_link(&mut out, &edge.to)?;
        out.raw(" (port ")?;
        out.text(&edge.to_port)?;
        out.raw(")</p><p>Additional required occurrences: ")?;
        if edge.prerequisites.is_empty() {
            out.raw("none declared")?;
        } else {
            for (index, id) in edge.prerequisites.iter().enumerate() {
                if index != 0 {
                    out.raw(", ")?;
                }
                node_link(&mut out, id)?;
            }
        }
        out.raw("</p><dl><dt>Relation type</dt><dd>")?;
        out.text(relation(edge.relation))?;
        out.raw("</dd><dt>Transformation occurrence</dt><dd>")?;
        out.text(&edge.transformation.id)?;
        out.raw("</dd></dl><details><summary>Exact operation, profile and resource bindings</summary><dl><dt>Operation</dt><dd>")?;
        binding(&mut out, &edge.transformation.operation)?;
        out.raw("</dd><dt>Transformation profile</dt><dd>")?;
        binding(&mut out, &edge.transformation.profile)?;
        out.raw("</dd></dl><h5>Bound resources</h5>")?;
        if edge.transformation.resources.is_empty() {
            out.raw("<p>None declared.</p>")?;
        }
        for resource in &edge.transformation.resources {
            artifact(&mut out, resource)?;
        }
        out.raw(
            "</details><h5>Capability constraints (declared, not independently qualified)</h5>",
        )?;
        for (name, constraint) in [
            ("Inverse", &edge.transformation.inverse),
            ("Comparator", &edge.transformation.comparator),
            ("Qualification", &edge.transformation.qualification),
        ] {
            out.raw("<p><strong>")?;
            out.text(name)?;
            out.raw("</strong>: ")?;
            out.text(availability(constraint.availability))?;
            out.raw(", ")?;
            out.text(&constraint.detail)?;
            out.raw("</p>")?;
            if let Some(value) = &constraint.binding {
                out.raw("<details><summary>Exact ")?;
                out.text(name)?;
                out.raw(" binding</summary><p>")?;
                binding(&mut out, value)?;
                out.raw("</p></details>")?;
            }
        }
        out.raw("<h5>Declared losses</h5><ul>")?;
        for loss in &edge.transformation.declared_losses {
            out.raw("<li>")?;
            out.text(loss)?;
            out.raw("</li>")?;
        }
        out.raw("</ul>")?;
        if edge.transformation.declared_losses.is_empty() {
            out.raw("<p>No loss declarations supplied; this does not establish losslessness.</p>")?;
        }
        out.raw("<h5>Evidence applicability</h5>")?;
        for dimension_value in [
            graph::Dimension::Coverage,
            graph::Dimension::RoundTripBytes,
            graph::Dimension::RoundTripSyntax,
            graph::Dimension::RoundTripValues,
            graph::Dimension::RoundTripDomain,
        ] {
            if !edge.evidence.iter().any(|e| e.dimension == dimension_value) {
                out.raw("<p>")?;
                out.text(dimension(dimension_value))?;
                out.raw(": unknown (no evidence supplied for this dimension).</p>")?;
            }
        }
        for evidence in &edge.evidence {
            out.raw("<details><summary>")?;
            out.text(&evidence.id)?;
            out.raw(": ")?;
            out.text(dimension(evidence.dimension))?;
            out.raw(": ")?;
            out.text(finding(evidence.finding))?;
            out.raw(" (supplied finding; exact applicability)</summary><p>")?;
            out.text(&evidence.detail)?;
            out.raw("</p><p>Exact operation: ")?;
            binding(&mut out, &evidence.operation)?;
            out.raw("</p><p>Exact profile: ")?;
            binding(&mut out, &evidence.profile)?;
            out.raw("</p><h6>Evidence reference</h6>")?;
            artifact(&mut out, &evidence.reference)?;
            out.raw("<p>Exact transformation occurrence: ")?;
            out.text(&evidence.transformation)?;
            out.raw("; edge ")?;
            out.text(&evidence.edge)?;
            out.raw("; ports ")?;
            out.text(&evidence.from_port)?;
            out.raw(" → ")?;
            out.text(&evidence.to_port)?;
            out.raw("</p>")?;
            out.raw("<h6>Applicable input occurrences</h6>")?;
            for operand in &evidence.inputs {
                node_link(&mut out, &operand.occurrence)?;
                artifact(&mut out, &operand.artifact)?;
            }
            out.raw("<h6>Applicable output occurrences</h6>")?;
            for operand in &evidence.outputs {
                node_link(&mut out, &operand.occurrence)?;
                artifact(&mut out, &operand.artifact)?;
            }
            out.raw("<h6>Applicable resources</h6>")?;
            for resource in &evidence.resources {
                artifact(&mut out, resource)?;
            }
            out.raw("</details>")?;
        }
        out.raw("</li>")?;
    }
    out.raw("</ol></section>")?;
    if let Some(path) = path {
        out.raw("<section aria-labelledby=\"path-title\"><h2 id=\"path-title\">Bounded path selection</h2><p>This is one deterministic shortest structural path, not an admissibility decision or a conversion run.</p>")?;
        match path {
            graph::Path::Selected{chain_edges,required_edges,required_occurrences,prerequisites,closure_scope,unavailable,constraints,..}=>{
                out.raw("<h3>Shortest chain edges (in traversal order)</h3><p>")?;
                if chain_edges.is_empty(){out.raw("none (same source and target)")?;}for id in chain_edges {out.raw("<a href=\"index.html#")?;out.anchor("edge-",id)?;out.raw("\">")?;out.text(id)?;out.raw("</a> ")?;}
                out.raw("</p><h3>Unavailable prerequisite closure</h3><ul>")?;
                for missing in unavailable{out.raw("<li>")?;out.text(missing.occurrence)?;out.raw(": ")?;out.text(availability(missing.availability))?;out.raw("</li>")?;}out.raw("</ul>")?;
                if unavailable.is_empty(){out.raw("<p>No unavailable declared prerequisite was found; this is not evidence of undeclared-closure completeness.</p>")?;}
                out.raw("<h3>Capability constraint gaps</h3><ul>")?;
                for gap in constraints {out.raw("<li>")?;out.text(gap.transformation)?;out.raw(" / ")?;out.text(gap.constraint)?;out.raw(": ")?;out.text(availability(gap.availability))?;out.raw("</li>")?;}
                out.raw("</ul><p>Admission and independent qualification were not performed.</p>")?;
                out.raw("<h3>Declared conjunctive obligation inventory</h3><p>")?;
                out.raw(match closure_scope {
                    graph::ClosureScope::ArtifactAncestors=>"Artifact ancestor closure: every non-reference incoming edge and explicit prerequisite of the chain and its required occurrences is included, even off the shortest chain.",
                    graph::ClosureScope::PathObligations=>"Path obligations only: the chosen capability/domain/engine transitions and their explicit prerequisites. Unrelated incoming alternatives and reference cycles are not conjunctive requirements.",
                })?;
                out.raw(" This inventory is independent of the display filter and does not establish execution, admissibility, undeclared completeness or authority.</p><h4>Required occurrences</h4><ul>")?;
                for id in required_occurrences {
                    let node=validated.node(id).ok_or_else(||invalid("path required occurrence closure"))?;
                    out.raw("<li><a href=\"index.html#")?;out.anchor("node-",id)?;out.raw("\">")?;out.text(id)?;out.raw("</a>: ")?;out.text(availability(node.availability))?;out.raw("</li>")?;
                }
                out.raw("</ul><h4>Required edges (stable ID order; not execution order)</h4><ul>")?;
                for id in required_edges {
                    crate::check(cancel)?;let edge=validated.edge(id).ok_or_else(||invalid("path required edge closure"))?;
                    out.raw("<li><a href=\"index.html#")?;out.anchor("edge-",id)?;out.raw("\">")?;out.text(id)?;out.raw("</a>: ")?;
                    out.text(&edge.from)?;out.raw(" (port ")?;out.text(&edge.from_port)?;out.raw(") → ")?;out.text(&edge.to)?;out.raw(" (port ")?;out.text(&edge.to_port)?;
                    out.raw("); ")?;out.text(relation(edge.relation))?;out.raw("; transformation occurrence ")?;out.text(&edge.transformation.id)?;out.raw("</li>")?;
                }
                out.raw("</ul><h4>Additional explicit prerequisite relations</h4><ul>")?;
                for prerequisite in prerequisites {
                    out.raw("<li>")?;out.text(prerequisite.occurrence)?;out.raw(" → ")?;out.text(prerequisite.target)?;out.raw(" via edge ")?;out.text(prerequisite.edge)?;out.raw("</li>")?;
                }
                out.raw("</ul>")?;
            },
            graph::Path::Unreachable=>out.raw("<p>No directed derivation/dependency path exists in the declared graph. Reference edges are not conversion paths.</p>")?,
            graph::Path::HopBound=>out.raw("<p>The selected hop bound stopped path discovery. No unreachable or complete-path claim is made.</p>")?,
        }
        out.raw("</section>")?;
    }
    out.raw("<footer><nav aria-label=\"Exact graph artifacts\"><a href=\"graph-data.json\">Exact source graph JSON</a><a href=\"regen-graph.json\">Projection and payload receipts</a></nav><p>Generated graph projection; no source spans inferred. Filters do not change the source graph. Identical content digests do not merge occurrences. Native links and disclosures work offline without JavaScript; print includes every disclosure.</p></footer></main><script>")?;
    out.raw(include_str!("graph/reader.js"))?;
    out.raw("</script></body></html>")?;
    Ok(out)
}
fn dimension(value: graph::Dimension) -> &'static str {
    match value {
        graph::Dimension::Coverage => "coverage",
        graph::Dimension::RoundTripBytes => "round-trip bytes",
        graph::Dimension::RoundTripSyntax => "round-trip syntax",
        graph::Dimension::RoundTripValues => "round-trip values",
        graph::Dimension::RoundTripDomain => "round-trip domain",
    }
}
fn finding(value: graph::Finding) -> &'static str {
    match value {
        graph::Finding::Supported => "supported",
        graph::Finding::Failed => "failed",
        graph::Finding::Unknown => "unknown",
        graph::Finding::Unsupported => "unsupported",
    }
}
fn relation(value: graph::Relation) -> &'static str {
    match value {
        graph::Relation::Derivation => "derivation",
        graph::Relation::Configuration => "configuration dependency",
        graph::Relation::Template => "template dependency",
        graph::Relation::Model => "model dependency",
        graph::Relation::Policy => "policy dependency",
        graph::Relation::Reference => "reference (not a prerequisite or execution)",
    }
}
fn graph_height(rows: usize) -> usize {
    rows.saturating_mul(76).saturating_add(44).max(120)
}
fn svg(
    validated: &Validated<'_>,
    projection: &Projection<'_>,
    mut out: Text,
    cancel: &dyn Cancellation,
) -> Result<Text> {
    let shown: BTreeSet<_> = projection.edges.iter().copied().collect();
    let mut transforms = BTreeMap::new();
    for edge in &validated.source().edges {
        crate::check(cancel)?;
        if shown.contains(edge.id.as_str()) && edge.relation != graph::Relation::Reference {
            transforms
                .entry(edge.transformation.id.as_str())
                .or_insert((edge.id.as_str(), &edge.transformation, 0usize));
        }
    }
    for (index, (_, _, y)) in transforms.values_mut().enumerate() {
        *y = (projection.nodes.len() + index) * 76 + 40;
    }
    let height = graph_height(projection.nodes.len() + transforms.len());
    out.raw("<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-labelledby=\"svg-title svg-desc\" viewBox=\"0 0 704 ")?;
    out.number(height)?;
    out.raw("\"><title id=\"svg-title\">")?;
    out.text(&validated.source().title)?;
    out.raw("</title><desc id=\"svg-desc\">Exact occurrence diagram. Inputs and prerequisites point to separately identified transformation rectangles; transformations point to outputs. Reference lines do not imply prerequisites. Read the HTML graph ledger for ports, hidden counts, losses, constraints and evidence. Boundary rectangles are dashed.</desc><defs><marker id=\"arrow\" markerWidth=\"8\" markerHeight=\"8\" refX=\"7\" refY=\"4\" orient=\"auto\"><path d=\"M0 0 L8 4 L0 8 Z\" fill=\"#375b70\"/></marker></defs>")?;
    let positions: BTreeMap<_, _> = projection
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id, i * 76 + 40))
        .collect();
    let lanes = (transforms.len()
        + validated
            .source()
            .edges
            .iter()
            .filter(|edge| {
                shown.contains(edge.id.as_str()) && edge.relation == graph::Relation::Reference
            })
            .count())
    .max(1);
    let mut reference_lane = transforms.len();
    for edge in &validated.source().edges {
        crate::check(cancel)?;
        if !shown.contains(edge.id.as_str()) {
            continue;
        }
        let target = *positions
            .get(edge.to.as_str())
            .ok_or_else(|| invalid("diagram target closure"))?;
        let transform = if edge.relation == graph::Relation::Reference {
            target
        } else {
            transforms[edge.transformation.id.as_str()].2
        };
        let lane = if edge.relation == graph::Relation::Reference {
            let lane = reference_lane;
            reference_lane += 1;
            lane
        } else {
            (transform - 40) / 76 - projection.nodes.len()
        };
        let left_track = 32 + lane.saturating_mul(96) / lanes;
        let right_track = 672 - lane.saturating_mul(48) / lanes;
        for from in
            std::iter::once(edge.from.as_str()).chain(edge.prerequisites.iter().map(String::as_str))
        {
            let source = *positions
                .get(from)
                .ok_or_else(|| invalid("diagram source closure"))?;
            out.raw("<path fill=\"none\" stroke=\"#375b70\" stroke-width=\"2\" marker-end=\"url(#arrow)\" d=\"M160 ")?;
            out.number(source)?;
            out.raw(" H")?;
            out.number(left_track)?;
            out.raw(" V")?;
            out.number(transform)?;
            out.raw(" H154\"><title>")?;
            out.text(from)?;
            out.raw(" → ")?;
            out.text(if edge.relation == graph::Relation::Reference {
                &edge.to
            } else {
                &edge.transformation.id
            })?;
            out.raw("; ")?;
            out.text(relation(edge.relation))?;
            out.raw("; edge ")?;
            out.text(&edge.id)?;
            out.raw("</title></path>")?;
        }
        if edge.relation != graph::Relation::Reference {
            out.raw("<path fill=\"none\" stroke=\"#375b70\" stroke-width=\"2\" marker-end=\"url(#arrow)\" d=\"M624 ")?;
            out.number(transform)?;
            out.raw(" H")?;
            out.number(right_track)?;
            out.raw(" V")?;
            out.number(target)?;
            out.raw(" H630\"><title>")?;
            out.text(&edge.transformation.id)?;
            out.raw(" → ")?;
            out.text(&edge.to)?;
            out.raw("</title></path>")?;
        }
    }
    for projected in &projection.nodes {
        crate::check(cancel)?;
        let node = validated
            .node(projected.id)
            .ok_or_else(|| invalid("diagram node closure"))?;
        let y = positions[projected.id];
        out.raw("<a href=\"index.html#")?;
        out.anchor("node-", projected.id)?;
        out.raw("\"><rect x=\"160\" y=\"")?;
        out.number(y - 24)?;
        out.raw("\" width=\"464\" height=\"48\" rx=\"4\" fill=\"#f4f6f7\" stroke=\"#375b70\"")?;
        if projected.boundary {
            out.raw(" stroke-dasharray=\"6 4\"")?;
        }
        out.raw("/><text x=\"174\" y=\"")?;
        out.number(y + 5)?;
        out.raw("\" fill=\"#172b36\" font-family=\"sans-serif\" font-size=\"16\">")?;
        // Bounded display label only. The full, untruncated exact label remains
        // in the title and ledger; SVG is not the only representation.
        out.text(&node.id[..node.id.len().min(36)])?;
        out.raw("</text><title>")?;
        out.text(&node.label)?;
        out.raw(", ")?;
        out.text(&node.id)?;
        out.raw(", ")?;
        out.text(availability(node.availability))?;
        if projected.boundary {
            out.raw(", boundary occurrence")?;
        }
        out.raw("</title></a>")?;
    }
    for (id, (edge, transformation, y)) in transforms {
        crate::check(cancel)?;
        out.raw("<a href=\"index.html#")?;
        out.anchor("edge-", edge)?;
        out.raw("\"><rect x=\"160\" y=\"")?;
        out.number(y - 24)?;
        out.raw("\" width=\"464\" height=\"48\" fill=\"#e4edf1\" stroke=\"#375b70\"/><text x=\"174\" y=\"")?;
        out.number(y + 5)?;
        out.raw(
            "\" fill=\"#172b36\" font-family=\"sans-serif\" font-size=\"16\">Transformation: ",
        )?;
        out.text(&id[..id.len().min(32)])?;
        out.raw("</text><title>Transformation occurrence ")?;
        out.text(id)?;
        out.raw("; operation ")?;
        out.text(transformation.operation.id())?;
        out.raw("</title></a>")?;
    }
    out.raw("</svg>")?;
    Ok(out)
}
const STYLE: &str = r#"
:root{color-scheme:light;font-family:system-ui,sans-serif;color:#172b36;background:#fff;font-size:16px;line-height:1.55}
*{box-sizing:border-box}body{margin:0}main{max-width:76rem;margin-inline:auto;padding:1.25rem}
header p{max-width:72ch;margin-block:.5rem}h1{font-size:1.75rem;line-height:1.2;margin-block:.5rem}
h2{font-size:1.4rem;margin-block:2rem .75rem}h3{font-size:1.2rem;margin-block:1.5rem .75rem}h4{font-size:1.05rem;margin-block:.5rem}h5,h6{font-size:1rem;margin-block:1rem .5rem}
h1,h2,h3,h4,h5,h6,p,li,dt,dd,summary{overflow-wrap:anywhere}
a{color:#075479;text-underline-offset:.2em}a:hover{color:#00334b}a:active{color:#762f22}
a:focus-visible,summary:focus-visible,[tabindex]:focus-visible{outline:3px solid #075479;outline-offset:4px}
nav{display:flex;gap:.25rem 1.25rem;flex-wrap:wrap;padding-block:.25rem;border-block:1px solid #b7c6ce}
nav a,.occurrences a,.edges a,section[aria-labelledby="path-title"] a{display:inline-block;min-block-size:2.75rem;padding-block:.5rem}
nav [aria-current]{font-weight:700;text-decoration-thickness:3px}.sections{border-block-start:0}
#overview-title{margin-block-start:1.25rem}#ledger>h3:first-of-type{margin-block-start:1rem}
.counts{font-variant-numeric:tabular-nums;max-width:72ch}.diagram{max-width:48rem}
.occurrences,.edges{padding-inline-start:1.5rem}.occurrences>li,.edges>li{padding-block:.75rem;border-block-end:1px solid #b7c6ce}
dl{display:grid;grid-template-columns:minmax(7rem,10rem) minmax(0,1fr);gap:.25rem 1rem}dt{font-weight:600}dd{margin:0;font-variant-numeric:tabular-nums}
details{padding-block:.25rem;border-block-start:1px solid #b7c6ce}summary{cursor:pointer;font-weight:600;min-block-size:2.75rem;padding-block:.5rem}summary:hover{color:#075479}summary:active{color:#762f22}
footer{margin-block-start:2rem;border-block-start:1px solid #b7c6ce}footer p{max-width:72ch}
.skip{position:absolute;inset-block-start:0;inset-inline-start:0;transform:translateY(-120%);padding:.5rem 1.25rem;background:#fff}.skip:focus{transform:translateY(0)}
::selection{background:#cbe6f3;color:#172b36}
.diagram-track{overflow:auto;overscroll-behavior-x:contain}.diagram-track svg{display:block;width:100%;min-width:528px;height:auto}
@media screen and (scripting: enabled){[data-ledger-figure]{display:flex;flex-direction:column;block-size:min(64svh,calc(var(--rows) / 704 * clamp(528px,100vw - 2rem,48rem) + 2px));border:1px solid #b7c6ce}[data-ledger-figure]>.diagram-track{flex:1;min-height:0}[data-ledger-figure]>section{overflow:auto;max-height:38%;padding:.5rem 1rem;border-block-start:1px solid #b7c6ce}[data-ledger-figure] button{min-height:44px;font:inherit;cursor:pointer}[data-ledger-figure] [aria-current] rect{stroke-width:4}}
@media(max-width:36rem){main{padding:1rem}dl{grid-template-columns:1fr}dd{margin-block-end:.5rem}}
@media print{nav,.skip,.diagram{display:none}main{max-width:none;padding:0}a{color:inherit}.occurrences a,.edges a,section[aria-labelledby="path-title"] a{min-block-size:0;padding:0}details>*{display:block!important}details::details-content{display:block!important;content-visibility:visible!important;height:auto!important;max-height:none!important;overflow:visible!important}summary{list-style:none;min-block-size:0;padding:0}h2,h3,h4,h5,h6{break-after:avoid}li,dl{break-inside:auto}body{font-size:10pt}}
"#;
