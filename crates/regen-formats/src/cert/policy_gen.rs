// SPDX-License-Identifier: Apache-2.0
//! Deterministic fail-closed `critx-cert-policy/1` (`release: "Hephaestus"`)
//! policy generators from Requirements, `critx.plan/1`, Deployments, and
//! `critx.assurance-case/2` without heuristics or prose guessing.

use super::validate::{FORMAT_POLICY, is_artifact_identity, is_pointer, is_policy_path, is_token};
use crate::{Context, Profile, source::unsupported};
use regen_core::{Cancellation, Result, contracts::Limits};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn ptr_seg(s: &str) -> String {
    if s.contains('~') || s.contains('/') {
        s.replace('~', "~0").replace('/', "~1")
    } else {
        s.to_owned()
    }
}

fn policy_envelope(criteria: Vec<Value>) -> Value {
    json!({
        "format": FORMAT_POLICY,
        "release": "Hephaestus",
        "criteria": criteria,
    })
}

pub(super) fn plan_to_policy(v: &Value, ctx: &Context<'_>) -> Result<Value> {
    let projected = crate::foundation::recipe_criteria(v);
    let criteria_in = projected.as_deref().unwrap_or_else(|| {
        v.get("criteria")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
    });
    let mut out = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for (c_idx, item) in criteria_in.iter().enumerate() {
        if item.get("basis").and_then(Value::as_str) != Some("evidence") {
            continue;
        }
        let cid = item.get("id").and_then(Value::as_str).unwrap_or_default();
        let subject = item
            .get("subject")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !is_token(cid, 128) {
            return Err(unsupported(
                "cert_policy_id",
                "plan criterion id is outside the critx-cert-policy/1 token grammar",
                0,
            ));
        }
        if !is_policy_path(subject) {
            return Err(unsupported(
                "cert_policy_unsafe_path",
                "plan criterion subject is outside the critx-cert-policy/1 portable binding path grammar",
                0,
            ));
        }
        if seen_ids.insert(cid.to_owned()) {
            let out_idx = out.len();
            out.push(json!({
                "id": cid,
                "check": "binding_matches",
                "path": subject,
            }));
            if ctx.excluded.is_some() && projected.is_none() {
                ctx.moved(
                    &format!("/criteria/{c_idx}/id"),
                    &format!("/criteria/{out_idx}/id"),
                    2,
                );
                ctx.moved(
                    &format!("/criteria/{c_idx}/subject"),
                    &format!("/criteria/{out_idx}/path"),
                    2,
                );
            }
        }
        let checks = item
            .get("checks")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        for (k_idx, chk) in checks.iter().enumerate() {
            let chk_id = chk.get("id").and_then(Value::as_str).unwrap_or_default();
            for (field, role) in [
                ("definition", "definition"),
                ("mapping", "mapping"),
                ("policy", "policy"),
            ] {
                let Some(key) = chk
                    .get(field)
                    .and_then(|r| r.get("key"))
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                if !is_policy_path(key) {
                    return Err(unsupported(
                        "cert_policy_unsafe_path",
                        "plan check binding key is outside the critx-cert-policy/1 portable binding path grammar",
                        0,
                    ));
                }
                let derived_id = format!("{cid}.{chk_id}.{role}");
                if !is_token(&derived_id, 128) {
                    return Err(unsupported(
                        "cert_policy_id",
                        "derived plan check criterion id exceeds critx-cert-policy/1 token bounds",
                        0,
                    ));
                }
                if seen_ids.insert(derived_id.clone()) {
                    let out_idx = out.len();
                    out.push(json!({
                        "id": derived_id,
                        "check": "binding_matches",
                        "path": key,
                    }));
                    if ctx.excluded.is_some() {
                        ctx.moved(
                            &format!("/criteria/{c_idx}/checks/{k_idx}/{field}/key"),
                            &format!("/criteria/{out_idx}/path"),
                            2,
                        );
                    }
                }
            }
        }
    }

    if out.is_empty() {
        return Err(unsupported(
            "cert_policy_empty",
            "zero verifiable critx-cert-policy/1 criteria could be derived from the supplied plan",
            0,
        ));
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 3);
    }
    Ok(policy_envelope(out))
}

pub(super) fn assurance_case_to_policy(v: &Value, ctx: &Context<'_>) -> Result<Value> {
    let mut out = vec![
        json!({
            "id": "case.valid",
            "check": "artifact_valid",
            "artifact_id": "assurance-case.json",
        }),
        json!({
            "id": "case.structure",
            "check": "assurance_case_structure",
            "artifact_id": "assurance-case.json",
        }),
        json!({
            "id": "case.evidence_binding",
            "check": "assurance_case_evidence_binding",
            "artifact_id": "assurance-case.json",
        }),
        json!({
            "id": "case.completeness",
            "check": "assurance_case_completeness",
            "artifact_id": "assurance-case.json",
        }),
    ];
    let nodes = v
        .get("nodes")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut seen_paths = BTreeSet::new();
    for (n_idx, node) in nodes.iter().enumerate() {
        if node.get("kind").and_then(Value::as_str) != Some("solution") {
            continue;
        }
        let node_id = node.get("id").and_then(Value::as_str).unwrap_or_default();
        let path = node
            .get("evidence")
            .and_then(|e| e.get("path"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !is_policy_path(path) {
            return Err(unsupported(
                "cert_policy_unsafe_path",
                "solution evidence.path cannot contain parent traversal or non-ASCII characters in critx-cert-policy/1",
                0,
            ));
        }
        if !seen_paths.insert(path.to_owned()) {
            continue;
        }
        let crit_id = format!("evidence.{node_id}");
        if !is_token(&crit_id, 128) {
            return Err(unsupported(
                "cert_policy_id",
                "derived solution criterion id exceeds critx-cert-policy/1 token bounds",
                0,
            ));
        }
        let out_idx = out.len();
        out.push(json!({
            "id": crit_id,
            "check": "binding_matches",
            "path": path,
        }));
        if ctx.excluded.is_some() {
            ctx.moved(
                &format!("/nodes/{n_idx}/evidence/path"),
                &format!("/criteria/{out_idx}/path"),
                1,
            );
        }
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 2);
    }
    Ok(policy_envelope(out))
}

#[cfg(feature = "workload")]
fn has_sha256_pin(image: &str) -> bool {
    image.split_once("@sha256:").is_some_and(|(_, digest)| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

#[cfg(feature = "workload")]
pub(super) fn workload_to_policy(
    source: Profile,
    bytes: &[u8],
    ctx: &Context<'_>,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    crate::source::check_cancel(cancel)?;
    let src_fmt = crate::workload_spec::profile::spec_format_of(source).ok_or_else(|| {
        unsupported(
            "conversion_profile",
            "expected a deployment workload source profile",
            0,
        )
    })?;
    let spec = crate::workload_spec::parse_spec(src_fmt, bytes).map_err(|err| {
        if err.code == "sha256_pin_required" {
            unsupported(
                "cert_policy_unpinned_image",
                err.message,
                usize::try_from(err.offset.unwrap_or(0)).unwrap_or(0),
            )
        } else {
            err
        }
    })?;
    if spec.services.is_empty() {
        return Err(unsupported(
            "cert_policy_empty",
            "workload specification declares zero services",
            0,
        ));
    }
    let mut out = Vec::with_capacity(spec.services.len() * 4);
    for (i, svc) in spec.services.iter().enumerate() {
        crate::source::check_cancel(cancel)?;
        if !has_sha256_pin(&svc.image) {
            return Err(unsupported(
                "cert_policy_unpinned_image",
                format!(
                    "service {} image must carry a lowercase @sha256:<64 hex> digest pin",
                    svc.id
                ),
                0,
            ));
        }
        let esc = ptr_seg(&svc.id);
        let svc_ptr = format!("/services/{esc}");

        let id_crit = format!("svc.{}.id", svc.id);
        let img_crit = format!("svc.{}.image", svc.id);
        let ro_crit = format!("svc.{}.read_only", svc.id);
        let ports_crit = format!("svc.{}.ports", svc.id);
        for tok in [&id_crit, &img_crit, &ro_crit, &ports_crit] {
            if !is_token(tok, 128) {
                return Err(unsupported(
                    "cert_policy_id",
                    "derived service criterion id is outside critx-cert-policy/1 token bounds",
                    0,
                ));
            }
        }

        let id_idx = out.len();
        out.push(json!({
            "id": id_crit,
            "check": "binding_field_equals",
            "path": "workload.json",
            "pointer": format!("/services/{i}/id"),
            "expected": svc.id,
        }));
        if ctx.excluded.is_some() {
            ctx.moved(&svc_ptr, &format!("/criteria/{id_idx}/expected"), 1);
        }

        let img_idx = out.len();
        out.push(json!({
            "id": img_crit,
            "check": "binding_field_equals",
            "path": "workload.json",
            "pointer": format!("/services/{i}/image"),
            "expected": svc.image,
        }));
        if ctx.excluded.is_some() {
            ctx.moved(
                &format!("{svc_ptr}/image"),
                &format!("/criteria/{img_idx}/expected"),
                2,
            );
        }

        if svc.read_only_rootfs {
            let ro_idx = out.len();
            out.push(json!({
                "id": ro_crit,
                "check": "binding_field_equals",
                "path": "workload.json",
                "pointer": format!("/services/{i}/read_only"),
                "expected": true,
            }));
            if ctx.excluded.is_some() {
                ctx.moved(
                    &format!("{svc_ptr}/read_only_rootfs"),
                    &format!("/criteria/{ro_idx}/expected"),
                    3,
                );
            }
        }

        if !svc.ports.is_empty() {
            let ports_val = serde_json::to_value(&svc.ports).map_err(|_err| {
                unsupported("cert_policy_ports", "failed to serialize service ports", 0)
            })?;
            let ports_idx = out.len();
            out.push(json!({
                "id": ports_crit,
                "check": "binding_field_equals",
                "path": "workload.json",
                "pointer": format!("/services/{i}/ports"),
                "expected": ports_val,
            }));
            if ctx.excluded.is_some() {
                ctx.moved(
                    &format!("{svc_ptr}/ports"),
                    &format!("/criteria/{ports_idx}/expected"),
                    4,
                );
            }
        }
    }

    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 9);
    }
    Ok(policy_envelope(out))
}

#[cfg(feature = "requirements")]
fn parse_expected_string(raw: &str, limits: &Limits) -> Result<(Value, usize)> {
    let trimmed = raw.trim();
    if matches!(trimmed, "true" | "false") {
        return Ok((Value::Bool(trimmed == "true"), 3));
    }
    if trimmed == "null" {
        return Ok((Value::Null, 5));
    }
    if trimmed.starts_with(['"', '[', '{']) {
        let doc = crate::json::Document::parse(trimmed.as_bytes(), limits).map_err(|_err| {
            unsupported(
                "cert_policy_attribute",
                "malformed JSON literal in expected policy attribute",
                0,
            )
        })?;
        let val = crate::json_value(doc.root())?;
        let rule = match &val {
            Value::String(_) => 2,
            Value::Bool(_) => 3,
            Value::Number(_) => 4,
            Value::Null => 5,
            Value::Array(_) => 6,
            Value::Object(_) => 7,
        };
        return Ok((val, rule));
    }
    if (trimmed.starts_with('-') || trimmed.bytes().next().is_some_and(|b| b.is_ascii_digit()))
        && let Ok(doc) = crate::json::Document::parse(trimmed.as_bytes(), limits)
        && let Ok(val @ Value::Number(_)) = crate::json_value(doc.root())
    {
        return Ok((val, 4));
    }
    Ok((Value::String(raw.to_owned()), 2))
}

#[cfg(feature = "requirements")]
const fn excluded_rule_index(source: Profile) -> usize {
    match source {
        Profile::Reqif => 13,
        Profile::RstNeeds | Profile::NeedsJson => 12,
        _ => 11,
    }
}

#[cfg(feature = "requirements")]
const fn plain_or_enum_rule(source: Profile, is_enum: bool) -> usize {
    match (source, is_enum) {
        (Profile::Reqif, false) => 11,
        (Profile::Reqif, true) => 12,
        _ => 2,
    }
}

#[cfg(feature = "requirements")]
const fn list_rule(source: Profile) -> Option<usize> {
    match source {
        Profile::RstNeeds | Profile::NeedsJson => Some(11),
        _ => None,
    }
}

#[cfg(feature = "requirements")]
#[expect(
    clippy::too_many_lines,
    reason = "J-COMPLEXITY: deterministic attribute validation and provenance mapping across five requirements formats"
)]
pub(super) fn requirements_to_policy(
    source: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    use crate::requirements::{
        loss::{Loss, RESIDUE},
        view::Value as AttrVal,
    };
    let with_cfg = if context.needs_configuration.is_none()
        && matches!(source, Profile::RstNeeds | Profile::NeedsJson)
    {
        Context {
            needs_configuration: Some(crate::DEFAULT_CERT_NEEDS_CONFIG),
            ..*context
        }
    } else {
        *context
    };
    let explicit_loss = match with_cfg.loss {
        Some(raw) => Some(Loss::parse(raw, limits)?),
        None => None,
    };
    let allow_prose_exclusion = explicit_loss.is_none_or(|l| l.residue);
    let view =
        crate::requirements::to_view(source, bytes, &with_cfg, limits, cancel).map_err(|err| {
            if err.disposition == regen_core::contracts::Disposition::Unsupported
                && !err.code.starts_with("cert_policy_")
            {
                err.with_code("cert_policy_requirements")
            } else {
                err
            }
        })?;

    let excl_rule = excluded_rule_index(source);
    let mut out = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for item in &view.items {
        crate::source::check_cancel(cancel)?;
        let find_attr = |primary: &str, secondary: &str| {
            item.attributes
                .iter()
                .find(|a| a.name.value == primary)
                .or_else(|| item.attributes.iter().find(|a| a.name.value == secondary))
        };
        let check_attr = find_attr("cert_check", "check");
        let path_attr = find_attr("cert_path", "path");
        let pointer_attr = find_attr("cert_pointer", "pointer");
        let expected_attr = find_attr("cert_expected", "expected");
        let artifact_attr = find_attr("cert_artifact", "artifact_id");

        let Some(chk_a) = check_attr else {
            let has_partial_cert = item.attributes.iter().any(|a| {
                matches!(
                    a.name.value.as_str(),
                    "cert_path" | "cert_pointer" | "cert_expected" | "cert_artifact"
                )
            });
            if has_partial_cert {
                return Err(unsupported(
                    "cert_policy_attribute",
                    format!(
                        "requirement {} declares cert_* policy fields without cert_check",
                        item.id.value
                    ),
                    item.id.span.as_ref().map_or(0, |s| s.start),
                ));
            }
            if !allow_prose_exclusion {
                return Err(unsupported(
                    "cert_policy_prose_refused",
                    format!(
                        "prose-only requirement {} lacks machine-checkable policy attributes and --loss sets residue=\"refuse\"",
                        item.id.value
                    ),
                    item.id.span.as_ref().map_or(0, |s| s.start),
                ));
            }
            if context.excluded.is_some() {
                let esc = ptr_seg(&item.id.value);
                context.exclude_by(&format!("/items/{esc}"), RESIDUE, excl_rule);
            }
            continue;
        };

        let read_str_attr =
            |attr: &crate::requirements::view::Attribute| -> Result<(String, usize)> {
                match &attr.value {
                    AttrVal::String(s) => Ok((s.value.clone(), 2)),
                    AttrVal::Plain(s) => Ok((s.value.clone(), plain_or_enum_rule(source, false))),
                    AttrVal::Enum(s) => Ok((s.value.clone(), plain_or_enum_rule(source, true))),
                    _ => Err(unsupported(
                        "cert_policy_attribute",
                        format!(
                            "policy attribute {} on {} must be a scalar string",
                            attr.name.value, item.id.value
                        ),
                        attr.name.span.as_ref().map_or(0, |s| s.start),
                    )),
                }
            };

        let (check_val, check_rule) = read_str_attr(chk_a)?;
        let cid = item.id.value.as_str();
        if !is_token(cid, 128) || !seen_ids.insert(cid.to_owned()) {
            return Err(unsupported(
                "cert_policy_id",
                format!(
                    "requirement id {cid} is outside the unique critx-cert-policy/1 token grammar"
                ),
                item.id.span.as_ref().map_or(0, |s| s.start),
            ));
        }
        let esc_id = ptr_seg(cid);
        let item_ptr = format!("/items/{esc_id}");
        let out_idx = out.len();

        let read_expected =
            |attr: &crate::requirements::view::Attribute| -> Result<(Value, Option<usize>)> {
                match &attr.value {
                    AttrVal::Boolean(b) => Ok((Value::Bool(b.value), Some(8))),
                    AttrVal::Integer(n) => {
                        let parsed: Value = serde_json::from_str(&n.value).map_err(|_err| {
                            unsupported(
                                "cert_policy_attribute",
                                "invalid integer expected literal",
                                0,
                            )
                        })?;
                        Ok((parsed, Some(9)))
                    }
                    AttrVal::Real(r) => {
                        let parsed: Value = serde_json::from_str(&r.value).map_err(|_err| {
                            unsupported(
                                "cert_policy_attribute",
                                "invalid numeric expected literal",
                                0,
                            )
                        })?;
                        Ok((parsed, Some(10)))
                    }
                    AttrVal::List(xs) => {
                        let arr = Value::Array(
                            xs.iter().map(|s| Value::String(s.value.clone())).collect(),
                        );
                        Ok((arr, list_rule(source)))
                    }
                    AttrVal::String(s) => {
                        let (v, r) = parse_expected_string(&s.value, limits)?;
                        Ok((v, Some(r)))
                    }
                    AttrVal::Plain(s) => Ok((
                        Value::String(s.value.clone()),
                        Some(plain_or_enum_rule(source, false)),
                    )),
                    AttrVal::Enum(s) => Ok((
                        Value::String(s.value.clone()),
                        Some(plain_or_enum_rule(source, true)),
                    )),
                    _ => Err(unsupported(
                        "cert_policy_attribute",
                        format!(
                            "unsupported attribute type for {} on {cid}",
                            attr.name.value
                        ),
                        attr.name.span.as_ref().map_or(0, |s| s.start),
                    )),
                }
            };

        let criterion = match check_val.as_str() {
            "artifact_valid"
            | "assurance_case_structure"
            | "assurance_case_evidence_binding"
            | "assurance_case_completeness" => {
                if path_attr.is_some() || pointer_attr.is_some() || expected_attr.is_some() {
                    return Err(unsupported(
                        "cert_policy_attribute",
                        format!("{check_val} on {cid} accepts only cert_artifact / artifact_id"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                let art_a = artifact_attr.ok_or_else(|| {
                    unsupported(
                        "cert_policy_attribute",
                        format!("{check_val} on {cid} requires cert_artifact / artifact_id"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    )
                })?;
                let (art_val, art_rule) = read_str_attr(art_a)?;
                if !is_artifact_identity(&art_val) {
                    return Err(unsupported(
                        "cert_policy_attribute",
                        format!("invalid artifact_id {art_val} on {cid}"),
                        art_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                if context.excluded.is_some() {
                    context.moved(&item_ptr, &format!("/criteria/{out_idx}/id"), 1);
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&chk_a.name.value)),
                        &format!("/criteria/{out_idx}/check"),
                        check_rule,
                    );
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&art_a.name.value)),
                        &format!("/criteria/{out_idx}/artifact_id"),
                        art_rule,
                    );
                }
                json!({
                    "id": cid,
                    "check": check_val,
                    "artifact_id": art_val,
                })
            }
            "binding_matches" => {
                if artifact_attr.is_some() || pointer_attr.is_some() || expected_attr.is_some() {
                    return Err(unsupported(
                        "cert_policy_attribute",
                        format!("binding_matches on {cid} accepts only cert_path / path"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                let p_a = path_attr.ok_or_else(|| {
                    unsupported(
                        "cert_policy_attribute",
                        format!("binding_matches on {cid} requires cert_path / path"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    )
                })?;
                let (p_val, p_rule) = read_str_attr(p_a)?;
                if !is_policy_path(&p_val) {
                    return Err(unsupported(
                        "cert_policy_unsafe_path",
                        format!("invalid portable binding path {p_val} on {cid}"),
                        p_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                if context.excluded.is_some() {
                    context.moved(&item_ptr, &format!("/criteria/{out_idx}/id"), 1);
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&chk_a.name.value)),
                        &format!("/criteria/{out_idx}/check"),
                        check_rule,
                    );
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&p_a.name.value)),
                        &format!("/criteria/{out_idx}/path"),
                        p_rule,
                    );
                }
                json!({
                    "id": cid,
                    "check": "binding_matches",
                    "path": p_val,
                })
            }
            "binding_field_equals" => {
                if artifact_attr.is_some() {
                    return Err(unsupported(
                        "cert_policy_attribute",
                        format!("binding_field_equals on {cid} forbids cert_artifact"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                let p_a = path_attr.ok_or_else(|| {
                    unsupported(
                        "cert_policy_attribute",
                        format!("binding_field_equals on {cid} requires cert_path / path"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    )
                })?;
                let ptr_a = pointer_attr.ok_or_else(|| {
                    unsupported(
                        "cert_policy_attribute",
                        format!("binding_field_equals on {cid} requires cert_pointer / pointer"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    )
                })?;
                let exp_a = expected_attr.ok_or_else(|| {
                    unsupported(
                        "cert_policy_attribute",
                        format!("binding_field_equals on {cid} requires cert_expected / expected"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    )
                })?;
                let (p_val, p_rule) = read_str_attr(p_a)?;
                let (ptr_val, ptr_rule) = read_str_attr(ptr_a)?;
                let (exp_val, exp_rule) = read_expected(exp_a)?;
                if !is_policy_path(&p_val) {
                    return Err(unsupported(
                        "cert_policy_unsafe_path",
                        format!("invalid portable binding path {p_val} on {cid}"),
                        p_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                if !is_pointer(&ptr_val) {
                    return Err(unsupported(
                        "cert_policy_attribute",
                        format!("invalid JSON pointer {ptr_val} on {cid}"),
                        ptr_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                if context.excluded.is_some() {
                    context.moved(&item_ptr, &format!("/criteria/{out_idx}/id"), 1);
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&chk_a.name.value)),
                        &format!("/criteria/{out_idx}/check"),
                        check_rule,
                    );
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&p_a.name.value)),
                        &format!("/criteria/{out_idx}/path"),
                        p_rule,
                    );
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&ptr_a.name.value)),
                        &format!("/criteria/{out_idx}/pointer"),
                        ptr_rule,
                    );
                    if let Some(er) = exp_rule {
                        context.moved(
                            &format!("{item_ptr}/attributes/{}", ptr_seg(&exp_a.name.value)),
                            &format!("/criteria/{out_idx}/expected"),
                            er,
                        );
                    }
                }
                json!({
                    "id": cid,
                    "check": "binding_field_equals",
                    "path": p_val,
                    "pointer": ptr_val,
                    "expected": exp_val,
                })
            }
            "declared_field_equals" => {
                if path_attr.is_some() {
                    return Err(unsupported(
                        "cert_policy_attribute",
                        format!("declared_field_equals on {cid} forbids cert_path"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                let art_a = artifact_attr.ok_or_else(|| {
                    unsupported(
                        "cert_policy_attribute",
                        format!(
                            "declared_field_equals on {cid} requires cert_artifact / artifact_id"
                        ),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    )
                })?;
                let ptr_a = pointer_attr.ok_or_else(|| {
                    unsupported(
                        "cert_policy_attribute",
                        format!("declared_field_equals on {cid} requires cert_pointer / pointer"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    )
                })?;
                let exp_a = expected_attr.ok_or_else(|| {
                    unsupported(
                        "cert_policy_attribute",
                        format!("declared_field_equals on {cid} requires cert_expected / expected"),
                        chk_a.name.span.as_ref().map_or(0, |s| s.start),
                    )
                })?;
                let (art_val, art_rule) = read_str_attr(art_a)?;
                let (ptr_val, ptr_rule) = read_str_attr(ptr_a)?;
                let (exp_val, exp_rule) = read_expected(exp_a)?;
                if !is_artifact_identity(&art_val) {
                    return Err(unsupported(
                        "cert_policy_attribute",
                        format!("invalid artifact_id {art_val} on {cid}"),
                        art_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                if !is_pointer(&ptr_val) {
                    return Err(unsupported(
                        "cert_policy_attribute",
                        format!("invalid JSON pointer {ptr_val} on {cid}"),
                        ptr_a.name.span.as_ref().map_or(0, |s| s.start),
                    ));
                }
                if context.excluded.is_some() {
                    context.moved(&item_ptr, &format!("/criteria/{out_idx}/id"), 1);
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&chk_a.name.value)),
                        &format!("/criteria/{out_idx}/check"),
                        check_rule,
                    );
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&art_a.name.value)),
                        &format!("/criteria/{out_idx}/artifact_id"),
                        art_rule,
                    );
                    context.moved(
                        &format!("{item_ptr}/attributes/{}", ptr_seg(&ptr_a.name.value)),
                        &format!("/criteria/{out_idx}/pointer"),
                        ptr_rule,
                    );
                    if let Some(er) = exp_rule {
                        context.moved(
                            &format!("{item_ptr}/attributes/{}", ptr_seg(&exp_a.name.value)),
                            &format!("/criteria/{out_idx}/expected"),
                            er,
                        );
                    }
                }
                json!({
                    "id": cid,
                    "check": "declared_field_equals",
                    "artifact_id": art_val,
                    "pointer": ptr_val,
                    "expected": exp_val,
                })
            }
            _ => {
                return Err(unsupported(
                    "cert_policy_check",
                    format!(
                        "unsupported critx-cert-policy/1 check kind {check_val:?} on requirement {cid}"
                    ),
                    chk_a.name.span.as_ref().map_or(0, |s| s.start),
                ));
            }
        };

        out.push(criterion);
    }

    if out.is_empty() {
        return Err(unsupported(
            "cert_policy_empty",
            "zero verifiable critx-cert-policy/1 criteria could be derived from the supplied requirements",
            0,
        ));
    }
    if context.excluded.is_some() {
        context.exclude_by("", "normalization-loss", excl_rule);
    }
    Ok(policy_envelope(out))
}
