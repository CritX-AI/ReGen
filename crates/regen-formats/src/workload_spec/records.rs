// SPDX-License-Identifier: Apache-2.0
//! Bidirectional tabular (`csv`, `jsonl`) projections for `critx.workload-spec/2`
//! and deterministic Foundation 0.3.0 `critx.inventory/1` bundle generation.
use super::{
    Context, DependencyCondition, DependencySpec, MAX_LIST_ITEMS, MAX_SERVICES, PortMapping,
    ResourceLimits, RestartPolicy, SPEC_PROFILE, ServiceSpec, SpecFormat, WorkloadSpec, build_tree,
    emit_for, emit_quadlet_extended, invalid, parse_spec, require, screens, spec_from_json_value,
    spec_to_json_value, unsupported, validate_target_constraints,
};
use crate::{
    Profile,
    rules::{Effect, Rule, SPELLING, value},
    source::{Budget, check_cancel},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const COLUMNS: [&str; 10] = [
    "service",
    "image",
    "ports",
    "user",
    "read_only",
    "restart",
    "cpus",
    "memory",
    "depends_on",
    "spec",
];

fn pointer_segment(key: &str) -> String {
    if key.contains('~') || key.contains('/') {
        key.replace('~', "~0").replace('/', "~1")
    } else {
        key.to_owned()
    }
}

fn format_user(svc: &ServiceSpec) -> String {
    let Some(u) = &svc.user else {
        return String::new();
    };
    match (&u.user, &u.group) {
        (Some(usr), Some(grp)) => format!("{usr}:{grp}"),
        (Some(usr), None) => usr.clone(),
        (None, Some(grp)) => format!(":{grp}"),
        (None, None) if u.run_as_non_root => "nonroot".to_owned(),
        (None, None) => String::new(),
    }
}

fn format_ports(ports: &[PortMapping]) -> String {
    ports
        .iter()
        .map(super::super::format_port_record)
        .collect::<Vec<_>>()
        .join(";")
}

fn format_depends_on(deps: &[DependencySpec]) -> String {
    deps.iter()
        .map(|d| format!("{}:{}", d.service, d.condition.as_str()))
        .collect::<Vec<_>>()
        .join(";")
}

fn service_row_values(
    spec: &WorkloadSpec,
    index: usize,
    svc: &ServiceSpec,
) -> Result<[String; 10]> {
    let full = spec_to_json_value(spec);
    let svc_val = full
        .get("services")
        .and_then(|s| s.get(&svc.id))
        .cloned()
        .ok_or_else(|| Error::invalid("workload_json", "missing serialized service entry"))?;
    let mut carrier = Map::new();
    carrier.insert("service".to_owned(), svc_val);
    if index == 0 {
        let mut stack = Map::new();
        for key in [
            "named_volumes",
            "networks",
            "config_handles",
            "secret_handles",
        ] {
            if let Some(v) = full.get(key) {
                stack.insert(key.to_owned(), v.clone());
            }
        }
        if !stack.is_empty() {
            carrier.insert("stack".to_owned(), Value::Object(stack));
        }
    }
    let spec_bytes = crate::canonical(Value::Object(carrier))?;
    let spec_json = String::from_utf8(spec_bytes)
        .map_err(|_e| Error::invalid("workload_json", "non-UTF-8 canonical service spec"))?;
    Ok([
        svc.id.clone(),
        svc.image.clone(),
        format_ports(&svc.ports),
        format_user(svc),
        if svc.read_only_rootfs {
            "true".to_owned()
        } else {
            "false".to_owned()
        },
        svc.restart.as_compose().to_owned(),
        svc.limits.cpus.clone().unwrap_or_default(),
        svc.limits.memory.clone().unwrap_or_default(),
        format_depends_on(&svc.depends_on),
        spec_json,
    ])
}

#[cfg(feature = "csv")]
pub(super) fn to_csv(
    spec: &WorkloadSpec,
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut rows = Vec::with_capacity(spec.services.len());
    for (idx, svc) in spec.services.iter().enumerate() {
        check_cancel(cancel)?;
        rows.push(service_row_values(spec, idx, svc)?.to_vec());
    }
    let out = crate::csv::encode_table(&COLUMNS, &rows, false, limits, cancel)?;
    if context.excluded.is_some() {
        record_export_moves(spec, true, context, limits.units)?;
    }
    Ok(out)
}

#[cfg(feature = "jsonl")]
pub(super) fn to_jsonl(
    spec: &WorkloadSpec,
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut budget = Budget::new(limits, cancel, 0)?;
    let mut out = Vec::new();
    for (idx, svc) in spec.services.iter().enumerate() {
        check_cancel(cancel)?;
        if idx > 0 {
            crate::source::append(&mut out, b"\n", limits.output_bytes)?;
        }
        let values = service_row_values(spec, idx, svc)?;
        let mut obj = Map::new();
        for (col, val) in COLUMNS.into_iter().zip(values) {
            obj.insert(col.to_owned(), Value::String(val));
        }
        let line = serde_json::to_vec(&Value::Object(obj))
            .map_err(|_e| Error::invalid("workload_json", "cannot serialize service JSONL row"))?;
        crate::source::append(&mut out, &line, limits.output_bytes)?;
    }
    budget.charge_named(out.capacity(), "workload JSONL rows")?;
    if context.excluded.is_some() {
        record_export_moves(spec, false, context, limits.units)?;
    }
    Ok(out)
}

fn record_export_moves(
    spec: &WorkloadSpec,
    csv: bool,
    context: &Context<'_>,
    max_units: u64,
) -> Result<()> {
    // Rule indices in WORKLOAD_TO_CSV_RULES / WORKLOAD_TO_JSONL_RULES:
    // 1: workload/root -> sequence
    // 2: workload/service -> record/object
    // 3: workload/service-id -> field/string (crossed)
    // 4: workload/image -> field/string
    // 5: workload/string -> field/string (rewritten)
    // 6: workload/* -> excluded (folded into spec JSON column)
    let tree = build_tree(None, spec, max_units)?;
    let mut carried = BTreeSet::new();
    carried.insert(String::new());
    context.moved("", "", 1);
    for (idx, svc) in spec.services.iter().enumerate() {
        let esc = pointer_segment(&svc.id);
        let svc_ptr = format!("/services/{esc}");
        context.moved(&svc_ptr, &format!("/{idx}"), 2);
        context.moved(&svc_ptr, &format!("/{idx}/service"), 3);
        carried.insert(svc_ptr.clone());

        let img_ptr = format!("{svc_ptr}/image");
        context.moved(&img_ptr, &format!("/{idx}/image"), 4);
        carried.insert(img_ptr);

        if svc.restart != RestartPolicy::No {
            let r_ptr = format!("{svc_ptr}/restart");
            context.moved(&r_ptr, &format!("/{idx}/restart"), 5);
            carried.insert(r_ptr);
        }
        if let Some(cpus) = &svc.limits.cpus
            && !cpus.is_empty()
        {
            let c_ptr = format!("{svc_ptr}/limits/cpus");
            context.moved(&c_ptr, &format!("/{idx}/cpus"), 5);
            carried.insert(c_ptr);
        }
        if let Some(mem) = &svc.limits.memory
            && !mem.is_empty()
        {
            let m_ptr = format!("{svc_ptr}/limits/memory");
            context.moved(&m_ptr, &format!("/{idx}/memory"), 5);
            carried.insert(m_ptr);
        }
    }
    let _ = csv;
    for node_idx in 0..tree.nodes.len() {
        let addr = tree.address(node_idx);
        if !carried.contains(&addr) {
            context.exclude_by(&addr, "normalization-loss", 6);
        }
    }
    Ok(())
}

fn parse_bool_cell(text: &str) -> Result<bool> {
    match text {
        "" | "false" => Ok(false),
        "true" => Ok(true),
        _ => Err(unsupported(
            "workload_row_field",
            "read_only must be \"true\", \"false\" or empty",
            0,
        )),
    }
}

fn parse_ports_cell(text: &str) -> Result<Vec<PortMapping>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut ports = Vec::new();
    for part in text.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            return Err(invalid(
                "invalid_port",
                "empty port segment in ports column",
            ));
        }
        require(
            ports.len() < MAX_LIST_ITEMS,
            "list_limit",
            "Too many ports in row",
        )?;
        let (service_port, short) = if let Some(value) = trimmed.strip_prefix("service=") {
            let (service, port) = value
                .split_once(',')
                .ok_or_else(|| invalid("invalid_port", "Missing Service target"))?;
            (Some(super::super::parse_port_u16(service)?), port)
        } else {
            (None, trimmed)
        };
        let mut port = super::super::parse_port_short(short)?;
        require(
            port.host_ip.is_none() || service_port.is_none(),
            "invalid_port",
            "A Service cannot restrict its listener to one host IP",
        )?;
        port.service_port = service_port;
        port.scope = super::PortScope::for_ports(port.published, service_port);
        ports.push(port);
    }
    Ok(ports)
}

fn parse_depends_cell(text: &str) -> Result<Vec<DependencySpec>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let screen = screens()?;
    let mut deps = Vec::new();
    for part in text.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            return Err(invalid(
                "invalid_depends_on",
                "empty dependency segment in depends_on column",
            ));
        }
        require(
            deps.len() < MAX_LIST_ITEMS,
            "list_limit",
            "Too many dependencies in row",
        )?;
        let (service, condition) = match trimmed.split_once(':') {
            Some((svc, cond)) => (svc, DependencyCondition::from_record(cond)?),
            None => (trimmed, DependencyCondition::ServiceStarted),
        };
        screen.validate_service_id(service)?;
        deps.push(DependencySpec {
            service: service.to_owned(),
            condition,
        });
    }
    deps.sort();
    Ok(deps)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: reconstructs WorkloadSpec from either full spec-bound rows (checking scalar consistency) or hand-authored scalar rows"
)]
fn spec_from_rows(
    columns: &[&str],
    rows: &[BTreeMap<String, String>],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<WorkloadSpec> {
    if !columns.contains(&"service") || !columns.contains(&"image") {
        return Err(unsupported(
            "workload_row_column",
            "service rows require at least \"service\" and \"image\" columns",
            0,
        ));
    }
    for &col in columns {
        if !COLUMNS.contains(&col) {
            return Err(unsupported(
                "workload_row_column",
                "unknown workload service column; expected service, image, ports, user, read_only, restart, cpus, memory, depends_on or spec",
                0,
            ));
        }
    }
    if rows.is_empty() || rows.len() > MAX_SERVICES {
        return Err(unsupported(
            "workload_spec_services",
            "supply between 1 and 64 service rows",
            0,
        ));
    }
    let screen = screens()?;
    let mut services_by_id = BTreeMap::new();
    let mut named_volumes = BTreeSet::new();
    let mut networks = BTreeSet::new();
    let mut config_handles = BTreeMap::new();
    let mut secret_handles = BTreeSet::new();

    for row in rows {
        check_cancel(cancel)?;
        let id = row
            .get("service")
            .map(String::as_str)
            .unwrap_or_default()
            .trim();
        screen.validate_service_id(id)?;
        if services_by_id.contains_key(id) {
            return Err(invalid("duplicate_service", "Duplicate service identifier"));
        }
        let spec_cell = row
            .get("spec")
            .map(String::as_str)
            .unwrap_or_default()
            .trim();
        let svc = if !spec_cell.is_empty() {
            let doc =
                crate::json::Document::parse_with_cancel(spec_cell.as_bytes(), limits, cancel)?;
            let carrier = crate::json_value(doc.root())?;
            let cobj = carrier.as_object().ok_or_else(|| {
                unsupported(
                    "workload_row_spec",
                    "spec column must hold a JSON object {\"service\": ...}",
                    0,
                )
            })?;
            for k in cobj.keys() {
                if !matches!(k.as_str(), "service" | "stack") {
                    return Err(unsupported(
                        "workload_row_spec",
                        "spec JSON allows only \"service\" and optional \"stack\" members",
                        0,
                    ));
                }
            }
            let svc_json = cobj.get("service").cloned().ok_or_else(|| {
                unsupported(
                    "workload_row_spec",
                    "spec JSON requires a \"service\" object",
                    0,
                )
            })?;
            let mut wrapper = Map::new();
            wrapper.insert("format".to_owned(), json!(SPEC_PROFILE));
            let mut svcs = Map::new();
            svcs.insert(id.to_owned(), svc_json);
            wrapper.insert("services".to_owned(), Value::Object(svcs));
            if let Some(stack_val) = cobj.get("stack") {
                let sobj = stack_val.as_object().ok_or_else(|| {
                    unsupported("workload_row_spec", "stack must be a JSON object", 0)
                })?;
                for (sk, sv) in sobj {
                    if !matches!(
                        sk.as_str(),
                        "named_volumes" | "networks" | "config_handles" | "secret_handles"
                    ) {
                        return Err(unsupported(
                            "workload_row_spec",
                            "unknown member in stack metadata",
                            0,
                        ));
                    }
                    wrapper.insert(sk.clone(), sv.clone());
                }
            }
            let parsed = spec_from_json_value(&Value::Object(wrapper))?;
            named_volumes.extend(parsed.named_volumes.iter().cloned());
            networks.extend(parsed.networks.iter().cloned());
            for (hk, hv) in &parsed.config_handles {
                config_handles.insert(hk.clone(), hv.clone());
            }
            secret_handles.extend(parsed.secret_handles.iter().cloned());
            let built = parsed
                .services
                .into_iter()
                .next()
                .ok_or_else(|| unsupported("workload_spec_services", "missing service", 0))?;

            // Verify every present scalar column agrees with the bound `spec` JSON.
            let expected_values = [
                ("service", built.id.clone()),
                ("image", built.image.clone()),
                ("ports", format_ports(&built.ports)),
                ("user", format_user(&built)),
                (
                    "read_only",
                    if built.read_only_rootfs {
                        "true".to_owned()
                    } else {
                        "false".to_owned()
                    },
                ),
                ("restart", built.restart.as_compose().to_owned()),
                ("cpus", built.limits.cpus.clone().unwrap_or_default()),
                ("memory", built.limits.memory.clone().unwrap_or_default()),
                ("depends_on", format_depends_on(&built.depends_on)),
            ];
            for (col_name, expected_val) in expected_values {
                if let Some(actual) = row.get(col_name)
                    && actual != &expected_val
                {
                    return Err(unsupported(
                        "workload_row_mismatch",
                        format!(
                            "column \"{col_name}\" contradicts the bound spec JSON for service \"{id}\""
                        ),
                        0,
                    ));
                }
            }
            built
        } else {
            let image = row
                .get("image")
                .map(String::as_str)
                .unwrap_or_default()
                .trim();
            screen.validate_image(image)?;
            let ports = parse_ports_cell(row.get("ports").map_or("", String::as_str))?;
            let user_cell = row.get("user").map_or("", String::as_str).trim();
            let user = if user_cell.is_empty() {
                None
            } else if user_cell == "nonroot" {
                Some(super::UserSpec {
                    user: None,
                    group: None,
                    run_as_non_root: true,
                })
            } else {
                Some(super::super::parse_user_str(user_cell, screen)?)
            };
            let read_only_rootfs =
                parse_bool_cell(row.get("read_only").map_or("", String::as_str).trim())?;
            let restart_cell = row.get("restart").map_or("", String::as_str).trim();
            let restart = if restart_cell.is_empty() {
                RestartPolicy::No
            } else {
                RestartPolicy::from_compose(restart_cell)?
            };
            let cpus = match row.get("cpus").map_or("", String::as_str).trim() {
                "" => None,
                s => {
                    screen.screen_literal_value(s)?;
                    Some(s.to_owned())
                }
            };
            let memory = match row.get("memory").map_or("", String::as_str).trim() {
                "" => None,
                s => {
                    screen.screen_literal_value(s)?;
                    Some(s.to_owned())
                }
            };
            let depends_on = parse_depends_cell(row.get("depends_on").map_or("", String::as_str))?;
            ServiceSpec {
                id: id.to_owned(),
                image: image.to_owned(),
                entrypoint: None,
                args: Vec::new(),
                working_dir: None,
                user,
                env: BTreeMap::new(),
                env_files: Vec::new(),
                ports,
                mounts: Vec::new(),
                healthcheck: None,
                liveness: None,
                restart,
                read_only_rootfs,
                no_new_privileges: false,
                cap_drop: Vec::new(),
                replicas: 1,
                limits: ResourceLimits { cpus, memory },
                update: None,
                depends_on,
                secret_handles: Vec::new(),
            }
        };
        for h in &svc.secret_handles {
            secret_handles.insert(h.clone());
        }
        services_by_id.insert(svc.id.clone(), svc);
    }

    Ok(WorkloadSpec {
        services: services_by_id.into_values().collect(),
        named_volumes,
        networks,
        config_handles,
        secret_handles,
    })
}

#[cfg(feature = "csv")]
pub(super) fn from_csv(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<WorkloadSpec> {
    let doc = crate::csv::Document::parse(bytes, limits, cancel)?;
    let (header, raw_rows) = doc.rows_with_header()?;
    if raw_rows.is_empty() {
        return Err(unsupported(
            "csv_header_only",
            "supply at least one service row beneath the CSV header",
            0,
        ));
    }
    let mut rows = Vec::with_capacity(raw_rows.len());
    for raw in &raw_rows {
        let mut map = BTreeMap::new();
        for (k, v) in header.iter().zip(raw) {
            map.insert((*k).to_owned(), (*v).to_owned());
        }
        rows.push(map);
    }
    let spec = spec_from_rows(&header, &rows, limits, cancel)?;
    if context.excluded.is_some() {
        record_import_moves(&header, &rows, context);
    }
    Ok(spec)
}

#[cfg(feature = "jsonl")]
pub(super) fn from_jsonl(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<WorkloadSpec> {
    let json_array = crate::jsonl::Document::parse_with_cancel(bytes, limits, cancel)?
        .to_json_checked(limits, cancel)?;
    let doc = crate::json::Document::parse_with_cancel(&json_array, limits, cancel)?;
    let val = crate::json_value(doc.root())?;
    let arr = val
        .as_array()
        .ok_or_else(|| unsupported("workload_row_object", "expected JSON Lines stream", 0))?;
    if arr.is_empty() {
        return Err(unsupported(
            "workload_spec_services",
            "supply at least one service object in JSON Lines stream",
            0,
        ));
    }
    let mut col_set = Vec::new();
    let mut rows = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item.as_object().ok_or_else(|| {
            unsupported(
                "workload_row_object",
                "every JSON Lines record must be an object",
                0,
            )
        })?;
        let mut map = BTreeMap::new();
        for (k, v) in obj {
            if !col_set.iter().any(|c: &String| c == k) {
                col_set.push(k.clone());
            }
            let text = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) if k == "read_only" => b.to_string(),
                _ => {
                    return Err(unsupported(
                        "workload_row_field",
                        "service row fields must be strings (or boolean for read_only)",
                        0,
                    ));
                }
            };
            map.insert(k.clone(), text);
        }
        rows.push(map);
    }
    let col_refs: Vec<&str> = col_set.iter().map(String::as_str).collect();
    let spec = spec_from_rows(&col_refs, &rows, limits, cancel)?;
    if context.excluded.is_some() {
        record_import_moves(&col_refs, &rows, context);
    }
    Ok(spec)
}

fn record_import_moves(columns: &[&str], rows: &[BTreeMap<String, String>], context: &Context<'_>) {
    // Rule indices in CSV_TO_WORKLOAD_RULES / JSONL_TO_WORKLOAD_RULES:
    // 1: table/stream -> workload/root
    // 2: record/object -> workload/service
    // 3: field/string ("service") -> workload/service-id (crossed)
    // 4: field/string ("image") -> workload/image
    // 5: field/string (scalar) -> workload/string (rewritten)
    // 6: remaining columns/keys -> excluded
    context.moved("", "", 1);
    for (idx, row) in rows.iter().enumerate() {
        let Some(id) = row.get("service").map(|s| s.trim()) else {
            continue;
        };
        let esc = pointer_segment(id);
        let svc_ptr = format!("/services/{esc}");
        context.moved(&format!("/{idx}"), &svc_ptr, 2);
        for &col in columns {
            let src = format!("/{idx}/{}", pointer_segment(col));
            match col {
                "service" => {
                    context.moved(&src, &svc_ptr, 3);
                    context.exclude_by(&src, "normalization-loss", 6);
                }
                "image" => {
                    context.moved(&src, &format!("{svc_ptr}/image"), 4);
                    context.exclude_by(&src, "normalization-loss", 6);
                }
                _ => context.exclude_by(&src, "normalization-loss", 6),
            }
        }
    }
}

/// Render deterministic canonical `compose.yaml` and per-service `services/<id>.container`
/// Quadlet unit bytes for `compose-to-critx-inventory-checked`.
pub(crate) fn inventory_entries(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(WorkloadSpec, Vec<(String, Vec<u8>)>)> {
    super::admit_input(bytes, limits, cancel)?;
    let spec = parse_spec(SpecFormat::Compose, bytes)?;
    let mut compose_bytes = emit_for(SpecFormat::Compose, &spec)?;
    if !compose_bytes.ends_with(b"\n") {
        compose_bytes.push(b'\n');
    }
    let mut entries = Vec::with_capacity(1 + spec.services.len());
    entries.push(("compose.yaml".to_owned(), compose_bytes));
    for svc in &spec.services {
        check_cancel(cancel)?;
        let single = WorkloadSpec {
            services: vec![svc.clone()],
            named_volumes: BTreeSet::new(),
            networks: BTreeSet::new(),
            config_handles: BTreeMap::new(),
            secret_handles: svc.secret_handles.iter().cloned().collect(),
        };
        validate_target_constraints(&single, SpecFormat::Quadlet)?;
        let mut unit = emit_quadlet_extended(&single);
        if !unit.ends_with(b"\n") {
            unit.push(b'\n');
        }
        entries.push((format!("services/{}.container", svc.id), unit));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((spec, entries))
}

const fn rewritten(
    source: &'static [&'static str],
    target: &'static [&'static str],
    when: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(source),
        when,
        effect: Effect::Rewritten { target },
    }
}

const fn mapped_when(
    source: &'static [&'static str],
    target: &'static [&'static str],
    when: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(source),
        when,
        effect: Effect::Mapped { target },
    }
}

const fn refuse_code(code: &'static str, when: &'static str) -> Rule {
    Rule {
        universe: "typed_values",
        source: None,
        when,
        effect: Effect::Refused { code },
    }
}

#[cfg(feature = "csv")]
pub(super) const WORKLOAD_TO_CSV_RULES: &[Rule] = &[
    value(&[], &[]),
    rewritten(&["workload", "root"], &["csv", "table"], ""),
    value(&["workload", "service"], &["csv", "record"]),
    mapped_when(&["workload", "service-id"], &["csv", "field"], "service id"),
    value(&["workload", "image"], &["csv", "field"]),
    rewritten(&["workload", "string"], &["csv", "field"], "scalar column"),
    Rule {
        universe: "typed_values",
        source: None,
        when: "folded into spec JSON column",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

#[cfg(feature = "csv")]
pub(super) const CSV_TO_WORKLOAD_RULES: &[Rule] = &[
    value(&[], &[]),
    rewritten(&["csv", "table"], &["workload", "root"], ""),
    value(&["csv", "record"], &["workload", "service"]),
    mapped_when(&["csv", "field"], &["workload", "service-id"], "service id"),
    mapped_when(&["csv", "field"], &["workload", "image"], "image digest"),
    rewritten(&["csv", "field"], &["workload", "string"], "scalar field"),
    Rule {
        universe: "typed_values",
        source: None,
        when: "column header or spec carrier",
        effect: Effect::Excluded,
    },
    refuse_code("csv_header_only", "header without service rows"),
    refuse_code("workload_*", "invalid spec or row mismatch"),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

#[cfg(feature = "jsonl")]
pub(super) const WORKLOAD_TO_JSONL_RULES: &[Rule] = &[
    value(&[], &[]),
    rewritten(
        &["workload", "root"],
        &["jsonl", "ordered-record-stream"],
        "",
    ),
    value(&["workload", "service"], &["json", "object"]),
    mapped_when(
        &["workload", "service-id"],
        &["json", "string"],
        "service id",
    ),
    value(&["workload", "image"], &["json", "string"]),
    rewritten(
        &["workload", "string"],
        &["json", "string"],
        "scalar column",
    ),
    Rule {
        universe: "typed_values",
        source: None,
        when: "folded into spec JSON column",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

#[cfg(feature = "jsonl")]
pub(super) const JSONL_TO_WORKLOAD_RULES: &[Rule] = &[
    value(&[], &[]),
    rewritten(
        &["jsonl", "ordered-record-stream"],
        &["workload", "root"],
        "",
    ),
    value(&["json", "object"], &["workload", "service"]),
    mapped_when(
        &["json", "string"],
        &["workload", "service-id"],
        "service id",
    ),
    mapped_when(&["json", "string"], &["workload", "image"], "image digest"),
    rewritten(&["json", "string"], &["workload", "string"], "scalar field"),
    Rule {
        universe: "typed_values",
        source: None,
        when: "column key or spec carrier",
        effect: Effect::Excluded,
    },
    refuse_code("workload_*", "invalid spec or row mismatch"),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

pub(super) fn rules_for(source: Profile, target: Profile) -> Option<&'static [Rule]> {
    match (source, target) {
        #[cfg(feature = "csv")]
        (Profile::Compose, Profile::Csv) => Some(WORKLOAD_TO_CSV_RULES),
        #[cfg(feature = "csv")]
        (Profile::Csv, Profile::Compose) => Some(CSV_TO_WORKLOAD_RULES),
        #[cfg(feature = "jsonl")]
        (Profile::Compose, Profile::Jsonl) => Some(WORKLOAD_TO_JSONL_RULES),
        #[cfg(feature = "jsonl")]
        (Profile::Jsonl, Profile::Compose) => Some(JSONL_TO_WORKLOAD_RULES),
        _ => None,
    }
}
