// SPDX-License-Identifier: Apache-2.0
//! Review references are local to the selected record. A byte binding used
//! in several anchors always names one logical document at one revision.
use super::{BTreeMap, BTreeSet, INVENTORY, V, array, distinct, has, num, string, unique};

type Index<'a> = BTreeMap<&'a str, &'a V>;
fn index<'a>(v: &'a V, k: &str) -> Index<'a> {
    array(&v[k]).iter().map(|x| (string(&x["id"]), x)).collect()
}
fn text(v: &V) -> bool {
    !string(v).trim().is_empty()
}
fn span(s: &V, b: &V) -> bool {
    num(&s["start"]) <= num(&s["end"]) && num(&s["end"]) <= num(&b["byte_len"])
}
fn target(t: &V, b: &V) -> bool {
    match string(&t["kind"]) {
        "span" => span(&t["span"], b),
        "element" => text(&t["id"]) && span(&t["span"], b),
        "section" => text(&t["heading"]),
        "quote" => t["quote"] != "" && t.get("section").is_none_or(text) && t["occurrence"] != 0,
        _ => false,
    }
}
fn acyclic(nodes: &Index<'_>, link: &str) -> bool {
    let mut done = BTreeSet::new();
    for &start in nodes.keys() {
        let mut path = BTreeSet::new();
        let mut name = start;
        while !done.contains(name) {
            if !path.insert(name) {
                return false;
            }
            let Some(v) = nodes.get(name) else {
                return false;
            };
            let Some(next) = v.pointer(link) else { break };
            name = string(next);
        }
        done.append(&mut path);
    }
    true
}
fn participants(v: &V, actors: &Index<'_>, units: &Index<'_>) -> bool {
    let mut runs = BTreeSet::new();
    array(&v["actors"]).iter().all(|a| text(&a["user"]))
        && array(&v["origins"]).iter().all(|o| {
            let Some(actor) = actors.get(string(&o["actor"])) else {
                return false;
            };
            let agent = &o["agent"];
            text(&o["run_id"])
                && runs.insert((string(&o["actor"]), string(&o["run_id"])))
                && o.pointer("/source/format").is_some_and(|x| x == INVENTORY)
                && (!has(o, "session") || actor.get("kind").is_some_and(|x| x == "person"))
                && (!has(o, "agent")
                    || actor.get("kind").is_some_and(|x| x == "agent")
                        && ["harness", "model", "effort"]
                            .iter()
                            .all(|k| text(&agent[k]))
                        && agent
                            .pointer("/run/format")
                            .is_none_or(|x| x == "critx.run/1")
                        && agent
                            .pointer("/route_receipt/format")
                            .is_none_or(|x| x == "critx.delegation-run/1"))
        })
        && unique(&v["waivers"], "unit")
        && array(&v["waivers"]).iter().all(|w| {
            actors
                .get(string(&w["actor"]))
                .and_then(|a| a.get("kind"))
                .is_some_and(|x| x == "person")
                && units.contains_key(string(&w["unit"]))
                && text(&w["reason"])
        })
}
fn changes(v: &V, actors: &Index<'_>, remarks: &Index<'_>) -> bool {
    let proposals = index(v, "proposals");
    let edits = index(v, "edits");
    let actions = index(v, "dispositions");
    if !acyclic(&actions, "/action/resolve/support/disposition")
        || !unique(&v["dispositions"], "remark")
    {
        return false;
    }
    for d in array(&v["dispositions"]) {
        let Some(remark) = remarks.get(string(&d["remark"])) else {
            return false;
        };
        if !actors.contains_key(string(&d["actor"])) {
            return false;
        }
        let a = &d["action"];
        if let Some(apply) = a.get("apply") {
            let (Some(&proposal), Some(&edit)) = (
                proposals.get(string(&apply["proposal"])),
                edits.get(string(&apply["edit"])),
            ) else {
                return false;
            };
            let t = &proposal["target"];
            let suggestion = &proposal["suggestion"];
            if t["document"] != edit["document"]
                || t["revision"] != edit["before"]
                || !array(&edit["replacements"]).iter().any(|r| {
                    r["target"] == t["target"]
                        && [&suggestion["replacement"], &suggestion["insertion"]]
                            .contains(&&r["replacement"])
                })
            {
                return false;
            }
        }
        for kind in ["defer", "reject", "resolve"] {
            if let Some(action) = a.get(kind)
                && (!text(&action["reason"]) || kind == "defer" && !text(&action["to"]))
            {
                return false;
            }
        }
        if let Some(id) = a.pointer("/resolve/support/edit")
            && (!edits.contains_key(string(id)) || has(remark, "cites"))
        {
            return false;
        }
        if let Some(id) = a.pointer("/resolve/support/disposition")
            && let Some(&other) = actions.get(string(id))
            && remark
                .get("cites")
                .is_some_and(|ids| !array(ids).contains(&other["remark"]))
        {
            return false;
        }
    }
    array(&v["edits"]).iter().all(|e| {
        let mut intervals = Vec::new();
        let before = &e["before"];
        if !actors.contains_key(string(&e["actor"]))
            || before.get("key") == e.pointer("/after/key")
            || array(&e["replacements"]).is_empty()
        {
            return false;
        }
        for r in array(&e["replacements"]) {
            let t = &r["target"];
            if !target(t, before) {
                return false;
            }
            if let Some(s) = t.get("span") {
                intervals.push((num(&s["start"]), num(&s["end"])));
            }
        }
        intervals.sort_unstable();
        intervals
            .array_windows()
            .all(|[(a, b), (c, _)]| a < c && b <= c)
    })
}
pub(super) fn valid(v: &V) -> bool {
    let units = index(v, "units");
    let actors = index(v, "actors");
    let origins = index(v, "origins");
    let remarks = index(v, "remarks");
    let criteria: BTreeSet<_> = v
        .pointer("/scope/criteria")
        .map_or(&[][..], array)
        .iter()
        .map(string)
        .collect();
    let evidence: BTreeSet<_> = array(&v["evidence"])
        .iter()
        .map(|x| string(&x["key"]))
        .collect();
    let mut paths = BTreeSet::new();
    let mut bindings = BTreeMap::new();
    let mut bind = |key: &str, b: &V| {
        let pair = (
            key.to_owned(),
            num(&b["byte_len"]),
            string(&b["sha256"]).to_owned(),
        );
        bindings
            .entry(string(&b["key"]).to_owned())
            .or_insert_with(|| pair.clone())
            == &pair
    };
    if criteria.iter().any(|s| s.trim().is_empty())
        || !participants(v, &actors, &units)
        || !changes(v, &actors, &remarks)
    {
        return false;
    }
    for k in ["subjects", "baselines"] {
        if !unique(&v[k], "path") {
            return false;
        }
        for s in array(&v[k]) {
            let path = string(&s["path"]);
            paths.insert(path);
            if !bind(path, &s["original"]) {
                return false;
            }
        }
    }
    if !v
        .pointer("/scope/subjects")
        .map_or(&[][..], array)
        .iter()
        .all(|s| paths.contains(string(s)))
    {
        return false;
    }
    for (group, at) in [
        ("units", "/anchor"),
        ("remarks", "/anchor"),
        ("comments", "/target/anchor"),
        ("proposals", "/target"),
    ] {
        for x in array(&v[group]) {
            if let Some(a) = x.pointer(at) {
                let doc = string(&a["document"]);
                if !paths.contains(doc)
                    || !bind(doc, &a["revision"])
                    || !target(&a["target"], &a["revision"])
                    || group == "units" && x["subject"] != doc
                {
                    return false;
                }
            }
            if x.get("criterion")
                .is_some_and(|k| !criteria.contains(string(k)))
            {
                return false;
            }
        }
    }
    for e in array(&v["edits"]) {
        let doc = string(&e["document"]);
        if !paths.contains(doc) || !bind(doc, &e["before"]) || !bind(doc, &e["after"]) {
            return false;
        }
    }
    findings(v, &units, &actors, &origins, &remarks, &evidence, &mut bind)
}
fn findings(
    v: &V,
    units: &Index<'_>,
    actors: &Index<'_>,
    origins: &Index<'_>,
    remarks: &Index<'_>,
    evidence: &BTreeSet<&str>,
    bind: &mut impl FnMut(&str, &V) -> bool,
) -> bool {
    for &r in remarks.values() {
        let Some(&origin) = origins.get(string(&r["origin"])) else {
            return false;
        };
        if !text(&r["kind"])
            || !text(&r["text"])
            || r.get("unmatched_reason").is_some_and(|x| !text(x))
            || r.get("unit").is_some_and(|u| {
                units.get(string(u)).and_then(|row| row.get("subject"))
                    != r.pointer("/anchor/document")
            })
            || array(&r["evidence"])
                .iter()
                .any(|e| !evidence.contains(string(e)))
        {
            return false;
        }
        if let Some(ids) = r.get("cites")
            && (r["kind"] != "review finding"
                || !has(r, "unit")
                || has(origin, "agent")
                || array(ids).is_empty()
                || !distinct(array(ids).iter().map(string))
                || !array(ids).iter().all(|id| {
                    remarks.get(string(id)).is_some_and(|x| {
                        !has(x, "cites")
                            && x.pointer("/anchor/document") == r.pointer("/anchor/document")
                    })
                }))
        {
            return false;
        }
    }
    for k in ["observations", "judgements"] {
        for x in array(&v[k]) {
            let Some(&unit) = units.get(string(&x["unit"])) else {
                return false;
            };
            if !bind(string(&unit["subject"]), &x["revision"]) {
                return false;
            }
            if k == "observations" {
                if !actors.contains_key(string(&x["actor"]))
                    || !text(&x["view"])
                    || x.get("selection").is_some_and(|s| !span(s, &x["revision"]))
                {
                    return false;
                }
            } else {
                let ids = array(&x["remarks"]);
                if !origins.contains_key(string(&x["origin"]))
                    || (x["verdict"] == "clean") != ids.is_empty()
                    || !distinct(ids.iter().map(string))
                    || !ids.iter().all(|id| {
                        remarks.get(string(id)).is_some_and(|r| {
                            r.get("origin") == x.get("origin")
                                && r.pointer("/anchor/revision") == x.get("revision")
                                && r.pointer("/anchor/document") == unit.get("subject")
                                && r.get("unit").is_none_or(|u| u == &x["unit"])
                        })
                    })
                {
                    return false;
                }
            }
        }
    }
    acyclic(&index(v, "comments"), "/parent")
        && array(&v["comments"]).iter().all(|c| {
            actors.contains_key(string(&c["actor"]))
                && text(&c["text"])
                && c.pointer("/target/remark")
                    .is_none_or(|id| remarks.contains_key(string(id)))
        })
        && array(&v["proposals"])
            .iter()
            .all(|p| origins.contains_key(string(&p["origin"])))
}
