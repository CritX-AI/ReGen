// SPDX-License-Identifier: Apache-2.0
//! Project a closed set of original assurance arguments into one native GSN book.
//! No file discovery, evidence reads, execution or assessment.
mod input;
pub(super) mod map;
mod plan;

use super::{CaseStatus, Rendered};
use input::{Case, Cases, Element, Member, Set, resolve};
use plan::Plan;
use regen_core::{
    ArtifactStorage, BindingStorage, Cancellation, Error, Result, contracts::Limits, sha256,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The ordinary standalone diagram products plus `regen.gsn-trace/1` bytes.
pub struct Projection {
    pub rendered: Rendered,
    pub trace: Vec<u8>,
}

impl std::fmt::Debug for Projection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Projection")
            .field("products", &self.rendered.products.len())
            .field("trace_bytes", &self.trace.len())
            .finish_non_exhaustive()
    }
}

fn bad(message: impl Into<String>) -> Error {
    Error::invalid("gsn_structure", message)
}

/// Render `critx.assurance-set/1` and its exact `critx.assurance-case/2` members.
/// Keys are relative to the set; the caller captures the originals. Open arguments
/// retain their declared statuses and gaps. No evidence bytes enter this function.
///
/// # Errors
/// Refuses missing, extra or changed originals, invalid graphs, cancellation and
/// input, native diagram or rendering limits. No partial products are returned.
pub fn transform(
    set_bytes: &[u8],
    sources: &BTreeMap<String, Vec<u8>>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Projection> {
    let set = Set::read(set_bytes, limits, cancel)?;
    let mut cases = Cases::new();
    let (mut nodes, mut links) = (0, 0);
    for member in &set.cases {
        let bytes = sources
            .get(&member.key)
            .ok_or_else(|| Error::missing(format!("supply --source {}=FILE", member.key)))?;
        let case = Case::read(member, bytes, limits, cancel).map_err(|mut e| {
            e.message = format!("{}: {}", member.key, e.message);
            e
        })?;
        nodes += case.nodes.len();
        links += case.links.len();
        if nodes > 4096 || links > 4096 {
            return Err(Error::limit("GSN set: at most 4096 nodes and 4096 links"));
        }
        cases.insert(member.id.clone(), case);
    }
    if sources.len() != cases.len() {
        return Err(bad("remove --source keys not declared in the set"));
    }
    let book = Book::new(&cases, &set.root)?;
    let mut confidence = BTreeMap::new();
    let (data, trace) = book.project(&set, set_bytes, limits, cancel, &mut confidence)?;
    let source = ArtifactStorage::capture(
        "diagram-source",
        "diagram-source",
        "application/json",
        super::data_profile()?,
        &data,
    )?;
    let config =
        br#"{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"system"}"#;
    let configuration = ArtifactStorage::capture(
        "diagram-config",
        "configuration",
        "application/json",
        BindingStorage::new(super::CONFIG_ID, "1.0.0", sha256(super::CONFIG_SCHEMA))?,
        config,
    )?;
    let rendered = super::render_document(
        &configuration,
        config,
        &source,
        &data,
        limits,
        cancel,
        Some(&confidence),
    )?;
    Ok(Projection { rendered, trace })
}

fn clip(value: &str, max: usize) -> std::borrow::Cow<'_, str> {
    if let Some((end, ch)) = value.char_indices().nth(max - 1)
        && end + ch.len_utf8() < value.len()
        && let Some(prefix) = value.get(..end)
    {
        return format!("{prefix}…").into();
    }
    value.into()
}

fn view_title(case: &str, anchor: &str, part: usize) -> String {
    // Reserve room for the entire continuation suffix, including (256).
    let mut title = format!(
        "{} / {}",
        clip(case, if part >= 100 { 27 } else { 28 }),
        clip(anchor, 24)
    );
    if part > 1 {
        let _ = write!(title, " ({part})");
    }
    title
}

struct Book<'a> {
    cases: &'a Cases,
    plans: BTreeMap<&'a str, Plan<'a>>,
    entries: BTreeMap<(&'a str, &'a str), usize>,
    ordinals: BTreeMap<&'a str, usize>,
}
impl<'a> Book<'a> {
    fn new(cases: &'a Cases, root: &str) -> Result<Self> {
        let plans = plan::plan(cases, root)?;
        let mut entries = BTreeMap::new();
        let mut ordinals = BTreeMap::new();
        for (i, (&case, plan)) in plans.iter().enumerate() {
            ordinals.insert(case, i + 1);
            for (p, page) in plan.pages.iter().enumerate() {
                entries.entry((case, page.anchor)).or_insert(p);
            }
        }
        Ok(Self {
            cases,
            plans,
            entries,
            ordinals,
        })
    }
    fn view(case: &str, index: usize) -> String {
        format!("{case}-v{}", index + 1)
    }
    fn entry(&self, case: &str, anchor: &str) -> Option<String> {
        self.entries
            .get(&(case, anchor))
            .map(|&i| Self::view(case, i))
    }
    fn identity(&self, case: &str, id: &str) -> String {
        if self.cases.len() == 1 {
            // Admission checks the single shared namespace of nodes and links.
            id.to_owned()
        } else if case.len() + id.len() < 128 {
            format!("{case}:{id}")
        } else {
            format!(
                "c{}.{id}",
                self.ordinals.get(case).copied().unwrap_or_default()
            )
        }
    }
    fn project(
        &self,
        set: &Set,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        confidence: &mut super::case_outline::Confidence,
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        let root = self
            .cases
            .get(&set.root)
            .ok_or_else(|| bad("unknown root"))?;
        let mut drawing = Drawing {
            views: Vec::new(),
            losses: Vec::new(),
            confidence,
        };
        let mut cases = Vec::new();
        let mut totals = Counts::default();
        let mut members: Vec<_> = set.cases.iter().enumerate().collect();
        members.sort_by_key(|(_, m)| (m.id != set.root, &m.id));
        for (index, member) in members {
            crate::check(cancel)?;
            let case = self
                .cases
                .get(&member.id)
                .ok_or_else(|| bad("unknown case"))?;
            let plan = self
                .plans
                .get(member.id.as_str())
                .ok_or_else(|| bad("missing case plan"))?;
            let mapping = self.draw(member, case, plan, &mut drawing)?;
            let record = self.record(member, case, plan, &mapping, &mut totals)?;
            cases.push(json!({"source":member,"pointer":format!("/cases/{index}"),"header":case.header,"authority_boundary":case.authority_boundary,"root_view":Self::view(&member.id,0),"mapping":record}));
        }
        let view_count = drawing.views.len();
        let title = clip(&root.header.title, 120);
        if title != root.header.title {
            drawing
                .losses
                .push(json!({"case":set.root,"field":"title","reason":"shortened"}));
        }
        let data = crate::json(
            &json!({"format":"regen.diagram/1","id":"argument","root":Self::view(&set.root,0),
            "title":title,"description":"Statuses come from the supplied arguments. Evidence bytes have not been checked.","views":drawing.views}),
            input::MIB as u64,
        )?;
        let trace = crate::json(
            &json!({"format":"regen.gsn-trace/1","root":set.root,"set":{"byte_len":bytes.len(),"sha256":sha256(bytes)},
            "diagram":{"path":"diagram-data.json","sha256":sha256(&data),"byte_len":data.len()},"cases":cases,
            "totals":{"cases":set.cases.len(),"nodes":totals.nodes,"links":totals.links,"cross_references":totals.cross,"views":view_count,"gaps":totals.gaps,"omitted":0},
            "evidence":"not_checked","completeness":"not_assessed","losses":drawing.losses}),
            limits.report_bytes.min(limits.memory_bytes / 32),
        )?;
        Ok((data, trace))
    }

    fn draw(
        &self,
        member: &Member,
        case: &Case,
        plan: &Plan<'a>,
        drawing: &mut Drawing<'_>,
    ) -> Result<Mapping<'a>> {
        let id = &member.id;
        let mut mapping = Mapping::default();
        for (i, page) in plan.pages.iter().enumerate() {
            let view = Self::view(id, i);
            let mut nodes = Vec::new();
            let mut edges = Vec::new();
            for &local in &page.nodes {
                let node = plan
                    .nodes
                    .get(local)
                    .ok_or_else(|| bad("missing page node"))?;
                let child = if let Some(&(target, goal)) = plan.targets.get(local) {
                    self.entry(target, goal)
                } else if let Some(point) = &node.claim_point {
                    self.entry(id, &point.confidence)
                } else if local == page.anchor {
                    plan.pages
                        .get(i + 1)
                        .filter(|next| next.anchor == local)
                        .map(|_| Self::view(id, i + 1))
                } else {
                    self.entry(id, local)
                };
                let name = self.identity(id, local);
                mapping
                    .nodes
                    .entry(local)
                    .or_default()
                    .push(json!({"view":view,"node":name}));
                nodes.push(element(
                    node,
                    &member.key,
                    &name,
                    child.as_deref(),
                    local == page.anchor,
                    &view,
                    &mut drawing.losses,
                )?);
            }
            for link in &page.links {
                let name = self.identity(id, &link.id);
                mapping
                    .links
                    .insert(&link.id, json!({"view":view,"edge":name}));
                let mut description = String::new();
                if let Some(point) = &link.claim_point {
                    let goal = self.identity(id, &point.confidence);
                    let target = self
                        .entry(id, &point.confidence)
                        .ok_or_else(|| bad("missing confidence view"))?;
                    description = format!("Confidence argument: {goal}");
                    drawing.confidence.insert(name.clone(), (target, goal));
                }
                edges.push(json!({"id":name,"from":self.identity(id,&link.from),"to":self.identity(id,&link.to),"relation":link.kind,
                    "defeated":link.defeated,"claim_point":link.claim_point.as_ref().map(|p|&p.id),
                    "description":description}));
            }
            let part = i - self
                .entries
                .get(&(id, page.anchor))
                .copied()
                .ok_or_else(|| bad("missing page anchor"))?;
            let title = view_title(id, page.anchor, part + 1);
            if title.contains('…') {
                drawing
                    .losses
                    .push(json!({"view":view,"field":"title","reason":"shortened"}));
            }
            drawing.views.push(json!({"id":view,"title":title,"description":case.header.subject,"size":"fit","layout":{"kind":"assurance_case"},"nodes":nodes,"edges":edges}));
        }
        Ok(mapping)
    }

    fn record(
        &self,
        member: &Member,
        case: &Case,
        plan: &Plan<'_>,
        mapping: &Mapping<'_>,
        totals: &mut Counts,
    ) -> Result<Value> {
        let mut nodes = Vec::new();
        let mut links = Vec::new();
        let mut cross = Vec::new();
        let mut gaps = Vec::new();
        for (i, node) in case.nodes.iter().enumerate() {
            let pointer = format!("/nodes/{i}");
            let local = node.id.as_str();
            let outputs = mapping
                .nodes
                .get(local)
                .ok_or_else(|| bad("unmapped element"))?;
            let mut gap =
                |reason: &str| gaps.push(json!({"pointer":pointer,"id":local,"reason":reason}));
            if node.status != CaseStatus::Supported {
                gap("resolve_status");
            }
            if node.uninstantiated {
                gap("instantiate");
            }
            if plan.unsupported.contains(local) {
                gap("develop_support");
            }
            if node.defeated {
                gap("review_defeat");
            }
            if node.evidence.is_some() || node.cites.is_some() {
                gap("check_cited_bytes");
            }
            if let Some(&(target, goal)) = plan.targets.get(local) {
                let view = self
                    .entry(target, goal)
                    .ok_or_else(|| bad("unmapped away target"))?;
                cross.push(json!({"id":local,"pointer":format!("{pointer}/away"),"outputs":outputs,"disposition":"linked",
                    "target":{"case":target,"id":goal,"view":view,"node":self.identity(target,goal)}}));
                gap("check_target_support");
            }
            nodes.push(json!({"id":local,"pointer":pointer,"outputs":outputs,"disposition":"rendered","status":node.status,
                "module":node.module,"claim_kind":node.claim_kind,"pcx_claim":node.pcx_claim,"claim_point":node.claim_point,
                "evidence":node.evidence,"cites":node.cites}));
        }
        for (i, link) in case.links.iter().enumerate() {
            let pointer = format!("/links/{i}");
            let output = mapping
                .links
                .get(link.id.as_str())
                .ok_or_else(|| bad("unmapped relation"))?;
            if link.kind == "challenges"
                && !link.defeated
                && !plan
                    .nodes
                    .get(link.from.as_str())
                    .is_some_and(|n| n.defeated)
            {
                gaps.push(json!({"pointer":pointer,"id":link.id,"reason":"resolve_challenge"}));
            } else if link.defeated {
                gaps.push(json!({"pointer":pointer,"id":link.id,"reason":"review_defeat"}));
            }
            let confidence_view = link
                .claim_point
                .as_ref()
                .and_then(|p| self.entry(&member.id, &p.confidence));
            links.push(json!({"id":link.id,"pointer":pointer,"output":output,"disposition":"rendered","claim_point":link.claim_point,"confidence_view":confidence_view}));
        }
        totals.nodes += nodes.len();
        totals.links += links.len();
        totals.cross += cross.len();
        totals.gaps += gaps.len();
        Ok(
            json!({"nodes":nodes,"links":links,"cross_references":cross,"gaps":gaps,"key":member.key}),
        )
    }
}

struct Drawing<'a> {
    views: Vec<Value>,
    losses: Vec<Value>,
    confidence: &'a mut super::case_outline::Confidence,
}

#[derive(Default)]
struct Mapping<'a> {
    nodes: BTreeMap<&'a str, Vec<Value>>,
    links: BTreeMap<&'a str, Value>,
}
#[derive(Default)]
struct Counts {
    nodes: usize,
    links: usize,
    cross: usize,
    gaps: usize,
}

fn element(
    node: &Element,
    key: &str,
    name: &str,
    child: Option<&str>,
    focal: bool,
    view: &str,
    losses: &mut Vec<Value>,
) -> Result<Value> {
    let mut data = serde_json::Map::from_iter([
        ("kind".into(), json!(node.kind)),
        ("statement".into(), json!(node.statement)),
        ("status".into(), json!(node.status)),
        ("uninstantiated".into(), json!(node.uninstantiated)),
        ("defeated".into(), json!(node.defeated)),
    ]);
    let mut detail = String::new();
    if matches!(node.kind.as_str(), "goal" | "strategy") {
        data.insert("undeveloped".into(), json!(node.undeveloped));
    }
    if let Some(claim) = &node.claim_kind {
        detail.push_str(claim);
    }
    if let Some(claim) = &node.pcx_claim {
        let _ = write!(detail, ". Claim: {claim}");
    }
    if let Some(away) = &node.away {
        if let Some(goal) = &away.goal {
            data.insert("module".into(), json!(away.module));
            data.insert("goal".into(), json!(goal));
        } else {
            let _ = write!(detail, "Module: {}", away.module);
        }
    }
    if let Some(point) = &node.claim_point {
        data.insert("claim_point".into(), json!(point.id));
        let _ = write!(detail, "Confidence argument: {}. ", point.confidence);
    }
    if let Some(e) = &node.evidence {
        data.insert("evidence".into(),json!({"path":e.resolved_path(key)?,"sha256":e.sha256.strip_prefix("sha256:"),"class":e.class,"kind":e.kind}));
        let _ = write!(
            detail,
            "{}: {}",
            e.dimension,
            e.property.as_deref().unwrap_or(&e.path)
        );
    }
    let mut citations = node.cites.iter().flatten();
    for cite in citations.by_ref() {
        let _ = writeln!(
            detail,
            "Cites {} ({})",
            resolve(key, &cite.path)?,
            cite.sha256
        );
        if detail.len() > 4096 {
            break;
        }
    }
    // The trace retains every citation, including those outside the description.
    for cite in citations {
        resolve(key, &cite.path)?;
    }
    let label = clip(&node.statement, 72);
    let description = clip(&detail, 4096);
    for (field, shortened) in [
        ("label", label != node.statement),
        ("description", description != detail),
    ] {
        if shortened {
            losses.push(json!({"view":view,"node":name,"field":field,"reason":"shortened"}));
        }
    }
    Ok(
        json!({"id":name,"label":label,"description":description,"data":data,"focal":focal,"child":child}),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn whole_map_and_focused_views_share_the_html_byte_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        let sources = super::BTreeMap::from([
            (
                "system/case.json".into(),
                include_bytes!("../../../../examples/diagrams/gsn/system.json").to_vec(),
            ),
            (
                "sensor/case.json".into(),
                include_bytes!("../../../../examples/diagrams/gsn/sensor.json").to_vec(),
            ),
        ]);
        let render = |limits: &super::Limits| {
            super::transform(
                include_bytes!("../../../../examples/diagrams/gsn/set.json"),
                &sources,
                limits,
                &regen_core::NeverCancel,
            )
        };
        let mut limits = super::Limits::bounded();
        let projection = render(&limits)?;
        let entry = projection
            .rendered
            .products
            .iter()
            .find(|p| p.destination == "index.html")
            .ok_or("missing page")?;
        let page = std::str::from_utf8(&entry.bytes)?;
        assert!(page.contains("id=\"argument-map-node-sensor:G3\""));
        assert!(page.contains("id=\"argument-view-sensor-v1-edge-sensor:L2\""));
        limits.output_bytes = u64::try_from(page.len())?;
        assert_eq!(render(&limits)?.trace, projection.trace);
        limits.output_bytes -= 1;
        assert_eq!(
            render(&limits).err().map(|e| e.code),
            Some("limit_exceeded")
        );
        Ok(())
    }

    #[test]
    fn long_titles_keep_the_continuation_number() {
        let title = super::view_title(&"a".repeat(64), &"b".repeat(64), 100);
        assert!(title.chars().count() <= 60 && title.ends_with(" (100)"));
    }
}
