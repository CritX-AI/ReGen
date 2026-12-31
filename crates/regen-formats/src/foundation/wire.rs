// SPDX-License-Identifier: Apache-2.0
#![expect(
    clippy::indexing_slicing,
    reason = "J-FALSE-POSITIVE: JSON reads yield null for absent keys and writes target constructed or shape-checked objects"
)]
use super::{
    BTreeMap, BTreeSet, PACKET, Result, V, array, distinct, has, invalid, json, num, ordered,
    string, unique,
};
use std::sync::OnceLock;

type Fold = (String, BTreeMap<char, String>, BTreeMap<char, u8>);
fn fold(part: &str) -> Option<String> {
    static TABLE: OnceLock<Option<Fold>> = OnceLock::new();
    if part.is_ascii() {
        return Some(part.to_ascii_lowercase());
    }

    let (_, map, classes) = TABLE
        .get_or_init(|| {
            serde_json::from_slice(include_bytes!("../../contracts/foundation-fold.json")).ok()
        })
        .as_ref()?;
    let mut chars = Vec::new();
    for c in part.chars() {
        if let Some(s) = map.get(&c) {
            chars.extend(s.chars());
        } else if ('가'..='힣').contains(&c) {
            let n = u32::from(c) - 0xac00;
            chars.push(char::from_u32(0x1100 + n / 588)?);
            chars.push(char::from_u32(0x1161 + n % 588 / 28)?);
            if n % 28 != 0 {
                chars.push(char::from_u32(0x11a7 + n % 28)?);
            }
        } else {
            chars.extend(c.to_lowercase());
        }
    }
    for run in chars.split_mut(|c| !classes.contains_key(c)) {
        run.sort_by_key(|c| classes.get(c).copied());
    }
    Some(chars.into_iter().collect())
}
pub(super) fn inventory(v: &V) -> bool {
    ordered(&v["entries"], "key") && paths(array(&v["entries"]), "key", "byte_len", 512, 0)
}
fn paths(rows: &[V], name: &str, bytes: &str, max: usize, start: u64) -> bool {
    let mut paths = BTreeMap::new();
    let mut total = start;
    rows.len() <= 4096
        && rows.iter().all(|row| {
            let key = string(&row[name]);
            let size = num(&row[bytes]);
            if key.len() > max || size > 256 << 20 {
                return false;
            }
            total += size;
            if total > 4_u64 << 30 {
                return false;
            }
            let mut path = String::new();
            let mut segments = key.split('/').peekable();
            while let Some(part) = segments.next() {
                if part.len() > 128 {
                    return false;
                }
                let Some(name) = fold(part) else { return false };
                path.push('/');
                path.push_str(&name);
                let dir = segments.peek().is_some();
                if let Some(old) = paths.insert(path.clone(), (part, dir))
                    && (!dir || old != (part, true))
                {
                    return false;
                }
            }
            true
        })
}
pub(super) fn packet_from(v: &V) -> Result<V> {
    if !inventory(v) || !(1..=255).contains(&array(&v["entries"]).len()) {
        return Err(invalid());
    }
    let mut roots = Vec::new();
    let mut rows = Vec::new();
    for (i, b) in array(&v["entries"]).iter().enumerate() {
        let id = format!("file-{:04}", i + 1);
        rows.push(json!({"id":id,"kind":"record","role":"input","path":b["key"],"disclosure":"public","opaque":true,
            "bytes":b["byte_len"],"sha256":format!("sha256:{}",string(&b["sha256"]))}));
        roots.push(id);
    }
    Ok(json!({"id":"inventory","format":PACKET,"occurrences":rows,"roots":roots,"relations":[]}))
}
pub(super) fn inventory_from(v: &V) -> Result<V> {
    let mut entries = Vec::new();
    for o in array(&v["occurrences"]) {
        let Some(hash) = string(&o["sha256"]).strip_prefix("sha256:") else {
            return Err(regen_core::Error::invalid(
                "foundation_withheld",
                "a withheld occurrence has no public file binding",
            ));
        };
        entries.push(json!({"key":o["path"],"byte_len":o["bytes"],"sha256":hash}));
    }
    entries.sort_by(|a, b| string(&a["key"]).cmp(string(&b["key"])));
    Ok(super::inventory(entries))
}
const KINDS: &[&str] = &[
    "contract",
    "verdict",
    "outcome",
    "orchestration",
    "explanation",
    "record",
    "evidence",
    "case",
    "review",
    "attestation",
    "decision",
    "derivation",
    "requirement",
    "source",
    "report",
    "policy",
];
const RELATIONS: &[&str] = &[
    "supersedes",
    "derives_from",
    "refines",
    "projects",
    "satisfies",
    "verifies",
    "supported_by",
    "reviews",
    "signs",
    "decides",
    "binds",
    "explains",
    "depends_on",
];
const STATEMENTS: &[&str] = &[
    "signature",
    "review",
    "verdict",
    "acceptance",
    "authorization",
    "examination",
];
fn statement(v: &V) -> bool {
    let s = string(&v["statement"]);
    let r = string(&v["result"]);
    STATEMENTS.contains(&s)
        && (!has(v, "action") || s == "authorization")
        && (!has(v, "result")
            || match s {
                "verdict" => matches!(r, "approve" | "revise" | "escalate"),
                "review" | "acceptance" => matches!(r, "accepted" | "concern" | "rejected"),
                "examination" => matches!(r, "satisfied" | "unsatisfied"),
                _ => false,
            })
}
fn occurrence(o: &V) -> bool {
    let regions = array(&o["regions"]);
    let disclosure = string(&o["disclosure"]);
    if num(&o["bytes"]) > 256 << 20
        || !KINDS.contains(&string(&o["kind"]))
        || (!regions.is_empty() && disclosure != "public")
    {
        return false;
    }
    if let Some(w) = o.get("withheld") {
        let class = if regions.is_empty() {
            disclosure
        } else if regions.iter().any(|r| r["class"] == "internal") {
            "internal"
        } else {
            "restricted"
        };
        if w["class"] != class
            || has(w, "commitment") != (class == "internal")
            || class == "internal" && has(o, "elements")
        {
            return false;
        }
    }
    let names = &o["reader"]["names"];
    if !unique(names, "native")
        || o["reader"]["reader_id"] == "declared" && !array(names).is_empty()
    {
        return false;
    }
    let mut paths = BTreeSet::new();
    for e in array(&o["elements"]) {
        if has(e, "kind") && !KINDS.contains(&string(&e["kind"])) {
            return false;
        }
        let path = string(&e["pointer"]);
        if !paths.insert(path) {
            return false;
        }
    }
    for path in paths
        .iter()
        .copied()
        .chain(regions.iter().map(|r| string(&r["pointer"])))
    {
        if path
            .match_indices('/')
            .skip(1)
            .any(|(i, _)| path.get(..i).is_some_and(|s| paths.contains(s)))
        {
            return false;
        }
    }
    regions.iter().all(|r| {
        let p = string(&r["pointer"]);
        !paths.contains(p)
            && !paths
                .range(format!("{p}/").as_str()..)
                .next()
                .is_some_and(|s| s.starts_with(&format!("{p}/")))
    })
}
fn packet(v: &V, size: usize) -> bool {
    let rows = array(&v["occurrences"]);
    let ids: BTreeSet<_> = rows.iter().map(|o| string(&o["id"])).collect();
    let mut endpoints = ids.clone();
    let mut triples = BTreeSet::new();
    if !paths(rows, "path", "bytes", 1024, size as u64)
        || ids.len() != rows.len()
        || !unique(&v["relations"], "id")
        || !distinct(array(&v["roots"]).iter().map(string))
        || !array(&v["roots"]).iter().all(|r| ids.contains(string(r)))
    {
        return false;
    }
    for o in rows {
        if !occurrence(o)
            || !array(&o["reader"]["names"])
                .iter()
                .all(|n| ids.contains(string(&n["occurrence"])))
            || !array(&o["elements"])
                .iter()
                .all(|e| endpoints.insert(string(&e["id"])))
        {
            return false;
        }
    }
    endpoints.len() - ids.len() <= 4096
        && array(&v["relations"]).iter().all(|r| {
            let (a, b, rel) = (
                string(&r["source"]),
                string(&r["target"]),
                string(&r["relation"]),
            );
            RELATIONS.contains(&rel)
                && ids.contains(string(&r["carrier"]))
                && endpoints.contains(a)
                && endpoints.contains(b)
                && triples.insert((a, rel, b))
        })
}
fn selector(v: &V) -> bool {
    distinct(array(&v["kinds"]).iter().map(string))
        && array(&v["kinds"])
            .iter()
            .all(|k| KINDS.contains(&string(k)))
        && distinct(array(&v["roles"]).iter().map(string))
}
fn assurance(v: &V) -> bool {
    unique(&v["classes"], "class")
        && unique(&v["rules"], "id")
        && unique(&v["experimental"]["sampled"], "family")
        && array(&v["classes"]).iter().all(|c| {
            selector(c)
                && distinct(array(&c["admits"]).iter().map(string))
                && (c["floor"] != true || array(&c["admits"]).iter().all(|x| x == "carried"))
        })
        && array(&v["rules"]).iter().all(|r| {
            statement(r)
                && selector(&r["subject"])
                && distinct(array(&r["apart"]).iter().map(string))
        })
        && array(&v["disclosure"]["minimum"]).iter().all(selector)
        && ["classes", "credits"]
            .iter()
            .all(|k| distinct(array(&v["review"][k]).iter().map(string)))
        && (!has(&v["review"], "credits")
            || array(&v["review"]["credits"])
                .iter()
                .any(|x| x == "accepted"))
}
fn profile(v: &V) -> bool {
    for (k, reserved) in [
        ("kinds", KINDS),
        ("relations", RELATIONS),
        ("statements", STATEMENTS),
    ] {
        if !unique(&v[k], "name")
            || array(&v[k])
                .iter()
                .any(|item| reserved.contains(&string(&item["name"])))
        {
            return false;
        }
    }
    unique(&v["readers"], "reader_id")
        && unique(&v["namespaces"], "namespace")
        && array(&v["relations"]).iter().all(|r| {
            ["sources", "targets"].iter().all(|k| {
                distinct(array(&r[k]).iter().map(string))
                    && array(&r[k]).iter().all(|s| {
                        KINDS.contains(&string(s))
                            || array(&v["kinds"]).iter().any(|kind| kind["name"] == *s)
                    })
            })
        })
}
pub(super) fn valid(v: &V, size: usize) -> bool {
    let mut places = BTreeSet::new();
    let mut fresh = |x: &V| places.insert((x["occurrence"].to_string(), x["pointer"].to_string()));
    match string(&v["format"]) {
        PACKET => packet(v, size),
        "critx-wire.attestation/1" => statement(v) && unique(&v["subjects"], "occurrence"),
        "critx-wire.disclosure/1" => array(&v["omissions"]).iter().all(|x| {
            let internal = x["class"] == "internal";
            fresh(x)
                && has(x, "bytes") != internal
                && has(x, "sha256") != internal
                && has(x, "commitment") == (internal || has(x, "pointer"))
                && !(has(x, "annotations") && has(x, "pointer"))
        }),
        "critx-wire.openings/1" => array(&v["openings"]).iter().all(&mut fresh),
        "critx-wire.assurance-plan/1" => assurance(v),
        "critx-wire.profile/1" => profile(v),
        "critx-wire.derivation/1" | "critx-wire.trust-pins/1" => true,
        _ => false,
    }
}
