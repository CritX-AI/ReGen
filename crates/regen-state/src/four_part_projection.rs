// SPDX-License-Identifier: Apache-2.0
//! Supplied, source-bound Tera projection. No artwork, I/O, ambient environment,
//! browser model or SVG interpreter lives here. Admission rejects; it never repairs.
use crate::{contracts::ResourceSet, four_part::*, wire};
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, Cancellation, Error, Result, contracts::Limits,
};
use regen_render::{
    encode::{self, Conversion},
    html,
    template::{self, Observation},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};

pub const TEMPLATE_POLICY: &[u8] =
    br#"{"context":"plain_text","trusted_safe":false,"environment":{},"attributes":"deny"}"#;
pub const SVG_POLICY: &[u8] = br#"{"format":"regen.four-part-svg-static/1","namespace":"http://www.w3.org/2000/svg","active_content":"reject","references":"local-prefix-exact","xml_qualification":"independent-required"}"#;
pub const CSS_POLICY: &[u8] = br#"{"format":"regen.four-part-css/1","grammar":"one-identity-rule-four-physical-rules","active_content":"reject","coverage":"display-record-only"}"#;

fn invalid() -> Error {
    Error::invalid(
        "four_part_projection",
        "supplied projection resource, map, policy or emitted static product is invalid",
    )
}
fn check(cancel: &dyn Cancellation) -> Result<()> {
    if cancel.is_cancelled() {
        Err(Error::new(
            regen_core::contracts::Disposition::Cancelled,
            "cancelled",
            "four-part projection cancelled",
        ))
    } else {
        Ok(())
    }
}
fn json<T: Serialize + ?Sized>(value: &T, maximum: u64) -> Result<Vec<u8>> {
    let mut out = regen_core::BoundedBytes::new(maximum);
    serde_json::to_writer(&mut out, value)
        .map_err(|_| Error::limit("four-part JSON/report capacity"))?;
    Ok(out.into_bytes())
}
fn text(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| invalid())
}
fn encoded(
    value: &str,
    context: encode::Context,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<String> {
    text(encode::encode(
        &json(value, MAX_RESOURCE)?,
        context,
        Conversion::StringOnly,
        false,
        limits,
        cancel,
    )?)
}
fn opacity(n: u16) -> String {
    if n == 1000 {
        "1".into()
    } else if n == 0 {
        "0".into()
    } else {
        format!("0.{n:03}")
    }
}
fn profile(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes))
}
fn resource_artifact(
    binding: &ResourceBinding,
    resources: &ResourceSet<'_>,
) -> Result<ArtifactStorage> {
    let resource = resources
        .resources
        .iter()
        .find(|r| r.logical_id.0 == binding.logical_id)
        .ok_or_else(invalid)?;
    ArtifactStorage::from_view(resource.artifact)
}
fn binding_artifact(
    binding: &BindingStorage,
    resources: &ResourceSet<'_>,
) -> Result<ArtifactStorage> {
    let resource = resources
        .resources
        .iter()
        .find(|r| r.artifact.id.0 == binding.id() && r.artifact.sha256.0 == binding.digest())
        .ok_or_else(invalid)?;
    ArtifactStorage::from_view(resource.artifact)
}

/// The source adapter is a literal-span map, not executable geometry or a parser.
/// Non-copy transformations explicitly retain enclosing/unknown source intervals.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceMap {
    format: String,
    sources: Vec<ArtifactStorage>,
    spans: Vec<OriginSpan>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OriginSpan {
    template: String,
    template_start: u64,
    template_end: u64,
    source: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    source_start: Option<u64>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    source_end: Option<u64>,
    relation: String,
}
struct Inputs {
    specimen: Specimen,
    recipe: ProjectionRecipe,
    svg: Vec<u8>,
    css: Vec<u8>,
    map: SourceMap,
}
fn inputs(
    state: &State,
    resources: &ResourceSet<'_>,
    reader: &dyn ArtifactReader,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Inputs> {
    let (specimen, recipe) = load_resources(state, resources, reader, limits, cancel)?;
    state.validate(&specimen, &recipe)?;
    for (binding, expected) in [
        (&recipe.template_policy, TEMPLATE_POLICY),
        (&recipe.svg_policy, SVG_POLICY),
        (&recipe.css_policy, CSS_POLICY),
    ] {
        if read_resource(binding, resources, reader, limits, cancel)? != expected {
            return Err(invalid());
        }
    }
    let svg = read_resource(&recipe.svg_template, resources, reader, limits, cancel)?;
    let css = read_resource(&recipe.css_template, resources, reader, limits, cancel)?;
    let map_bytes = read_resource(&recipe.source_map, resources, reader, limits, cancel)?;
    let map: SourceMap = wire::decode_limited(&map_bytes, limits)?;
    if map.format != "regen.four-part-source-map/1"
        || map.spans.len() as u64 > limits.units
        || map.sources.len() > 32
    {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut original_bytes = BTreeMap::new();
    for source in &map.sources {
        if !ids.insert(source.id()) {
            return Err(invalid());
        }
        let actual = resources
            .resources
            .iter()
            .find(|r| r.artifact.id.0 == source.id())
            .ok_or_else(invalid)?;
        if !source.matches(actual.artifact) {
            return Err(invalid());
        }
        let bytes = source.with_view(|a| {
            crate::read_exact(
                a,
                reader,
                MAX_TOTAL.min(limits.input_resource_bytes),
                cancel,
            )
        })?;
        original_bytes.insert(source.id(), bytes);
    }
    for span in &map.spans {
        let template = if span.template == recipe.svg_template.logical_id {
            &svg
        } else if span.template == recipe.css_template.logical_id {
            &css
        } else {
            return Err(invalid());
        };
        let source = map
            .sources
            .iter()
            .find(|s| s.id() == span.source)
            .ok_or_else(invalid)?;
        if span.template_start > span.template_end
            || span.template_end > template.len() as u64
            || !matches!(
                span.relation.as_str(),
                "copy" | "derived" | "generated" | "normalization" | "discard"
            )
        {
            return Err(invalid());
        }
        match (span.source_start, span.source_end) {
            (Some(start), Some(end)) if start <= end && end <= source.len() => {
                if span.relation == "copy" {
                    let original = original_bytes.get(source.id()).ok_or_else(invalid)?;
                    if template[span.template_start as usize..span.template_end as usize]
                        != original[start as usize..end as usize]
                    {
                        return Err(invalid());
                    }
                }
            }
            (None, None) if span.relation != "copy" => (),
            _ => return Err(invalid()),
        }
    }
    Ok(Inputs {
        specimen,
        recipe,
        svg,
        css,
        map,
    })
}
#[derive(Serialize)]
struct PartTokens {
    id: String,
    role: String,
    color: String,
    surface: String,
    detail: String,
    signal: String,
    surface_opacity: String,
    detail_opacity: String,
    signal_opacity: String,
}
#[derive(Serialize)]
struct Tokens {
    export: bool,
    title: String,
    namespace: String,
    prefix: String,
    view: String,
    revision: u64,
    state_sha256: String,
    model_sha256: String,
    specimen_sha256: String,
    recipe_sha256: String,
    roles: [ExportRole; 4],
    parts: [PartTokens; 4],
    silver: [String; 4],
    css_state: String,
    css_model: String,
    css_specimen: String,
    css_recipe: String,
}
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: projection helper; the arguments are the independent inputs of one view's tokens"
)]
fn tokens(
    state: &State,
    identity: &wire::Identity,
    document: &wire::Document,
    input: &Inputs,
    view: View,
    export: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Tokens> {
    let colors = palette_colors(&state.palette);
    let recipe = &input.recipe;
    let instance = recipe
        .views
        .iter()
        .find(|v| v.view == view)
        .ok_or_else(invalid)?;
    let prefix = format!("{}-{}", recipe.svg_namespace, instance.instance_id);
    let roles = std::array::from_fn(|i| ExportRole {
        id: input.specimen.roles[i].id.clone(),
        color: color_hex(&colors[i]),
    });
    let parts = std::array::from_fn(|i| {
        let role = state.mapping[i] as usize;
        let color = roles[role].color.clone();
        let attention = match view {
            View::Role0 => Some(0),
            View::Role1 => Some(1),
            View::Role2 => Some(2),
            View::Role3 => Some(3),
            _ => None,
        };
        let surface = match view {
            View::Silver => format!("url(#{prefix}-metal)"),
            View::Mono => recipe.material.mono_ink.clone(),
            _ if attention.is_some_and(|r| r != role) => recipe.material.silver[3].clone(),
            _ => color.clone(),
        };
        let detail = if view == View::All || attention == Some(role) {
            color.clone()
        } else {
            recipe.material.detail.clone()
        };
        PartTokens {
            id: input.specimen.parts[i].id.clone(),
            role: roles[role].id.clone(),
            color,
            surface,
            detail,
            signal: recipe.material.signal.clone(),
            surface_opacity: opacity(recipe.material.surface_opacity),
            detail_opacity: opacity(if view == View::Mono {
                0
            } else if attention.is_some() {
                100
            } else {
                recipe.material.detail_opacity
            }),
            signal_opacity: opacity(if view == View::Mono {
                0
            } else {
                recipe.material.signal_opacity
            }),
        }
    });
    let state_sha256 = if export {
        document.artifact.digest().to_owned()
    } else {
        String::new()
    };
    let model_sha256 = regen_core::sha256(&json(identity, MAX_RESOURCE)?);
    Ok(Tokens {
        export,
        title: encoded(
            if export {
                &state.title
            } else {
                &input.specimen.id
            },
            encode::Context::HtmlText,
            limits,
            cancel,
        )?,
        namespace: recipe.svg_namespace.clone(),
        prefix,
        view: view.as_str().into(),
        revision: if export { state.revision } else { 0 },
        css_state: encoded(&state_sha256, encode::Context::CssString, limits, cancel)?,
        css_model: encoded(&model_sha256, encode::Context::CssString, limits, cancel)?,
        css_specimen: encoded(
            state.specimen.digest(),
            encode::Context::CssString,
            limits,
            cancel,
        )?,
        css_recipe: encoded(
            state.recipe.digest(),
            encode::Context::CssString,
            limits,
            cancel,
        )?,
        state_sha256,
        model_sha256,
        specimen_sha256: state.specimen.digest().into(),
        recipe_sha256: state.recipe.digest().into(),
        roles,
        parts,
        silver: recipe.material.silver.clone(),
    })
}
/// Count serialized retention without allocating another copy of the projection.
struct Count {
    bytes: u64,
    maximum: u64,
}
impl Write for Count {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= self.maximum)
            .ok_or_else(|| std::io::Error::other("projection capacity"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[derive(Default)]
struct Maps {
    sources: Vec<ArtifactStorage>,
    source_index: BTreeMap<String, u16>,
    entries: Vec<ProjectionMap>,
}
struct Budget {
    retained: u64,
    maximum: u64,
    report: u64,
    report_maximum: u64,
    units: u64,
    unit_maximum: u64,
}
impl Budget {
    fn new(limits: &Limits) -> Self {
        Self {
            retained: 0,
            maximum: MAX_TOTAL
                .min(limits.output_bytes)
                .min(limits.memory_bytes / 4),
            report: 0,
            report_maximum: MAX_TOTAL.min(limits.report_bytes),
            units: 0,
            unit_maximum: limits.units,
        }
    }
    fn charge(&mut self, bytes: u64, report: bool) -> Result<()> {
        self.retained = self
            .retained
            .checked_add(bytes)
            .filter(|n| *n <= self.maximum)
            .ok_or_else(|| Error::limit("four-part aggregate projection capacity"))?;
        if report {
            self.report = self
                .report
                .checked_add(bytes)
                .filter(|n| *n <= self.report_maximum)
                .ok_or_else(|| Error::limit("four-part provenance capacity"))?;
        }
        Ok(())
    }
    fn map(
        &mut self,
        maps: &mut Maps,
        product: &str,
        output: (u64, u64),
        source: &ArtifactStorage,
        origin: (Option<u64>, Option<u64>),
        relation: &str,
    ) -> Result<()> {
        let source_index = if let Some(index) = maps.source_index.get(source.id()) {
            if !source.with_view(|a| maps.sources[usize::from(*index)].matches(a)) {
                return Err(invalid());
            }
            *index
        } else {
            // At most the admitted 32 resources and the authored state document.
            if maps.sources.len() >= 33 {
                return Err(Error::limit("four-part map source population"));
            }
            self.units = self
                .units
                .checked_add(1)
                .filter(|n| *n <= self.unit_maximum)
                .ok_or_else(|| Error::limit("four-part map units"))?;
            let mut count = Count {
                bytes: 0,
                maximum: self.maximum.saturating_sub(self.retained),
            };
            serde_json::to_writer(&mut count, source)
                .map_err(|_| Error::limit("four-part map source serialization"))?;
            self.charge(count.bytes + 1, true)?;
            let index = maps.sources.len() as u16;
            maps.sources
                .try_reserve(1)
                .map_err(|_| Error::limit("four-part map source allocation"))?;
            maps.sources.push(source.clone());
            maps.source_index.insert(source.id().into(), index);
            index
        };
        self.units = self
            .units
            .checked_add(1)
            .filter(|n| *n <= self.unit_maximum)
            .ok_or_else(|| Error::limit("four-part map units"))?;
        let map = ProjectionMap {
            product: product.into(),
            output_start: output.0,
            output_end: output.1,
            source: source_index,
            source_start: origin.0,
            source_end: origin.1,
            relation: relation.into(),
        };
        let mut count = Count {
            bytes: 0,
            maximum: self.maximum.saturating_sub(self.retained),
        };
        serde_json::to_writer(&mut count, &map)
            .map_err(|_| Error::limit("four-part map serialization"))?;
        self.charge(count.bytes + 1, true)?;
        maps.entries
            .try_reserve(1)
            .map_err(|_| Error::limit("four-part map allocation"))?;
        maps.entries.push(map);
        Ok(())
    }
}
type JsonRanges = BTreeMap<String, std::ops::Range<usize>>;
struct Origins {
    authored: JsonRanges,
    specimen: JsonRanges,
    recipe: JsonRanges,
}
fn json_ranges(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<JsonRanges> {
    use regen_formats::json::{Document, Kind, Node};
    fn collect(node: &Node<'_>, path: String, ranges: &mut JsonRanges) {
        ranges.insert(path.clone(), node.span.clone());
        match &node.kind {
            Kind::Object(members) => {
                for member in members {
                    collect(&member.value, format!("{path}/{}", member.key), ranges);
                }
            }
            Kind::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    collect(item, format!("{path}/{i}"), ranges);
                }
            }
            _ => (),
        }
    }
    let document = Document::parse_with_cancel(bytes, limits, cancel)?;
    let mut ranges = BTreeMap::new();
    collect(document.root(), String::new(), &mut ranges);
    Ok(ranges)
}
fn authored_range<'a>(pointer: &str, ranges: &'a JsonRanges) -> Option<&'a std::ops::Range<usize>> {
    if matches!(pointer, "/state_sha256" | "/css_state") {
        return ranges.get("");
    }
    if pointer.starts_with("/parts/") && pointer.ends_with("/role") {
        let index = pointer.split('/').nth(2)?;
        return ranges.get(&format!("/mapping/{index}"));
    }
    if pointer.ends_with("/color") || pointer.ends_with("/surface") || pointer.ends_with("/detail")
    {
        return ranges.get("/palette");
    }
    ranges.get(pointer)
}
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: projection helper sharing render's inputs; a context struct would only rename them"
)]
fn map_render(
    product: &str,
    view: &str,
    rendered: &template::Rendered,
    template: &ResourceBinding,
    input: &Inputs,
    state: &State,
    document: &wire::Document,
    ranges: &Origins,
    resources: &ResourceSet<'_>,
    maps: &mut Maps,
    budget: &mut Budget,
) -> Result<()> {
    let artifact = resource_artifact(template, resources)?;
    let specimen = binding_artifact(&state.specimen, resources)?;
    let recipe = binding_artifact(&state.recipe, resources)?;
    // Exact template SourceSpans remain in the native trace. The enclosing edge
    // and every derived/copy row share one exact source identity table.
    budget.map(
        maps,
        product,
        (0, rendered.bytes.len() as u64),
        &artifact,
        (None, None),
        "generated",
    )?;
    for source in [&document.artifact, &specimen, &recipe] {
        budget.map(
            maps,
            product,
            (0, rendered.bytes.len() as u64),
            source,
            (None, None),
            "derived",
        )?;
    }
    for event in &rendered.observations {
        let Observation::Emit {
            start,
            end,
            occurrences,
            contributor_events,
        } = event
        else {
            continue;
        };
        if start == end {
            continue;
        }
        if let Some(Observation::Enter { span, kind, .. }) = occurrences
            .last()
            .and_then(|i| rendered.observations.get(*i))
        {
            let copied = *kind == "text" && span.end - span.start == end - start;
            for origin in input.map.spans.iter().filter(|o| {
                o.template == template.logical_id
                    && o.template_start < span.end as u64
                    && o.template_end > span.start as u64
            }) {
                let source = input
                    .map
                    .sources
                    .iter()
                    .find(|s| s.id() == origin.source)
                    .ok_or_else(invalid)?;
                let exact = copied && origin.relation == "copy";
                let lo = origin.template_start.max(span.start as u64);
                let hi = origin.template_end.min(span.end as u64);
                let (out_lo, out_hi, src_lo, src_hi) = if exact {
                    let base = origin.source_start.ok_or_else(invalid)?;
                    (
                        *start as u64 + lo - span.start as u64,
                        *start as u64 + hi - span.start as u64,
                        Some(base + lo - origin.template_start),
                        Some(base + hi - origin.template_start),
                    )
                } else {
                    (*start as u64, *end as u64, None, None)
                };
                budget.map(
                    maps,
                    product,
                    (out_lo, out_hi),
                    source,
                    (src_lo, src_hi),
                    if exact {
                        "copy"
                    } else if origin.relation == "copy" {
                        "derived"
                    } else {
                        &origin.relation
                    },
                )?;
            }
        }
        for contributor in contributor_events {
            let Some(Observation::Lookup { direct, .. }) = rendered.observations.get(*contributor)
            else {
                continue;
            };
            let Some(pointer) = direct.as_ref().and_then(|d| d.pointer.as_deref()) else {
                continue;
            };
            let part = pointer
                .strip_prefix("/parts/")
                .and_then(|tail| tail.split('/').next())
                .and_then(|index| index.parse::<usize>().ok())
                .filter(|i| *i < 4);
            let active = part.is_some_and(|i| {
                view == "all"
                    || view
                        .strip_prefix("role-")
                        .and_then(|n| n.parse::<u8>().ok())
                        == Some(state.mapping[i])
            });
            let palette_paint =
                active && (pointer.ends_with("/surface") || pointer.ends_with("/detail"));
            let source = if matches!(
                pointer,
                "/title" | "/revision" | "/state_sha256" | "/css_state"
            ) || pointer.ends_with("/color")
                || pointer.starts_with("/parts/") && pointer.ends_with("/role")
                || palette_paint
            {
                &document.artifact
            } else if matches!(
                pointer,
                "/specimen_sha256" | "/css_specimen" | "/parts" | "/roles"
            ) || (pointer.starts_with("/parts/") || pointer.starts_with("/roles/"))
                && pointer.ends_with("/id")
            {
                &specimen
            } else if matches!(pointer, "/model_sha256" | "/css_model" | "/export") {
                continue;
            } else {
                &recipe
            };
            // Direct/enclosing authored intervals come from the native JSON tree,
            // not reserialization offsets. Other origins remain explicitly unknown.
            let range = if source.id() == document.artifact.id() {
                authored_range(pointer, &ranges.authored)
            } else if source.id() == specimen.id() {
                ranges
                    .specimen
                    .get(pointer)
                    .or_else(|| ranges.specimen.get(""))
            } else if let Some(index) = pointer.strip_prefix("/silver/") {
                ranges.recipe.get(&format!("/material/silver/{index}"))
            } else if matches!(pointer, "/namespace" | "/css_namespace") {
                ranges.recipe.get("/svg_namespace")
            } else {
                ranges.recipe.get("")
            };
            budget.map(
                maps,
                product,
                (*start as u64, *end as u64),
                source,
                (range.map(|r| r.start as u64), range.map(|r| r.end as u64)),
                "derived",
            )?;
            if let Some(part) = part.filter(|_| pointer.ends_with("/role"))
                && let Some(range) = ranges
                    .specimen
                    .get(&format!("/roles/{}/id", state.mapping[part]))
            {
                budget.map(
                    maps,
                    product,
                    (*start as u64, *end as u64),
                    &specimen,
                    (Some(range.start as u64), Some(range.end as u64)),
                    "derived",
                )?;
            }
        }
    }
    Ok(())
}
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: projection helper; the arguments are the independent inputs and ledgers of one render"
)]
fn render(
    name: &str,
    template_ref: &ResourceBinding,
    template_bytes: &[u8],
    context: &Tokens,
    input: &Inputs,
    state: &State,
    document: &wire::Document,
    ranges: &Origins,
    resources: &ResourceSet<'_>,
    maps: &mut Maps,
    traces: &mut Vec<ProjectionTrace>,
    budget: &mut Budget,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<String> {
    check(cancel)?;
    let context_bytes = json(context, MAX_RESOURCE.min(limits.control_bytes))?;
    let policy: template::Policy = wire::decode(TEMPLATE_POLICY)?;
    let mut selected = *limits;
    selected.output_bytes = selected.output_bytes.min(MAX_RESOURCE);
    selected.report_bytes = selected
        .report_bytes
        .min(budget.report_maximum.saturating_sub(budget.report));
    let rendered = template::render(
        &[template::Resource {
            name: &template_ref.logical_id,
            artifact: template_ref.binding.id(),
            bytes: template_bytes,
        }],
        &template_ref.logical_id,
        template::ContextInput {
            bytes: &context_bytes,
            artifact: "four-part-render-context",
        },
        &policy,
        Some(template::Resource {
            name: &input.recipe.template_policy.logical_id,
            artifact: input.recipe.template_policy.binding.id(),
            bytes: TEMPLATE_POLICY,
        }),
        &selected,
        cancel,
    )?;
    budget.charge(rendered.bytes.len() as u64, false)?;
    map_render(
        name,
        &context.view,
        &rendered,
        template_ref,
        input,
        state,
        document,
        ranges,
        resources,
        maps,
        budget,
    )?;
    let observations = json(
        &rendered.observations,
        selected
            .report_bytes
            .min(budget.report_maximum.saturating_sub(budget.report)),
    )?;
    let trace = ProjectionTrace {
        product: name.into(),
        context: text(context_bytes)?,
        observations: text(observations)?,
    };
    let mut count = Count {
        bytes: 0,
        maximum: budget.report_maximum.saturating_sub(budget.report),
    };
    serde_json::to_writer(&mut count, &trace)
        .map_err(|_| Error::limit("four-part trace serialization"))?;
    budget.charge(count.bytes + 1, true)?;
    traces.push(trace);
    text(rendered.bytes)
}

/// Native HTML observation is an admission boundary, not an XML correctness claim.
/// Main separately exercises the independent XML extractor and real browser.
pub fn admit_svg(
    bytes: &[u8],
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    check(cancel)?;
    let source = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    if !source.starts_with("<svg ")
        || !source.trim_end().ends_with("</svg>")
        || source.contains("<!")
        || source.contains("<?")
        || source.contains('\0')
    {
        return Err(invalid());
    }
    let document = html::parse(
        bytes,
        "four-part-static-svg",
        &html::ParsePolicy::document_recovery(),
        limits,
        cancel,
    )?;
    if document.attributes.iter().any(|a| a.duplicate) {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut references = Vec::new();
    let mut roots = 0;
    fn walk(
        node: &html::DomNode,
        inside: bool,
        prefix: &str,
        ids: &mut BTreeSet<String>,
        refs: &mut Vec<String>,
        roots: &mut u64,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        check(cancel)?;
        let mut svg = inside;
        match &node.value {
            html::NodeValue::Document => (),
            html::NodeValue::Text { text } if text.trim().is_empty() || inside => (),
            html::NodeValue::Element {
                namespace,
                local,
                attributes,
            } => {
                if namespace == "http://www.w3.org/1999/xhtml"
                    && !inside
                    && matches!(local.as_str(), "html" | "head" | "body")
                    && attributes.is_empty()
                {
                } else {
                    if namespace != "http://www.w3.org/2000/svg"
                        || !matches!(
                            local.as_str(),
                            "svg"
                                | "defs"
                                | "linearGradient"
                                | "stop"
                                | "mask"
                                | "rect"
                                | "path"
                                | "g"
                                | "title"
                        )
                    {
                        return Err(invalid());
                    }
                    if local == "svg" {
                        if inside {
                            return Err(invalid());
                        }
                        *roots += 1;
                    } else if !inside {
                        return Err(invalid());
                    }
                    svg = true;
                    for (ns, key, value) in attributes {
                        if (!ns.is_empty()
                            && !(key == "xmlns" && ns == "http://www.w3.org/2000/xmlns/"))
                            || !matches!(
                                key.as_str(),
                                "xmlns"
                                    | "viewBox"
                                    | "width"
                                    | "height"
                                    | "id"
                                    | "class"
                                    | "role"
                                    | "aria-label"
                                    | "data-view"
                                    | "data-segment"
                                    | "data-role"
                                    | "data-revision"
                                    | "data-state-sha256"
                                    | "data-model-sha256"
                                    | "data-specimen-sha256"
                                    | "data-recipe-sha256"
                                    | "gradientUnits"
                                    | "x1"
                                    | "x2"
                                    | "y1"
                                    | "y2"
                                    | "offset"
                                    | "stop-color"
                                    | "stop-opacity"
                                    | "maskUnits"
                                    | "maskContentUnits"
                                    | "x"
                                    | "y"
                                    | "d"
                                    | "fill"
                                    | "stroke"
                                    | "stroke-width"
                                    | "stroke-linecap"
                                    | "opacity"
                                    | "mask"
                                    | "transform"
                                    | "pathLength"
                                    | "stroke-dasharray"
                                    | "stroke-dashoffset"
                            )
                            || value.chars().any(|c| c.is_control())
                        {
                            return Err(invalid());
                        }
                        if key == "id"
                            && (!value.starts_with(&format!("{prefix}-"))
                                || !value.bytes().all(|b| {
                                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
                                })
                                || value.len() > 192
                                || !ids.insert(value.clone()))
                        {
                            return Err(invalid());
                        }
                        if matches!(key.as_str(), "mask" | "stroke" | "fill") {
                            if let Some(id) = value
                                .strip_prefix("url(#")
                                .and_then(|s| s.strip_suffix(')'))
                            {
                                if !id.starts_with(&format!("{prefix}-"))
                                    || !id.bytes().all(|b| {
                                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
                                    })
                                {
                                    return Err(invalid());
                                }
                                refs.push(id.into());
                            } else if key == "mask" || !(value == "none" || color(value)) {
                                return Err(invalid());
                            }
                        }
                        if key == "stop-color" && !color(value) {
                            return Err(invalid());
                        }
                    }
                }
            }
            _ => return Err(invalid()),
        }
        if node.template.is_some() {
            return Err(invalid());
        }
        for child in &node.children {
            walk(child, svg, prefix, ids, refs, roots, cancel)?;
        }
        Ok(())
    }
    walk(
        document.tree(),
        false,
        prefix,
        &mut ids,
        &mut references,
        &mut roots,
        cancel,
    )?;
    if roots != 1 || references.iter().any(|r| !ids.contains(r)) {
        return Err(invalid());
    }
    Ok(())
}
fn color(value: &str) -> bool {
    value.starts_with('#')
        && matches!(value.len(), 4 | 7)
        && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
/// Closed CSS profile, not a general stylesheet language. Every selector and
/// declaration is consumed exactly once; arbitrary trailing CSS is rejected.
fn admit_css(source: &str, tokens: &Tokens) -> Result<()> {
    let mut rest = source.trim();
    let mut blocks = Vec::new();
    while !rest.is_empty() {
        let (selector, tail) = rest.split_once('{').ok_or_else(invalid)?;
        let (body, tail) = tail.split_once('}').ok_or_else(invalid)?;
        if selector.contains('}') || body.contains('{') {
            return Err(invalid());
        }
        let mut declarations = BTreeMap::new();
        for declaration in body.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (key, value) = declaration.split_once(':').ok_or_else(invalid)?;
            if declarations
                .insert(key.trim().to_owned(), value.trim().to_owned())
                .is_some()
            {
                return Err(invalid());
            }
        }
        blocks.push((selector.trim(), declarations));
        rest = tail.trim();
        if blocks.len() > 5 {
            return Err(invalid());
        }
    }
    if blocks.len() != 5 || blocks[0].0 != format!(".{}", tokens.namespace) {
        return Err(invalid());
    }
    let mut identity = BTreeMap::from([
        ("--regen-revision".into(), tokens.revision.to_string()),
        ("--regen-state-sha256".into(), tokens.css_state.clone()),
        ("--regen-model-sha256".into(), tokens.css_model.clone()),
        (
            "--regen-specimen-sha256".into(),
            tokens.css_specimen.clone(),
        ),
        ("--regen-recipe-sha256".into(), tokens.css_recipe.clone()),
    ]);
    for role in &tokens.roles {
        identity.insert(format!("--role-{}", role.id), role.color.clone());
    }
    if blocks[0].1 != identity {
        return Err(invalid());
    }
    for (block, part) in blocks[1..].iter().zip(&tokens.parts) {
        if block.0 != format!(".{} [data-segment=\"{}\"]", tokens.namespace, part.id)
            || block.1
                != BTreeMap::from([
                    ("--regen-role".into(), format!("\"{}\"", part.role)),
                    ("stroke".into(), part.color.clone()),
                ])
        {
            return Err(invalid());
        }
    }
    Ok(())
}

pub fn project(
    state: &State,
    identity: &wire::Identity,
    state_document: &wire::Document,
    resources: &ResourceSet<'_>,
    reader: &dyn ArtifactReader,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Projection> {
    let input = inputs(state, resources, reader, limits, cancel)?;
    identity.validate()?;
    state_document
        .artifact
        .with_view(regen_core::validate_artifact)?;
    if state_document.schema != identity.state_schema
        || state_document.artifact.profile() != &identity.state_schema
    {
        return Err(invalid());
    }
    let raw = state_document.artifact.with_view(|a| {
        crate::read_exact(
            a,
            reader,
            MAX_RESOURCE.min(limits.input_resource_bytes),
            cancel,
        )
    })?;
    if crate::four_part::decode::<State>(&raw, limits)? != *state {
        return Err(invalid());
    }
    let source_ranges = |binding: &BindingStorage| -> Result<JsonRanges> {
        let artifact = binding_artifact(binding, resources)?;
        let bytes = artifact.with_view(|a| {
            crate::read_exact(
                a,
                reader,
                MAX_RESOURCE.min(limits.input_resource_bytes),
                cancel,
            )
        })?;
        json_ranges(&bytes, limits, cancel)
    };
    let ranges = Origins {
        authored: json_ranges(&raw, limits, cancel)?,
        specimen: source_ranges(&state.specimen)?,
        recipe: source_ranges(&state.recipe)?,
    };
    let mut budget = Budget::new(limits);
    let mut maps = Maps::default();
    let mut traces = Vec::new();
    let context = tokens(
        state,
        identity,
        state_document,
        &input,
        View::All,
        true,
        limits,
        cancel,
    )?;
    let export = ExportRecord {
        format: "regen.four-part-export/1".into(),
        authored_revision: state.revision,
        state_sha256: state_document.artifact.digest().into(),
        model: identity.clone(),
        model_identity_sha256: context.model_sha256.clone(),
        specimen: state.specimen.clone(),
        recipe: state.recipe.clone(),
        title: state.title.clone(),
        parts: std::array::from_fn(|i| ExportPart {
            id: input.specimen.parts[i].id.clone(),
            role: input.specimen.roles[state.mapping[i] as usize].id.clone(),
        }),
        roles: context.roles.clone(),
        mapping: state.mapping,
        palette_recipe: state.palette.clone(),
        views: std::array::from_fn(|i| ExportView {
            view: input.recipe.views[i].view,
            prefix: format!(
                "{}-{}",
                input.recipe.svg_namespace, input.recipe.views[i].instance_id
            ),
        }),
    };
    let json_text = text(encode::encode(
        &json(&export, MAX_RESOURCE)?,
        encode::Context::JsonDocument,
        Conversion::ExactJson,
        false,
        limits,
        cancel,
    )?)?;
    budget.charge(json_text.len() as u64, false)?;
    let output_ranges = json_ranges(json_text.as_bytes(), limits, cancel)?;
    for (output, authored) in [
        ("/authored_revision", "/revision"),
        ("/title", "/title"),
        ("/mapping", "/mapping"),
        ("/palette_recipe", "/palette"),
        ("/specimen", "/specimen"),
        ("/recipe", "/recipe"),
    ] {
        let out = output_ranges.get(output).ok_or_else(invalid)?;
        let source = ranges.authored.get(authored).ok_or_else(invalid)?;
        budget.map(
            &mut maps,
            "json",
            (out.start as u64, out.end as u64),
            &state_document.artifact,
            (Some(source.start as u64), Some(source.end as u64)),
            "derived",
        )?;
    }
    let specimen_origin = binding_artifact(&state.specimen, resources)?;
    for (i, role) in state.mapping.iter().enumerate() {
        for (output, source) in [
            (format!("/parts/{i}/id"), format!("/parts/{i}/id")),
            (format!("/parts/{i}/role"), format!("/roles/{role}/id")),
            (format!("/roles/{i}/id"), format!("/roles/{i}/id")),
        ] {
            let out = output_ranges.get(&output).ok_or_else(invalid)?;
            let source = ranges.specimen.get(&source).ok_or_else(invalid)?;
            budget.map(
                &mut maps,
                "json",
                (out.start as u64, out.end as u64),
                &specimen_origin,
                (Some(source.start as u64), Some(source.end as u64)),
                "derived",
            )?;
        }
        for (output, source) in [
            (format!("/parts/{i}/role"), format!("/mapping/{i}")),
            (format!("/roles/{i}/color"), "/palette".into()),
        ] {
            let out = output_ranges.get(&output).ok_or_else(invalid)?;
            let source = ranges.authored.get(&source).ok_or_else(invalid)?;
            budget.map(
                &mut maps,
                "json",
                (out.start as u64, out.end as u64),
                &state_document.artifact,
                (Some(source.start as u64), Some(source.end as u64)),
                "derived",
            )?;
        }
    }
    let css = render(
        "css",
        &input.recipe.css_template,
        &input.css,
        &context,
        &input,
        state,
        state_document,
        &ranges,
        resources,
        &mut maps,
        &mut traces,
        &mut budget,
        limits,
        cancel,
    )?;
    admit_css(&css, &context)?;
    let mut products = Vec::with_capacity(9);
    products.push(ArtifactStorage::capture(
        "four-part-json",
        "export-json",
        "application/json",
        identity.projection_schema.clone(),
        json_text.as_bytes(),
    )?);
    products.push(ArtifactStorage::capture(
        "four-part-css",
        "export-css",
        "text/css",
        profile("regen.four-part-css", CSS_POLICY)?,
        css.as_bytes(),
    )?);
    let mut drawings = Vec::with_capacity(7);
    for instance in &input.recipe.views {
        let context = tokens(
            state,
            identity,
            state_document,
            &input,
            instance.view,
            true,
            limits,
            cancel,
        )?;
        let name = format!("svg-{}", instance.view.as_str());
        let svg = render(
            &name,
            &input.recipe.svg_template,
            &input.svg,
            &context,
            &input,
            state,
            state_document,
            &ranges,
            resources,
            &mut maps,
            &mut traces,
            &mut budget,
            limits,
            cancel,
        )?;
        admit_svg(svg.as_bytes(), &context.prefix, limits, cancel)?;
        products.push(ArtifactStorage::capture(
            &format!("four-part-{name}"),
            "export-svg",
            "image/svg+xml",
            profile("regen.four-part-svg-static", SVG_POLICY)?,
            svg.as_bytes(),
        )?);
        drawings.push(SvgProduct {
            view: instance.view,
            prefix: context.prefix,
            text: svg,
        });
    }
    for source in [
        &state_document.artifact,
        &binding_artifact(&state.specimen, resources)?,
        &binding_artifact(&state.recipe, resources)?,
    ] {
        budget.map(
            &mut maps,
            "json",
            (0, json_text.len() as u64),
            source,
            (None, None),
            "derived",
        )?;
    }
    let projection = Projection {
        format: "regen.four-part-projection/1".into(),
        controls: ProjectionControls {
            parts: input.specimen.parts,
            roles: input.specimen.roles,
            palettes: input.specimen.palettes,
            default_mapping: input.specimen.default_mapping,
        },
        export,
        json: json_text,
        css,
        svgs: drawings.try_into().map_err(|_| invalid())?,
        products,
        map_sources: maps.sources,
        maps: maps.entries,
        traces,
    };
    let mut report = Count {
        bytes: 0,
        maximum: budget.report_maximum,
    };
    serde_json::to_writer(
        &mut report,
        &(
            &projection.map_sources,
            &projection.maps,
            &projection.traces,
        ),
    )
    .map_err(|_| Error::limit("complete projection provenance capacity"))?;
    let mut count = Count {
        bytes: 0,
        maximum: MAX_TOTAL
            .min(limits.output_bytes)
            .min(limits.memory_bytes / 4),
    };
    serde_json::to_writer(&mut count, &projection)
        .map_err(|_| Error::limit("complete projection serialization capacity"))?;
    check(cancel)?;
    Ok(projection)
}

struct BasisReader<'a> {
    basis: &'a SnapshotBasis,
    reader: &'a dyn ArtifactReader,
}
impl ArtifactReader for BasisReader<'_> {
    fn read_at(
        &self,
        artifact: &regen_core::contracts::ArtifactRef<'_>,
        offset: u64,
        out: &mut [u8],
    ) -> std::result::Result<usize, regen_core::ReadError> {
        if artifact.id.0 != self.basis.state_document.artifact.id() {
            return self.reader.read_at(artifact, offset, out);
        }
        if !self.basis.state_document.artifact.matches(artifact) {
            return Err(regen_core::ReadError::ChangedBytes);
        }
        let bytes = self.basis.state_bytes.as_bytes();
        let offset = usize::try_from(offset).map_err(|_| regen_core::ReadError::OutOfBounds)?;
        if offset > bytes.len() {
            return Err(regen_core::ReadError::OutOfBounds);
        }
        let n = out.len().min(bytes.len() - offset);
        out[..n].copy_from_slice(&bytes[offset..offset + n]);
        Ok(n)
    }
}
pub fn render_snapshot(
    basis: &SnapshotBasis,
    resources: &ResourceSet<'_>,
    reader: &dyn ArtifactReader,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<SnapshotPayload> {
    let supplied = BasisReader { basis, reader };
    let reader: &dyn ArtifactReader = &supplied;
    if basis.state_document.artifact.len() != basis.state_bytes.len() as u64
        || basis.state_document.artifact.digest()
            != regen_core::sha256(basis.state_bytes.as_bytes())
        || crate::four_part::decode::<State>(basis.state_bytes.as_bytes(), limits)? != basis.state
    {
        return Err(invalid());
    }
    if basis.context == Context::Export {
        return Ok(SnapshotPayload::Export {
            projection: Box::new(project(
                &basis.state,
                &basis.model,
                &basis.state_document,
                resources,
                reader,
                limits,
                cancel,
            )?),
        });
    }
    let input = inputs(&basis.state, resources, reader, limits, cancel)?;
    let mut drawings = Vec::with_capacity(7);
    for instance in &input.recipe.views {
        let context = tokens(
            &basis.state,
            &basis.model,
            &basis.state_document,
            &input,
            instance.view,
            false,
            limits,
            cancel,
        )?;
        let context_bytes = json(&context, MAX_RESOURCE.min(limits.control_bytes))?;
        let policy: template::Policy = wire::decode(TEMPLATE_POLICY)?;
        let mut selected = *limits;
        selected.output_bytes = selected.output_bytes.min(MAX_RESOURCE);
        let rendered = template::render(
            &[template::Resource {
                name: &input.recipe.svg_template.logical_id,
                artifact: input.recipe.svg_template.binding.id(),
                bytes: &input.svg,
            }],
            &input.recipe.svg_template.logical_id,
            template::ContextInput {
                bytes: &context_bytes,
                artifact: "four-part-artwork-context",
            },
            &policy,
            Some(template::Resource {
                name: &input.recipe.template_policy.logical_id,
                artifact: input.recipe.template_policy.binding.id(),
                bytes: TEMPLATE_POLICY,
            }),
            &selected,
            cancel,
        )?;
        admit_svg(&rendered.bytes, &context.prefix, limits, cancel)?;
        drawings.push(SvgProduct {
            view: instance.view,
            prefix: context.prefix,
            text: text(rendered.bytes)?,
        });
    }
    let payload = SnapshotPayload::Artwork {
        svgs: Box::new(drawings.try_into().map_err(|_| invalid())?),
    };
    let mut count = Count {
        bytes: 0,
        maximum: MAX_TOTAL
            .min(limits.output_bytes)
            .min(limits.memory_bytes / 4),
    };
    serde_json::to_writer(&mut count, &payload)
        .map_err(|_| Error::limit("artwork snapshot capacity"))?;
    Ok(payload)
}
