// SPDX-License-Identifier: Apache-2.0
//! Closed schema and structural validators for CritX CERT artifacts:
//! - `critx-cert-policy/1` (`cert-policy`)
//! - `critx.test-discovery/1` (`test-discovery`)
//! - `critx.assurance-case/2` (`assurance-case`)
//! - `critx.examination/1` (`examination`)

use crate::Profile;
use regen_core::{Error, Result};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const FORMAT_POLICY: &str = "critx-cert-policy/1";
pub(crate) const FORMAT_TEST_DISCOVERY: &str = "critx.test-discovery/1";
pub(crate) const FORMAT_ASSURANCE_CASE: &str = "critx.assurance-case/2";
pub(crate) const FORMAT_EXAMINATION: &str = "critx.examination/1";

const MIB: usize = 1 << 20;
const MAX_POLICY_VALUE_DEPTH: usize = 32;
const MAX_EXPR_DEPTH: usize = 16;
const MAX_EXPR_NODES: usize = 256;
const MAX_GSN_ITEMS: usize = 1024;
const MAX_GSN_TEXT: usize = 4096;
const MAX_GSN_PATH: usize = 512;

fn invalid(code: &'static str, msg: &'static str) -> Error {
    Error::invalid(code, msg)
}

fn closed(obj: &Map<String, Value>, allowed: &[&str], required: &[&str]) -> bool {
    obj.keys().all(|k| allowed.contains(&k.as_str()))
        && required.iter().all(|k| obj.contains_key(*k))
}

pub(crate) fn is_token(s: &str, max_len: usize) -> bool {
    (1..=max_len).contains(&s.len())
        && s.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

pub(crate) fn is_artifact_identity(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'/' | b'-'))
}

pub(crate) fn is_policy_path(s: &str) -> bool {
    (1..=1024).contains(&s.len())
        && s.split('/').all(|seg| {
            !seg.is_empty()
                && seg != "."
                && seg != ".."
                && seg
                    .bytes()
                    .all(|b| (0x20..=0x7e).contains(&b) && !matches!(b, b'/' | b'\\' | b':'))
        })
}

pub(crate) fn is_pointer(s: &str) -> bool {
    if s.len() > 2048 {
        return false;
    }
    if s.is_empty() {
        return true;
    }
    s.starts_with('/')
        && !s.chars().any(|c| {
            ('\u{0000}'..='\u{001f}').contains(&c) || ('\u{007f}'..='\u{009f}').contains(&c)
        })
        && s.split('~').skip(1).all(|p| p.starts_with(['0', '1']))
}

fn valid_policy_value(v: &Value, depth: usize) -> bool {
    if depth > MAX_POLICY_VALUE_DEPTH {
        return false;
    }
    match v {
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
        Value::String(s) => s.len() <= 16_384,
        Value::Array(xs) => xs.len() <= 256 && xs.iter().all(|x| valid_policy_value(x, depth + 1)),
        Value::Object(m) => {
            m.len() <= 256
                && m.iter()
                    .all(|(k, x)| k.len() <= 16_384 && valid_policy_value(x, depth + 1))
        }
    }
}

fn valid_metric_source(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    match obj.get("source").and_then(Value::as_str) {
        Some("binding") => {
            closed(
                obj,
                &["source", "path", "pointer"],
                &["source", "path", "pointer"],
            ) && obj
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(is_policy_path)
                && obj
                    .get("pointer")
                    .and_then(Value::as_str)
                    .is_some_and(is_pointer)
        }
        Some("artifact") => {
            closed(
                obj,
                &["source", "artifact_id", "pointer"],
                &["source", "artifact_id", "pointer"],
            ) && obj
                .get("artifact_id")
                .and_then(Value::as_str)
                .is_some_and(is_artifact_identity)
                && obj
                    .get("pointer")
                    .and_then(Value::as_str)
                    .is_some_and(is_pointer)
        }
        _ => false,
    }
}

fn valid_operand(v: &Value, numeric_only: bool) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    if obj.len() != 1 {
        return false;
    }
    if let Some(lit) = obj.get("literal") {
        if numeric_only {
            lit.is_number()
        } else {
            valid_policy_value(lit, 0)
        }
    } else if let Some(param) = obj.get("parameter").and_then(Value::as_str) {
        is_token(param, 96)
    } else {
        false
    }
}

fn valid_expression(v: &Value, depth: usize, nodes: &mut usize) -> bool {
    if depth > MAX_EXPR_DEPTH {
        return false;
    }
    *nodes = nodes.saturating_add(1);
    if *nodes > MAX_EXPR_NODES {
        return false;
    }
    let Some(obj) = v.as_object() else {
        return false;
    };
    if closed(obj, &["all"], &["all"]) {
        return obj.get("all").and_then(Value::as_array).is_some_and(|xs| {
            (1..=256).contains(&xs.len())
                && xs.iter().all(|x| valid_expression(x, depth + 1, nodes))
        });
    }
    if closed(obj, &["any"], &["any"]) {
        return obj.get("any").and_then(Value::as_array).is_some_and(|xs| {
            (1..=256).contains(&xs.len())
                && xs.iter().all(|x| valid_expression(x, depth + 1, nodes))
        });
    }
    if closed(obj, &["not"], &["not"]) {
        return obj
            .get("not")
            .is_some_and(|x| valid_expression(x, depth + 1, nodes));
    }
    let Some(metric) = obj.get("metric").and_then(Value::as_str) else {
        return false;
    };
    if !is_token(metric, 96) {
        return false;
    }
    match obj.get("op").and_then(Value::as_str) {
        Some("eq" | "ne" | "contains" | "not_contains") => {
            closed(obj, &["metric", "op", "value"], &["metric", "op", "value"])
                && obj
                    .get("value")
                    .is_some_and(|val| valid_operand(val, false))
        }
        Some("gt" | "gte" | "lt" | "lte") => {
            closed(obj, &["metric", "op", "value"], &["metric", "op", "value"])
                && obj.get("value").is_some_and(|val| valid_operand(val, true))
        }
        Some("between") => {
            closed(
                obj,
                &["metric", "op", "min", "max", "include_min", "include_max"],
                &["metric", "op", "min", "max"],
            ) && obj.get("min").is_some_and(|val| valid_operand(val, true))
                && obj.get("max").is_some_and(|val| valid_operand(val, true))
                && obj.get("include_min").is_none_or(Value::is_boolean)
                && obj.get("include_max").is_none_or(Value::is_boolean)
        }
        _ => false,
    }
}

fn valid_criterion(v: &Value) -> Option<&str> {
    let obj = v.as_object()?;
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| is_token(s, 128))?;
    let check = obj.get("check").and_then(Value::as_str)?;
    let ok = match check {
        "artifact_valid"
        | "assurance_case_structure"
        | "assurance_case_evidence_binding"
        | "assurance_case_completeness" => {
            closed(
                obj,
                &["id", "check", "artifact_id"],
                &["id", "check", "artifact_id"],
            ) && obj
                .get("artifact_id")
                .and_then(Value::as_str)
                .is_some_and(is_artifact_identity)
        }
        "binding_matches" => {
            closed(obj, &["id", "check", "path"], &["id", "check", "path"])
                && obj
                    .get("path")
                    .and_then(Value::as_str)
                    .is_some_and(is_policy_path)
        }
        "binding_field_equals" => {
            closed(
                obj,
                &["id", "check", "path", "pointer", "expected"],
                &["id", "check", "path", "pointer", "expected"],
            ) && obj
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(is_policy_path)
                && obj
                    .get("pointer")
                    .and_then(Value::as_str)
                    .is_some_and(is_pointer)
                && obj
                    .get("expected")
                    .is_some_and(|val| valid_policy_value(val, 0))
        }
        "declared_field_equals" => {
            closed(
                obj,
                &["id", "check", "artifact_id", "pointer", "expected"],
                &["id", "check", "artifact_id", "pointer", "expected"],
            ) && obj
                .get("artifact_id")
                .and_then(Value::as_str)
                .is_some_and(is_artifact_identity)
                && obj
                    .get("pointer")
                    .and_then(Value::as_str)
                    .is_some_and(is_pointer)
                && obj
                    .get("expected")
                    .is_some_and(|val| valid_policy_value(val, 0))
        }
        "metric" => {
            let mut nodes = 0usize;
            closed(
                obj,
                &["id", "check", "expression"],
                &["id", "check", "expression"],
            ) && obj
                .get("expression")
                .is_some_and(|expr| valid_expression(expr, 1, &mut nodes))
        }
        _ => false,
    };
    ok.then_some(id)
}

pub(crate) fn validate_policy(v: &Value, size: usize) -> Result<()> {
    let err = || {
        invalid(
            "cert_policy_schema",
            "check critx-cert-policy/1 closed fields, Hephaestus release, unique token IDs, and bounds",
        )
    };
    if size > MIB {
        return Err(err());
    }
    let obj = v.as_object().ok_or_else(err)?;
    if !closed(
        obj,
        &["format", "release", "criteria", "parameters", "metrics"],
        &["format", "release", "criteria"],
    ) || obj.get("format").and_then(Value::as_str) != Some(FORMAT_POLICY)
        || obj.get("release").and_then(Value::as_str) != Some("Hephaestus")
    {
        return Err(err());
    }
    if let Some(params) = obj.get("parameters") {
        let Some(pmap) = params.as_object() else {
            return Err(err());
        };
        if pmap.len() > 256
            || !pmap
                .iter()
                .all(|(k, val)| is_token(k, 128) && valid_policy_value(val, 1))
        {
            return Err(err());
        }
    }
    if let Some(metrics) = obj.get("metrics") {
        let Some(mmap) = metrics.as_object() else {
            return Err(err());
        };
        if mmap.len() > 256
            || !mmap.iter().all(|(k, src)| {
                is_token(k, 128) && !k.starts_with("cert.") && valid_metric_source(src)
            })
        {
            return Err(err());
        }
    }
    let criteria = obj
        .get("criteria")
        .and_then(Value::as_array)
        .ok_or_else(err)?;
    if !(1..=1024).contains(&criteria.len()) {
        return Err(err());
    }
    let mut seen_ids = BTreeSet::new();
    for item in criteria {
        let id = valid_criterion(item).ok_or_else(err)?;
        if !seen_ids.insert(id) {
            return Err(err());
        }
    }
    Ok(())
}

pub(crate) fn validate_test_discovery(v: &Value, size: usize) -> Result<()> {
    let err = || {
        invalid(
            "cert_test_discovery_schema",
            "check critx.test-discovery/1 producer, unique non-empty suites, status, and unique (classname, name) cases",
        )
    };
    if size > 16 * MIB {
        return Err(err());
    }
    let obj = v.as_object().ok_or_else(err)?;
    if !closed(
        obj,
        &["format", "producer", "suites"],
        &["format", "producer", "suites"],
    ) || obj.get("format").and_then(Value::as_str) != Some(FORMAT_TEST_DISCOVERY)
    {
        return Err(err());
    }
    let producer = obj
        .get("producer")
        .and_then(Value::as_str)
        .ok_or_else(err)?;
    if producer.trim().is_empty() || producer.chars().count() > 256 {
        return Err(err());
    }
    let suites = obj
        .get("suites")
        .and_then(Value::as_array)
        .ok_or_else(err)?;
    if suites.is_empty() || suites.len() > 4096 {
        return Err(err());
    }
    let mut seen_suites = BTreeSet::new();
    for item in suites {
        let sobj = item.as_object().ok_or_else(err)?;
        if !closed(
            sobj,
            &["suite", "status", "cases"],
            &["suite", "status", "cases"],
        ) {
            return Err(err());
        }
        let suite_name = sobj.get("suite").and_then(Value::as_str).ok_or_else(err)?;
        if suite_name.trim().is_empty() || !seen_suites.insert(suite_name) {
            return Err(err());
        }
        let status = sobj.get("status").and_then(Value::as_str).ok_or_else(err)?;
        if !matches!(status, "listed" | "skipped" | "unavailable") {
            return Err(err());
        }
        let cases = sobj
            .get("cases")
            .and_then(Value::as_array)
            .ok_or_else(err)?;
        let mut seen_cases = BTreeSet::new();
        for case in cases {
            let cobj = case.as_object().ok_or_else(err)?;
            if !closed(
                cobj,
                &["classname", "name", "ignored"],
                &["classname", "name", "ignored"],
            ) {
                return Err(err());
            }
            let classname = cobj
                .get("classname")
                .and_then(Value::as_str)
                .ok_or_else(err)?;
            let name = cobj.get("name").and_then(Value::as_str).ok_or_else(err)?;
            let ignored = cobj.get("ignored").and_then(Value::as_bool);
            if name.trim().is_empty() || ignored.is_none() || !seen_cases.insert((classname, name))
            {
                return Err(err());
            }
        }
    }
    Ok(())
}

fn gsn_identifier(s: Option<&str>) -> Option<&str> {
    s.filter(|v| {
        (1..=128).contains(&v.len())
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

fn gsn_element_id(s: Option<&str>) -> Option<&str> {
    s.filter(|v| {
        (1..=64).contains(&v.len())
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

fn gsn_text<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.len() <= MAX_GSN_TEXT)
}

fn gsn_portable_path(path: &str) -> bool {
    (1..=MAX_GSN_PATH).contains(&path.len())
        && path.split('/').all(|part| {
            part == ".."
                || (!part.is_empty()
                    && part != "."
                    && part.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'@' | b'+' | b'-')
                    }))
        })
}

fn gsn_digest(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(is_hex64)
}

fn gsn_class_admits(class: &str, kind: &str) -> bool {
    match class {
        "technical_check" => matches!(kind, "observed" | "formal" | "design"),
        "human_review" => kind == "review",
        "design_record" => matches!(kind, "design" | "research" | "synthetic"),
        _ => false,
    }
}

fn gsn_support_compatible(claim: Option<&str>, evidence: Option<&str>) -> bool {
    match claim {
        Some("observed") => evidence == Some("observed"),
        Some("formal") => evidence == Some("formal"),
        _ => true,
    }
}

fn gsn_claim_point(v: &Value) -> Option<(&str, &str)> {
    let obj = v
        .as_object()
        .filter(|o| closed(o, &["id", "confidence"], &["id", "confidence"]))?;
    Some((
        gsn_element_id(obj.get("id").and_then(Value::as_str))?,
        obj.get("confidence").and_then(Value::as_str)?,
    ))
}

#[expect(
    clippy::too_many_lines,
    reason = "J-COMPLEXITY: enforces the complete closed critx.assurance-case/2 structural contract"
)]
pub(crate) fn validate_assurance_case(v: &Value, size: usize) -> Result<()> {
    const KINDS: [&str; 8] = [
        "goal",
        "strategy",
        "solution",
        "context",
        "assumption",
        "justification",
        "away_goal",
        "module",
    ];
    const STATUSES: [&str; 6] = [
        "planned",
        "in_progress",
        "supported",
        "challenged",
        "unknown",
        "not_run",
    ];
    const CLAIM_KINDS: [&str; 4] = ["design_goal", "hypothesis", "observed", "formal"];
    const EVIDENCE_KINDS: [&str; 6] = [
        "research",
        "design",
        "observed",
        "formal",
        "synthetic",
        "review",
    ];
    const DIMENSIONS: [&str; 5] = [
        "schema_validated",
        "evidence_linked",
        "formally_proved",
        "observed_execution",
        "independently_reviewed",
    ];
    let err = || {
        invalid(
            "cert_assurance_case_schema",
            "check critx.assurance-case/2 header, nodes, links, evidence classes, and authority_boundary",
        )
    };
    if size > 4 * MIB {
        return Err(err());
    }
    let root = v.as_object().ok_or_else(err)?;
    if root.get("format").and_then(Value::as_str) != Some(FORMAT_ASSURANCE_CASE)
        || !closed(
            root,
            &["format", "case", "nodes", "links", "authority_boundary"],
            &["format", "case", "nodes", "links"],
        )
    {
        return Err(err());
    }
    if let Some(auth_val) = root.get("authority_boundary") {
        let auth = auth_val.as_object().ok_or_else(err)?;
        if !closed(
            auth,
            &["domain_acceptance", "external_authority"],
            &["domain_acceptance", "external_authority"],
        ) || auth.values().any(|val| val != &Value::Bool(false))
        {
            return Err(err());
        }
    }
    let header = root
        .get("case")
        .and_then(Value::as_object)
        .ok_or_else(err)?;
    if !closed(
        header,
        &["id", "title", "subject", "root_goal", "revision", "modules"],
        &["id", "title", "subject", "root_goal", "revision"],
    ) || gsn_identifier(header.get("id").and_then(Value::as_str)).is_none()
        || gsn_text(header, "title").is_none()
        || gsn_text(header, "subject").is_none()
    {
        return Err(err());
    }
    let revision = header
        .get("revision")
        .and_then(Value::as_object)
        .ok_or_else(err)?;
    let rev_ok = closed(
        revision,
        &["number", "predecessor_sha256"],
        &["number", "predecessor_sha256"],
    ) && match (
        revision.get("number").and_then(Value::as_u64),
        revision.get("predecessor_sha256"),
    ) {
        (Some(1), Some(Value::Null)) => true,
        (Some(n), Some(Value::String(d))) => n > 1 && gsn_digest(d),
        _ => false,
    };
    if !rev_ok {
        return Err(err());
    }
    let mut modules = BTreeSet::new();
    if let Some(mods_val) = header.get("modules") {
        let mods = mods_val.as_array().ok_or_else(err)?;
        for m in mods {
            let mobj = m.as_object().ok_or_else(err)?;
            if !closed(mobj, &["id", "title"], &["id", "title"])
                || gsn_text(mobj, "title").is_none()
            {
                return Err(err());
            }
            let mid = gsn_identifier(mobj.get("id").and_then(Value::as_str)).ok_or_else(err)?;
            if !modules.insert(mid) {
                return Err(err());
            }
        }
    }
    let nodes = root
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(err)?;
    let links = root
        .get("links")
        .and_then(Value::as_array)
        .ok_or_else(err)?;
    if nodes.is_empty() || nodes.len() > MAX_GSN_ITEMS || links.len() > MAX_GSN_ITEMS {
        return Err(err());
    }

    struct NodeMeta<'a> {
        kind: &'a str,
        claim: Option<&'a str>,
        evidence: Option<&'a str>,
    }
    let mut elements: BTreeMap<&str, NodeMeta<'_>> = BTreeMap::new();
    let mut node_points: Vec<(&str, &Value)> = Vec::new();
    for item in nodes {
        let node = item.as_object().ok_or_else(err)?;
        if !closed(
            node,
            &[
                "id",
                "kind",
                "statement",
                "module",
                "status",
                "undeveloped",
                "uninstantiated",
                "claim_kind",
                "pcx_claim",
                "evidence",
                "away",
                "defeated",
                "claim_point",
                "cites",
            ],
            &[
                "id",
                "kind",
                "statement",
                "status",
                "undeveloped",
                "uninstantiated",
            ],
        ) {
            return Err(err());
        }
        let id = gsn_element_id(node.get("id").and_then(Value::as_str)).ok_or_else(err)?;
        let kind = node
            .get("kind")
            .and_then(Value::as_str)
            .filter(|k| KINDS.contains(k))
            .ok_or_else(err)?;
        let status = node
            .get("status")
            .and_then(Value::as_str)
            .filter(|s| STATUSES.contains(s))
            .ok_or_else(err)?;
        let undeveloped = node
            .get("undeveloped")
            .and_then(Value::as_bool)
            .ok_or_else(err)?;
        let _uninstantiated = node
            .get("uninstantiated")
            .and_then(Value::as_bool)
            .ok_or_else(err)?;
        if gsn_text(node, "statement").is_none()
            || node.get("defeated").is_some_and(|d| !d.is_boolean())
        {
            return Err(err());
        }
        if let Some(m) = node.get("module")
            && !m.as_str().is_some_and(|mid| modules.contains(mid))
        {
            return Err(err());
        }
        if undeveloped && (!matches!(kind, "goal" | "strategy") || status == "supported") {
            return Err(err());
        }
        let is_goal = kind == "goal";
        let claim = node.get("claim_kind").and_then(Value::as_str);
        if is_goal != claim.is_some_and(|c| CLAIM_KINDS.contains(&c))
            || (!is_goal && node.contains_key("claim_kind"))
        {
            return Err(err());
        }
        if let Some(pcx) = node.get("pcx_claim")
            && (!is_goal || gsn_identifier(pcx.as_str()).is_none())
        {
            return Err(err());
        }
        let mut ev_kind_opt = None;
        match (kind, node.get("evidence")) {
            ("solution", Some(ev_val)) => {
                let ev = ev_val.as_object().ok_or_else(err)?;
                if !closed(
                    ev,
                    &["path", "sha256", "kind", "dimension", "class", "property"],
                    &["path", "sha256", "kind", "dimension", "class"],
                ) {
                    return Err(err());
                }
                let path = ev.get("path").and_then(Value::as_str).ok_or_else(err)?;
                let sha = ev.get("sha256").and_then(Value::as_str).ok_or_else(err)?;
                let ek = ev
                    .get("kind")
                    .and_then(Value::as_str)
                    .filter(|k| EVIDENCE_KINDS.contains(k))
                    .ok_or_else(err)?;
                let dim = ev
                    .get("dimension")
                    .and_then(Value::as_str)
                    .filter(|d| DIMENSIONS.contains(d))
                    .ok_or_else(err)?;
                let class = ev.get("class").and_then(Value::as_str).ok_or_else(err)?;
                let _ = dim;
                if !gsn_portable_path(path) || !gsn_digest(sha) || !gsn_class_admits(class, ek) {
                    return Err(err());
                }
                let prop = ev.get("property");
                let stated = prop
                    .and_then(Value::as_str)
                    .is_some_and(|t| !t.trim().is_empty() && t.len() <= MAX_GSN_TEXT);
                if (class == "technical_check") != stated || (prop.is_some() && !stated) {
                    return Err(err());
                }
                ev_kind_opt = Some(ek);
            }
            ("solution", None) | (_, Some(_)) => return Err(err()),
            _ => {}
        }
        match (kind, node.get("away")) {
            ("away_goal" | "module", Some(aw_val)) => {
                let aw = aw_val.as_object().ok_or_else(err)?;
                let mod_id = gsn_identifier(aw.get("module").and_then(Value::as_str));
                let goal_id = gsn_identifier(aw.get("goal").and_then(Value::as_str));
                let ok = mod_id.is_some()
                    && closed(aw, &["module", "goal"], &["module"])
                    && (kind == "module") != aw.contains_key("goal")
                    && (kind == "module" || goal_id.is_some());
                if !ok {
                    return Err(err());
                }
            }
            ("away_goal" | "module", None) | (_, Some(_)) => return Err(err()),
            _ => {}
        }
        match (kind, node.get("cites")) {
            ("context", Some(cites_val)) => {
                let cites = cites_val.as_array().ok_or_else(err)?;
                if !(1..=64).contains(&cites.len()) {
                    return Err(err());
                }
                for cite in cites {
                    let cobj = cite.as_object().ok_or_else(err)?;
                    if !closed(cobj, &["path", "sha256"], &["path", "sha256"])
                        || !cobj
                            .get("path")
                            .and_then(Value::as_str)
                            .is_some_and(gsn_portable_path)
                        || !cobj
                            .get("sha256")
                            .and_then(Value::as_str)
                            .is_some_and(gsn_digest)
                    {
                        return Err(err());
                    }
                }
            }
            (_, Some(_)) => return Err(err()),
            _ => {}
        }
        if let Some(pt) = node.get("claim_point") {
            if !matches!(kind, "solution" | "context") {
                return Err(err());
            }
            node_points.push((id, pt));
        }
        if elements
            .insert(
                id,
                NodeMeta {
                    kind,
                    claim,
                    evidence: ev_kind_opt,
                },
            )
            .is_some()
        {
            return Err(err());
        }
    }
    let root_goal = header
        .get("root_goal")
        .and_then(Value::as_str)
        .ok_or_else(err)?;
    if elements.get(root_goal).is_none_or(|n| n.kind != "goal") {
        return Err(err());
    }
    let names_confidence = |conf: &str| {
        elements
            .get(conf)
            .is_some_and(|n| (n.kind == "goal" && conf != root_goal) || n.kind == "away_goal")
    };
    let mut point_ids = BTreeSet::new();
    for (_, pt_val) in &node_points {
        let (pid, conf) = gsn_claim_point(pt_val).ok_or_else(err)?;
        if !names_confidence(conf) || !point_ids.insert(pid) {
            return Err(err());
        }
    }

    let mut link_ids = BTreeSet::new();
    let mut parsed_links = Vec::with_capacity(links.len());
    for item in links {
        let lobj = item.as_object().ok_or_else(err)?;
        if !closed(
            lobj,
            &["id", "kind", "from", "to", "defeated", "claim_point"],
            &["id", "kind", "from", "to"],
        ) || lobj.get("defeated").is_some_and(|d| !d.is_boolean())
        {
            return Err(err());
        }
        let lid = gsn_element_id(lobj.get("id").and_then(Value::as_str)).ok_or_else(err)?;
        let lkind = lobj.get("kind").and_then(Value::as_str).ok_or_else(err)?;
        let lfrom = lobj.get("from").and_then(Value::as_str).ok_or_else(err)?;
        let lto = lobj.get("to").and_then(Value::as_str).ok_or_else(err)?;
        if elements.contains_key(lid) || !link_ids.insert(lid) {
            return Err(err());
        }
        parsed_links.push((lid, lkind, lfrom, lto, lobj.get("claim_point")));
    }

    let mut pairs = BTreeSet::new();
    let mut link_point_owners: BTreeMap<&str, &str> = BTreeMap::new();
    for &(lid, lkind, lfrom, lto, cp) in &parsed_links {
        if lkind == "challenges" {
            if cp.is_some() {
                return Err(err());
            }
            let src_ok = elements
                .get(lfrom)
                .is_some_and(|s| matches!(s.kind, "goal" | "away_goal" | "solution"));
            let tgt_ok = (lto != lfrom && elements.contains_key(lto))
                || (lto != lid && link_ids.contains(lto) && !elements.contains_key(lto));
            if !src_ok || !tgt_ok {
                return Err(err());
            }
        } else {
            let (Some(src), Some(tgt)) = (elements.get(lfrom), elements.get(lto)) else {
                return Err(err());
            };
            let admissible = match lkind {
                "supported_by" => match src.kind {
                    "goal" => matches!(
                        tgt.kind,
                        "goal" | "strategy" | "solution" | "away_goal" | "module"
                    ),
                    "strategy" => matches!(tgt.kind, "goal" | "away_goal"),
                    _ => false,
                },
                "in_context_of" => {
                    matches!(src.kind, "goal" | "strategy")
                        && matches!(
                            tgt.kind,
                            "context" | "assumption" | "justification" | "away_goal" | "module"
                        )
                }
                _ => false,
            };
            if !admissible
                || (lkind == "supported_by"
                    && src.kind == "goal"
                    && tgt.kind == "solution"
                    && !gsn_support_compatible(src.claim, tgt.evidence))
            {
                return Err(err());
            }
            if let Some(cp_val) = cp {
                let (pid, conf) = gsn_claim_point(cp_val).ok_or_else(err)?;
                if !names_confidence(conf) || point_ids.contains(pid) {
                    return Err(err());
                }
                if lkind == "supported_by" && src.kind == "strategy" {
                    return Err(err());
                }
                if let Some(&prev_owner) = link_point_owners.get(pid) {
                    if lkind != "supported_by" || prev_owner != lfrom {
                        return Err(err());
                    }
                } else {
                    link_point_owners
                        .insert(pid, if lkind == "supported_by" { lfrom } else { lid });
                }
            }
        }
        if !pairs.insert((lkind, lfrom, lto)) {
            return Err(err());
        }
    }
    Ok(())
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_exam_key(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s.as_bytes(), [b'A'..=b'Z' | b'a'..=b'z', b':', ..])
        && !s.contains('\\')
        && !s.chars().any(|c| {
            ('\u{0000}'..='\u{001f}').contains(&c) || ('\u{007f}'..='\u{009f}').contains(&c)
        })
        && s.split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn is_exam_format_name(s: &str) -> bool {
    if s.is_empty()
        || s.chars().any(|c| {
            c.is_whitespace()
                || ('\u{0000}'..='\u{001f}').contains(&c)
                || ('\u{007f}'..='\u{009f}').contains(&c)
        })
    {
        return false;
    }
    s.strip_prefix("critx.").is_none_or(|rest| {
        rest == "native-test.lab-enrollment/1"
            || rest.split_once('/').is_some_and(|(slug, num)| {
                slug.starts_with(|c: char| c.is_ascii_lowercase())
                    && slug.split('-').all(|part| {
                        !part.is_empty()
                            && part
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                    })
                    && !num.is_empty()
                    && !num.starts_with('0')
                    && num.bytes().all(|b| b.is_ascii_digit())
            })
    })
}

fn valid_bytes_ref(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    closed(
        obj,
        &["byte_len", "key", "sha256"],
        &["byte_len", "key", "sha256"],
    ) && obj.get("byte_len").is_some_and(Value::is_u64)
        && obj
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(is_exam_key)
        && obj
            .get("sha256")
            .and_then(Value::as_str)
            .is_some_and(is_hex64)
}

fn valid_record_ref(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    closed(
        obj,
        &["byte_len", "key", "sha256", "format"],
        &["byte_len", "key", "sha256", "format"],
    ) && obj.get("byte_len").is_some_and(Value::is_u64)
        && obj
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(is_exam_key)
        && obj
            .get("sha256")
            .and_then(Value::as_str)
            .is_some_and(is_hex64)
        && obj
            .get("format")
            .and_then(Value::as_str)
            .is_some_and(is_exam_format_name)
}

fn valid_nullable_ref(v: &Value) -> bool {
    v.is_null() || valid_record_ref(v)
}

fn valid_exam_context(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    closed(
        obj,
        &[
            "profile",
            "guidelines",
            "rules",
            "catalog",
            "risk_class",
            "rigor",
            "release_type",
            "triggers",
        ],
        &[
            "profile",
            "guidelines",
            "rules",
            "catalog",
            "risk_class",
            "rigor",
            "release_type",
            "triggers",
        ],
    ) && obj.get("profile").is_some_and(valid_record_ref)
        && obj.get("guidelines").is_some_and(valid_bytes_ref)
        && obj
            .get("rules")
            .and_then(Value::as_array)
            .is_some_and(|xs| xs.iter().all(valid_bytes_ref))
        && obj
            .get("catalog")
            .and_then(Value::as_array)
            .is_some_and(|xs| xs.iter().all(valid_bytes_ref))
        && matches!(
            obj.get("risk_class").and_then(Value::as_str),
            Some("routine" | "consequential" | "severe")
        )
        && matches!(
            obj.get("rigor").and_then(Value::as_str),
            Some(
                "exploratory"
                    | "scope_limited"
                    | "prototype"
                    | "engineered"
                    | "release_grade"
                    | "critical"
            )
        )
        && matches!(
            obj.get("release_type").and_then(Value::as_str),
            Some("development" | "candidate" | "release")
        )
        && obj
            .get("triggers")
            .and_then(Value::as_array)
            .is_some_and(|xs| xs.iter().all(Value::is_string))
}

fn valid_exam_basis(v: &Value) -> bool {
    if v.as_str() == Some("standalone") {
        return true;
    }
    let Some(obj) = v.as_object() else {
        return false;
    };
    if closed(obj, &["plan"], &["plan"]) {
        return obj.get("plan").is_some_and(valid_record_ref);
    }
    if closed(obj, &["context"], &["context"]) {
        return obj.get("context").is_some_and(valid_exam_context);
    }
    false
}

fn valid_exam_check_entry(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    if !closed(
        obj,
        &["subject", "check", "inputs"],
        &["subject", "check", "inputs"],
    ) || !obj.get("subject").is_some_and(valid_bytes_ref)
        || !obj.get("inputs").is_some_and(valid_record_ref)
    {
        return false;
    }
    let Some(chk) = obj.get("check").and_then(Value::as_object) else {
        return false;
    };
    closed(
        chk,
        &["id", "definition", "mapping", "policy", "predicate"],
        &["id", "definition", "policy", "predicate"],
    ) && chk.get("id").is_some_and(Value::is_string)
        && chk.get("definition").is_some_and(valid_bytes_ref)
        && chk.get("mapping").is_none_or(valid_bytes_ref)
        && chk.get("policy").is_some_and(valid_record_ref)
        && chk.get("predicate").is_some_and(Value::is_string)
}

fn is_exam_gsn_id(s: &str) -> bool {
    let valid_local = |p: &str| {
        (1..=64).contains(&p.len())
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    if let Some((module, local)) = s.split_once(':') {
        (1..=64).contains(&module.len())
            && module
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic())
            && module
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && valid_local(local)
    } else {
        valid_local(s)
    }
}

fn valid_exam_options(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    if let Some(acc) = obj.get("assurance_case_check") {
        let Some(aobj) = acc.as_object() else {
            return false;
        };
        if !closed(aobj, &["reader", "limits"], &["reader", "limits"])
            || aobj.get("reader").and_then(Value::as_str) != Some(FORMAT_ASSURANCE_CASE)
        {
            return false;
        }
        let Some(lobj) = aobj.get("limits").and_then(Value::as_object) else {
            return false;
        };
        for req in [
            "max_case_bytes",
            "max_single_container_entries",
            "max_bindings",
            "max_output_bytes",
        ] {
            if !lobj.contains_key(req) {
                return false;
            }
        }
        if !lobj.values().all(|n| n.as_u64().is_some_and(|x| x >= 1)) {
            return false;
        }
    }
    if let Some(gsn) = obj.get("gsn") {
        let Some(gobj) = gsn.as_object() else {
            return false;
        };
        let Some(status) = gobj.get("status").and_then(Value::as_str) else {
            return false;
        };
        if !gobj
            .get("selector")
            .and_then(Value::as_str)
            .is_some_and(is_exam_gsn_id)
            || !matches!(
                gobj.get("reader").and_then(Value::as_str),
                Some("critx.assurance-case/2" | "critx.assurance-set/1")
            )
        {
            return false;
        }
        match status {
            "examined" => {
                if !gobj.get("case").is_some_and(Value::is_string)
                    || !gobj
                        .get("root")
                        .and_then(Value::as_str)
                        .is_some_and(is_exam_gsn_id)
                    || !gobj
                        .get("dependencies")
                        .and_then(Value::as_array)
                        .is_some_and(|xs| xs.iter().all(|x| x.as_str().is_some_and(is_exam_gsn_id)))
                    || !gobj
                        .get("affected")
                        .and_then(Value::as_array)
                        .is_some_and(|xs| xs.iter().all(|x| x.as_str().is_some_and(is_exam_gsn_id)))
                    || !gobj
                        .get("items")
                        .and_then(Value::as_object)
                        .is_some_and(|items| {
                            items.iter().all(|(k, item)| {
                                is_exam_gsn_id(k)
                                    && item.as_object().is_some_and(|io| {
                                        io.get("kind").is_some_and(Value::is_string)
                                            && (io.contains_key("structural_support")
                                                != (io.contains_key("challenge_status")
                                                    && io.contains_key("from")
                                                    && io.contains_key("to")))
                                    })
                            })
                        })
                {
                    return false;
                }
            }
            "unexamined" => {
                if !gobj.get("reason").is_some_and(Value::is_string) || gobj.contains_key("items") {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn valid_obligation(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    if !closed(
        obj,
        &[
            "criterion",
            "check",
            "target",
            "required",
            "outcome",
            "reason",
            "judged",
            "finding",
            "evidence",
        ],
        &[
            "criterion",
            "check",
            "target",
            "required",
            "outcome",
            "reason",
            "evidence",
        ],
    ) {
        return false;
    }
    let non_empty = |k: &str| {
        obj.get(k)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    };
    if !non_empty("criterion")
        || !obj.get("check").is_some_and(|c| c.is_null() || c.is_u64())
        || !non_empty("target")
        || !obj.get("required").is_some_and(Value::is_boolean)
        || !matches!(
            obj.get("outcome").and_then(Value::as_str),
            Some("pass" | "fail" | "unknown" | "not_checked")
        )
        || !non_empty("reason")
    {
        return false;
    }
    let Some(evidence) = obj.get("evidence").and_then(Value::as_array) else {
        return false;
    };
    if !evidence.iter().all(valid_bytes_ref) {
        return false;
    }
    if let Some(judged_val) = obj.get("judged") {
        let Some(jobj) = judged_val.as_object() else {
            return false;
        };
        if !closed(jobj, &["unit", "user"], &["unit", "user"])
            || !jobj
                .get("unit")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            || !jobj
                .get("user")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            || obj.contains_key("finding")
            || obj.get("criterion").and_then(Value::as_str) != Some("packet-review")
            || obj.get("outcome").and_then(Value::as_str) != Some("pass")
            || obj.get("reason").and_then(Value::as_str) != Some("current_clean_judgement")
            || evidence.len() != 2
            || evidence.first() == evidence.get(1)
        {
            return false;
        }
    }
    if let Some(finding_val) = obj.get("finding") {
        let Some(fobj) = finding_val.as_object() else {
            return false;
        };
        if !closed(
            fobj,
            &[
                "unit",
                "cites",
                "origin",
                "severity",
                "text",
                "disposition",
                "closed",
                "orphaned",
                "rejecting_actor",
                "entitled",
            ],
            &[
                "unit",
                "cites",
                "origin",
                "severity",
                "text",
                "disposition",
                "closed",
                "orphaned",
                "rejecting_actor",
                "entitled",
            ],
        ) || !fobj
            .get("unit")
            .is_some_and(|u| u.is_null() || u.is_string())
            || !fobj
                .get("cites")
                .and_then(Value::as_array)
                .is_some_and(|xs| xs.iter().all(Value::is_string))
            || !fobj.get("origin").is_some_and(Value::is_string)
            || !matches!(
                fobj.get("severity").and_then(Value::as_str),
                Some("blocking" | "major" | "minor" | "info")
            )
            || !fobj.get("text").is_some_and(Value::is_string)
            || !fobj.get("disposition").is_some_and(Value::is_string)
            || !fobj.get("closed").is_some_and(Value::is_boolean)
            || !fobj.get("orphaned").is_some_and(Value::is_boolean)
            || !fobj
                .get("rejecting_actor")
                .is_some_and(|a| a.is_null() || a.is_string())
            || !fobj.get("entitled").is_some_and(Value::is_boolean)
        {
            return false;
        }
    }
    true
}

pub(crate) fn validate_examination(v: &Value, size: usize) -> Result<()> {
    let err = || {
        invalid(
            "cert_examination_schema",
            "check critx.examination/1 closed fields, purpose, basis, bindings, and obligations",
        )
    };
    if size > 64 * MIB {
        return Err(err());
    }
    let obj = v.as_object().ok_or_else(err)?;
    let required = [
        "format",
        "purpose",
        "basis",
        "profile",
        "policy",
        "checks",
        "subjects",
        "inventory",
        "expected",
        "options",
        "readers",
        "checker",
        "obligations",
    ];
    if !closed(obj, &required, &required)
        || obj.get("format").and_then(Value::as_str) != Some(FORMAT_EXAMINATION)
        || !matches!(
            obj.get("purpose").and_then(Value::as_str),
            Some("audit" | "report" | "assess" | "analyze" | "validate" | "verify" | "test")
        )
        || !obj.get("basis").is_some_and(valid_exam_basis)
        || !obj.get("profile").is_some_and(valid_nullable_ref)
        || !obj.get("policy").is_some_and(valid_nullable_ref)
        || !obj.get("inventory").is_some_and(valid_nullable_ref)
        || !obj
            .get("checks")
            .and_then(Value::as_array)
            .is_some_and(|xs| xs.iter().all(valid_exam_check_entry))
        || !obj
            .get("subjects")
            .and_then(Value::as_array)
            .is_some_and(|xs| xs.iter().all(valid_bytes_ref))
        || !obj
            .get("expected")
            .and_then(Value::as_array)
            .is_some_and(|xs| {
                xs.iter().all(|e| {
                    e.as_object().is_some_and(|eo| {
                        closed(eo, &["id", "binding"], &["id", "binding"])
                            && eo.get("id").is_some_and(Value::is_string)
                            && eo
                                .get("binding")
                                .is_some_and(|b| b.is_null() || valid_bytes_ref(b))
                    })
                })
            })
        || !obj.get("options").is_some_and(valid_exam_options)
        || !obj
            .get("readers")
            .and_then(Value::as_array)
            .is_some_and(|xs| {
                xs.iter().all(|r| {
                    r.as_object().is_some_and(|ro| {
                        closed(ro, &["id", "version", "build"], &["id", "version", "build"])
                            && ro.get("id").is_some_and(Value::is_string)
                            && ro.get("version").is_some_and(Value::is_string)
                            && ro.get("build").is_some_and(Value::is_string)
                    })
                })
            })
        || !obj.get("checker").is_some_and(Value::is_string)
        || !obj
            .get("obligations")
            .and_then(Value::as_array)
            .is_some_and(|xs| xs.iter().all(valid_obligation))
    {
        return Err(err());
    }
    Ok(())
}

pub(crate) fn validate_profile(profile: Profile, v: &Value, size: usize) -> Result<()> {
    let fmt = v.get("format").and_then(Value::as_str).unwrap_or_default();
    match profile {
        Profile::CertPolicy => {
            if fmt != FORMAT_POLICY {
                return Err(invalid(
                    "cert_format",
                    "select cert-policy for critx-cert-policy/1 documents",
                ));
            }
            validate_policy(v, size)
        }
        Profile::CertTestDiscovery => {
            if fmt != FORMAT_TEST_DISCOVERY {
                return Err(invalid(
                    "cert_format",
                    "select test-discovery for critx.test-discovery/1 documents",
                ));
            }
            validate_test_discovery(v, size)
        }
        Profile::CertAssuranceCase => {
            if fmt != FORMAT_ASSURANCE_CASE {
                return Err(invalid(
                    "cert_format",
                    "select assurance-case for critx.assurance-case/2 documents",
                ));
            }
            validate_assurance_case(v, size)
        }
        Profile::CertExamination => {
            if fmt != FORMAT_EXAMINATION {
                return Err(invalid(
                    "cert_format",
                    "select examination for critx.examination/1 documents",
                ));
            }
            validate_examination(v, size)
        }
        _ => Err(invalid(
            "cert_format",
            "unsupported CritX CERT profile selection",
        )),
    }
}
