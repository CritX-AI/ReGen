// SPDX-License-Identifier: Apache-2.0
//! Byte-span element traceability (`regen.element-trace/1`) for any directed
//! deployment projection across all 10 `SpecFormat` profiles.

use super::{
    EnvSource, MountKind, ProbeAction, RestartPolicy, ServiceSpec, SpecFormat, WorkloadSpec,
    format_port_record, format_port_short, format_user_spec, healthcheck_cmd_words,
    parse_memory_to_mib, parse_with_locations,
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

mod locations;
pub(super) use locations::{Fields, Locations};

impl Fields {
    /// Match only complete native tokens in the selected attribute. A repeated
    /// value without a unique owner carries no byte-location claim.
    fn select(
        &self,
        text: &str,
        keys: &[&str],
        select: impl Fn(&str) -> Option<(usize, usize)>,
    ) -> Option<Span> {
        let mut spans = keys
            .iter()
            .filter_map(|key| self.0.get(*key))
            .flatten()
            .filter_map(|range| {
                let raw = text.get(range.clone())?;
                let unquoted = ['"', '\'']
                    .into_iter()
                    .find_map(|q| raw.strip_prefix(q)?.strip_suffix(q));
                let (offset, len) = select(unquoted.unwrap_or(raw))?;
                let start = range
                    .start
                    .checked_add(usize::from(unquoted.is_some()))?
                    .checked_add(offset)?;
                let end = start.checked_add(len)?;
                (len > 0 && end <= range.end && text.get(start..end).is_some()).then_some(Span {
                    start: start as u64,
                    end: end as u64,
                })
            });
        let first = spans.next()?;
        spans.next().is_none().then_some(first)
    }

    fn exact(&self, text: &str, keys: &[&str], needle: &str) -> Option<Span> {
        self.select(text, keys, |token| {
            (token == needle).then_some((0, token.len()))
        })
    }

    fn word(&self, text: &str, keys: &[&str], first: &str) -> Option<Span> {
        self.select(text, keys, |token| {
            let suffix = token.strip_prefix(first)?;
            (suffix.is_empty() || suffix.starts_with(' ')).then_some((0, first.len()))
        })
    }

    fn mount(&self, text: &str, target: &str) -> Option<Span> {
        self.select(
            text,
            &[
                "volumes",
                "volume",
                "binds",
                "Volume",
                "Tmpfs",
                "tmpfs",
                "volumes.container_path",
                "volumes.target",
                "mounts.target",
                "volumeMounts.mountPath",
            ],
            |token| {
                let offset = if let Some((source, _)) = token.split_once(':') {
                    source.len() + 1
                } else {
                    0
                };
                let path = token.get(offset..)?.split(':').next()?;
                (path == target).then_some((offset, path.len()))
            },
        )
        .or_else(|| {
            self.select(text, &["extraOptions"], |token| {
                let path = token.strip_prefix("--tmpfs=")?.split(':').next()?;
                (path == target).then_some(("--tmpfs=".len(), path.len()))
            })
        })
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

// Equality is on the parsed field, including list boundaries, handle types,
// probe timing, port scope and options omitted from the display text.
#[derive(PartialEq)]
enum FieldValue<'a> {
    String(&'a str),
    Words(&'a [String]),
    User(&'a super::UserSpec),
    Env(&'a EnvSource),
    Port(&'a super::PortMapping),
    Mount(&'a super::MountSpec),
    Health(&'a super::Healthcheck),
    Flag(bool),
    Limits(&'a super::ResourceLimits),
    Restart(RestartPolicy),
    Dependencies(&'a [super::DependencySpec]),
    Replicas(u32),
    Update(&'a super::UpdatePolicy),
}

type FieldMap<'a> = BTreeMap<String, (u64, &'static str, FieldValue<'a>)>;

struct FieldEntry<'a> {
    value: FieldValue<'a>,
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
fn extract_service_fields<'a>(
    format: SpecFormat,
    text: &str,
    native: &Fields,
    svc: &'a ServiceSpec,
) -> Vec<FieldEntry<'a>> {
    let exact = |keys: &[&str], value: &str| native.exact(text, keys, value);
    let mut fields = Vec::new();

    // 1. image
    fields.push(FieldEntry {
        value: FieldValue::String(&svc.image),
        key: format!("/services/{}/image", svc.id),
        kind: "image",
        class: "string",
        label: clip_str(&format!("{}.image", svc.id), 48),
        text: clip_str(&svc.image, 48),
        span: exact(&["image", "Image"], &svc.image),
        disposition_field: "image",
    });

    // 2. entrypoint
    if let Some(ep) = &svc.entrypoint {
        let joined = ep.join(" ");
        let first = ep.first().map_or("", String::as_str);
        let span = native.word(text, &["entrypoint", "Entrypoint"], first);
        fields.push(FieldEntry {
            value: FieldValue::Words(ep),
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
        let span = native.word(text, &["command", "cmd", "Exec", "args"], first);
        fields.push(FieldEntry {
            value: FieldValue::Words(&svc.args),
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
        let span = exact(&["working_dir", "workingDir", "WorkingDir", "workdir"], wd);
        fields.push(FieldEntry {
            value: FieldValue::String(wd),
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
        let span = exact(&["user", "username"], &formatted)
            .or_else(|| exact(&["User", "runAsUser", "security_context.run_as_user"], uid));
        fields.push(FieldEntry {
            value: FieldValue::User(u),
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
        let span = exact(&[&format!("env.{k}")], search_needle)
            .or_else(|| {
                exact(
                    &["env", "environment", "Environment"],
                    &format!("{k}={search_needle}"),
                )
            })
            .or_else(|| exact(&["env.name"], k));
        fields.push(FieldEntry {
            value: FieldValue::Env(v),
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
        let wire = format_port_short(p);
        let span = native
            .select(
                text,
                &[
                    "ports",
                    "port",
                    "port_bindings",
                    "published_ports",
                    "PublishPort",
                    "ExposeHostPort",
                    "expose",
                ],
                |token| {
                    (token.eq_ignore_ascii_case(&wire) || wire.strip_suffix("/tcp") == Some(token))
                        .then_some((0, token.len()))
                },
            )
            .or_else(|| {
                // A target alone cannot distinguish multiple published ports.
                if svc
                    .ports
                    .iter()
                    .filter(|other| other.target == p.target)
                    .count()
                    != 1
                {
                    return None;
                }
                exact(
                    &[
                        "ports.containerPort",
                        "ports.target",
                        "ports.internal",
                        "port.container_port",
                    ],
                    &p.target.to_string(),
                )
            });
        fields.push(FieldEntry {
            value: FieldValue::Port(p),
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
        let span = native.mount(text, &m.target);
        fields.push(FieldEntry {
            value: FieldValue::Mount(m),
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
        let span = native
            .word(
                text,
                &[
                    "HealthCmd",
                    "healthcheck",
                    "healthcheck.test",
                    "readinessProbe",
                ],
                needle,
            )
            .or_else(|| {
                native.word(
                    text,
                    &["extraOptions", "extra_parameters"],
                    &format!("--health-cmd={needle}"),
                )
            })
            .or_else(|| match &hc.action {
                ProbeAction::HttpGet { path, .. } => exact(&["readinessProbe"], path),
                ProbeAction::TcpSocket { port } => exact(&["readinessProbe"], &port.to_string()),
                ProbeAction::Exec { .. } => None,
            });
        fields.push(FieldEntry {
            value: FieldValue::Health(hc),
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
        let span = exact(
            &[
                "ReadOnly",
                "read_only",
                "readOnlyRootFilesystem",
                "security_context.read_only_root_filesystem",
            ],
            "true",
        )
        .or_else(|| exact(&["extraOptions", "extra_parameters"], "--read-only"));
        fields.push(FieldEntry {
            value: FieldValue::Flag(svc.read_only_rootfs),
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
        let span = exact(&["NoNewPrivileges", "no_new_privileges"], "true")
            .or_else(|| {
                exact(
                    &[
                        "allowPrivilegeEscalation",
                        "security_context.allow_privilege_escalation",
                    ],
                    "false",
                )
            })
            .or_else(|| {
                native.select(
                    text,
                    &[
                        "security_opt",
                        "security_opts",
                        "extraOptions",
                        "extra_parameters",
                    ],
                    |token| {
                        matches!(
                            token,
                            "no-new-privileges"
                                | "no-new-privileges:true"
                                | "--security-opt=no-new-privileges"
                        )
                        .then_some((0, token.len()))
                    },
                )
            });
        fields.push(FieldEntry {
            value: FieldValue::Flag(svc.no_new_privileges),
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
        let span = exact(
            &[
                "DropCapability",
                "cap_drop",
                "capabilities",
                "capabilities.drop",
            ],
            first,
        )
        .or_else(|| {
            exact(
                &["extraOptions", "extra_parameters"],
                &format!("--cap-drop={first}"),
            )
        });
        fields.push(FieldEntry {
            value: FieldValue::Words(&svc.cap_drop),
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
        let (keys, option): (&[&str], _) = if svc.limits.memory.is_some() {
            (&["memory", "mem_limit", "memory_limit"], "--memory")
        } else {
            (&["cpu", "cpus"], "--cpus")
        };
        let flag = format!("{option}={needle}");
        let span = exact(keys, &needle)
            .or_else(|| exact(&["extraOptions", "extra_parameters"], &flag))
            .or_else(|| {
                native.select(text, &["PodmanArgs"], |token| {
                    let mut matches = token.match_indices(&flag).filter(|&(offset, _)| {
                        token
                            .get(..offset)
                            .is_some_and(|s| s.is_empty() || s.ends_with(char::is_whitespace))
                            && token
                                .get(offset + flag.len()..)
                                .is_some_and(|s| s.is_empty() || s.starts_with(char::is_whitespace))
                    });
                    let (offset, _) = matches.next()?;
                    matches.next().is_none().then_some((offset, flag.len()))
                })
            });
        fields.push(FieldEntry {
            value: FieldValue::Limits(&svc.limits),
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
        let span = exact(
            &["Restart", "restart_policy", "restartPolicy", "restart"],
            needle,
        );
        fields.push(FieldEntry {
            value: FieldValue::Restart(svc.restart),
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
        let span = exact(
            &[
                "depends_on",
                "dependsOn",
                "require",
                "subscribes",
                "io.critx.depends-on",
            ],
            first_dep,
        )
        .or_else(|| {
            native.word(
                text,
                &["After", "Requires", "Wants"],
                &format!("{first_dep}.service"),
            )
        });
        fields.push(FieldEntry {
            value: FieldValue::Dependencies(&svc.depends_on),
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
        let span = exact(&["replicas"], &rep);
        fields.push(FieldEntry {
            value: FieldValue::Replicas(svc.replicas),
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
        let span = exact(
            &["update_config", "rollingUpdate"],
            &up.max_surge.to_string(),
        );
        fields.push(FieldEntry {
            value: FieldValue::Update(up),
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

fn build_layer<'a>(
    id: &str,
    label: &str,
    role: &str,
    rank: u64,
    format: SpecFormat,
    bytes: &[u8],
    parsed: &'a (WorkloadSpec, Locations),
) -> Result<(Layer, FieldMap<'a>)> {
    let (spec, locations) = parsed;
    let text = std::str::from_utf8(bytes)
        .map_err(|_err| Error::invalid("trace_utf8", "Workload artifact must be UTF-8"))?;
    let windows = service_windows(format, text, &spec.services);
    let mut groups = Vec::with_capacity(spec.services.len());
    let mut elements = Vec::new();
    let mut by_key = BTreeMap::new();

    for (svc_idx, svc) in spec.services.iter().enumerate() {
        let window = windows.get(svc_idx).copied().unwrap_or((0, text.len()));
        let absent = Fields::default();
        let fields =
            extract_service_fields(format, text, locations.get(&svc.id).unwrap_or(&absent), svc);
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
                (elem_idx, field.disposition_field, field.value),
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

/// Link typed service fields in a `regen.element-trace/1` record. An element
/// has a UTF-8 byte span only when the native field has a unique match.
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
    let parse = |format, bytes: &[u8]| -> Result<_> {
        let mut locations = Locations::new();
        let spec = parse_with_locations(format, bytes, Some(&mut locations))?;
        let text = std::str::from_utf8(bytes)
            .map_err(|_err| Error::invalid("trace_utf8", "Workload artifact must be UTF-8"))?;
        locations::collect(format, text, &mut locations);
        Ok((spec, locations))
    };
    let source_spec = parse(source, source_bytes)?;
    let target_spec = parse(target, candidate_bytes)?;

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

    for (key, &(src_idx, disp_field, ref src_value)) in &source_map {
        let svc_name = key
            .strip_prefix("/services/")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or("");
        if let Some(&(tgt_idx, _, ref tgt_value)) = target_map.get(key) {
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
            if src_value == tgt_value {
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
