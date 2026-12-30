// SPDX-License-Identifier: Apache-2.0
//! File keys, lengths and digests can move independently of their containers.
//! In particular sorting rows must not claim that position i is preserved.
use super::{BTreeMap, P, V, array, string};
use crate::{
    Context,
    rules::{Effect, Rule, SPELLING, value},
};
const STRING: &[&str] = &["json", "string"];
const NUMBER: &[&str] = &["json", "number"];
const NAME: &[&str] = &["json", "string-key"];
const FIELD: &[&str] = &["csv", "field"];
const HEADER: &[&str] = &["csv", "name"];
const OBJECT: &[&str] = &["json", "object"];
const ROW: &[&str] = &["csv", "record"];
const fn rewrite(a: &'static [&'static str], b: &'static [&'static str]) -> Rule {
    Rule {
        effect: Effect::Rewritten { target: b },
        ..value(a, b)
    }
}
const fn projections(row: Rule, key_and_digest: Rule, size: Rule, name: Rule) -> [Rule; 9] {
    [
        value(&[], &[]),
        row,
        key_and_digest,
        size,
        name,
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
        Rule {
            source: None,
            universe: "typed_values",
            when: "invalid file binding",
            effect: Effect::Refused {
                code: "foundation_*",
            },
        },
    ]
}
const EXPORT: &[Rule] = &projections(
    value(OBJECT, ROW),
    value(STRING, FIELD),
    rewrite(NUMBER, FIELD),
    rewrite(NAME, HEADER),
);
const IMPORT: &[Rule] = &projections(
    value(ROW, OBJECT),
    Rule {
        when: "key or sha256",
        ..value(FIELD, STRING)
    },
    Rule {
        when: "bytes",
        ..rewrite(FIELD, NUMBER)
    },
    rewrite(HEADER, NAME),
);
const MANIFEST: &[Rule] = &projections(
    value(OBJECT, OBJECT),
    rewrite(STRING, STRING),
    value(NUMBER, NUMBER),
    rewrite(NAME, NAME),
);
const RECORDS: &[Rule] = &projections(
    value(OBJECT, OBJECT),
    value(STRING, STRING),
    value(NUMBER, NUMBER),
    rewrite(NAME, NAME),
);
#[cfg(feature = "workload")]
const COMPOSE_INVENTORY: &[Rule] = &[
    value(&[], &[]),
    rewrite(&["workload", "service-id"], STRING),
    rewrite(&["workload", "image"], STRING),
    Rule {
        source: None,
        universe: "typed_values",
        when: "hashed into file digest entry",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "target or file binding refusal",
        effect: Effect::Refused { code: "workload_*" },
    },
    Rule {
        source: None,
        universe: "typed_values",
        when: "invalid file binding",
        effect: Effect::Refused {
            code: "foundation_*",
        },
    },
];

#[cfg(feature = "rst")]
const PLAN_RST_NEEDS: &[Rule] = &[
    value(&[], &[]),
    Rule {
        when: "criterion id",
        ..value(STRING, &["rst", "item-id"])
    },
    Rule {
        when: "criterion claim or condition",
        ..rewrite(STRING, &["rst", "title"])
    },
    Rule {
        source: None,
        universe: "typed_values",
        when: "plan envelope or folded fields",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "empty criteria or bad config",
        effect: Effect::Refused { code: "plan_rst_*" },
    },
];

pub(crate) fn rules(a: P, b: P) -> Option<&'static [Rule]> {
    match (a, b) {
        #[cfg(feature = "workload")]
        (P::Compose, P::CritxInventory) => Some(COMPOSE_INVENTORY),
        #[cfg(feature = "rst")]
        (P::CritxPlan, P::RstNeeds) => Some(PLAN_RST_NEEDS),
        (P::CritxInventory | P::CritxRecord, P::Csv) => Some(EXPORT),

        (P::Csv, P::CritxInventory) => Some(IMPORT),
        (P::CritxInventory | P::CritxAddBundle, P::CritxPacket)
        | (P::CritxPacket, P::CritxInventory) => Some(MANIFEST),
        (P::CritxInventory | P::CritxRecord, P::Jsonl)
        | (P::Jsonl | P::CritxAddBundle | P::CritxRecord, P::CritxInventory) => Some(RECORDS),
        _ => None,
    }
}
fn enumerate(v: &V, p: P, mut visit: impl FnMut(&str, String)) {
    let (array_key, field) = match p {
        P::CritxRecord => {
            match string(&v["format"]) {
                super::GRAPH => {
                    for (i, node) in array(&v["nodes"]).iter().enumerate() {
                        if let Some(source) = node.get("source") {
                            visit(string(&source["key"]), format!("/nodes/{i}/source"));
                        }
                    }
                }
                super::INVENTORY => {
                    for (i, row) in array(&v["entries"]).iter().enumerate() {
                        visit(string(&row["key"]), format!("/entries/{i}"));
                    }
                }
                super::ADD | super::LEGACY_ADD => enumerate_bundle(v, visit),
                _ => {}
            }
            return;
        }
        P::CritxInventory => ("entries", "key"),
        P::CritxPacket => ("occurrences", "path"),
        P::Csv | P::Jsonl => ("", "key"),
        P::CritxAddBundle => {
            enumerate_bundle(v, visit);
            return;
        }
        _ => return,
    };
    let (rows, prefix) = if array_key.is_empty() {
        (v, String::new())
    } else {
        (&v[array_key], format!("/{array_key}"))
    };
    for (i, row) in array(rows).iter().enumerate() {
        visit(string(&row[field]), format!("{prefix}/{i}"));
    }
}
pub(super) fn moves(ctx: &Context<'_>, a: P, b: P, before: &V, after: &V) {
    if ctx.excluded.is_none() || rules(a, b).is_none() {
        return;
    }
    let mut targets = BTreeMap::new();
    enumerate(after, b, |k, path| {
        targets.insert(k.to_owned(), path);
    });
    let names = |p| match p {
        P::CritxPacket => ["path", "bytes", "sha256"],
        P::Csv | P::Jsonl => ["key", "bytes", "sha256"],
        _ => ["key", "byte_len", "sha256"],
    };
    enumerate(before, a, |key, path| {
        let Some(dest) = targets.get(key) else { return };
        ctx.moved(&path, dest, 1);
        for (i, (x, y)) in names(a).into_iter().zip(names(b)).enumerate() {
            let (src, tgt) = (format!("{path}/{x}"), format!("{dest}/{y}"));
            ctx.moved(&src, &tgt, if i == 1 { 3 } else { 2 });
            ctx.moved(&src, &tgt, 4);
        }
    });
}

fn enumerate_bundle(v: &V, mut visit: impl FnMut(&str, String)) {
    for k in [
        "guidelines_lock",
        "assurance_case",
        "repo_graph",
        "repo_graph_forge",
        "repo_graph_overlay",
        "infra_inventory",
    ] {
        if let Some(row) = v.get(k) {
            visit(string(&row["key"]), format!("/{k}"));
        }
    }
    for k in ["reviews", "transformations"] {
        for (i, row) in array(&v[k]).iter().enumerate() {
            visit(string(&row["key"]), format!("/{k}/{i}"));
        }
    }
    for (i, g) in array(&v["gates"]).iter().enumerate() {
        for (j, b) in array(&g["evidence"]).iter().enumerate() {
            visit(string(&b["key"]), format!("/gates/{i}/evidence/{j}"));
        }
    }
}

// Brief tables describe the supplied record, including absence and omission
// markers. An identifier or a partial citation is never a file binding.
pub(super) fn brief_rows(mut brief: V) -> V {
    fn emit(out: &mut Vec<V>, section: &str, name: &str, value: &V) {
        match value {
            V::Object(fields) => {
                let name = value["id"].as_str().unwrap_or(name);
                for (field, child) in fields {
                    if field != "id" {
                        emit(out, &format!("{section}.{field}"), name, child);
                    }
                }
            }
            V::Array(rows) if !rows.is_empty() => {
                for (i, row) in rows.iter().enumerate() {
                    let index = (i + 1).to_string();
                    emit(
                        out,
                        section,
                        if name.is_empty() { &index } else { name },
                        row,
                    );
                }
            }
            _ => {
                let text = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned);
                out.push(serde_json::json!({"section":section,"id":name,"value":text}));
            }
        }
    }
    brief.sort_all_objects();
    let mut out = Vec::new();
    if let Some(fields) = brief.as_object() {
        for (section, value) in fields {
            emit(&mut out, section, "", value);
        }
    }
    V::Array(out)
}
