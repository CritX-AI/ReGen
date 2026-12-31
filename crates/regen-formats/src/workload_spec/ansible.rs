// SPDX-License-Identifier: Apache-2.0
//! Bounded Ansible playbook (`containers.podman.podman_container` /
//! `community.docker.docker_container`) reader and canonical emitter.

use super::{
    DependencyCondition, DependencySpec, EnvSource, Healthcheck, MAX_LIST_ITEMS, MAX_SERVICES,
    MountKind, MountSpec, ProbeAction, ResourceLimits, RestartPolicy, SPEC_LIMITS, ServiceSpec,
    WorkloadSpec, format_depends_on_label, format_user_spec, healthcheck_cmd_words, invalid,
    order_services_topologically, parse_depends_on_label, parse_port_short, parse_string_or_list,
    parse_user_str, parse_volume_short, parse_yaml_single_json, quote_shell_word, require, screens,
    split_shell_words, yaml_scalar,
};
use crate::yaml;
use regen_core::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const FORBIDDEN_MODULES: &[&str] = &[
    "shell",
    "ansible.builtin.shell",
    "ansible.legacy.shell",
    "raw",
    "ansible.builtin.raw",
    "ansible.legacy.raw",
    "command",
    "ansible.builtin.command",
    "ansible.legacy.command",
    "script",
    "ansible.builtin.script",
    "ansible.legacy.script",
    "expect",
    "ansible.builtin.expect",
];

pub(super) const CONTAINER_MODULES: &[&str] = &[
    "containers.podman.podman_container",
    "community.docker.docker_container",
    "podman_container",
    "docker_container",
];

fn check_no_templates(text: &str) -> Result<()> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("!vault")
        || lower.contains("ansible_vault")
        || lower.contains("lookup(")
        || lower.contains("query(")
    {
        return Err(invalid(
            "inline_secret_forbidden",
            "Ansible vault or dynamic lookup expressions are refused; supply static public literals",
        ));
    }
    if text.contains("{{") || text.contains("{%") {
        return Err(invalid(
            "unrendered_template_forbidden",
            "Unrendered Jinja template expressions are refused in offline Ansible playbooks",
        ));
    }
    Ok(())
}

fn check_value_no_templates(value: &Value, depth: usize) -> Result<()> {
    require(
        depth <= 24,
        "invalid_encoding_or_structure",
        "Ansible structure exceeds maximum nesting depth",
    )?;
    match value {
        Value::String(s) => check_no_templates(s),
        Value::Array(items) => {
            for item in items {
                check_value_no_templates(item, depth + 1)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, v) in map {
                check_no_templates(k)?;
                check_value_no_templates(v, depth + 1)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn parse_ansible_restart(value: &str) -> Result<RestartPolicy> {
    let base = value.split(':').next().unwrap_or(value).trim();
    RestartPolicy::from_compose(base)
}

fn parse_ansible_healthcheck(
    params: &serde_json::Map<String, Value>,
) -> Result<Option<Healthcheck>> {
    let screen = screens()?;
    let Some(hc_val) = params.get("healthcheck") else {
        return Ok(None);
    };
    let mut interval = params
        .get("healthcheck_interval")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut timeout = params
        .get("healthcheck_timeout")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut retries = params
        .get("healthcheck_retries")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok());
    let mut start_period = params
        .get("healthcheck_start_period")
        .and_then(Value::as_str)
        .map(str::to_owned);

    let command = match hc_val {
        Value::String(s) => {
            let words = split_shell_words(s)?;
            require(
                !words.is_empty(),
                "invalid_healthcheck",
                "Ansible healthcheck command must be nonempty",
            )?;
            words
        }
        Value::Array(arr) => {
            let mut words = parse_string_or_list(hc_val, "invalid_healthcheck")?;
            if words
                .first()
                .is_some_and(|w| w == "CMD" || w == "CMD-SHELL")
            {
                words.remove(0);
            }
            require(
                !words.is_empty() && arr.len() <= MAX_LIST_ITEMS,
                "invalid_healthcheck",
                "Ansible healthcheck list must be nonempty",
            )?;
            words
        }
        Value::Object(map) => {
            let test_val = map.get("test").ok_or_else(|| {
                invalid(
                    "invalid_healthcheck",
                    "Ansible healthcheck mapping requires test",
                )
            })?;
            let mut words = parse_string_or_list(test_val, "invalid_healthcheck")?;
            if words
                .first()
                .is_some_and(|w| w == "CMD" || w == "CMD-SHELL")
            {
                words.remove(0);
            }
            require(
                !words.is_empty(),
                "invalid_healthcheck",
                "Ansible healthcheck test must be nonempty",
            )?;
            if interval.is_none() {
                interval = map
                    .get("interval")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            if timeout.is_none() {
                timeout = map
                    .get("timeout")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            if retries.is_none() {
                retries = map
                    .get("retries")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok());
            }
            if start_period.is_none() {
                start_period = map
                    .get("start_period")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            words
        }
        _ => {
            return Err(invalid(
                "invalid_healthcheck",
                "Ansible healthcheck must be a string, list, or mapping",
            ));
        }
    };
    for word in &command {
        screen.screen_literal_value(word)?;
    }
    if let Some(iv) = &interval {
        screen.screen_literal_value(iv)?;
    }
    if let Some(to) = &timeout {
        screen.screen_literal_value(to)?;
    }
    if let Some(sp) = &start_period {
        screen.screen_literal_value(sp)?;
    }
    Ok(Some(Healthcheck {
        action: ProbeAction::Exec { command },
        interval,
        timeout,
        retries,
        start_period,
    }))
}

fn ansible_map_field<'a>(
    doc: &'a yaml::Document<'a>,
    entries: &[(usize, usize)],
    name: &str,
) -> Option<&'a yaml::Node<'a>> {
    let (_, val_idx) = entries.iter().find(|(k, _)| {
        doc.node(*k)
            .is_some_and(|key| matches!(&key.kind, yaml::Kind::String(s) if s == name))
    })?;
    doc.node(*val_idx)
}

fn ansible_task_image_offset(
    doc: &yaml::Document<'_>,
    task_entries: &[(usize, usize)],
    service: &str,
) -> Option<usize> {
    for module in CONTAINER_MODULES {
        let Some(yaml::Node {
            kind: yaml::Kind::Mapping(params),
            ..
        }) = ansible_map_field(doc, task_entries, module)
        else {
            continue;
        };
        if matches!(
            ansible_map_field(doc, params, "name"),
            Some(yaml::Node { kind: yaml::Kind::String(s), .. }) if s == service
        ) {
            return ansible_map_field(doc, params, "image").map(|node| node.span.start);
        }
    }
    None
}

fn ansible_image_offset(input: &[u8], service: &str) -> Option<usize> {
    let doc = yaml::Document::parse(input, &SPEC_LIMITS).ok()?;
    let yaml::Kind::Sequence(items) = &doc.root().kind else {
        return None;
    };
    for &item_idx in items {
        let Some(yaml::Node {
            kind: yaml::Kind::Mapping(entries),
            ..
        }) = doc.node(item_idx)
        else {
            continue;
        };
        if let Some(offset) = ansible_task_image_offset(&doc, entries, service) {
            return Some(offset);
        }
        for section in ["pre_tasks", "tasks", "post_tasks"] {
            let Some(yaml::Node {
                kind: yaml::Kind::Sequence(tasks),
                ..
            }) = ansible_map_field(&doc, entries, section)
            else {
                continue;
            };
            for &task_idx in tasks {
                if let Some(yaml::Node {
                    kind: yaml::Kind::Mapping(task_entries),
                    ..
                }) = doc.node(task_idx)
                    && let Some(offset) = ansible_task_image_offset(&doc, task_entries, service)
                {
                    return Some(offset);
                }
            }
        }
    }
    None
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: parses bounded Ansible playbook container tasks with fail-closed host-task refusal"
)]
pub(super) fn parse_ansible(input: &[u8]) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let raw_text = std::str::from_utf8(input).map_err(|_err| {
        invalid(
            "invalid_encoding_or_structure",
            "Ansible YAML must be UTF-8",
        )
    })?;
    check_no_templates(raw_text)?;

    let root = parse_yaml_single_json(input)?;
    check_value_no_templates(&root, 0)?;

    let items = root.as_array().ok_or_else(|| {
        invalid(
            "ansible_root",
            "Ansible playbook must be a YAML list of plays or tasks",
        )
    })?;
    require(
        !items.is_empty() && items.len() <= MAX_LIST_ITEMS,
        "services_count",
        "Supply at least one play or container task",
    )?;

    let mut tasks: Vec<&serde_json::Map<String, Value>> = Vec::new();
    let mut handler_target_map: BTreeMap<String, String> = BTreeMap::new();
    for entry in items {
        let map = entry.as_object().ok_or_else(|| {
            invalid(
                "ansible_play",
                "Each Ansible play or task must be a YAML mapping",
            )
        })?;
        if map.contains_key("tasks")
            || map.contains_key("pre_tasks")
            || map.contains_key("post_tasks")
            || map.contains_key("hosts")
        {
            for section in ["pre_tasks", "tasks", "post_tasks"] {
                if let Some(list) = map.get(section).and_then(Value::as_array) {
                    require(
                        tasks.len().saturating_add(list.len()) <= MAX_LIST_ITEMS,
                        "services_count",
                        "Too many Ansible tasks in playbook",
                    )?;
                    for t in list {
                        let tm = t.as_object().ok_or_else(|| {
                            invalid("ansible_task", "Each Ansible task must be a mapping")
                        })?;
                        tasks.push(tm);
                    }
                }
            }
            if let Some(handlers) = map.get("handlers").and_then(Value::as_array) {
                for h in handlers {
                    let hm = h.as_object().ok_or_else(|| {
                        invalid("ansible_handler", "Each Ansible handler must be a mapping")
                    })?;
                    for bad in FORBIDDEN_MODULES {
                        if hm.contains_key(*bad) {
                            return Err(invalid(
                                "imperative_shell_forbidden",
                                "Imperative shell/command/raw Ansible handlers are refused",
                            ));
                        }
                    }
                    let hname = hm.get("name").and_then(Value::as_str).unwrap_or_default();
                    let listen = hm.get("listen").and_then(Value::as_str);
                    // Map handler names like `reconcile-<svc>` or container handlers to consumer IDs.
                    let container_target = CONTAINER_MODULES
                        .iter()
                        .find_map(|m| hm.get(*m).and_then(Value::as_object))
                        .and_then(|p| p.get("name").and_then(Value::as_str))
                        .map(str::to_owned)
                        .or_else(|| hname.strip_prefix("reconcile-").map(str::to_owned));
                    if let Some(target) = container_target {
                        if !hname.is_empty() {
                            handler_target_map.insert(hname.to_owned(), target.clone());
                        }
                        if let Some(l) = listen {
                            handler_target_map.insert(l.to_owned(), target);
                        }
                    }
                }
            }
        } else {
            tasks.push(map);
        }
    }

    let mut services: BTreeMap<String, ServiceSpec> = BTreeMap::new();
    let mut named_volumes = BTreeSet::new();
    let mut secret_handles = BTreeSet::new();
    let mut notify_edges: Vec<(String, String)> = Vec::new();

    for task in tasks {
        for bad in FORBIDDEN_MODULES {
            if task.contains_key(*bad) {
                return Err(invalid(
                    "imperative_shell_forbidden",
                    "Imperative shell, raw, command, or script tasks are refused in offline Ansible review",
                ));
            }
        }
        let Some(params) = CONTAINER_MODULES
            .iter()
            .find_map(|m| task.get(*m).and_then(Value::as_object))
        else {
            continue;
        };
        require(
            services.len() < MAX_SERVICES,
            "services_count",
            "Supply at most 64 container services",
        )?;

        let svc_id = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("logical_id", "Ansible container task requires name"))?;
        screen.validate_service_id(svc_id)?;
        let image = params.get("image").and_then(Value::as_str).ok_or_else(|| {
            invalid(
                "image_type_or_length",
                "Ansible container task requires image",
            )
        })?;
        screen.validate_image(image).map_err(|error| {
            if let Some(offset) = ansible_image_offset(input, svc_id) {
                error.at(offset)
            } else {
                error
            }
        })?;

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
        let working_dir = match params.get("workdir").or_else(|| params.get("working_dir")) {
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
            Some(_) => return Err(invalid("invalid_user", "user must be a string or uid")),
            None => None,
        };

        let mut env = BTreeMap::new();
        if let Some(env_val) = params.get("env") {
            match env_val {
                Value::Object(map) => {
                    require(
                        map.len() <= MAX_LIST_ITEMS,
                        "environment_count",
                        "Environment exceeds maximum entry count",
                    )?;
                    for (k, v) in map {
                        let s = match v {
                            Value::String(s) => s.clone(),
                            Value::Number(n) => n.to_string(),
                            Value::Bool(b) => b.to_string(),
                            _ => {
                                return Err(invalid(
                                    "invalid_env_value",
                                    "Ansible env values must be scalar literals",
                                ));
                            }
                        };
                        screen.screen_literal_env(k, &s)?;
                        env.insert(k.clone(), EnvSource::Literal { value: s });
                    }
                }
                Value::Array(arr) => {
                    require(
                        arr.len() <= MAX_LIST_ITEMS,
                        "environment_count",
                        "Environment exceeds maximum entry count",
                    )?;
                    for item in arr {
                        let entry = item.as_str().ok_or_else(|| {
                            invalid(
                                "invalid_env_value",
                                "Ansible env list entries must be strings",
                            )
                        })?;
                        let (k, v) = entry.split_once('=').ok_or_else(|| {
                            invalid("environment_pair", "Supply KEY=VALUE environment entries")
                        })?;
                        screen.screen_literal_env(k, v)?;
                        require(
                            !env.contains_key(k),
                            "duplicate_environment",
                            "Use each environment variable name once",
                        )?;
                        env.insert(
                            k.to_owned(),
                            EnvSource::Literal {
                                value: v.to_owned(),
                            },
                        );
                    }
                }
                _ => {
                    return Err(invalid(
                        "environment_map",
                        "Ansible env must be a mapping or KEY=VALUE list",
                    ));
                }
            }
        }

        let mut env_files = Vec::new();
        if let Some(ef) = params.get("env_file") {
            for path in parse_string_or_list(ef, "invalid_env_file")? {
                screen.screen_handle_name(&path)?;
                env_files.push(path);
            }
        }

        let mut svc_secrets = Vec::new();
        if let Some(sec_val) = params.get("secrets").and_then(Value::as_array) {
            require(
                sec_val.len() <= MAX_LIST_ITEMS,
                "invalid_handle",
                "Too many secret handles",
            )?;
            for item in sec_val {
                let raw = item.as_str().ok_or_else(|| {
                    invalid(
                        "invalid_handle",
                        "Ansible secrets entries must be handle strings",
                    )
                })?;
                let handle = raw.split(',').next().unwrap_or(raw).trim();
                screen.screen_handle_name(handle)?;
                secret_handles.insert(handle.to_owned());
                if !svc_secrets.iter().any(|s| s == handle) {
                    svc_secrets.push(handle.to_owned());
                }
            }
        }

        let mut ports = Vec::new();
        if let Some(port_val) = params
            .get("ports")
            .or_else(|| params.get("published_ports"))
            .and_then(Value::as_array)
        {
            require(
                port_val.len() <= MAX_LIST_ITEMS,
                "invalid_port",
                "Too many port mappings",
            )?;
            for item in port_val {
                let s = item.as_str().ok_or_else(|| {
                    invalid("invalid_port", "Ansible port entries must be strings")
                })?;
                ports.push(parse_port_short(s)?);
            }
        }

        super::read_exposed(params.get("expose"), &mut ports)?;
        let mut mounts = Vec::new();
        for key in ["volume", "volumes"] {
            if let Some(vol_val) = params.get(key).and_then(Value::as_array) {
                require(
                    vol_val.len() <= MAX_LIST_ITEMS,
                    "invalid_mount",
                    "Too many volume mounts",
                )?;
                for item in vol_val {
                    let s = item.as_str().ok_or_else(|| {
                        invalid("invalid_mount", "Ansible volume entries must be strings")
                    })?;
                    screen.screen_literal_value(s)?;
                    let m = parse_volume_short(s, &named_volumes)?;
                    if m.kind == MountKind::Volume
                        && let Some(src) = &m.source
                    {
                        named_volumes.insert(src.clone());
                    }
                    mounts.push(m);
                }
            }
        }
        if let Some(mount_arr) = params.get("mounts").and_then(Value::as_array) {
            require(
                mount_arr.len() <= MAX_LIST_ITEMS,
                "invalid_mount",
                "Too many mount entries",
            )?;
            for item in mount_arr {
                let map = item.as_object().ok_or_else(|| {
                    invalid("invalid_mount", "Ansible mounts entries must be mappings")
                })?;
                let kind = match map.get("type").and_then(Value::as_str).unwrap_or("volume") {
                    "volume" => MountKind::Volume,
                    "bind" => MountKind::Bind,
                    "tmpfs" => MountKind::Tmpfs,
                    _ => {
                        return Err(invalid(
                            "invalid_mount",
                            "Mount type must be volume, bind, or tmpfs",
                        ));
                    }
                };
                let target = map
                    .get("target")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("invalid_mount", "Mount requires target path"))?;
                require(
                    target.starts_with('/'),
                    "invalid_mount",
                    "Mount target must be an absolute path",
                )?;
                screen.screen_literal_value(target)?;
                let source = map.get("source").and_then(Value::as_str).map(str::to_owned);
                if let Some(src) = &source {
                    screen.screen_literal_value(src)?;
                    if kind == MountKind::Volume {
                        named_volumes.insert(src.clone());
                    }
                }
                let read_only = map
                    .get("read_only")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                mounts.push(MountSpec {
                    kind,
                    source,
                    target: target.to_owned(),
                    read_only,
                });
            }
        }
        if let Some(tmpfs_val) = params.get("tmpfs") {
            match tmpfs_val {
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
                _ => return Err(invalid("invalid_mount", "Invalid tmpfs shape")),
            }
        }

        let read_only_rootfs = params
            .get("read_only")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut no_new_privileges = params
            .get("no_new_privileges")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Some(sec_opts) = params
            .get("security_opt")
            .or_else(|| params.get("security_opts"))
            .and_then(Value::as_array)
        {
            for opt in sec_opts {
                if let Some(s) = opt.as_str() {
                    screen.screen_literal_value(s)?;
                    if s.starts_with("no-new-privileges") {
                        no_new_privileges = true;
                    }
                }
            }
        }
        let mut cap_drop = Vec::new();
        if let Some(caps) = params
            .get("cap_drop")
            .or_else(|| params.get("capabilities"))
            .and_then(Value::as_array)
        {
            for c in caps {
                let s = c.as_str().ok_or_else(|| {
                    invalid("invalid_capability", "cap_drop entries must be strings")
                })?;
                screen.screen_literal_value(s)?;
                cap_drop.push(s.to_owned());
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
        let memory = params.get("memory").and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        });
        if let Some(m) = &memory {
            screen.screen_literal_value(m)?;
        }

        let healthcheck = parse_ansible_healthcheck(params)?;
        let restart = match params.get("restart_policy").and_then(Value::as_str) {
            Some(s) => parse_ansible_restart(s)?,
            None => RestartPolicy::No,
        };

        let mut depends_on = Vec::new();
        if let Some(labels) = params
            .get("label")
            .or_else(|| params.get("labels"))
            .and_then(Value::as_object)
        {
            for (k, v) in labels {
                let vs = v.as_str().unwrap_or_default();
                if k == "io.critx.depends-on" {
                    depends_on.extend(parse_depends_on_label(vs, screen)?);
                } else {
                    screen.screen_literal_value(k)?;
                    screen.screen_literal_value(vs)?;
                }
            }
        }
        if let Some(notify) = task.get("notify") {
            let names = match notify {
                Value::String(s) => vec![s.clone()],
                Value::Array(arr) => arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                _ => Vec::new(),
            };
            for hname in names {
                if let Some(consumer) = handler_target_map.get(&hname) {
                    notify_edges.push((svc_id.to_owned(), consumer.clone()));
                }
            }
        }

        depends_on.sort();
        depends_on.dedup();
        require(
            !services.contains_key(svc_id),
            "duplicate_service",
            "Duplicate Ansible container name",
        )?;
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
        "Ansible playbook must declare at least one podman_container or docker_container task",
    )?;

    for (provider, consumer) in notify_edges {
        if let Some(svc) = services.get_mut(&consumer)
            && !svc.depends_on.iter().any(|d| d.service == provider)
        {
            svc.depends_on.push(DependencySpec {
                service: provider,
                condition: DependencyCondition::ServiceStarted,
            });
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
    reason = "J-INTERFACE: emits canonical syntax-checked Ansible playbook using containers.podman.podman_container"
)]
pub(super) fn emit_ansible(spec: &WorkloadSpec) -> Vec<u8> {
    let ordered = order_services_topologically(&spec.services);
    // Map provider -> sorted list of consumers for notify/handlers emission.
    let mut notify_by_provider: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut all_handlers: BTreeSet<&str> = BTreeSet::new();
    for svc in &spec.services {
        for dep in &svc.depends_on {
            notify_by_provider
                .entry(dep.service.as_str())
                .or_default()
                .push(svc.id.as_str());
            all_handlers.insert(svc.id.as_str());
        }
    }
    for list in notify_by_provider.values_mut() {
        list.sort_unstable();
        list.dedup();
    }

    let mut out = String::from(
        "---\n- name: Offline review workload stack\n  hosts: all\n  gather_facts: false\n  tasks:\n",
    );
    for svc in ordered {
        let _ = writeln!(
            out,
            "    - name: {}",
            yaml_scalar(&format!("Manage container {}", svc.id))
        );
        out.push_str("      containers.podman.podman_container:\n");
        let _ = writeln!(out, "        name: {}", yaml_scalar(&svc.id));
        let _ = writeln!(out, "        image: {}", yaml_scalar(&svc.image));
        out.push_str("        state: \"started\"\n");
        if let Some(ep) = &svc.entrypoint {
            let joined = ep
                .iter()
                .map(|w| quote_shell_word(w))
                .collect::<Vec<_>>()
                .join(" ");
            let _ = writeln!(out, "        entrypoint: {}", yaml_scalar(&joined));
        }
        if !svc.args.is_empty() {
            out.push_str("        command:\n");
            for arg in &svc.args {
                let _ = writeln!(out, "          - {}", yaml_scalar(arg));
            }
        }
        if let Some(wd) = &svc.working_dir {
            let _ = writeln!(out, "        workdir: {}", yaml_scalar(wd));
        }
        if let Some(u) = svc.user.as_ref().and_then(format_user_spec) {
            let _ = writeln!(out, "        user: {}", yaml_scalar(&u));
        }
        let lit_env: Vec<(&String, &String)> = svc
            .env
            .iter()
            .filter_map(|(k, v)| match v {
                EnvSource::Literal { value } => Some((k, value)),
                _ => None,
            })
            .collect();
        if !lit_env.is_empty() {
            out.push_str("        env:\n");
            for (k, v) in lit_env {
                let _ = writeln!(out, "          {k}: {}", yaml_scalar(v));
            }
        }
        if !svc.env_files.is_empty() {
            out.push_str("        env_file:\n");
            for ef in &svc.env_files {
                let _ = writeln!(out, "          - {}", yaml_scalar(ef));
            }
        }
        if !svc.secret_handles.is_empty() {
            out.push_str("        secrets:\n");
            for sec in &svc.secret_handles {
                let _ = writeln!(out, "          - {}", yaml_scalar(sec));
            }
        }
        super::write_yaml_ports(&mut out, &svc.ports, "        ");
        let non_tmpfs: Vec<&MountSpec> = svc
            .mounts
            .iter()
            .filter(|m| m.kind != MountKind::Tmpfs)
            .collect();
        if !non_tmpfs.is_empty() {
            out.push_str("        volume:\n");
            for m in non_tmpfs {
                let src = m.source.as_deref().unwrap_or("data");
                let ro = if m.read_only { ":ro" } else { "" };
                let _ = writeln!(
                    out,
                    "          - {}",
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
            out.push_str("        tmpfs:\n");
            for m in tmpfs {
                let _ = writeln!(out, "          {}: \"rw\"", yaml_scalar(&m.target));
            }
        }
        if svc.read_only_rootfs {
            out.push_str("        read_only: true\n");
        }
        if svc.no_new_privileges {
            out.push_str("        security_opt:\n          - \"no-new-privileges:true\"\n");
        }
        if !svc.cap_drop.is_empty() {
            out.push_str("        cap_drop:\n");
            for cap in &svc.cap_drop {
                let _ = writeln!(out, "          - {}", yaml_scalar(cap));
            }
        }
        if let Some(cpus) = &svc.limits.cpus {
            let _ = writeln!(out, "        cpus: {}", yaml_scalar(cpus));
        }
        if let Some(mem) = &svc.limits.memory {
            let _ = writeln!(out, "        memory: {}", yaml_scalar(mem));
        }
        if let Some(hc) = &svc.healthcheck {
            let cmd = healthcheck_cmd_words(hc)
                .into_iter()
                .map(|w| quote_shell_word(&w))
                .collect::<Vec<_>>()
                .join(" ");
            let _ = writeln!(out, "        healthcheck: {}", yaml_scalar(&cmd));
            if let Some(iv) = &hc.interval {
                let _ = writeln!(out, "        healthcheck_interval: {}", yaml_scalar(iv));
            }
            if let Some(to) = &hc.timeout {
                let _ = writeln!(out, "        healthcheck_timeout: {}", yaml_scalar(to));
            }
            if let Some(rt) = hc.retries {
                let _ = writeln!(out, "        healthcheck_retries: {rt}");
            }
            if let Some(sp) = &hc.start_period {
                let _ = writeln!(out, "        healthcheck_start_period: {}", yaml_scalar(sp));
            }
        }
        let _ = writeln!(
            out,
            "        restart_policy: {}",
            yaml_scalar(svc.restart.as_compose())
        );
        out.push_str("        label:\n");
        let _ = writeln!(out, "          io.critx.workload: {}", yaml_scalar(&svc.id));
        if !svc.depends_on.is_empty() {
            let encoded = format_depends_on_label(&svc.depends_on);
            let _ = writeln!(
                out,
                "          io.critx.depends-on: {}",
                yaml_scalar(&encoded)
            );
        }
        if let Some(consumers) = notify_by_provider.get(svc.id.as_str()) {
            out.push_str("      notify:\n");
            for consumer in consumers {
                let _ = writeln!(
                    out,
                    "        - {}",
                    yaml_scalar(&format!("reconcile-{consumer}"))
                );
            }
        }
    }
    if !all_handlers.is_empty() {
        out.push_str("  handlers:\n");
        for consumer in all_handlers {
            let _ = writeln!(
                out,
                "    - name: {}",
                yaml_scalar(&format!("reconcile-{consumer}"))
            );
            out.push_str("      ansible.builtin.debug:\n");
            let _ = writeln!(
                out,
                "        msg: {}",
                yaml_scalar(&format!("Reconcile dependent container {consumer}"))
            );
        }
    }
    out.into_bytes()
}
