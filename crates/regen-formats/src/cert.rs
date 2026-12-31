// SPDX-License-Identifier: Apache-2.0
//! CritX CERT profiles (`cert-policy`, `test-discovery`, `assurance-case`, `examination`),
//! tabular projections, and deterministic fail-closed policy generation.

mod exchange;
pub(crate) mod policy_gen;
pub(crate) mod projection;
pub(crate) mod validate;

use crate::{Context, Profile as P, json::Document, source::unsupported};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const POLICY_CSV_COLUMNS: [&str; 6] = [
    "id",
    "check",
    "target_kind",
    "target",
    "pointer",
    "expected",
];
pub const DISCOVERY_CSV_COLUMNS: [&str; 6] = [
    "producer",
    "suite",
    "status",
    "classname",
    "name",
    "ignored",
];
pub const EXAMINATION_CSV_COLUMNS: [&str; 6] = [
    "purpose",
    "criterion",
    "target",
    "required",
    "outcome",
    "reason",
];

pub(crate) fn is_cert_format(f: &str) -> bool {
    matches!(
        f,
        validate::FORMAT_POLICY
            | validate::FORMAT_TEST_DISCOVERY
            | validate::FORMAT_ASSURANCE_CASE
            | validate::FORMAT_EXAMINATION
    )
}

pub(crate) fn validate_for_record(f: &str, v: &Value, size: usize) -> Result<()> {
    match f {
        validate::FORMAT_POLICY => validate::validate_policy(v, size),
        validate::FORMAT_TEST_DISCOVERY => validate::validate_test_discovery(v, size),
        validate::FORMAT_ASSURANCE_CASE => validate::validate_assurance_case(v, size),
        validate::FORMAT_EXAMINATION => validate::validate_examination(v, size),
        _ => Err(Error::invalid(
            "cert_format",
            "unrecognized CritX CERT record format",
        )),
    }
}

pub(crate) fn read(
    p: P,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    let mut bound = *limits;
    bound.depth = bound.depth.min(64);
    let doc = Document::parse_with_cancel(bytes, &bound, cancel)?;
    let v = crate::json_value(doc.root())?;
    validate::validate_profile(p, &v, bytes.len())?;
    Ok(v)
}

pub(crate) fn normalize(
    p: P,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let out = crate::canonical(read(p, bytes, limits, cancel)?)?;
    crate::finish_lines(out, false, bytes.len(), limits, cancel)
}

fn bridge(
    from: P,
    to: P,
    b: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    lf: bool,
) -> Result<Vec<u8>> {
    let mode = crate::conversion_mode(from, to).ok_or_else(|| {
        Error::invalid("cert_bridge", "missing structured bridge conversion mode")
    })?;
    crate::provider::conversion_bytes(mode, to, from, b, &Context::default(), limits, cancel, lf)
}

#[cfg(feature = "csv")]
fn policy_to_csv(
    v: &Value,
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if v.get("parameters").is_some() || v.get("metrics").is_some() {
        return Err(unsupported(
            "cert_policy_csv_metric",
            "policy parameters and metrics cannot be projected to flat CSV rows",
            0,
        ));
    }
    let criteria = v
        .get("criteria")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut rows = Vec::with_capacity(criteria.len());
    for (i, c) in criteria.iter().enumerate() {
        let id = c.get("id").and_then(Value::as_str).unwrap_or_default();
        let check = c.get("check").and_then(Value::as_str).unwrap_or_default();
        if check == "metric" {
            return Err(unsupported(
                "cert_policy_csv_metric",
                "nested metric expressions cannot be projected to flat CSV rows",
                0,
            ));
        }
        let (target_kind, target_key, has_ptr, has_exp) = match check {
            "artifact_valid"
            | "assurance_case_structure"
            | "assurance_case_evidence_binding"
            | "assurance_case_completeness" => ("artifact", "artifact_id", false, false),
            "binding_matches" => ("binding", "path", false, false),
            "binding_field_equals" => ("binding", "path", true, true),
            "declared_field_equals" => ("artifact", "artifact_id", true, true),
            _ => {
                return Err(unsupported(
                    "cert_policy_csv_check",
                    "unsupported criterion check for CSV projection",
                    0,
                ));
            }
        };
        let target = c
            .get(target_key)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let pointer = if has_ptr {
            c.get("pointer").and_then(Value::as_str).unwrap_or_default()
        } else {
            ""
        };
        let expected_str = if has_exp {
            let exp = c.get("expected").cloned().unwrap_or(Value::Null);
            String::from_utf8(crate::canonical(exp)?).map_err(|_err| {
                Error::invalid("cert_policy_csv_expected", "expected value is not UTF-8")
            })?
        } else {
            String::new()
        };

        if ctx.excluded.is_some() {
            ctx.moved(&format!("/criteria/{i}"), &format!("/{i}"), 1);
            ctx.moved(&format!("/criteria/{i}/id"), &format!("/{i}/id"), 2);
            ctx.moved(&format!("/criteria/{i}/check"), &format!("/{i}/check"), 2);
            ctx.moved(
                &format!("/criteria/{i}/{target_key}"),
                &format!("/{i}/target"),
                2,
            );
            if has_ptr {
                ctx.moved(
                    &format!("/criteria/{i}/pointer"),
                    &format!("/{i}/pointer"),
                    2,
                );
            }
            if has_exp && let Some(exp_val) = c.get("expected") {
                let exp_rule = match exp_val {
                    Value::String(_) => 2,
                    Value::Number(_) => 3,
                    Value::Bool(_) => 4,
                    Value::Null => 5,
                    Value::Array(_) => 6,
                    Value::Object(_) => 7,
                };
                ctx.moved(
                    &format!("/criteria/{i}/expected"),
                    &format!("/{i}/expected"),
                    exp_rule,
                );
                if matches!(exp_val, Value::Array(_) | Value::Object(_)) {
                    ctx.exclude_by(&format!("/criteria/{i}/expected"), "normalization-loss", 9);
                }
            }
        }

        rows.push(vec![
            id.to_owned(),
            check.to_owned(),
            target_kind.to_owned(),
            target.to_owned(),
            pointer.to_owned(),
            expected_str,
        ]);
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 9);
    }
    crate::csv::encode_table(&POLICY_CSV_COLUMNS, &rows, false, limits, cancel)
}

#[cfg(feature = "csv")]
fn csv_to_policy(
    bytes: &[u8],
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    let doc = crate::csv::Document::parse(bytes, limits, cancel)?;
    let (header, raw_rows) = doc.rows_with_header()?;
    if header.as_slice() != POLICY_CSV_COLUMNS {
        return Err(Error::invalid(
            "cert_policy_csv_header",
            "expected CSV header id,check,target_kind,target,pointer,expected",
        ));
    }
    if raw_rows.is_empty() {
        return Err(unsupported(
            "cert_policy_empty",
            "supply at least one criterion row beneath the CSV header",
            0,
        ));
    }
    let bad_row = || {
        Error::invalid(
            "cert_policy_csv_row",
            "check criterion row check, target_kind, target, pointer, and JSON-encoded expected value",
        )
    };
    let mut criteria = Vec::with_capacity(raw_rows.len());
    for (i, row) in raw_rows.iter().enumerate() {
        let &[id, check, target_kind, target, pointer, expected_raw] = row.as_slice() else {
            return Err(bad_row());
        };
        let parse_exp = || -> Result<(Value, usize)> {
            if expected_raw.is_empty() {
                return Err(bad_row());
            }
            let edoc = Document::parse_with_cancel(expected_raw.as_bytes(), limits, cancel)
                .map_err(|_err| bad_row())?;
            let val = crate::json_value(edoc.root())?;
            let r = match &val {
                Value::String(_) => 2,
                Value::Number(_) => 3,
                Value::Bool(_) => 4,
                Value::Null => 5,
                Value::Array(_) => 6,
                Value::Object(_) => 7,
            };
            Ok((val, r))
        };
        let item = match check {
            "artifact_valid"
            | "assurance_case_structure"
            | "assurance_case_evidence_binding"
            | "assurance_case_completeness" => {
                if target_kind != "artifact" || !pointer.is_empty() || !expected_raw.is_empty() {
                    return Err(bad_row());
                }
                if ctx.excluded.is_some() {
                    ctx.moved(&format!("/{i}"), &format!("/criteria/{i}"), 1);
                    ctx.moved(&format!("/{i}/id"), &format!("/criteria/{i}/id"), 2);
                    ctx.moved(&format!("/{i}/check"), &format!("/criteria/{i}/check"), 2);
                    ctx.moved(
                        &format!("/{i}/target"),
                        &format!("/criteria/{i}/artifact_id"),
                        2,
                    );
                }
                json!({
                    "id": id,
                    "check": check,
                    "artifact_id": target,
                })
            }
            "binding_matches" => {
                if target_kind != "binding" || !pointer.is_empty() || !expected_raw.is_empty() {
                    return Err(bad_row());
                }
                if ctx.excluded.is_some() {
                    ctx.moved(&format!("/{i}"), &format!("/criteria/{i}"), 1);
                    ctx.moved(&format!("/{i}/id"), &format!("/criteria/{i}/id"), 2);
                    ctx.moved(&format!("/{i}/check"), &format!("/criteria/{i}/check"), 2);
                    ctx.moved(&format!("/{i}/target"), &format!("/criteria/{i}/path"), 2);
                }
                json!({
                    "id": id,
                    "check": "binding_matches",
                    "path": target,
                })
            }
            "binding_field_equals" => {
                if target_kind != "binding" {
                    return Err(bad_row());
                }
                let (exp_val, exp_rule) = parse_exp()?;
                if ctx.excluded.is_some() {
                    ctx.moved(&format!("/{i}"), &format!("/criteria/{i}"), 1);
                    ctx.moved(&format!("/{i}/id"), &format!("/criteria/{i}/id"), 2);
                    ctx.moved(&format!("/{i}/check"), &format!("/criteria/{i}/check"), 2);
                    ctx.moved(&format!("/{i}/target"), &format!("/criteria/{i}/path"), 2);
                    ctx.moved(
                        &format!("/{i}/pointer"),
                        &format!("/criteria/{i}/pointer"),
                        2,
                    );
                    ctx.moved(
                        &format!("/{i}/expected"),
                        &format!("/criteria/{i}/expected"),
                        exp_rule,
                    );
                }
                json!({
                    "id": id,
                    "check": "binding_field_equals",
                    "path": target,
                    "pointer": pointer,
                    "expected": exp_val,
                })
            }
            "declared_field_equals" => {
                if target_kind != "artifact" {
                    return Err(bad_row());
                }
                let (exp_val, exp_rule) = parse_exp()?;
                if ctx.excluded.is_some() {
                    ctx.moved(&format!("/{i}"), &format!("/criteria/{i}"), 1);
                    ctx.moved(&format!("/{i}/id"), &format!("/criteria/{i}/id"), 2);
                    ctx.moved(&format!("/{i}/check"), &format!("/criteria/{i}/check"), 2);
                    ctx.moved(
                        &format!("/{i}/target"),
                        &format!("/criteria/{i}/artifact_id"),
                        2,
                    );
                    ctx.moved(
                        &format!("/{i}/pointer"),
                        &format!("/criteria/{i}/pointer"),
                        2,
                    );
                    ctx.moved(
                        &format!("/{i}/expected"),
                        &format!("/criteria/{i}/expected"),
                        exp_rule,
                    );
                }
                json!({
                    "id": id,
                    "check": "declared_field_equals",
                    "artifact_id": target,
                    "pointer": pointer,
                    "expected": exp_val,
                })
            }
            _ => return Err(bad_row()),
        };
        criteria.push(item);
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 9);
    }
    let out = json!({
        "format": validate::FORMAT_POLICY,
        "release": "Hephaestus",
        "criteria": criteria,
    });
    validate::validate_profile(P::CertPolicy, &out, bytes.len())?;
    Ok(out)
}

#[cfg(feature = "csv")]
fn discovery_to_csv(
    v: &Value,
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let producer = v
        .get("producer")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let suites = v
        .get("suites")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut rows = Vec::new();
    for (s_idx, suite) in suites.iter().enumerate() {
        let suite_name = suite
            .get("suite")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let status = suite
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let cases = suite
            .get("cases")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        if cases.is_empty() {
            let r_idx = rows.len();
            if ctx.excluded.is_some() {
                ctx.moved(&format!("/suites/{s_idx}"), &format!("/{r_idx}"), 1);
                ctx.moved("/producer", &format!("/{r_idx}/producer"), 2);
                ctx.moved(
                    &format!("/suites/{s_idx}/suite"),
                    &format!("/{r_idx}/suite"),
                    2,
                );
                ctx.moved(
                    &format!("/suites/{s_idx}/status"),
                    &format!("/{r_idx}/status"),
                    2,
                );
            }
            rows.push(vec![
                producer.to_owned(),
                suite_name.to_owned(),
                status.to_owned(),
                String::new(),
                String::new(),
                String::new(),
            ]);
            continue;
        }
        for (c_idx, case) in cases.iter().enumerate() {
            let classname = case
                .get("classname")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let name = case.get("name").and_then(Value::as_str).unwrap_or_default();
            let ignored = case
                .get("ignored")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let r_idx = rows.len();
            if ctx.excluded.is_some() {
                ctx.moved(
                    &format!("/suites/{s_idx}/cases/{c_idx}"),
                    &format!("/{r_idx}"),
                    1,
                );
                ctx.moved("/producer", &format!("/{r_idx}/producer"), 2);
                ctx.moved(
                    &format!("/suites/{s_idx}/suite"),
                    &format!("/{r_idx}/suite"),
                    2,
                );
                ctx.moved(
                    &format!("/suites/{s_idx}/status"),
                    &format!("/{r_idx}/status"),
                    2,
                );
                ctx.moved(
                    &format!("/suites/{s_idx}/cases/{c_idx}/classname"),
                    &format!("/{r_idx}/classname"),
                    2,
                );
                ctx.moved(
                    &format!("/suites/{s_idx}/cases/{c_idx}/name"),
                    &format!("/{r_idx}/name"),
                    2,
                );
                ctx.moved(
                    &format!("/suites/{s_idx}/cases/{c_idx}/ignored"),
                    &format!("/{r_idx}/ignored"),
                    3,
                );
            }
            rows.push(vec![
                producer.to_owned(),
                suite_name.to_owned(),
                status.to_owned(),
                classname.to_owned(),
                name.to_owned(),
                if ignored { "true" } else { "false" }.to_owned(),
            ]);
        }
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 5);
    }
    crate::csv::encode_table(&DISCOVERY_CSV_COLUMNS, &rows, false, limits, cancel)
}

#[cfg(feature = "csv")]
fn csv_to_discovery(
    bytes: &[u8],
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    let doc = crate::csv::Document::parse(bytes, limits, cancel)?;
    let (header, raw_rows) = doc.rows_with_header()?;
    let bad = || {
        Error::invalid(
            "cert_test_discovery_csv_row",
            "expected CSV header producer,suite,status,classname,name,ignored with consistent producer and valid suite/case rows",
        )
    };
    if header.as_slice() != DISCOVERY_CSV_COLUMNS || raw_rows.is_empty() {
        return Err(bad());
    }
    let mut global_producer: Option<String> = None;
    struct SuiteAcc {
        status: String,
        empty_sentinel: bool,
        cases: Vec<Value>,
    }
    let mut suite_order: Vec<String> = Vec::new();
    let mut suites_map: BTreeMap<String, (usize, SuiteAcc)> = BTreeMap::new();

    for (r_idx, row) in raw_rows.iter().enumerate() {
        let &[producer, suite, status, classname, name, ignored_str] = row.as_slice() else {
            return Err(bad());
        };
        if let Some(prev) = &global_producer {
            if prev != producer {
                return Err(bad());
            }
        } else {
            global_producer = Some(producer.to_owned());
            if ctx.excluded.is_some() {
                ctx.moved(&format!("/{r_idx}/producer"), "/producer", 2);
            }
        }
        let is_empty_sentinel = classname.is_empty() && name.is_empty() && ignored_str.is_empty();
        let s_idx = if let Some((existing_idx, acc)) = suites_map.get_mut(suite) {
            if acc.status != status || acc.empty_sentinel || is_empty_sentinel {
                return Err(bad());
            }
            *existing_idx
        } else {
            let idx = suite_order.len();
            suite_order.push(suite.to_owned());
            if ctx.excluded.is_some() {
                ctx.moved(
                    &format!("/{r_idx}/suite"),
                    &format!("/suites/{idx}/suite"),
                    2,
                );
                ctx.moved(
                    &format!("/{r_idx}/status"),
                    &format!("/suites/{idx}/status"),
                    2,
                );
            }
            suites_map.insert(
                suite.to_owned(),
                (
                    idx,
                    SuiteAcc {
                        status: status.to_owned(),
                        empty_sentinel: is_empty_sentinel,
                        cases: Vec::new(),
                    },
                ),
            );
            idx
        };
        if is_empty_sentinel {
            if ctx.excluded.is_some() {
                ctx.moved(&format!("/{r_idx}"), &format!("/suites/{s_idx}"), 1);
            }
            continue;
        }
        let ignored = match ignored_str {
            "true" => true,
            "false" => false,
            _ => return Err(bad()),
        };
        let (_, acc) = suites_map.get_mut(suite).ok_or_else(bad)?;
        let c_idx = acc.cases.len();
        if ctx.excluded.is_some() {
            ctx.moved(
                &format!("/{r_idx}"),
                &format!("/suites/{s_idx}/cases/{c_idx}"),
                1,
            );
            ctx.moved(
                &format!("/{r_idx}/classname"),
                &format!("/suites/{s_idx}/cases/{c_idx}/classname"),
                2,
            );
            ctx.moved(
                &format!("/{r_idx}/name"),
                &format!("/suites/{s_idx}/cases/{c_idx}/name"),
                2,
            );
            ctx.moved(
                &format!("/{r_idx}/ignored"),
                &format!("/suites/{s_idx}/cases/{c_idx}/ignored"),
                3,
            );
        }
        acc.cases.push(json!({
            "classname": classname,
            "name": name,
            "ignored": ignored,
        }));
    }

    let mut suites_out = Vec::with_capacity(suite_order.len());
    for sname in suite_order {
        let (_, acc) = suites_map.remove(&sname).ok_or_else(bad)?;
        suites_out.push(json!({
            "suite": sname,
            "status": acc.status,
            "cases": acc.cases,
        }));
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 5);
    }
    let out = json!({
        "format": validate::FORMAT_TEST_DISCOVERY,
        "producer": global_producer.unwrap_or_default(),
        "suites": suites_out,
    });
    validate::validate_profile(P::CertTestDiscovery, &out, bytes.len())?;
    Ok(out)
}

#[cfg(feature = "csv")]
fn examination_to_csv(
    v: &Value,
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let purpose = v.get("purpose").and_then(Value::as_str).unwrap_or_default();
    let obligations = v
        .get("obligations")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    if obligations.is_empty() {
        if ctx.excluded.is_some() {
            ctx.exclude_by("", "normalization-loss", 5);
        }
        return Ok(EXAMINATION_CSV_COLUMNS.join(",").into_bytes());
    }
    let mut rows = Vec::with_capacity(obligations.len());
    for (i, ob) in obligations.iter().enumerate() {
        let criterion = ob
            .get("criterion")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let target = ob.get("target").and_then(Value::as_str).unwrap_or_default();
        let required = ob.get("required").and_then(Value::as_bool).unwrap_or(false);
        let outcome = ob
            .get("outcome")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let reason = ob.get("reason").and_then(Value::as_str).unwrap_or_default();
        if ctx.excluded.is_some() {
            ctx.moved(&format!("/obligations/{i}"), &format!("/{i}"), 1);
            ctx.moved("/purpose", &format!("/{i}/purpose"), 2);
            ctx.moved(
                &format!("/obligations/{i}/criterion"),
                &format!("/{i}/criterion"),
                2,
            );
            ctx.moved(
                &format!("/obligations/{i}/target"),
                &format!("/{i}/target"),
                2,
            );
            ctx.moved(
                &format!("/obligations/{i}/required"),
                &format!("/{i}/required"),
                3,
            );
            ctx.moved(
                &format!("/obligations/{i}/outcome"),
                &format!("/{i}/outcome"),
                2,
            );
            ctx.moved(
                &format!("/obligations/{i}/reason"),
                &format!("/{i}/reason"),
                2,
            );
        }
        rows.push(vec![
            purpose.to_owned(),
            criterion.to_owned(),
            target.to_owned(),
            if required { "true" } else { "false" }.to_owned(),
            outcome.to_owned(),
            reason.to_owned(),
        ]);
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 5);
    }
    crate::csv::encode_table(&EXAMINATION_CSV_COLUMNS, &rows, false, limits, cancel)
}

#[cfg(feature = "rst")]
fn to_rst_needs(
    profile: P,
    v: &Value,
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    use crate::requirements::view::{
        Content, Document as OutlineDoc, Item, Node, Spanned, TextNode, Title, View,
    };
    let (field, doc_id) = match profile {
        P::CertAssuranceCase => ("nodes", "AssuranceCase"),
        P::CertPolicy => ("criteria", "Policy"),
        _ => ("obligations", "CertExamination"),
    };
    let obligations = v
        .get(field)
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    if obligations.is_empty() {
        return Err(unsupported(
            "cert_examination_empty_obligations",
            "supply a critx.examination/1 record with at least one obligation row",
            0,
        ));
    }
    let with_cfg = if ctx.needs_configuration.is_some() {
        *ctx
    } else {
        Context {
            needs_configuration: Some(crate::DEFAULT_NEEDS_CONFIG),
            ..*ctx
        }
    };
    let config = crate::rst::configuration(&with_cfg, limits, cancel)?;
    let single_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let purpose = single_line(v.get("purpose").and_then(Value::as_str).unwrap_or("assess"));
    let doc_title = match profile {
        P::CertAssuranceCase => "Assurance case nodes".to_owned(),
        P::CertPolicy => "Policy criteria".to_owned(),
        _ => format!("CERT {purpose} obligations"),
    };

    let mut items = Vec::with_capacity(obligations.len());
    let mut outline = Vec::with_capacity(obligations.len());
    let ptr_seg = |s: &str| s.replace('~', "~0").replace('/', "~1");
    for (i, ob) in obligations.iter().enumerate() {
        let text = |key| single_line(ob.get(key).and_then(Value::as_str).unwrap_or_default());
        let (id, title_text, stmt) = match profile {
            P::CertAssuranceCase => (
                text("id"),
                format!("{} ({})", text("kind"), text("status")),
                text("statement"),
            ),
            P::CertPolicy => (text("id"), text("check"), ob.to_string()),
            _ => {
                let id = format!("OBL-{}", i + 1);
                let criterion = text("criterion");
                let target = text("target");
                let outcome = text("outcome");
                let reason = text("reason");
                let required = ob.get("required").and_then(Value::as_bool).unwrap_or(false);
                (
                    id,
                    format!("{criterion} ({outcome})"),
                    format!(
                        "Purpose: {purpose}. Target: {target}. Required: {required}. Outcome: {outcome}. Reason: {reason}."
                    ),
                )
            }
        };
        if ctx.excluded.is_some() {
            let esc = ptr_seg(&id);
            let (identifier, title) = match profile {
                P::CertAssuranceCase => ("id", "kind"),
                P::CertPolicy => ("id", "check"),
                _ => ("criterion", "outcome"),
            };
            ctx.moved(
                &format!("/{field}/{i}/{identifier}"),
                &format!("/items/{esc}"),
                1,
            );
            ctx.moved(
                &format!("/{field}/{i}/{title}"),
                &format!("/items/{esc}/title"),
                2,
            );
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
            id: Some(Spanned::derived(doc_id.to_owned())),
            title: Some(Spanned::derived(doc_title)),
            kind: None,
            outline,
            residue: Vec::new(),
        }],
        residue: Vec::new(),
    };
    crate::rst::from_view_checked(&view, &config, false, limits, cancel).map_err(|error| {
        if error.disposition == regen_core::contracts::Disposition::Unsupported {
            error.with_code("cert_examination_rst_config")
        } else {
            error
        }
    })
}

fn examination_to_inventory(v: &Value, ctx: &Context<'_>) -> Result<Value> {
    let mut bindings: BTreeMap<String, (u64, String, String)> = BTreeMap::new();
    let mut record_binding = |ptr: String, b: &Value| -> Result<()> {
        let key = b
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let byte_len = b.get("byte_len").and_then(Value::as_u64).unwrap_or(0);
        let sha = b
            .get("sha256")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if let Some((prev_len, prev_sha, _)) = bindings.get(&key) {
            if *prev_len != byte_len || *prev_sha != sha {
                return Err(unsupported(
                    "cert_examination_conflicting_binding",
                    format!(
                        "examination records conflicting byte_len or sha256 bindings for key {key}"
                    ),
                    0,
                ));
            }
        } else {
            bindings.insert(key, (byte_len, sha, ptr));
        }
        Ok(())
    };

    for (s_idx, subj) in v
        .get("subjects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        record_binding(format!("/subjects/{s_idx}"), subj)?;
    }
    for (o_idx, ob) in v
        .get("obligations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        for (e_idx, ev) in ob
            .get("evidence")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            record_binding(format!("/obligations/{o_idx}/evidence/{e_idx}"), ev)?;
        }
    }

    if bindings.is_empty() {
        return Err(unsupported(
            "cert_examination_empty_bindings",
            "critx.examination/1 contains zero subject or obligation evidence file bindings",
            0,
        ));
    }

    let mut entries = Vec::with_capacity(bindings.len());
    for (idx, (key, (byte_len, sha, src_ptr))) in bindings.into_iter().enumerate() {
        if ctx.excluded.is_some() {
            ctx.moved(&src_ptr, &format!("/entries/{idx}"), 1);
            ctx.moved(&format!("{src_ptr}/key"), &format!("/entries/{idx}/key"), 2);
            ctx.moved(
                &format!("{src_ptr}/byte_len"),
                &format!("/entries/{idx}/byte_len"),
                3,
            );
            ctx.moved(
                &format!("{src_ptr}/sha256"),
                &format!("/entries/{idx}/sha256"),
                2,
            );
        }
        entries.push(json!({
            "byte_len": byte_len,
            "key": key,
            "sha256": sha,
        }));
    }
    if ctx.excluded.is_some() {
        ctx.exclude_by("", "normalization-loss", 5);
    }
    Ok(json!({
        "format": "critx.inventory/1",
        "entries": entries,
    }))
}

#[expect(
    clippy::too_many_lines,
    reason = "J-COMPLEXITY: dispatches all CritX CERT conversions, tabular bridges, and fail-closed policy generators"
)]
pub(crate) fn convert(
    from: P,
    to: P,
    b: &[u8],
    ctx: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    lf: bool,
) -> Result<Vec<u8>> {
    #[cfg(feature = "csv")]
    match (from, to) {
        (P::CertPolicy, P::Csv) => {
            let v = read(from, b, limits, cancel)?;
            let out = policy_to_csv(&v, ctx, limits, cancel)?;
            return crate::finish_lines(out, lf, b.len(), limits, cancel);
        }
        (P::Csv, P::CertPolicy) => {
            let v = csv_to_policy(b, ctx, limits, cancel)?;
            let canonical = crate::canonical(v)?;
            read(to, &canonical, limits, cancel)?;
            return crate::finish_lines(canonical, false, b.len(), limits, cancel);
        }
        (P::CertTestDiscovery, P::Csv) => {
            let v = read(from, b, limits, cancel)?;
            let out = discovery_to_csv(&v, ctx, limits, cancel)?;
            return crate::finish_lines(out, lf, b.len(), limits, cancel);
        }
        (P::Csv, P::CertTestDiscovery) => {
            let v = csv_to_discovery(b, ctx, limits, cancel)?;
            let canonical = crate::canonical(v)?;
            read(to, &canonical, limits, cancel)?;
            return crate::finish_lines(canonical, false, b.len(), limits, cancel);
        }
        (P::CertAssuranceCase, P::Csv) => {
            let case = read(from, b, limits, cancel)?;
            let out = exchange::nodes(&case, ctx, limits, cancel)?;
            return crate::finish_lines(out, lf, b.len(), limits, cancel);
        }
        (P::Csv, P::CertAssuranceCase | P::CertExamination | P::CritxPlan) => {
            let value = exchange::from_table(to, b, limits, cancel)?;
            let canonical = crate::canonical(value)?;
            if to == P::CritxPlan {
                crate::foundation::read(to, &canonical, limits, cancel)?;
            } else {
                read(to, &canonical, limits, cancel)?;
            }
            return crate::finish_lines(canonical, false, b.len(), limits, cancel);
        }
        (P::CertExamination, P::Csv) => {
            let v = read(from, b, limits, cancel)?;
            let out = examination_to_csv(&v, ctx, limits, cancel)?;
            return crate::finish_lines(out, lf, b.len(), limits, cancel);
        }
        _ => {}
    }

    #[cfg(feature = "rst")]
    if matches!(
        from,
        P::CertExamination | P::CertAssuranceCase | P::CertPolicy
    ) && to == P::RstNeeds
    {
        let v = read(from, b, limits, cancel)?;
        let out = to_rst_needs(from, &v, ctx, limits, cancel)?;
        return crate::finish_lines(out, lf, b.len(), limits, cancel);
    }

    if matches!(from, P::CertExamination | P::CertAssuranceCase) && to == P::CritxInventory {
        let v = read(from, b, limits, cancel)?;
        let inv = if from == P::CertAssuranceCase {
            exchange::citations(&v, ctx, limits, cancel)?
        } else {
            examination_to_inventory(&v, ctx)?
        };
        let canonical = crate::canonical(inv)?;
        crate::foundation::read(to, &canonical, limits, cancel)?;
        return crate::finish_lines(canonical, false, b.len(), limits, cancel);
    }

    if (from, to) == (P::CritxPlan, P::CertPolicy) {
        let v = crate::foundation::read(from, b, limits, cancel)?;
        let pol = policy_gen::plan_to_policy(&v, ctx)?;
        let canonical = crate::canonical(pol)?;
        read(to, &canonical, limits, cancel)?;
        return crate::finish_lines(canonical, false, b.len(), limits, cancel);
    }

    if (from, to) == (P::CertAssuranceCase, P::CertPolicy) {
        let v = read(from, b, limits, cancel)?;
        let pol = policy_gen::assurance_case_to_policy(&v, ctx)?;
        let canonical = crate::canonical(pol)?;
        read(to, &canonical, limits, cancel)?;
        return crate::finish_lines(canonical, false, b.len(), limits, cancel);
    }

    #[cfg(feature = "workload")]
    if crate::is_workload(from) && to == P::CertPolicy {
        let pol = policy_gen::workload_to_policy(from, b, ctx, cancel)?;
        let canonical = crate::canonical(pol)?;
        read(to, &canonical, limits, cancel)?;
        return crate::finish_lines(canonical, false, b.len(), limits, cancel);
    }

    #[cfg(feature = "requirements")]
    if crate::is_requirements(from) && to == P::CertPolicy {
        let pol = policy_gen::requirements_to_policy(from, b, ctx, limits, cancel)?;
        let canonical = crate::canonical(pol)?;
        read(to, &canonical, limits, cancel)?;
        return crate::finish_lines(canonical, false, b.len(), limits, cancel);
    }

    let v = if crate::is_cert(from) {
        read(from, b, limits, cancel)?
    } else if crate::is_foundation(from) {
        crate::foundation::read(from, b, limits, cancel)?
    } else {
        let data;
        let source = if from == P::Json {
            b
        } else {
            data = bridge(from, P::Json, b, limits, cancel, false)?;
            &data
        };
        let doc = Document::parse_with_cancel(source, limits, cancel)?;
        crate::json_value(doc.root())?
    };

    if crate::is_cert(to) {
        validate::validate_profile(to, &v, b.len())?;
        let canonical = crate::canonical(v)?;
        read(to, &canonical, limits, cancel)?;
        crate::finish_lines(canonical, false, b.len(), limits, cancel)
    } else if crate::is_foundation(to) {
        let canonical = crate::canonical(v)?;
        crate::foundation::read(to, &canonical, limits, cancel)?;
        crate::finish_lines(canonical, false, b.len(), limits, cancel)
    } else if to == P::Json {
        let out = crate::canonical(v)?;
        crate::finish_lines(out, lf, b.len(), limits, cancel)
    } else {
        let bytes = serde_json::to_vec(&v)
            .map_err(|_err| Error::invalid("cert_json", "failed to serialize CERT JSON"))?;
        bridge(P::Json, to, &bytes, limits, cancel, lf)
    }
}
