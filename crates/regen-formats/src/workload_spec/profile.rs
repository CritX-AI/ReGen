// SPDX-License-Identifier: Apache-2.0
//! First-class `regen_formats::Profile` integration for all 10 `critx.workload-spec/2`
//! deployment, IaC, and configuration management profiles (`compose`, `quadlet`, `k8s`,
//! `pod`, `nixos`, `ansible`, `terraform`, `puppet`, `chef`, `salt`), including canonical
//! same-profile normalization, all 90 directed cross-deployment conversions, all 60
//! bidirectional structured-data projections (`json`, `yaml`, `toml`), addressed typed-value
//! trees with UTF-8 byte spans, `regen.format-model/2` declarations, and `regen.adapter-rules/2`
//! rule tables.

use super::{
    DependencyCondition, DependencySpec, EnvSource, Healthcheck, MAX_LIST_ITEMS, MAX_SERVICES,
    MountKind, MountSpec, PortMapping, PortScope, ProbeAction, ResourceLimits, RestartPolicy,
    SPEC_PROFILE, ServiceSpec, SpecFormat, UpdatePolicy, UserSpec, WorkloadSpec, ansible, chef,
    detect_mount_conflicts, detect_port_conflicts, emit_compose, emit_k8s, emit_nixos_extended,
    emit_pod_extended, emit_quadlet_extended, invalid, parse_spec, puppet, require, salt, screens,
    terraform, trace::service_windows,
};
use crate::{
    Context, Profile,
    addressed_tree::{At, Tree, TreeBuilder},
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING, value},
    source::{Ceiling, Inventory, Quantity, check_cancel, lexical, unsupported},
};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{EquivalencePolicy, EquivalencePolicyTrivia, Limits, Universe},
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::OnceLock;

#[path = "records.rs"]
mod records;
pub(crate) use records::inventory_entries;

/// Format model (`regen.format-model/2`) shared by the 10 deployment profiles.
pub const KINDS: &[(&str, &str)] = &[
    ("document", "document"),
    ("workload/root", "map"),
    ("workload/service", "map"),
    ("workload/map", "map"),
    ("workload/list", "sequence"),
    ("workload/member", "name"),
    ("workload/service-id", "name"),
    ("workload/image", "string"),
    ("workload/string", "string"),
    ("workload/number", "number"),
    ("workload/boolean", "boolean"),
];

const HELD: &[HeldBy] = &[HeldBy {
    test: "all_deployment_profiles_normalize_and_convert_bidirectionally",
    file: "crates/regen-formats/src/workload_spec/profile.rs",
    corpus: "all 10 deployment formats and canonical critx.workload-spec/2 JSON, YAML and TOML",
}];

#[must_use]
pub const fn spec_format_of(profile: Profile) -> Option<SpecFormat> {
    match profile {
        Profile::Compose => Some(SpecFormat::Compose),
        Profile::Quadlet => Some(SpecFormat::Quadlet),
        Profile::K8s => Some(SpecFormat::K8s),
        Profile::Pod => Some(SpecFormat::Pod),
        Profile::Nixos => Some(SpecFormat::Nixos),
        Profile::Ansible => Some(SpecFormat::Ansible),
        Profile::Terraform => Some(SpecFormat::Terraform),
        Profile::Puppet => Some(SpecFormat::Puppet),
        Profile::Chef => Some(SpecFormat::Chef),
        Profile::Salt => Some(SpecFormat::Salt),
        _ => None,
    }
}

#[must_use]
pub const fn profile_of(format: SpecFormat) -> Profile {
    match format {
        SpecFormat::Compose => Profile::Compose,
        SpecFormat::Quadlet => Profile::Quadlet,
        SpecFormat::K8s => Profile::K8s,
        SpecFormat::Pod => Profile::Pod,
        SpecFormat::Nixos => Profile::Nixos,
        SpecFormat::Ansible => Profile::Ansible,
        SpecFormat::Terraform => Profile::Terraform,
        SpecFormat::Puppet => Profile::Puppet,
        SpecFormat::Chef => Profile::Chef,
        SpecFormat::Salt => Profile::Salt,
    }
}

fn admit_input(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    check_cancel(cancel)?;
    let (limit, allowed) = if limits.input_resource_bytes < limits.stream_bytes {
        ("input_resource_bytes", limits.input_resource_bytes)
    } else {
        ("stream_bytes", limits.stream_bytes)
    };
    Ceiling {
        limit,
        allowed,
        quantity: Quantity::Bytes,
    }
    .admit(bytes.len() as u64, "workload input bytes")
}

fn validate_target_constraints(spec: &WorkloadSpec, target: SpecFormat) -> Result<()> {
    if !detect_port_conflicts(spec).is_empty() {
        return Err(unsupported(
            "workload_port_conflict",
            "duplicate published host port across services",
            0,
        ));
    }
    if !detect_mount_conflicts(spec).is_empty() {
        return Err(unsupported(
            "workload_mount_conflict",
            "conflicting mount target or shared read-write source across services",
            0,
        ));
    }
    if target == SpecFormat::Pod {
        if spec.services.len() > 1 {
            return Err(unsupported(
                "workload_pod_multi_service",
                "single-Pod profile cannot represent multiple independent services",
                0,
            ));
        }
        if spec.services.iter().any(|s| !s.depends_on.is_empty()) {
            return Err(unsupported(
                "workload_pod_depends_on",
                "standalone Pod cannot express inter-service startup dependencies",
                0,
            ));
        }
    }
    if target.is_single_host() {
        if spec.services.iter().any(|s| s.replicas > 1) {
            return Err(unsupported(
                "workload_single_host_replicas",
                "replicas > 1 cannot be satisfied by a single-host target profile",
                0,
            ));
        }
        if spec.services.iter().any(|s| {
            s.update
                .as_ref()
                .is_some_and(|u| u.max_surge > 0 && (s.replicas > 1 || u.max_unavailable == 0))
        }) {
            return Err(unsupported(
                "workload_single_host_surge",
                "zero-downtime surge rolling update cannot be satisfied by a single-host target profile",
                0,
            ));
        }
    }
    Ok(())
}

fn emit_for(target: SpecFormat, spec: &WorkloadSpec) -> Result<Vec<u8>> {
    validate_target_constraints(spec, target)?;
    Ok(match target {
        SpecFormat::Compose => emit_compose(spec),
        SpecFormat::K8s => emit_k8s(spec),
        SpecFormat::Pod => emit_pod_extended(spec)?,
        SpecFormat::Nixos => emit_nixos_extended(spec, None)?,
        SpecFormat::Quadlet => emit_quadlet_extended(spec),
        SpecFormat::Ansible => ansible::emit_ansible(spec),
        SpecFormat::Terraform => terraform::emit_terraform(spec),
        SpecFormat::Puppet => puppet::emit_puppet(spec),
        SpecFormat::Chef => chef::emit_chef(spec),
        SpecFormat::Salt => salt::emit_salt(spec),
    })
}

pub fn check(
    profile: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    admit_input(bytes, limits, cancel)?;
    let fmt = spec_format_of(profile)
        .ok_or_else(|| unsupported("format_feature", "expected a workload profile", 0))?;
    parse_spec(fmt, bytes).map(drop)
}

pub fn serialize(
    profile: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    admit_input(bytes, limits, cancel)?;
    let fmt = spec_format_of(profile)
        .ok_or_else(|| unsupported("format_feature", "expected a workload profile", 0))?;
    let spec = parse_spec(fmt, bytes)?;
    let out = emit_for(fmt, &spec)?;
    Ceiling {
        limit: "output_bytes",
        allowed: limits.output_bytes,
        quantity: Quantity::Bytes,
    }
    .admit(out.len() as u64, "serialized workload bytes")?;
    Ok(out)
}

pub fn compare(
    profile: Profile,
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    crate::json_support::validate_policy(policy)?;
    admit_input(left, limits, cancel)?;
    admit_input(right, limits, cancel)?;
    let fmt = spec_format_of(profile)
        .ok_or_else(|| unsupported("format_feature", "expected a workload profile", 0))?;
    let a = parse_spec(fmt, left)?;
    let b = parse_spec(fmt, right)?;
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    Ok(emit_for(fmt, &a)? == emit_for(fmt, &b)?)
}

pub(crate) fn source_inventory<F: FnMut(&regen_core::contracts::UnitRef<'_>) -> Result<()>>(
    profile: Profile,
    bytes: &[u8],
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    let source = std::str::from_utf8(bytes)
        .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
    lexical(source, 0, inventory)?;
    let fmt = spec_format_of(profile)
        .ok_or_else(|| unsupported("format_feature", "expected a workload profile", 0))?;
    let spec = parse_spec(fmt, bytes)?;
    let windows = service_windows(fmt, source, &spec.services);
    for (start, end) in windows {
        if start <= end && end <= bytes.len() {
            inventory.emit(
                Universe::Syntax,
                Some(start..end),
                &["workload", "service-block"],
            )?;
        }
    }
    Ok(())
}

// --- Addressed Typed-Value Tree (member-for-member aligned with canonical JSON/YAML/TOML) ---

fn find_span(text: &str, window: (usize, usize), needle: &str) -> Option<Range<usize>> {
    if needle.is_empty() {
        return None;
    }
    if let Some(slice) = text.get(window.0..window.1)
        && let Some(rel) = slice.find(needle)
    {
        return Some(window.0 + rel..window.0 + rel + needle.len());
    }
    text.find(needle).map(|pos| pos..pos + needle.len())
}

pub fn tree(
    profile: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Tree> {
    admit_input(bytes, limits, cancel)?;
    let fmt = spec_format_of(profile)
        .ok_or_else(|| unsupported("format_feature", "expected a workload profile", 0))?;
    let spec = parse_spec(fmt, bytes)?;
    let text = std::str::from_utf8(bytes)
        .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?;
    build_tree(Some((fmt, text)), &spec, limits.units)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: constructs complete model-checked addressed typed-value tree for WorkloadSpec"
)]
fn build_tree(
    located: Option<(SpecFormat, &str)>,
    spec: &WorkloadSpec,
    maximum: u64,
) -> Result<Tree> {
    let mut b = TreeBuilder::new(
        KINDS,
        "workload",
        "workload typed-value population",
        maximum,
    );
    let root = b.push(None, At::Root, "root", None, None, None)?;
    let windows = located.map(|(fmt, text)| service_windows(fmt, text, &spec.services));
    let span_of = |svc_idx: Option<usize>, needle: &str| -> Option<Range<usize>> {
        let (_, text) = located?;
        let win = svc_idx
            .and_then(|i| windows.as_ref()?.get(i).copied())
            .unwrap_or((0, text.len()));
        find_span(text, win, needle)
    };

    if !spec.services.is_empty() {
        let at = b.member(root, "services", "member")?;
        let svcs_node = b.push(Some(root), at, "map", None, None, None)?;
        for (idx, svc) in spec.services.iter().enumerate() {
            let id_span = span_of(Some(idx), &svc.id);
            let svc_at = b.named(svcs_node, &svc.id, "service-id", id_span)?;
            let s_node = b.push(Some(svcs_node), svc_at, "service", None, None, None)?;

            // image
            let img_at = b.member(s_node, "image", "member")?;
            b.push(
                Some(s_node),
                img_at,
                "image",
                span_of(Some(idx), &svc.image),
                Some(svc.image.clone()),
                None,
            )?;

            // entrypoint
            if let Some(ep) = &svc.entrypoint {
                let ep_at = b.member(s_node, "entrypoint", "member")?;
                let list = b.push(Some(s_node), ep_at, "list", None, None, None)?;
                for (i, item) in ep.iter().enumerate() {
                    b.push(
                        Some(list),
                        At::Item(i as u64),
                        "string",
                        span_of(Some(idx), item),
                        Some(item.clone()),
                        None,
                    )?;
                }
            }

            // args
            if !svc.args.is_empty() {
                let args_at = b.member(s_node, "args", "member")?;
                let list = b.push(Some(s_node), args_at, "list", None, None, None)?;
                for (i, item) in svc.args.iter().enumerate() {
                    b.push(
                        Some(list),
                        At::Item(i as u64),
                        "string",
                        span_of(Some(idx), item),
                        Some(item.clone()),
                        None,
                    )?;
                }
            }

            // working_dir
            if let Some(wd) = &svc.working_dir {
                let wd_at = b.member(s_node, "working_dir", "member")?;
                b.push(
                    Some(s_node),
                    wd_at,
                    "string",
                    span_of(Some(idx), wd),
                    Some(wd.clone()),
                    None,
                )?;
            }

            // user
            if let Some(u) = &svc.user
                && (u.user.is_some() || u.group.is_some() || u.run_as_non_root)
            {
                let u_at = b.member(s_node, "user", "member")?;
                let u_node = b.push(Some(s_node), u_at, "map", None, None, None)?;
                if let Some(usr) = &u.user {
                    let at = b.member(u_node, "user", "member")?;
                    b.push(
                        Some(u_node),
                        at,
                        "string",
                        span_of(Some(idx), usr),
                        Some(usr.clone()),
                        None,
                    )?;
                }
                if let Some(grp) = &u.group {
                    let at = b.member(u_node, "group", "member")?;
                    b.push(
                        Some(u_node),
                        at,
                        "string",
                        span_of(Some(idx), grp),
                        Some(grp.clone()),
                        None,
                    )?;
                }
                if u.run_as_non_root {
                    let at = b.member(u_node, "run_as_non_root", "member")?;
                    b.push(Some(u_node), at, "boolean", None, None, Some(true))?;
                }
            }

            // env
            if !svc.env.is_empty() {
                let env_at = b.member(s_node, "env", "member")?;
                let env_node = b.push(Some(s_node), env_at, "map", None, None, None)?;
                for (k, v) in &svc.env {
                    let k_at = b.named(env_node, k, "member", span_of(Some(idx), k))?;
                    let entry = b.push(Some(env_node), k_at, "map", None, None, None)?;
                    match v {
                        EnvSource::Literal { value } => {
                            let kat = b.member(entry, "kind", "member")?;
                            b.push(
                                Some(entry),
                                kat,
                                "string",
                                None,
                                Some("literal".to_owned()),
                                None,
                            )?;
                            let vat = b.member(entry, "value", "member")?;
                            b.push(
                                Some(entry),
                                vat,
                                "string",
                                span_of(Some(idx), value),
                                Some(value.clone()),
                                None,
                            )?;
                        }
                        EnvSource::ConfigHandle { name, key } => {
                            let kat = b.member(entry, "kind", "member")?;
                            b.push(
                                Some(entry),
                                kat,
                                "string",
                                None,
                                Some("config_handle".to_owned()),
                                None,
                            )?;
                            let nat = b.member(entry, "name", "member")?;
                            b.push(
                                Some(entry),
                                nat,
                                "string",
                                span_of(Some(idx), name),
                                Some(name.clone()),
                                None,
                            )?;
                            let kyat = b.member(entry, "key", "member")?;
                            b.push(
                                Some(entry),
                                kyat,
                                "string",
                                span_of(Some(idx), key),
                                Some(key.clone()),
                                None,
                            )?;
                        }
                        EnvSource::SecretHandle { name, key } => {
                            let kat = b.member(entry, "kind", "member")?;
                            b.push(
                                Some(entry),
                                kat,
                                "string",
                                None,
                                Some("secret_handle".to_owned()),
                                None,
                            )?;
                            let nat = b.member(entry, "name", "member")?;
                            b.push(
                                Some(entry),
                                nat,
                                "string",
                                span_of(Some(idx), name),
                                Some(name.clone()),
                                None,
                            )?;
                            let kyat = b.member(entry, "key", "member")?;
                            b.push(
                                Some(entry),
                                kyat,
                                "string",
                                span_of(Some(idx), key),
                                Some(key.clone()),
                                None,
                            )?;
                        }
                    }
                }
            }

            // env_files
            if !svc.env_files.is_empty() {
                let ef_at = b.member(s_node, "env_files", "member")?;
                let list = b.push(Some(s_node), ef_at, "list", None, None, None)?;
                for (i, ef) in svc.env_files.iter().enumerate() {
                    b.push(
                        Some(list),
                        At::Item(i as u64),
                        "string",
                        span_of(Some(idx), ef),
                        Some(ef.clone()),
                        None,
                    )?;
                }
            }

            // ports
            if !svc.ports.is_empty() {
                let p_at = b.member(s_node, "ports", "member")?;
                let list = b.push(Some(s_node), p_at, "list", None, None, None)?;
                for (i, p) in svc.ports.iter().enumerate() {
                    let item = b.push(Some(list), At::Item(i as u64), "map", None, None, None)?;
                    if let Some(ip) = &p.host_ip {
                        let at = b.member(item, "host_ip", "member")?;
                        b.push(
                            Some(item),
                            at,
                            "string",
                            span_of(Some(idx), ip),
                            Some(ip.clone()),
                            None,
                        )?;
                    }
                    let scope = b.member(item, "scope", "member")?;
                    b.push(
                        Some(item),
                        scope,
                        "string",
                        None,
                        Some(p.scope.as_str().to_owned()),
                        None,
                    )?;
                    if let Some(port) = p.service_port {
                        let lex = port.to_string();
                        let at = b.member(item, "service_port", "member")?;
                        b.push(
                            Some(item),
                            at,
                            "number",
                            span_of(Some(idx), &lex),
                            Some(lex),
                            None,
                        )?;
                    }
                    if let Some(pub_p) = p.published {
                        let lex = pub_p.to_string();
                        let at = b.member(item, "published", "member")?;
                        b.push(
                            Some(item),
                            at,
                            "number",
                            span_of(Some(idx), &lex),
                            Some(lex),
                            None,
                        )?;
                    }
                    let tgt_lex = p.target.to_string();
                    let tat = b.member(item, "target", "member")?;
                    b.push(
                        Some(item),
                        tat,
                        "number",
                        span_of(Some(idx), &tgt_lex),
                        Some(tgt_lex),
                        None,
                    )?;
                    let pat = b.member(item, "protocol", "member")?;
                    b.push(
                        Some(item),
                        pat,
                        "string",
                        None,
                        Some(p.protocol.clone()),
                        None,
                    )?;
                }
            }

            // mounts
            if !svc.mounts.is_empty() {
                let m_at = b.member(s_node, "mounts", "member")?;
                let list = b.push(Some(s_node), m_at, "list", None, None, None)?;
                for (i, m) in svc.mounts.iter().enumerate() {
                    let item = b.push(Some(list), At::Item(i as u64), "map", None, None, None)?;
                    let kind_str = mount_kind_str(m.kind);
                    let kat = b.member(item, "kind", "member")?;
                    b.push(
                        Some(item),
                        kat,
                        "string",
                        None,
                        Some(kind_str.to_owned()),
                        None,
                    )?;
                    if let Some(src) = &m.source {
                        let sat = b.member(item, "source", "member")?;
                        b.push(
                            Some(item),
                            sat,
                            "string",
                            span_of(Some(idx), src),
                            Some(src.clone()),
                            None,
                        )?;
                    }
                    let tat = b.member(item, "target", "member")?;
                    b.push(
                        Some(item),
                        tat,
                        "string",
                        span_of(Some(idx), &m.target),
                        Some(m.target.clone()),
                        None,
                    )?;
                    if m.read_only {
                        let rat = b.member(item, "read_only", "member")?;
                        b.push(Some(item), rat, "boolean", None, None, Some(true))?;
                    }
                }
            }

            // healthcheck & liveness
            for (field_name, probe_opt) in [
                ("healthcheck", &svc.healthcheck),
                ("liveness", &svc.liveness),
            ] {
                if let Some(hc) = probe_opt {
                    let hc_at = b.member(s_node, field_name, "member")?;
                    push_probe(&mut b, s_node, hc_at, hc, &|s| span_of(Some(idx), s))?;
                }
            }

            // restart
            if svc.restart != RestartPolicy::No {
                let r_str = svc.restart.as_compose();
                let rat = b.member(s_node, "restart", "member")?;
                b.push(
                    Some(s_node),
                    rat,
                    "string",
                    span_of(Some(idx), r_str),
                    Some(r_str.to_owned()),
                    None,
                )?;
            }

            // hardening
            if svc.read_only_rootfs {
                let at = b.member(s_node, "read_only_rootfs", "member")?;
                b.push(Some(s_node), at, "boolean", None, None, Some(true))?;
            }
            if svc.no_new_privileges {
                let at = b.member(s_node, "no_new_privileges", "member")?;
                b.push(Some(s_node), at, "boolean", None, None, Some(true))?;
            }
            if !svc.cap_drop.is_empty() {
                let at = b.member(s_node, "cap_drop", "member")?;
                let list = b.push(Some(s_node), at, "list", None, None, None)?;
                for (i, cap) in svc.cap_drop.iter().enumerate() {
                    b.push(
                        Some(list),
                        At::Item(i as u64),
                        "string",
                        span_of(Some(idx), cap),
                        Some(cap.clone()),
                        None,
                    )?;
                }
            }

            // replicas
            if svc.replicas != 1 {
                let lex = svc.replicas.to_string();
                let at = b.member(s_node, "replicas", "member")?;
                b.push(
                    Some(s_node),
                    at,
                    "number",
                    span_of(Some(idx), &lex),
                    Some(lex),
                    None,
                )?;
            }

            // limits
            if svc.limits.cpus.is_some() || svc.limits.memory.is_some() {
                let at = b.member(s_node, "limits", "member")?;
                let l_node = b.push(Some(s_node), at, "map", None, None, None)?;
                if let Some(cpus) = &svc.limits.cpus {
                    let cat = b.member(l_node, "cpus", "member")?;
                    b.push(
                        Some(l_node),
                        cat,
                        "string",
                        span_of(Some(idx), cpus),
                        Some(cpus.clone()),
                        None,
                    )?;
                }
                if let Some(mem) = &svc.limits.memory {
                    let mat = b.member(l_node, "memory", "member")?;
                    b.push(
                        Some(l_node),
                        mat,
                        "string",
                        span_of(Some(idx), mem),
                        Some(mem.clone()),
                        None,
                    )?;
                }
            }

            // update
            if let Some(up) = &svc.update {
                let at = b.member(s_node, "update", "member")?;
                let up_node = b.push(Some(s_node), at, "map", None, None, None)?;
                let ms = up.max_surge.to_string();
                let msat = b.member(up_node, "max_surge", "member")?;
                b.push(Some(up_node), msat, "number", None, Some(ms), None)?;
                let mu = up.max_unavailable.to_string();
                let muat = b.member(up_node, "max_unavailable", "member")?;
                b.push(Some(up_node), muat, "number", None, Some(mu), None)?;
                if let Some(ord) = &up.order {
                    let oat = b.member(up_node, "order", "member")?;
                    b.push(Some(up_node), oat, "string", None, Some(ord.clone()), None)?;
                }
                if let Some(fa) = &up.failure_action {
                    let fat = b.member(up_node, "failure_action", "member")?;
                    b.push(Some(up_node), fat, "string", None, Some(fa.clone()), None)?;
                }
            }

            // depends_on
            if !svc.depends_on.is_empty() {
                let at = b.member(s_node, "depends_on", "member")?;
                let list = b.push(Some(s_node), at, "list", None, None, None)?;
                for (i, dep) in svc.depends_on.iter().enumerate() {
                    let d_node = b.push(Some(list), At::Item(i as u64), "map", None, None, None)?;
                    let sat = b.member(d_node, "service", "member")?;
                    b.push(
                        Some(d_node),
                        sat,
                        "string",
                        span_of(Some(idx), &dep.service),
                        Some(dep.service.clone()),
                        None,
                    )?;
                    let cat = b.member(d_node, "condition", "member")?;
                    b.push(
                        Some(d_node),
                        cat,
                        "string",
                        None,
                        Some(dep.condition.as_str().to_owned()),
                        None,
                    )?;
                }
            }

            // secret_handles
            if !svc.secret_handles.is_empty() {
                let at = b.member(s_node, "secret_handles", "member")?;
                let list = b.push(Some(s_node), at, "list", None, None, None)?;
                for (i, sec) in svc.secret_handles.iter().enumerate() {
                    b.push(
                        Some(list),
                        At::Item(i as u64),
                        "string",
                        span_of(Some(idx), sec),
                        Some(sec.clone()),
                        None,
                    )?;
                }
            }
        }
    }

    if !spec.named_volumes.is_empty() {
        let at = b.member(root, "named_volumes", "member")?;
        let list = b.push(Some(root), at, "list", None, None, None)?;
        for (i, vol) in spec.named_volumes.iter().enumerate() {
            b.push(
                Some(list),
                At::Item(i as u64),
                "string",
                span_of(None, vol),
                Some(vol.clone()),
                None,
            )?;
        }
    }
    if !spec.networks.is_empty() {
        let at = b.member(root, "networks", "member")?;
        let list = b.push(Some(root), at, "list", None, None, None)?;
        for (i, net) in spec.networks.iter().enumerate() {
            b.push(
                Some(list),
                At::Item(i as u64),
                "string",
                span_of(None, net),
                Some(net.clone()),
                None,
            )?;
        }
    }
    if !spec.config_handles.is_empty() {
        let at = b.member(root, "config_handles", "member")?;
        let cmap = b.push(Some(root), at, "map", None, None, None)?;
        for (name, entries) in &spec.config_handles {
            let nat = b.named(cmap, name, "member", span_of(None, name))?;
            let emap = b.push(Some(cmap), nat, "map", None, None, None)?;
            for (k, v) in entries {
                let kat = b.named(emap, k, "member", span_of(None, k))?;
                b.push(
                    Some(emap),
                    kat,
                    "string",
                    span_of(None, v),
                    Some(v.clone()),
                    None,
                )?;
            }
        }
    }
    if !spec.secret_handles.is_empty() {
        let at = b.member(root, "secret_handles", "member")?;
        let list = b.push(Some(root), at, "list", None, None, None)?;
        for (i, sec) in spec.secret_handles.iter().enumerate() {
            b.push(
                Some(list),
                At::Item(i as u64),
                "string",
                span_of(None, sec),
                Some(sec.clone()),
                None,
            )?;
        }
    }
    Ok(b.finish())
}

fn push_probe(
    b: &mut TreeBuilder,
    parent: usize,
    at: At,
    hc: &Healthcheck,
    span_of: &dyn Fn(&str) -> Option<Range<usize>>,
) -> Result<()> {
    let p_node = b.push(Some(parent), at, "map", None, None, None)?;
    let act_at = b.member(p_node, "action", "member")?;
    let act = b.push(Some(p_node), act_at, "map", None, None, None)?;
    match &hc.action {
        ProbeAction::Exec { command } => {
            let kat = b.member(act, "kind", "member")?;
            b.push(
                Some(act),
                kat,
                "string",
                None,
                Some("exec".to_owned()),
                None,
            )?;
            let cat = b.member(act, "command", "member")?;
            let list = b.push(Some(act), cat, "list", None, None, None)?;
            for (i, word) in command.iter().enumerate() {
                b.push(
                    Some(list),
                    At::Item(i as u64),
                    "string",
                    span_of(word),
                    Some(word.clone()),
                    None,
                )?;
            }
        }
        ProbeAction::HttpGet { path, port, scheme } => {
            let kat = b.member(act, "kind", "member")?;
            b.push(
                Some(act),
                kat,
                "string",
                None,
                Some("http_get".to_owned()),
                None,
            )?;
            let pat = b.member(act, "path", "member")?;
            b.push(
                Some(act),
                pat,
                "string",
                span_of(path),
                Some(path.clone()),
                None,
            )?;
            let plex = port.to_string();
            let port_at = b.member(act, "port", "member")?;
            b.push(
                Some(act),
                port_at,
                "number",
                span_of(&plex),
                Some(plex),
                None,
            )?;
            let sat = b.member(act, "scheme", "member")?;
            b.push(Some(act), sat, "string", None, Some(scheme.clone()), None)?;
        }
        ProbeAction::TcpSocket { port } => {
            let kat = b.member(act, "kind", "member")?;
            b.push(
                Some(act),
                kat,
                "string",
                None,
                Some("tcp_socket".to_owned()),
                None,
            )?;
            let plex = port.to_string();
            let port_at = b.member(act, "port", "member")?;
            b.push(
                Some(act),
                port_at,
                "number",
                span_of(&plex),
                Some(plex),
                None,
            )?;
        }
    }
    if let Some(iv) = &hc.interval {
        let iat = b.member(p_node, "interval", "member")?;
        b.push(
            Some(p_node),
            iat,
            "string",
            span_of(iv),
            Some(iv.clone()),
            None,
        )?;
    }
    if let Some(to) = &hc.timeout {
        let tat = b.member(p_node, "timeout", "member")?;
        b.push(
            Some(p_node),
            tat,
            "string",
            span_of(to),
            Some(to.clone()),
            None,
        )?;
    }
    if let Some(rt) = hc.retries {
        let rlex = rt.to_string();
        let rat = b.member(p_node, "retries", "member")?;
        b.push(
            Some(p_node),
            rat,
            "number",
            span_of(&rlex),
            Some(rlex),
            None,
        )?;
    }
    if let Some(sp) = &hc.start_period {
        let sat = b.member(p_node, "start_period", "member")?;
        b.push(
            Some(p_node),
            sat,
            "string",
            span_of(sp),
            Some(sp.clone()),
            None,
        )?;
    }
    Ok(())
}

const fn mount_kind_str(kind: MountKind) -> &'static str {
    match kind {
        MountKind::Volume => "volume",
        MountKind::Bind => "bind",
        MountKind::Tmpfs => "tmpfs",
        MountKind::ConfigMap => "config_map",
        MountKind::Secret => "secret",
    }
}

fn parse_mount_kind(s: &str) -> Result<MountKind> {
    match s {
        "volume" => Ok(MountKind::Volume),
        "bind" => Ok(MountKind::Bind),
        "tmpfs" => Ok(MountKind::Tmpfs),
        "config_map" => Ok(MountKind::ConfigMap),
        "secret" => Ok(MountKind::Secret),
        _ => Err(invalid("invalid_mount_kind", "Unknown workload mount kind")),
    }
}

// --- Canonical JSON / YAML / TOML Representation (`critx.workload-spec/2`) ---

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: serializes canonical null-free WorkloadSpec JSON matching build_tree member for member"
)]
pub fn spec_to_json_value(spec: &WorkloadSpec) -> Value {
    let mut root = Map::new();
    root.insert("format".to_owned(), json!(SPEC_PROFILE));

    let mut services = Map::new();
    for svc in &spec.services {
        let mut s = Map::new();
        s.insert("image".to_owned(), json!(svc.image));
        if let Some(ep) = &svc.entrypoint {
            s.insert("entrypoint".to_owned(), json!(ep));
        }
        if !svc.args.is_empty() {
            s.insert("args".to_owned(), json!(svc.args));
        }
        if let Some(wd) = &svc.working_dir {
            s.insert("working_dir".to_owned(), json!(wd));
        }
        if let Some(u) = &svc.user
            && (u.user.is_some() || u.group.is_some() || u.run_as_non_root)
        {
            let mut umap = Map::new();
            if let Some(usr) = &u.user {
                umap.insert("user".to_owned(), json!(usr));
            }
            if let Some(grp) = &u.group {
                umap.insert("group".to_owned(), json!(grp));
            }
            if u.run_as_non_root {
                umap.insert("run_as_non_root".to_owned(), json!(true));
            }
            s.insert("user".to_owned(), Value::Object(umap));
        }
        if !svc.env.is_empty() {
            let mut emap = Map::new();
            for (k, v) in &svc.env {
                let mut entry = Map::new();
                match v {
                    EnvSource::Literal { value } => {
                        entry.insert("kind".to_owned(), json!("literal"));
                        entry.insert("value".to_owned(), json!(value));
                    }
                    EnvSource::ConfigHandle { name, key } => {
                        entry.insert("kind".to_owned(), json!("config_handle"));
                        entry.insert("name".to_owned(), json!(name));
                        entry.insert("key".to_owned(), json!(key));
                    }
                    EnvSource::SecretHandle { name, key } => {
                        entry.insert("kind".to_owned(), json!("secret_handle"));
                        entry.insert("name".to_owned(), json!(name));
                        entry.insert("key".to_owned(), json!(key));
                    }
                }
                emap.insert(k.clone(), Value::Object(entry));
            }
            s.insert("env".to_owned(), Value::Object(emap));
        }
        if !svc.env_files.is_empty() {
            s.insert("env_files".to_owned(), json!(svc.env_files));
        }
        if !svc.ports.is_empty() {
            let mut plist = Vec::with_capacity(svc.ports.len());
            for p in &svc.ports {
                let mut pmap = Map::new();
                pmap.insert("scope".to_owned(), json!(p.scope));
                if let Some(port) = p.service_port {
                    pmap.insert("service_port".to_owned(), json!(port));
                }
                if let Some(ip) = &p.host_ip {
                    pmap.insert("host_ip".to_owned(), json!(ip));
                }
                if let Some(pub_p) = p.published {
                    pmap.insert("published".to_owned(), json!(pub_p));
                }
                pmap.insert("target".to_owned(), json!(p.target));
                pmap.insert("protocol".to_owned(), json!(p.protocol));
                plist.push(Value::Object(pmap));
            }
            s.insert("ports".to_owned(), Value::Array(plist));
        }
        if !svc.mounts.is_empty() {
            let mut mlist = Vec::with_capacity(svc.mounts.len());
            for m in &svc.mounts {
                let mut mmap = Map::new();
                mmap.insert("kind".to_owned(), json!(mount_kind_str(m.kind)));
                if let Some(src) = &m.source {
                    mmap.insert("source".to_owned(), json!(src));
                }
                mmap.insert("target".to_owned(), json!(m.target));
                if m.read_only {
                    mmap.insert("read_only".to_owned(), json!(true));
                }
                mlist.push(Value::Object(mmap));
            }
            s.insert("mounts".to_owned(), Value::Array(mlist));
        }
        if let Some(hc) = &svc.healthcheck {
            s.insert("healthcheck".to_owned(), probe_to_json(hc));
        }
        if let Some(lv) = &svc.liveness {
            s.insert("liveness".to_owned(), probe_to_json(lv));
        }
        if svc.restart != RestartPolicy::No {
            s.insert("restart".to_owned(), json!(svc.restart.as_compose()));
        }
        if svc.read_only_rootfs {
            s.insert("read_only_rootfs".to_owned(), json!(true));
        }
        if svc.no_new_privileges {
            s.insert("no_new_privileges".to_owned(), json!(true));
        }
        if !svc.cap_drop.is_empty() {
            s.insert("cap_drop".to_owned(), json!(svc.cap_drop));
        }
        if svc.replicas != 1 {
            s.insert("replicas".to_owned(), json!(svc.replicas));
        }
        if svc.limits.cpus.is_some() || svc.limits.memory.is_some() {
            let mut lmap = Map::new();
            if let Some(c) = &svc.limits.cpus {
                lmap.insert("cpus".to_owned(), json!(c));
            }
            if let Some(m) = &svc.limits.memory {
                lmap.insert("memory".to_owned(), json!(m));
            }
            s.insert("limits".to_owned(), Value::Object(lmap));
        }
        if let Some(up) = &svc.update {
            let mut umap = Map::new();
            umap.insert("max_surge".to_owned(), json!(up.max_surge));
            umap.insert("max_unavailable".to_owned(), json!(up.max_unavailable));
            if let Some(ord) = &up.order {
                umap.insert("order".to_owned(), json!(ord));
            }
            if let Some(fa) = &up.failure_action {
                umap.insert("failure_action".to_owned(), json!(fa));
            }
            s.insert("update".to_owned(), Value::Object(umap));
        }
        if !svc.depends_on.is_empty() {
            let dlist: Vec<Value> = svc
                .depends_on
                .iter()
                .map(|d| json!({"service": d.service, "condition": d.condition.as_str()}))
                .collect();
            s.insert("depends_on".to_owned(), Value::Array(dlist));
        }
        if !svc.secret_handles.is_empty() {
            s.insert("secret_handles".to_owned(), json!(svc.secret_handles));
        }
        services.insert(svc.id.clone(), Value::Object(s));
    }
    root.insert("services".to_owned(), Value::Object(services));

    if !spec.named_volumes.is_empty() {
        root.insert("named_volumes".to_owned(), json!(spec.named_volumes));
    }
    if !spec.networks.is_empty() {
        root.insert("networks".to_owned(), json!(spec.networks));
    }
    if !spec.config_handles.is_empty() {
        root.insert("config_handles".to_owned(), json!(spec.config_handles));
    }
    if !spec.secret_handles.is_empty() {
        root.insert("secret_handles".to_owned(), json!(spec.secret_handles));
    }
    Value::Object(root)
}

fn probe_to_json(hc: &Healthcheck) -> Value {
    let mut p = Map::new();
    let act = match &hc.action {
        ProbeAction::Exec { command } => json!({"kind": "exec", "command": command}),
        ProbeAction::HttpGet { path, port, scheme } => {
            json!({"kind": "http_get", "path": path, "port": port, "scheme": scheme})
        }
        ProbeAction::TcpSocket { port } => json!({"kind": "tcp_socket", "port": port}),
    };
    p.insert("action".to_owned(), act);
    if let Some(iv) = &hc.interval {
        p.insert("interval".to_owned(), json!(iv));
    }
    if let Some(to) = &hc.timeout {
        p.insert("timeout".to_owned(), json!(to));
    }
    if let Some(rt) = hc.retries {
        p.insert("retries".to_owned(), json!(rt));
    }
    if let Some(sp) = &hc.start_period {
        p.insert("start_period".to_owned(), json!(sp));
    }
    Value::Object(p)
}

fn ensure_closed_keys(
    obj: &Map<String, Value>,
    allowed: &[&str],
    code: &'static str,
) -> Result<()> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(unsupported(
                code,
                "unrecognized field in canonical workload specification",
                0,
            ));
        }
    }
    Ok(())
}

fn parse_string_vec(val: &Value, code: &'static str) -> Result<Vec<String>> {
    let arr = val
        .as_array()
        .ok_or_else(|| invalid(code, "Expected an array of strings"))?;
    require(
        arr.len() <= MAX_LIST_ITEMS,
        "list_limit",
        "List exceeds 128 items",
    )?;
    let screen = screens()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| invalid(code, "Expected string element"))?;
        screen.screen_literal_value(s)?;
        out.push(s.to_owned());
    }
    Ok(out)
}

fn parse_u16_val(val: &Value, code: &'static str) -> Result<u16> {
    let n = val
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid(code, "Expected a TCP/UDP port integer in 1..=65535"))?;
    Ok(n)
}

fn parse_u32_val(val: &Value, code: &'static str) -> Result<u32> {
    val.as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| invalid(code, "Expected a non-negative 32-bit integer"))
}

fn parse_probe_json(val: &Value) -> Result<Healthcheck> {
    let screen = screens()?;
    let obj = val
        .as_object()
        .ok_or_else(|| invalid("invalid_probe", "Probe must be an object"))?;
    ensure_closed_keys(
        obj,
        &["action", "interval", "timeout", "retries", "start_period"],
        "workload_spec_field",
    )?;
    let act_obj = obj
        .get("action")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("invalid_probe", "Probe requires action object"))?;
    let kind = act_obj
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("invalid_probe", "Probe action requires kind"))?;
    let action = match kind {
        "exec" => {
            ensure_closed_keys(act_obj, &["kind", "command"], "workload_spec_field")?;
            let command = parse_string_vec(
                act_obj
                    .get("command")
                    .ok_or_else(|| invalid("invalid_probe", "exec probe requires command"))?,
                "invalid_probe",
            )?;
            require(
                !command.is_empty(),
                "invalid_probe",
                "exec command must be non-empty",
            )?;
            ProbeAction::Exec { command }
        }
        "http_get" => {
            ensure_closed_keys(
                act_obj,
                &["kind", "path", "port", "scheme"],
                "workload_spec_field",
            )?;
            let path = act_obj
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("invalid_probe", "http_get requires path"))?;
            screen.screen_literal_value(path)?;
            let port = parse_u16_val(
                act_obj
                    .get("port")
                    .ok_or_else(|| invalid("invalid_probe", "http_get requires port"))?,
                "invalid_probe",
            )?;
            let scheme = act_obj
                .get("scheme")
                .and_then(Value::as_str)
                .unwrap_or("HTTP");
            screen.screen_literal_value(scheme)?;
            ProbeAction::HttpGet {
                path: path.to_owned(),
                port,
                scheme: scheme.to_owned(),
            }
        }
        "tcp_socket" => {
            ensure_closed_keys(act_obj, &["kind", "port"], "workload_spec_field")?;
            let port = parse_u16_val(
                act_obj
                    .get("port")
                    .ok_or_else(|| invalid("invalid_probe", "tcp_socket requires port"))?,
                "invalid_probe",
            )?;
            ProbeAction::TcpSocket { port }
        }
        _ => return Err(invalid("invalid_probe", "Unknown probe action kind")),
    };
    let opt_str = |k: &str| -> Result<Option<String>> {
        let Some(v) = obj.get(k) else {
            return Ok(None);
        };
        let s = v
            .as_str()
            .ok_or_else(|| invalid("invalid_probe", "Probe timing must be a string"))?;
        screen.screen_literal_value(s)?;
        Ok(Some(s.to_owned()))
    };
    let retries = obj
        .get("retries")
        .map(|v| parse_u32_val(v, "invalid_probe"))
        .transpose()?;
    Ok(Healthcheck {
        action,
        interval: opt_str("interval")?,
        timeout: opt_str("timeout")?,
        retries,
        start_period: opt_str("start_period")?,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: parses and screens canonical critx.workload-spec/2 objects into WorkloadSpec"
)]
pub fn spec_from_json_value(val: &Value) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let root = val.as_object().ok_or_else(|| {
        unsupported(
            "workload_spec_root",
            "supply a JSON/YAML/TOML mapping representing critx.workload-spec/2",
            0,
        )
    })?;
    ensure_closed_keys(
        root,
        &[
            "format",
            "services",
            "named_volumes",
            "networks",
            "config_handles",
            "secret_handles",
        ],
        "workload_spec_field",
    )?;
    if let Some(fmt_val) = root.get("format") {
        let fmt_str = fmt_val
            .as_str()
            .ok_or_else(|| unsupported("workload_spec_format", "format must be a string", 0))?;
        if fmt_str != SPEC_PROFILE {
            return Err(unsupported(
                "workload_spec_format",
                "expected format \"critx.workload-spec/2\"",
                0,
            ));
        }
    }
    let raw_services = root.get("services").ok_or_else(|| {
        unsupported(
            "workload_spec_services",
            "critx.workload-spec/2 requires a services mapping or array",
            0,
        )
    })?;

    let count = match raw_services {
        Value::Object(map) => map.len(),
        Value::Array(arr) => arr.len(),
        _ => {
            return Err(unsupported(
                "workload_spec_services",
                "Supply a map keyed by service id or an array of services with id fields",
                0,
            ));
        }
    };
    require(
        (1..=MAX_SERVICES).contains(&count),
        "services_count",
        "Supply between 1 and 64 services",
    )?;

    let keyed = raw_services.as_object().into_iter().flatten();
    let indexed = raw_services.as_array().into_iter().flatten();
    let mut services_map = BTreeMap::new();
    for (key, value) in keyed
        .map(|(id, value)| (Some(id), value))
        .chain(indexed.map(|value| (None, value)))
    {
        let sobj = value.as_object().ok_or_else(|| {
            invalid(
                "expected_object",
                "Each service declaration must be an object",
            )
        })?;
        let svc_id = if let Some(id) = key {
            require(
                !sobj.contains_key("id"),
                "workload_spec_field",
                "Supply the service id as the mapping key only",
            )?;
            id.as_str()
        } else {
            sobj.get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("logical_id", "Service object requires id"))?
        };
        screen.validate_service_id(svc_id)?;
        ensure_closed_keys(
            sobj,
            &[
                "id",
                "image",
                "entrypoint",
                "args",
                "working_dir",
                "user",
                "env",
                "env_files",
                "ports",
                "mounts",
                "healthcheck",
                "liveness",
                "restart",
                "read_only_rootfs",
                "no_new_privileges",
                "cap_drop",
                "replicas",
                "limits",
                "update",
                "depends_on",
                "secret_handles",
            ],
            "workload_spec_field",
        )?;
        if services_map.contains_key(svc_id) {
            return Err(invalid("duplicate_service", "Duplicate service identifier"));
        }
        let image = sobj
            .get("image")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("image_type_or_length", "Service requires image string"))?;
        screen.validate_image(image)?;

        let entrypoint = sobj
            .get("entrypoint")
            .map(|v| parse_string_vec(v, "invalid_entrypoint"))
            .transpose()?;
        let args = sobj
            .get("args")
            .map(|v| parse_string_vec(v, "arguments_shape"))
            .transpose()?
            .unwrap_or_default();
        let working_dir = match sobj.get("working_dir") {
            Some(v) => {
                let s = v.as_str().ok_or_else(|| {
                    invalid("invalid_working_dir", "working_dir must be a string")
                })?;
                screen.screen_literal_value(s)?;
                Some(s.to_owned())
            }
            None => None,
        };
        let user = match sobj.get("user") {
            Some(Value::String(s)) => Some(super::parse_user_str(s, screen)?),
            Some(Value::Object(umap)) => {
                ensure_closed_keys(
                    umap,
                    &["user", "group", "run_as_non_root"],
                    "workload_spec_field",
                )?;
                let u_str = match umap.get("user") {
                    Some(v) => {
                        let s = v
                            .as_str()
                            .ok_or_else(|| invalid("invalid_user", "user.user must be a string"))?;
                        screen.screen_literal_value(s)?;
                        Some(s.to_owned())
                    }
                    None => None,
                };
                let g_str = match umap.get("group") {
                    Some(v) => {
                        let s = v.as_str().ok_or_else(|| {
                            invalid("invalid_user", "user.group must be a string")
                        })?;
                        screen.screen_literal_value(s)?;
                        Some(s.to_owned())
                    }
                    None => None,
                };
                let run_as_non_root = match umap.get("run_as_non_root") {
                    Some(v) => v.as_bool().ok_or_else(|| {
                        invalid("invalid_user", "run_as_non_root must be boolean")
                    })?,
                    None => u_str.as_deref().is_some_and(|u| u != "0" && u != "root"),
                };
                Some(UserSpec {
                    user: u_str,
                    group: g_str,
                    run_as_non_root,
                })
            }
            None => None,
            _ => return Err(invalid("invalid_user", "user must be an object or string")),
        };

        let mut env = BTreeMap::new();
        if let Some(eval) = sobj.get("env") {
            let emap = eval
                .as_object()
                .ok_or_else(|| invalid("invalid_env", "env must be an object"))?;
            require(
                emap.len() <= MAX_LIST_ITEMS,
                "list_limit",
                "Too many env entries",
            )?;
            for (k, ev) in emap {
                require(
                    screen.env_key.is_match(k),
                    "invalid_env_name",
                    "Use ASCII identifier syntax for environment variable names",
                )?;
                let source = match ev {
                    Value::String(lit) => {
                        screen.screen_literal_env(k, lit)?;
                        EnvSource::Literal { value: lit.clone() }
                    }
                    Value::Object(eobj) => {
                        let kind = eobj
                            .get("kind")
                            .and_then(Value::as_str)
                            .ok_or_else(|| invalid("invalid_env", "env entry requires kind"))?;
                        match kind {
                            "literal" => {
                                ensure_closed_keys(
                                    eobj,
                                    &["kind", "value"],
                                    "workload_spec_field",
                                )?;
                                let lit =
                                    eobj.get("value").and_then(Value::as_str).ok_or_else(|| {
                                        invalid("invalid_env", "literal env requires value")
                                    })?;
                                screen.screen_literal_env(k, lit)?;
                                EnvSource::Literal {
                                    value: lit.to_owned(),
                                }
                            }
                            "config_handle" | "secret_handle" => {
                                ensure_closed_keys(
                                    eobj,
                                    &["kind", "name", "key"],
                                    "workload_spec_field",
                                )?;
                                let name =
                                    eobj.get("name").and_then(Value::as_str).ok_or_else(|| {
                                        invalid("invalid_handle", "handle requires name")
                                    })?;
                                let hkey =
                                    eobj.get("key").and_then(Value::as_str).ok_or_else(|| {
                                        invalid("invalid_handle", "handle requires key")
                                    })?;
                                screen.screen_handle_name(name)?;
                                screen.screen_handle_name(hkey)?;
                                if kind == "config_handle" {
                                    EnvSource::ConfigHandle {
                                        name: name.to_owned(),
                                        key: hkey.to_owned(),
                                    }
                                } else {
                                    EnvSource::SecretHandle {
                                        name: name.to_owned(),
                                        key: hkey.to_owned(),
                                    }
                                }
                            }
                            _ => return Err(invalid("invalid_env", "Unknown env entry kind")),
                        }
                    }
                    _ => return Err(invalid("invalid_env", "env value must be object or string")),
                };
                env.insert(k.clone(), source);
            }
        }

        let env_files = sobj
            .get("env_files")
            .map(|v| parse_string_vec(v, "invalid_env_file"))
            .transpose()?
            .unwrap_or_default();

        let mut ports = Vec::new();
        if let Some(pval) = sobj.get("ports") {
            let parr = pval
                .as_array()
                .ok_or_else(|| invalid("invalid_port", "ports must be an array"))?;
            require(parr.len() <= MAX_LIST_ITEMS, "list_limit", "Too many ports")?;
            for item in parr {
                let pobj = item
                    .as_object()
                    .ok_or_else(|| invalid("invalid_port", "port entry must be an object"))?;
                ensure_closed_keys(
                    pobj,
                    &[
                        "scope",
                        "service_port",
                        "host_ip",
                        "published",
                        "target",
                        "protocol",
                    ],
                    "workload_spec_field",
                )?;
                let host_ip = match pobj.get("host_ip") {
                    Some(v) => {
                        let s = v
                            .as_str()
                            .ok_or_else(|| invalid("invalid_port", "host_ip must be a string"))?;
                        screen.screen_literal_value(s)?;
                        Some(s.to_owned())
                    }
                    None => None,
                };
                let published = pobj
                    .get("published")
                    .map(|v| parse_u16_val(v, "invalid_port"))
                    .transpose()?;
                let target = parse_u16_val(
                    pobj.get("target")
                        .ok_or_else(|| invalid("invalid_port", "port requires target"))?,
                    "invalid_port",
                )?;
                let protocol = pobj
                    .get("protocol")
                    .and_then(Value::as_str)
                    .unwrap_or("tcp")
                    .to_ascii_lowercase();
                require(
                    matches!(protocol.as_str(), "tcp" | "udp"),
                    "invalid_port",
                    "port protocol must be tcp or udp",
                )?;
                let service_port = pobj
                    .get("service_port")
                    .map(|v| parse_u16_val(v, "invalid_port"))
                    .transpose()?;
                let scope = PortScope::for_ports(published, service_port);
                require(
                    pobj.get("scope").is_none_or(|v| v == scope.as_str())
                        && (host_ip.is_none()
                            || (scope == PortScope::Host && service_port.is_none())),
                    "invalid_port",
                    "Port scope disagrees with host or Service fields",
                )?;
                ports.push(PortMapping {
                    scope,
                    service_port,
                    host_ip,
                    published,
                    target,
                    protocol,
                });
            }
        }

        let mut mounts = Vec::new();
        if let Some(mval) = sobj.get("mounts") {
            let marr = mval
                .as_array()
                .ok_or_else(|| invalid("invalid_mount", "mounts must be an array"))?;
            require(
                marr.len() <= MAX_LIST_ITEMS,
                "list_limit",
                "Too many mounts",
            )?;
            for item in marr {
                let mobj = item
                    .as_object()
                    .ok_or_else(|| invalid("invalid_mount", "mount entry must be an object"))?;
                ensure_closed_keys(
                    mobj,
                    &["kind", "source", "target", "read_only"],
                    "workload_spec_field",
                )?;
                let kind = parse_mount_kind(
                    mobj.get("kind")
                        .and_then(Value::as_str)
                        .ok_or_else(|| invalid("invalid_mount", "mount requires kind"))?,
                )?;
                let source = match mobj.get("source") {
                    Some(v) => {
                        let s = v.as_str().ok_or_else(|| {
                            invalid("invalid_mount", "mount.source must be a string")
                        })?;
                        screen.screen_literal_value(s)?;
                        Some(s.to_owned())
                    }
                    None => None,
                };
                let target = mobj
                    .get("target")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("invalid_mount", "mount requires target"))?;
                screen.screen_literal_value(target)?;
                let read_only = match mobj.get("read_only") {
                    Some(v) => v
                        .as_bool()
                        .ok_or_else(|| invalid("invalid_mount", "read_only must be boolean"))?,
                    None => false,
                };
                mounts.push(MountSpec {
                    kind,
                    source,
                    target: target.to_owned(),
                    read_only,
                });
            }
        }

        let healthcheck = sobj.get("healthcheck").map(parse_probe_json).transpose()?;
        let liveness = sobj.get("liveness").map(parse_probe_json).transpose()?;
        let restart = match sobj.get("restart") {
            Some(v) => RestartPolicy::from_compose(
                v.as_str()
                    .ok_or_else(|| invalid("restart_policy", "restart must be a string"))?,
            )?,
            None => RestartPolicy::No,
        };
        let read_only_rootfs = match sobj.get("read_only_rootfs") {
            Some(v) => v
                .as_bool()
                .ok_or_else(|| invalid("invalid_bool", "read_only_rootfs must be boolean"))?,
            None => false,
        };
        let no_new_privileges = match sobj.get("no_new_privileges") {
            Some(v) => v
                .as_bool()
                .ok_or_else(|| invalid("invalid_bool", "no_new_privileges must be boolean"))?,
            None => false,
        };
        let cap_drop = sobj
            .get("cap_drop")
            .map(|v| parse_string_vec(v, "invalid_cap"))
            .transpose()?
            .unwrap_or_default();
        let replicas = match sobj.get("replicas") {
            Some(v) => {
                let r = parse_u32_val(v, "invalid_replicas")?;
                require(
                    (1..=1024).contains(&r),
                    "invalid_replicas",
                    "replicas must be in 1..=1024",
                )?;
                r
            }
            None => 1,
        };
        let limits = match sobj.get("limits") {
            Some(lval) => {
                let lobj = lval
                    .as_object()
                    .ok_or_else(|| invalid("invalid_limits", "limits must be an object"))?;
                ensure_closed_keys(lobj, &["cpus", "memory"], "workload_spec_field")?;
                let cpus = match lobj.get("cpus") {
                    Some(v) => {
                        let s = v
                            .as_str()
                            .ok_or_else(|| invalid("invalid_limits", "cpus must be a string"))?;
                        screen.screen_literal_value(s)?;
                        Some(s.to_owned())
                    }
                    None => None,
                };
                let memory = match lobj.get("memory") {
                    Some(v) => {
                        let s = v
                            .as_str()
                            .ok_or_else(|| invalid("invalid_limits", "memory must be a string"))?;
                        screen.screen_literal_value(s)?;
                        Some(s.to_owned())
                    }
                    None => None,
                };
                ResourceLimits { cpus, memory }
            }
            None => ResourceLimits::default(),
        };
        let update = match sobj.get("update") {
            Some(uval) => {
                let uobj = uval
                    .as_object()
                    .ok_or_else(|| invalid("invalid_update", "update must be an object"))?;
                ensure_closed_keys(
                    uobj,
                    &["max_surge", "max_unavailable", "order", "failure_action"],
                    "workload_spec_field",
                )?;
                let max_surge = parse_u32_val(
                    uobj.get("max_surge")
                        .ok_or_else(|| invalid("invalid_update", "update requires max_surge"))?,
                    "invalid_update",
                )?;
                let max_unavailable = parse_u32_val(
                    uobj.get("max_unavailable").ok_or_else(|| {
                        invalid("invalid_update", "update requires max_unavailable")
                    })?,
                    "invalid_update",
                )?;
                let order = match uobj.get("order") {
                    Some(v) => {
                        let s = v
                            .as_str()
                            .ok_or_else(|| invalid("invalid_update", "order must be a string"))?;
                        screen.screen_literal_value(s)?;
                        Some(s.to_owned())
                    }
                    None => None,
                };
                let failure_action = match uobj.get("failure_action") {
                    Some(v) => {
                        let s = v.as_str().ok_or_else(|| {
                            invalid("invalid_update", "failure_action must be a string")
                        })?;
                        screen.screen_literal_value(s)?;
                        Some(s.to_owned())
                    }
                    None => None,
                };
                Some(UpdatePolicy {
                    max_surge,
                    max_unavailable,
                    order,
                    failure_action,
                })
            }
            None => None,
        };

        let mut depends_on = Vec::new();
        if let Some(dval) = sobj.get("depends_on") {
            let darr = dval
                .as_array()
                .ok_or_else(|| invalid("invalid_depends_on", "depends_on must be an array"))?;
            require(
                darr.len() <= MAX_LIST_ITEMS,
                "list_limit",
                "Too many dependencies",
            )?;
            for item in darr {
                let dobj = item
                    .as_object()
                    .ok_or_else(|| invalid("invalid_depends_on", "dependency must be an object"))?;
                ensure_closed_keys(dobj, &["service", "condition"], "workload_spec_field")?;
                let target_svc = dobj
                    .get("service")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("invalid_depends_on", "dependency requires service"))?;
                screen.validate_service_id(target_svc)?;
                let condition = match dobj.get("condition") {
                    Some(v) => DependencyCondition::from_record(v.as_str().ok_or_else(|| {
                        invalid("depends_on_condition", "condition must be a string")
                    })?)?,
                    None => DependencyCondition::ServiceStarted,
                };
                depends_on.push(DependencySpec {
                    service: target_svc.to_owned(),
                    condition,
                });
            }
            depends_on.sort();
        }

        let svc_secrets = match sobj.get("secret_handles") {
            Some(v) => {
                let list = parse_string_vec(v, "invalid_secret_handle")?;
                for h in &list {
                    screen.screen_handle_name(h)?;
                }
                list
            }
            None => Vec::new(),
        };

        services_map.insert(
            svc_id,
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
                liveness,
                restart,
                read_only_rootfs,
                no_new_privileges,
                cap_drop,
                replicas,
                limits,
                update,
                depends_on,
                secret_handles: svc_secrets,
            },
        );
    }

    let named_volumes: BTreeSet<String> = root
        .get("named_volumes")
        .map(|v| parse_string_vec(v, "invalid_volume"))
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .collect();
    let networks: BTreeSet<String> = root
        .get("networks")
        .map(|v| parse_string_vec(v, "invalid_network"))
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .collect();

    let mut config_handles = BTreeMap::new();
    if let Some(cval) = root.get("config_handles") {
        let cmap = cval
            .as_object()
            .ok_or_else(|| invalid("invalid_handle", "config_handles must be an object"))?;
        for (hname, entries_val) in cmap {
            screen.screen_handle_name(hname)?;
            let emap = entries_val.as_object().ok_or_else(|| {
                invalid("invalid_handle", "config handle entries must be an object")
            })?;
            let mut entries = BTreeMap::new();
            for (k, v) in emap {
                screen.screen_handle_name(k)?;
                let s = v
                    .as_str()
                    .ok_or_else(|| invalid("invalid_handle", "config entry must be a string"))?;
                screen.screen_literal_value(s)?;
                entries.insert(k.clone(), s.to_owned());
            }
            config_handles.insert(hname.clone(), entries);
        }
    }

    let mut secret_handles: BTreeSet<String> = root
        .get("secret_handles")
        .map(|v| parse_string_vec(v, "invalid_secret_handle"))
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .collect();
    for h in &secret_handles {
        screen.screen_handle_name(h)?;
    }
    for svc in services_map.values() {
        for h in &svc.secret_handles {
            secret_handles.insert(h.clone());
        }
    }

    Ok(WorkloadSpec {
        services: services_map.into_values().collect(),
        named_volumes,
        networks,
        config_handles,
        secret_handles,
    })
}

fn record_omitted_exclusions(
    source_tree: &Tree,
    target_tree: &Tree,
    excluded_rule: usize,
    context: &Context<'_>,
    service_indices: &BTreeMap<String, usize>,
) {
    let mut target_addresses = BTreeSet::new();
    for idx in 0..target_tree.nodes.len() {
        target_addresses.insert(target_tree.address(idx));
    }
    for idx in 0..source_tree.nodes.len() {
        let addr = source_tree.address(idx);
        if addr.is_empty() || target_addresses.contains(&addr) {
            continue;
        }
        if let Some((id, field)) = addr
            .strip_prefix("/services/")
            .and_then(|s| s.split_once('/'))
            && let Some(index) = service_indices.get(id)
        {
            context.exclude_by(
                &format!("/services/{index}/{field}"),
                "normalization-loss",
                excluded_rule,
            );
        } else {
            context.exclude_by(&addr, "normalization-loss", excluded_rule);
        }
    }
}

fn parse_structured(
    source: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    let converted;
    let json_bytes: &[u8] = match source {
        Profile::Json => {
            crate::json::check(bytes, limits, cancel)?;
            bytes
        }
        Profile::Yaml => {
            converted = crate::yaml::Document::parse_with_cancel(bytes, limits, cancel)?
                .to_json_checked(limits, cancel)?;
            &converted
        }
        #[cfg(feature = "toml")]
        Profile::Toml => {
            converted = crate::toml::Document::parse_with_cancel(bytes, limits, cancel)?
                .to_json_checked(limits, cancel)?;
            &converted
        }
        _ => {
            return Err(unsupported(
                "conversion_profile",
                "unsupported structured workload source",
                0,
            ));
        }
    };
    serde_json::from_slice(json_bytes)
        .map_err(|_e| Error::invalid("json_syntax", "invalid structured workload document"))
}

fn record_service_moves(
    adapter: &Adapter,
    indices: &BTreeMap<String, usize>,
    context: &Context<'_>,
    exclusion: usize,
) -> Result<()> {
    let (language, object) = match adapter.source {
        Profile::Json => ("json", "object"),
        Profile::Yaml => ("yaml", "mapping"),
        Profile::Toml => ("toml", "table"),
        _ => return Err(Error::missing("structured workload source")),
    };
    let rule = |kind, target| {
        adapter
            .observed_at(
                "typed_values",
                &[language, kind],
                Some(&["workload", target]),
            )
            .ok_or_else(|| Error::missing("workload service mapping rule"))
    };
    let item_rule = rule(object, "service")?;
    let id_rule = rule("string", "service-id")?;
    for (id, index) in indices {
        let from = format!("/services/{index}");
        let to = format!("/services/{id}");
        context.moved(&from, &to, item_rule);
        let id_field = format!("{from}/id");
        context.moved(&id_field, &to, id_rule);
        // Only the member name `id` disappears; its value becomes the key.
        context.exclude_by(&id_field, "normalization-loss", exclusion);
    }
    Ok(())
}

pub fn convert(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    admit_input(bytes, limits, cancel)?;
    let expected = crate::conversion_mode(source, target);
    if expected != Some(mode) {
        return Err(unsupported(
            "conversion_profile",
            "exact input/target profiles do not implement the selected workload conversion",
            0,
        ));
    }

    // Array positions belong to the original input, not the ID-sorted service model.
    let mut structured_had_format = false;
    let mut service_indices = BTreeMap::new();
    let tabular_source = matches!(source, Profile::Csv | Profile::Jsonl);
    let spec = if let Some(src_fmt) = spec_format_of(source) {
        parse_spec(src_fmt, bytes)?
    } else if source == Profile::Csv {
        #[cfg(feature = "csv")]
        {
            records::from_csv(bytes, context, limits, cancel)?
        }
        #[cfg(not(feature = "csv"))]
        {
            return Err(unsupported(
                "format_feature",
                "csv is not installed in this embedding",
                0,
            ));
        }
    } else if source == Profile::Jsonl {
        #[cfg(feature = "jsonl")]
        {
            records::from_jsonl(bytes, context, limits, cancel)?
        }
        #[cfg(not(feature = "jsonl"))]
        {
            return Err(unsupported(
                "format_feature",
                "jsonl is not installed in this embedding",
                0,
            ));
        }
    } else {
        let mut structured = parse_structured(source, bytes, limits, cancel)?;
        let spec = spec_from_json_value(&structured)?;
        structured_had_format = structured.get("format").is_some();
        if context.excluded.is_some()
            && let Some(Value::Array(items)) = structured.get_mut("services")
        {
            for (index, item) in items.iter_mut().enumerate() {
                if let Some(Value::String(id)) = item.get_mut("id").map(Value::take) {
                    service_indices.insert(id, index);
                }
            }
        }
        spec
    };

    // 2. Emit target representation.
    let output = if let Some(tgt_fmt) = spec_format_of(target) {
        let candidate = emit_for(tgt_fmt, &spec)?;
        if context.excluded.is_some() && !tabular_source {
            let src_tree = build_tree(None, &spec, limits.units)?;
            let readback = parse_spec(tgt_fmt, &candidate)?;
            let tgt_tree = build_tree(None, &readback, limits.units)?;
            let adapter = crate::rules::adapter(mode, source, target)
                .ok_or_else(|| Error::missing("workload adapter"))?;
            let rule_idx = adapter
                .observed_at("typed_values", &[], None)
                .ok_or_else(|| Error::missing("workload exclusion rule"))?;
            if !service_indices.is_empty() {
                record_service_moves(adapter, &service_indices, context, rule_idx)?;
            }
            if structured_had_format {
                context.exclude_by("/format", "normalization-loss", rule_idx);
            }
            record_omitted_exclusions(&src_tree, &tgt_tree, rule_idx, context, &service_indices);
        }
        candidate
    } else if target == Profile::Csv {
        #[cfg(feature = "csv")]
        {
            records::to_csv(&spec, context, limits, cancel)?
        }
        #[cfg(not(feature = "csv"))]
        {
            return Err(unsupported(
                "format_feature",
                "csv is not installed in this embedding",
                0,
            ));
        }
    } else if target == Profile::Jsonl {
        #[cfg(feature = "jsonl")]
        {
            records::to_jsonl(&spec, context, limits, cancel)?
        }
        #[cfg(not(feature = "jsonl"))]
        {
            return Err(unsupported(
                "format_feature",
                "jsonl is not installed in this embedding",
                0,
            ));
        }
    } else {
        let canonical_json = serde_json::to_vec(&spec_to_json_value(&spec))
            .map_err(|_e| Error::invalid("workload_json", "cannot serialize workload JSON"))?;
        match target {
            Profile::Json => crate::json_support::serialize(&canonical_json, limits, cancel)?,
            Profile::Yaml => {
                let doc =
                    crate::json::Document::parse_with_cancel(&canonical_json, limits, cancel)?;
                crate::yaml::from_json_checked(&doc, limits, cancel)?
            }
            #[cfg(feature = "toml")]
            Profile::Toml => {
                let doc =
                    crate::json::Document::parse_with_cancel(&canonical_json, limits, cancel)?;
                crate::toml::from_json_checked(&doc, limits, cancel)?
            }
            _ => {
                return Err(unsupported(
                    "conversion_profile",
                    "unsupported structured workload target",
                    0,
                ));
            }
        }
    };

    Ceiling {
        limit: "output_bytes",
        allowed: limits.output_bytes,
        quantity: Quantity::Bytes,
    }
    .admit(output.len() as u64, "serialized workload output bytes")?;
    Ok(output)
}

// --- Rule Tables (`regen.adapter-rules/2`) for all 10 + 90 + 60 routes ---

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

const EXCLUDE_RESIDUE: Rule = Rule {
    universe: "typed_values",
    source: None,
    when: "target-omitted field",
    effect: Effect::Excluded,
};

const WORKLOAD_SAME_RULES: &[Rule] = &[
    value(&[], &[]),
    value(&["workload", "root"], &["workload", "root"]),
    value(&["workload", "service"], &["workload", "service"]),
    value(&["workload", "map"], &["workload", "map"]),
    value(&["workload", "list"], &["workload", "list"]),
    value(&["workload", "member"], &["workload", "member"]),
    value(&["workload", "service-id"], &["workload", "service-id"]),
    value(&["workload", "image"], &["workload", "image"]),
    value(&["workload", "string"], &["workload", "string"]),
    value(&["workload", "number"], &["workload", "number"]),
    value(&["workload", "boolean"], &["workload", "boolean"]),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

const WORKLOAD_CROSS_RULES: &[Rule] = &[
    value(&[], &[]),
    value(&["workload", "root"], &["workload", "root"]),
    value(&["workload", "service"], &["workload", "service"]),
    value(&["workload", "map"], &["workload", "map"]),
    value(&["workload", "list"], &["workload", "list"]),
    value(&["workload", "member"], &["workload", "member"]),
    value(&["workload", "service-id"], &["workload", "service-id"]),
    value(&["workload", "image"], &["workload", "image"]),
    rewritten(&["workload", "string"], &["workload", "string"], ""),
    rewritten(&["workload", "number"], &["workload", "number"], ""),
    value(&["workload", "boolean"], &["workload", "boolean"]),
    EXCLUDE_RESIDUE,
    refuse_code("workload_*", "target capability or conflict"),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

const WORKLOAD_TO_JSON_RULES: &[Rule] = &[
    value(&[], &[]),
    value(&["workload", "root"], &["json", "object"]),
    value(&["workload", "service"], &["json", "object"]),
    value(&["workload", "map"], &["json", "object"]),
    value(&["workload", "list"], &["json", "array"]),
    value(&["workload", "member"], &["json", "string-key"]),
    value(&["workload", "service-id"], &["json", "string-key"]),
    value(&["workload", "image"], &["json", "string"]),
    value(&["workload", "string"], &["json", "string"]),
    value(&["workload", "number"], &["json", "number"]),
    value(&["workload", "boolean"], &["json", "boolean"]),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

const JSON_TO_WORKLOAD_RULES: &[Rule] = &[
    value(&[], &[]),
    mapped_when(&["json", "object"], &["workload", "root"], "document root"),
    mapped_when(
        &["json", "object"],
        &["workload", "service"],
        "service entry",
    ),
    mapped_when(&["json", "object"], &["workload", "map"], "nested object"),
    mapped_when(&["json", "array"], &["workload", "list"], "ordered field"),
    mapped_when(
        &["json", "string-key"],
        &["workload", "member"],
        "field key",
    ),
    mapped_when(
        &["json", "string-key"],
        &["workload", "service-id"],
        "service id",
    ),
    mapped_when(&["json", "string"], &["workload", "image"], "pinned image"),
    rewritten(&["json", "string"], &["workload", "string"], "string field"),
    rewritten(
        &["json", "number"],
        &["workload", "number"],
        "numeric field",
    ),
    value(&["json", "boolean"], &["workload", "boolean"]),
    rewritten(&["json", "array"], &["workload", "map"], "indexed services"),
    mapped_when(
        &["json", "string"],
        &["workload", "service-id"],
        "array service id",
    ),
    EXCLUDE_RESIDUE,
    refuse_code("workload_*", "invalid spec or target refusal"),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

const WORKLOAD_TO_YAML_RULES: &[Rule] = &[
    value(&[], &[]),
    value(&["workload", "root"], &["yaml", "mapping"]),
    value(&["workload", "service"], &["yaml", "mapping"]),
    value(&["workload", "map"], &["yaml", "mapping"]),
    value(&["workload", "list"], &["yaml", "sequence"]),
    value(&["workload", "member"], &["yaml", "string"]),
    value(&["workload", "service-id"], &["yaml", "string"]),
    value(&["workload", "image"], &["yaml", "string"]),
    value(&["workload", "string"], &["yaml", "string"]),
    value(&["workload", "number"], &["yaml", "integer"]),
    value(&["workload", "boolean"], &["yaml", "boolean"]),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

const YAML_TO_WORKLOAD_RULES: &[Rule] = &[
    value(&[], &[]),
    mapped_when(&["yaml", "mapping"], &["workload", "root"], "document root"),
    mapped_when(
        &["yaml", "mapping"],
        &["workload", "service"],
        "service entry",
    ),
    mapped_when(&["yaml", "mapping"], &["workload", "map"], "nested mapping"),
    mapped_when(
        &["yaml", "sequence"],
        &["workload", "list"],
        "ordered field",
    ),
    mapped_when(&["yaml", "string"], &["workload", "member"], "field key"),
    mapped_when(
        &["yaml", "string"],
        &["workload", "service-id"],
        "service id",
    ),
    mapped_when(&["yaml", "string"], &["workload", "image"], "pinned image"),
    rewritten(&["yaml", "string"], &["workload", "string"], "string field"),
    rewritten(
        &["yaml", "integer"],
        &["workload", "number"],
        "integer field",
    ),
    value(&["yaml", "boolean"], &["workload", "boolean"]),
    rewritten(
        &["yaml", "sequence"],
        &["workload", "map"],
        "indexed services",
    ),
    EXCLUDE_RESIDUE,
    refuse_code("workload_*", "invalid spec or target refusal"),
    refuse_code("yaml_json_*", "non-JSON YAML construct"),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

#[cfg(feature = "toml")]
const WORKLOAD_TO_TOML_RULES: &[Rule] = &[
    value(&[], &[]),
    value(&["workload", "root"], &["toml", "table"]),
    value(&["workload", "service"], &["toml", "inline-table"]),
    value(&["workload", "map"], &["toml", "inline-table"]),
    value(&["workload", "list"], &["toml", "array"]),
    value(&["workload", "member"], &["toml", "string-key"]),
    value(&["workload", "service-id"], &["toml", "string-key"]),
    value(&["workload", "image"], &["toml", "string"]),
    value(&["workload", "string"], &["toml", "string"]),
    value(&["workload", "number"], &["toml", "integer"]),
    value(&["workload", "boolean"], &["toml", "boolean"]),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

#[cfg(feature = "toml")]
const TOML_TO_WORKLOAD_RULES: &[Rule] = &[
    value(&[], &[]),
    mapped_when(&["toml", "table"], &["workload", "root"], "document root"),
    mapped_when(
        &["toml", "table"],
        &["workload", "service"],
        "service table",
    ),
    mapped_when(&["toml", "table"], &["workload", "map"], "nested table"),
    mapped_when(
        &["toml", "inline-table"],
        &["workload", "service"],
        "inline service",
    ),
    mapped_when(
        &["toml", "inline-table"],
        &["workload", "map"],
        "inline map",
    ),
    mapped_when(&["toml", "array"], &["workload", "list"], "ordered field"),
    mapped_when(
        &["toml", "string-key"],
        &["workload", "member"],
        "field key",
    ),
    mapped_when(
        &["toml", "string-key"],
        &["workload", "service-id"],
        "service id",
    ),
    mapped_when(&["toml", "string"], &["workload", "image"], "pinned image"),
    rewritten(&["toml", "string"], &["workload", "string"], "string field"),
    rewritten(
        &["toml", "integer"],
        &["workload", "number"],
        "integer field",
    ),
    value(&["toml", "boolean"], &["workload", "boolean"]),
    rewritten(&["toml", "array"], &["workload", "map"], "indexed services"),
    mapped_when(
        &["toml", "string"],
        &["workload", "service-id"],
        "array service id",
    ),
    EXCLUDE_RESIDUE,
    refuse_code("workload_*", "invalid spec or target refusal"),
    refuse_code("toml_json_*", "TOML datetime or nonfinite"),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
];

pub fn tables() -> &'static [&'static Adapter] {
    static TABLES: OnceLock<&'static [&'static Adapter]> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut adapters: Vec<Adapter> = Vec::with_capacity(160);
        for fmt in SpecFormat::ALL {
            let p = profile_of(fmt);
            adapters.push(Adapter {
                id: "same-profile",
                source: p,
                target: p,
                rules: WORKLOAD_SAME_RULES,
                round_trip: None,
                held_by: HELD,
            });
        }
        for &(mode, source, target) in crate::WORKLOAD_CONVERSIONS {
            if !source.available() || !target.available() {
                continue;
            }
            let Some(inverse) = crate::conversion_mode(target, source) else {
                continue;
            };
            let rules = if let Some(tabular_rules) = records::rules_for(source, target) {
                tabular_rules
            } else {
                match (source, target) {
                    (_, Profile::Json) => WORKLOAD_TO_JSON_RULES,
                    (Profile::Json, _) => JSON_TO_WORKLOAD_RULES,
                    (_, Profile::Yaml) => WORKLOAD_TO_YAML_RULES,
                    (Profile::Yaml, _) => YAML_TO_WORKLOAD_RULES,
                    #[cfg(feature = "toml")]
                    (_, Profile::Toml) => WORKLOAD_TO_TOML_RULES,
                    #[cfg(feature = "toml")]
                    (Profile::Toml, _) => TOML_TO_WORKLOAD_RULES,
                    _ => WORKLOAD_CROSS_RULES,
                }
            };
            let relation = crate::measure::laws::value_relation(source);
            let preformatted = if matches!(source, Profile::Yaml | Profile::Toml) {
                relation
            } else {
                "bytes"
            };
            let except = if spec_format_of(source).is_some() && spec_format_of(target).is_some() {
                "Target-omitted context fields or restart modes normalize to target defaults."
            } else if matches!(source, Profile::Json | Profile::Yaml | Profile::Toml) {
                "Fields omitted by the target deployment profile normalize to target defaults."
            } else if matches!(source, Profile::Csv | Profile::Jsonl) {
                "Hand-authored rows without a spec column expand to canonical 10-column service rows."
            } else {
                ""
            };
            adapters.push(Adapter {
                id: mode,
                source,
                target,
                rules,
                round_trip: Some(RoundTrip {
                    inverse,
                    preformatted,
                    otherwise: relation,
                    except,
                }),
                held_by: HELD,
            });
        }
        let leaked: &'static [Adapter] = Box::leak(adapters.into_boxed_slice());
        let refs: Vec<&'static Adapter> = leaked.iter().collect();
        Box::leak(refs.into_boxed_slice())
    })
}

#[cfg(all(test, feature = "toml"))]
mod tests {
    use super::*;
    use regen_core::NeverCancel;

    #[test]
    fn all_deployment_profiles_normalize_and_convert_bidirectionally() -> Result<()> {
        let limits = Limits::bounded();
        let compose_sample = br#"services:
  api:
    image: registry.example.org/critx/runner@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
    command:
      - "--mode"
      - "verify"
    working_dir: /srv/app
    environment:
      PUBLIC_PORT: "8080"
    ports:
      - "8080:8080"
    read_only: true
    restart: always
"#;
        let canonical_compose = serialize(Profile::Compose, compose_sample, &limits, &NeverCancel)?;
        assert_eq!(
            serialize(Profile::Compose, &canonical_compose, &limits, &NeverCancel)?,
            canonical_compose
        );

        // Exercise all 10 deployment profiles + JSON, YAML, TOML bidirectionally from Compose.
        let all_targets = [
            Profile::Compose,
            Profile::Quadlet,
            Profile::K8s,
            Profile::Pod,
            Profile::Nixos,
            Profile::Ansible,
            Profile::Terraform,
            Profile::Puppet,
            Profile::Chef,
            Profile::Salt,
            Profile::Json,
            Profile::Yaml,
            Profile::Toml,
        ];
        let mut artifacts = Vec::new();
        for &target in &all_targets {
            let out = if target == Profile::Compose {
                canonical_compose.clone()
            } else {
                let mode = crate::conversion_mode(Profile::Compose, target)
                    .expect("declared Compose -> target mode");
                convert(
                    mode,
                    Profile::Compose,
                    target,
                    &canonical_compose,
                    &Context::default(),
                    &limits,
                    &NeverCancel,
                )?
            };
            // Verify target normalization idempotence: N(out) == out.
            let norm = crate::serialize(target, &out, &limits, &NeverCancel, true)?;
            if spec_format_of(target).is_some() {
                assert_eq!(
                    crate::serialize(target, &norm, &limits, &NeverCancel, true)?,
                    norm,
                    "{target:?} normalization is idempotent"
                );
            }
            artifacts.push((target, out));
        }

        // Verify all 10 * 9 = 90 cross-deployment routes and 60 data routes succeed and round-trip!
        for &(src, ref src_bytes) in &artifacts {
            for &(dst, _) in &artifacts {
                if src == dst || (spec_format_of(src).is_none() && spec_format_of(dst).is_none()) {
                    continue;
                }
                let mode = crate::conversion_mode(src, dst)
                    .unwrap_or_else(|| panic!("missing mode {src:?} -> {dst:?}"));
                let converted = convert(
                    mode,
                    src,
                    dst,
                    src_bytes,
                    &Context::default(),
                    &limits,
                    &NeverCancel,
                )?;
                let back_mode = crate::conversion_mode(dst, src)
                    .unwrap_or_else(|| panic!("missing inverse {dst:?} -> {src:?}"));
                let restored = convert(
                    back_mode,
                    dst,
                    src,
                    &converted,
                    &Context::default(),
                    &limits,
                    &NeverCancel,
                )?;
                assert!(
                    crate::compare(
                        src,
                        src_bytes,
                        &restored,
                        &crate::measure::exact_policy(),
                        &limits,
                        &NeverCancel,
                    )?,
                    "round-trip value equality failed for {src:?} -> {dst:?} -> {src:?}"
                );
            }
        }

        // Multi-service Compose -> Pod fails closed with workload_pod_multi_service.
        let multi_compose = br#"services:
  api:
    image: registry.example.org/critx/api@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
  worker:
    image: registry.example.org/critx/worker@sha256:fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210
"#;
        let err = convert(
            "compose-to-pod-checked",
            Profile::Compose,
            Profile::Pod,
            multi_compose,
            &Context::default(),
            &limits,
            &NeverCancel,
        )
        .unwrap_err();
        assert_eq!(err.code, "workload_pod_multi_service");
        Ok(())
    }
}
