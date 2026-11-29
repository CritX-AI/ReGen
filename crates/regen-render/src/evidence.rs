// SPDX-License-Identifier: Apache-2.0
//! Native observations are evidence, never an independent preservation verdict.
use crate::provider::{Declaration, read};
use regen_core::{Error, InvocationContext, Result, contracts::*};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const CONSUMPTION_SCHEMA: &[u8] = include_bytes!("../contracts/consumption.schema.json");
pub const RAW_SOURCE_ENCODING: &[u8] = include_bytes!("../contracts/raw-source-encoding.txt");
struct Budget<'a> {
    context: &'a InvocationContext<'a>,
    retained: u64,
}
impl Budget<'_> {
    fn retain(&mut self, value: &Value) -> Result<()> {
        let bytes = crate::json(value, self.context.invocation.limits.report_bytes)?.len() as u64;
        self.retained = self.retained.saturating_add(bytes.saturating_mul(4));
        if self.retained > self.context.invocation.limits.memory_bytes / 4 {
            return Err(Error::limit("renderer retained unit/mapping evidence"));
        }
        Ok(())
    }
}
fn units(
    context: &InvocationContext<'_>,
    bytes: &[u8],
    artifact: &str,
    profile: &str,
    mut visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    match profile {
        "json-rfc8259-unique-utf8" => regen_formats::source_units(
            regen_formats::Profile::Json,
            bytes,
            artifact,
            context.invocation.limits,
            context.cancellation,
            &mut visitor,
        ),
        #[cfg(feature = "tera")]
        "tera-pinned-renderer" => crate::template::source_units(
            bytes,
            artifact,
            context.invocation.limits,
            context.cancellation,
            &mut visitor,
        ),
        #[cfg(feature = "html")]
        "html-pinned-tree-construction" => {
            let policy: crate::html::ParsePolicy = crate::provider::resource_policy(
                context,
                "html-policy",
                crate::provider::HTML_POLICY_SCHEMA,
            )?;
            crate::html::source_units(
                bytes,
                artifact,
                &policy,
                context.invocation.limits,
                context.cancellation,
                &mut visitor,
            )
        }
        _ => Err(Error::missing(
            "a matching selected source grammar is required for every render evidence artifact",
        )),
    }
}
fn known(span: Value, pointer: Option<&str>, unit: Option<&Value>) -> Value {
    json!({"kind":"known","selector":{"span":span,"json_pointer":pointer},"unit":unit})
}
fn source_span(span: &Value) -> Value {
    json!({"artifact_id":span["artifact_id"],"sha256":span["sha256"],"start":span["start"],"end":span["end"]})
}
fn unknown(artifact: &str, reason: &str) -> Value {
    json!({"kind":"unknown","artifact_id":artifact,"reason":reason})
}
fn extent(unit: &Value) -> Option<(u64, u64)> {
    let span = unit.get("span")?;
    Some((span["start"].as_u64()?, span["end"].as_u64()?))
}
fn overlap(a: (u64, u64), b: (u64, u64)) -> bool {
    a.0 < b.1 && b.0 < a.1
}
fn unique(values: Vec<Value>) -> Vec<Value> {
    let mut keys = BTreeSet::new();
    values
        .into_iter()
        .filter(|value| keys.insert(value.to_string()))
        .collect()
}
fn lookup_origins(
    index: usize,
    events: &[Value],
    out: &mut Vec<Value>,
    visited: &mut BTreeSet<usize>,
    depth: u64,
    maximum: u64,
) -> Result<()> {
    if depth > maximum {
        return Err(Error::limit("native provenance dependency depth"));
    }
    if !visited.insert(index) {
        return Ok(());
    }
    let event = events.get(index).ok_or_else(|| {
        Error::invalid(
            "native_event",
            "native contributor event is outside the actual observation inventory",
        )
    })?;
    if let Some(direct) = event.get("direct").filter(|value| !value.is_null()) {
        out.push(known(
            source_span(&direct["span"]),
            direct["pointer"].as_str(),
            None,
        ));
    }
    if let Some(declaration) = event.get("declaration").filter(|value| !value.is_null()) {
        out.push(known(source_span(declaration), None, None));
    }
    if event["event"] == "evaluate"
        || event["event"] == "enter" && matches!(event["kind"].as_str(), Some("text" | "raw"))
    {
        out.push(known(source_span(&event["span"]), None, None));
    }
    if let Some(binding) = event.get("binding").and_then(Value::as_u64) {
        lookup_origins(binding as usize, events, out, visited, depth + 1, maximum)?;
    }
    for contributor in event
        .get("contributor_events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
    {
        lookup_origins(
            contributor as usize,
            events,
            out,
            visited,
            depth + 1,
            maximum,
        )?;
    }
    Ok(())
}
fn executed_sources(events: &[Value]) -> Vec<Value> {
    let mut executed = Vec::new();
    for event in events {
        if event["event"] == "evaluate" && event["executed"] == true
            || event["event"] == "enter" && matches!(event["kind"].as_str(), Some("text" | "raw"))
        {
            executed.push(source_span(&event["span"]));
        }
        if let Some(direct) = event.get("direct").filter(|value| !value.is_null()) {
            executed.push(source_span(&direct["span"]));
        }
    }
    executed
}
fn was_executed(owner: &str, unit: &Value, executed: &[Value]) -> bool {
    extent(unit).is_some_and(|range| {
        executed.iter().any(|span| {
            span["artifact_id"] == owner
                && span["start"]
                    .as_u64()
                    .zip(span["end"].as_u64())
                    .is_some_and(|observed| observed.0 <= range.0 && range.1 <= observed.1)
        })
    })
}
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Shape {
    owner: String,
    universe: String,
    path: String,
    occurrence: u64,
}
fn shape(owner: &str, unit: &Value) -> Result<Shape> {
    Ok(Shape {
        owner: owner.into(),
        universe: unit["universe"]
            .as_str()
            .ok_or_else(|| Error::invalid("unit", "missing universe"))?
            .into(),
        path: unit["path"].to_string(),
        occurrence: unit["occurrence"]
            .as_u64()
            .ok_or_else(|| Error::invalid("unit", "missing occurrence"))?,
    })
}
struct Original {
    owner: String,
    wire: Value,
}
struct Segment {
    output: (u64, u64),
    source: Value,
    copy: bool,
}
fn segment(
    input: &ArtifactRef<'_>,
    start: u64,
    end: u64,
    output: u64,
    size: u64,
    copy: bool,
) -> Segment {
    Segment {
        output: (output, output + size),
        source: json!({"artifact_id":input.id.0,"sha256":input.sha256.0,"start":start,"end":end}),
        copy,
    }
}
/// Bridge only selected assurance results. Ordinary DAG callers may omit all
/// three assurance reports. Selecting a partial assurance set is rejected.
pub(crate) fn annotate(
    context: &InvocationContext<'_>,
    declarations: &[Declaration],
    products: &mut BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    let roles = ["provenance", "dispositions", "output-inventory"];
    let selected = roles
        .iter()
        .filter(|role| {
            declarations
                .iter()
                .any(|declaration| declaration.role == **role)
        })
        .count();
    if selected == 0 {
        return Ok(());
    }
    if selected != roles.len() {
        return Err(Error::missing(
            "assurance requires provenance, dispositions and output-inventory together",
        ));
    }
    let primary: Vec<_> = declarations
        .iter()
        .filter(|declaration| {
            declaration.kind != OutputDeclarationKind::Report
                && products.contains_key(&declaration.role)
        })
        .collect();
    if primary.is_empty() {
        return Err(Error::missing(
            "assurance requires actual primary/support output",
        ));
    }
    let mut budget = Budget {
        context,
        retained: 0,
    };
    let mut artifacts = context.invocation.inputs.to_vec();
    for resource in context.invocation.resources.resources {
        if (matches!(
            resource.kind,
            ResourceKind::Template
                | ResourceKind::Include
                | ResourceKind::Import
                | ResourceKind::Partial
        ) || resource.artifact.role.0 == "structural-source")
            && !artifacts
                .iter()
                .any(|artifact| artifact.id.0 == resource.artifact.id.0)
        {
            artifacts.push(resource.artifact);
        }
    }
    let observation: Option<Value> = products
        .get("observations")
        .map(|bytes| {
            serde_json::from_slice(bytes)
                .map_err(|error| Error::invalid("native_observation", error.to_string()))
        })
        .transpose()?;
    let events = observation
        .as_ref()
        .and_then(|value| value.get("observations"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for resource in context.invocation.resources.resources {
        let contributes = events
            .iter()
            .any(|event| event["direct"]["span"]["artifact_id"] == resource.artifact.id.0);
        if contributes
            && !artifacts
                .iter()
                .any(|artifact| artifact.id.0 == resource.artifact.id.0)
        {
            return Err(Error::missing(
                "environment provenance requires the actual policy resource selected as structural-source with an independent JSON extractor",
            ));
        }
    }
    // Executed source is a separate ledger from structural output ancestry.
    // A selected descendant never licenses an enclosing if/macro/filter body.
    let executed = executed_sources(events);
    let mut emissions = Vec::new();
    for event in events.iter().filter(|event| event["event"] == "emit") {
        let start = event["start"]
            .as_u64()
            .ok_or_else(|| Error::invalid("native_emit", "missing actual output start"))?;
        let end = event["end"]
            .as_u64()
            .ok_or_else(|| Error::invalid("native_emit", "missing actual output end"))?;
        let mut sources = Vec::new();
        for id in event["occurrences"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
        {
            let occurrence = events.get(id as usize).ok_or_else(|| {
                Error::invalid(
                    "native_occurrence",
                    "emission has no actual source occurrence",
                )
            })?;
            if matches!(
                occurrence["kind"].as_str(),
                Some("text" | "raw" | "interpolation")
            ) {
                sources.push(known(source_span(&occurrence["span"]), None, None));
            }
        }
        let mut visited = BTreeSet::new();
        for id in event["contributor_events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
        {
            lookup_origins(
                id as usize,
                events,
                &mut sources,
                &mut visited,
                0,
                context.invocation.limits.depth,
            )?;
        }
        let sources = unique(sources);
        for source in &sources {
            budget.retain(source)?;
        }
        emissions.push(((start, end), sources));
    }
    let mut originals = Vec::new();
    let mut shapes = BTreeMap::new();
    let mut spans = BTreeMap::new();
    let mut copies = BTreeMap::new();
    let mut segments = Vec::new();
    for artifact in &artifacts {
        let bytes = read(context, artifact, context.invocation.limits.stream_bytes)?;
        units(
            context,
            &bytes,
            artifact.id.0,
            artifact.profile.id.0,
            |unit| {
                if originals.len() as u64 >= context.invocation.limits.units {
                    return Err(Error::limit("aggregate source-unit population"));
                }
                let wire = serde_json::to_value(unit)
                    .map_err(|error| Error::invalid("source_unit", error.to_string()))?;
                budget.retain(&wire)?;
                let index = originals.len();
                shapes.insert(shape(artifact.id.0, &wire)?, index);
                if let Some((start, end)) = extent(&wire) {
                    spans
                        .entry((
                            artifact.id.0.to_owned(),
                            wire["universe"].to_string(),
                            start,
                            end,
                        ))
                        .or_insert_with(Vec::new)
                        .push(index);
                }
                originals.push(Original {
                    owner: artifact.id.0.into(),
                    wire,
                });
                Ok(())
            },
        )?;
        // Route identity comes from the actual preserving operation, never a
        // search for coincidentally equal generated text or substring matches.
        if context
            .invocation
            .inputs
            .first()
            .is_some_and(|first| first.id.0 == artifact.id.0)
        {
            let preserving = matches!(
                *context.invocation.operation.operation,
                Operation::Serialize | Operation::Transform
            );
            let losses = observation
                .as_ref()
                .and_then(|value| value.get("losses"))
                .and_then(Value::as_array);
            for declaration in &primary {
                let explicit_source = *context.invocation.operation.operation == Operation::Parse
                    && declaration.role == "source";
                if (explicit_source || preserving && losses.is_none_or(Vec::is_empty))
                    && declaration.profile.id() == artifact.profile.id.0
                {
                    if products[&declaration.role] != bytes {
                        return Err(Error::invalid(
                            "native_copy",
                            "source-preserving route did not emit the original bytes",
                        ));
                    }
                    copies.insert(declaration.id.as_str(), artifact.id.0);
                }
            }
            if preserving && let Some(losses) = losses {
                let (mut source, mut output) = (0, 0);
                for loss in losses {
                    let start = loss["source"]["start"]
                        .as_u64()
                        .ok_or_else(|| Error::invalid("native_loss", "missing source start"))?;
                    let end = loss["source"]["end"]
                        .as_u64()
                        .ok_or_else(|| Error::invalid("native_loss", "missing source end"))?;
                    let replacement = loss["replacement_bytes"].as_u64().ok_or_else(|| {
                        Error::invalid("native_loss", "missing replacement byte count")
                    })?;
                    if source > start
                        || start > end
                        || end > artifact.bytes
                        || loss["source"]["artifact_id"] != artifact.id.0
                        || loss["source"]["sha256"] != artifact.sha256.0
                    {
                        return Err(Error::invalid(
                            "native_loss",
                            "native original edit inventory is inconsistent",
                        ));
                    }
                    if source < start {
                        segments.push(segment(
                            artifact,
                            source,
                            start,
                            output,
                            start - source,
                            true,
                        ));
                        output += start - source;
                    }
                    if replacement != 0 {
                        segments.push(segment(artifact, start, end, output, replacement, false));
                        output += replacement;
                    }
                    source = end;
                }
                if source < artifact.bytes {
                    segments.push(segment(
                        artifact,
                        source,
                        artifact.bytes,
                        output,
                        artifact.bytes - source,
                        true,
                    ));
                }
            }
        }
    }
    let mut targets: Vec<Vec<Value>> = (0..originals.len()).map(|_| Vec::new()).collect();
    let mut edges = Vec::new();
    let mut output_count = 0u64;
    let operation = serde_json::to_value(context.invocation.operation)
        .map_err(|error| Error::invalid("operation_binding", error.to_string()))?;
    for declaration in &primary {
        let bytes = &products[&declaration.role];
        units(
            context,
            bytes,
            &declaration.id,
            declaration.profile.id(),
            |unit| {
                output_count += 1;
                if output_count > context.invocation.limits.units {
                    return Err(Error::limit("aggregate output-unit population"));
                }
                let wire = serde_json::to_value(unit)
                    .map_err(|error| Error::invalid("output_unit", error.to_string()))?;
                let range = extent(&wire);
                let mut sources = Vec::new();
                let mut matched = Vec::new();
                let mut relation = "derived";
                if let Some(original) = copies.get(declaration.id.as_str()) {
                    if let Some(index) = shapes.get(&shape(original, &wire)?) {
                        matched.push(*index);
                    }
                    relation = "copy";
                } else if let Some(range) = range {
                    for segment in &segments {
                        if !overlap(range, segment.output) {
                            continue;
                        }
                        if segment.copy {
                            let start = range.0.max(segment.output.0);
                            let end = range.1.min(segment.output.1);
                            let source_start =
                                segment.source["start"].as_u64().expect("native segment");
                            let a = source_start + start - segment.output.0;
                            let b = source_start + end - segment.output.0;
                            let mut span = segment.source.clone();
                            span["start"] = a.into();
                            span["end"] = b.into();
                            sources.push(known(span, None, None));
                            if range.0 == start && range.1 == end {
                                let key = (
                                    segment.source["artifact_id"]
                                        .as_str()
                                        .expect("native owner")
                                        .to_owned(),
                                    wire["universe"].to_string(),
                                    a,
                                    b,
                                );
                                if let Some(indices) = spans.get(&key) {
                                    matched.extend(indices);
                                    relation = "copy";
                                }
                            }
                        } else {
                            sources.push(known(segment.source.clone(), None, None));
                        }
                    }
                    for (emission, contributors) in &emissions {
                        if overlap(range, *emission) {
                            sources.extend(contributors.iter().cloned());
                        }
                    }
                }
                for index in matched {
                    let original = &originals[index];
                    sources.push(if original.wire["span"].is_null() { unknown(&original.owner, "artifact-owned normalized source occurrence has no original navigation span") } else { known(original.wire["span"].clone(), None, Some(&original.wire)) });
                    budget.retain(&wire)?;
                    targets[index].push(wire.clone());
                }
                let sources = unique(sources);
                if sources.is_empty() {
                    relation = "generated";
                }
                let output = if wire["span"].is_null() {
                    unknown(
                        &declaration.id,
                        "artifact-owned normalized/generated output occurrence has no original-coordinate navigation target",
                    )
                } else {
                    known(wire["span"].clone(), None, Some(&wire))
                };
                let edge = json!({"output":output,"sources":sources,"relation":relation,"operation":operation,"reason":"native occurrence/lookup/edit route; exact source units and independent host authorization remain required"});
                budget.retain(&edge)?;
                edges.push(edge);
                Ok(())
            },
        )?;
    }
    let loss_policy = consumption_policy(context)?;
    let mut dispositions = Vec::new();
    let encoding_input = observation
        .as_ref()
        .filter(|value| value["format"] == "regen.encoding-observation/1")
        .and_then(|value| value["input"]["id"].as_str());
    for (index, original) in originals.iter().enumerate() {
        let observed = encoding_input == Some(original.owner.as_str())
            || was_executed(&original.owner, &original.wire, &executed);
        let (disposition, policy, reason) = if !targets[index].is_empty() {
            (
                if original.wire["span"].is_null() {
                    "mapped"
                } else {
                    "passthrough"
                },
                Value::Null,
                "actual source-preserving/edit-copy route and corresponding re-extractable output unit",
            )
        } else if let Some((binding, contributions, unreferenced)) = &loss_policy {
            if observed && *contributions {
                (
                    "consumed",
                    binding.clone(),
                    "actual evaluated value/control/template occurrence contributes under explicit selected consumption policy",
                )
            } else if !observed && *unreferenced {
                (
                    "excluded",
                    binding.clone(),
                    "original static/unreferenced/removed occurrence explicitly excluded; no preservation or runtime branch coverage asserted",
                )
            } else {
                (
                    "unknown",
                    Value::Null,
                    "native observations do not establish authorized consumption or unit preservation",
                )
            }
        } else {
            (
                "unknown",
                Value::Null,
                "original unit remains in denominator; no independent per-unit loss/consumption authorization supplied",
            )
        };
        let row = json!({"unit":original.wire,"disposition":disposition,"outputs":targets[index],"policy":policy,"reason":reason});
        budget.retain(&row)?;
        dispositions.push(row);
    }
    let invocation_digest = regen_core::sha256(&crate::json(
        context.invocation,
        context.invocation.limits.control_bytes,
    )?);
    products.insert("provenance".into(), crate::json(&json!({"format":"regen.provenance/1","invocation_sha256":invocation_digest,"edges":edges}), context.invocation.limits.report_bytes)?);
    products.insert(
        "dispositions".into(),
        crate::json(&dispositions, context.invocation.limits.report_bytes)?,
    );
    let mut entries = Vec::new();
    let mut disclosures = Vec::new();
    for declaration in &primary {
        let bytes = &products[&declaration.role];
        let digest = regen_core::sha256(bytes);
        let kind = match declaration.kind {
            OutputDeclarationKind::PrimaryRequired => "primary_required",
            OutputDeclarationKind::PrimaryOptional => "primary_optional",
            OutputDeclarationKind::InverseSupport => "inverse_support",
            OutputDeclarationKind::Report => unreachable!(),
        };
        let profile = declaration
            .profile
            .with_view(|profile| serde_json::to_value(profile))
            .map_err(|error| Error::invalid("output_profile", error.to_string()))?;
        entries.push(json!({"artifact":{"id":declaration.id,"role":declaration.role,"media_type":declaration.media,"profile":profile,"bytes":bytes.len(),"sha256":digest,"display_name":null},"kind":kind}));
        if let Some(original) = copies
            .get(declaration.id.as_str())
            .and_then(|id| artifacts.iter().find(|artifact| artifact.id.0 == *id))
        {
            let encoding = context.invocation.resources.resources.iter().find(|resource| resource.kind == ResourceKind::Data && resource.artifact.role.0 == "source-copy-encoding" && resource.artifact.sha256.0 == regen_core::sha256(RAW_SOURCE_ENCODING)).ok_or_else(|| Error::missing("source-preserving codec inventory requires the exact source-copy-encoding resource"))?;
            if read(
                context,
                encoding.artifact,
                context.invocation.limits.control_bytes,
            )? != RAW_SOURCE_ENCODING
            {
                return Err(Error::invalid(
                    "source_encoding",
                    "raw source encoding bytes changed",
                ));
            }
            disclosures.push(json!({"kind":"raw_source_copy","source":{"artifact_id":original.id.0,"sha256":original.sha256.0,"start":0,"end":original.bytes},"destination":{"span":{"artifact_id":declaration.id,"sha256":digest,"start":0,"end":bytes.len()},"json_pointer":null},"encoding":{"id":encoding.artifact.id.0,"version":encoding.artifact.profile.version.0,"sha256":encoding.artifact.sha256.0},"purpose":"explicit original lexical representation carried by source-preserving parse/serialization; no domain conversion or P-only sufficiency inferred","extent":"full","required_for_inverse":declaration.kind == OutputDeclarationKind::InverseSupport && *context.invocation.evaluation.inverse_mode == InverseMode::PrimaryPlusDeclaredInverseSupport}));
        }
    }
    products.insert("output-inventory".into(), crate::json(&json!({"format":"regen.outputs/1","request_id":context.invocation.request_id.0,"entries":entries,"inverse_mode":context.invocation.evaluation.inverse_mode,"disclosure_state":"complete","source_carrying_codec":!disclosures.is_empty(),"disclosures":disclosures}), context.invocation.limits.report_bytes)?);
    Ok(())
}
fn consumption_policy(context: &InvocationContext<'_>) -> Result<Option<(Value, bool, bool)>> {
    let mut resources = context
        .invocation
        .resources
        .resources
        .iter()
        .filter(|resource| {
            resource.kind == ResourceKind::Data
                && resource.artifact.role.0 == "render-consumption-policy"
        });
    let Some(resource) = resources.next() else {
        return Ok(None);
    };
    if resources.next().is_some()
        || !context
            .invocation
            .evaluation
            .equivalence
            .allowed_losses
            .iter()
            .any(|id| id.0 == resource.artifact.id.0)
    {
        return Err(Error::invalid(
            "consumption_policy",
            "policy must be unique and independently selected in allowed_losses",
        ));
    }
    crate::provider::require_schema(context, CONSUMPTION_SCHEMA)?;
    let bytes = read(
        context,
        resource.artifact,
        context.invocation.limits.control_bytes,
    )?;
    let document = regen_formats::json::Document::parse_with_cancel(
        &bytes,
        context.invocation.limits,
        context.cancellation,
    )?;
    let root = document.root();
    root.closed(&["format", "observed_contributions", "unreferenced_source"])?;
    root.field("format")?
        .constant("regen.render-consumption/1")?;
    Ok(Some((
        json!({"id":resource.artifact.id.0,"version":resource.artifact.profile.version.0,"sha256":resource.artifact.sha256.0}),
        root.field("observed_contributions")?.boolean()?,
        root.field("unreferenced_source")?.boolean()?,
    )))
}

#[cfg(all(test, feature = "tera"))]
mod tests {
    use super::*;
    use crate::template::{self, AttributePolicy, OutputContext, Policy, Resource};
    use regen_core::NeverCancel;
    #[test]
    fn unselected_original_units_are_not_consumed_by_structural_ancestors() {
        let source = "{% if flag %}UNEXECUTED {{ secret }}{% else %}visible{% endif %}";
        let policy = Policy {
            context: OutputContext::PlainText,
            attributes: AttributePolicy::Deny,
            trusted_safe: false,
            environment: BTreeMap::new(),
        };
        let rendered = template::render(
            &[Resource {
                name: "main",
                artifact: "template",
                bytes: source.as_bytes(),
            }],
            "main",
            template::ContextInput {
                bytes: br#"{"flag":false,"secret":"never-read"}"#,
                artifact: "content",
            },
            &policy,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(rendered.bytes, b"visible");
        let wire = serde_json::to_value(&rendered).unwrap();
        let events = wire["observations"].as_array().unwrap();
        let executed = executed_sources(events);
        let start = source.find("UNEXECUTED").unwrap() as u64;
        let end = source.find("{% else").unwrap() as u64;
        let mut unselected_leaves = 0;
        let mut selected_leaves = 0;
        template::source_units(
            source.as_bytes(),
            "template",
            &Limits::bounded(),
            &NeverCancel,
            |unit| {
                let wire = serde_json::to_value(unit).unwrap();
                if let Some((a, b)) = extent(&wire) {
                    if start <= a && b <= end && a < b {
                        assert!(!was_executed("template", &wire, &executed));
                        if *unit.universe == Universe::LexicalTrivia {
                            unselected_leaves += 1;
                        }
                    }
                    let visible = source.find("visible").unwrap() as u64;
                    if visible <= a && b <= visible + 7 && a < b {
                        assert!(was_executed("template", &wire, &executed));
                        if *unit.universe == Universe::LexicalTrivia {
                            selected_leaves += 1;
                        }
                    }
                }
                Ok(())
            },
        )
        .unwrap();
        assert!(unselected_leaves > 0 && selected_leaves > 0);
        assert!(
            !events
                .iter()
                .any(|event| event["event"] == "lookup" && event["key"] == "secret")
        );
        let flag = events
            .iter()
            .find(|event| event["event"] == "lookup" && event["key"] == "flag")
            .unwrap();
        assert_eq!(flag["direct"]["pointer"], "/flag");
    }
    #[test]
    fn assignment_provenance_follows_actual_literal_occurrence() {
        let source = "{% set alias = 'literal-origin' %}{{ alias }}";
        let policy = Policy {
            context: OutputContext::PlainText,
            attributes: AttributePolicy::Deny,
            trusted_safe: false,
            environment: BTreeMap::new(),
        };
        let rendered = template::render(
            &[Resource {
                name: "main",
                artifact: "template",
                bytes: source.as_bytes(),
            }],
            "main",
            template::ContextInput {
                bytes: b"{}",
                artifact: "content",
            },
            &policy,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        let wire = serde_json::to_value(rendered).unwrap();
        let events = wire["observations"].as_array().unwrap();
        let id = events
            .iter()
            .position(|event| event["event"] == "lookup" && event["key"] == "alias")
            .unwrap();
        let mut origins = Vec::new();
        lookup_origins(
            id,
            events,
            &mut origins,
            &mut BTreeSet::new(),
            0,
            Limits::bounded().depth,
        )
        .unwrap();
        assert!(origins.iter().any(|origin| {
            let span = &origin["selector"]["span"];
            span["artifact_id"] == "template"
                && &source[span["start"].as_u64().unwrap() as usize
                    ..span["end"].as_u64().unwrap() as usize]
                    == "'literal-origin'"
        }));
    }
    #[test]
    fn aggregate_calls_never_consume_ignored_or_short_circuited_originals() {
        let policy = Policy {
            context: OutputContext::PlainText,
            attributes: AttributePolicy::Deny,
            trusted_safe: false,
            environment: BTreeMap::new(),
        };
        for source in [
            "{% macro m() %}ok{% endmacro m %}{{ self::m(ignored=secret) | upper }}",
            "{% macro m(value) %}{{ value }}{% endmacro m %}{{ self::m(value=false and secret) | upper }}",
            "{{ get_env(name='absent', default=true or secret) }}",
            "{{ [(false and secret)] | join }}",
        ] {
            let rendered = template::render(
                &[Resource {
                    name: "main",
                    artifact: "template",
                    bytes: source.as_bytes(),
                }],
                "main",
                template::ContextInput {
                    bytes: br#"{"secret":"never-read"}"#,
                    artifact: "content",
                },
                &policy,
                None,
                &Limits::bounded(),
                &NeverCancel,
            )
            .unwrap();
            let wire = serde_json::to_value(&rendered).unwrap();
            let events = wire["observations"].as_array().unwrap();
            let executed = executed_sources(events);
            let ignored = source.find("secret").unwrap() as u64;
            let mut ignored_units = 0;
            let mut lexical_bytes = 0;
            template::source_units(
                source.as_bytes(),
                "template",
                &Limits::bounded(),
                &NeverCancel,
                |unit| {
                    let wire = serde_json::to_value(unit).unwrap();
                    if let Some((start, end)) = extent(&wire) {
                        if *unit.universe == Universe::LexicalTrivia {
                            lexical_bytes += end - start;
                        }
                        if ignored <= start && end <= ignored + 6 && start < end {
                            assert!(
                                !was_executed("template", &wire, &executed),
                                "{source}: {wire}"
                            );
                            ignored_units += 1;
                        }
                    }
                    Ok(())
                },
            )
            .unwrap();
            assert!(ignored_units > 0);
            assert_eq!(
                lexical_bytes,
                source.len() as u64,
                "the complete original denominator remains present"
            );
            assert!(
                !events
                    .iter()
                    .any(|event| event["event"] == "lookup" && event["key"] == "secret")
            );
        }
    }
    #[test]
    fn context_dump_provenance_follows_content_and_derived_bindings() {
        let source = "{% set alias = secret %}{{ __tera_context }}";
        let data = br#"{"secret":"value"}"#;
        let policy = Policy {
            context: OutputContext::PlainText,
            attributes: AttributePolicy::Deny,
            trusted_safe: false,
            environment: BTreeMap::new(),
        };
        let rendered = template::render(
            &[Resource {
                name: "main",
                artifact: "template",
                bytes: source.as_bytes(),
            }],
            "main",
            template::ContextInput {
                bytes: data,
                artifact: "content",
            },
            &policy,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        let wire = serde_json::to_value(rendered).unwrap();
        let events = wire["observations"].as_array().unwrap();
        let executed = executed_sources(events);
        let mut content_leaves = 0;
        regen_formats::source_units(
            regen_formats::Profile::Json,
            data,
            "content",
            &Limits::bounded(),
            &NeverCancel,
            |unit| {
                let wire = serde_json::to_value(unit).unwrap();
                if let Some((start, end)) = extent(&wire)
                    && start >= 10
                    && end <= 17
                    && start < end
                {
                    assert!(was_executed("content", &wire, &executed));
                    content_leaves += 1;
                }
                Ok(())
            },
        )
        .unwrap();
        assert!(content_leaves > 0);
        let emission = events
            .iter()
            .find(|event| event["event"] == "emit")
            .unwrap();
        let mut origins = Vec::new();
        let mut visited = BTreeSet::new();
        for id in emission["contributor_events"].as_array().unwrap() {
            lookup_origins(
                id.as_u64().unwrap() as usize,
                events,
                &mut origins,
                &mut visited,
                0,
                Limits::bounded().depth,
            )
            .unwrap();
        }
        assert!(
            origins
                .iter()
                .any(|origin| origin["selector"]["json_pointer"] == "/secret"
                    && origin["selector"]["span"]["artifact_id"] == "content")
        );
        assert!(origins.iter().any(|origin| {
            let span = &origin["selector"]["span"];
            span["artifact_id"] == "template"
                && &source[span["start"].as_u64().unwrap() as usize
                    ..span["end"].as_u64().unwrap() as usize]
                    == "{% set alias = secret %}"
        }));
    }
}
