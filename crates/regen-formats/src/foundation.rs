// SPDX-License-Identifier: Apache-2.0
//! Check local assertions in Foundation records and declarative verification recipes.
//! Recipes retain tool-specific step metadata without interpreting it as instructions.
//! File bindings are declarations until a consumer checks the original bodies.
use crate::{Profile as P, json::Document};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde_json::{Value as V, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod projection;
mod protocol;
mod repository;
mod review;
mod shape;
mod wire;

const INVENTORY: &str = "critx.inventory/1";
const PACKET: &str = "critx-wire.packet/1";
const LEGACY_ADD: &str = "critx.add-bundle/1";
const ADD: &str = "critx.add-bundle/2";
const GRAPH: &str = "critx.repo-graph/2";
const OVERLAY: &str = "critx.repo-graph-overlay/1";
const BRIEF: &str = "critx.repo-brief/1";
const PLAN: &str = "critx.plan/1";
const RECIPE: &str = "critx.verification-recipe/1";
const MEASUREMENT: &str = "critx.target-measurement/1";
const EQUIVALENCE: &str = "critx.instrumentation-equivalence/1";
const MIB: usize = 1 << 20;
fn invalid() -> Error {
    Error::invalid(
        "foundation_record",
        "check the selected Foundation 0.4.0 or historical record format, closed fields, bounds and relationships",
    )
}
fn array(v: &V) -> &[V] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn string(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn num(v: &V) -> u64 {
    v.as_u64().unwrap_or(0)
}
fn has(v: &V, k: &str) -> bool {
    v.get(k).is_some()
}
fn distinct<'a>(mut values: impl Iterator<Item = &'a str>) -> bool {
    let mut keys = BTreeSet::new();
    values.all(|x| keys.insert(x))
}
fn unique(v: &V, k: &str) -> bool {
    distinct(array(v).iter().map(|x| string(&x[k])))
}
fn ordered(v: &V, k: &str) -> bool {
    array(v)
        .iter()
        .map(|x| string(&x[k]))
        .is_sorted_by(|a, b| a < b)
}

fn accepts(p: P, f: &str) -> bool {
    match p {
        P::CritxRecord => true,
        P::CritxInventory => f == INVENTORY,
        P::CritxPacket => f == PACKET || accepts(P::CritxBinder, f),
        P::CritxPlan => matches!(f, PLAN | RECIPE),
        P::CritxAddBundle => matches!(f, ADD | LEGACY_ADD),
        P::CritxBinder => matches!(
            f,
            "critx-wire.attestation/1"
                | "critx-wire.derivation/1"
                | "critx-wire.disclosure/1"
                | "critx-wire.openings/1"
        ),
        _ => false,
    }
}
#[expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: JSON reads yield null for absent keys and writes target constructed or shape-checked objects"
)]
fn inventory(entries: Vec<V>) -> V {
    let mut record = json!({"format":INVENTORY});
    record["entries"] = V::Array(entries);
    record
}

// Import the keyed exchange form only after checking order in the original
// insertion-ordered map. Wire inventory_bytes always writes an entries array.
fn keyed(v: &V) -> Result<V> {
    let files = v["files"].as_object().ok_or_else(invalid)?;
    if v.as_object().is_none_or(|o| o.len() != 2) || !files.keys().is_sorted() || files.len() > 4096
    {
        return Err(invalid());
    }
    let mut entries = Vec::new();
    for (key, b) in files {
        if b.as_object().is_none_or(|o| o.len() != 2) || !b["bytes"].is_u64() {
            return Err(invalid());
        }
        entries.push(json!({"key":key,"byte_len":b["bytes"],"sha256":b["sha256"]}));
    }
    Ok(inventory(entries))
}
fn wire_budget(v: &V, d: usize) -> bool {
    match v {
        V::String(s) => s.len() <= 65536,
        V::Array(a) => d < 16 && a.len() <= 65536 && a.iter().all(|x| wire_budget(x, d + 1)),
        V::Object(o) => {
            d < 16
                && o.len() <= 65536
                && o.iter()
                    .all(|(k, x)| k.len() <= 65536 && wire_budget(x, d + 1))
        }
        _ => true,
    }
}
#[expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: JSON reads yield null for absent keys and writes target constructed or shape-checked objects"
)]
fn validate(p: P, mut v: V, size: usize) -> Result<V> {
    let f = string(&v["format"]);
    if !accepts(p, f) {
        return Err(Error::invalid(
            "foundation_format",
            "select the profile matching the record format",
        ));
    }
    if p == P::CritxRecord && crate::cert::is_cert_format(f) {
        crate::cert::validate_for_record(f, &v, size)?;
        return Ok(v);
    }
    if (matches!(f, ADD | LEGACY_ADD | RECIPE | MEASUREMENT | EQUIVALENCE)
        || f.starts_with("critx-wire."))
        && size > MIB
    {
        return Err(invalid());
    }
    if f == INVENTORY && has(&v, "files") {
        v = keyed(&v)?;
    }
    if string(&v["format"]).starts_with("critx-wire.") && !wire_budget(&v, 0) {
        return Err(invalid());
    }
    if !shape::valid(&v) {
        return Err(invalid());
    }
    let valid = match string(&v["format"]) {
        INVENTORY => wire::inventory(&v),
        RECIPE | MEASUREMENT | EQUIVALENCE => protocol::evidence(&v),
        GRAPH => repository::graph(&v),
        OVERLAY => repository::overlay(&v),
        BRIEF => repository::brief(&v),
        ADD | LEGACY_ADD => {
            protocol::bindings(&v)?;
            for k in ["reviews", "transformations"] {
                if array(&v[k]).is_empty()
                    && let Some(o) = v.as_object_mut()
                {
                    o.shift_remove(k);
                }
            }
            true
        }
        f if f.starts_with("critx-wire.") => wire::valid(&v, size),
        _ => protocol::valid(&v),
    };
    if !valid {
        return Err(invalid());
    }
    Ok(v)
}
pub(crate) fn read(p: P, bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<V> {
    if bytes.len() > 64 * MIB || p == P::CritxAddBundle && bytes.len() > MIB {
        return Err(invalid());
    }
    let mut bound = *limits;
    bound.depth = bound.depth.min(64);
    let doc = Document::parse_with_cancel(bytes, &bound, cancel)?;
    if let Some(payload) = doc.root().get("payload")
        && bytes.len() - payload.span.len() > 32 * 1024
    {
        return Err(invalid());
    }
    repository::budget(doc.root(), bytes.len())?;
    let v = crate::json_value(doc.root())?;
    validate(p, v, bytes.len())
}
/// Split a diagram input into independently checked observed and architectural
/// records. Only the diagram reader accepts a wrapper or embedded overlay.
/// Standalone record normalization always requires the closed wire shape.
///
/// # Errors
/// Refuses malformed records, mixed versions and different workspace IDs.
/// The caller must resolve external references against the returned graph.
pub fn repository_records(doc: Document<'_>) -> Result<(V, Option<V>)> {
    use crate::json::{Kind, Node};
    fn take<'a>(node: &mut Node<'a>, keys: &[&str]) -> Option<Node<'a>> {
        let Kind::Object(fields) = &mut node.kind else {
            return None;
        };
        let index = fields.iter().position(|m| keys.contains(&m.key.as_ref()))?;
        Some(fields.swap_remove(index).value)
    }
    fn checked(node: &Node<'_>, format: &str, size: usize) -> Result<V> {
        if node.field("format")?.string()? != format {
            return Err(invalid());
        }
        repository::budget(node, size)?;
        validate(P::CritxRecord, crate::json_value(node)?, size)
    }
    let size = doc.source().len();
    let mut root = doc.into_root();
    let overlay = take(&mut root, &["overlay", "repo_graph_overlay"])
        .map(|n| checked(&n, OVERLAY, n.span.len()))
        .transpose()?;
    let graph = if let Some(node) = take(&mut root, &["graph", "repo_graph"]) {
        root.closed(&[])?;
        checked(&node, GRAPH, node.span.len())?
    } else {
        checked(&root, GRAPH, size)?
    };
    if overlay
        .as_ref()
        .is_some_and(|o| o.get("workspace_id") != graph.get("workspace_id"))
    {
        return Err(invalid());
    }
    Ok((graph, overlay))
}

pub(super) fn normalize(
    p: P,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let out = crate::canonical(read(p, bytes, limits, cancel)?)?;
    crate::finish_lines(out, false, bytes.len(), limits, cancel)
}

fn from_rows(rows: &V, csv: bool) -> Result<V> {
    let mut entries = Vec::new();
    for b in rows.as_array().ok_or_else(invalid)? {
        if b.as_object().is_none_or(|o| o.len() != 3) || entries.len() >= 4096 {
            return Err(invalid());
        }
        let n = if csv {
            let text = string(&b["bytes"]);
            if text.starts_with('+') || text.len() > 1 && text.starts_with('0') {
                return Err(invalid());
            }
            text.parse::<u64>().map_err(|_number| invalid())?
        } else {
            b["bytes"].as_u64().ok_or_else(invalid)?
        };
        entries.push(json!({"byte_len":n,"key":b["key"],"sha256":b["sha256"]}));
    }
    entries.sort_by(|a, b| string(&a["key"]).cmp(string(&b["key"])));
    Ok(inventory(entries))
}
fn rows(v: &V, csv: bool) -> V {
    V::Array(array(&v["entries"]).iter().map(|b|{
        let n=&b["byte_len"];
        json!({"key":b["key"],"bytes":if csv{V::String(n.to_string())}else{n.clone()},"sha256":b["sha256"]})
    }).collect())
}
fn manifest(v: &V) -> Result<V> {
    match string(&v["format"]) {
        ADD | LEGACY_ADD => Ok(inventory(protocol::bindings(v)?)),
        GRAPH => Ok(inventory(repository::sources(v))),
        PLAN
        | RECIPE
        | MEASUREMENT
        | EQUIVALENCE
        | "critx.review/1"
        | "critx.review-requirements/1"
        | "critx.run/1"
        | "critx.decision/1"
        | "critx.critic-verdict/1"
        | "critx.profile/1"
        | "critx.release-authorization/1"
        | "critx.release-authorization/2"
        | "critx-proof-receipt/1" => Ok(inventory(protocol::artifacts(v)?)),
        _ => Err(invalid()),
    }
}

fn project(from: P, to: P, v: V, ctx: &crate::Context<'_>) -> Result<V> {
    let format = v.get("format").and_then(V::as_str).unwrap_or_default();
    let target = match (from, to) {
        (P::CritxPacket, P::CritxInventory) if format == PACKET => wire::inventory_from(&v),
        (P::CritxRecord | P::CritxAddBundle, P::CritxInventory) if format != INVENTORY => {
            manifest(&v)
        }
        (P::CritxRecord | P::CritxAddBundle | P::CritxInventory, P::CritxPacket)
            if format == INVENTORY =>
        {
            wire::packet_from(&v)
        }
        (P::CritxRecord | P::CritxAddBundle, P::CritxPacket)
            if !format.starts_with("critx-wire.") =>
        {
            wire::packet_from(&manifest(&v)?)
        }
        (P::CritxRecord, P::Csv | P::Jsonl) if format == BRIEF => {
            return Ok(projection::brief_rows(v));
        }
        (P::CritxRecord, P::Csv | P::Jsonl) if format != INVENTORY => {
            Ok(rows(&manifest(&v)?, to == P::Csv))
        }
        (P::CritxInventory | P::CritxRecord, P::Csv | P::Jsonl) => Ok(rows(&v, to == P::Csv)),
        (P::Csv | P::Jsonl, P::CritxInventory) => from_rows(&v, from == P::Csv),
        _ => return Ok(v),
    }?;
    projection::moves(ctx, from, to, &v, &target);
    Ok(target)
}
fn bridge(
    from: P,
    to: P,
    b: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    lf: bool,
) -> Result<Vec<u8>> {
    let mode = crate::conversion_mode(from, to).ok_or_else(invalid)?;
    crate::provider::conversion_bytes(
        mode,
        to,
        from,
        b,
        &crate::Context::default(),
        limits,
        cancel,
        lf,
    )
}
#[cfg(feature = "workload")]
fn compose_to_inventory(
    b: &[u8],
    ctx: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<V> {
    let (spec, files) = crate::workload_spec::profile::inventory_entries(b, limits, cancel)?;
    let entries: Vec<V> = files
        .into_iter()
        .map(|(key, body)| {
            json!({
                "byte_len": body.len() as u64,
                "key": key,
                "sha256": regen_core::sha256(&body),
            })
        })
        .collect();
    if ctx.excluded.is_some() {
        let ptr_seg = |s: &str| s.replace('~', "~0").replace('/', "~1");
        for svc in &spec.services {
            let unit_key = format!("services/{}.container", svc.id);
            if let Some(entry_idx) = entries
                .iter()
                .position(|entry| string(&entry["key"]) == unit_key)
            {
                let svc_ptr = format!("/services/{}", ptr_seg(&svc.id));
                ctx.moved(&svc_ptr, &format!("/entries/{entry_idx}/key"), 1);
                ctx.moved(
                    &format!("{svc_ptr}/image"),
                    &format!("/entries/{entry_idx}/sha256"),
                    2,
                );
            }
        }
        ctx.exclude_by("", "normalization-loss", 3);
    }
    Ok(inventory(entries))
}

// No command or working directory is interpreted. The policy checks a
// declared output path, falling back to the step ID as the evidence key.
pub(crate) fn recipe_criteria(v: &V) -> Option<Vec<V>> {
    (v["format"] == RECIPE).then(|| array(&v["steps"]).iter().map(|step| {
        let subject = array(&step["outputs"]).first().and_then(|o| o.get("output_relpath")).unwrap_or(&step["id"]);
        json!({"id":step["id"], "subject":subject, "basis":"evidence",
            "claim":format!("{} {} {}",string(&step["pillar"]),string(&step["language"]),string(&step["strength"])),
            "checks":[]})
    }).collect())
}

#[cfg(feature = "rst")]
fn plan_to_rst_needs(
    v: &V,
    ctx: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    use crate::requirements::view::{
        Content, Document as OutlineDoc, Item, Node, Spanned, TextNode, Title, View,
    };
    let projected = recipe_criteria(v);
    let criteria = projected
        .as_deref()
        .unwrap_or_else(|| array(&v["criteria"]));
    if criteria.is_empty() {
        return Err(crate::source::unsupported(
            "plan_rst_empty_criteria",
            "supply a critx.plan/1 record with at least one criterion",
            0,
        ));
    }
    let with_cfg = if ctx.needs_configuration.is_some() {
        *ctx
    } else {
        crate::Context {
            needs_configuration: Some(crate::DEFAULT_NEEDS_CONFIG),
            ..*ctx
        }
    };
    let config = crate::rst::configuration(&with_cfg, limits, cancel)?;
    let single_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let raw_plan_id = string(&v["id"]).trim();
    let doc_id = if !raw_plan_id.is_empty()
        && raw_plan_id
            .bytes()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && raw_plan_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        raw_plan_id.to_owned()
    } else {
        "PlanSpec".to_owned()
    };
    let objective = single_line(string(&v["objective"]));
    let doc_title = if objective.is_empty() {
        format!("Plan {doc_id}")
    } else {
        objective
    };

    let mut items = Vec::with_capacity(criteria.len());
    let mut outline = Vec::with_capacity(criteria.len());
    let ptr_seg = |s: &str| s.replace('~', "~0").replace('/', "~1");
    for (c_idx, c) in criteria.iter().enumerate() {
        let id = string(&c["id"]).trim().to_owned();
        let subject = single_line(string(&c["subject"]));
        let basis = single_line(string(&c["basis"]));
        let claim = &c["claim"];
        let cond_str = single_line(string(&c["condition"]));
        let (title_text, title_src) =
            if let Some(s) = claim.as_str().map(single_line).filter(|s| !s.is_empty()) {
                (s, Some(format!("/criteria/{c_idx}/claim")))
            } else if let Some(prop) = claim
                .get("property")
                .and_then(V::as_str)
                .map(single_line)
                .filter(|s| !s.is_empty())
            {
                (prop, Some(format!("/criteria/{c_idx}/claim/property")))
            } else if !cond_str.is_empty() {
                (
                    cond_str.clone(),
                    Some(format!("/criteria/{c_idx}/condition")),
                )
            } else {
                (
                    format!("Criterion {id} for {subject}"),
                    Some(format!("/criteria/{c_idx}/subject")),
                )
            };

        if ctx.excluded.is_some() && projected.is_none() {
            let esc_id = ptr_seg(&id);
            ctx.moved(
                &format!("/criteria/{c_idx}/id"),
                &format!("/items/{esc_id}"),
                1,
            );
            if let Some(src_ptr) = title_src {
                ctx.moved(&src_ptr, &format!("/items/{esc_id}/title"), 2);
            }
        }

        let mut stmt = format!("Subject: {subject}. Basis: {basis}.");
        if !cond_str.is_empty() {
            stmt.push_str(" Condition: ");
            stmt.push_str(cond_str.trim_end_matches('.'));
            stmt.push('.');
        }
        if let Some(domain) = claim
            .get("domain")
            .and_then(V::as_str)
            .map(single_line)
            .filter(|s| !s.is_empty())
        {
            stmt.push_str(" Domain: ");
            stmt.push_str(domain.trim_end_matches('.'));
            stmt.push('.');
        }

        items.push(Item {
            id: Spanned::derived(id.clone()),
            kind: Some(Spanned::derived("req".to_owned())),
            title: Some(Title::Plain(Spanned::derived(title_text))),
            text: Some(vec![TextNode::Element {
                tag: Spanned::derived("p".to_owned()),
                attributes: Vec::new(),
                children: vec![TextNode::Run(Spanned::derived(stmt))],
                span: None,
            }]),
            attributes: Vec::new(),
            residue: Vec::new(),
        });
        outline.push(Node {
            content: Content::Item(Spanned::derived(id)),
            outline: Vec::new(),
            residue: Vec::new(),
        });
    }

    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 3);
    }

    let view = View {
        items,
        links: Vec::new(),
        documents: vec![OutlineDoc {
            id: Some(Spanned::derived(doc_id)),
            title: Some(Spanned::derived(doc_title)),
            kind: None,
            outline,
            residue: Vec::new(),
        }],
        residue: Vec::new(),
    };

    crate::rst::from_view_checked(&view, &config, false, limits, cancel).map_err(|error| {
        if error.disposition == regen_core::contracts::Disposition::Unsupported {
            error.with_code("plan_rst_configuration")
        } else {
            error
        }
    })
}

pub(super) fn convert(
    from: P,
    to: P,
    b: &[u8],
    ctx: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    lf: bool,
) -> Result<Vec<u8>> {
    #[cfg(feature = "workload")]
    if (from, to) == (P::Compose, P::CritxInventory) {
        let value = compose_to_inventory(b, ctx, limits, cancel)?;
        let canonical = crate::canonical(validate(to, value, b.len())?)?;
        read(to, &canonical, limits, cancel)?;
        return crate::finish_lines(canonical, false, b.len(), limits, cancel);
    }
    #[cfg(feature = "rst")]
    if (from, to) == (P::CritxPlan, P::RstNeeds) {
        let v = read(from, b, limits, cancel)?;
        let out = plan_to_rst_needs(&v, ctx, limits, cancel)?;
        return crate::finish_lines(out, lf, b.len(), limits, cancel);
    }
    let v = if crate::is_foundation(from) {
        read(from, b, limits, cancel)?
    } else if from == P::Csv
        && [
            b"key,bytes,sha256".as_slice(),
            b"key,bytes,sha256\r\n",
            b"key,bytes,sha256\n",
        ]
        .contains(&b)
    {
        json!([])
    } else {
        let data;
        let source = if from == P::Json {
            b
        } else {
            data = bridge(from, P::Json, b, limits, cancel, false)?;
            &data
        };
        let doc = Document::parse_with_cancel(source, limits, cancel)?;
        repository::budget(doc.root(), source.len())?;
        crate::json_value(doc.root())?
    };
    let value = project(from, to, v, ctx)?;
    let out = if crate::is_foundation(to) {
        let canonical = crate::canonical(validate(to, value, b.len())?)?;
        // Imported keyed inventories may expand. Check the actual wire budget too.
        read(to, &canonical, limits, cancel)?;
        canonical
    } else if to == P::Csv && array(&value).is_empty() {
        b"key,bytes,sha256".to_vec()
    } else if to == P::Json {
        crate::canonical(value)?
    } else {
        let bytes = serde_json::to_vec(&value).map_err(|_json| invalid())?;
        return bridge(P::Json, to, &bytes, limits, cancel, lf);
    };
    crate::finish_lines(
        out,
        lf && !crate::is_foundation(to),
        b.len(),
        limits,
        cancel,
    )
}
