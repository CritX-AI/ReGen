// SPDX-License-Identifier: Apache-2.0
//! Byte-span element traceability (`regen.element-trace/1`) for any directed
//! deployment projection across all 10 `SpecFormat` profiles.

use super::{
    EnvSource, MountKind, ProbeAction, RestartPolicy, ServiceSpec, SpecFormat, WorkloadSpec,
    format_port_record, format_user_spec, healthcheck_cmd_words, parse_memory_to_mib, parse_spec,
};
use crate::measure::trace::{
    Element, Group, Layer, LayerArtifact, Link, Rule, Scope, Span, Step, StepTotals, Terminal,
    Totals, Trace,
};
use regen_core::{Error, Result, sha256};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn clip_str(text: &str, max: usize) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if out.len() + ch.len_utf8() > max {
            break;
        }
        out.push(ch);
    }
    if out.is_empty() { "-".to_owned() } else { out }
}

fn find_in_window(haystack: &str, window: (usize, usize), needle: &str) -> Option<Span> {
    if needle.is_empty() {
        return None;
    }
    let slice = haystack.get(window.0..window.1)?;
    let rel = slice.find(needle)?;
    let start = window.0 + rel;
    let end = start + needle.len();
    Some(Span {
        start: start as u64,
        end: end as u64,
    })
}

fn find_near_key(
    haystack: &str,
    window: (usize, usize),
    keys: &[&str],
    value_needle: &str,
) -> Option<Span> {
    let slice = haystack.get(window.0..window.1)?;
    for key in keys {
        if let Some(krel) = slice.find(key) {
            let search_from = window.0 + krel;
            let search_end = (search_from + 512).min(window.1);
            if !value_needle.is_empty()
                && let Some(span) =
                    find_in_window(haystack, (search_from, search_end), value_needle)
            {
                return Some(span);
            }
            return Some(Span {
                start: search_from as u64,
                end: (search_from + key.len()) as u64,
            });
        }
    }
    if !value_needle.is_empty() {
        find_in_window(haystack, window, value_needle)
    } else {
        None
    }
}

/// Locate approximate per-service byte windows inside a multi-service manifest.
pub(super) fn service_windows(
    format: SpecFormat,
    text: &str,
    services: &[ServiceSpec],
) -> Vec<(usize, usize)> {
    let len = text.len();
    if services.len() <= 1 {
        return vec![(0, len); services.len()];
    }
    let mut anchors: Vec<(usize, usize)> = Vec::new();
    for (idx, svc) in services.iter().enumerate() {
        let patterns: Vec<String> = match format {
            SpecFormat::Compose => vec![format!("\n  {}:", svc.id), format!("  {}:", svc.id)],
            SpecFormat::K8s => vec![format!("name: \"{}\"", svc.id), format!("name: {}", svc.id)],
            SpecFormat::Pod => vec![
                format!("\"name\":\"{}\"", svc.id),
                format!("\"name\": \"{}\"", svc.id),
            ],
            SpecFormat::Nixos => vec![format!("\"{}\":", svc.id)],
            SpecFormat::Quadlet => vec![
                format!("# --- unit: {}.container ---", svc.id),
                format!("ContainerName={}", svc.id),
                format!("Label=io.critx.workload={}", svc.id),
            ],
            SpecFormat::Ansible => {
                vec![format!("name: \"{}\"", svc.id), format!("name: {}", svc.id)]
            }
            SpecFormat::Terraform => vec![
                format!("resource \"docker_container\" \"{}\"", svc.id),
                format!("resource \"podman_container\" \"{}\"", svc.id),
                format!("name = \"{}\"", svc.id),
            ],
            SpecFormat::Puppet => vec![format!("'{}':", svc.id), format!("\"{}\":", svc.id)],
            SpecFormat::Chef => vec![
                format!("docker_container '{}'", svc.id),
                format!("podman_container '{}'", svc.id),
                format!("docker_container \"{}\"", svc.id),
            ],
            SpecFormat::Salt => vec![format!("\n{}:", svc.id), format!("{}:", svc.id)],
        };
        let pos = patterns
            .iter()
            .find_map(|pat| {
                text.find(pat)
                    .map(|p| if pat.starts_with('\n') { p + 1 } else { p })
            })
            .or_else(|| text.find(&svc.image))
            .unwrap_or(0);
        anchors.push((idx, pos));
    }
    let mut sorted = anchors.clone();
    sorted.sort_unstable_by_key(|&(_, pos)| pos);

    let mut windows = vec![(0, len); services.len()];
    for (order_pos, &(idx, start)) in sorted.iter().enumerate() {
        let end = sorted
            .get(order_pos + 1)
            .map_or(len, |&(_, next_start)| next_start.max(start));
        if let Some(slot) = windows.get_mut(idx) {
            *slot = if start < end { (start, end) } else { (0, len) };
        }
    }
    windows
}

struct FieldEntry {
    key: String,
    kind: &'static str,
    class: &'static str,
    label: String,
    text: String,
    span: Option<Span>,
    disposition_field: &'static str,
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: enumerates every canonical WorkloadSpec service field with exact UTF-8 byte-span matching"
)]
fn extract_service_fields(
    format: SpecFormat,
    text: &str,
    window: (usize, usize),
    svc: &ServiceSpec,
) -> Vec<FieldEntry> {
    let full = (0, text.len());
    let find_best = |keys: &[&str], needle: &str| {
        find_near_key(text, window, keys, needle)
            .or_else(|| find_near_key(text, full, keys, needle))
    };
    let mut fields = Vec::new();

    // 1. image
    fields.push(FieldEntry {
        key: format!("/services/{}/image", svc.id),
        kind: "image",
        class: "string",
        label: clip_str(&format!("{}.image", svc.id), 48),
        text: clip_str(&svc.image, 48),
        span: find_in_window(text, window, &svc.image)
            .or_else(|| find_in_window(text, full, &svc.image)),
        disposition_field: "image",
    });

    // 2. entrypoint
    if let Some(ep) = &svc.entrypoint {
        let joined = ep.join(" ");
        let first = ep.first().map_or("", String::as_str);
        let span = find_best(&["entrypoint", "Entrypoint=", "command"], first);
        fields.push(FieldEntry {
            key: format!("/services/{}/entrypoint", svc.id),
            kind: "entrypoint",
            class: "string",
            label: clip_str(&format!("{}.entrypoint", svc.id), 48),
            text: clip_str(&joined, 48),
            span,
            disposition_field: "entrypoint",
        });
    }

    // 3. args
    if !svc.args.is_empty() {
        let joined = svc.args.join(" ");
        let first = svc.args.first().map_or("", String::as_str);
        let span = find_best(&["command", "cmd", "Exec=", "args"], first);
        fields.push(FieldEntry {
            key: format!("/services/{}/args", svc.id),
            kind: "args",
            class: "string",
            label: clip_str(&format!("{}.args", svc.id), 48),
            text: clip_str(&joined, 48),
            span,
            disposition_field: "args",
        });
    }

    // 4. working_dir
    if let Some(wd) = &svc.working_dir {
        let span = find_best(&["working_dir", "workingDir", "WorkingDir=", "workdir"], wd);
        fields.push(FieldEntry {
            key: format!("/services/{}/working_dir", svc.id),
            kind: "working_dir",
            class: "string",
            label: clip_str(&format!("{}.working_dir", svc.id), 48),
            text: clip_str(wd, 48),
            span,
            disposition_field: "working_dir",
        });
    }

    // 5. user
    if let Some(u) = &svc.user {
        let formatted = format_user_spec(u).unwrap_or_else(|| "non-root".to_owned());
        let uid = u.user.as_deref().unwrap_or(&formatted);
        let span = find_best(&["user", "User=", "runAsUser", "username"], uid);
        fields.push(FieldEntry {
            key: format!("/services/{}/user", svc.id),
            kind: "user",
            class: "string",
            label: clip_str(&format!("{}.user", svc.id), 48),
            text: clip_str(&formatted, 48),
            span,
            disposition_field: "user",
        });
    }

    // 6. env/<KEY>
    for (k, v) in &svc.env {
        let val_text = match v {
            EnvSource::Literal { value } => value.clone(),
            EnvSource::ConfigHandle { name, key } => format!("config:{name}/{key}"),
            EnvSource::SecretHandle { name, key } => format!("secret:{name}/{key}"),
        };
        let search_needle = match v {
            EnvSource::Literal { value } => value.as_str(),
            EnvSource::ConfigHandle { name, .. } | EnvSource::SecretHandle { name, .. } => {
                name.as_str()
            }
        };
        let span = find_in_window(text, window, &format!("{k}={search_needle}"))
            .or_else(|| find_near_key(text, window, &[k.as_str()], search_needle))
            .or_else(|| find_near_key(text, full, &[k.as_str()], search_needle));
        fields.push(FieldEntry {
            key: format!("/services/{}/env/{k}", svc.id),
            kind: "env",
            class: "string",
            label: clip_str(&format!("{}.env.{k}", svc.id), 48),
            text: clip_str(&format!("{k}={val_text}"), 48),
            span,
            disposition_field: "environment",
        });
    }

    // 7. ports/<i>
    for (i, p) in svc.ports.iter().enumerate() {
        let short = format_port_record(p);
        let port_num = p
            .service_port
            .or(p.published)
            .unwrap_or(p.target)
            .to_string();
        let span = find_in_window(text, window, &short)
            .or_else(|| {
                find_best(
                    &[
                        "PublishPort=",
                        "ExposeHostPort=",
                        "expose",
                        "ports",
                        "port_bindings",
                        "port",
                        "containerPort",
                    ],
                    &port_num,
                )
            })
            .or_else(|| find_in_window(text, full, &port_num));
        fields.push(FieldEntry {
            key: format!("/services/{}/ports/{i}", svc.id),
            kind: "port",
            class: "string",
            label: clip_str(&format!("{}.ports[{i}]", svc.id), 48),
            text: clip_str(&short, 48),
            span,
            disposition_field: "ports",
        });
    }

    // 8. mounts/<i>
    for (i, m) in svc.mounts.iter().enumerate() {
        let desc = match (&m.kind, &m.source) {
            (MountKind::Tmpfs, _) => format!("tmpfs:{}", m.target),
            (_, Some(src)) => {
                let ro = if m.read_only { ":ro" } else { "" };
                format!("{src}:{}{ro}", m.target)
            }
            (_, None) => m.target.clone(),
        };
        let span = find_in_window(text, window, &desc)
            .or_else(|| find_in_window(text, window, &m.target))
            .or_else(|| find_in_window(text, full, &m.target));
        fields.push(FieldEntry {
            key: format!("/services/{}/mounts/{i}", svc.id),
            kind: "mount",
            class: "string",
            label: clip_str(&format!("{}.mounts[{i}]", svc.id), 48),
            text: clip_str(&desc, 48),
            span,
            disposition_field: "mounts",
        });
    }

    // 9. healthcheck
    if let Some(hc) = &svc.healthcheck {
        let summary = match &hc.action {
            ProbeAction::Exec { command } => command.join(" "),
            ProbeAction::HttpGet { path, port, scheme } => {
                format!("{}://127.0.0.1:{port}{path}", scheme.to_ascii_lowercase())
            }
            ProbeAction::TcpSocket { port } => format!("tcp:{port}"),
        };
        let words = healthcheck_cmd_words(hc);
        let needle = words.first().map_or("", String::as_str);
        let span = find_best(
            &[
                "HealthCmd=",
                "healthcheck",
                "readinessProbe",
                "--health-cmd",
            ],
            needle,
        );
        fields.push(FieldEntry {
            key: format!("/services/{}/healthcheck", svc.id),
            kind: "healthcheck",
            class: "string",
            label: clip_str(&format!("{}.healthcheck", svc.id), 48),
            text: clip_str(&summary, 48),
            span,
            disposition_field: "healthcheck",
        });
    }

    // 10. read_only_rootfs
    if svc.read_only_rootfs {
        let span = find_best(
            &[
                "ReadOnly=true",
                "read_only",
                "readOnlyRootFilesystem",
                "--read-only",
            ],
            "",
        );
        fields.push(FieldEntry {
            key: format!("/services/{}/read_only_rootfs", svc.id),
            kind: "hardening",
            class: "boolean",
            label: clip_str(&format!("{}.read_only_rootfs", svc.id), 48),
            text: "true".to_owned(),
            span,
            disposition_field: "hardening",
        });
    }

    // 11. no_new_privileges
    if svc.no_new_privileges {
        let span = find_best(
            &[
                "NoNewPrivileges=true",
                "no_new_privileges",
                "no-new-privileges",
                "allowPrivilegeEscalation",
            ],
            "",
        );
        fields.push(FieldEntry {
            key: format!("/services/{}/no_new_privileges", svc.id),
            kind: "hardening",
            class: "boolean",
            label: clip_str(&format!("{}.no_new_privileges", svc.id), 48),
            text: "true".to_owned(),
            span,
            disposition_field: "hardening",
        });
    }

    // 12. cap_drop
    if !svc.cap_drop.is_empty() {
        let joined = svc.cap_drop.join(",");
        let first = svc.cap_drop.first().map_or("", String::as_str);
        let span = find_best(
            &["DropCapability=", "cap_drop", "capabilities", "--cap-drop"],
            first,
        );
        fields.push(FieldEntry {
            key: format!("/services/{}/cap_drop", svc.id),
            kind: "hardening",
            class: "string",
            label: clip_str(&format!("{}.cap_drop", svc.id), 48),
            text: clip_str(&joined, 48),
            span,
            disposition_field: "hardening",
        });
    }

    // 13. limits
    if svc.limits.cpus.is_some() || svc.limits.memory.is_some() {
        let mut parts = Vec::new();
        if let Some(c) = &svc.limits.cpus {
            parts.push(format!("cpu={c}"));
        }
        if let Some(m) = &svc.limits.memory {
            parts.push(format!("memory={m}"));
        }
        let needle = svc
            .limits
            .memory
            .as_deref()
            .and_then(|m| {
                if format == SpecFormat::Terraform {
                    parse_memory_to_mib(m).map(|n| n.to_string())
                } else {
                    Some(m.to_owned())
                }
            })
            .or_else(|| svc.limits.cpus.clone())
            .unwrap_or_default();
        let span = find_best(
            &["memory", "mem_limit", "--memory", "cpus", "limits"],
            &needle,
        );
        fields.push(FieldEntry {
            key: format!("/services/{}/limits", svc.id),
            kind: "limits",
            class: "string",
            label: clip_str(&format!("{}.limits", svc.id), 48),
            text: clip_str(&parts.join(" "), 48),
            span,
            disposition_field: "resources.limits",
        });
    }

    // 14. restart
    if svc.restart != RestartPolicy::No {
        let val = svc.restart.as_compose();
        let needle = match format {
            SpecFormat::K8s | SpecFormat::Pod => svc.restart.as_k8s_pod(),
            SpecFormat::Quadlet | SpecFormat::Nixos => svc.restart.as_systemd(),
            _ => val,
        };
        let span = find_best(
            &[
                "Restart=",
                "restart_policy",
                "restartPolicy",
                "restart",
                "autoStart",
            ],
            needle,
        );
        fields.push(FieldEntry {
            key: format!("/services/{}/restart", svc.id),
            kind: "restart",
            class: "string",
            label: clip_str(&format!("{}.restart", svc.id), 48),
            text: val.to_owned(),
            span,
            disposition_field: "restart",
        });
    }

    // 15. depends_on
    if !svc.depends_on.is_empty() {
        let joined = svc
            .depends_on
            .iter()
            .map(|d| format!("{}:{}", d.service, d.condition.as_str()))
            .collect::<Vec<_>>()
            .join(",");
        let first_dep = svc.depends_on.first().map_or("", |d| d.service.as_str());
        let span = find_best(
            &[
                "depends_on",
                "dependsOn",
                "After=",
                "Requires=",
                "Wants=",
                "require",
                "subscribes",
                "io.critx.depends-on",
            ],
            first_dep,
        );
        fields.push(FieldEntry {
            key: format!("/services/{}/depends_on", svc.id),
            kind: "dependency",
            class: "string",
            label: clip_str(&format!("{}.depends_on", svc.id), 48),
            text: clip_str(&joined, 48),
            span,
            disposition_field: "depends_on",
        });
    }

    // 16. replicas
    if svc.replicas > 1 {
        let rep = svc.replicas.to_string();
        let span = find_best(&["replicas"], &rep);
        fields.push(FieldEntry {
            key: format!("/services/{}/replicas", svc.id),
            kind: "scaling",
            class: "number",
            label: clip_str(&format!("{}.replicas", svc.id), 48),
            text: rep,
            span,
            disposition_field: "replicas",
        });
    }

    // 17. update
    if let Some(up) = &svc.update {
        let desc = format!("surge={} unavailable={}", up.max_surge, up.max_unavailable);
        let span = find_best(
            &["update_config", "rollingUpdate", "max_surge", "maxSurge"],
            "",
        );
        fields.push(FieldEntry {
            key: format!("/services/{}/update", svc.id),
            kind: "rollout",
            class: "string",
            label: clip_str(&format!("{}.update", svc.id), 48),
            text: clip_str(&desc, 48),
            span,
            disposition_field: "update",
        });
    }

    fields
}

fn build_layer(
    id: &str,
    label: &str,
    role: &str,
    rank: u64,
    format: SpecFormat,
    bytes: &[u8],
    spec: &WorkloadSpec,
) -> Result<(Layer, BTreeMap<String, (u64, &'static str, String)>)> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_err| Error::invalid("trace_utf8", "Workload artifact must be UTF-8"))?;
    let windows = service_windows(format, text, &spec.services);
    let mut groups = Vec::with_capacity(spec.services.len());
    let mut elements = Vec::new();
    let mut by_key = BTreeMap::new();

    for (svc_idx, svc) in spec.services.iter().enumerate() {
        let window = windows.get(svc_idx).copied().unwrap_or((0, text.len()));
        let fields = extract_service_fields(format, text, window, svc);
        let count = fields.len() as u64;
        groups.push(Group {
            label: clip_str(&svc.id, 48),
            parent: None,
            address: Some(format!("/services/{}", svc.id)),
            kind: Some("service".to_owned()),
            element: None,
            elements: count,
            listed: count,
            bytes: Some((window.1.saturating_sub(window.0)) as u64),
        });
        for field in fields {
            let elem_idx = elements.len() as u64;
            by_key.insert(
                field.key.clone(),
                (elem_idx, field.disposition_field, field.text.clone()),
            );
            elements.push(Element {
                address: field.key,
                role: "value".to_owned(),
                kind: field.kind.to_owned(),
                class: Some(field.class.to_owned()),
                label: field.label,
                text: Some(field.text),
                group: Some(svc_idx as u64),
                span: field.span,
            });
        }
    }

    let total = elements.len() as u64;
    let layer = Layer {
        id: id.to_owned(),
        label: clip_str(label, 80),
        role: role.to_owned(),
        rank,
        lane: 0,
        artifact: LayerArtifact {
            id: id.to_owned(),
            media_type: format.media_type().to_owned(),
            profile: Some(format!("workload.{}", format.as_str())),
            bytes: bytes.len() as u64,
            sha256: sha256(bytes),
        },
        universe: "typed_values".to_owned(),
        unit: "workload fields".to_owned(),
        totals: Totals {
            elements: total,
            listed: total,
        },
        groups,
        elements,
    };
    Ok((layer, by_key))
}

/// Build a schema-valid `regen.element-trace/1` record with exact UTF-8 byte spans
/// linking every declared service field from `source` bytes to `target` candidate bytes.
///
/// # Errors
/// Refuses unparseable source or candidate bytes or invalid trace limits.
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: assembles complete two-layer element trace with rule dispositions and byte spans"
)]
pub fn trace_spec_projection(
    source: SpecFormat,
    target: SpecFormat,
    source_bytes: &[u8],
    candidate_bytes: &[u8],
    receipt: &Value,
) -> Result<Trace> {
    let source_spec = parse_spec(source, source_bytes)?;
    let target_spec = parse_spec(target, candidate_bytes)?;

    let source_id = format!("source-{}", source.as_str());
    let target_id = format!("target-{}", target.as_str());
    let (source_layer, source_map) = build_layer(
        &source_id,
        &format!("Source ({})", source.as_str()),
        "source",
        0,
        source,
        source_bytes,
        &source_spec,
    )?;
    let (target_layer, target_map) = build_layer(
        &target_id,
        &format!("Candidate ({})", target.as_str()),
        "target",
        1,
        target,
        candidate_bytes,
        &target_spec,
    )?;

    // Determine which fields were reconstructed according to the projection receipt.
    let mut reconstructed_fields: BTreeSet<(String, String)> = BTreeSet::new();
    if let Some(arr) = receipt
        .pointer("/dispositions/reconstructed")
        .and_then(Value::as_array)
    {
        for entry in arr {
            if let (Some(svc), Some(field)) = (
                entry.get("service").and_then(Value::as_str),
                entry.get("field").and_then(Value::as_str),
            ) {
                reconstructed_fields.insert((svc.to_owned(), field.to_owned()));
            }
        }
    }

    let mut links = Vec::new();
    let mut ends = Vec::new();
    let mut matched_targets = BTreeSet::new();
    let mut preserved_count = 0u64;
    let mut reconstructed_count = 0u64;
    let mut omitted_count = 0u64;

    for (key, &(src_idx, disp_field, ref src_text)) in &source_map {
        let svc_name = key
            .strip_prefix("/services/")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or("");
        if let Some(&(tgt_idx, _, ref tgt_text)) = target_map.get(key) {
            matched_targets.insert(tgt_idx);
            let is_reconstructed =
                reconstructed_fields.contains(&(svc_name.to_owned(), disp_field.to_owned()));
            let rule_idx = if is_reconstructed {
                reconstructed_count += 1;
                1u64
            } else {
                preserved_count += 1;
                0u64
            };
            let mut same = vec!["address".to_owned(), "class".to_owned()];
            if src_text == tgt_text {
                same.push("value".to_owned());
            }
            links.push(Link {
                source: None,
                from: src_idx,
                to: tgt_idx,
                rule: rule_idx,
                same,
            });
        } else {
            omitted_count += 1;
            ends.push(Terminal {
                source: None,
                element: Some(src_idx),
                group: None,
                units: None,
                state: "omitted".to_owned(),
                rule: Some(2),
                count: 1,
                bytes: None,
                reason: Some(format!(
                    "field not representable in {} target profile",
                    target.as_str()
                )),
                policy: None,
                code: Some("target_loss".to_owned()),
            });
        }
    }

    let mut starts = Vec::new();
    for &(tgt_idx, _, _) in target_map.values() {
        if !matched_targets.contains(&tgt_idx) {
            starts.push(Terminal {
                source: None,
                element: Some(tgt_idx),
                group: None,
                units: None,
                state: "generated".to_owned(),
                rule: None,
                count: 1,
                bytes: None,
                reason: Some(format!(
                    "target default emitted by {} canonical writer",
                    target.as_str()
                )),
                policy: None,
                code: None,
            });
        }
    }

    let rules = vec![
        Rule {
            label: "Preserve field".to_owned(),
            effect: "mapped".to_owned(),
            basis: "table".to_owned(),
            source_kind: Some(source.as_str().to_owned()),
            target_kind: Some(target.as_str().to_owned()),
            when: "preserved".to_owned(),
            code: None,
            general: None,
            site: None,
            detail: Some("Normalized workload field carried with matching semantics".to_owned()),
            count: preserved_count,
        },
        Rule {
            label: "Reconstruct field".to_owned(),
            effect: "mapped".to_owned(),
            basis: "table".to_owned(),
            source_kind: Some(source.as_str().to_owned()),
            target_kind: Some(target.as_str().to_owned()),
            when: "reconstructed".to_owned(),
            code: None,
            general: None,
            site: None,
            detail: Some("Field reshaped to match target orchestrator or CM schema".to_owned()),
            count: reconstructed_count,
        },
        Rule {
            label: "Omit target-unsupported field".to_owned(),
            effect: "excluded".to_owned(),
            basis: "table".to_owned(),
            source_kind: Some(source.as_str().to_owned()),
            target_kind: None,
            when: "allow_loss".to_owned(),
            code: Some("target_loss".to_owned()),
            general: None,
            site: None,
            detail: Some("Source field omitted under explicit --allow-loss review".to_owned()),
            count: omitted_count,
        },
    ];

    let carried = links.len() as u64;
    let ended = ends.len() as u64;
    let started = starts.len() as u64;
    let step = Step {
        id: format!("project-{}-to-{}", source.as_str(), target.as_str()),
        label: "Project".to_owned(),
        disposition: "completed".to_owned(),
        sources: vec![source_id],
        target: Some(target_id),
        adapter: format!("workload.{}.to.{}", source.as_str(), target.as_str()),
        scope: Scope {
            universe: "typed_values".to_owned(),
            measured: source_layer.totals.elements,
            outside: 0,
            reason: None,
        },
        rules,
        links,
        bundles: None,
        ends,
        starts,
        totals: StepTotals {
            links: carried,
            carried,
            ended,
            started,
        },
        evidence: Vec::new(),
    };

    let title = format!(
        "Workload projection: {} to {}",
        source.as_str(),
        target.as_str()
    );
    let summary = format!(
        "Byte-span trace of {} service fields projected offline from {} to {} ({} carried, {} omitted).",
        source_layer.totals.elements,
        source.as_str(),
        target.as_str(),
        carried,
        ended
    );
    Trace::assemble(
        &title,
        &summary,
        None,
        vec![source_layer, target_layer],
        vec![step],
    )
}
