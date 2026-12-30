// SPDX-License-Identifier: Apache-2.0
#![expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: immutable serde_json::Value field reads return null for absent keys after closed-shape validation"
)]
use super::{
    BTreeMap, BTreeSet, INVENTORY, PLAN, Result, V, array, distinct, has, invalid, json, num,
    ordered, shape, string, unique,
};

pub(super) fn bindings(v: &V) -> Result<Vec<V>> {
    let t = &v["trace_summary"];
    let current = v["format"] == super::ADD;
    let graph = if current {
        super::GRAPH
    } else {
        "critx.repo-graph/1"
    };
    if num(&v["revision"]) == 0
        || num(&t["implemented_count"]) > num(&t["requirements_total"])
        || num(&t["verified_count"]) > num(&t["requirements_total"])
        || !ordered(&v["gates"], "rule_id")
    {
        return Err(invalid());
    }
    let mut keys = BTreeMap::new();
    let mut insert = |row: &V, role: Option<String>| -> Result<()> {
        let key = string(&row["key"]).to_owned();
        let fingerprint = (num(&row["byte_len"]), string(&row["sha256"]).to_owned());
        let (before, bound) = keys
            .entry(key)
            .or_insert_with(|| (fingerprint.clone(), None));
        if *before != fingerprint || role.is_some() && bound.is_some() && role != *bound {
            return Err(invalid());
        }
        if role.is_some() {
            *bound = role;
        }
        Ok(())
    };
    insert(&v["guidelines_lock"], Some(String::new()))?;
    for (field, formats) in [
        (
            "assurance_case",
            &["critx.assurance-case/2", "critx.assurance-set/1"][..],
        ),
        ("repo_graph", &[graph]),
        ("repo_graph_overlay", &[super::OVERLAY]),
        ("repo_graph_forge", &["critx.repo-graph-forge/1"]),
        ("infra_inventory", &[INVENTORY]),
        ("reviews", &["critx.review/1", "critx.critic-verdict/1"]),
        ("transformations", &[]),
    ] {
        let Some(value) = v.get(field) else { continue };
        if !ordered(value, "key") {
            return Err(invalid());
        }
        for r in value
            .as_array()
            .map_or_else(|| std::slice::from_ref(value), Vec::as_slice)
        {
            let f = string(&r["format"]);
            if !formats.is_empty() && !formats.contains(&f) {
                return Err(invalid());
            }
            insert(r, Some(f.to_owned()))?;
        }
    }
    for g in array(&v["gates"]) {
        if !ordered(&g["evidence"], "key")
            || !current && g["status"] == "deferred" && string(&g["note"]).len() > 512
            || current
                && g["status"] == "pass"
                && g["rule_id"] == "CX-ADD-GRAPH-IMPACT"
                && (num(&t["requirements_total"]) == 0
                    || t["implemented_count"] != t["requirements_total"]
                    || t["verified_count"] != t["requirements_total"])
        {
            return Err(invalid());
        }
        for b in array(&g["evidence"]) {
            insert(b, None)?;
        }
    }
    Ok(keys
        .into_iter()
        .map(|(key, ((n, h), _))| json!({"key":key,"byte_len":n,"sha256":h}))
        .collect())
}
// Closed shapes and the parser's depth bound precede this walk. Borrow
// the bindings during admission and materialize entries only for projection.
type Originals<'a> = BTreeMap<&'a str, (u64, &'a str)>;

fn originals(record: &V) -> Result<Originals<'_>> {
    fn visit<'a>(v: &'a V, keys: &mut Originals<'a>) -> Result<()> {
        match v {
            V::Object(fields) if has(v, "key") && has(v, "sha256") && has(v, "byte_len") => {
                if fields
                    .keys()
                    .any(|k| !matches!(k.as_str(), "key" | "sha256" | "byte_len" | "format"))
                {
                    return Err(invalid());
                }
                let key = v["key"].as_str().ok_or_else(invalid)?;
                let binding = (
                    v["byte_len"].as_u64().ok_or_else(invalid)?,
                    v["sha256"].as_str().ok_or_else(invalid)?,
                );
                if key.len() > 512
                    || binding.1.len() != 64
                    || keys
                        .insert(key, binding)
                        .is_some_and(|prior| prior != binding)
                    || keys.len() > 4096
                {
                    return Err(invalid());
                }
            }
            V::Object(fields) => {
                for child in fields.values() {
                    visit(child, keys)?;
                }
            }
            V::Array(values) => {
                for child in values {
                    visit(child, keys)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    let mut keys = BTreeMap::new();
    // The inventory describes the originals. It cannot itself be an entry.
    // These closed shapes contain byte bindings only at the declared sites.
    if matches!(
        string(&record["format"]),
        super::RECIPE | super::MEASUREMENT | super::EQUIVALENCE
    ) {
        for (field, child) in record.as_object().ok_or_else(invalid)? {
            if field != "inventory" {
                visit(child, &mut keys)?;
            }
        }
        if keys.contains_key(string(&record["inventory"]["key"])) {
            return Err(invalid());
        }
    } else {
        visit(record, &mut keys)?;
        if keys.is_empty() {
            return Err(invalid());
        }
    }
    Ok(keys)
}

pub(super) fn artifacts(record: &V) -> Result<Vec<V>> {
    Ok(originals(record)?
        .into_iter()
        .map(|(key, (byte_len, sha256))| json!({"key":key,"byte_len":byte_len,"sha256":sha256}))
        .collect())
}

fn text(v: &V) -> bool {
    !string(v).trim().is_empty()
}
// Foundation Key::check_destination also rejects device names, short-name
// aliases and components that lose their suffix on a Windows destination.
fn destination(path: &str) -> bool {
    path.split('/').all(|part| {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let device = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| {
                matches!(n, "¹" | "²" | "³")
                    || n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit())
            });
        !device
            && !part.ends_with(['.', ' '])
            && !part.contains([':', '*', '?', '"', '<', '>', '|'])
            && !stem
                .rsplit_once('~')
                .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

pub(super) fn evidence(v: &V) -> bool {
    if originals(v).is_err() {
        return false;
    }
    match string(&v["format"]) {
        super::RECIPE => {
            let steps = &v["steps"];
            unique(steps, "id")
                && array(steps).iter().all(|step| {
                    let outputs = &step["outputs"];
                    let recorded = array(outputs).iter().filter(|o| has(o, "recorded")).count();
                    ordered(&step["inputs"], "key")
                        && array(&step["inputs"]).len() + recorded <= 1024
                        && array(&step["tool"]["env_allowlist"])
                            .iter()
                            .map(string)
                            .is_sorted_by(|a, b| a < b)
                        && unique(outputs, "role")
                        && unique(outputs, "output_relpath")
                        && array(outputs)
                            .iter()
                            .all(|o| destination(string(&o["output_relpath"])))
                })
        }
        super::MEASUREMENT => {
            let samples = &v["samples"];
            let seq = &samples["sequence_column"];
            let time = &samples["timestamp_column"];
            seq != time
                && unique(&v["channels"], "id")
                && array(&v["channels"]).iter().all(|ch| {
                    &ch["column"] != seq
                        && &ch["column"] != time
                        && ch["min_value"]
                            .as_i64()
                            .zip(ch["max_value"].as_i64())
                            .is_none_or(|(lo, hi)| lo <= hi)
                })
        }
        super::EQUIVALENCE => {
            let a = &v["uninstrumented_artifact"];
            let b = &v["instrumented_artifact"];
            a["key"] != b["key"]
                && a["sha256"] != b["sha256"]
                && v["uninstrumented_trace"]["key"] != v["instrumented_trace"]["key"]
        }
        _ => false,
    }
}
fn criterion(s: &str) -> bool {
    let numbered =
        |s: &str| !s.is_empty() && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit());
    s.strip_prefix("AC-").is_some_and(numbered)
        || s.strip_prefix("REQ-")
            .and_then(|s| s.split_once('-'))
            .is_some_and(|(unit, n)| {
                unit.starts_with(|c: char| c.is_ascii_uppercase())
                    && unit
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                    && numbered(n)
            })
}
fn context(c: &V) -> bool {
    let rules: BTreeSet<_> = array(&c["rules"])
        .iter()
        .map(|b| string(&b["key"]))
        .collect();
    (c["release_type"] != "release" || c["risk_class"] == "severe")
        && array(&c["catalog"])
            .iter()
            .all(|b| !rules.contains(string(&b["key"])))
}
fn graph(v: &V, outputs: &BTreeSet<&str>) -> bool {
    let mut remaining = BTreeMap::new();
    let mut users: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut ready = Vec::new();
    for row in array(v) {
        let key = string(&row["output"]);
        let needs = array(&row["needs"]);
        if !text(&row["owner"])
            || !text(&row["recovery"])
            || !outputs.contains(key)
            || remaining.insert(key, needs.len()).is_some()
        {
            return false;
        }
        if needs.is_empty() {
            ready.push(key);
        }
        for dep in needs {
            users.entry(string(dep)).or_default().push(key);
        }
    }
    while let Some(k) = ready.pop() {
        remaining.remove(k);
        for dep in users.remove(k).unwrap_or_default() {
            if let Some(n) = remaining.get_mut(dep) {
                *n -= 1;
                if *n == 0 {
                    ready.push(dep);
                }
            }
        }
    }
    remaining.is_empty()
}
fn plan(v: &V) -> bool {
    let scope = &v["scope"];
    let subjects: BTreeSet<_> = array(&scope["subjects"])
        .iter()
        .map(|b| string(&b["key"]))
        .collect();
    let outputs: BTreeSet<_> = array(&scope["outputs"]).iter().map(string).collect();
    if !context(&v["context"])
        || (num(&v["revision"]) > 1) != has(v, "predecessor")
        || !text(&v["objective"])
        || !text(&v["domain_owner"])
        || subjects.len() != array(&scope["subjects"]).len()
        || outputs.len() != array(&scope["outputs"]).len()
        || !unique(&v["criteria"], "id")
        || !graph(&v["orchestration"], &outputs)
    {
        return false;
    }
    for c in array(&v["criteria"]) {
        let subject = string(&c["subject"]);
        if !criterion(string(&c["id"]))
            || !subjects.contains(subject) && !outputs.contains(subject)
            || !unique(&c["checks"], "id")
            || c["basis"] != "evidence" && !array(&c["checks"]).is_empty()
        {
            return false;
        }
        let claim = &c["claim"];
        if has(claim, "property")
            && (!text(&claim["property"])
                || !text(&claim["domain"])
                || array(&claim["targets"]).is_empty()
                || !array(&claim["targets"]).iter().all(text))
        {
            return false;
        }
    }
    if let Some(r) = v.get("release") {
        let mut roles = BTreeSet::new();
        if !has(v, "cells")
            || !text(&r["scope"])
            || (r["scope"] == "combined") != has(r, "train")
            || !["candidate", "argument", "train"]
                .iter()
                .filter_map(|k| r.get(k))
                .map(string)
                .all(|x| outputs.contains(x) && roles.insert(x))
        {
            return false;
        }
    }
    unique(&v["cells"], "id")
        && array(&v["cells"]).iter().all(|c| {
            !array(&c["units"]).is_empty() && distinct(array(&c["units"]).iter().map(string))
        })
}
fn decision(v: &V) -> bool {
    let prior = has(v, "predecessor");
    if num(&v["revision"]) > 2
        || prior != (v["revision"] == 2)
        || prior != has(v, "owner_input")
        || !text(&v["reason"])
    {
        return false;
    }
    let mut outcomes = BTreeSet::new();
    let Some(rows) = v["results"].as_object() else {
        return false;
    };
    for (id, row) in rows {
        let status = string(&row["status"]);
        if !criterion(id)
            || status == "accepted_on_evidence"
                && !array(&row["support"])
                    .iter()
                    .any(|r| r["format"] == "critx.examination/1")
            || matches!(status, "accepted_by_owner" | "rejected_by_owner") && !prior
        {
            return false;
        }
        outcomes.insert(status);
    }
    match string(&v["state"]) {
        "fulfilled" => outcomes
            .iter()
            .all(|s| matches!(*s, "accepted_on_evidence" | "accepted_by_owner")),
        "awaiting_acceptance" => {
            outcomes.contains("pending")
                && !outcomes.contains("unmet")
                && !outcomes.contains("rejected_by_owner")
        }
        "rejected" => {
            outcomes.contains("rejected_by_owner")
                && !outcomes.contains("pending")
                && !outcomes.contains("unmet")
        }
        _ => !prior,
    }
}
fn release(v: &V) -> bool {
    let time = |k: &str| shape::utc(string(&v[k]));
    let terms = &v["corrections"];
    let matches = array(&terms["matches"]);
    v["description"]["format"] == "critx.release-description/1"
        && v["candidate"]["format"] == INVENTORY
        && v["decision"]["format"] == "critx.decision/1"
        && v["argument"]["format"] == "critx.assurance-case/2"
        && (!has(v, "train")
            || matches!(
                string(&v["train"]["format"]),
                "critx.release-train/1" | "critx.release-train/2"
            ))
        && shape::id(string(&v["round"]))
        && text(&v["authority"])
        && text(&v["instruction"])
        && (!has(v, "session") || shape::id(string(&v["session"])))
        && ["said_at", "answered_at", "expires"].iter().all(|k| {
            let s = string(&v[k]);
            !s.contains('.') || !s.ends_with("0Z")
        })
        && time("said_at") <= time("answered_at")
        && (!has(v, "expires") || time("expires") >= time("answered_at"))
        && ordered(&v["members"], "step")
        && array(&v["members"])
            .iter()
            .all(|m| shape::id(string(&m["step"])) && ordered(&m["entries"], "key"))
        && (!has(terms, "clause") || shape::id(string(&terms["clause"])))
        && matches.iter().all(|m| {
            ["change", "step", "destination", "audience"]
                .iter()
                .all(|k| shape::id(string(&m[k])))
                && array(&v["members"]).iter().any(|r| r["step"] == m["step"])
                && shape::version(string(&m["version"]), false)
        })
        && matches
            .iter()
            .map(|m| {
                ["change", "step", "version", "destination", "audience"].map(|k| string(&m[k]))
            })
            .is_sorted_by(|a, b| a < b)
}
fn proof(v: &V) -> bool {
    let e = &v["execution"];
    let refs = array(&v["assumptions"]);
    ["assumptions", "inputs", "outputs", "logs"]
        .iter()
        .all(|k| unique(&v[k], "id"))
        && unique(&e["bounds"], "id")
        && unique(&e["assumptions_checked"], "id")
        && distinct(array(&v["theorems"]).iter().map(string))
        && array(&e["assumptions_checked"])
            .iter()
            .all(|r| refs.contains(r))
        && (e["completed_at_ms"].is_null()
            || num(&e["completed_at_ms"]) >= num(&e["started_at_ms"]))
}
pub(super) fn valid(v: &V) -> bool {
    let format = string(&v["format"]);
    if has(v, "work_id")
        && (!["work_id", "id"]
            .iter()
            .all(|k| shape::id(string(&v[k])) && !matches!(string(&v[k]), "." | ".."))
            || num(&v["revision"]) == 0)
    {
        return false;
    }
    match format {
        PLAN => plan(v),
        "critx.profile/1" => {
            let name = string(&v["name"]);
            name.starts_with(|c: char| c.is_ascii_lowercase())
                && name.split('-').all(|w| {
                    !w.is_empty()
                        && w.bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                })
                && shape::version(string(&v["version"]), false)
                && (has(v, "extends")
                    || has(v, "steps")
                        && ["risk_class", "rigor", "release_type"]
                            .iter()
                            .all(|k| has(&v["defaults"], k)))
                && array(&v["deferrals"]).iter().all(|d| {
                    !array(&d["scope"]).is_empty()
                        && ["activity", "reason", "target_release", "trigger"]
                            .iter()
                            .all(|k| text(&d[k]))
                })
        }
        "critx.run/1" => {
            let planned = has(v, "plan");
            v["revision"] == 1
                && planned != has(v, "context")
                && context(&v["context"])
                && (!planned || !has(v, "requirements") && !has(v, "subjects"))
                && has(v, "cell_id") == has(v, "stage_id")
                && (!has(v, "dispatch_basis") || planned)
                && unique(&v["outputs"], "key")
                && if v["role"] == "delegate" {
                    !array(&v["native"]).is_empty()
                } else {
                    has(v, "selection")
                        && (!matches!(string(&v["outcome"]), "completed" | "failed")
                            || has(v, "tool_receipt"))
                }
        }
        "critx.decision/1" => decision(v),
        "critx.critic-verdict/1" => {
            v["revision"] == 1
                && unique(&v["findings"], "id")
                && (v["verdict"] == "approve" || !array(&v["findings"]).is_empty())
        }
        "critx.release-authorization/1" => {
            v["revision"] == 1
                && text(&v["owner"])
                && ["action", "destination", "audience"]
                    .iter()
                    .all(|k| text(&v["effect"][k]))
        }
        "critx.release-authorization/2" => release(v),
        "critx-proof-receipt/1" => proof(v),
        "critx.review/1" => {
            super::review::valid(v)
                && v["profile"]["format"] == "critx.profile/1"
                && (!has(&v["scope"], "plan") || v["scope"]["plan"]["format"] == PLAN)
                && [
                    "actors",
                    "origins",
                    "units",
                    "remarks",
                    "comments",
                    "proposals",
                    "dispositions",
                    "edits",
                ]
                .iter()
                .all(|k| {
                    unique(&v[k], "id") && array(&v[k]).iter().all(|x| shape::id(string(&x["id"])))
                })
                && unique(&v["evidence"], "key")
                && ["criteria", "subjects"]
                    .iter()
                    .all(|k| distinct(array(&v["scope"][k]).iter().map(string)))
        }
        "critx-native/2" | "critx.review-requirements/1" => true,
        _ => false,
    }
}
