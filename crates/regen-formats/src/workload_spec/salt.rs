// SPDX-License-Identifier: Apache-2.0
//! Bounded SaltStack SLS (`docker_container.running`, `podman.running`,
//! `container_resource.running`) reader and `salt-call --local state.show_sls` emitter.

use super::{
    DependencyCondition, DependencySpec, EnvSource, Healthcheck, MAX_LIST_ITEMS, MAX_SERVICES,
    MountKind, MountSpec, ProbeAction, ResourceLimits, RestartPolicy, ServiceSpec, WorkloadSpec,
    format_depends_on_label, format_port_short, format_user_spec, healthcheck_test_array, invalid,
    order_services_topologically, parse_depends_on_label, parse_healthcheck_test, parse_port_short,
    parse_string_or_list, parse_user_str, parse_volume_short, parse_yaml_single_json, require,
    screens, split_shell_words, yaml_scalar,
};
use regen_core::Result;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const FORBIDDEN_STATES: &[&str] = &["cmd.run", "cmd.script", "cmd.wait", "cmd.call", "cmd"];

pub(super) const CONTAINER_STATES: &[&str] = &[
    "docker_container.running",
    "podman.running",
    "container_resource.running",
    "docker_container",
    "podman",
];

fn check_no_salt_templates(text: &str) -> Result<()> {
    if text.starts_with("#!") {
        return Err(invalid(
            "salt_template_forbidden",
            "Salt renderer shebangs (#!py / #!mako / #!jinja) are refused in offline review",
        ));
    }
    if text.contains("{{")
        || text.contains("}}")
        || text.contains("{%")
        || text.contains("%}")
        || text.contains("{#")
    {
        return Err(invalid(
            "salt_template_forbidden",
            "Jinja template expressions are refused in offline Salt SLS review",
        ));
    }
    Ok(())
}

fn collect_salt_args(items: &[Value]) -> Result<BTreeMap<String, Value>> {
    require(
        items.len() <= MAX_LIST_ITEMS,
        "arguments_shape",
        "Salt state argument list exceeds maximum length",
    )?;
    let mut args = BTreeMap::new();
    for item in items {
        if let Some(s) = item.as_str() {
            if s == "run" || s == "script" {
                return Err(invalid(
                    "imperative_cmd_forbidden",
                    "Salt cmd execution states are refused",
                ));
            }
            continue;
        }
        let map = item.as_object().ok_or_else(|| {
            invalid(
                "invalid_encoding_or_structure",
                "Salt state list entries must be single-key mappings",
            )
        })?;
        for (k, v) in map {
            require(
                !args.contains_key(k),
                "duplicate_key",
                "Duplicate Salt state argument key",
            )?;
            args.insert(k.clone(), v.clone());
        }
    }
    Ok(args)
}

fn extract_salt_requisites(args: &BTreeMap<String, Value>) -> Vec<String> {
    let mut deps = Vec::new();
    for key in ["require", "watch", "onchanges"] {
        if let Some(Value::Array(items)) = args.get(key) {
            for item in items {
                if let Some(map) = item.as_object() {
                    for val in map.values() {
                        if let Some(s) = val.as_str() {
                            deps.push(s.to_owned());
                        }
                    }
                } else if let Some(s) = item.as_str() {
                    deps.push(s.to_owned());
                }
            }
        }
    }
    deps
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: parses SaltStack SLS container state definitions with fail-closed Jinja and cmd refusal"
)]
pub(super) fn parse_salt(input: &[u8]) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let raw_text = std::str::from_utf8(input)
        .map_err(|_err| invalid("invalid_encoding_or_structure", "Salt SLS must be UTF-8"))?;
    check_no_salt_templates(raw_text)?;

    let root = parse_yaml_single_json(input)?;
    let top = root
        .as_object()
        .ok_or_else(|| invalid("salt_root", "Salt SLS root must be a YAML mapping"))?;

    let mut services: BTreeMap<String, ServiceSpec> = BTreeMap::new();
    let mut id_to_service: BTreeMap<String, String> = BTreeMap::new();
    let mut raw_deps: Vec<(String, Vec<String>)> = Vec::new();
    let mut named_volumes = BTreeSet::new();
    let mut secret_handles = BTreeSet::new();

    for (state_id, decl_val) in top {
        let decl_map: &Map<String, Value> = match decl_val.as_object() {
            Some(m) => m,
            None => continue,
        };
        for bad in FORBIDDEN_STATES {
            if decl_map.contains_key(*bad) {
                return Err(invalid(
                    "imperative_cmd_forbidden",
                    "Salt cmd.run / cmd.script states are refused in offline container review",
                ));
            }
        }
        let Some((state_key, arg_list)) = CONTAINER_STATES
            .iter()
            .find_map(|s| decl_map.get(*s).and_then(Value::as_array).map(|a| (*s, a)))
        else {
            continue;
        };
        if matches!(state_key, "docker_container" | "podman")
            && !arg_list.iter().any(|v| v.as_str() == Some("running"))
        {
            continue;
        }
        require(
            services.len() < MAX_SERVICES,
            "services_count",
            "Supply at most 64 Salt container states",
        )?;

        let params = collect_salt_args(arg_list)?;
        let svc_id = params
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(state_id.as_str());
        screen.validate_service_id(svc_id)?;
        let image = params.get("image").and_then(Value::as_str).ok_or_else(|| {
            invalid(
                "image_type_or_length",
                "Salt container state requires image",
            )
        })?;
        screen.validate_image(image)?;

        let entrypoint = match params.get("entrypoint") {
            Some(v) if !v.is_null() => {
                let list = parse_string_or_list(v, "invalid_entrypoint")?;
                for item in &list {
                    screen.screen_literal_value(item)?;
                }
                Some(list)
            }
            _ => None,
        };
        let args = match params.get("command") {
            Some(v) if !v.is_null() => {
                let list = parse_string_or_list(v, "arguments_shape")?;
                for item in &list {
                    screen.screen_literal_value(item)?;
                }
                list
            }
            _ => Vec::new(),
        };
        let working_dir = match params.get("working_dir").or_else(|| params.get("workdir")) {
            Some(Value::String(s)) => {
                require(
                    s.starts_with('/') && s.len() <= 256,
                    "invalid_working_dir",
                    "working_dir must be an absolute path",
                )?;
                screen.screen_literal_value(s)?;
                Some(s.clone())
            }
            Some(_) => {
                return Err(invalid(
                    "invalid_working_dir",
                    "working_dir must be a string",
                ));
            }
            None => None,
        };
        let user = match params.get("user") {
            Some(Value::String(s)) => Some(parse_user_str(s, screen)?),
            Some(Value::Number(n)) => Some(parse_user_str(&n.to_string(), screen)?),
            Some(_) => return Err(invalid("invalid_user", "user must be string or uid")),
            None => None,
        };

        let mut env = BTreeMap::new();
        if let Some(env_val) = params.get("environment").or_else(|| params.get("env")) {
            match env_val {
                Value::Object(map) => {
                    for (k, v) in map {
                        let s = match v {
                            Value::String(s) => s.clone(),
                            Value::Number(n) => n.to_string(),
                            Value::Bool(b) => b.to_string(),
                            _ => {
                                return Err(invalid(
                                    "invalid_env_value",
                                    "Salt environment values must be scalars",
                                ));
                            }
                        };
                        screen.screen_literal_env(k, &s)?;
                        env.insert(k.clone(), EnvSource::Literal { value: s });
                    }
                }
                Value::Array(arr) => {
                    for item in arr {
                        match item {
                            Value::String(entry) => {
                                let (k, v) = entry.split_once('=').ok_or_else(|| {
                                    invalid("environment_pair", "Supply KEY=VALUE env entries")
                                })?;
                                screen.screen_literal_env(k, v)?;
                                env.insert(
                                    k.to_owned(),
                                    EnvSource::Literal {
                                        value: v.to_owned(),
                                    },
                                );
                            }
                            Value::Object(m) => {
                                for (k, v) in m {
                                    let s = match v {
                                        Value::String(s) => s.clone(),
                                        Value::Number(n) => n.to_string(),
                                        Value::Bool(b) => b.to_string(),
                                        _ => {
                                            return Err(invalid(
                                                "invalid_env_value",
                                                "Salt environment values must be scalars",
                                            ));
                                        }
                                    };
                                    screen.screen_literal_env(k, &s)?;
                                    env.insert(k.clone(), EnvSource::Literal { value: s });
                                }
                            }
                            _ => {
                                return Err(invalid(
                                    "invalid_env_value",
                                    "Salt environment entries must be KEY=VALUE or mapping",
                                ));
                            }
                        }
                    }
                }
                _ => {
                    return Err(invalid(
                        "environment_map",
                        "Salt environment must be a list or mapping",
                    ));
                }
            }
        }

        let mut env_files = Vec::new();
        if let Some(ef) = params.get("env_file") {
            for f in parse_string_or_list(ef, "invalid_env_file")? {
                screen.screen_handle_name(&f)?;
                env_files.push(f);
            }
        }

        let mut svc_secrets = Vec::new();
        if let Some(secs) = params.get("secrets") {
            for s in parse_string_or_list(secs, "invalid_handle")? {
                screen.screen_handle_name(&s)?;
                secret_handles.insert(s.clone());
                svc_secrets.push(s);
            }
        }

        let mut ports = Vec::new();
        if let Some(pv) = params.get("port_bindings").or_else(|| params.get("ports")) {
            for p in parse_string_or_list(pv, "invalid_port")? {
                ports.push(parse_port_short(&p)?);
            }
        }

        let mut mounts = Vec::new();
        if let Some(bv) = params.get("binds").or_else(|| params.get("volumes")) {
            for b in parse_string_or_list(bv, "invalid_mount")? {
                screen.screen_literal_value(&b)?;
                let m = parse_volume_short(&b, &named_volumes)?;
                if m.kind == MountKind::Volume
                    && let Some(src) = &m.source
                {
                    named_volumes.insert(src.clone());
                }
                mounts.push(m);
            }
        }
        if let Some(tv) = params.get("tmpfs") {
            match tv {
                Value::Object(map) => {
                    for target in map.keys() {
                        require(
                            target.starts_with('/'),
                            "invalid_mount",
                            "Tmpfs target must be an absolute path",
                        )?;
                        screen.screen_literal_value(target)?;
                        mounts.push(MountSpec {
                            kind: MountKind::Tmpfs,
                            source: None,
                            target: target.clone(),
                            read_only: false,
                        });
                    }
                }
                Value::Array(arr) => {
                    for item in arr {
                        let raw = item.as_str().ok_or_else(|| {
                            invalid("invalid_mount", "Tmpfs entries must be path strings")
                        })?;
                        let target = raw.split(':').next().unwrap_or(raw);
                        require(
                            target.starts_with('/'),
                            "invalid_mount",
                            "Tmpfs target must be an absolute path",
                        )?;
                        screen.screen_literal_value(target)?;
                        mounts.push(MountSpec {
                            kind: MountKind::Tmpfs,
                            source: None,
                            target: target.to_owned(),
                            read_only: false,
                        });
                    }
                }
                _ => return Err(invalid("invalid_mount", "Invalid Salt tmpfs shape")),
            }
        }

        let read_only_rootfs = params
            .get("read_only")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut no_new_privileges = false;
        if let Some(so) = params.get("security_opt") {
            for opt in parse_string_or_list(so, "invalid_security_opt")? {
                screen.screen_literal_value(&opt)?;
                if opt.starts_with("no-new-privileges") {
                    no_new_privileges = true;
                }
            }
        }
        let mut cap_drop = Vec::new();
        if let Some(cd) = params.get("cap_drop") {
            for c in parse_string_or_list(cd, "invalid_capability")? {
                screen.screen_literal_value(&c)?;
                cap_drop.push(c);
            }
        }
        let cpus = params.get("cpus").and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        });
        if let Some(c) = &cpus {
            screen.screen_literal_value(c)?;
        }
        let memory = params
            .get("mem_limit")
            .or_else(|| params.get("memory"))
            .and_then(|v| match v {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            });
        if let Some(m) = &memory {
            screen.screen_literal_value(m)?;
        }

        let healthcheck = match params.get("healthcheck") {
            Some(Value::Object(map)) => {
                let test_val = map.get("test").ok_or_else(|| {
                    invalid("invalid_healthcheck", "Salt healthcheck requires test")
                })?;
                let list = parse_string_or_list(test_val, "invalid_healthcheck")?;
                let action = parse_healthcheck_test(&list, screen)?;
                let interval = map
                    .get("interval")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let timeout = map
                    .get("timeout")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let retries = map
                    .get("retries")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok());
                let start_period = map
                    .get("start_period")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                Some(Healthcheck {
                    action,
                    interval,
                    timeout,
                    retries,
                    start_period,
                })
            }
            Some(Value::String(s)) => {
                let words = split_shell_words(s)?;
                for w in &words {
                    screen.screen_literal_value(w)?;
                }
                Some(Healthcheck {
                    action: ProbeAction::Exec { command: words },
                    interval: None,
                    timeout: None,
                    retries: None,
                    start_period: None,
                })
            }
            Some(_) => {
                return Err(invalid(
                    "invalid_healthcheck",
                    "Salt healthcheck must be a mapping or command string",
                ));
            }
            None => None,
        };

        let restart = match params.get("restart_policy").and_then(Value::as_str) {
            Some(s) => RestartPolicy::from_compose(s.split(':').next().unwrap_or(s))?,
            None => RestartPolicy::No,
        };

        let mut depends_on = Vec::new();
        if let Some(labels) = params.get("labels").and_then(Value::as_object) {
            for (lk, lv) in labels {
                let vs = lv.as_str().unwrap_or_default();
                if lk == "io.critx.depends-on" {
                    depends_on.extend(parse_depends_on_label(vs, screen)?);
                } else {
                    screen.screen_literal_value(lk)?;
                    screen.screen_literal_value(vs)?;
                }
            }
        }
        let reqs = extract_salt_requisites(&params);
        depends_on.sort();
        depends_on.dedup();

        require(
            !services.contains_key(svc_id),
            "duplicate_service",
            "Duplicate Salt container service name",
        )?;
        id_to_service.insert(state_id.clone(), svc_id.to_owned());
        raw_deps.push((svc_id.to_owned(), reqs));
        services.insert(
            svc_id.to_owned(),
            ServiceSpec {
                id: svc_id.to_owned(),
                image: image.to_owned(),
                entrypoint,
                args,
                working_dir,
                user,
                env,
                env_files,
                ports,
                mounts,
                healthcheck,
                liveness: None,
                restart,
                read_only_rootfs,
                no_new_privileges,
                cap_drop,
                replicas: 1,
                limits: ResourceLimits { cpus, memory },
                update: None,
                depends_on,
                secret_handles: svc_secrets,
            },
        );
    }

    require(
        !services.is_empty(),
        "services_count",
        "Salt SLS must declare at least one docker_container.running or podman.running state",
    )?;

    for (svc_id, reqs) in raw_deps {
        if let Some(svc) = services.get_mut(&svc_id) {
            for req in reqs {
                let target = id_to_service.get(&req).cloned().unwrap_or(req);
                if !svc.depends_on.iter().any(|d| d.service == target) {
                    svc.depends_on.push(DependencySpec {
                        service: target,
                        condition: DependencyCondition::ServiceStarted,
                    });
                }
            }
            svc.depends_on.sort();
            svc.depends_on.dedup();
        }
    }

    Ok(WorkloadSpec {
        services: services.into_values().collect(),
        named_volumes,
        networks: BTreeSet::new(),
        config_handles: BTreeMap::new(),
        secret_handles,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: emits canonical SaltStack SLS validated by salt-call --local state.show_sls"
)]
pub(super) fn emit_salt(spec: &WorkloadSpec) -> Vec<u8> {
    let ordered = order_services_topologically(&spec.services);
    let mut out = String::new();
    for (idx, svc) in ordered.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let _ = writeln!(out, "{}:", svc.id);
        out.push_str("  docker_container.running:\n");
        let _ = writeln!(out, "    - name: {}", yaml_scalar(&svc.id));
        let _ = writeln!(out, "    - image: {}", yaml_scalar(&svc.image));
        if let Some(ep) = &svc.entrypoint {
            out.push_str(if ep.is_empty() {
                "    - entrypoint: []\n"
            } else {
                "    - entrypoint:\n"
            });
            for item in ep {
                let _ = writeln!(out, "        - {}", yaml_scalar(item));
            }
        }
        if !svc.args.is_empty() {
            out.push_str("    - command:\n");
            for arg in &svc.args {
                let _ = writeln!(out, "        - {}", yaml_scalar(arg));
            }
        }
        if let Some(wd) = &svc.working_dir {
            let _ = writeln!(out, "    - working_dir: {}", yaml_scalar(wd));
        }
        if let Some(u) = svc.user.as_ref().and_then(format_user_spec) {
            let _ = writeln!(out, "    - user: {}", yaml_scalar(&u));
        }
        let lit_env: Vec<String> = svc
            .env
            .iter()
            .filter_map(|(k, v)| match v {
                EnvSource::Literal { value } => Some(format!("{k}={value}")),
                _ => None,
            })
            .collect();
        if !lit_env.is_empty() {
            out.push_str("    - environment:\n");
            for pair in lit_env {
                let _ = writeln!(out, "        - {}", yaml_scalar(&pair));
            }
        }
        if !svc.env_files.is_empty() {
            out.push_str("    - env_file:\n");
            for ef in &svc.env_files {
                let _ = writeln!(out, "        - {}", yaml_scalar(ef));
            }
        }
        if !svc.secret_handles.is_empty() {
            out.push_str("    - secrets:\n");
            for sec in &svc.secret_handles {
                let _ = writeln!(out, "        - {}", yaml_scalar(sec));
            }
        }
        if !svc.ports.is_empty() {
            out.push_str("    - port_bindings:\n");
            for p in &svc.ports {
                let _ = writeln!(out, "        - {}", yaml_scalar(&format_port_short(p)));
            }
        }
        let non_tmpfs: Vec<&MountSpec> = svc
            .mounts
            .iter()
            .filter(|m| m.kind != MountKind::Tmpfs)
            .collect();
        if !non_tmpfs.is_empty() {
            out.push_str("    - binds:\n");
            for m in non_tmpfs {
                let src = m.source.as_deref().unwrap_or("data");
                let ro = if m.read_only { ":ro" } else { "" };
                let _ = writeln!(
                    out,
                    "        - {}",
                    yaml_scalar(&format!("{src}:{}{ro}", m.target))
                );
            }
        }
        let tmpfs: Vec<&MountSpec> = svc
            .mounts
            .iter()
            .filter(|m| m.kind == MountKind::Tmpfs)
            .collect();
        if !tmpfs.is_empty() {
            out.push_str("    - tmpfs:\n");
            for m in tmpfs {
                let _ = writeln!(out, "        {}: \"rw\"", yaml_scalar(&m.target));
            }
        }
        if svc.read_only_rootfs {
            out.push_str("    - read_only: true\n");
        }
        if svc.no_new_privileges {
            out.push_str("    - security_opt:\n        - \"no-new-privileges:true\"\n");
        }
        if !svc.cap_drop.is_empty() {
            out.push_str("    - cap_drop:\n");
            for cap in &svc.cap_drop {
                let _ = writeln!(out, "        - {}", yaml_scalar(cap));
            }
        }
        if let Some(cpus) = &svc.limits.cpus {
            let _ = writeln!(out, "    - cpus: {}", yaml_scalar(cpus));
        }
        if let Some(mem) = &svc.limits.memory {
            let _ = writeln!(out, "    - mem_limit: {}", yaml_scalar(mem));
        }
        if let Some(hc) = &svc.healthcheck {
            out.push_str("    - healthcheck:\n        test:\n");
            for item in healthcheck_test_array(hc) {
                let _ = writeln!(out, "          - {}", yaml_scalar(&item));
            }
            if let Some(iv) = &hc.interval {
                let _ = writeln!(out, "        interval: {}", yaml_scalar(iv));
            }
            if let Some(to) = &hc.timeout {
                let _ = writeln!(out, "        timeout: {}", yaml_scalar(to));
            }
            if let Some(rt) = hc.retries {
                let _ = writeln!(out, "        retries: {rt}");
            }
            if let Some(sp) = &hc.start_period {
                let _ = writeln!(out, "        start_period: {}", yaml_scalar(sp));
            }
        }
        let _ = writeln!(
            out,
            "    - restart_policy: {}",
            yaml_scalar(svc.restart.as_compose())
        );
        out.push_str("    - labels:\n");
        let _ = writeln!(out, "        io.critx.workload: {}", yaml_scalar(&svc.id));
        if !svc.depends_on.is_empty() {
            let encoded = format_depends_on_label(&svc.depends_on);
            let _ = writeln!(
                out,
                "        io.critx.depends-on: {}",
                yaml_scalar(&encoded)
            );
        }
        if !svc.depends_on.is_empty() {
            out.push_str("    - require:\n");
            for dep in &svc.depends_on {
                let _ = writeln!(
                    out,
                    "        - docker_container: {}",
                    yaml_scalar(&dep.service)
                );
            }
        }
    }
    out.into_bytes()
}
