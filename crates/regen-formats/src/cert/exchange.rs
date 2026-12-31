// SPDX-License-Identifier: Apache-2.0
//! Flat review views are deliberately independent of execution and authority.
//! Re-import creates a fresh argument or a declarative task list. No links,
//! evidence classes, or results are inferred from the wording of a requirement.
use super::{BTreeMap, Context, P, Value, json};
use regen_core::{Cancellation, Error, Result, contracts::Limits};

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn invalid() -> Error {
    Error::invalid(
        "foundation_projection",
        "check the selected Foundation table header, identifiers, fields and bindings",
    )
}

#[cfg(feature = "csv")]
const NODES: [&str; 6] = ["id", "kind", "status", "statement", "evidence", "sha256"];

#[cfg(feature = "csv")]
pub(super) fn nodes(
    case: &Value,
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut rows = Vec::new();
    for (i, node) in case
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?
        .iter()
        .enumerate()
    {
        let ev = node.get("evidence").unwrap_or(&Value::Null);
        rows.push(vec![
            field(node, "id"),
            field(node, "kind"),
            field(node, "status"),
            field(node, "statement"),
            field(ev, "path"),
            field(ev, "sha256"),
        ]);
        if ctx.excluded.is_some() {
            ctx.moved(&format!("/nodes/{i}"), &format!("/{i}"), 1);
            for (key, col) in [
                "id",
                "kind",
                "status",
                "statement",
                "evidence/path",
                "evidence/sha256",
            ]
            .iter()
            .zip(NODES)
            {
                if !key.contains('/') || !ev.is_null() {
                    ctx.moved(&format!("/nodes/{i}/{key}"), &format!("/{i}/{col}"), 2);
                }
            }
        }
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 5);
    }
    crate::csv::encode_table(&NODES, &rows, false, limits, cancel)
}

#[cfg(feature = "csv")]
fn argument(rows: &[Vec<&str>], needs: bool) -> Result<Value> {
    if rows.len() > 1024 {
        return Err(invalid());
    }
    let mut nodes = Vec::new();
    let mut root = None;
    for row in rows {
        let (id, kind, status, statement, path, digest) = match row.as_slice() {
            &[id, _, title, _, _, statement] if needs => (
                id,
                "goal",
                "planned",
                if !statement.is_empty() {
                    statement
                } else if !title.is_empty() {
                    title
                } else {
                    id
                },
                "",
                "",
            ),
            &[id, kind, status, statement, path, digest] => {
                (id, kind, status, statement, path, digest)
            }
            _ => return Err(invalid()),
        };
        let mut node = json!({"id":id,"kind":kind,"statement":statement,"status":status,
            "undeveloped":needs,"uninstantiated":false});
        if kind == "goal" {
            root.get_or_insert(id);
            node["claim_kind"] = json!("design_goal");
        }
        if kind == "solution" {
            node["evidence"] = json!({"path":path,"sha256":digest,"kind":"synthetic","class":"design_record","dimension":"evidence_linked"});
        } else if !path.is_empty() || !digest.is_empty() {
            return Err(invalid());
        }
        nodes.push(node);
    }
    let root = root.ok_or_else(invalid)?;
    Ok(json!({"format":super::validate::FORMAT_ASSURANCE_CASE,
        "case":{"id":"projection","title":"Projected nodes","subject":"Imported review table",
        "root_goal":root,"revision":{"number":1,"predecessor_sha256":null}},
        "nodes":nodes, "links":[],
        "authority_boundary":{"domain_acceptance":false,"external_authority":false}}))
}

#[cfg(feature = "csv")]
fn examination(rows: &[Vec<&str>], needs: bool) -> Result<Value> {
    let mut obligations = Vec::new();
    let mut common = None;
    for row in rows {
        let (purpose, criterion, target, required, outcome, reason) = match row.as_slice() {
            &[id, _, title, _, _, statement] if needs => (
                "assess",
                id,
                id,
                true,
                "not_checked",
                if !statement.is_empty() {
                    statement
                } else if !title.is_empty() {
                    title
                } else {
                    id
                },
            ),
            &[purpose, criterion, target, required, outcome, reason] => (
                purpose,
                criterion,
                target,
                required.parse::<bool>().map_err(|_bool| invalid())?,
                outcome,
                reason,
            ),
            _ => return Err(invalid()),
        };
        if common.replace(purpose).is_some_and(|p| p != purpose) {
            return Err(invalid());
        }
        obligations.push(
            json!({"criterion":criterion,"target":target,"check":null,"required":required,
            "outcome":outcome,"reason":reason,"evidence":[]}),
        );
    }
    Ok(
        json!({"format":super::validate::FORMAT_EXAMINATION, "purpose":common,
        "basis":"standalone","profile":null,"policy":null,"checks":[],"subjects":[],
        "inventory":null,"expected":[],"options":{},"readers":[],"checker":"regen-table-projection",
        "obligations":obligations}),
    )
}

#[cfg(feature = "csv")]
fn recipe(rows: &[Vec<&str>], needs: bool, bytes: &[u8]) -> Result<Value> {
    if rows.len() > 256 {
        return Err(invalid());
    }
    // Bind the imported table. The template supplies no executable pin,
    // successful execution, or recorded output.
    let input =
        json!({"key":"review.csv","byte_len":bytes.len(),"sha256":regen_core::sha256(bytes)});
    let inventory = crate::canonical(json!({"format":"critx.inventory/1","entries":[input]}))?;
    let mut steps = Vec::new();
    for row in rows {
        let (id, title, pillar, language, strength) = match row.as_slice() {
            &[id, _, title, _, _, statement] if needs => {
                let text = if title.is_empty() { statement } else { title };
                (
                    id,
                    if text.is_empty() { id } else { text },
                    "test",
                    "polyglot",
                    "V1",
                )
            }
            &[id, pillar, language, strength] => (id, id, pillar, language, strength),
            _ => return Err(invalid()),
        };
        let driver = match pillar {
            "test" => "ctest",
            "static_analysis" => "cppcheck",
            "model_check" => "cbmc",
            "prover" => "lean",
            _ => return Err(invalid()),
        };
        let mut step = json!({
            "id":id,"title":title,"pillar":pillar,"language":language,"strength":strength,
            "requirements":[id],"inputs":[input],
            "tool":{"driver":driver,"executable":"unconfigured","args":[],"env_allowlist":[],"timeout_seconds":1},
            "outputs":[{"role":"report","reader":"bytes","output_relpath":format!("out/{id}.report")}]
        });
        if matches!(pillar, "model_check" | "prover") {
            let formal = json!({"require_unwinding_assertions":true,"require_reachability_cover":true,
                "forbid_sorry_axioms":true,"require_mechanical_tie":true});
            step.as_object_mut()
                .ok_or_else(invalid)?
                .insert("formal".to_owned(), formal);
        }
        steps.push(step);
    }
    Ok(
        json!({"format":"critx.verification-recipe/1","id":"projection","revision":1,
        "onboarding_mode":"external_overlay",
        "inventory":{"key":"inventory.json","format":"critx.inventory/1",
            "byte_len":inventory.len(),"sha256":regen_core::sha256(&inventory)},
        "steps":steps,"authority":{"executed":false,"certified":false,"authorized":false}}),
    )
}

#[cfg(feature = "csv")]
pub(super) fn from_table(
    to: P,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    let doc = crate::csv::Document::parse(bytes, limits, cancel)?;
    let (header, rows) = doc.rows_with_header()?;
    if rows.is_empty() || rows.len() > 4096 {
        return Err(invalid());
    }
    let needs = header == ["id", "kind", "title", "status", "links", "statement"];
    match to {
        P::CertAssuranceCase if needs || header == NODES => argument(&rows, needs),
        P::CertExamination if needs || header == super::EXAMINATION_CSV_COLUMNS => {
            examination(&rows, needs)
        }
        P::CritxPlan if needs || header == ["id", "pillar", "language", "strength"] => {
            recipe(&rows, needs, bytes)
        }
        _ => Err(invalid()),
    }
}

// A GSN citation pins a digest but omits the byte count. Resolve it only
// against the caller's frozen inventory. Never open a path from the case.
pub(super) fn citations(
    case: &Value,
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    let missing = || {
        Error::invalid(
            "assurance_binding",
            "supply --mapping with a matching critx.inventory/1 entry for each citation",
        )
    };
    let inventory = crate::foundation::read(
        P::CritxInventory,
        ctx.mapping.ok_or_else(missing)?,
        limits,
        cancel,
    )?;
    let available: BTreeMap<_, _> = inventory
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(missing)?
        .iter()
        .map(|b| (field(b, "key"), b))
        .collect();
    let mut selected = BTreeMap::new();
    for node in case
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?
    {
        for cite in node.get("evidence").into_iter().chain(
            node.get("cites")
                .and_then(Value::as_array)
                .into_iter()
                .flatten(),
        ) {
            let key = field(cite, "path");
            let entry = available.get(key).ok_or_else(missing)?;
            if field(cite, "sha256").strip_prefix("sha256:") != Some(field(entry, "sha256")) {
                return Err(missing());
            }
            selected.insert(key, *entry);
        }
    }
    if selected.is_empty() {
        return Err(missing());
    }
    Ok(json!({"format":"critx.inventory/1","entries":selected.into_values().collect::<Vec<_>>()}))
}
