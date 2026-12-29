// SPDX-License-Identifier: Apache-2.0
//! Execute and trace the ReGen 2.2 & CritX CERT verification cell review entirely offline.
use super::*;
use regen_core::requirement_set::Requirement;
use regen_formats::{
    measure::record::{Artifact, MeasuredOver, Metric, Part, RuleRow},
    rollout,
    workload_spec::{self, ProjectOptions, SpecFormat},
};
use regen_render::template;

pub(super) const INPUTS: [&str; 6] = [
    requirements::INPUT,
    "examples/documentation/showcase/legacy-cell.ansible.yaml",
    "examples/documentation/showcase/compose.yaml",
    "examples/documentation/showcase/gate-policy.toml",
    "examples/documentation/showcase/deployment-report.html",
    "examples/documentation/showcase/render-policy.json",
];

const TRACE_TITLE: &str = "ReGen 2.2 & CritX CERT verification cell";
const TRACE_SUMMARY: &str = "Step 1 audits legacy Ansible and refuses the unpinned cert-gate:latest image with zero output bytes. Step 2 projects the SHA-256-pinned Compose stack and six requirements to Kubernetes, Podman Quadlet, CSV, redacted TOML, CritX CERT policy and inventory, and a traced HTML report.";

fn bad(message: impl Into<String>) -> Error {
    Error::invalid("docs_showcase", message)
}

fn elem_index(layer: &trace::Layer, role: &str, address: &str) -> Result<u64> {
    layer
        .elements
        .iter()
        .position(|element| element.role == role && element.address == address)
        .and_then(|index| u64::try_from(index).ok())
        .ok_or_else(|| {
            bad(format!(
                "missing {role} element {address} in layer {}",
                layer.id
            ))
        })
}

fn scalar_indices(layer: &trace::Layer) -> Vec<u64> {
    layer
        .elements
        .iter()
        .enumerate()
        .filter(|(_, element)| {
            element.role == "value"
                && matches!(
                    element.class.as_deref(),
                    Some("string" | "number" | "boolean" | "null" | "datetime")
                )
        })
        .filter_map(|(index, _)| u64::try_from(index).ok())
        .collect()
}

/// Extract exact cell byte spans for REQ-REL-1 through REQ-REL-6 from `requirements.md`.
fn requirements_layer(source: &[u8], rows: &[Requirement; 6]) -> Result<trace::Layer> {
    let text = std::str::from_utf8(source)
        .map_err(|error| bad(format!("requirements.md is not UTF-8: {error}")))?;
    let mut groups = Vec::with_capacity(rows.len());
    let mut elements = Vec::with_capacity(rows.len() * 6);
    for (row_index, row) in rows.iter().enumerate() {
        let prefix = format!("| {} |", row.id);
        let row_offset = text
            .find(&prefix)
            .ok_or_else(|| bad(format!("cannot locate Markdown table row for {}", row.id)))?;
        let line_len = text
            .get(row_offset..)
            .and_then(|tail| tail.find('\n'))
            .unwrap_or(text.len().saturating_sub(row_offset));
        let line = text
            .get(row_offset..row_offset + line_len)
            .ok_or_else(|| bad(format!("table row slice out of bounds for {}", row.id)))?;
        let mut cell_spans = Vec::with_capacity(6);
        let mut cursor = 0usize;
        for part in line.split('|').skip(1).take(6) {
            let rel = line
                .get(cursor..)
                .and_then(|tail| tail.find('|'))
                .ok_or_else(|| bad(format!("incomplete Markdown table row for {}", row.id)))?;
            let cell_start = cursor + rel + 1;
            let cell_end = cell_start + part.len();
            let trimmed_start = part.len() - part.trim_start().len();
            let trimmed_end = part.trim_end().len();
            let raw_start = row_offset + cell_start + trimmed_start;
            let raw_end = row_offset + cell_start + trimmed_end;
            let span = if raw_end >= raw_start + 2
                && source.get(raw_start) == Some(&b'`')
                && source.get(raw_end - 1) == Some(&b'`')
            {
                trace::Span {
                    start: (raw_start + 1) as u64,
                    end: (raw_end - 1) as u64,
                }
            } else {
                trace::Span {
                    start: raw_start as u64,
                    end: raw_end as u64,
                }
            };
            cell_spans.push(span);
            cursor = cell_end;
        }
        let [s_id, s_shall, s_acc, s_str, s_dom, s_tgt]: [trace::Span; 6] =
            cell_spans
                .try_into()
                .map_err(|_cells| bad(format!("expected 6 table cells for {}", row.id)))?;
        let strength = format!("{:?}", row.strength);
        let domain = row.domain.clone().unwrap_or_default();
        let targets = row
            .targets
            .as_ref()
            .map(|items| items.join(", "))
            .unwrap_or_default();
        groups.push(trace::Group {
            label: row.id.clone(),
            parent: None,
            address: Some(format!("/{}", row.id)),
            kind: Some("requirement".to_owned()),
            element: None,
            elements: 6,
            listed: 6,
            bytes: Some(line_len as u64),
        });
        let group = Some(row_index as u64);
        for (field, kind, class, value, span) in [
            ("id", "identifier", "name", row.id.as_str(), s_id),
            ("shall", "statement", "string", row.shall.as_str(), s_shall),
            (
                "acceptance",
                "acceptance literal",
                "string",
                row.acceptance.as_str(),
                s_acc,
            ),
            ("strength", "metadata", "string", strength.as_str(), s_str),
            ("domain", "metadata", "string", domain.as_str(), s_dom),
            ("targets", "metadata", "string", targets.as_str(), s_tgt),
        ] {
            elements.push(trace::Element {
                address: format!("/{}/{field}", row.id),
                role: "value".to_owned(),
                kind: kind.to_owned(),
                class: Some(class.to_owned()),
                label: clip(&format!("{}.{field}", row.id), 48),
                text: Some(clip(value, 48)),
                group,
                span: Some(span),
            });
        }
    }
    Ok(trace::Layer {
        id: "requirements".to_owned(),
        label: "Requirements".to_owned(),
        role: "source".to_owned(),
        rank: 0,
        lane: 2,
        artifact: trace::LayerArtifact {
            id: "requirements".to_owned(),
            media_type: "text/markdown".to_owned(),
            profile: Some(Profile::CommonMark.id().to_owned()),
            bytes: source.len() as u64,
            sha256: sha256(source),
        },
        universe: "typed_values".to_owned(),
        unit: "requirement cells".to_owned(),
        totals: trace::Totals {
            elements: elements.len() as u64,
            listed: elements.len() as u64,
        },
        groups,
        elements,
    })
}

fn rule_rows_from_step(step: &trace::Step, universe: &str) -> Vec<RuleRow> {
    step.rules
        .iter()
        .enumerate()
        .map(|(index, rule)| RuleRow {
            index: index as u64,
            universe: universe.to_owned(),
            source: rule.source_kind.clone(),
            when: clip(&rule.when, 32),
            effect: rule.effect.clone(),
            target: rule.target_kind.clone(),
            code: rule.code.clone(),
            label: clip(&rule.label, 48),
            fired: rule.count,
            inputs: None,
        })
        .collect()
}

fn artifact_ref(
    id: &str,
    label: &str,
    role: &str,
    profile: Option<&str>,
    media_type: &str,
    bytes: &[u8],
) -> Artifact {
    Artifact {
        id: id.to_owned(),
        label: Some(clip(label, 80)),
        role: role.to_owned(),
        profile: profile.map(str::to_owned),
        media_type: media_type.to_owned(),
        bytes: bytes.len() as u64,
        sha256: sha256(bytes),
    }
}

fn exercise_metric(step: &trace::Step) -> Metric {
    let fired_rules = step.rules.iter().filter(|rule| rule.count > 0).count() as u64;
    Metric::share(
        "exercise.rules",
        fired_rules,
        step.rules.len() as u64,
        "rules",
    )
    .from(&["rule_table"])
    .step(&step.id)
    .adapter(&step.adapter)
    .parts(step.rules.iter().enumerate().map(|(index, rule)| {
        Part::count(rule.label.clone(), rule.count)
            .with_rule(Some(index))
            .with_note(if rule.count > 0 { "fired" } else { "unfired" })
    }))
}

#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: builds one schema-complete metrics member record from its bound inputs"
)]
fn step_member(
    step: &trace::Step,
    operation: &str,
    inputs: Vec<Artifact>,
    output: Option<Artifact>,
    evidence: Vec<Evidence>,
    measured: MeasuredOver,
    metrics: Vec<Metric>,
    caveats: &[&str],
    code: Option<String>,
    expectation: Option<measure::Expectation>,
) -> measure::MemberInput {
    let rules = rule_rows_from_step(step, &measured.universe);
    let fired = rules.iter().map(|row| row.fired).collect();
    let record = Record {
        format: measure::METRICS_FORMAT.to_owned(),
        id: step.id.clone(),
        label: clip(&step.label, 14),
        operation: operation.to_owned(),
        disposition: step.disposition.clone(),
        conversion: None,
        implementation: None,
        inputs,
        output,
        evidence,
        measured,
        reference: None,
        metrics,
        kinds: Vec::new(),
        rules,
        timing: None,
        caveats: caveats.iter().map(|caveat| (*caveat).to_owned()).collect(),
    };
    measure::MemberInput {
        adapter: Some(step.adapter.clone()),
        record,
        table: None,
        fired,
        code,
        expectation,
        held: false,
        value_sha256: None,
    }
}

fn disposition_counts(receipt: &Value) -> (usize, usize, usize, usize) {
    let len = |ptr: &str| {
        receipt
            .pointer(ptr)
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    (
        len("/dispositions/preserved"),
        len("/dispositions/reconstructed"),
        len("/dispositions/context_only"),
        len("/dispositions/blocked"),
    )
}

#[derive(Clone, Copy)]
struct Target {
    format: SpecFormat,
    id: &'static str,
    label: &'static str,
    column: &'static str,
    verb: &'static str,
    adapter: &'static str,
}

const OUTPUTS: [Target; 3] = [
    Target {
        format: SpecFormat::K8s,
        id: "k8s-manifest",
        label: "Kubernetes YAML",
        column: "k8s",
        verb: "Kubernetes",
        adapter: "rules-compose-k8s",
    },
    Target {
        format: SpecFormat::Quadlet,
        id: "podman-quadlet",
        label: "Podman Quadlet",
        column: "quadlet",
        verb: "Quadlet",
        adapter: "rules-compose-quadlet",
    },
    Target {
        format: SpecFormat::Compose,
        id: "rebuilt-compose",
        label: "Rebuilt Compose",
        column: "rebuilt",
        verb: "Rebuild",
        adapter: "rules-quadlet-compose",
    },
];

const ROWS: [&str; 6] = [
    "Image pins",
    "Host boundary",
    "Storage",
    "Hardening",
    "Cell budget",
    "Startup",
];
const FIELDS: [&str; 6] = [
    "image",
    "ports and expose",
    "volumes and tmpfs",
    "user and privileges",
    "memory and cpus",
    "gates and restart",
];

fn category(field: &str) -> Result<usize> {
    Ok(match field.split('/').next().unwrap_or_default() {
        "image" => 0,
        "ports" | "expose" => 1,
        "volumes" | "tmpfs" => 2,
        "user" | "read_only" | "security_opt" | "cap_drop" => 3,
        "deploy" => 4,
        "restart" | "healthcheck" | "depends_on" | "command" | "environment" => 5,
        _ => return Err(bad(format!("untraced deployment field {field}"))),
    })
}
fn field_path(path: &str) -> Result<(&str, &str)> {
    path.strip_prefix("/services/")
        .and_then(|s| s.split_once('/'))
        .ok_or_else(|| bad(format!("not a service field {path}")))
}
fn as_text(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes).map_err(|e| bad(e.to_string()))
}
fn convert_checked(from: Profile, to: Profile, bytes: &[u8], limits: &Limits) -> Result<Vec<u8>> {
    let mode = regen_formats::conversion_mode(from, to).ok_or_else(|| {
        bad(format!(
            "missing conversion mode {} -> {}",
            from.id(),
            to.id()
        ))
    })?;
    regen_formats::convert_plain(
        mode,
        from,
        to,
        bytes,
        &regen_formats::Context::default(),
        limits,
        &NeverCancel,
        true,
    )
}

fn expected_k8s_policy(compose: &Value) -> Result<Value> {
    let mut policy = compose.clone();
    let criteria = policy
        .get_mut("criteria")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| bad("missing CERT policy criteria"))?;
    for criterion in criteria {
        let Some(ports) = criterion.get_mut("expected").and_then(Value::as_array_mut) else {
            continue;
        };
        for port in ports.iter_mut().filter_map(Value::as_object_mut) {
            if port.get("scope").and_then(Value::as_str) == Some("container_only") {
                let target = port
                    .get("target")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| bad("missing or invalid CERT policy port target"))?;
                port.insert("scope".to_owned(), json!("cluster_service"));
                port.insert("service_port".to_owned(), json!(target));
            }
        }
    }
    Ok(policy)
}

fn native_layer(
    id: &str,
    label: &str,
    bytes: &[u8],
    profile: Profile,
    rank: u64,
    lane: u64,
    limits: &Limits,
) -> Result<trace::Layer> {
    measure::layer_of(
        &Bound {
            layer: id,
            artifact: id,
            label,
            role: if rank == 0 { "source" } else { "intermediate" },
            rank,
            lane,
            profile,
            media_type: match profile {
                Profile::Yaml => "application/yaml",
                Profile::Csv => "text/csv",
                Profile::Tsv => "text/tab-separated-values",
                Profile::Toml => "application/toml",
                _ => "application/json",
            },
            bytes,
        },
        limits,
        &NeverCancel,
    )
}

/// Locate an occurrence only in its own generated service stanza. A missing
/// field or ambiguous stanza invalidates the recording.
fn stanza<'a>(text: &'a str, target: Target, name: &str) -> Result<&'a str> {
    use SpecFormat::{K8s, Quadlet};
    let (begin, end) = match target.format {
        Quadlet => (format!("# --- unit: {name}.container ---"), "\n# --- unit:"),
        K8s => (
            format!("kind: \"Deployment\"\nmetadata:\n  name: \"{name}\""),
            "\n---\napiVersion: \"apps/v1\"",
        ),
        _ => return Err(bad("expected generated target stanza")),
    };
    let (prefix, body) = text
        .split_once(&begin)
        .ok_or_else(|| bad(format!("missing {begin}")))?;
    if body.contains(&begin) {
        return Err(bad(format!("duplicate {begin}")));
    }
    let n = body.find(end).unwrap_or(body.len());
    text.get(prefix.len()..prefix.len() + begin.len() + n)
        .ok_or_else(|| bad("invalid target boundary"))
}

/// The writer has already been checked by the target reader. Bind each source
/// scalar to the corresponding lexical value or the construct that encodes it.
fn target_span(
    text: &str,
    target: Target,
    name: &str,
    path: &str,
    value: &str,
) -> Result<(trace::Span, String)> {
    use SpecFormat::{K8s, Quadlet};
    let group = stanza(text, target, name)?;
    let field = path.split('/').next().unwrap_or_default();
    let fail = || {
        bad(format!(
            "missing {} occurrence for {name}.{path}",
            target.id
        ))
    };
    let part = |n| value.split(':').nth(n).ok_or_else(fail);
    let dep = path.split('/').nth(1).unwrap_or_default();
    let timing = match path {
        "healthcheck/interval" => Some(["periodSeconds:", "HealthInterval="]),
        "healthcheck/timeout" => Some(["timeoutSeconds:", "HealthTimeout="]),
        "healthcheck/retries" => Some(["failureThreshold:", "HealthRetries="]),
        "healthcheck/start_period" => Some(["initialDelaySeconds:", "HealthStartPeriod="]),
        _ => None,
    };
    let (key, needle) = if let Some([k8s, quadlet]) = timing {
        match target.format {
            K8s => (k8s, value.trim_end_matches('s')),
            Quadlet => (quadlet, value),
            _ => return Err(fail()),
        }
    } else {
        match (target.format, field, path) {
            (K8s, "user", _) => ("runAsUser:", part(0)?),
            (K8s, "ports", _) => ("- port:", part(0)?),
            (K8s, "expose", _) => ("containerPort:", value.trim_end_matches("/tcp")),
            (K8s, "volumes", _) => ("mountPath:", part(1)?),
            (K8s, "tmpfs", _) => ("volumeMounts:", value),
            (K8s, "security_opt", _) => ("allowPrivilegeEscalation:", "false"),
            (K8s, "read_only", _) => ("readOnlyRootFilesystem:", "true"),
            (K8s, "restart", _) => ("restartPolicy:", "Always"),
            (K8s, "environment", _) => ("env:", value),
            (K8s, "healthcheck", "healthcheck/test/0") => ("readinessProbe:", "exec:"),
            (K8s, "healthcheck", _) => ("readinessProbe:", value),
            (K8s, "deploy", _) => ("limits:", value),
            (Quadlet, "volumes", _) => ("", value.trim_end_matches(":rw")),
            (Quadlet, "user", _) => ("User=", part(0)?),
            (Quadlet, "depends_on", _) => ("After=", dep),
            (Quadlet, "read_only", _) => ("ReadOnly=", value),
            (Quadlet, "security_opt", _) => ("NoNewPrivileges=", "true"),
            (Quadlet, "healthcheck", "healthcheck/test/0") => ("", "HealthCmd="),
            (Quadlet, "healthcheck", _) => ("HealthCmd=", value),
            (Quadlet, "deploy", _) => ("PodmanArgs=", value),
            (_, "depends_on", _) => ("io.critx.depends-on", value),
            (_, "command", _) => ("", value),
            (_, "environment", _) => ("PGHOST", value),
            _ => ("", value),
        }
    };
    let scope = if key.is_empty() {
        group
    } else {
        group.split_once(key).ok_or_else(fail)?.1
    };
    let scope = if timing.is_some() {
        scope.lines().next().ok_or_else(fail)?
    } else {
        scope
    };
    let offset = scope
        .find(needle)
        .filter(|_| !needle.is_empty())
        .ok_or_else(fail)?;
    let start = scope.as_ptr() as usize - text.as_ptr() as usize + offset;
    Ok((
        trace::Span {
            start: start as u64,
            end: (start + needle.len()) as u64,
        },
        needle.to_owned(),
    ))
}

fn generated_layer(
    compose: &trace::Layer,
    source: &[u8],
    target: Target,
    bytes: &[u8],
    lane: u64,
) -> Result<trace::Layer> {
    let text = as_text(bytes)?;
    let mut groups = Vec::new();
    let mut elements = Vec::new();
    for name in requirements::NAMES {
        let start = elements.len();
        for index in scalar_indices(compose) {
            let item = compose
                .elements
                .get(index as usize)
                .ok_or_else(|| bad("missing Compose scalar"))?;
            let (id, field) = field_path(&item.address)?;
            if id != name {
                continue;
            }
            let origin = item.span.ok_or_else(|| bad("missing Compose span"))?;
            let value = as_text(
                source
                    .get(origin.start as usize..origin.end as usize)
                    .ok_or_else(|| bad("invalid source span"))?,
            )?
            .trim_matches(['"', '\'']);
            let (span, token) = target_span(text, target, name, field, value)?;
            let class = match token.as_str() {
                "true" | "false" => "boolean",
                _ if token.bytes().all(|b| b.is_ascii_digit())
                    && !matches!(target.format, SpecFormat::Quadlet) =>
                {
                    "number"
                }
                _ => "string",
            };
            elements.push(trace::Element {
                address: item.address.clone(),
                role: "value".to_owned(),
                kind: category(field).map(|row| ROWS[row].to_owned())?,
                class: Some(class.to_owned()),
                label: clip(&format!("{name}.{}", field.replace('/', ".")), 48),
                text: Some(clip(&token, 48)),
                group: Some(groups.len() as u64),
                span: Some(span),
            });
        }
        let count = (elements.len() - start) as u64;
        groups.push(trace::Group {
            label: name.to_owned(),
            kind: Some("service".to_owned()),
            address: Some(format!("/services/{name}")),
            elements: count,
            listed: count,
            ..Default::default()
        });
    }
    elements.push(trace::Element {
        role: "value".to_owned(),
        kind: "document".to_owned(),
        class: Some("document".to_owned()),
        label: target.label.to_owned(),
        span: Some(trace::Span {
            start: 0,
            end: bytes.len() as u64,
        }),
        ..Default::default()
    });
    let count = elements.len() as u64;
    Ok(trace::Layer {
        id: target.id.to_owned(),
        label: target.label.to_owned(),
        role: "intermediate".to_owned(),
        rank: 1,
        lane,
        artifact: trace::LayerArtifact {
            id: target.id.to_owned(),
            media_type: target.format.media_type().to_owned(),
            profile: Some(target.format.as_str().to_owned()),
            bytes: bytes.len() as u64,
            sha256: sha256(bytes),
        },
        universe: "typed_values".to_owned(),
        unit: "service fields".to_owned(),
        totals: trace::Totals {
            elements: count,
            listed: count,
        },
        groups,
        elements,
    })
}

fn link(source: usize, from: u64, to: u64, rule: usize) -> trace::Link {
    trace::Link {
        source: (source != 0).then_some(source as u64),
        from,
        to,
        rule: rule as u64,
        same: Vec::new(),
    }
}
fn step(
    id: &str,
    label: &str,
    sources: Vec<String>,
    target: &str,
    names: &[&str],
    links: Vec<trace::Link>,
    evidence: Evidence,
) -> trace::Step {
    let rules = names
        .iter()
        .enumerate()
        .map(|(i, name)| trace::Rule {
            label: (*name).to_owned(),
            effect: "mapped".to_owned(),
            basis: "table".to_owned(),
            count: links.iter().filter(|l| l.rule == i as u64).count() as u64,
            ..Default::default()
        })
        .collect();
    let count = links.len() as u64;
    let carried = links
        .iter()
        .filter(|l| l.source.unwrap_or(0) == 0)
        .map(|l| l.from)
        .collect::<BTreeSet<_>>()
        .len() as u64;
    trace::Step {
        id: id.to_owned(),
        label: label.to_owned(),
        disposition: "completed".to_owned(),
        sources,
        target: Some(target.to_owned()),
        adapter: format!("regen-deployment-{id}"),
        scope: trace::Scope {
            universe: "typed_values".to_owned(),
            measured: carried,
            outside: 0,
            reason: Some("Field occurrences in the three-service review".to_owned()),
        },
        rules,
        totals: trace::StepTotals {
            links: count,
            carried,
            ended: 0,
            started: 0,
        },
        links,
        bundles: None,
        ends: Vec::new(),
        starts: Vec::new(),
        evidence: vec![evidence],
    }
}
fn member(step: &trace::Step, layers: &[trace::Layer]) -> Result<measure::MemberInput> {
    let binding = |id: &str, role: &str| -> Result<Artifact> {
        let l = layers
            .iter()
            .find(|l| l.id == id)
            .ok_or_else(|| bad(format!("missing layer {id}")))?;
        Ok(Artifact {
            id: id.to_owned(),
            label: Some(l.label.clone()),
            role: role.to_owned(),
            profile: l.artifact.profile.clone(),
            media_type: l.artifact.media_type.clone(),
            bytes: l.artifact.bytes,
            sha256: l.artifact.sha256.clone(),
        })
    };
    let mut metrics = vec![
        exercise_metric(step),
        Metric::count(
            "size.target_bytes",
            binding(
                step.target
                    .as_deref()
                    .ok_or_else(|| bad("missing target"))?,
                "output",
            )?
            .bytes,
            "bytes",
        )
        .from(&["output_bytes"])
        .step(&step.id),
    ];
    if step.id == "reconstruct" {
        metrics.push(
            Metric::verdict("roundtrip.source_restored", measure::record::verdict(true))
                .by("comparator")
                .relation("values")
                .from(&["comparison", "source_bytes", "output_bytes"])
                .step(&step.id)
                .layers(&["compose", "rebuilt-compose"]),
        );
        metrics.push(
            Metric::grade("roundtrip.grade", "values")
                .by("comparator")
                .from(&["comparison"])
                .step(&step.id),
        );
    }
    Ok(step_member(
        step,
        "transform",
        step.sources
            .iter()
            .map(|s| binding(s, "source"))
            .collect::<Result<Vec<_>>>()?,
        step.target
            .as_deref()
            .map(|s| binding(s, "output"))
            .transpose()?,
        step.evidence.clone(),
        MeasuredOver {
            universe: "typed_values".to_owned(),
            unit: "service fields".to_owned(),
            relation: None,
            denominators: "independent".to_owned(),
            oracle: "none".to_owned(),
        },
        metrics,
        &["single_input", "no_independent_oracle"],
        None,
        None,
    ))
}

fn connect(
    source: &trace::Layer,
    dest: &trace::Layer,
    target: Target,
    receipt_id: &str,
    receipt: &[u8],
) -> Result<trace::Step> {
    let mut links = Vec::new();
    for index in scalar_indices(source) {
        let path = &source
            .elements
            .get(index as usize)
            .ok_or_else(|| bad("unlisted service field"))?
            .address;
        let (_, field) = field_path(path)?;
        links.push(link(
            0,
            index,
            elem_index(dest, "value", path)?,
            category(field)?,
        ));
    }
    if links.len() != scalar_indices(dest).len() {
        return Err(bad(format!(
            "incomplete field coverage for {}",
            target.label
        )));
    }
    let id = if target.format == SpecFormat::Compose {
        "reconstruct"
    } else {
        target.id
    };
    Ok(step(
        id,
        target.verb,
        vec![source.id.clone()],
        target.id,
        &ROWS,
        links,
        Evidence::of("dispositions", receipt_id, receipt),
    ))
}

fn projection_view(
    target: Target,
    values: &[String; 6],
    compose: &[String; 6],
    summary: &str,
) -> Value {
    let rebuilt = target.format == SpecFormat::Compose;
    let rules = ROWS
        .iter()
        .enumerate()
        .map(|(i, name)| {
            json!({
                "source":{"label":if rebuilt {clip(&compose[i],40)}else{FIELDS[i].to_owned()}},
                "label":name,"state":"mapped","target":{"label":clip(&values[i],40)},
                "detail":clip(&format!("REQ-REL-{} / {}",i+1,values[i]),200)
            })
        })
        .collect::<Vec<_>>();
    json!({"id":if rebuilt{"reconstruct"}else{target.id},"level":"transformation",
        "title":if rebuilt{"Reconstruct Compose"}else{target.label},
        "source":if rebuilt{"Podman Quadlet"}else{"Hardened Compose"},"target":target.label,
        "unit":"requirements","adapter":target.adapter,"rules":rules,
        "summary":summary})
}

fn deployment_relation(
    target: Target,
    counts: (usize, usize, usize, usize),
    digest: &str,
    receipt: &str,
    satisfied: usize,
    summary: &str,
) -> Value {
    let rebuilt = target.format == SpecFormat::Compose;
    let (preserved, reconstructed, context, blocked) = counts;
    let mut check = json!({"view":if rebuilt{"reconstruct"}else{target.id},
        "title":if rebuilt{"Compose values restored from Podman Quadlet".to_owned()}else{format!("{} release requirements",target.label)},
        "outcome":if satisfied == ROWS.len() {"held"} else {"failed"},"summary":summary,
        "measure":{"covered":satisfied,"total":ROWS.len(),"unit":"requirements"},"evidence":receipt,
        "facts":[fact("From",if rebuilt{"Podman Quadlet"}else{"Compose YAML"}),fact("Output",target.format.candidate_name()),
        fact("Dispositions",format!("{preserved} preserved, {reconstructed} reconstructed, {context} context only, {blocked} blocked")),
        fact("Output SHA-256",digest)]});
    if rebuilt || target.format == SpecFormat::Quadlet {
        check["reversible"] = json!("values");
    }
    json!({"from":if rebuilt{"podman-quadlet"}else{"compose"},"to":target.id,"label":target.verb,"check":check})
}

fn schedule_review(bytes: &[u8]) -> Result<(Vec<Value>, Vec<u8>)> {
    let review = rollout::review_manifest("compose", bytes, rollout::Observations::NotSupplied)?;
    let schedule = requirements::schedule(&review.report)?;
    Ok((
        schedule,
        regen_formats::workload::canonical_bounded(
            &review.report,
            workload_spec::MAX_SPEC_INPUT_BYTES,
        )?,
    ))
}

/// Follow all branches of the review, including the secondary inputs of
/// both audits. A field counts once even if it reaches several report cells.
fn report_survival(record: &trace::Trace) -> Result<Metric> {
    let mut reached: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
    for step in record.steps.iter().rev() {
        let Some(target) = step.target.as_deref() else {
            continue;
        };
        for edge in &step.links {
            if target != "report"
                && !reached
                    .get(target)
                    .is_some_and(|indices| indices.contains(&edge.to))
            {
                continue;
            }
            let origin = step
                .sources
                .get(edge.source.unwrap_or(0) as usize)
                .ok_or_else(|| bad("invalid audit input"))?;
            reached.entry(origin).or_default().insert(edge.from);
        }
    }
    let mut parts = Vec::new();
    let mut compose = None;
    for id in [
        "compose",
        "k8s-manifest",
        "podman-quadlet",
        "rebuilt-compose",
        "service-table",
        "cell-policy",
    ] {
        let layer = record
            .layers
            .iter()
            .find(|l| l.id == id)
            .ok_or_else(|| bad(format!("missing trace layer {id}")))?;
        let scalars = scalar_indices(layer);
        let count = scalars
            .iter()
            .filter(|i| reached.get(id).is_some_and(|set| set.contains(i)))
            .count() as u64;
        let total = scalars.len() as u64;
        if count != total || total == 0 {
            return Err(bad(format!(
                "{id} has service values without a report path ({count} of {total})"
            )));
        }
        if id == "compose" {
            compose = Some((count, total));
        }
        parts.push(Part::share(layer.label.clone(), count, total));
    }
    let (count, total) = compose.ok_or_else(|| bad("missing Compose coverage"))?;
    Ok(
        Metric::share("coverage.scalars", count, total, "scalar values")
            .scope("set")
            .from(&["dispositions", "render_coverage"])
            .layers(&["compose", "report"])
            .parts(parts),
    )
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: one closed recording binds all artifacts, native projections and measured template outputs"
)]
pub(super) fn measure(limits: &Limits, read: &mut Reader<'_>) -> Result<Case> {
    let [
        req_path,
        legacy_path,
        compose_path,
        gate_policy_path,
        template_path,
        policy_path,
    ] = INPUTS;
    let req_bytes = read(req_path)?;
    let legacy_bytes = read(legacy_path)?;
    let compose_bytes = read(compose_path)?;
    let gate_policy_bytes = read(gate_policy_path)?;
    let template_bytes = read(template_path)?;
    let policy_bytes = read(policy_path)?;
    let policy_record: template::Policy =
        serde_json::from_slice(&policy_bytes).map_err(|e| bad(e.to_string()))?;
    let reqs = requirements::import(&req_bytes, limits)?;
    let spec = workload_spec::parse_spec(SpecFormat::Compose, &compose_bytes)?;
    reqs.verify(&spec)?;
    let (schedule, rollout_bytes) = schedule_review(&compose_bytes)?;
    let opts = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };

    // 1. Audit existing legacy Ansible deployment against requirements & policy generation:
    // fail closed on unpinned cert-gate:latest before emitting any Compose or CERT policy bytes.
    let legacy_layer = native_layer(
        "legacy-cell",
        "Legacy Ansible",
        &legacy_bytes,
        Profile::Yaml,
        0,
        0,
        limits,
    )?;
    let legacy_image_path = "/0/tasks/2/containers.podman.podman_container/image";
    let legacy_img_idx = elem_index(&legacy_layer, "value", legacy_image_path)?;
    let image_offset = legacy_layer
        .elements
        .get(legacy_img_idx as usize)
        .and_then(|e| e.span)
        .ok_or_else(|| bad("missing legacy Ansible image span"))?
        .start;
    let policy_refusal =
        match convert_checked(Profile::Ansible, Profile::CertPolicy, &legacy_bytes, limits) {
            Err(err) if err.code == "cert_policy_unpinned_image" => err.code,
            Err(err) => return Err(err),
            Ok(_) => return Err(bad("unpinned legacy Ansible produced a CERT policy")),
        };
    let rejection = match workload_spec::project_spec(
        SpecFormat::Ansible,
        SpecFormat::Compose,
        &legacy_bytes,
        opts,
    ) {
        Err(error) if error.code == "sha256_pin_required" && error.offset == Some(image_offset) => {
            json!({
                "format":"regen.documentation-refusal/1",
                "disposition":error.disposition,
                "code":error.code,
                "policy_refusal_code":policy_refusal,
                "message":error.to_string(),
                "offset":image_offset,
                "field":legacy_image_path,
                "native_owner":"regen_formats::workload_spec::project_spec",
                "target_produced":false,
                "target_bytes":0
            })
        }
        Err(error) => return Err(error),
        Ok(_) => return Err(bad("unpinned legacy Ansible produced a Compose candidate")),
    };
    let refusal_bytes = encode(&rejection)?;

    let compose_layer = native_layer(
        "compose",
        "Hardened Compose",
        &compose_bytes,
        Profile::Yaml,
        0,
        1,
        limits,
    )?;
    let req_layer = requirements_layer(&req_bytes, reqs.rows())?;
    let mut artifacts = vec![
        artifact(
            "requirements",
            "Requirements",
            "input",
            "text/markdown",
            &req_bytes,
        )?,
        artifact(
            "legacy-cell",
            "Legacy Ansible",
            "input",
            "application/yaml",
            &legacy_bytes,
        )?,
        artifact(
            "compose",
            "Hardened Compose",
            "input",
            "application/yaml",
            &compose_bytes,
        )?,
    ];
    let mut layers = vec![compose_layer.clone(), req_layer.clone()];
    let mut views = Vec::new();
    let mut relations = vec![json!({
        "from":"legacy-cell","to":"refusal","label":"Audit legacy",
        "check":{"view":"refuse-unpinned","title":"Unpinned legacy cert-gate refused","outcome":"refused",
            "summary":format!("legacy-cell.ansible.yaml uses cert-gate:latest at byte {image_offset}. ReGen refused projection and policy derivation with zero candidate bytes."),
            "evidence":"refusal","facts":[fact("Refusal code","sha256_pin_required"),fact("Policy refusal","cert_policy_unpinned_image"),fact("Offset",image_offset.to_string()),fact("Target bytes","0")]}
    })];
    let mut steps = Vec::new();
    let mut counts = Vec::new();
    let mut receipts = Vec::new();
    let baseline = reqs
        .readback(&spec, SpecFormat::Compose, &compose_bytes)?
        .map(|v| v.cell());
    let mut rows = reqs
        .rows()
        .iter()
        .zip(&baseline)
        .map(|(r, value)| {
            let domain = r.domain.as_deref().unwrap_or_default();
            let targets = r
                .targets
                .as_ref()
                .map(|ts| ts.join(", "))
                .unwrap_or_default();
            json!({
                "id":r.id, "shall":r.shall, "acceptance":r.acceptance, "field":value,
                "metadata":format!("{:?} / {domain} / {targets}",r.strength)
            })
        })
        .collect::<Vec<_>>();
    let mut columns = vec![("compose", "field")];
    let mut report_sources = Vec::new();

    // 2. Project hardened Compose to two distinct target deployment technologies
    // (Kubernetes YAML and Podman Quadlet systemd units), plus Quadlet -> Compose reconstruction.
    for (lane, target) in OUTPUTS.into_iter().enumerate() {
        let rebuilt = target.format == SpecFormat::Compose;
        let (from, source) = if rebuilt {
            (SpecFormat::Quadlet, content(&artifacts, "podman-quadlet")?)
        } else {
            (SpecFormat::Compose, compose_bytes.as_slice())
        };
        let projected = workload_spec::project_spec(from, target.format, source, opts)?;
        let bytes = projected
            .candidate
            .ok_or_else(|| bad(format!("no {} candidate", target.label)))?;
        let receipt = &projected.receipt;
        let disposition = disposition_counts(receipt);
        let checks = receipt
            .get("checks")
            .ok_or_else(|| bad("missing projection checks"))?;
        if projected.blocked
            || disposition.3 != 0
            || checks.get("readback_equal").and_then(Value::as_bool) != Some(true)
            || receipt.get("applied").and_then(Value::as_bool) != Some(false)
            || receipt.pointer("/source/sha256").and_then(Value::as_str)
                != Some(sha256(source).as_str())
            || receipt.pointer("/candidate/sha256").and_then(Value::as_str)
                != Some(sha256(&bytes).as_str())
            || ["port_conflicts", "mount_conflicts"].into_iter().any(|k| {
                !checks
                    .get(k)
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty)
            })
        {
            return Err(bad(format!(
                "{} projection did not pass readback",
                target.id
            )));
        }
        let readback = reqs.readback(&spec, target.format, &bytes)?;
        let satisfied = readback.iter().filter(|cell| cell.satisfied()).count();
        let values = readback.map(|v| v.cell());
        let total = values.len();
        let detail = match target.format {
            SpecFormat::K8s => {
                "REQ-REL-2 needs external access to the ClusterIP Service. REQ-REL-6 needs enforced startup gates and on-failure restart. Annotations, traffic readiness and Always leave it open."
            }
            SpecFormat::Compose => {
                "All service fields and both health gates match hardened Compose after reconstruction from Quadlet."
            }
            _ => "After and Requires order the units with Notify=healthy.",
        };
        let summary = format!(
            "{satisfied}/{total} satisfied, {}/{total} conditional. {detail}",
            total - satisfied
        );
        if rebuilt && schedule_review(&bytes)?.0 != schedule {
            return Err(bad("reconstructed startup differs"));
        }
        for (row, value) in rows.iter_mut().zip(&values) {
            row.as_object_mut()
                .ok_or_else(|| bad("invalid target row"))?
                .insert(target.column.to_owned(), json!(value));
        }
        columns.push((target.id, target.column));
        views.push(projection_view(target, &values, &baseline, &summary));
        let receipt_id = format!("{}-receipt", target.column);
        let receipt_bytes = regen_formats::workload::canonical_bounded(
            receipt,
            workload_spec::MAX_SPEC_INPUT_BYTES,
        )?;
        receipts.push(artifact(
            &receipt_id,
            &format!("{} receipt", target.verb),
            "trace",
            "application/json",
            &receipt_bytes,
        )?);
        counts.push(format!(
            "{} {}/{}/{}/{}",
            target.verb, disposition.0, disposition.1, disposition.2, disposition.3
        ));
        artifacts.push(artifact(
            target.id,
            target.label,
            "output",
            target.format.media_type(),
            &bytes,
        )?);
        relations.push(deployment_relation(
            target,
            disposition,
            &sha256(&bytes),
            &receipt_id,
            satisfied,
            &summary,
        ));
        let layer = if rebuilt {
            native_layer(target.id, target.label, &bytes, Profile::Yaml, 2, 1, limits)?
        } else {
            generated_layer(&compose_layer, &compose_bytes, target, &bytes, lane as u64)?
        };
        let prior = if rebuilt {
            layers
                .iter()
                .find(|l| l.id == "podman-quadlet")
                .ok_or_else(|| bad("missing Quadlet layer"))?
        } else {
            &compose_layer
        };
        steps.push(connect(prior, &layer, target, &receipt_id, &receipt_bytes)?);
        layers.push(layer);
        if matches!(target.format, SpecFormat::K8s | SpecFormat::Quadlet) {
            report_sources.push(target.id);
        }
    }

    // 3. Cross-group Compose <-> CSV service table (`compose-to-csv-checked` and `csv-to-compose-checked`).
    let service_csv_bytes =
        convert_checked(Profile::Compose, Profile::Csv, &compose_bytes, limits)?;
    let restored_from_csv =
        convert_checked(Profile::Csv, Profile::Compose, &service_csv_bytes, limits)?;
    if workload_spec::parse_spec(SpecFormat::Compose, &restored_from_csv)? != spec {
        return Err(bad("service CSV round-trip differed from hardened Compose"));
    }
    let service_layer = native_layer(
        "service-table",
        "Service CSV",
        &service_csv_bytes,
        Profile::Csv,
        1,
        2,
        limits,
    )?;
    let mut csv_links = Vec::new();
    for (svc_idx, svc_name) in requirements::NAMES.into_iter().enumerate() {
        let key_idx = elem_index(&compose_layer, "name", &format!("/services/{svc_name}"))?;
        let to_idx = elem_index(&service_layer, "value", &format!("/{svc_idx}/service"))?;
        csv_links.push(link(0, key_idx, to_idx, 0));
    }
    for index in scalar_indices(&compose_layer) {
        let path = &compose_layer
            .elements
            .get(index as usize)
            .ok_or_else(|| bad("missing Compose scalar"))?
            .address;
        let (svc_id, field) = field_path(path)?;
        let svc_idx = requirements::NAMES
            .iter()
            .position(|name| *name == svc_id)
            .ok_or_else(|| bad("unknown Compose service"))?;
        let (col, rule) = match field {
            "image" => ("image", 0),
            f if f.starts_with("ports") || f.starts_with("expose") => ("ports", 1),
            "user" => ("user", 2),
            "read_only" => ("read_only", 2),
            "restart" => ("restart", 3),
            "deploy/resources/limits/cpus" => ("cpus", 3),
            "deploy/resources/limits/memory" => ("memory", 3),
            f if f.starts_with("depends_on/") => ("depends_on", 3),
            _ => ("spec", 4),
        };
        let to_idx = elem_index(&service_layer, "value", &format!("/{svc_idx}/{col}"))?;
        csv_links.push(link(0, index, to_idx, rule));
    }
    steps.push(step(
        "service-table",
        "Service CSV",
        vec![compose_layer.id.clone()],
        &service_layer.id,
        &[
            "Service identity and image",
            "Ports and listeners",
            "User and read-only root",
            "Budget, waves, and restart",
            "Lossless spec JSON",
        ],
        csv_links,
        Evidence::of("provenance", "service-table", &service_csv_bytes),
    ));

    // 4. Deterministic CritX CERT policy (`critx-cert-policy/1`, `release: "Hephaestus"`)
    // Kubernetes projects container-only listeners to ClusterIP Services.
    let cell_policy_bytes = convert_checked(
        Profile::Compose,
        Profile::CertPolicy,
        &compose_bytes,
        limits,
    )?;
    let cell_policy_val: Value =
        serde_json::from_slice(&cell_policy_bytes).map_err(|e| bad(e.to_string()))?;
    let criteria_count = cell_policy_val
        .get("criteria")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if criteria_count != 12 {
        return Err(bad("expected 12 deterministic CERT policy criteria"));
    }
    for (profile, target_id) in [
        (Profile::K8s, "k8s-manifest"),
        (Profile::Quadlet, "podman-quadlet"),
    ] {
        let derived = convert_checked(
            profile,
            Profile::CertPolicy,
            content(&artifacts, target_id)?,
            limits,
        )?;
        let matches = if profile == Profile::K8s {
            let actual: Value = serde_json::from_slice(&derived).map_err(|e| bad(e.to_string()))?;
            actual == expected_k8s_policy(&cell_policy_val)?
        } else {
            derived == cell_policy_bytes
        };
        if !matches {
            return Err(bad(format!(
                "{target_id} derived CERT policy differed from the expected policy"
            )));
        }
    }
    let policy_csv = convert_checked(
        Profile::CertPolicy,
        Profile::Csv,
        &cell_policy_bytes,
        limits,
    )?;
    let policy_restored = convert_checked(Profile::Csv, Profile::CertPolicy, &policy_csv, limits)?;
    if policy_restored != cell_policy_bytes {
        return Err(bad("CERT policy CSV round-trip differed"));
    }
    let cell_policy_layer = native_layer(
        "cell-policy",
        "CERT policy",
        &cell_policy_bytes,
        Profile::CertPolicy,
        1,
        3,
        limits,
    )?;
    let mut policy_links = Vec::new();
    let first_svc_key = elem_index(&compose_layer, "name", "/services/bundle-store")?;
    for env_ptr in ["/format", "/release"] {
        policy_links.push(link(
            0,
            first_svc_key,
            elem_index(&cell_policy_layer, "value", env_ptr)?,
            0,
        ));
    }
    for (svc_idx, svc) in spec.services.iter().enumerate() {
        let base = svc_idx * 4;
        let svc_key = elem_index(&compose_layer, "name", &format!("/services/{}", svc.id))?;
        let img_val = elem_index(
            &compose_layer,
            "value",
            &format!("/services/{}/image", svc.id),
        )?;
        let ro_val = elem_index(
            &compose_layer,
            "value",
            &format!("/services/{}/read_only", svc.id),
        )?;
        let port_val = elem_index(
            &compose_layer,
            "value",
            if svc.id == "cert-gate" {
                "/services/cert-gate/ports/0"
            } else if svc.id == "bundle-store" {
                "/services/bundle-store/expose/0"
            } else {
                "/services/regen-mcp/expose/0"
            },
        )?;
        for (offset, from, rule_idx) in [
            (0usize, svc_key, 0usize),
            (1, img_val, 1),
            (2, ro_val, 2),
            (3, port_val, 3),
        ] {
            let c_idx = base + offset;
            for meta in ["id", "check", "path", "pointer"] {
                policy_links.push(link(
                    0,
                    from,
                    elem_index(
                        &cell_policy_layer,
                        "value",
                        &format!("/criteria/{c_idx}/{meta}"),
                    )?,
                    rule_idx,
                ));
            }
            if offset < 3 {
                policy_links.push(link(
                    0,
                    from,
                    elem_index(
                        &cell_policy_layer,
                        "value",
                        &format!("/criteria/{c_idx}/expected"),
                    )?,
                    rule_idx,
                ));
            } else {
                for port_field in ["target", "protocol"] {
                    policy_links.push(link(
                        0,
                        from,
                        elem_index(
                            &cell_policy_layer,
                            "value",
                            &format!("/criteria/{c_idx}/expected/0/{port_field}"),
                        )?,
                        rule_idx,
                    ));
                }
                if svc.id == "cert-gate" {
                    policy_links.push(link(
                        0,
                        from,
                        elem_index(
                            &cell_policy_layer,
                            "value",
                            &format!("/criteria/{c_idx}/expected/0/published"),
                        )?,
                        rule_idx,
                    ));
                }
            }
        }
    }
    steps.push(step(
        "cell-policy",
        "CERT policy",
        vec![compose_layer.id.clone()],
        &cell_policy_layer.id,
        &[
            "Service identity criteria",
            "SHA-256 image digest criteria",
            "Read-only rootfs criteria",
            "Published and internal port criteria",
        ],
        policy_links,
        Evidence::of("provenance", "cell-policy", &cell_policy_bytes),
    ));
    report_sources.push("cell-policy");

    // 5. Surgical byte-reversible PII redaction on the TOML gate policy (`regen.surgical-edit/1`).
    let gate_policy_str = as_text(&gate_policy_bytes)?;
    let edit_seed = "22".repeat(32);
    let edit_product = regen_formats::edit::apply(
        &regen_formats::edit::Request {
            profile: Profile::Toml,
            format: "toml",
            canonical: false,
            allow_withheld: false,
            hide_original_digest: true,
            seed: Some(&edit_seed),
            predecessor: None,
            context: regen_formats::Context::default(),
        },
        gate_policy_str,
        &json!({
            "format": "regen.edit-patch/1",
            "ops": [{"op": "redact", "pointer": "/operator_contact"}]
        }),
    )?;
    let edited_policy_str = edit_product
        .edited
        .ok_or_else(|| bad("missing edited gate policy"))?;
    let edited_policy_bytes = edited_policy_str.as_bytes();
    let edit_trace_str = regen_formats::edit::encoded(edit_product.trace)?;
    let edit_trace_bytes = edit_trace_str.as_bytes();
    let edit_trace_val = regen_formats::edit::parse(&edit_trace_str)?;
    let public_edit_audit =
        regen_formats::edit::verify(&edit_trace_val, None, Some(&edited_policy_str), None, None)?;
    let opened_edit_audit = regen_formats::edit::verify(
        &edit_trace_val,
        Some(gate_policy_str),
        Some(&edited_policy_str),
        edit_product.openings.as_ref(),
        edit_product.disclosure.as_ref(),
    )?;
    if public_edit_audit.withheld_hunks != 1
        || public_edit_audit.original_bound
        || opened_edit_audit.restored.as_deref() != Some(gate_policy_str)
    {
        return Err(bad(
            "surgical TOML edit PII verification or byte reversal failed",
        ));
    }
    let edit_summary = format!(
        "gate-policy.toml /operator_contact redacted, {} withheld hunk, {} segments, exact {}-byte UTF-8 restoration verified",
        public_edit_audit.withheld_hunks,
        opened_edit_audit.segments,
        gate_policy_bytes.len()
    );

    artifacts.extend([
        artifact(
            "service-table",
            "Service CSV",
            "output",
            "text/csv",
            &service_csv_bytes,
        )?,
        artifact(
            "cell-policy",
            "CERT policy",
            "output",
            "application/json",
            &cell_policy_bytes,
        )?,
        artifact(
            "gate-policy",
            "Gate policy TOML",
            "input",
            "application/toml",
            &gate_policy_bytes,
        )?,
        artifact(
            "edited-policy",
            "Redacted policy",
            "output",
            "application/toml",
            edited_policy_bytes,
        )?,
        artifact(
            "edit-trace",
            "Edit trace",
            "trace",
            "application/json",
            edit_trace_bytes,
        )?,
    ]);

    let files = artifacts
        .iter()
        .map(|file| {
            let id = file
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| bad("missing deployment artifact id"))?;
            let bytes = content(&artifacts, id)?;
            Ok(json!({"name":format!("{id}.txt"),"bytes":bytes.len(),"sha256":sha256(bytes)}))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut audit_rows = rows.clone();
    for row in &mut audit_rows {
        let object = row
            .as_object_mut()
            .ok_or_else(|| bad("invalid target row"))?;
        object.retain(|key, _| columns.iter().any(|(_, col)| key == col));
    }
    let sources = [
        ("legacy-cell", "legacy_text"),
        ("compose", "compose_text"),
        ("k8s-manifest", "k8s_text"),
        ("podman-quadlet", "quadlet_text"),
        ("rebuilt-compose", "rebuilt_text"),
        ("service-table", "service_table_text"),
        ("cell-policy", "cell_policy_text"),
        ("edited-policy", "edited_policy_text"),
    ];
    let disposition_summary = format!(
        "{}. All {criteria_count} Hephaestus critx-cert-policy/1 criteria match Compose in Quadlet. Kubernetes differs only in the ClusterIP bindings for internal ports.",
        counts.join(", ")
    );
    let mut audited = serde_json::Map::new();
    audited.insert("targets".to_owned(), Value::Array(audit_rows));
    audited.insert("files".to_owned(), Value::Array(files));
    audited.insert("disposition_summary".to_owned(), json!(disposition_summary));
    for (id, key) in sources {
        audited.insert(key.to_owned(), json!(as_text(content(&artifacts, id)?)?));
    }
    let audit_bytes = encode(&audited)?;
    let audit = native_layer(
        "target-audit",
        "Target audit",
        &audit_bytes,
        Profile::Json,
        3,
        0,
        limits,
    )?;

    // Batch 1 (`target-audit`): four deployment layers (`compose`, `k8s-manifest`,
    // `podman-quadlet`, `rebuilt-compose`) populate the requirement readback matrix.
    {
        let mut audit_sources = Vec::new();
        let mut links = Vec::new();
        let mut audit_names = Vec::new();
        for &(id, col) in &columns {
            let layer = layers
                .iter()
                .find(|l| l.id == id)
                .ok_or_else(|| bad("missing target layer"))?;
            for idx in scalar_indices(layer) {
                let path = &layer
                    .elements
                    .get(idx as usize)
                    .ok_or_else(|| bad("missing audited scalar"))?
                    .address;
                let (_, field) = field_path(path)?;
                let row = category(field)?;
                links.push(link(
                    audit_sources.len(),
                    idx,
                    elem_index(&audit, "value", &format!("/targets/{row}/{col}"))?,
                    audit_sources.len(),
                ));
            }
            let file = artifacts
                .iter()
                .position(|f| f.get("id").and_then(Value::as_str) == Some(id))
                .ok_or_else(|| bad("unlisted file"))?;
            let (_, key) = sources
                .iter()
                .find(|(source, _)| *source == id)
                .ok_or_else(|| bad("missing source binding"))?;
            let mut destinations = vec![elem_index(&audit, "value", &format!("/{key}"))?];
            for field in ["name", "bytes", "sha256"] {
                destinations.push(elem_index(
                    &audit,
                    "value",
                    &format!("/files/{file}/{field}"),
                )?);
            }
            let whole =
                elem_index(layer, "document", "").or_else(|_| elem_index(layer, "value", ""))?;
            for to in destinations {
                links.push(link(audit_sources.len(), whole, to, audit_sources.len()));
            }
            audit_sources.push(id.to_owned());
            audit_names.push(id);
        }
        steps.push(step(
            "target-audit",
            "Audit",
            audit_sources,
            &audit.id,
            &audit_names,
            links,
            Evidence::of("provenance", "target-audit", &audit_bytes),
        ));
    }

    // Batch 2 (`policy-audit`): link every scalar of `service-table` and `cell-policy`
    // into `target-audit` so both tables trace end to end into `report.html`.
    {
        let mut policy_audit_links = Vec::new();
        for (src_pos, layer, text_key) in [
            (0usize, &service_layer, "service_table_text"),
            (1usize, &cell_policy_layer, "cell_policy_text"),
        ] {
            let text_to = elem_index(&audit, "value", &format!("/{text_key}"))?;
            let file = artifacts
                .iter()
                .position(|f| f.get("id").and_then(Value::as_str) == Some(layer.id.as_str()))
                .ok_or_else(|| bad("unlisted policy/table file"))?;
            let mut file_dests = Vec::with_capacity(3);
            for field in ["name", "bytes", "sha256"] {
                file_dests.push(elem_index(
                    &audit,
                    "value",
                    &format!("/files/{file}/{field}"),
                )?);
            }
            let scalars = scalar_indices(layer);
            for &idx in &scalars {
                policy_audit_links.push(link(src_pos, idx, text_to, src_pos));
            }
            if let Some(&first_idx) = scalars.first() {
                for to in file_dests {
                    policy_audit_links.push(link(src_pos, first_idx, to, src_pos));
                }
            }
        }
        steps.push(step(
            "policy-audit",
            "Policy audit",
            vec![service_layer.id.clone(), cell_policy_layer.id.clone()],
            &audit.id,
            &["service-table", "cell-policy"],
            policy_audit_links,
            Evidence::of("provenance", "target-audit", &audit_bytes),
        ));
    }

    let gateway = requirements::service(&spec, "cert-gate")?;
    let [_, _, _, _, budget, _] = reqs.rows();
    let mut data = audited;
    data.remove("targets");
    data.insert("service".to_owned(), json!(gateway.id));
    data.insert("rows".to_owned(), Value::Array(rows));
    data.insert("schedule".to_owned(), json!(schedule));
    data.insert("rollout_summary".to_owned(), json!(format!(
        "{} waves, 0 cycles, 0 port or mount conflicts; legacy-cell.ansible.yaml refused fail-closed on unpinned cert-gate:latest",
        schedule.len()
    )));
    data.insert("budget".to_owned(), json!(budget.acceptance));
    data.insert("edit_summary".to_owned(), json!(edit_summary));
    let context = encode(&data)?;

    let rendered = template::render(
        &[template::Resource {
            name: "deployment-report.html",
            artifact: "report-template",
            bytes: &template_bytes,
        }],
        "deployment-report.html",
        template::ContextInput {
            bytes: &context,
            artifact: "field-trace",
        },
        &policy_record,
        Some(template::Resource {
            name: "render-policy.json",
            artifact: "render-policy",
            bytes: &policy_bytes,
        }),
        limits,
        &NeverCancel,
    )?;
    let observations = encode(&rendered)?;
    let html_context = policy_record.context == template::OutputContext::HtmlText;
    let mut render_measured = template_measure::measure(
        &template_measure::RenderInput {
            id: "render",
            label: "Render",
            context: Bound {
                layer: "field-trace",
                artifact: "field-trace",
                label: "Field trace",
                role: "intermediate",
                rank: 4,
                lane: 0,
                profile: Profile::Json,
                media_type: "application/json",
                bytes: &context,
            },
            templates: &[template_measure::SideInput {
                artifact: "report-template",
                label: "Report template",
                media_type: "text/x-tera",
                bytes: &template_bytes,
            }],
            side_inputs: &[template_measure::SideInput {
                artifact: "render-policy",
                label: "Render policy",
                media_type: "application/json",
                bytes: &policy_bytes,
            }],
            report: template_measure::Report {
                layer: "report",
                artifact: "report",
                label: "Review report",
                rank: 5,
                lane: 0,
                media_type: "text/html",
                bytes: &rendered.bytes,
            },
            rendered: &rendered,
            html: html_context,
            coverage_id: "render-coverage",
            observations: Retained {
                id: "report-observations",
                bytes: &observations,
            },
        },
        limits,
        &NeverCancel,
    )?;

    // Every requirement row and file digest must reach the rendered HTML report verbatim.
    for value in &render_measured.coverage.values {
        if value.outputs.is_empty() || value.outputs.iter().any(|out| !out.read_back) {
            return Err(bad(format!(
                "deployment report lost or changed {}",
                value.pointer
            )));
        }
    }

    let legacy_scalars = scalar_indices(&legacy_layer);
    let unwritten_count = legacy_scalars.len().saturating_sub(1) as u64;
    let mut refuse_ends = Vec::with_capacity(legacy_scalars.len());
    refuse_ends.push(trace::Terminal {
        element: Some(legacy_img_idx),
        state: "refused".to_owned(),
        rule: Some(0),
        count: 1,
        code: Some("sha256_pin_required".to_owned()),
        reason: Some(
            "Pin container images with an explicit @sha256 digest; mutable tags fail closed."
                .to_owned(),
        ),
        ..trace::Terminal::default()
    });
    for element in legacy_scalars {
        if element == legacy_img_idx {
            continue;
        }
        refuse_ends.push(trace::Terminal {
            element: Some(element),
            state: "not_written".to_owned(),
            rule: Some(1),
            count: 1,
            reason: Some(
                "Projection stops on sha256_pin_required before emitting any Compose or policy bytes."
                    .to_owned(),
            ),
            ..trace::Terminal::default()
        });
    }
    let refuse_step = trace::Step {
        id: "refuse-unpinned".to_owned(),
        label: "Audit legacy".to_owned(),
        disposition: "unsupported".to_owned(),
        sources: vec!["legacy-cell".to_owned()],
        target: None,
        adapter: "critx.workload-spec/2:ansible-to-compose".to_owned(),
        scope: trace::Scope {
            universe: "scalar_values".to_owned(),
            measured: refuse_ends.len() as u64,
            outside: legacy_layer
                .elements
                .len()
                .saturating_sub(refuse_ends.len()) as u64,
            reason: Some(
                "Measured over all legacy Ansible task scalars; projection stops at cert-gate image."
                    .to_owned(),
            ),
        },
        rules: vec![
            trace::Rule {
                label: "refused: sha256_pin_required".to_owned(),
                effect: "refused".to_owned(),
                basis: "table".to_owned(),
                source_kind: Some("yaml/string".to_owned()),
                when: "image lacks @sha256 pin".to_owned(),
                code: Some("sha256_pin_required".to_owned()),
                count: 1,
                ..trace::Rule::default()
            },
            trace::Rule {
                label: "not written after refusal".to_owned(),
                effect: "excluded".to_owned(),
                basis: "table".to_owned(),
                source_kind: Some("yaml/scalar".to_owned()),
                count: unwritten_count,
                ..trace::Rule::default()
            },
        ],
        totals: trace::StepTotals {
            links: 0,
            carried: 0,
            ended: refuse_ends.len() as u64,
            started: 0,
        },
        links: Vec::new(),
        bundles: None,
        ends: refuse_ends,
        starts: Vec::new(),
        evidence: vec![Evidence::of("refusal", "refusal", &refusal_bytes)],
    };

    // Expand each observed template text emit so fixed markup stays selectable in Explore.
    let report = render_measured
        .measured
        .target
        .as_mut()
        .ok_or_else(|| bad("missing report layer"))?;
    let template_layer = render_measured
        .templates
        .first()
        .ok_or_else(|| bad("missing template layer"))?;
    let render_step = &mut render_measured.measured.step;
    let bundle = render_step
        .bundles
        .take()
        .and_then(|mut b| b.pop())
        .ok_or_else(|| bad("missing template runs"))?;
    for event in &rendered.observations {
        if let template::Observation::Emit {
            start,
            end,
            occurrences,
            ..
        } = event
            && let Some(template::Observation::Enter {
                span, kind: "text", ..
            }) = occurrences
                .last()
                .and_then(|i| rendered.observations.get(*i))
        {
            let from = elem_index(
                template_layer,
                "node",
                &format!("{}-{}", span.start, span.end),
            )?;
            let text = rendered
                .bytes
                .get(*start..*end)
                .ok_or_else(|| bad("invalid literal range"))?;
            if template_bytes.get(span.start..span.end) != Some(text) {
                return Err(bad("changed literal report bytes"));
            }
            let to = report.elements.len();
            report.elements.push(trace::Element {
                address: format!("{start}-{end}"),
                role: "range".to_owned(),
                kind: "template text".to_owned(),
                class: Some("markup".to_owned()),
                label: format!("HTML {start}–{end}"),
                text: Some(clip(as_text(text)?, 48)),
                group: Some(bundle.to_group),
                span: Some(trace::Span {
                    start: *start as u64,
                    end: *end as u64,
                }),
            });
            render_step
                .links
                .push(link(1, from, to as u64, bundle.rule as usize));
        }
    }
    let text_group = report
        .groups
        .get_mut(bundle.to_group as usize)
        .ok_or_else(|| bad("missing template text group"))?;
    text_group.listed = bundle.count;
    report.totals.listed = report.elements.len() as u64;
    let template_measure::RenderMeasured {
        coverage,
        coverage_bytes,
        measured: rendering,
        templates: template_layers,
        adapter: renderer_adapter,
    } = render_measured;

    let render_record_for_check = rendering.record.clone();
    let render_member = measure::MemberInput {
        adapter: Some(template::IMPLEMENTATION.to_owned()),
        record: rendering.record,
        table: None,
        fired: rendering.fired,
        code: None,
        expectation: None,
        held: false,
        value_sha256: None,
    };

    let refuse_member = step_member(
        &refuse_step,
        "transform",
        vec![artifact_ref(
            "legacy-cell",
            "Legacy Ansible",
            "source",
            Some(Profile::Yaml.id()),
            "application/yaml",
            &legacy_bytes,
        )],
        None,
        vec![Evidence::of("refusal", "refusal", &refusal_bytes)],
        MeasuredOver {
            universe: "scalar_values".to_owned(),
            unit: "scalar values".to_owned(),
            relation: None,
            denominators: "independent".to_owned(),
            oracle: "none".to_owned(),
        },
        vec![
            Metric::share(
                "coverage.typed_values",
                0,
                refuse_step.scope.measured,
                "scalar values",
            )
            .from(&["refusal", "source_bytes"])
            .step("refuse-unpinned"),
            Metric::share("refusal.declared", 1, 1, "refusal codes")
                .from(&["refusal", "rule_table"])
                .step("refuse-unpinned"),
            Metric::share("refusal.no_output", 1, 1, "refused runs")
                .from(&["refusal"])
                .step("refuse-unpinned"),
            Metric::share("refusal.located", 1, 1, "refusals")
                .from(&["refusal", "source_bytes"])
                .step("refuse-unpinned"),
            Metric::count("refusal.unwritten", unwritten_count, "scalar values")
                .from(&["refusal", "source_bytes"])
                .step("refuse-unpinned"),
            exercise_metric(&refuse_step),
            Metric::count("size.source_bytes", legacy_bytes.len() as u64, "bytes")
                .from(&["source_bytes"])
                .step("refuse-unpinned"),
        ],
        &["single_input", "refusal_stops_at_first"],
        Some("sha256_pin_required".to_owned()),
        Some(measure::Expectation {
            completed: false,
            code: Some("sha256_pin_required".to_owned()),
        }),
    );

    let field_trace = rendering.source.clone();
    let mut links = Vec::new();
    let mut trace_sources = vec![audit.id.clone(), req_layer.id.clone()];
    for (i, row) in reqs.rows().iter().enumerate() {
        for &(_, key) in &columns {
            let from = elem_index(&audit, "value", &format!("/targets/{i}/{key}"))?;
            let to = elem_index(&field_trace, "value", &format!("/rows/{i}/{key}"))?;
            links.push(link(0, from, to, 0));
        }
        for key in ["id", "shall", "acceptance", "strength", "domain", "targets"] {
            let from = elem_index(&req_layer, "value", &format!("/{}/{key}", row.id))?;
            let column = if matches!(key, "strength" | "domain" | "targets") {
                "metadata"
            } else {
                key
            };
            let to = elem_index(&field_trace, "value", &format!("/rows/{i}/{column}"))?;
            links.push(link(1, from, to, 1));
        }
    }
    for from in scalar_indices(&audit) {
        let key = &audit
            .elements
            .get(from as usize)
            .ok_or_else(|| bad("missing audit field"))?
            .address;
        if !key.starts_with("/targets/") {
            links.push(link(0, from, elem_index(&field_trace, "value", key)?, 2));
        }
    }
    let plan = native_layer(
        "rollout-review",
        "Startup waves",
        &rollout_bytes,
        Profile::Json,
        1,
        4,
        limits,
    )?;
    let plan_value: Value =
        serde_json::from_slice(&rollout_bytes).map_err(|e| bad(e.to_string()))?;
    for (index, slot) in plan_value
        .get("slots")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing slots"))?
        .iter()
        .enumerate()
    {
        let wave = slot
            .get("wave")
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("missing wave"))?;
        let at = elem_index(&plan, "value", &format!("/slots/{index}/wave"))?;
        let slot_key = slot.get("key").ok_or_else(|| bad("missing slot key"))?;
        let serial = slot_key
            .get(3)
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("missing slot serial"))?;
        let key = format!("/key_dictionary/compose~10~11~1{serial}");
        let name = elem_index(&plan, "value", &key)?;
        if wave == 2 {
            links.push(link(
                trace_sources.len(),
                name,
                elem_index(&field_trace, "value", "/service")?,
                3,
            ));
        }
        let gate = if wave == 0 {
            at
        } else {
            let edge = plan_value
                .get("strict_dependencies")
                .and_then(Value::as_array)
                .and_then(|edges| {
                    edges
                        .iter()
                        .position(|edge| edge.get("consumer") == Some(slot_key))
                })
                .ok_or_else(|| bad("missing health gate"))?;
            elem_index(
                &plan,
                "value",
                &format!("/strict_dependencies/{edge}/condition"),
            )?
        };
        for (from, field) in [(at, "wave"), (name, "service"), (gate, "gate")] {
            links.push(link(
                trace_sources.len(),
                from,
                elem_index(&field_trace, "value", &format!("/schedule/{wave}/{field}"))?,
                3,
            ));
        }
        links.push(link(
            trace_sources.len(),
            at,
            elem_index(&field_trace, "value", "/rollout_summary")?,
            3,
        ));
    }
    links.push(link(
        1,
        elem_index(&req_layer, "value", "/REQ-REL-5/acceptance")?,
        elem_index(&field_trace, "value", "/budget")?,
        1,
    ));
    trace_sources.push(plan.id.clone());
    steps.push(step(
        "field-trace",
        "Trace",
        trace_sources,
        "field-trace",
        &[
            "Readback cells",
            "Requirements",
            "Inventory, CERT policy, and source text",
            "Startup waves",
        ],
        links,
        Evidence::of("provenance", "rollout-review", &rollout_bytes),
    ));
    layers.extend([
        plan,
        service_layer,
        cell_policy_layer,
        audit,
        field_trace,
        legacy_layer,
    ]);
    for step in &mut steps {
        let primary = step
            .sources
            .first()
            .and_then(|id| layers.iter().find(|l| l.id == *id))
            .ok_or_else(|| bad("missing primary source"))?;
        step.scope.outside = primary
            .totals
            .elements
            .checked_sub(step.scope.measured)
            .ok_or_else(|| bad("unbound source occurrence"))?;
    }
    let mut members = steps
        .iter()
        .map(|s| member(s, &layers))
        .collect::<Result<Vec<_>>>()?;
    members.insert(0, refuse_member);
    members.push(render_member);
    layers.extend(template_layers);
    layers.extend(rendering.target);
    steps.insert(0, refuse_step);
    steps.push(rendering.step);
    let mut draft = trace::Trace::assemble(TRACE_TITLE, TRACE_SUMMARY, None, layers, steps)?;
    let set = measure::set(measure::SetInput {
        title: TRACE_TITLE.to_owned(),
        members,
        missing: Vec::new(),
        models: measure::models(),
        adapters: vec![renderer_adapter],
        chain: Some(report_survival(&draft)?),
        reference: None,
        caveats: Vec::new(),
    })?;
    let set_bytes = set.to_bytes()?;
    draft.metrics_sha256 = Some(sha256(&set_bytes));
    let traced = trace::reduce(
        &draft,
        trace::DEFAULT_MAX_ELEMENTS,
        trace::DEFAULT_PER_STRATUM,
    )?;
    if traced.listing.mode != "complete" {
        return Err(bad("deployment trace exceeds complete listing budget"));
    }
    let trace_bytes = traced.to_bytes()?;
    artifacts.extend(receipts);

    // 6. Build canonical Foundation `critx.inventory/1` binding every installed sibling file
    // in `guide/assets/showcase/deployment-review/` for offline `critx-cert audit` verification.
    let direct_workload_inv = regen_formats::convert_plain(
        "compose-to-critx-inventory-checked",
        Profile::Compose,
        Profile::CritxInventory,
        &compose_bytes,
        &regen_formats::Context::default(),
        limits,
        &NeverCancel,
        true,
    )?;
    regen_formats::check(
        Profile::CritxInventory,
        &direct_workload_inv,
        &regen_formats::Context::default(),
        limits,
        &NeverCancel,
    )?;
    let mut bound_siblings: Vec<(&str, &[u8])> = vec![
        ("cell-policy.txt", &cell_policy_bytes),
        ("compose.txt", &compose_bytes),
        ("edit-trace.txt", edit_trace_bytes),
        ("edited-policy.txt", edited_policy_bytes),
        ("gate-policy.txt", &gate_policy_bytes),
        ("k8s-manifest.txt", content(&artifacts, "k8s-manifest")?),
        ("legacy-cell.txt", &legacy_bytes),
        ("podman-quadlet.txt", content(&artifacts, "podman-quadlet")?),
        (
            "rebuilt-compose.txt",
            content(&artifacts, "rebuilt-compose")?,
        ),
        ("refusal.txt", &refusal_bytes),
        ("report.html", &rendered.bytes),
        ("requirements.txt", &req_bytes),
        ("rollout-review.txt", &rollout_bytes),
        ("service-table.txt", &service_csv_bytes),
    ];
    bound_siblings.sort_unstable_by_key(|(name, _)| *name);
    let inv_entries: Vec<Value> = bound_siblings
        .iter()
        .map(|(key, bytes)| {
            json!({
                "byte_len": bytes.len(),
                "key": key,
                "sha256": sha256(bytes),
            })
        })
        .collect();
    let raw_inventory = serde_json::to_vec(&json!({
        "entries": inv_entries,
        "format": "critx.inventory/1",
    }))
    .map_err(|e| bad(e.to_string()))?;
    let inventory_bytes = regen_formats::serialize(
        Profile::CritxInventory,
        &raw_inventory,
        limits,
        &NeverCancel,
        false,
    )?;
    let inv_csv = regen_formats::convert_plain(
        "critx-inventory-to-csv-checked",
        Profile::CritxInventory,
        Profile::Csv,
        &inventory_bytes,
        &regen_formats::Context::default(),
        limits,
        &NeverCancel,
        true,
    )?;
    let inv_restored = regen_formats::convert_plain(
        "csv-to-critx-inventory-checked",
        Profile::Csv,
        Profile::CritxInventory,
        &inv_csv,
        &regen_formats::Context::default(),
        limits,
        &NeverCancel,
        true,
    )?;
    if inv_restored != inventory_bytes {
        return Err(bad("CritX inventory CSV round-trip differed"));
    }
    let bound_count = bound_siblings.len();

    artifacts.extend([
        artifact(
            "release-inventory",
            "CERT inventory",
            "output",
            "application/json",
            &inventory_bytes,
        )?,
        artifact(
            "target-audit",
            "Target readback",
            "trace",
            "application/json",
            &audit_bytes,
        )?,
        artifact(
            "field-trace",
            "Field trace",
            "output",
            "application/json",
            &context,
        )?,
        artifact(
            "report",
            "Trace report",
            "output",
            "text/html",
            &rendered.bytes,
        )?,
        artifact(
            "rollout-review",
            "Rollout review",
            "trace",
            "application/json",
            &rollout_bytes,
        )?,
        artifact(
            "render-coverage",
            "Report byte ranges",
            "trace",
            "application/json",
            &coverage_bytes,
        )?,
        artifact(
            "report-template",
            "Report template",
            "source",
            "text/x-tera",
            &template_bytes,
        )?,
        artifact(
            "render-policy",
            "Render policy",
            "configuration",
            "application/json",
            &policy_bytes,
        )?,
        artifact(
            "report-observations",
            "Report observations",
            "trace",
            "application/json",
            &observations,
        )?,
        artifact(
            "refusal",
            "Refusal",
            "evidence",
            "application/json",
            &refusal_bytes,
        )?,
        artifact(
            "metrics",
            "Transformation metrics",
            "evidence",
            METRICS_MEDIA_TYPE,
            &set_bytes,
        )?,
        artifact(
            "element-trace",
            "Element trace",
            "evidence",
            TRACE_MEDIA_TYPE,
            &trace_bytes,
        )?,
    ]);

    // Present the refusal first without changing the file indices bound by the target audit.
    artifacts.sort_by_key(|file| match file.get("id").and_then(Value::as_str) {
        Some("legacy-cell") => 0,
        Some("refusal") => 1,
        Some("compose") => 2,
        _ => 3,
    });

    views.extend([
        json!({
            "id": "service-table",
            "level": "transformation",
            "title": "Service CSV",
            "source": "Hardened Compose",
            "target": "Service CSV",
            "unit": "services",
            "adapter": "rules-compose-csv",
            "summary": "Convert the three Compose services to RFC 4180 CSV rows with scalar summary columns and embedded canonical spec JSON, then verify lossless reconstruction back to Compose.",
            "rules": [
                {
                    "label": "Service identity and image",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "bundle-store, regen-mcp, cert-gate"},
                    "target": {"label": "service, image"},
                    "detail": "Carries all three service names and SHA-256 pinned image references."
                },
                {
                    "label": "Listeners and hardening",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "ports, expose, user, read_only"},
                    "target": {"label": "ports, user, read_only"},
                    "detail": "Records 8443:8443/tcp on cert-gate, internal ports 5432/tcp and 8787/tcp, and non-root UIDs."
                },
                {
                    "label": "Budget and startup waves",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "cpus, memory, depends_on, restart"},
                    "target": {"label": "cpus, memory, depends_on, restart"},
                    "detail": "Preserves the 1024M / 2.0 CPU cell budget and both service_healthy dependencies."
                },
                {
                    "label": "Lossless ServiceSpec JSON",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "volumes, tmpfs, probes, command"},
                    "target": {"label": "spec JSON cell"},
                    "detail": "Restores the complete WorkloadSpec without loss through csv-to-compose-checked."
                }
            ]
        }),
        json!({
            "id": "cell-policy",
            "level": "transformation",
            "title": "CERT policy",
            "source": "Hardened Compose",
            "target": "CERT policy",
            "unit": "criteria",
            "adapter": "rules-compose-cert-policy",
            "summary": "Derive 12 Hephaestus critx-cert-policy/1 criteria from Compose. Check Quadlet and the CSV round trip byte for byte, and verify the Kubernetes policy with ClusterIP bindings for internal ports.",
            "rules": [
                {
                    "label": "Service identity bindings",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "bundle-store, cert-gate, regen-mcp"},
                    "target": {"label": "svc.<id>.id -> /services/<i>/id"},
                    "detail": "Locks service ordering and logical service identifiers in workload.json."
                },
                {
                    "label": "SHA-256 image digest bindings",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "services.*.image (@sha256:...)"},
                    "target": {"label": "svc.<id>.image -> /services/<i>/image"},
                    "detail": "Requires exact 64-hex SHA-256 image pins across all three containers."
                },
                {
                    "label": "Read-only rootfs bindings",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "services.*.read_only = true"},
                    "target": {"label": "svc.<id>.read_only -> /services/<i>/read_only"},
                    "detail": "Verifies immutable root filesystems on bundle-store, cert-gate, and regen-mcp."
                },
                {
                    "label": "Published and internal port bindings",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "5432/tcp, 8443:8443/tcp, 8787/tcp"},
                    "target": {"label": "svc.<id>.ports -> /services/<i>/ports"},
                    "detail": "Enforces that only cert-gate publishes 8443:8443/tcp while upstream services stay internal."
                }
            ]
        }),
        json!({
            "id": "release-inventory",
            "level": "transformation",
            "title": "CERT inventory",
            "source": "Compose + outputs",
            "target": "CERT inventory",
            "unit": "files",
            "adapter": "rules-compose-inventory",
            "summary": "Seal all 14 verification-cell inputs, projected Kubernetes and Quadlet targets, CSV table, CERT policy, surgical TOML edit trace, and rendered HTML report into critx.inventory/1.",
            "rules": [
                {
                    "label": "Legacy, hardened, and projected manifests",
                    "state": "mapped",
                    "count": 5,
                    "source": {"label": "legacy-cell, compose, k8s, quadlet, rebuilt"},
                    "target": {"label": "entries[*].{key,byte_len,sha256}"},
                    "detail": "Binds legacy-cell.txt, compose.txt, k8s-manifest.txt, podman-quadlet.txt, and rebuilt-compose.txt."
                },
                {
                    "label": "Requirements, CERT policy, and rollout",
                    "state": "mapped",
                    "count": 5,
                    "source": {"label": "requirements, cell-policy, refusal, rollout, CSV"},
                    "target": {"label": "entries[*].{key,byte_len,sha256}"},
                    "detail": "Binds requirements.txt, cell-policy.txt, refusal.txt, rollout-review.txt, and service-table.txt."
                },
                {
                    "label": "Surgical TOML policy redaction",
                    "state": "mapped",
                    "count": 3,
                    "source": {"label": "gate-policy, edited-policy, edit-trace"},
                    "target": {"label": "entries[*].{key,byte_len,sha256}"},
                    "detail": "Binds gate-policy.txt, edited-policy.txt, and edit-trace.txt."
                },
                {
                    "label": "Measured HTML report",
                    "state": "mapped",
                    "count": 1,
                    "source": {"label": "report.html"},
                    "target": {"label": "entries[*].{key,byte_len,sha256}"},
                    "detail": "Binds report.html so critx-cert audit verifies the complete directory offline."
                }
            ]
        }),
        json!({
            "id": "surgical-edit",
            "level": "transformation",
            "title": "Redact PII",
            "source": "Gate policy TOML",
            "target": "Redacted policy",
            "unit": "fields",
            "adapter": "rules-surgical-edit",
            "summary": "Redact /operator_contact in gate-policy.toml with a salted SHA-256 commitment while keeping surrounding TOML bytes untouched, then verify exact UTF-8 byte restoration.",
            "rules": [
                {
                    "label": "Untouched TOML policy spans",
                    "state": "mapped",
                    "count": 5,
                    "source": {"label": "format, cell, listen, upstream, inventory"},
                    "target": {"label": "identical UTF-8 spans"},
                    "detail": "Preserves surrounding TOML formatting, key order, and line breaks byte for byte."
                },
                {
                    "label": "Salted PII commitment",
                    "state": "mapped",
                    "count": 1,
                    "source": {"label": "/operator_contact"},
                    "target": {"label": "REDACTED:sha256:<digest>"},
                    "detail": "Seals the private contact address behind 1 withheld hunk with hidden original digest."
                },
                {
                    "label": "Opened byte restoration",
                    "state": "mapped",
                    "count": 1,
                    "source": {"label": "edit-trace + private openings"},
                    "target": {"label": "original UTF-8 bytes"},
                    "detail": "Restores all original TOML policy bytes identically when verified with private openings."
                }
            ]
        }),
        json!({
            "id": "refuse-unpinned",
            "level": "transformation",
            "title": "Audit legacy",
            "source": "Legacy Ansible",
            "target": "No output",
            "unit": "values",
            "adapter": "rules-ansible-compose",
            "summary": clip(&format!(
                "Legacy Ansible audit reaches cert-gate image at byte {image_offset}, stops with sha256_pin_required (and cert_policy_unpinned_image), and writes zero candidate bytes."
            ), 280),
            "rules": [
                {
                    "label": "refused: sha256_pin_required",
                    "state": "refused",
                    "count": 1,
                    "source": {"label": "tasks[2].podman_container.image", "kind": "string"},
                    "detail": "Mutable tag :latest on cert-gate fails closed before emitting Compose or CERT policy bytes."
                },
                {
                    "label": "not written",
                    "state": "omitted",
                    "count": unwritten_count,
                    "source": {"label": "Every other Ansible task scalar"},
                    "detail": "Projection stops at the first refusal, so zero target bytes are written."
                }
            ]
        }),
    ]);

    views.extend(views::grouped_render_views(
        ["render", "Report", "rules-template"],
        ["Field trace", "Trace report"],
        &coverage.record,
        &[(
            "report-template",
            "Report template",
            template_bytes.as_slice(),
        )],
        &rendered,
    )?);

    views.extend(views::deployment_adapter_views(
        &policy_record,
        coverage
            .record
            .pointer("/reasons/not_referenced")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    ));

    let mut report_check = render_check(&coverage, &render_record_for_check);
    if let Some(object) = report_check.as_object_mut() {
        object.insert("view".to_owned(), json!("render"));
        object.insert("title".to_owned(), json!("Report byte ranges verified"));
    }

    relations.extend([
        json!({
            "from": "compose",
            "to": "service-table",
            "label": "Service CSV",
            "check": {
                "view": "service-table",
                "title": "Compose services exchanged losslessly with CSV",
                "outcome": "held",
                "reversible": "values",
                "summary": "Exchanged all three services through compose-to-csv-checked and restored identical WorkloadSpec values via csv-to-compose-checked.",
                "measure": {"covered": 3, "total": 3, "unit": "services"},
                "facts": [
                    fact("Forward mode", "compose-to-csv-checked"),
                    fact("Inverse mode", "csv-to-compose-checked"),
                    fact("Columns", "10 (service..spec)"),
                    fact("CSV SHA-256", sha256(&service_csv_bytes))
                ]
            }
        }),
        json!({
            "from": "compose",
            "to": "cell-policy",
            "label": "CERT policy",
            "check": {
                "view": "cell-policy",
                "title": "Deterministic Hephaestus CERT policy derived",
                "outcome": "held",
                "reversible": "bytes",
                "summary": "Quadlet and the CSV round trip reproduced the Compose policy byte for byte. The Kubernetes policy differed only in the ClusterIP bindings for internal ports.",
                "measure": {"covered": criteria_count, "total": criteria_count, "unit": "criteria"},
                "facts": [
                    fact("Format", "critx-cert-policy/1"),
                    fact("Release", "Hephaestus"),
                    fact("Kubernetes internal ports", "ClusterIP service ports match their targets"),
                    fact("Policy SHA-256", sha256(&cell_policy_bytes))
                ]
            }
        }),
        json!({
            "from": "compose",
            "to": "release-inventory",
            "label": "Inventory",
            "check": {
                "view": "release-inventory",
                "title": "CritX CERT release inventory bound",
                "outcome": "held",
                "reversible": "values",
                "summary": "Sealed 14 verification-cell deliverables into canonical critx.inventory/1 JSON and verified lossless CSV table round-trip.",
                "measure": {"covered": bound_count, "total": bound_count, "unit": "files"},
                "facts": [
                    fact("Format", "critx.inventory/1"),
                    fact("Bound files", bound_count.to_string()),
                    fact("Verifier", "critx-cert audit"),
                    fact("Inventory SHA-256", sha256(&inventory_bytes))
                ]
            }
        }),
        json!({
            "from": "gate-policy",
            "to": "edited-policy",
            "label": "Redact PII",
            "check": {
                "view": "surgical-edit",
                "title": "Operator contact redacted in TOML and byte-restored",
                "outcome": "held",
                "reversible": "bytes",
                "evidence": "edit-trace",
                "summary": "Spliced /operator_contact in gate-policy.toml to a salted SHA-256 commitment while preserving surrounding bytes and verified exact byte restoration.",
                "measure": {"covered": 6, "total": 6, "unit": "fields"},
                "facts": [
                    fact("Trace format", "regen.surgical-edit/1"),
                    fact("Redacted pointer", "/operator_contact"),
                    fact("Withheld hunks", public_edit_audit.withheld_hunks.to_string()),
                    fact("Edited SHA-256", sha256(edited_policy_bytes))
                ]
            }
        }),
    ]);

    for id in report_sources.into_iter().chain(["requirements"]) {
        let mut relation = json!({"from":id,"to":"report","label":"Report"});
        if id == "k8s-manifest" {
            relation
                .as_object_mut()
                .ok_or_else(|| bad("invalid report relation"))?
                .insert("check".to_owned(), report_check.clone());
        }
        relations.push(relation);
    }
    Case::capture(json!({
        "format":"regen.static-showcase/1","title":TRACE_TITLE,"summary":TRACE_SUMMARY,
        "artifacts":artifacts,"views":views,"explore":{"trace":"element-trace","metrics":"metrics"},"relations":relations,
        "notes":["legacy-cell.ansible.yaml fails closed on cert-gate:latest with sha256_pin_required and cert_policy_unpinned_image before any Compose or policy candidate is written.",
        "Hardened compose.yaml pins all three images by SHA-256 digest, runs non-root with read-only root filesystems inside a 1 GiB / 2.0 vCPU budget, and orders startup across three health-gated waves.",
        "Kubernetes satisfies 4/6 requirements. REQ-REL-2 and REQ-REL-6 remain conditional. Podman Quadlet and rebuilt Compose satisfy 6/6. Compose and Quadlet emit identical critx-cert-policy/1 bytes. Kubernetes records internal ports as ClusterIP service ports.",
        "Surgical TOML policy redaction restores exact UTF-8 bytes with private openings, and release-inventory.txt seals all 14 deliverables in critx.inventory/1 for offline critx-cert audit and assess verification."]
    }))
}
